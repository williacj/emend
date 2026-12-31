// ABOUTME: Track-changes attribution store — TD-4's single-JSON-per-doc schema, records keyed by
// ABOUTME: change ID (author, type, timestamps, group, change-set, note), plus its deterministic fold.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::time::{SystemTime, UNIX_EPOCH};
use textops::critic::{parse, Markup, MarkupKind};
use textops::Anchor;

use super::comments::LinkedChangeDecision;

/// Bumped whenever the on-wire record shape changes (TD-4: "every file carries
/// `schema_version`"). Matches `store::comments::SCHEMA_VERSION`'s role: reader-side
/// version handling is P1-13's schema-publishing job, not this module's.
pub const SCHEMA_VERSION: u32 = 1;

/// The `author` every agent-attributed change carries (TD-4). M2a scope: the provider
/// identity is not threaded to the attribution layer yet, so both delivery paths — the
/// `propose_changes` MCP tool (`agent::state`) and the detect-and-convert watchdog
/// (`agent::watchdog`) — attribute to this one generic agent author, kept here so the
/// two writers can never drift.
pub const AGENT_AUTHOR: &str = "agent";

/// Milliseconds since the Unix epoch — the `created_at`/`updated_at` stamp every
/// change record carries (TD-4's last-write-wins tie-break). Both agent-attributed
/// writers — the `propose_changes` MCP tool (`agent::state`) and the detect-and-convert
/// watchdog (`agent::watchdog`) — timestamp through this one function so the semantics
/// can never drift. A pre-1970 clock (impossible in practice) floors to 0 rather than
/// panicking.
pub fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Which CriticMarkup marker a change is (mirrors `textops::critic::MarkupKind`'s
/// discriminant). Deliberately carries no range/text: the marker itself, live in the
/// document, is the source of truth for *what* changed (TD-2) — this schema only
/// records *who* changed it and how it's grouped/noted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeType {
    Insertion,
    Deletion,
    Substitution,
}

impl ChangeType {
    fn of(kind: &MarkupKind) -> ChangeType {
        match kind {
            MarkupKind::Insertion { .. } => ChangeType::Insertion,
            MarkupKind::Deletion { .. } => ChangeType::Deletion,
            MarkupKind::Substitution { .. } => ChangeType::Substitution,
        }
    }
}

impl From<textops::MarkerKind> for ChangeType {
    /// The attribution type for a rendered CriticMarkup marker (`textops::deliver`):
    /// every delivery/conversion that renders a marker attributes it under the
    /// matching `ChangeType`. Shared by `propose_changes` (`agent::state`) and the
    /// detect-and-convert watchdog (`agent::watchdog`) so the mapping lives once.
    fn from(kind: textops::MarkerKind) -> ChangeType {
        match kind {
            textops::MarkerKind::Insertion => ChangeType::Insertion,
            textops::MarkerKind::Deletion => ChangeType::Deletion,
            textops::MarkerKind::Substitution => ChangeType::Substitution,
        }
    }
}

/// One attribution record for a single pending change, keyed by `id` (TD-4:
/// "attribution keyed by change ID"; issue #46: author, type, timestamps, group,
/// change-set, note).
///
/// `.emend/changes/<document-uuid>.json` holds the *current* record set: track-changes
/// is single-writer by design (only the author decides changes, D19), so the writer
/// simply persists the latest record per id and last-write-wins is correct by
/// construction (TD-4) — there is no cross-author merge to arbitrate, unlike
/// `store::comments`'s multi-author causal fold. `fold` (below) still resolves a
/// batch of observed records deterministically, so re-deriving the current map from
/// however many `propose_changes`/amend calls contributed to it is stable regardless
/// of the order those calls are observed in.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChangeRecord {
    pub schema_version: u32,
    pub id: String,
    pub kind: ChangeType,
    pub author: String,
    /// TD-4's shared anchor shape — where in the document this change lives, plus
    /// enough captured context to re-locate it if it drifts (D17).
    pub anchor: Anchor,
    /// Milliseconds since the Unix epoch this change was first proposed.
    pub created_at: i64,
    /// Milliseconds since the Unix epoch this record was last written — the
    /// single-writer last-write-wins tie-break `fold` sorts by (TD-4/D19).
    pub updated_at: i64,
    /// Links this change to every other change decided together with it (a
    /// substitution's delete+insert pair, or a wider agent-delivered set) — mirrors
    /// `textops::apply::Grouping`. `None` is a singleton change.
    pub group: Option<String>,
    /// The atomic delivery this change belongs to — `propose_changes`'s returned
    /// `change_set_id` (§3.2). Every change from one delivery shares a `change_set`.
    pub change_set: Option<String>,
    /// The edit's optional note (§3.2 `edits[{range, replacement, note?}]`).
    pub note: Option<String>,
    /// The author's decision, written only as part of saving the document (TD-1 amendment #92
    /// (4)). `None` is an absent field, meaning no save has touched the record, and `Some(None)`
    /// is a stored `null`.
    #[serde(
        default,
        deserialize_with = "stored_outcome",
        skip_serializing_if = "Option::is_none"
    )]
    pub outcome: Option<Option<Outcome>>,
}

impl ChangeRecord {
    /// The recorded decision, if a save has recorded one.
    pub fn decided(&self) -> Option<Outcome> {
        self.outcome.flatten()
    }
}

/// A decided change's recorded outcome.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Outcome {
    Accepted,
    Rejected,
}

impl From<LinkedChangeDecision> for Outcome {
    fn from(decision: LinkedChangeDecision) -> Outcome {
        match decision {
            LinkedChangeDecision::Accept => Outcome::Accepted,
            LinkedChangeDecision::Reject => Outcome::Rejected,
        }
    }
}

/// Keeps a stored `null` apart from an absent field.
fn stored_outcome<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<Outcome>>, D::Error> {
    Option::<Outcome>::deserialize(deserializer).map(Some)
}

/// Join `markups` to `records` marker-by-marker, returning the record index each marker matched
/// (`None` = unmatched, therefore unrecorded). Two conservative stages, and only two (TD-16
/// ruling 3):
///
/// 1. **Exact** — the record's anchor offset *and* its captured snapshot both name this marker.
///    The undrifted case: free, and total for a document nobody has edited since delivery.
/// 2. **Unique snapshot** — the record's snapshot occurs exactly once in the live text, and that
///    occurrence is exactly a marker's span (D17's exact-hit stage). This is what survives the
///    user typing elsewhere in the document.
///
/// Anything else is left unmatched. The join never fuzzy-guesses and never resolves a contest:
/// two records naming one marker, or one snapshot occurring twice, leaves the marker unrecorded.
/// That refusal removes ambiguous candidate selection as a mis-join mechanism. It does not make an
/// absolute claim across coordinate spaces: CRLF disk anchors currently fail to join against CM6's
/// LF-only reopen text and deliberately degrade to unrecorded until #447 reconciles those spaces.
// @anchor:change-record-exact-match-stage
pub fn join(content: &str, markups: &[Markup], records: &[&ChangeRecord]) -> Vec<Option<usize>> {
    let mut matched: Vec<Option<usize>> = vec![None; markups.len()];
    let mut consumed = vec![false; records.len()];

    // Stage 1: exact. Records indexed by anchor offset so this stays linear in the common case.
    let mut by_offset: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, record) in records.iter().enumerate() {
        by_offset
            .entry(record.anchor.offset)
            .or_default()
            .push(index);
    }
    for (i, markup) in markups.iter().enumerate() {
        let text = &content[markup.full.clone()];
        let mut hits = by_offset
            .get(&markup.full.start)
            .into_iter()
            .flatten()
            .filter(|&&index| records[index].anchor.text_snapshot == text);
        let (Some(&index), None) = (hits.next(), hits.next()) else {
            continue;
        };
        matched[i] = Some(index);
        consumed[index] = true;
    }

    // Stage 2: unique snapshot. Claims are collected before any is honored, so a marker two
    // records both resolve to is dropped rather than awarded to whichever was seen first.
    let marker_at: HashMap<usize, usize> = markups
        .iter()
        .enumerate()
        .map(|(i, m)| (m.full.start, i))
        .collect();
    let mut claims: Vec<Claim> = vec![Claim::Free; markups.len()];
    for (index, record) in records.iter().enumerate() {
        if consumed[index] {
            continue;
        }
        let snapshot = record.anchor.text_snapshot.as_str();
        if snapshot.is_empty() {
            continue;
        }
        let mut occurrences = content.match_indices(snapshot);
        let (Some((at, _)), None) = (occurrences.next(), occurrences.next()) else {
            continue;
        };
        // The single occurrence must *be* a marker, span for span — a snapshot that merely sits
        // inside one, or straddles it, names no change.
        let Some(&i) = marker_at.get(&at) else {
            continue;
        };
        if markups[i].full.end != at + snapshot.len() || matched[i].is_some() {
            continue;
        }
        claims[i] = match claims[i] {
            Claim::Free => Claim::One(index),
            _ => Claim::Contested,
        };
    }
    // Only a settled single claim is honored — writing every element back here would erase the
    // matches stage 1 already made.
    for (i, claim) in claims.into_iter().enumerate() {
        if let Claim::One(index) = claim {
            matched[i] = Some(index);
        }
    }

    matched
}

/// How many unconsumed records resolved to one marker in the join's second stage. `Contested` is
/// terminal — a marker two records both name stays unrecorded, never awarded to either.
#[derive(Clone, Copy)]
enum Claim {
    Free,
    One(usize),
    Contested,
}

/// [`join`] in two passes: the `preferred` records first, then the others over the markers left.
/// A preferred record the first pass did not place may still be any leftover marker of its kind
/// (retyped, or one of identical twins), so no other record of that kind takes one: a pending
/// change is never handed a decided change's identity.
pub fn join_preferring(
    content: &str,
    markups: &[Markup],
    records: &[&ChangeRecord],
    preferred: impl Fn(&ChangeRecord) -> bool,
) -> Vec<Option<usize>> {
    let (first, second): (Vec<usize>, Vec<usize>) =
        (0..records.len()).partition(|&index| preferred(records[index]));
    let held: Vec<&ChangeRecord> = first.iter().map(|&index| records[index]).collect();
    let mut matched: Vec<Option<usize>> = join(content, markups, &held)
        .into_iter()
        .map(|found| found.map(|index| first[index]))
        .collect();

    let unplaced: Vec<ChangeType> = first
        .iter()
        .filter(|&&index| !matched.contains(&Some(index)))
        .map(|&index| records[index].kind)
        .collect();
    let others: Vec<usize> = second
        .into_iter()
        .filter(|&index| !unplaced.contains(&records[index].kind))
        .collect();
    let held: Vec<&ChangeRecord> = others.iter().map(|&index| records[index]).collect();
    let (slots, left): (Vec<usize>, Vec<Markup>) = markups
        .iter()
        .cloned()
        .enumerate()
        .filter(|(slot, _)| matched[*slot].is_none())
        .unzip();
    for (slot, found) in slots.into_iter().zip(join(content, &left, &held)) {
        matched[slot] = found.map(|index| others[index]);
    }
    matched
}

/// What the marker-to-record join says about one document's text.
struct Liveness<'a> {
    /// Ids of the records whose marker is in the text.
    live: BTreeSet<&'a str>,
    /// The kinds of the markers no record joined.
    unclaimed: Vec<ChangeType>,
}

fn liveness<'a>(
    content: &str,
    records: &[&'a ChangeRecord],
    preferred: impl Fn(&ChangeRecord) -> bool,
) -> Liveness<'a> {
    let markups = parse(content);
    let matched = join_preferring(content, &markups, records, preferred);
    Liveness {
        live: matched
            .iter()
            .flatten()
            .map(|&index| records[index].id.as_str())
            .collect(),
        unclaimed: markups
            .iter()
            .zip(&matched)
            .filter(|(_, found)| found.is_none())
            .map(|(markup, _)| ChangeType::of(&markup.kind))
            .collect(),
    }
}

/// The ids of the records still pending in `content`, the saved text of their document.
///
/// A record whose marker joins is pending whatever it says, because the file is the source of
/// truth (TD-2). One that joins no marker is pending only while it has no recorded outcome and the
/// text holds a marker of its kind that no record claimed: the join can miss a marker that is
/// still there (identical twins, an edit inside the change), but a change with no marker left to
/// be has been decided.
pub fn pending_ids(content: &str, records: &[&ChangeRecord]) -> BTreeSet<String> {
    let state = liveness(content, records, |record| record.decided().is_none());
    records
        .iter()
        .filter(|record| {
            state.live.contains(record.id.as_str())
                || (record.decided().is_none() && state.unclaimed.contains(&record.kind))
        })
        .map(|record| record.id.clone())
        .collect()
}

/// Where one of the editor's changes sits in its buffer: the UTF-16 span, in the buffer's
/// LF-joined text, of the marker's first inner segment. The inner span, because text typed against
/// the outside of a marker leaves it exact.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ChangePosition {
    pub id: String,
    pub from: usize,
    pub to: usize,
}

/// What the editor knows about the changes in the buffer it is saving. It follows every change
/// through every edit, which the saved text alone cannot: a marker typed by hand can read exactly
/// like one that was decided.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct BufferChanges {
    /// The changes still pending in the buffer.
    #[serde(default)]
    pub live: Vec<ChangePosition>,
    /// The changes the buffer has accepted or rejected.
    #[serde(default)]
    pub decided: Vec<String>,
    /// Those of `decided` that were rejected; the rest were accepted.
    #[serde(default)]
    pub rejected: Vec<String>,
}

impl BufferChanges {
    /// What the buffer holds for `id`: `Some(None)` while pending there, even if an undone
    /// decision still names it, and `None` when the buffer does not know the change.
    fn held(&self, id: &str) -> Option<Option<LinkedChangeDecision>> {
        let names = |ids: &[String]| ids.iter().any(|other| other == id);
        if self.live.iter().any(|position| position.id == id) {
            return Some(None);
        }
        names(&self.decided).then(|| {
            Some(if names(&self.rejected) {
                LinkedChangeDecision::Reject
            } else {
                LinkedChangeDecision::Accept
            })
        })
    }
}

/// Where each pending change's marker starts in `written`, for those the buffer tracked to exactly
/// one marker of the change's kind in `buffered`, the content it sent. `written` is that content
/// as it goes to disk: the same markers, under possibly different line endings.
pub fn tracked_starts<'a>(
    buffered: &str,
    written: &str,
    records: &[&'a ChangeRecord],
    changes: &BufferChanges,
) -> BTreeMap<&'a str, usize> {
    // The editor measured its positions with every line joined by LF.
    let buffered = buffered.replace("\r\n", "\n");
    let markups = parse(&buffered);
    let inner: Vec<Range<usize>> = markups
        .iter()
        .map(|markup| match &markup.kind {
            MarkupKind::Insertion { text } | MarkupKind::Deletion { text } => text.clone(),
            MarkupKind::Substitution { old, .. } => old.clone(),
        })
        .collect();
    let convert = textops::Utf16Offsets::new(
        &buffered,
        inner
            .iter()
            .flat_map(|span| [span.start, span.end])
            .collect(),
    );
    let slots: BTreeMap<(usize, usize), usize> = inner
        .iter()
        .enumerate()
        .map(|(slot, span)| ((convert.at(span.start), convert.at(span.end)), slot))
        .collect();
    let written = parse(written);
    let by_id: HashMap<&str, &ChangeRecord> = records
        .iter()
        .map(|record| (record.id.as_str(), *record))
        .collect();
    changes
        .live
        .iter()
        .filter_map(|position| {
            let record = by_id.get(position.id.as_str())?;
            let slot = *slots.get(&(position.from, position.to))?;
            let same_kind = ChangeType::of(&markups[slot].kind) == record.kind;
            let start = written.get(slot)?.full.start;
            same_kind.then_some((record.id.as_str(), start))
        })
        .collect()
}

/// The anchors of the records `changes` has decided, left naming no text of `written`, so a marker
/// typed later never takes them.
pub fn released_anchors(
    written: &str,
    records: &[&ChangeRecord],
    changes: &BufferChanges,
) -> BTreeMap<String, Anchor> {
    let document = textops::Document::new(written);
    records
        .iter()
        .filter(|record| {
            !record.anchor.text_snapshot.is_empty()
                && matches!(changes.held(&record.id), Some(Some(_)))
        })
        .map(|record| (record.id.clone(), Anchor::new(&document, 0, 0)))
        .collect()
}

/// The new anchors of the records whose markers move or are edited when `old`, a document's text,
/// is rewritten as `new` (the tech design's anchor maintenance). A record can only be told apart
/// while its position and text are recorded, so every write of a document keeps both current.
///
/// A record in `tracked` goes to the marker the editor tracked it to. Of the others,
/// only a record that already joins `old` is followed: through the unchanged text before or after
/// the edit, else by its order among the markers of the same text, when as many of them remain.
/// A marker edited inside is followed by where the diff of the two texts puts its two ends. `taken` names the starts of the markers in `new` that belong to other records.
pub fn carried_anchors(
    old: &str,
    new: &str,
    records: &[&ChangeRecord],
    changes: &BufferChanges,
    tracked: &BTreeMap<&str, usize>,
    taken: &[usize],
) -> BTreeMap<String, Anchor> {
    let mut carried = BTreeMap::new();
    // Unchanged bytes can still have exchanged markers, which only the tracked places show.
    if old == new && tracked.is_empty() {
        return carried;
    }
    let old_markups = parse(old);
    let matched = join_preferring(old, &old_markups, records, |record| {
        record.decided().is_none()
    });
    let new_markups = parse(new);
    let mut free: BTreeMap<usize, &str> = new_markups
        .iter()
        .filter(|markup| !taken.contains(&markup.full.start))
        .map(|markup| (markup.full.start, &new[markup.full.clone()]))
        .collect();
    let (prefix, suffix) = unchanged_ends(old, new);

    // Where each old marker that has not been decided went; `found` is its record, if it joins one.
    let mut placed: Vec<(usize, usize)> = Vec::new();
    for (index, record) in records.iter().enumerate() {
        if let Some(&start) = tracked.get(record.id.as_str()) {
            if free.remove(&start).is_some() {
                placed.push((index, start));
            }
        }
    }
    let is_tracked = |index: usize| tracked.contains_key(records[index].id.as_str());
    let mut moved: BTreeMap<&str, Vec<(&Markup, Option<usize>)>> = BTreeMap::new();
    for (markup, found) in old_markups.iter().zip(&matched) {
        let settled = found.is_some_and(|index| {
            matches!(changes.held(&records[index].id), Some(Some(_))) || is_tracked(index)
        });
        if settled {
            continue;
        }
        let text = &old[markup.full.clone()];
        let start = if markup.full.end <= prefix {
            Some(markup.full.start)
        } else if markup.full.start >= old.len() - suffix {
            Some(markup.full.start + new.len() - old.len())
        } else {
            None
        };
        match start.filter(|start| free.get(start) == Some(&text)) {
            Some(start) => {
                free.remove(&start);
                placed.extend(found.map(|index| (index, start)));
            }
            None => moved.entry(text).or_default().push((markup, *found)),
        }
    }
    // The recorded markers that their text alone does not place.
    let mut edited: Vec<(&Markup, usize)> = Vec::new();
    for (text, held) in moved {
        let starts: Vec<usize> = free
            .iter()
            .filter(|(_, other)| **other == text)
            .map(|(start, _)| *start)
            .collect();
        if starts.len() != held.len() {
            edited.extend(
                held.into_iter()
                    .filter_map(|(markup, found)| found.map(|index| (markup, index))),
            );
            continue;
        }
        for ((_, found), start) in held.into_iter().zip(starts) {
            free.remove(&start);
            placed.extend(found.map(|index| (index, start)));
        }
    }

    if !edited.is_empty() {
        let edits = textops::diff::diff(
            &old[prefix..old.len() - suffix],
            &new[prefix..new.len() - suffix],
        );
        // Where a boundary of `old` falls in `new`, or `None` when an edit replaced the text on
        // both sides of it. Text typed at a marker's start or end stays outside the marker.
        let carried_to = |at: usize, is_start: bool| {
            let mut mapped = at;
            for edit in &edits {
                let from = prefix + edit.anchor.offset;
                let to = from + edit.anchor.length;
                if from < at && at < to {
                    return None;
                }
                if to < at || (to == at && (is_start || from < at)) {
                    mapped = mapped + edit.replacement.len() - edit.anchor.length;
                }
            }
            Some(mapped)
        };
        for (markup, index) in edited {
            let (Some(start), Some(end)) = (
                carried_to(markup.full.start, true),
                carried_to(markup.full.end, false),
            ) else {
                continue;
            };
            let same_change = new_markups.iter().any(|other| {
                other.full == (start..end) && ChangeType::of(&other.kind) == records[index].kind
            });
            if same_change && free.remove(&start).is_some() {
                placed.push((index, start));
            }
        }
    }

    let document = textops::Document::new(new);
    for (index, start) in placed {
        let record = records[index];
        let Some(markup) = new_markups.iter().find(|markup| markup.full.start == start) else {
            continue;
        };
        let text = &new[markup.full.clone()];
        if start != record.anchor.offset || text != record.anchor.text_snapshot {
            carried.insert(record.id.clone(), Anchor::new(&document, start, text.len()));
        }
    }
    carried
}

/// The lengths of the text `old` and `new` share at their start and, past that, at their end.
fn unchanged_ends(old: &str, new: &str) -> (usize, usize) {
    let mut prefix = old
        .bytes()
        .zip(new.bytes())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(prefix) {
        prefix -= 1;
    }
    let mut suffix = old[prefix..]
        .bytes()
        .rev()
        .zip(new[prefix..].bytes().rev())
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) {
        suffix -= 1;
    }
    (prefix, suffix)
}

/// The `outcome` that saving `content` implies for each record (TD-1 amendment #92 (4)), where
/// `None` is a stored `null`. A record left out keeps its stored value: its marker was already
/// gone and this buffer never decided it.
pub fn implied_outcomes(
    content: &str,
    records: &[&ChangeRecord],
    changes: &BufferChanges,
) -> BTreeMap<String, Option<Outcome>> {
    let state = liveness(content, records, |record| match changes.held(&record.id) {
        Some(decision) => decision.is_none(),
        None => record.decided().is_none(),
    });
    records
        .iter()
        .filter_map(|record| {
            let held = changes.held(&record.id);
            let implied = if held == Some(None) || state.live.contains(record.id.as_str()) {
                None
            } else {
                Some(Outcome::from(held??))
            };
            Some((record.id.clone(), implied))
        })
        .collect()
}

/// The deterministic reduction of observed `ChangeRecord`s to the current
/// per-change-id attribution state (test-plan-style fold, issue #46: "fold
/// deterministic").
///
/// Unlike `store::comments::Fold` — which resolves *causal* cross-author event
/// chains (create/reply/resolve linked by `parent_id`) — this fold has no threading
/// structure: each record is already the complete attribution for one change id, so
/// resolving a batch is a flat last-write-wins reduction. Records are ordered by
/// `(updated_at, id)` before folding (never observation/arrival order), so the
/// result is independent of how records were batched across `apply` calls or what
/// order they arrived in — the same determinism guarantee TD-4's single-writer
/// last-write-wins semantics requires, made explicit and testable here.
///
/// `Fold` re-derives `changes` from its *full* observed record history on every
/// `apply`, exactly as `store::comments::Fold` does — which is what makes
/// `fold(prefix)` then `apply(rest)` equal `fold(all)` hold by construction.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fold {
    records: Vec<ChangeRecord>,
    pub changes: BTreeMap<String, ChangeRecord>,
}

impl Fold {
    pub fn new() -> Fold {
        Fold::default()
    }

    /// Fold a batch of newly observed records into this state, on top of everything
    /// already observed. The order records arrive across `apply` calls (or within a
    /// single call) never affects the result.
    pub fn apply<I: IntoIterator<Item = ChangeRecord>>(&mut self, new_records: I) {
        self.records.extend(new_records);
        self.changes = derive(&self.records);
    }
}

/// One-shot fold of a full record set. Equivalent to `Fold::new()` then `apply`.
pub fn fold<I: IntoIterator<Item = ChangeRecord>>(records: I) -> Fold {
    let mut state = Fold::new();
    state.apply(records);
    state
}

/// Derive the current per-id attribution map from a full set of observed records,
/// deterministically. Multiple records for the same id resolve to the one with the
/// greatest `(updated_at, id)` — last-write-wins (TD-4/D19); `id` only breaks ties
/// between *different* ids sorting adjacently, since a genuine tie on the same id
/// (identical `updated_at`) cannot arise from a single writer.
fn derive(records: &[ChangeRecord]) -> BTreeMap<String, ChangeRecord> {
    let mut ordered: Vec<&ChangeRecord> = records.iter().collect();
    ordered.sort_by(|a, b| (a.updated_at, a.id.as_str()).cmp(&(b.updated_at, b.id.as_str())));

    let mut changes = BTreeMap::new();
    for record in ordered {
        changes.insert(record.id.clone(), record.clone());
    }
    changes
}

#[cfg(test)]
mod carried_anchor_tests {
    use super::*;

    fn record(text: &str, offset: usize, length: usize) -> ChangeRecord {
        ChangeRecord {
            schema_version: SCHEMA_VERSION,
            id: "chg-1".to_string(),
            kind: ChangeType::Insertion,
            author: AGENT_AUTHOR.to_string(),
            anchor: Anchor::new(&textops::Document::new(text), offset, length),
            created_at: 1,
            updated_at: 1,
            group: None,
            change_set: None,
            note: None,
            outcome: None,
        }
    }

    /// A write that no editor tracked positions for.
    fn carry(old: &str, new: &str, held: &ChangeRecord) -> BTreeMap<String, Anchor> {
        let (changes, tracked) = (BufferChanges::default(), BTreeMap::new());
        carried_anchors(old, new, &[held], &changes, &tracked, &[])
    }

    #[test]
    fn an_anchor_follows_its_marker_past_edits_that_share_a_leading_byte() {
        // `é` and `è` differ only in their second byte, so the shared ends stop inside a character.
        let (old, new) = ("é {++a++} é", "è {++a++} è");
        let held = record(old, 3, 7);
        assert!(carry(old, new, &held).is_empty());

        let longer = "éè {++a++} é";
        let carried = carry(old, longer, &held);
        assert_eq!(carried["chg-1"].offset, longer.find('{').unwrap());
    }

    #[test]
    fn an_anchor_keeps_up_with_a_marker_edited_inside_while_text_is_typed_around_it() {
        let old = "{++blue++}";
        let held = record(old, 0, old.len());
        for new in ["é {++bluest++} é", "é{++red++}é"] {
            let carried = carry(old, new, &held);
            let start = new.find('{').unwrap();
            let marker = &new[start..new.rfind('}').unwrap() + 1];
            assert_eq!(carried["chg-1"].offset, start);
            assert_eq!(carried["chg-1"].text_snapshot, marker);
        }

        // A marker of another kind left in its place is not the change.
        let other = "{--blue--}";
        assert!(carry(old, other, &held).is_empty());
    }

    #[test]
    fn a_record_that_did_not_join_the_old_text_is_not_moved() {
        let old = "{++a++} {++a++}";
        let stale = record(old, 1, 7);
        let new = format!("more {old}");
        assert!(carry(old, &new, &stale).is_empty());
    }
}

#[cfg(test)]
mod schema_tests {
    use super::*;

    fn doc() -> textops::Document {
        textops::Document::new("The quick fox jumps.")
    }

    fn record(id: &str, updated_at: i64) -> ChangeRecord {
        ChangeRecord {
            schema_version: SCHEMA_VERSION,
            id: id.to_string(),
            kind: ChangeType::Insertion,
            author: "claude-code".to_string(),
            anchor: Anchor::new(&doc(), 4, 5),
            created_at: 100,
            updated_at,
            group: Some("g1".to_string()),
            change_set: Some("cs1".to_string()),
            note: Some("tightened the verb".to_string()),
            outcome: None,
        }
    }

    #[test]
    fn change_record_round_trips_through_json() {
        let rec = record("c1", 100);
        let json = serde_json::to_string(&rec).unwrap();
        let back: ChangeRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, rec);
    }

    #[test]
    fn change_record_round_trips_with_optional_fields_absent() {
        let mut rec = record("c1", 100);
        rec.group = None;
        rec.change_set = None;
        rec.note = None;
        let json = serde_json::to_string(&rec).unwrap();
        let back: ChangeRecord = serde_json::from_str(&json).unwrap();
        assert_eq!(back, rec);
    }

    #[test]
    fn every_change_type_round_trips_through_json() {
        for kind in [
            ChangeType::Insertion,
            ChangeType::Deletion,
            ChangeType::Substitution,
        ] {
            let mut rec = record("c1", 100);
            rec.kind = kind;
            let json = serde_json::to_string(&rec).unwrap();
            let back: ChangeRecord = serde_json::from_str(&json).unwrap();
            assert_eq!(back.kind, kind);
        }
    }

    #[test]
    fn change_type_serializes_as_the_documented_snake_case_tag() {
        // The wire shape is part of the sidecar contract (TD-4/FR-X-8) — pin the
        // exact tag strings so a future refactor can't silently rename them.
        assert_eq!(
            serde_json::to_string(&ChangeType::Insertion).unwrap(),
            "\"insertion\""
        );
        assert_eq!(
            serde_json::to_string(&ChangeType::Deletion).unwrap(),
            "\"deletion\""
        );
        assert_eq!(
            serde_json::to_string(&ChangeType::Substitution).unwrap(),
            "\"substitution\""
        );
    }
}

#[cfg(test)]
mod conformance_tests {
    // Binds this module's wire shape to the *published* contract (FR-X-8, P1-13):
    // every `ChangeRecord` this module can produce must validate against
    // `docs/formats/sidecar/change-record.schema.json`.
    use super::*;
    use crate::store::schema::{is_valid, Schema};

    fn doc() -> textops::Document {
        textops::Document::new("The quick fox jumps.")
    }

    fn record(kind: ChangeType) -> ChangeRecord {
        ChangeRecord {
            schema_version: SCHEMA_VERSION,
            id: "c1".to_string(),
            kind,
            author: "claude-code".to_string(),
            anchor: Anchor::new(&doc(), 4, 5),
            created_at: 100,
            updated_at: 200,
            group: Some("g1".to_string()),
            change_set: Some("cs1".to_string()),
            note: Some("tightened the verb".to_string()),
            outcome: None,
        }
    }

    fn valid(rec: &ChangeRecord) -> bool {
        is_valid(Schema::ChangeRecord, &serde_json::to_value(rec).unwrap())
    }

    #[test]
    fn every_change_type_conforms_to_the_published_schema() {
        for kind in [
            ChangeType::Insertion,
            ChangeType::Deletion,
            ChangeType::Substitution,
        ] {
            assert!(valid(&record(kind)));
        }
    }

    #[test]
    fn every_stored_outcome_conforms_to_the_schema_and_keeps_null_apart_from_absent() {
        for outcome in [
            None,
            Some(None),
            Some(Some(Outcome::Accepted)),
            Some(Some(Outcome::Rejected)),
        ] {
            let mut rec = record(ChangeType::Insertion);
            rec.outcome = outcome;
            assert!(valid(&rec));
            let json = serde_json::to_string(&rec).unwrap();
            let back: ChangeRecord = serde_json::from_str(&json).unwrap();
            assert_eq!(back.outcome, outcome);
        }
    }

    #[test]
    fn a_record_with_optional_fields_absent_conforms_to_the_published_schema() {
        let mut rec = record(ChangeType::Insertion);
        rec.group = None;
        rec.change_set = None;
        rec.note = None;
        assert!(valid(&rec));
    }

    #[test]
    fn a_record_missing_its_anchor_is_rejected() {
        let mut value = serde_json::to_value(record(ChangeType::Insertion)).unwrap();
        value.as_object_mut().unwrap().remove("anchor");
        assert!(!is_valid(Schema::ChangeRecord, &value));
    }

    #[test]
    fn a_record_with_an_unrecognized_kind_is_rejected() {
        let mut value = serde_json::to_value(record(ChangeType::Insertion)).unwrap();
        value["kind"] = serde_json::json!("rewrite");
        assert!(!is_valid(Schema::ChangeRecord, &value));
    }
}

#[cfg(test)]
mod fold_tests {
    use super::*;

    fn doc() -> textops::Document {
        textops::Document::new("The quick fox jumps.")
    }

    fn record(
        id: &str,
        kind: ChangeType,
        author: &str,
        created_at: i64,
        updated_at: i64,
    ) -> ChangeRecord {
        ChangeRecord {
            schema_version: SCHEMA_VERSION,
            id: id.to_string(),
            kind,
            author: author.to_string(),
            anchor: Anchor::new(&doc(), 4, 5),
            created_at,
            updated_at,
            group: None,
            change_set: None,
            note: None,
            outcome: None,
        }
    }

    #[test]
    fn a_single_record_appears_in_the_fold_under_its_id() {
        let state = fold([record("c1", ChangeType::Insertion, "alice", 0, 0)]);
        assert_eq!(state.changes.len(), 1);
        assert_eq!(state.changes["c1"].author, "alice");
    }

    #[test]
    fn distinct_ids_all_survive_the_fold() {
        let state = fold([
            record("c1", ChangeType::Insertion, "alice", 0, 0),
            record("c2", ChangeType::Deletion, "claude-code", 1, 1),
        ]);
        assert_eq!(state.changes.len(), 2);
        assert_eq!(state.changes["c1"].kind, ChangeType::Insertion);
        assert_eq!(state.changes["c2"].kind, ChangeType::Deletion);
    }

    #[test]
    fn a_later_update_wins_over_an_earlier_one_for_the_same_id() {
        // Same change id amended later (e.g. re-grouped or re-noted) — the record
        // with the greater `updated_at` wins, regardless of arrival order.
        let earlier = record("c1", ChangeType::Insertion, "alice", 0, 10);
        let mut later = record("c1", ChangeType::Insertion, "alice", 0, 20);
        later.note = Some("amended".to_string());

        let forward = fold([earlier.clone(), later.clone()]);
        let backward = fold([later.clone(), earlier.clone()]);

        assert_eq!(forward.changes["c1"].note.as_deref(), Some("amended"));
        assert_eq!(forward.changes, backward.changes);
    }

    #[test]
    fn identical_updated_at_across_different_ids_breaks_ties_deterministically_by_id() {
        // Not a same-id conflict (single-writer precludes that) — just pins that the
        // sort key is well-defined and order-stable when two different changes share
        // a millisecond, so the fold never depends on input order in that case.
        let forward = fold([
            record("c2", ChangeType::Deletion, "bob", 5, 5),
            record("c1", ChangeType::Insertion, "alice", 5, 5),
        ]);
        let backward = fold([
            record("c1", ChangeType::Insertion, "alice", 5, 5),
            record("c2", ChangeType::Deletion, "bob", 5, 5),
        ]);
        assert_eq!(forward.changes, backward.changes);
    }

    #[test]
    fn folding_a_prefix_then_the_rest_matches_folding_everything_at_once() {
        let all = vec![
            record("c1", ChangeType::Insertion, "alice", 0, 0),
            record("c2", ChangeType::Deletion, "claude-code", 1, 1),
            record("c1", ChangeType::Insertion, "alice", 0, 5), // amends c1
        ];

        let mut incremental = Fold::new();
        incremental.apply(all[..2].to_vec());
        incremental.apply(all[2..].to_vec());

        let direct = fold(all);
        assert_eq!(incremental.changes, direct.changes);
    }

    #[test]
    fn empty_input_folds_to_an_empty_map() {
        let state = fold(Vec::<ChangeRecord>::new());
        assert!(state.changes.is_empty());
    }
}

#[cfg(test)]
mod fold_properties {
    use super::*;
    use proptest::prelude::*;

    /// A generated record's shape: which of a small fixed set of change ids it
    /// belongs to, and a *globally unique* `updated_at` (assigned by `to_records`
    /// from each element's position) — so records can collide on id (exercising
    /// last-write-wins) but never on `(id, updated_at)` together, which is the one
    /// case a single writer can't produce (see `derive`'s doc comment).
    fn raw_record() -> impl Strategy<Value = (usize, ChangeType, usize)> {
        (
            0usize..4, // id index — small range forces id collisions
            prop_oneof![
                Just(ChangeType::Insertion),
                Just(ChangeType::Deletion),
                Just(ChangeType::Substitution),
            ],
            0usize..3, // author index
        )
    }

    fn to_records(raw: Vec<(usize, ChangeType, usize)>) -> Vec<ChangeRecord> {
        let doc = textops::Document::new("The quick fox jumps.");
        raw.into_iter()
            .enumerate()
            .map(|(idx, (id_idx, kind, author_idx))| ChangeRecord {
                schema_version: SCHEMA_VERSION,
                id: format!("c{id_idx}"),
                kind,
                author: format!("author{author_idx}"),
                anchor: Anchor::new(&doc, 0, 3),
                created_at: 0,
                updated_at: idx as i64, // unique per record — see raw_record's doc comment
                group: None,
                change_set: None,
                note: None,
                outcome: None,
            })
            .collect()
    }

    proptest! {
        // fold never panics on arbitrary (including heavily id-colliding) input.
        #[test]
        fn prop_fold_never_panics_on_arbitrary_records(raw in prop::collection::vec(raw_record(), 0..16)) {
            let records = to_records(raw);
            let _ = fold(records);
        }

        // Determinism: a fixed multiset of records folds to the same result
        // regardless of arrival order.
        #[test]
        fn prop_fold_is_independent_of_input_order(
            raw in prop::collection::vec(raw_record(), 0..16),
            seed in 0u64..10_000,
        ) {
            let records = to_records(raw);
            let original = fold(records.clone()).changes;

            let mut shuffled = records.clone();
            let len = shuffled.len();
            if len > 1 {
                for i in (1..len).rev() {
                    let j = ((seed as usize).wrapping_add(i * 2654435761)) % (i + 1);
                    shuffled.swap(i, j);
                }
            }
            let reordered = fold(shuffled).changes;
            prop_assert_eq!(original, reordered);
        }

        // Incremental-sync invariant: folding a prefix, then continuing with the
        // rest, always equals folding everything in one shot, at any split point.
        #[test]
        fn prop_incremental_fold_matches_one_shot_fold(
            raw in prop::collection::vec(raw_record(), 0..16),
            split_seed in 0usize..17,
        ) {
            let records = to_records(raw);
            let split = if records.is_empty() { 0 } else { split_seed % (records.len() + 1) };
            let (prefix, rest) = records.split_at(split);

            let mut incremental = Fold::new();
            incremental.apply(prefix.to_vec());
            incremental.apply(rest.to_vec());

            let direct = fold(records.clone());
            prop_assert_eq!(incremental.changes, direct.changes);
        }

        // Last-write-wins: for every id present, the winning record is the one with
        // the greatest `updated_at` among all records sharing that id — never any
        // other.
        #[test]
        fn prop_winner_per_id_has_the_maximum_updated_at(raw in prop::collection::vec(raw_record(), 1..16)) {
            let records = to_records(raw);
            let state = fold(records.clone());
            for (id, winner) in &state.changes {
                let max_updated_at = records
                    .iter()
                    .filter(|r| &r.id == id)
                    .map(|r| r.updated_at)
                    .max()
                    .unwrap();
                prop_assert_eq!(winner.updated_at, max_updated_at);
            }
        }
    }
}
