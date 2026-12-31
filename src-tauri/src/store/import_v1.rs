// ABOUTME: D22 importer — reads v1 `.comments/`/`.track-changes/` sidecars and emits
// ABOUTME: synthetic TD-4 `CommentEvent`/`ChangeRecord`s, counted-invariant (test-plan §3).

//! The D22 migration importer (functional-spec D22; TD-4: "D22 migration = importer
//! emitting synthetic events").
//!
//! v1 stored comments as a flat, already-resolved array (`.comments/<encoded>.json`
//! — one JSON array of `Comment`, mutated in place) and track-changes as a single
//! attribution object (`.track-changes/<encoded>.json`). The rewrite's sidecar
//! contract (TD-4, `docs/formats/sidecar/`) is different in kind, not just shape:
//! comments are an **append-only causal event log** (`store::comments`) folded into
//! thread state, and track-changes is a **last-write-wins record map**
//! (`store::changes`) keyed by change id. This module bridges the two: it reads the
//! old flat state and synthesizes the events/records the new format would have
//! produced, one v1 record at a time.
//!
//! # Scope: emits and (via [`run_v1_upgrade`]) persists
//!
//! Per TD-4 the *pure* half of this module's job stops at emitting synthetic
//! values — writing them under `.emend/comments/<doc-id>/<author>.jsonl` /
//! `.emend/changes/<doc-id>.json` is the sidecar store service's job
//! (`docs/formats/sidecar/README.md`), and `<doc-id>` is a **UUID minted into
//! `.emend/docs.json`** (`docs-map.schema.json`), not a hash this module can
//! compute on its own. [`run_v1_upgrade`] is the P2a-10 wiring that wraps
//! `migrate_comments`/`migrate_changes` with a `store::service::SidecarStore` to
//! do exactly that: decode each legacy sidecar's encoded filename back to a
//! project-relative path, mint/reuse that document's UUID, persist the converted
//! events/records through the store's normal append path, and finally retire the
//! legacy directories ([`mark_legacy_sidecars_migrated`]) once every document has
//! been attempted. A store write that fails leaves the legacy directories in place,
//! so a later open tries again. Opening a project runs this ([`upgrade_on_open`]).
//!
//! An interrupted upgrade is finished by running it again: comment events the log already holds
//! are not appended twice, and a legacy directory is read only while its `.v1-migrated` name is
//! free. A sidecar whose name decodes to a path outside the project is left unread and reported.
//! While a symbolic or hard link stands where the upgrade would write, it writes nothing
//! (FR-ED-1).
//! The disk-facing pieces that don't depend on doc identity
//! ([`read_v1_comments`]/[`read_v1_track_changes`], including the
//! truncated/corrupt-JSON ugly case) remain usable standalone for a caller that
//! wants finer-grained control than the one-shot project upgrade.
//!
//! # Counted invariants (test-plan §3)
//!
//! Every v1 record lands in exactly one bucket, so "in" always equals the sum of
//! "out" buckets — nothing is silently dropped:
//! - **Comments:** every v1 comment becomes exactly one event (`Create` for a root
//!   comment, `Reply` for one with a `parent_id`); every `resolved: true` comment
//!   additionally emits one synthetic `Resolve`. `threads_in == creates_out`,
//!   `replies_in == replies_out`, `resolutions_in == resolves_out`, always — anchor
//!   resolution failure does not drop the event (`Create.anchor` is optional in the
//!   new schema); an orphaned comment's `Create` keeps the v1 quote and offsets in an
//!   anchor that names no document revision, and records the quote in
//!   [`CommentMigration::orphans`] for the "orphan list manually verified once"
//!   acceptance criterion.
//! - **Track changes:** `ChangeRecord.anchor` is *not* optional (the new schema has
//!   no anchorless change), so a v1 change whose CriticMarkup marker can no longer
//!   be found in the live document cannot become a `ChangeRecord` at all — it is
//!   still *counted*, via [`ChangeMigration::orphans`], so `changes_in ==
//!   records_out + orphans_out`.
//!
//! # Anchor resolution (D17/TD-6 reuse, not reinvention)
//!
//! v1 comments carry `start_offset`/`end_offset` plus the exact quoted
//! `text_snapshot` — no captured context. v1's editor counted UTF-16 code units,
//! possibly over LF text without the byte-order mark, so those readings of an offset
//! are tried before a byte reading ([`v1_offset_starts`]). Resolution tries, in order:
//! 1. **The quote at the stored offset**, in any of those readings and either line ending.
//! 2. **The quote's only occurrence** in the document, wherever it now is.
//! 3. When the quote does not occur as written, [`textops::Anchor::fuzzy_reanchor`]
//!    (D17/P1-5b) with empty context, accepted only if the words equal the quote's
//!    (a rewrapped paragraph).
//! 4. Otherwise — the quote is gone, or occurs more than once away from its offset — a
//!    **counted orphan** (D17's "never guess" rule). A reader places such an anchor only
//!    where the quote occurs exactly once ([`is_unplaced`]), never on similar text.
//!
//! Track-changes anchors have no stored snapshot at all in v1 (only
//! `start_offset` — "the actual change content lives in the markdown as
//! CriticMarkup; this stores attribution … only"), so resolution instead pairs the
//! changes with the document's live CriticMarkup markers. Text edited above a marker
//! moves it, and may move another marker onto its stored offset, but does not reorder
//! markers. So changes and markers are paired in document order, kind for kind, as
//! many as can be. Of those pairings the likeliest is the one that needs text edited
//! in the fewest places, counting none for text that shrank where a change is now
//! gone, and then the one that moves the fewest changes. Where the likeliest pairings
//! disagree about a change, it is an orphan.
//!
//! # Mixed-vintage v1 input
//!
//! v1's own comment schema grew optional fields over its lifetime (GitHub-review
//! linkage, secondary line/col anchors — see the legacy `comments/types.rs`
//! `test_backward_compat_*` tests). This module's v1 structs deliberately model
//! only the fields the new schema can represent; serde's default "ignore unknown
//! JSON keys" behavior means a directory holding sidecar files written by
//! different v1 vintages (some with those fields, some without) is transparently
//! tolerated without any explicit compatibility branching.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use uuid::Uuid;

use crate::commands::path_confine::confine;
use crate::store::changes::SCHEMA_VERSION as CHANGE_SCHEMA_VERSION;
use crate::store::changes::{ChangeRecord, ChangeType};
use crate::store::comments::{CommentEvent, EventKind, SCHEMA_VERSION as COMMENT_SCHEMA_VERSION};
use crate::store::service::{SidecarError, SidecarStore};
use textops::{Anchor, Document, ReAnchor, Revision};

// --- v1 wire shapes (read-only; mirrors `legacy/v1`'s `comments`/`track_changes` modules) ---

/// One row of a v1 `.comments/<encoded-path>.json` array. v1 comments are already
/// *resolved* state (a flat list mutated in place), not an event log — this
/// module's job is to synthesize the events that would have produced this state.
#[derive(Debug, Clone, Deserialize)]
pub struct V1Comment {
    pub id: String,
    pub range: Option<V1TextRange>,
    pub author: String,
    pub content: String,
    pub created_at: String,
    #[serde(default)]
    pub resolved: bool,
    pub parent_id: Option<String>,
}

/// v1's anchor shape — offsets plus the quoted text, no captured context.
#[derive(Debug, Clone, Deserialize)]
pub struct V1TextRange {
    pub start_offset: usize,
    pub end_offset: usize,
    pub text_snapshot: String,
}

/// The whole `.track-changes/<encoded-path>.json` sidecar (v1's
/// `TrackChangesMetadata`). `tracking_enabled` has no analogue in the new schema
/// (tracking is a live document operation, not sidecar state) and is intentionally
/// dropped.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V1TrackChangesMetadata {
    #[serde(default)]
    pub changes: Vec<V1ChangeEntry>,
}

/// One v1 `ChangeMetadataEntry` — attribution only; the change's *content* lives in
/// the document's CriticMarkup, so there is no length or quoted text to read here.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct V1ChangeEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub change_type: V1ChangeType,
    #[serde(deserialize_with = "change_offset")]
    pub start_offset: usize,
    pub author: String,
    pub timestamp: String,
    #[serde(default)]
    pub group_id: Option<String>,
}

/// Reads a change's offset, refusing one past any document's end: it marks the file as damaged,
/// and the pairing arithmetic ([`likeliest_pairs`]) has no room for it. A comment's offsets need
/// no limit, because its quote places it.
fn change_offset<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<usize, D::Error> {
    u32::deserialize(deserializer).map(|offset| offset as usize)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum V1ChangeType {
    Insertion,
    Deletion,
    Substitution,
}

impl From<V1ChangeType> for ChangeType {
    fn from(kind: V1ChangeType) -> ChangeType {
        match kind {
            V1ChangeType::Insertion => ChangeType::Insertion,
            V1ChangeType::Deletion => ChangeType::Deletion,
            V1ChangeType::Substitution => ChangeType::Substitution,
        }
    }
}

/// A v1 record whose anchor could not be resolved against the live document — kept
/// so nothing is silently dropped (D17's rule, reused): the original quote (where
/// one exists) is preserved for the one-time manual orphan review the acceptance
/// criteria call for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportOrphan {
    pub id: String,
    pub quote: String,
}

// --- timestamp conversion ----------------------------------------------------

/// v1 wrote `created_at`/`timestamp` as `chrono::Utc::now().to_rfc3339()`; the new
/// schema wants milliseconds since the epoch. An unparsable timestamp (corrupt
/// data) falls back to `0` rather than dropping the record — the counted-invariant
/// guarantee (every input lands in exactly one output bucket) must hold even for
/// malformed timestamps, and `0` sorts first deterministically, same on every run.
fn parse_v1_timestamp(raw: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(raw)
        .map(|dt| dt.timestamp_millis())
        .unwrap_or(0)
}

// --- anchor resolution ---------------------------------------------------------

enum CommentAnchorResolution {
    Resolved(Anchor),
    Orphan { quote: String },
}

/// Resolve a v1 comment's anchor against the live document (§ module docs). `doc:
/// None` means the target document could not be read at all (moved, deleted, or
/// unreadable) — every anchored comment in that file is a counted orphan.
///
/// Takes an already-built [`Document`] (rather than raw text) so a caller
/// resolving many comments against the same file builds it once, not once per
/// comment.
fn resolve_comment_anchor(doc: Option<&Document>, range: &V1TextRange) -> CommentAnchorResolution {
    let Some(doc) = doc else {
        return CommentAnchorResolution::Orphan {
            quote: range.text_snapshot.clone(),
        };
    };
    let text = doc.text();

    let forms = line_ending_forms(&range.text_snapshot);

    for start in v1_offset_starts(text, range.start_offset) {
        if let Some(form) = forms.iter().find(|form| text[start..].starts_with(*form)) {
            let (start, length) = whole_line_ending(text, start, form.len());
            return CommentAnchorResolution::Resolved(Anchor::new(doc, start, length));
        }
    }

    let found = occurrences(text, &forms);
    match found.iter().next() {
        Some(&(start, length)) if found.len() == 1 => {
            return CommentAnchorResolution::Resolved(Anchor::new(doc, start, length));
        }
        Some(_) => {
            return CommentAnchorResolution::Orphan {
                quote: range.text_snapshot.clone(),
            };
        }
        None => {}
    }

    // The quote does not occur as written — fall back to fuzzy re-anchor on the snapshot alone
    // (D17/P1-5b; v1 never captured context, so both sides are empty here, which
    // `fuzzy_reanchor` treats as an always-truncated, safely-excluded side).
    let phantom = Anchor {
        offset: range.start_offset,
        length: range.end_offset.saturating_sub(range.start_offset),
        text_snapshot: range.text_snapshot.clone(),
        context_before: String::new(),
        context_after: String::new(),
        base_revision: doc.revision(),
    };
    match phantom.fuzzy_reanchor(text, doc.revision()) {
        ReAnchor::Anchored(anchor)
            if anchor
                .text_snapshot
                .split_whitespace()
                .eq(range.text_snapshot.split_whitespace()) =>
        {
            CommentAnchorResolution::Resolved(anchor)
        }
        _ => CommentAnchorResolution::Orphan {
            quote: range.text_snapshot.clone(),
        },
    }
}

/// The anchor an orphaned comment is logged with, so the log keeps what was quoted. Its revision
/// is derived from a text no markdown document holds (it starts with NUL), so a reader never
/// trusts the v1 offsets and always looks for the quote again (D17).
fn orphaned_anchor(range: &V1TextRange) -> Anchor {
    Anchor {
        offset: range.start_offset,
        length: range.end_offset.saturating_sub(range.start_offset),
        text_snapshot: range.text_snapshot.clone(),
        context_before: String::new(),
        context_after: String::new(),
        base_revision: orphan_revision(&range.text_snapshot),
    }
}

fn orphan_revision(quote: &str) -> Revision {
    Revision::of(&format!("\0v1-orphan:{quote}"))
}

/// Whether `anchor` is a comment the import could not place. Such an anchor holds no context, so
/// only the quote itself may place it ([`place_unique_quote`]).
pub fn is_unplaced(anchor: &Anchor) -> bool {
    anchor.base_revision == orphan_revision(&anchor.text_snapshot)
}

/// An anchor on `quote`'s only occurrence in `doc`, in either line ending.
pub fn place_unique_quote(doc: &Document, quote: &str) -> Option<Anchor> {
    let found = occurrences(doc.text(), &line_ending_forms(quote));
    let &(start, length) = found.iter().next()?;
    (found.len() == 1).then(|| Anchor::new(doc, start, length))
}

/// `quote` as written, with LF endings and with CRLF endings.
fn line_ending_forms(quote: &str) -> [String; 3] {
    let lf = quote.replace("\r\n", "\n");
    let crlf = lf.replace('\n', "\r\n");
    [quote.to_string(), lf, crlf]
}

/// The match at `start`, widened to take in the CR where it begins on the LF of a CRLF, so it
/// never splits a line ending and one passage is one match whichever form found it.
fn whole_line_ending(text: &str, start: usize, length: usize) -> (usize, usize) {
    if text[start..].starts_with('\n') && text[..start].ends_with('\r') {
        (start - 1, length + 1)
    } else {
        (start, length)
    }
}

/// Every place any of `forms` occurs in `text`, overlapping ones included, as `(start, length)`.
fn occurrences(text: &str, forms: &[String]) -> BTreeSet<(usize, usize)> {
    let mut found = BTreeSet::new();
    for form in forms {
        let Some(first) = form.chars().next() else {
            continue;
        };
        let mut from = 0;
        while let Some(at) = text[from..].find(form.as_str()) {
            found.insert(whole_line_ending(text, from + at, form.len()));
            from += at + first.len_utf8();
        }
    }
    found
}

/// The byte positions a v1 offset may name, most likely first: UTF-16 code units over LF text,
/// UTF-16 code units over the text as it is, then bytes.
fn v1_offset_starts(text: &str, offset: usize) -> Vec<usize> {
    [
        utf16_position(text, offset, true),
        utf16_position(text, offset, false),
        text.is_char_boundary(offset).then_some(offset),
    ]
    .into_iter()
    .flatten()
    .collect()
}

/// The byte position `units` UTF-16 code units past any byte-order mark, counting CRLF as one
/// unit when `crlf_is_one`.
fn utf16_position(text: &str, units: usize, crlf_is_one: bool) -> Option<usize> {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let skipped = text.len() - body.len();
    let mut seen = 0;
    for (at, character) in body.char_indices() {
        if seen == units {
            return Some(skipped + at);
        }
        if crlf_is_one && character == '\r' && body[at + 1..].starts_with('\n') {
            continue;
        }
        seen += character.len_utf16();
    }
    (seen == units).then_some(text.len())
}

/// The live marker each of `changes` is recorded against, in the order of `changes` (§ module
/// docs — v1 stored no snapshot or length for a change, only its offset). `None` is a counted
/// orphan. No marker is given to two changes.
fn match_change_markers<'a>(
    changes: &[V1ChangeEntry],
    text: &str,
    markers: &'a [textops::Markup],
) -> Vec<Option<&'a textops::Markup>> {
    let mut by_offset: Vec<usize> = (0..changes.len()).collect();
    by_offset.sort_by_key(|&at| changes[at].start_offset);
    let recorded: Vec<&V1ChangeEntry> = by_offset.iter().map(|&at| &changes[at]).collect();

    let readings =
        marker_offsets(text, markers).map(|offsets| likeliest_pairs(&recorded, markers, &offsets));
    let fewest = readings.iter().map(|(edits, _)| *edits).min();

    // The pairs any likeliest reading holds, by their place in the alignment.
    let mut held: Vec<BTreeSet<(usize, usize)>> = Vec::new();
    for (edits, pairs) in &readings {
        if Some(*edits) == fewest {
            held.resize(pairs.len(), BTreeSet::new());
            for (place, found) in held.iter_mut().zip(pairs) {
                place.extend(found);
            }
        }
    }

    let mut matched = vec![None; changes.len()];
    for place in held {
        if let (1, Some(&(change, marker))) = (place.len(), place.first()) {
            matched[by_offset[change]] = Some(&markers[marker]);
        }
    }
    matched
}

/// Where each marker starts, as each kind of v1 offset would count it ([`v1_offset_starts`]).
fn marker_offsets(text: &str, markers: &[textops::Markup]) -> [Vec<usize>; 3] {
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let skipped = text.len() - body.len();
    let before = |marker: &textops::Markup| &body[..marker.full.start - skipped];
    let units = |marker| before(marker).encode_utf16().count();
    [
        markers
            .iter()
            .map(|marker| units(marker) - before(marker).matches("\r\n").count())
            .collect(),
        markers.iter().map(units).collect(),
        markers.iter().map(|marker| marker.full.start).collect(),
    ]
}

/// What a pairing of changes with markers says was edited since v1 recorded them. Less is
/// likelier: first the places text must have been edited, then the changes that have moved.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
struct Edits {
    places: usize,
    moved: usize,
}

impl std::ops::Add for Edits {
    type Output = Edits;

    fn add(self, other: Edits) -> Edits {
        Edits {
            places: self.places + other.places,
            moved: self.moved + other.moved,
        }
    }
}

/// What it takes for the change at `index` to now be `shift` past its offset, when the change
/// paired before it is at `previous` (its index and shift). A shift that differs needs an edit of
/// its own, unless text shrank where a change between them was accepted or rejected.
fn edits_between(previous: Option<(usize, isize)>, index: usize, shift: isize) -> Edits {
    let (next, before) = previous.map_or((0, 0), |(at, shift)| (at + 1, shift));
    let resolved = shift < before && index > next;
    Edits {
        places: usize::from(shift != before && !resolved),
        moved: usize::from(shift != 0),
    }
}

/// The likeliest ways to pair `recorded` (in offset order) with `markers` of the same kind, keeping
/// document order and pairing as many as can be: the edits they assume, and for each place in the
/// alignment every `(change, marker)` one of them puts there.
fn likeliest_pairs(
    recorded: &[&V1ChangeEntry],
    markers: &[textops::Markup],
    offsets: &[usize],
) -> (Edits, Vec<Vec<(usize, usize)>>) {
    let (changes, found) = (recorded.len(), markers.len());
    let same = |change: usize, marker: usize| {
        recorded[change].change_type == marker_change_type(&markers[marker])
    };
    // The most pairs possible among the first `c` changes and `m` markers, and among the rest.
    let mut head = vec![vec![0; found + 1]; changes + 1];
    let mut tail = head.clone();
    for c in 0..changes {
        for m in 0..found {
            head[c + 1][m + 1] = if same(c, m) {
                head[c][m] + 1
            } else {
                head[c][m + 1].max(head[c + 1][m])
            };
        }
    }
    for c in (0..changes).rev() {
        for m in (0..found).rev() {
            tail[c][m] = if same(c, m) {
                tail[c + 1][m + 1] + 1
            } else {
                tail[c + 1][m].max(tail[c][m + 1])
            };
        }
    }

    // Every pair some largest alignment holds, by its place in that alignment.
    let mut places: Vec<Vec<(usize, usize)>> = vec![Vec::new(); tail[0][0]];
    for c in 0..changes {
        for m in 0..found {
            if same(c, m) && head[c][m] + 1 + tail[c + 1][m + 1] == tail[0][0] {
                places[head[c][m]].push((c, m));
            }
        }
    }

    let shift = |(c, m): (usize, usize)| offsets[m] as isize - recorded[c].start_offset as isize;
    let step = |from: (usize, usize), to: (usize, usize)| {
        edits_between(Some((from.0, shift(from))), to.0, shift(to))
    };
    let follows = |from: (usize, usize), to: (usize, usize)| from.0 < to.0 && from.1 < to.1;

    // The fewest edits from the start up to each pair, and from each pair to the end.
    let mut up_to: Vec<Vec<Edits>> = Vec::with_capacity(places.len());
    for (place, pairs) in places.iter().enumerate() {
        let costs = pairs.iter().map(|&pair| match place.checked_sub(1) {
            None => edits_between(None, pair.0, shift(pair)),
            Some(last) => places[last]
                .iter()
                .zip(&up_to[last])
                .filter(|(&from, _)| follows(from, pair))
                .map(|(&from, &cost)| cost + step(from, pair))
                .min()
                .unwrap_or_default(),
        });
        let costs = costs.collect();
        up_to.push(costs);
    }
    let mut onward: Vec<Vec<Edits>> = vec![Vec::new(); places.len()];
    for (place, pairs) in places.iter().enumerate().rev() {
        let costs = pairs.iter().map(|&pair| {
            places.get(place + 1).map_or_else(Edits::default, |next| {
                next.iter()
                    .zip(&onward[place + 1])
                    .filter(|(&to, _)| follows(pair, to))
                    .map(|(&to, &cost)| step(pair, to) + cost)
                    .min()
                    .unwrap_or_default()
            })
        });
        onward[place] = costs.collect();
    }

    let fewest = up_to
        .last()
        .and_then(|costs| costs.iter().copied().min())
        .unwrap_or_default();
    for (place, pairs) in places.iter_mut().enumerate() {
        let mut costs = up_to[place].iter().zip(&onward[place]);
        pairs.retain(|_| {
            costs
                .next()
                .is_some_and(|(&before, &after)| before + after == fewest)
        });
    }
    (fewest, places)
}

fn marker_change_type(marker: &textops::Markup) -> V1ChangeType {
    match marker.kind {
        textops::MarkupKind::Insertion { .. } => V1ChangeType::Insertion,
        textops::MarkupKind::Deletion { .. } => V1ChangeType::Deletion,
        textops::MarkupKind::Substitution { .. } => V1ChangeType::Substitution,
    }
}

/// Best-effort quote for an orphaned track-change: up to 40 bytes of live text at
/// `start_offset`, char-boundary safe. Empty if the offset is out of bounds or the
/// document is unavailable — v1 stored no independent snapshot for changes, so
/// this is strictly weaker evidence than a comment orphan's preserved quote,
/// documented as a known v1-format limitation.
fn best_effort_change_quote(doc_text: Option<&str>, start_offset: usize) -> String {
    let Some(text) = doc_text else {
        return String::new();
    };
    if start_offset >= text.len() || !text.is_char_boundary(start_offset) {
        return String::new();
    }
    let end = ceil_within(text, (start_offset + 40).min(text.len()));
    text[start_offset..end].to_string()
}

fn ceil_within(text: &str, mut index: usize) -> usize {
    while index < text.len() && !text.is_char_boundary(index) {
        index += 1;
    }
    index
}

// --- comments migration --------------------------------------------------------

/// Counted-invariant tallies for one v1 `.comments/` file's migration (test-plan
/// §3: "old threads/replies/resolutions … in = events out"). `creates_out`/
/// `replies_out`/`resolves_out` equal `threads_in`/`replies_in`/`resolutions_in`
/// unconditionally, by construction — see the module docs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CommentMigrationCounts {
    pub threads_in: usize,
    pub replies_in: usize,
    pub resolutions_in: usize,
    pub creates_out: usize,
    pub replies_out: usize,
    pub resolves_out: usize,
    pub anchors_resolved: usize,
    pub anchors_orphaned: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CommentMigration {
    pub events: Vec<CommentEvent>,
    pub counts: CommentMigrationCounts,
    pub orphans: Vec<ImportOrphan>,
}

/// Synthesize TD-4 `CommentEvent`s for one v1 `.comments/` file's worth of
/// comments (§ module docs for the counted-invariant contract). `doc_text` is the
/// live text of the document these comments were anchored to, if it could be
/// read.
pub fn migrate_comments(comments: &[V1Comment], doc_text: Option<&str>) -> CommentMigration {
    let mut events = Vec::new();
    let mut orphans = Vec::new();
    let mut counts = CommentMigrationCounts::default();
    // Built once per file, not once per comment — `resolve_comment_anchor` takes
    // the shared `Document` rather than raw text.
    let doc = doc_text.map(Document::new);

    for comment in comments {
        let timestamp = parse_v1_timestamp(&comment.created_at);

        match &comment.parent_id {
            None => {
                counts.threads_in += 1;
                let anchor = comment.range.as_ref().map(|range| {
                    match resolve_comment_anchor(doc.as_ref(), range) {
                        CommentAnchorResolution::Resolved(anchor) => {
                            counts.anchors_resolved += 1;
                            anchor
                        }
                        CommentAnchorResolution::Orphan { quote } => {
                            counts.anchors_orphaned += 1;
                            orphans.push(ImportOrphan {
                                id: comment.id.clone(),
                                quote,
                            });
                            orphaned_anchor(range)
                        }
                    }
                });
                events.push(CommentEvent {
                    schema_version: COMMENT_SCHEMA_VERSION,
                    id: comment.id.clone(),
                    parent_id: None,
                    author: comment.author.clone(),
                    timestamp,
                    kind: EventKind::Create {
                        anchor,
                        body: comment.content.clone(),
                        severity: None,
                        skill: None,
                        workflow_run: None,
                    },
                });
                counts.creates_out += 1;
            }
            Some(parent_id) => {
                counts.replies_in += 1;
                events.push(CommentEvent {
                    schema_version: COMMENT_SCHEMA_VERSION,
                    id: comment.id.clone(),
                    parent_id: Some(parent_id.clone()),
                    author: comment.author.clone(),
                    timestamp,
                    kind: EventKind::Reply {
                        body: comment.content.clone(),
                        defense: false,
                        published: false,
                        run_id: None,
                    },
                });
                counts.replies_out += 1;
            }
        }

        if comment.resolved {
            counts.resolutions_in += 1;
            events.push(CommentEvent {
                schema_version: COMMENT_SCHEMA_VERSION,
                id: format!("{}::v1-resolved", comment.id),
                parent_id: Some(comment.id.clone()),
                author: comment.author.clone(),
                timestamp,
                kind: EventKind::Resolve,
            });
            counts.resolves_out += 1;
        }
    }

    CommentMigration {
        events,
        counts,
        orphans,
    }
}

// --- track-changes migration ----------------------------------------------------

/// Counted-invariant tallies for one v1 `.track-changes/` file's migration:
/// `changes_in == records_out + orphaned_out`, always (§ module docs).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeMigrationCounts {
    pub changes_in: usize,
    pub records_out: usize,
    pub orphaned_out: usize,
}

#[derive(Debug, Clone, Default)]
pub struct ChangeMigration {
    pub records: Vec<ChangeRecord>,
    pub counts: ChangeMigrationCounts,
    pub orphans: Vec<ImportOrphan>,
}

/// Synthesize TD-4 `ChangeRecord`s for one v1 `.track-changes/` file's worth of
/// pending changes (§ module docs). `doc_text` is the live text of the document
/// these changes' CriticMarkup markers live in, if it could be read.
pub fn migrate_changes(
    metadata: &V1TrackChangesMetadata,
    doc_text: Option<&str>,
) -> ChangeMigration {
    let mut records = Vec::new();
    let mut orphans = Vec::new();
    // Built/parsed once per file, not once per change entry.
    let doc = doc_text.map(Document::new);
    let markers: Vec<textops::Markup> = doc_text.map(textops::parse).unwrap_or_default();

    let matched = match_change_markers(&metadata.changes, doc_text.unwrap_or_default(), &markers);

    for (entry, marker) in metadata.changes.iter().zip(matched) {
        let anchor = doc.as_ref().zip(marker).map(|(doc, marker)| {
            Anchor::new(doc, marker.full.start, marker.full.end - marker.full.start)
        });
        match anchor {
            Some(anchor) => {
                let timestamp = parse_v1_timestamp(&entry.timestamp);
                records.push(ChangeRecord {
                    schema_version: CHANGE_SCHEMA_VERSION,
                    id: entry.id.clone(),
                    kind: entry.change_type.into(),
                    author: entry.author.clone(),
                    anchor,
                    created_at: timestamp,
                    updated_at: timestamp,
                    group: entry.group_id.clone(),
                    change_set: None,
                    note: None,
                    outcome: None,
                });
            }
            None => orphans.push(ImportOrphan {
                id: entry.id.clone(),
                quote: best_effort_change_quote(doc_text, entry.start_offset),
            }),
        }
    }

    let counts = ChangeMigrationCounts {
        changes_in: metadata.changes.len(),
        records_out: records.len(),
        orphaned_out: orphans.len(),
    };

    ChangeMigration {
        records,
        counts,
        orphans,
    }
}

// --- reading real v1 sidecar files ----------------------------------------------

/// A failure reading or parsing a v1 sidecar file — never a panic, per the
/// "truncated/corrupt JSON" ugly case (test-plan §3): a caller migrating many
/// files can catch this per file and continue with the rest.
#[derive(Debug)]
pub enum ImportError {
    Io {
        path: PathBuf,
        source: io::Error,
    },
    CorruptJson {
        path: PathBuf,
        source: serde_json::Error,
    },
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ImportError::Io { path, source } => {
                write!(f, "failed to read v1 sidecar {}: {source}", path.display())
            }
            ImportError::CorruptJson { path, source } => {
                write!(f, "corrupt v1 sidecar JSON at {}: {source}", path.display())
            }
        }
    }
}

impl std::error::Error for ImportError {}

/// Read and parse one v1 `.comments/<encoded-path>.json` file. Corrupt or
/// truncated JSON is a defined `Err`, never a panic.
pub fn read_v1_comments(path: &Path) -> Result<Vec<V1Comment>, ImportError> {
    let content = fs::read_to_string(path).map_err(|e| ImportError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    serde_json::from_str(&content).map_err(|e| ImportError::CorruptJson {
        path: path.to_path_buf(),
        source: e,
    })
}

/// Read and parse one v1 `.track-changes/<encoded-path>.json` file. Corrupt or
/// truncated JSON is a defined `Err`, never a panic.
pub fn read_v1_track_changes(path: &Path) -> Result<V1TrackChangesMetadata, ImportError> {
    let content = fs::read_to_string(path).map_err(|e| ImportError::Io {
        path: path.to_path_buf(),
        source: e,
    })?;
    serde_json::from_str(&content).map_err(|e| ImportError::CorruptJson {
        path: path.to_path_buf(),
        source: e,
    })
}

/// The legacy sidecar directories D22 reads from, paired with the name each is
/// retired to once a caller has durably persisted its converted output.
const LEGACY_DIRS: [(&str, &str); 2] = [
    (".comments", ".comments.v1-migrated"),
    (".track-changes", ".track-changes.v1-migrated"),
];

/// Retires the v1 sidecar directories by renaming them aside, atomically and
/// idempotently — the "defined old-file disposition" half of the D22 upgrade
/// (test-plan §3). Old data is never deleted (renamed, not removed), so a botched
/// upgrade is always recoverable by hand.
///
/// Callers must invoke this **only after** durably persisting this module's
/// converted output — this function has no way to verify that itself, since it
/// doesn't know the new format's storage location (§ module docs: doc-hash/UUID
/// minting is P2a-10's job). Idempotent: if `<dir>.v1-migrated` already exists,
/// that directory is left untouched and `<dir>` is not renamed again — the second
/// (and every subsequent) call on an already-migrated project is a no-op, matching
/// D22's "at most a one-time upgrade" contract. A project with no legacy sidecars
/// at all (never used v1, or already fully migrated) is likewise a no-op.
pub fn mark_legacy_sidecars_migrated(repo_root: &Path) -> io::Result<()> {
    for (old, migrated) in LEGACY_DIRS {
        if let Some(old_path) = unmigrated_dir(repo_root, old, migrated) {
            fs::rename(&old_path, repo_root.join(migrated))?;
        }
    }
    Ok(())
}

// --- persisting: the P2a-10 project-wide upgrade --------------------------------

/// Reverses a v1 sidecar filename's path encoding (`legacy/v1`'s `comments/storage.rs` and
/// `track_changes/storage.rs`, both: `file_path.replace('\\', "/").replace('/', "__")`) to
/// recover the project-relative path a `.comments/<encoded>.json`/`.track-changes/<encoded>.json`
/// sidecar belongs to. Lossy exactly where v1's own encoding was lossy (a real path segment
/// containing a literal `__`) — not a limitation this module introduces.
pub fn decode_v1_sidecar_stem(stem: &str) -> String {
    stem.replace("__", "/")
}

/// Brings a project's version 1 comments and tracked changes in as it is opened (D22). A failure
/// never stops the open (FR-X-5): each file that could not be imported, or the reason none could,
/// is written to `diagnostics`.
pub fn upgrade_on_open(repo_root: &Path, mut diagnostics: impl io::Write) {
    // A diagnostic that cannot be written has nowhere else to go.
    match run_v1_upgrade(&SidecarStore::new(repo_root), repo_root) {
        Ok(summary) => {
            for file in summary.failed_files {
                let _ = writeln!(
                    diagnostics,
                    "Emend could not import the version 1 file {}",
                    file.display()
                );
            }
        }
        Err(error) => {
            let _ = writeln!(
                diagnostics,
                "Emend could not import the version 1 data in {}: {error}",
                repo_root.display()
            );
        }
    }
}

/// Tallies for one project-wide [`run_v1_upgrade`] (test-plan §3's counted-invariant discipline,
/// extended to the project level). `failed_files` names any legacy sidecar this run could not
/// read/parse/persist, or refused because its name decodes to a path outside the project — never
/// silently dropped; migration continues past a single bad file rather than aborting the whole
/// project (D22's per-file resilience). `comment_events_already_imported` counts events an
/// interrupted earlier run had logged.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct V1UpgradeSummary {
    pub documents_migrated: usize,
    pub comment_events_written: usize,
    pub comment_events_already_imported: usize,
    pub change_records_written: usize,
    pub comment_orphans: usize,
    pub change_orphans: usize,
    pub failed_files: Vec<PathBuf>,
}

/// The one-shot, project-wide D22 upgrade: migrates every v1 `.comments/`/`.track-changes/`
/// sidecar still to be imported under `repo_root` into `store`, then retires the legacy
/// directories (idempotent — see [`mark_legacy_sidecars_migrated`]). A project with nothing to
/// import is a no-op returning an empty summary. Running it again after an interruption completes
/// it without logging any comment event twice.
///
/// For each distinct encoded stem found in either legacy directory: decodes it back to a
/// project-relative path, refuses it unless that path is confined to the project (§3.5), mints or
/// reuses that document's UUID (`SidecarStore::get_or_mint_for_path` — TD §3.2b), reads the live
/// document text if present (for anchor resolution, § module docs), converts and persists its
/// comments (if any) and its tracked changes (if any) through the store, and counts the result.
/// Legacy directories are retired **after** every document has been attempted, unless the store
/// failed a write, which a later run may complete. A file that cannot be read or parsed does not
/// keep them: retiring renames aside and never deletes, so it stays recoverable by hand.
pub fn run_v1_upgrade(store: &SidecarStore, repo_root: &Path) -> io::Result<V1UpgradeSummary> {
    let mut summary = V1UpgradeSummary::default();

    let [comments_dir, changes_dir] =
        LEGACY_DIRS.map(|(old, migrated)| unmigrated_dir(repo_root, old, migrated));
    let mut store_failed = false;
    let linked = sidecar_outputs_hold_a_link(&repo_root.join(".emend"));

    for stem in legacy_sidecar_stems([&comments_dir, &changes_dir])? {
        let sidecar_in = |dir: &Option<PathBuf>| {
            dir.as_ref()
                .map(|dir| dir.join(format!("{stem}.json")))
                // A link that leads nowhere is still a file to report.
                .filter(|file| file.symlink_metadata().is_ok())
        };
        let comments_path = sidecar_in(&comments_dir);
        let changes_path = sidecar_in(&changes_dir);

        let path = decode_v1_sidecar_stem(&stem);
        let importable = confine(repo_root, &path).ok().filter(|_| !linked);
        let registered = importable.and_then(|document| {
            let doc_id = store.get_or_mint_for_path(&path);
            store_failed |= doc_id.is_err();
            Some((document, doc_id.ok()?))
        });
        let Some((document, doc_id)) = registered else {
            summary
                .failed_files
                .extend([comments_path, changes_path].into_iter().flatten());
            continue;
        };
        let doc_text = fs::read_to_string(document).ok();

        if let Some(comments_path) = comments_path {
            match read_v1_comments(&comments_path) {
                Ok(comments) => {
                    let migration = migrate_comments(&comments, doc_text.as_deref());
                    summary.comment_orphans += migration.orphans.len();
                    if persist_comment_events(store, doc_id, &migration.events, &mut summary)
                        .is_err()
                    {
                        store_failed = true;
                        summary.failed_files.push(comments_path);
                    }
                }
                Err(_) => summary.failed_files.push(comments_path),
            }
        }

        if let Some(changes_path) = changes_path {
            match read_v1_track_changes(&changes_path) {
                Ok(metadata) => {
                    let migration = migrate_changes(&metadata, doc_text.as_deref());
                    summary.change_orphans += migration.orphans.len();
                    match store.append_change_records(doc_id, &migration.records) {
                        Ok(()) => summary.change_records_written += migration.records.len(),
                        Err(_) => {
                            store_failed = true;
                            summary.failed_files.push(changes_path);
                        }
                    }
                }
                Err(_) => summary.failed_files.push(changes_path),
            }
        }

        summary.documents_migrated += 1;
    }

    if !store_failed && !linked {
        mark_legacy_sidecars_migrated(repo_root)?;
    }
    Ok(summary)
}

/// Whether a write of the upgrade could follow a link out of Emend's own files, and so into a
/// document: a symbolic link, or a file that has another name. A project can bring links with it.
/// What cannot be examined counts as one.
fn sidecar_outputs_hold_a_link(emend: &Path) -> bool {
    fn holds_a_link(path: &Path) -> io::Result<bool> {
        let kind = path.symlink_metadata()?.file_type();
        if kind.is_dir() {
            for entry in fs::read_dir(path)? {
                if holds_a_link(&entry?.path())? {
                    return Ok(true);
                }
            }
        }
        Ok(kind.is_symlink() || (kind.is_file() && name_count(path)? > 1))
    }
    let absent_or = |found: io::Result<bool>| {
        found.unwrap_or_else(|error| error.kind() != io::ErrorKind::NotFound)
    };
    absent_or(emend.symlink_metadata().map(|found| found.is_symlink()))
        || ["docs.json.tmp", "comments", "changes"]
            .iter()
            .any(|output| absent_or(holds_a_link(&emend.join(output))))
}

/// How many names (hard links) the file at `path` has.
#[cfg(unix)]
fn name_count(path: &Path) -> io::Result<u64> {
    use std::os::unix::fs::MetadataExt;
    Ok(path.symlink_metadata()?.nlink())
}

/// How many names (hard links) the file at `path` has.
#[cfg(windows)]
fn name_count(path: &Path) -> io::Result<u64> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };

    let file = fs::File::open(path)?;
    // SAFETY: the structure is plain integers, for which all zeroes is a value.
    let mut information: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    // SAFETY: the handle is open for the whole call, and `information` is a valid place to write.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut information) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(information.nNumberOfLinks.into())
}

/// Appends the events `doc_id`'s log does not already hold, so a run that follows an interrupted
/// one logs each event once.
fn persist_comment_events(
    store: &SidecarStore,
    doc_id: Uuid,
    events: &[CommentEvent],
    summary: &mut V1UpgradeSummary,
) -> Result<(), SidecarError> {
    let transaction = store.comment_transaction();
    let logged = transaction.comment_event_ids(doc_id)?;
    for event in events {
        if logged.contains(&event.id) {
            summary.comment_events_already_imported += 1;
        } else {
            transaction.append_comment_event(doc_id, event)?;
            summary.comment_events_written += 1;
        }
    }
    Ok(())
}

/// The legacy directory `old`, while it is still to be imported. Once `migrated` exists the
/// one-time upgrade of `old` is done (D22), whatever has appeared under that name since.
fn unmigrated_dir(repo_root: &Path, old: &str, migrated: &str) -> Option<PathBuf> {
    let old_path = repo_root.join(old);
    (old_path.exists() && !repo_root.join(migrated).exists()).then_some(old_path)
}

/// Every distinct encoded sidecar stem present in any of `dirs`, sorted for deterministic run
/// order (`BTreeSet`) — a document with sidecars in both directories appears exactly once.
fn legacy_sidecar_stems(dirs: [&Option<PathBuf>; 2]) -> io::Result<Vec<String>> {
    let mut stems = BTreeSet::new();
    for dir in dirs.into_iter().flatten() {
        let named =
            |error: io::Error| io::Error::new(error.kind(), format!("{}: {error}", dir.display()));
        for entry in fs::read_dir(dir).map_err(named)? {
            let path = entry.map_err(named)?.path();
            if path.extension().and_then(|e| e.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    stems.insert(stem.to_string());
                }
            }
        }
    }
    Ok(stems.into_iter().collect())
}

#[cfg(test)]
mod comment_fixtures {
    use super::*;

    pub fn root(
        id: &str,
        author: &str,
        created_at: &str,
        resolved: bool,
        range: Option<V1TextRange>,
    ) -> V1Comment {
        V1Comment {
            id: id.to_string(),
            range,
            author: author.to_string(),
            content: format!("comment {id}"),
            created_at: created_at.to_string(),
            resolved,
            parent_id: None,
        }
    }

    pub fn reply(id: &str, parent_id: &str, author: &str, created_at: &str) -> V1Comment {
        V1Comment {
            id: id.to_string(),
            range: None,
            author: author.to_string(),
            content: format!("reply {id}"),
            created_at: created_at.to_string(),
            resolved: false,
            parent_id: Some(parent_id.to_string()),
        }
    }

    pub fn range(start: usize, end: usize, snapshot: &str) -> V1TextRange {
        V1TextRange {
            start_offset: start,
            end_offset: end,
            text_snapshot: snapshot.to_string(),
        }
    }
}

#[cfg(test)]
mod timestamp_tests {
    use super::*;

    #[test]
    fn a_valid_rfc3339_timestamp_converts_to_epoch_millis() {
        assert_eq!(parse_v1_timestamp("2025-02-12T10:00:00Z"), 1739354400000);
    }

    #[test]
    fn a_corrupt_timestamp_falls_back_to_epoch_zero_rather_than_dropping_the_record() {
        assert_eq!(parse_v1_timestamp("not-a-timestamp"), 0);
        assert_eq!(parse_v1_timestamp(""), 0);
    }
}

#[cfg(test)]
mod comment_anchor_resolution_tests {
    use super::*;

    #[test]
    fn an_exact_offset_and_snapshot_match_resolves() {
        let doc_text = "The quick brown fox jumps.";
        let range = comment_fixtures::range(4, 9, "quick");
        match resolve_comment_anchor(Some(&Document::new(doc_text)), &range) {
            CommentAnchorResolution::Resolved(anchor) => {
                assert_eq!(anchor.text_snapshot, "quick");
                assert_eq!(anchor.offset, 4);
            }
            CommentAnchorResolution::Orphan { .. } => panic!("exact match must resolve"),
        }
    }

    #[test]
    fn drifted_offsets_over_intact_text_recover_via_fuzzy_reanchor() {
        // Simulates the CRLF-era ugly case: v1's stored offsets no longer land on
        // the quoted text (line-ending normalization shifted everything), but the
        // quoted text itself is untouched and unique elsewhere in the document.
        let doc_text = "PREFIX_INSERTED_LATER The quick brown fox jumps.";
        let range = comment_fixtures::range(4, 9, "quick"); // stale offset, wrong slice at 4..9 here
        match resolve_comment_anchor(Some(&Document::new(doc_text)), &range) {
            CommentAnchorResolution::Resolved(anchor) => {
                assert_eq!(anchor.text_snapshot, "quick");
                assert_eq!(
                    &doc_text[anchor.offset..anchor.offset + anchor.length],
                    "quick"
                );
            }
            CommentAnchorResolution::Orphan { .. } => {
                panic!("intact text elsewhere must be recovered")
            }
        }
    }

    #[test]
    fn text_rewritten_away_is_a_counted_orphan_with_the_quote_preserved() {
        let doc_text = "Nothing here shares any words with the original at all.";
        let range = comment_fixtures::range(4, 9, "quick");
        match resolve_comment_anchor(Some(&Document::new(doc_text)), &range) {
            CommentAnchorResolution::Orphan { quote } => assert_eq!(quote, "quick"),
            CommentAnchorResolution::Resolved(_) => panic!("rewritten-away text must orphan"),
        }
    }

    #[test]
    fn a_repeated_quote_away_from_its_offset_is_an_orphan_not_a_guess() {
        let doc = Document::new("quick, then quick.");
        let range = comment_fixtures::range(3, 8, "quick");
        assert!(matches!(
            resolve_comment_anchor(Some(&doc), &range),
            CommentAnchorResolution::Orphan { .. }
        ));
    }

    #[test]
    fn a_missing_document_orphans_every_anchored_comment_with_its_quote() {
        let range = comment_fixtures::range(4, 9, "quick");
        match resolve_comment_anchor(None, &range) {
            CommentAnchorResolution::Orphan { quote } => assert_eq!(quote, "quick"),
            CommentAnchorResolution::Resolved(_) => panic!("no document to check against"),
        }
    }
}

#[cfg(test)]
mod change_anchor_resolution_tests {
    use super::*;

    fn insertion_at(start_offset: usize) -> V1ChangeEntry {
        V1ChangeEntry {
            id: "ch1".to_string(),
            change_type: V1ChangeType::Insertion,
            start_offset,
            author: "user".to_string(),
            timestamp: String::new(),
            group_id: None,
        }
    }

    fn matched_text(doc_text: &str, start_offset: usize) -> Option<&str> {
        let markers = textops::parse(doc_text);
        match_change_markers(&[insertion_at(start_offset)], doc_text, &markers)[0]
            .map(|marker| &doc_text[marker.full.clone()])
    }

    #[test]
    fn a_marker_starting_exactly_at_the_stored_offset_resolves() {
        assert_eq!(
            matched_text("before {++inserted++} after", 7),
            Some("{++inserted++}")
        );
    }

    #[test]
    fn no_marker_at_the_stored_offset_is_none() {
        assert_eq!(matched_text("no markup here at all", 3), None);
        assert_eq!(matched_text("a {--deleted--} b", 2), None);
    }

    #[test]
    fn more_markers_than_changes_away_from_the_offset_are_never_guessed_between() {
        assert_eq!(matched_text("{++one++} and {++two++}", 3), None);
    }

    #[test]
    fn a_change_takes_a_marker_only_where_the_likeliest_pairings_agree() {
        let changes = [insertion_at(0), insertion_at(10)];
        let matched = |doc_text: &str| {
            let markers = textops::parse(doc_text);
            match_change_markers(&changes, doc_text, &markers)
                .into_iter()
                .map(|marker| marker.map(|marker| doc_text[marker.full.clone()].to_string()))
                .collect::<Vec<_>>()
        };
        let one = Some("{++one++}".to_string());
        let two = Some("{++two++}".to_string());

        assert_eq!(
            matched("{++one++} {++two++} {++three++}"),
            [one.clone(), two]
        );
        assert_eq!(matched("{++one++} x {++two++} {++three++}"), [one, None]);
        // Ten characters typed above: the second change's offset now names the first's marker.
        assert_eq!(
            matched("xxxxxxxxxx{++one++} {++two++} {++three++}"),
            [None, None]
        );
    }

    #[test]
    fn a_marker_that_survives_keeps_its_change_whichever_other_is_gone() {
        // Recorded in `{++one++} {++three++} {++five++}`.
        let changes = [insertion_at(0), insertion_at(10), insertion_at(22)];
        for (doc_text, expected) in [
            ("one {++three++} {++five++}", [None, Some(4), Some(16)]),
            ("{++one++} three {++five++}", [Some(0), None, Some(16)]),
            ("{++one++} {++three++} five", [Some(0), Some(10), None]),
            ("xxxxxxxxx {++three++} five", [None, Some(10), None]),
        ] {
            let markers = textops::parse(doc_text);
            let starts: Vec<_> = match_change_markers(&changes, doc_text, &markers)
                .into_iter()
                .map(|marker| marker.map(|marker| marker.full.start))
                .collect();
            assert_eq!(starts, expected, "{doc_text:?}");
        }
    }

    #[test]
    fn a_missing_document_never_resolves() {
        let metadata = V1TrackChangesMetadata {
            changes: vec![insertion_at(0)],
        };
        assert!(migrate_changes(&metadata, None).records.is_empty());
    }

    #[test]
    fn best_effort_quote_takes_up_to_forty_bytes_at_the_offset() {
        let doc_text = "before {++inserted++} after";
        let quote = best_effort_change_quote(Some(doc_text), 7);
        assert_eq!(quote, "{++inserted++} after"); // whole remaining tail, under 40 bytes
    }

    #[test]
    fn best_effort_quote_is_empty_when_the_offset_is_out_of_bounds() {
        assert_eq!(best_effort_change_quote(Some("short"), 100), "");
        assert_eq!(best_effort_change_quote(None, 0), "");
    }
}

#[cfg(test)]
mod migrate_comments_tests {
    use super::*;

    #[test]
    fn a_root_comment_becomes_a_single_create_event() {
        let comments = vec![comment_fixtures::root(
            "c1",
            "user",
            "2025-01-01T00:00:00Z",
            false,
            None,
        )];
        let migration = migrate_comments(&comments, None);
        assert_eq!(migration.events.len(), 1);
        match &migration.events[0].kind {
            EventKind::Create { body, anchor, .. } => {
                assert_eq!(body, "comment c1");
                assert!(anchor.is_none());
            }
            other => panic!("expected Create, got {other:?}"),
        }
        assert_eq!(migration.counts.threads_in, 1);
        assert_eq!(migration.counts.creates_out, 1);
    }

    #[test]
    fn a_reply_becomes_a_single_reply_event_targeting_its_parent() {
        let comments = vec![
            comment_fixtures::root("c1", "user", "2025-01-01T00:00:00Z", false, None),
            comment_fixtures::reply("r1", "c1", "assistant", "2025-01-01T00:01:00Z"),
        ];
        let migration = migrate_comments(&comments, None);
        assert_eq!(migration.counts.threads_in, 1);
        assert_eq!(migration.counts.replies_in, 1);
        assert_eq!(migration.counts.creates_out, 1);
        assert_eq!(migration.counts.replies_out, 1);

        let fold = crate::store::comments::fold(migration.events.clone());
        let thread = fold.threads.get("c1").unwrap();
        assert_eq!(thread.replies.len(), 1);
        assert_eq!(thread.replies[0].author, "assistant");
    }

    #[test]
    fn a_resolved_comment_additionally_emits_a_resolve_event() {
        let comments = vec![comment_fixtures::root(
            "c1",
            "user",
            "2025-01-01T00:00:00Z",
            true,
            None,
        )];
        let migration = migrate_comments(&comments, None);
        assert_eq!(migration.counts.resolutions_in, 1);
        assert_eq!(migration.counts.resolves_out, 1);
        assert_eq!(migration.events.len(), 2); // Create + Resolve

        let fold = crate::store::comments::fold(migration.events.clone());
        assert!(fold.threads["c1"].resolved);
    }

    #[test]
    fn the_full_causal_chain_folds_correctly_after_migration() {
        let comments = vec![
            comment_fixtures::root("c1", "user", "2025-01-01T00:00:00Z", false, None),
            comment_fixtures::reply("r1", "c1", "assistant", "2025-01-01T00:01:00Z"),
            comment_fixtures::root("c2", "user", "2025-01-01T00:02:00Z", true, None),
        ];
        let migration = migrate_comments(&comments, None);
        assert_eq!(migration.counts.threads_in, 2);
        assert_eq!(migration.counts.replies_in, 1);
        assert_eq!(migration.counts.resolutions_in, 1);

        let fold = crate::store::comments::fold(migration.events);
        assert_eq!(fold.threads.len(), 2);
        assert!(!fold.threads["c1"].resolved);
        assert_eq!(fold.threads["c1"].replies.len(), 1);
        assert!(fold.threads["c2"].resolved);
    }

    #[test]
    fn an_anchored_comment_with_intact_text_resolves_and_is_counted() {
        let doc_text = "The quick brown fox jumps.";
        let range = comment_fixtures::range(4, 9, "quick");
        let comments = vec![comment_fixtures::root(
            "c1",
            "user",
            "2025-01-01T00:00:00Z",
            false,
            Some(range),
        )];
        let migration = migrate_comments(&comments, Some(doc_text));
        assert_eq!(migration.counts.anchors_resolved, 1);
        assert_eq!(migration.counts.anchors_orphaned, 0);
        assert!(migration.orphans.is_empty());
        match &migration.events[0].kind {
            EventKind::Create { anchor, .. } => {
                assert_eq!(anchor.as_ref().unwrap().text_snapshot, "quick");
            }
            other => panic!("expected Create, got {other:?}"),
        }
    }

    #[test]
    fn an_anchored_comment_whose_text_is_gone_is_a_counted_orphan_but_the_event_still_emits() {
        let doc_text = "Completely different text sharing nothing with the quote.";
        let range = comment_fixtures::range(4, 9, "quick");
        let comments = vec![comment_fixtures::root(
            "c1",
            "user",
            "2025-01-01T00:00:00Z",
            false,
            Some(range),
        )];
        let migration = migrate_comments(&comments, Some(doc_text));
        assert_eq!(migration.counts.anchors_orphaned, 1);
        assert_eq!(migration.orphans.len(), 1);
        assert_eq!(migration.orphans[0].id, "c1");
        assert_eq!(migration.orphans[0].quote, "quick");
        // The event is still emitted (comment anchors are optional) — counted, never dropped.
        assert_eq!(migration.counts.creates_out, 1);
        match &migration.events[0].kind {
            EventKind::Create { anchor, .. } => {
                assert_eq!(anchor.as_ref().unwrap().text_snapshot, "quick");
            }
            other => panic!("expected Create, got {other:?}"),
        }
    }

    #[test]
    fn migrating_the_same_input_twice_is_byte_identical_re_run() {
        let doc_text = "The quick brown fox jumps.";
        let range = comment_fixtures::range(4, 9, "quick");
        let comments = vec![
            comment_fixtures::root("c1", "user", "2025-01-01T00:00:00Z", true, Some(range)),
            comment_fixtures::reply("r1", "c1", "assistant", "2025-01-01T00:01:00Z"),
        ];
        let first = migrate_comments(&comments, Some(doc_text));
        let second = migrate_comments(&comments, Some(doc_text));
        let first_bytes: Vec<Vec<u8>> = first
            .events
            .iter()
            .map(|e| serde_json::to_vec(e).unwrap())
            .collect();
        let second_bytes: Vec<Vec<u8>> = second
            .events
            .iter()
            .map(|e| serde_json::to_vec(e).unwrap())
            .collect();
        assert_eq!(first_bytes, second_bytes);
        assert_eq!(first.counts, second.counts);
    }

    #[test]
    fn every_v1_comment_lands_in_exactly_one_bucket_counted_invariant() {
        let doc_text = "The quick brown fox jumps.";
        let comments = vec![
            comment_fixtures::root(
                "c1",
                "user",
                "2025-01-01T00:00:00Z",
                true,
                Some(comment_fixtures::range(4, 9, "quick")),
            ),
            comment_fixtures::root(
                "c2",
                "user",
                "2025-01-01T00:01:00Z",
                false,
                Some(comment_fixtures::range(0, 100, "out of bounds")),
            ),
            comment_fixtures::reply("r1", "c1", "assistant", "2025-01-01T00:02:00Z"),
        ];
        let migration = migrate_comments(&comments, Some(doc_text));
        assert_eq!(migration.counts.creates_out, migration.counts.threads_in);
        assert_eq!(migration.counts.replies_out, migration.counts.replies_in);
        assert_eq!(
            migration.counts.resolves_out,
            migration.counts.resolutions_in
        );
        assert_eq!(
            migration.counts.anchors_resolved + migration.counts.anchors_orphaned,
            2
        );
    }
}

#[cfg(test)]
mod migrate_changes_tests {
    use super::*;

    fn entry(id: &str, kind: V1ChangeType, start_offset: usize) -> V1ChangeEntry {
        V1ChangeEntry {
            id: id.to_string(),
            change_type: kind,
            start_offset,
            author: "user".to_string(),
            timestamp: "2025-01-01T00:00:00Z".to_string(),
            group_id: None,
        }
    }

    #[test]
    fn a_change_whose_marker_still_exists_becomes_a_change_record() {
        let doc_text = "before {++inserted++} after";
        let metadata = V1TrackChangesMetadata {
            changes: vec![entry("ch1", V1ChangeType::Insertion, 7)],
        };
        let migration = migrate_changes(&metadata, Some(doc_text));
        assert_eq!(migration.counts.changes_in, 1);
        assert_eq!(migration.counts.records_out, 1);
        assert_eq!(migration.counts.orphaned_out, 0);
        assert_eq!(migration.records[0].kind, ChangeType::Insertion);
        assert_eq!(migration.records[0].author, "user");
    }

    #[test]
    fn a_change_whose_marker_is_gone_is_a_counted_orphan_not_a_record() {
        let doc_text = "the marker was accepted and no longer exists here";
        let metadata = V1TrackChangesMetadata {
            changes: vec![entry("ch1", V1ChangeType::Deletion, 4)],
        };
        let migration = migrate_changes(&metadata, Some(doc_text));
        assert_eq!(migration.counts.changes_in, 1);
        assert_eq!(migration.counts.records_out, 0);
        assert_eq!(migration.counts.orphaned_out, 1);
        assert_eq!(migration.orphans[0].id, "ch1");
    }

    #[test]
    fn every_v1_change_lands_in_exactly_one_bucket_counted_invariant() {
        let doc_text = "before {++inserted++} after {--deleted--} tail";
        let deletion_offset = doc_text.find("{--deleted--}").unwrap();
        let metadata = V1TrackChangesMetadata {
            changes: vec![
                entry("ch1", V1ChangeType::Insertion, 7),
                entry("ch2", V1ChangeType::Deletion, deletion_offset),
                entry("ch3", V1ChangeType::Substitution, 999), // no marker there
            ],
        };
        let migration = migrate_changes(&metadata, Some(doc_text));
        assert_eq!(
            migration.counts.records_out + migration.counts.orphaned_out,
            migration.counts.changes_in
        );
        assert_eq!(migration.counts.records_out, 2);
        assert_eq!(migration.counts.orphaned_out, 1);
    }

    #[test]
    fn migrating_the_same_input_twice_is_byte_identical_re_run() {
        let doc_text = "before {++inserted++} after";
        let metadata = V1TrackChangesMetadata {
            changes: vec![entry("ch1", V1ChangeType::Insertion, 7)],
        };
        let first = migrate_changes(&metadata, Some(doc_text));
        let second = migrate_changes(&metadata, Some(doc_text));
        let first_bytes: Vec<Vec<u8>> = first
            .records
            .iter()
            .map(|r| serde_json::to_vec(r).unwrap())
            .collect();
        let second_bytes: Vec<Vec<u8>> = second
            .records
            .iter()
            .map(|r| serde_json::to_vec(r).unwrap())
            .collect();
        assert_eq!(first_bytes, second_bytes);
    }
}

#[cfg(test)]
mod wire_format_tests {
    use super::*;

    #[test]
    fn a_realistic_v1_comments_file_deserializes() {
        // As actually written by v1 (`comments/storage.rs`'s `save_comments`),
        // including fields this module doesn't model (github/publish-status) —
        // the "mixed old+new" ugly case: unknown keys are silently ignored.
        let json = r#"[
            {
                "id": "c1",
                "file_path": "docs/README.md",
                "range": { "start_offset": 10, "end_offset": 25, "text_snapshot": "some selected text", "start_line": 3, "start_col": 5 },
                "author": "user",
                "content": "This paragraph needs work.",
                "created_at": "2025-02-12T10:00:00Z",
                "resolved": false,
                "parent_id": null,
                "source": "local",
                "publish_status": "draft"
            },
            {
                "id": "c2",
                "file_path": "docs/README.md",
                "range": null,
                "author": "assistant",
                "content": "General feedback.",
                "created_at": "2025-02-12T11:00:00Z",
                "resolved": true,
                "parent_id": null
            }
        ]"#;
        let comments: Vec<V1Comment> = serde_json::from_str(json).unwrap();
        assert_eq!(comments.len(), 2);
        assert_eq!(
            comments[0].range.as_ref().unwrap().text_snapshot,
            "some selected text"
        );
        assert!(comments[1].resolved);
    }

    #[test]
    fn a_realistic_v1_track_changes_file_deserializes() {
        let json = r#"{
            "trackingEnabled": true,
            "changes": [
                { "id": "ch1", "type": "insertion", "startOffset": 42, "author": "CJ", "authorType": "human", "timestamp": "2026-04-04T00:00:00Z", "groupId": "g1", "resolved": false }
            ]
        }"#;
        let metadata: V1TrackChangesMetadata = serde_json::from_str(json).unwrap();
        assert_eq!(metadata.changes.len(), 1);
        assert_eq!(metadata.changes[0].id, "ch1");
        assert_eq!(metadata.changes[0].change_type, V1ChangeType::Insertion);
        assert_eq!(metadata.changes[0].group_id.as_deref(), Some("g1"));
    }

    #[test]
    fn a_v1_track_changes_file_missing_the_changes_key_defaults_to_empty() {
        let json = r#"{ "trackingEnabled": false }"#;
        let metadata: V1TrackChangesMetadata = serde_json::from_str(json).unwrap();
        assert!(metadata.changes.is_empty());
    }
}

#[cfg(test)]
mod file_reading_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn read_v1_comments_parses_a_valid_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("doc.json");
        fs::write(&path, r#"[{"id":"c1","range":null,"author":"user","content":"hi","created_at":"2025-01-01T00:00:00Z","resolved":false,"parent_id":null}]"#).unwrap();
        let comments = read_v1_comments(&path).unwrap();
        assert_eq!(comments.len(), 1);
    }

    #[test]
    fn read_v1_comments_reports_truncated_json_as_a_defined_error_not_a_panic() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("truncated.json");
        fs::write(&path, r#"[{"id":"c1","range":null,"author":"user"#).unwrap();
        match read_v1_comments(&path) {
            Err(ImportError::CorruptJson { .. }) => {}
            other => panic!("expected CorruptJson, got {other:?}"),
        }
    }

    #[test]
    fn read_v1_comments_reports_a_missing_file_as_a_defined_io_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("nonexistent.json");
        match read_v1_comments(&path) {
            Err(ImportError::Io { .. }) => {}
            other => panic!("expected Io, got {other:?}"),
        }
    }

    #[test]
    fn read_v1_track_changes_parses_a_valid_file() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("doc.json");
        fs::write(&path, r#"{"trackingEnabled":true,"changes":[]}"#).unwrap();
        let metadata = read_v1_track_changes(&path).unwrap();
        assert!(metadata.changes.is_empty());
    }

    #[test]
    fn read_v1_track_changes_reports_corrupt_json_as_a_defined_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("corrupt.json");
        fs::write(&path, "{not json at all").unwrap();
        match read_v1_track_changes(&path) {
            Err(ImportError::CorruptJson { .. }) => {}
            other => panic!("expected CorruptJson, got {other:?}"),
        }
    }
}

#[cfg(test)]
mod disposition_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn legacy_sidecar_dirs_are_renamed_aside() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::create_dir(dir.path().join(".track-changes")).unwrap();
        fs::write(dir.path().join(".comments/doc.json"), "[]").unwrap();

        mark_legacy_sidecars_migrated(dir.path()).unwrap();

        assert!(!dir.path().join(".comments").exists());
        assert!(!dir.path().join(".track-changes").exists());
        assert!(dir.path().join(".comments.v1-migrated/doc.json").exists());
        assert!(dir.path().join(".track-changes.v1-migrated").exists());
    }

    #[test]
    fn a_project_with_no_legacy_sidecars_is_a_no_op() {
        let dir = TempDir::new().unwrap();
        mark_legacy_sidecars_migrated(dir.path()).unwrap();
        assert!(!dir.path().join(".comments.v1-migrated").exists());
    }

    #[test]
    fn re_running_after_a_completed_migration_is_idempotent() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(dir.path().join(".comments/doc.json"), "[]").unwrap();

        mark_legacy_sidecars_migrated(dir.path()).unwrap();
        assert!(dir.path().join(".comments.v1-migrated/doc.json").exists());

        // Second call: `.comments` is already gone, `.v1-migrated` already exists —
        // must not error and must leave the migrated directory exactly as it was.
        mark_legacy_sidecars_migrated(dir.path()).unwrap();
        assert!(dir.path().join(".comments.v1-migrated/doc.json").exists());
    }

    #[test]
    fn a_stray_new_comments_dir_alongside_an_already_migrated_one_is_left_alone() {
        // Mixed old+new: a fresh `.comments` reappeared after migration already
        // completed (e.g. a second, older backup restored over it). The already-
        // migrated data must not be clobbered by a second rename.
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments.v1-migrated")).unwrap();
        fs::write(dir.path().join(".comments.v1-migrated/original.json"), "[]").unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(dir.path().join(".comments/stray.json"), "[]").unwrap();

        mark_legacy_sidecars_migrated(dir.path()).unwrap();

        assert!(dir
            .path()
            .join(".comments.v1-migrated/original.json")
            .exists());
        assert!(dir.path().join(".comments/stray.json").exists());
    }
}

#[cfg(test)]
mod decode_stem_tests {
    use super::*;

    #[test]
    fn a_flat_filename_decodes_unchanged() {
        assert_eq!(decode_v1_sidecar_stem("readme.md"), "readme.md");
    }

    #[test]
    fn double_underscore_separators_decode_to_slashes() {
        assert_eq!(
            decode_v1_sidecar_stem("chapters__01-the-well.md"),
            "chapters/01-the-well.md"
        );
        assert_eq!(decode_v1_sidecar_stem("a__b__c.md"), "a/b/c.md");
    }
}

#[cfg(test)]
mod run_v1_upgrade_tests {
    use super::*;
    use std::path::Component;
    use tempfile::TempDir;

    fn v1_comment(id: &str, text: &str) -> String {
        format!(
            r#"[{{"id":"{id}","range":{{"start_offset":0,"end_offset":{len},"text_snapshot":"{text}"}},"author":"user","content":"note on {id}","created_at":"2025-01-01T00:00:00Z","resolved":false,"parent_id":null}}]"#,
            len = text.len()
        )
    }

    fn v1_track_changes(id: &str, start_offset: usize) -> String {
        format!(
            r#"{{"trackingEnabled":true,"changes":[{{"id":"{id}","type":"insertion","startOffset":{start_offset},"author":"user","authorType":"human","timestamp":"2025-01-01T00:00:00Z"}}]}}"#
        )
    }

    #[test]
    fn a_project_with_no_legacy_sidecars_migrates_nothing() {
        let dir = TempDir::new().unwrap();
        let store = SidecarStore::new(dir.path());
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();
        assert_eq!(summary, V1UpgradeSummary::default());
    }

    #[test]
    fn a_comment_only_document_is_migrated_and_persisted_through_the_store() {
        let dir = TempDir::new().unwrap();
        // Decoded path is "chapters/01.md" — the live document lives at the *decoded* path, not
        // the encoded sidecar filename.
        fs::create_dir(dir.path().join("chapters")).unwrap();
        fs::write(
            dir.path().join("chapters/01.md"),
            "The quick brown fox jumps.",
        )
        .unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(
            dir.path().join(".comments/chapters__01.md.json"),
            v1_comment("c1", "quick"),
        )
        .unwrap();

        let store = SidecarStore::new(dir.path());
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary.documents_migrated, 1);
        assert_eq!(summary.comment_events_written, 1);
        assert_eq!(summary.comment_orphans, 0);
        assert!(summary.failed_files.is_empty());

        let doc_id = store
            .doc_id_for_path("chapters/01.md")
            .unwrap()
            .expect("migrated doc registered under its decoded path");
        let fold = store.fold_comments(doc_id).unwrap();
        assert_eq!(fold.threads.len(), 1);
        let thread = fold.threads.get("c1").unwrap();
        match &thread.anchor {
            Some(anchor) => assert_eq!(anchor.text_snapshot, "quick"),
            None => panic!("expected the anchor to resolve against the live document"),
        }
    }

    #[test]
    fn a_document_with_both_comments_and_track_changes_shares_one_doc_id() {
        let dir = TempDir::new().unwrap();
        fs::write(dir.path().join("notes.md"), "before {++inserted++} after").unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(
            dir.path().join(".comments/notes.md.json"),
            v1_comment("c1", "before"),
        )
        .unwrap();
        fs::create_dir(dir.path().join(".track-changes")).unwrap();
        fs::write(
            dir.path().join(".track-changes/notes.md.json"),
            v1_track_changes("ch1", 7),
        )
        .unwrap();

        let store = SidecarStore::new(dir.path());
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary.documents_migrated, 1);
        assert_eq!(summary.comment_events_written, 1);
        assert_eq!(summary.change_records_written, 1);

        let doc_id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        assert_eq!(store.fold_comments(doc_id).unwrap().threads.len(), 1);
        assert_eq!(store.fold_changes(doc_id).unwrap().changes.len(), 1);
    }

    #[test]
    fn legacy_directories_are_retired_once_the_upgrade_completes() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(
            dir.path().join(".comments/untitled.json"),
            v1_comment("c1", "hi"),
        )
        .unwrap();

        let store = SidecarStore::new(dir.path());
        run_v1_upgrade(&store, dir.path()).unwrap();

        assert!(!dir.path().join(".comments").exists());
        assert!(dir
            .path()
            .join(".comments.v1-migrated/untitled.json")
            .exists());
    }

    #[test]
    fn running_the_upgrade_twice_does_not_duplicate_migrated_events() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(
            dir.path().join(".comments/untitled.json"),
            v1_comment("c1", "hi"),
        )
        .unwrap();

        let store = SidecarStore::new(dir.path());
        let first = run_v1_upgrade(&store, dir.path()).unwrap();
        // Legacy `.comments` is already retired — a second run finds nothing left to migrate.
        let second = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(first.documents_migrated, 1);
        assert_eq!(second, V1UpgradeSummary::default());

        let doc_id = store.doc_id_for_path("untitled").unwrap().unwrap();
        assert_eq!(store.fold_comments(doc_id).unwrap().threads.len(), 1);
    }

    #[test]
    fn a_corrupt_sidecar_file_is_recorded_as_failed_but_does_not_stop_the_rest_of_the_project() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        fs::write(dir.path().join(".comments/broken.json"), "{not json at all").unwrap();
        fs::write(
            dir.path().join(".comments/good.json"),
            v1_comment("c1", "hi"),
        )
        .unwrap();

        let store = SidecarStore::new(dir.path());
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary.documents_migrated, 2); // both doc ids still get minted/registered
        assert_eq!(summary.comment_events_written, 1); // only the good file's event
        assert_eq!(summary.failed_files.len(), 1);
        assert!(summary.failed_files[0].ends_with("broken.json"));

        // The corrupt file's raw data survives, untouched, under the retired directory.
        assert!(dir
            .path()
            .join(".comments.v1-migrated/broken.json")
            .exists());
    }

    #[test]
    fn the_diagnostics_name_each_file_that_could_not_be_imported_and_no_other() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), ".comments/broken.md.json", "{not json");
        write_file(
            dir.path(),
            ".comments/good.md.json",
            &v1_comment("c1", "hi"),
        );
        write_file(dir.path(), ".track-changes/torn.md.json", "{");
        write_file(dir.path(), "far.md", "{++new++}");
        write_file(
            dir.path(),
            ".track-changes/far.md.json",
            &v1_track_changes("ch1", 1 << 63),
        );
        let mut diagnostics = Vec::new();

        upgrade_on_open(dir.path(), &mut diagnostics);

        let printed = String::from_utf8(diagnostics).unwrap();
        for file in [
            ".comments/broken.md.json",
            ".track-changes/torn.md.json",
            ".track-changes/far.md.json",
        ] {
            let path: PathBuf = dir.path().join(file).components().collect();
            assert!(printed.contains(&path.display().to_string()), "{printed}");
        }
        assert!(!printed.contains("good.md"), "{printed}");
    }

    #[test]
    fn the_diagnostics_name_a_v1_folder_that_cannot_be_read() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), ".comments", "not a folder");
        let mut diagnostics = Vec::new();

        upgrade_on_open(dir.path(), &mut diagnostics);

        let printed = String::from_utf8(diagnostics).unwrap();
        assert!(printed.contains(".comments"), "{printed}");
    }

    #[test]
    fn a_resolved_v1_comment_migrates_with_its_resolve_event() {
        let dir = TempDir::new().unwrap();
        fs::create_dir(dir.path().join(".comments")).unwrap();
        let json = r#"[{"id":"c1","range":null,"author":"user","content":"done","created_at":"2025-01-01T00:00:00Z","resolved":true,"parent_id":null}]"#;
        fs::write(dir.path().join(".comments/resolved.json"), json).unwrap();

        let store = SidecarStore::new(dir.path());
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();
        assert_eq!(summary.comment_events_written, 2); // Create + synthetic Resolve

        let doc_id = store.doc_id_for_path("resolved").unwrap().unwrap();
        let fold = store.fold_comments(doc_id).unwrap();
        assert!(fold.threads["c1"].resolved);
    }

    fn write_file(root: &Path, relative: &str, contents: &str) {
        let path = root.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, contents).unwrap();
    }

    /// Every parsed event id in every comment log of `doc`, duplicates kept.
    fn logged_event_ids(root: &Path, store: &SidecarStore, doc: &str) -> Vec<String> {
        let id = store.doc_id_for_path(doc).unwrap().unwrap();
        let dir = root.join(".emend/comments").join(id.to_string());
        let mut ids = Vec::new();
        for entry in fs::read_dir(dir).unwrap() {
            let bytes = fs::read(entry.unwrap().path()).unwrap();
            for line in bytes.split(|byte| *byte == b'\n') {
                if let Ok(event) = serde_json::from_slice::<CommentEvent>(line) {
                    ids.push(event.id);
                }
            }
        }
        ids.sort();
        ids
    }

    const THREAD_WITH_REPLY: &str = r#"[
        {"id":"c1","range":null,"author":"user","content":"première","created_at":"2025-01-01T00:00:00Z","resolved":true,"parent_id":null},
        {"id":"r1","range":null,"author":"assistant","content":"réponse","created_at":"2025-01-01T00:01:00Z","resolved":false,"parent_id":"c1"}
    ]"#;
    const THREAD_EVENT_IDS: [&str; 3] = ["c1", "c1::v1-resolved", "r1"];

    /// What an import cut off after `written` events leaves: those events in the log, and the
    /// legacy folders not yet renamed.
    fn interrupt_after(store: &SidecarStore, doc: &str, comments: &str, written: usize) {
        let comments: Vec<V1Comment> = serde_json::from_str(comments).unwrap();
        let id = store.get_or_mint_for_path(doc).unwrap();
        for event in &migrate_comments(&comments, None).events[..written] {
            store.append_comment_event(id, event).unwrap();
        }
    }

    #[test]
    fn an_import_interrupted_between_comment_events_logs_each_event_exactly_once() {
        for written in 0..=THREAD_EVENT_IDS.len() {
            let dir = TempDir::new().unwrap();
            write_file(dir.path(), ".comments/notes.md.json", THREAD_WITH_REPLY);
            let store = SidecarStore::new(dir.path());
            interrupt_after(&store, "notes.md", THREAD_WITH_REPLY, written);

            run_v1_upgrade(&store, dir.path()).unwrap();

            assert_eq!(
                logged_event_ids(dir.path(), &store, "notes.md"),
                THREAD_EVENT_IDS,
                "interrupted after {written}"
            );
        }
    }

    #[test]
    fn an_import_interrupted_midway_through_a_log_line_logs_each_event_exactly_once() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), ".comments/notes.md.json", THREAD_WITH_REPLY);
        let store = SidecarStore::new(dir.path());
        interrupt_after(&store, "notes.md", THREAD_WITH_REPLY, 1);
        // Cut the next line inside a multi-byte character, as a torn write can.
        let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        let log = store.comment_author_file(id, "user");
        let mut bytes = fs::read(&log).unwrap();
        bytes.extend_from_slice(b"{\"schema_version\":1,\"id\":\"c1::v1-resolved\",\"x\":\"\xc3");
        fs::write(&log, bytes).unwrap();

        run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(
            logged_event_ids(dir.path(), &store, "notes.md"),
            THREAD_EVENT_IDS
        );
        assert!(store.fold_comments(id).unwrap().threads["c1"].resolved);
    }

    #[test]
    fn a_rerun_after_interruption_accounts_for_every_comment_and_change() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "notes.md", "before {++inserted++} after");
        write_file(dir.path(), ".comments/notes.md.json", THREAD_WITH_REPLY);
        write_file(
            dir.path(),
            ".track-changes/notes.md.json",
            &v1_track_changes("ch1", 7),
        );
        write_file(
            dir.path(),
            ".track-changes/gone.md.json",
            &v1_track_changes("ch2", 0),
        );
        let store = SidecarStore::new(dir.path());
        interrupt_after(&store, "notes.md", THREAD_WITH_REPLY, 1);

        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary.comment_events_written, 2);
        assert_eq!(summary.comment_events_already_imported, 1);
        assert_eq!(summary.change_records_written, 1);
        assert_eq!(summary.change_orphans, 1);
        let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        assert_eq!(store.fold_changes(id).unwrap().changes.len(), 1);
    }

    #[test]
    fn a_comments_folder_that_reappears_after_migration_adds_no_comment_event() {
        let dir = TempDir::new().unwrap();
        write_file(
            dir.path(),
            ".comments/notes.md.json",
            &v1_comment("c1", "hi"),
        );
        let store = SidecarStore::new(dir.path());
        run_v1_upgrade(&store, dir.path()).unwrap();

        write_file(
            dir.path(),
            ".comments/notes.md.json",
            &v1_comment("c2", "hi"),
        );
        write_file(
            dir.path(),
            ".comments/other.md.json",
            &v1_comment("c3", "hi"),
        );
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary, V1UpgradeSummary::default());
        assert_eq!(logged_event_ids(dir.path(), &store, "notes.md"), ["c1"]);
        assert_eq!(store.doc_id_for_path("other.md").unwrap(), None);
    }

    #[test]
    fn a_track_changes_folder_that_reappears_after_migration_changes_no_record() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "notes.md", "before {++inserted++} after");
        write_file(
            dir.path(),
            ".track-changes/notes.md.json",
            &v1_track_changes("ch1", 7),
        );
        let store = SidecarStore::new(dir.path());
        run_v1_upgrade(&store, dir.path()).unwrap();
        let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        let before = store.fold_changes(id).unwrap();

        let altered = v1_track_changes("ch1", 7).replace("\"user\"", "\"someone else\"");
        write_file(dir.path(), ".track-changes/notes.md.json", &altered);
        write_file(
            dir.path(),
            ".track-changes/other.md.json",
            &v1_track_changes("ch2", 0),
        );
        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary, V1UpgradeSummary::default());
        assert_eq!(store.fold_changes(id).unwrap(), before);
        assert_eq!(store.doc_id_for_path("other.md").unwrap(), None);
    }

    #[test]
    fn an_import_interrupted_between_the_two_renames_still_imports_tracked_changes() {
        let dir = TempDir::new().unwrap();
        write_file(dir.path(), "notes.md", "before {++inserted++} after");
        write_file(
            dir.path(),
            ".comments.v1-migrated/notes.md.json",
            &v1_comment("c1", "before"),
        );
        write_file(
            dir.path(),
            ".track-changes/notes.md.json",
            &v1_track_changes("ch1", 7),
        );
        let store = SidecarStore::new(dir.path());

        let summary = run_v1_upgrade(&store, dir.path()).unwrap();

        assert_eq!(summary.change_records_written, 1);
        let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        assert!(store.fold_changes(id).unwrap().changes.contains_key("ch1"));
        assert!(dir
            .path()
            .join(".track-changes.v1-migrated/notes.md.json")
            .exists());
    }

    /// A project folder beside a `secret.md` outside it, with legacy sidecars whose names decode
    /// to that file by `..`, by a path from the filesystem root and, on unix, through a symlinked
    /// folder.
    fn project_with_escaping_sidecars() -> (TempDir, PathBuf, Vec<PathBuf>) {
        let outer = TempDir::new().unwrap();
        let root = outer.path().join("project");
        fs::create_dir(&root).unwrap();
        fs::write(outer.path().join("secret.md"), "{++secret++} text").unwrap();
        // No drive prefix: a Windows filename cannot hold `:` or `?`, and a rooted path
        // resolves on the project's own drive.
        let from_root: String = outer
            .path()
            .canonicalize()
            .unwrap()
            .join("secret.md")
            .components()
            .filter_map(|component| match component {
                Component::Normal(part) => Some(format!("__{}", part.to_string_lossy())),
                _ => None,
            })
            .collect();
        #[cfg_attr(not(unix), allow(unused_mut))]
        let mut stems = vec!["..__secret.md".to_string(), from_root];
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outer.path(), root.join("link")).unwrap();
            stems.push("link__secret.md".to_string());
        }
        let mut sidecars = Vec::new();
        for stem in stems {
            for (folder, contents) in [
                (".comments", v1_comment("out", "secret")),
                (".track-changes", v1_track_changes("out-change", 0)),
            ] {
                let relative = format!("{folder}/{stem}.json");
                write_file(&root, &relative, &contents);
                sidecars.push(root.join(folder).join(format!("{stem}.json")));
            }
        }
        write_file(&root, "good.md", "quick");
        write_file(&root, ".comments/good.md.json", &v1_comment("c1", "quick"));
        (outer, root, sidecars)
    }

    #[test]
    fn a_sidecar_naming_a_path_outside_the_project_is_neither_read_nor_registered() {
        let (_outer, root, _) = project_with_escaping_sidecars();
        let store = SidecarStore::new(&root);

        let summary = run_v1_upgrade(&store, &root).unwrap();

        // Reading the outside file would have anchored the change to its marker.
        assert_eq!(summary.change_records_written, 0);
        assert_eq!(summary.change_orphans, 0);
        assert_eq!(store.tracked_paths().unwrap(), ["good.md"]);
    }

    #[test]
    fn a_sidecar_naming_a_path_outside_the_project_is_listed_as_failed_and_the_rest_import() {
        let (_outer, root, mut sidecars) = project_with_escaping_sidecars();
        let store = SidecarStore::new(&root);

        let mut summary = run_v1_upgrade(&store, &root).unwrap();

        summary.failed_files.sort();
        sidecars.sort();
        assert_eq!(summary.failed_files, sidecars);
        assert_eq!(summary.documents_migrated, 1);
        assert_eq!(logged_event_ids(&root, &store, "good.md"), ["c1"]);
    }

    #[test]
    fn a_comment_whose_quote_is_gone_is_logged_with_its_original_quote() {
        for (document, quote) in [
            (Some("Nothing in common."), "quick brown fox"),
            // Close enough for a fuzzy match, which must not replace the quote.
            (
                Some("The quick brown fox jumps over the very lazy cat today."),
                "quick brown fox jumps over the very lazy dog today.",
            ),
            (None, "quick brown fox"),
        ] {
            let dir = TempDir::new().unwrap();
            if let Some(document) = document {
                write_file(dir.path(), "notes.md", document);
            }
            write_file(
                dir.path(),
                ".comments/notes.md.json",
                &v1_comment("c1", quote),
            );
            let store = SidecarStore::new(dir.path());

            let summary = run_v1_upgrade(&store, dir.path()).unwrap();

            assert_eq!(summary.comment_orphans, 1, "{document:?}");
            let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
            let anchor = store.fold_comments(id).unwrap().threads["c1"]
                .anchor
                .clone()
                .expect("the quote is held in the log");
            assert_eq!(anchor.text_snapshot, quote);
            // Naming no revision of the document, the stored offsets are never trusted.
            assert_ne!(
                anchor.base_revision,
                Document::new(document.unwrap_or_default()).revision()
            );
        }
    }

    #[test]
    fn every_legacy_file_keeps_its_bytes_through_the_import_and_a_rerun() {
        let (_outer, root, _) = project_with_escaping_sidecars();
        write_file(&root, ".comments/broken.md.json", "{not json");
        write_file(&root, ".comments/readme.txt", "not a sidecar");
        write_file(&root, ".track-changes/broken.md.json", "{not json");
        let snapshot = |folders: [&str; 2]| {
            folders.map(|folder| {
                let mut files: Vec<_> = fs::read_dir(root.join(folder))
                    .unwrap()
                    .map(|entry| entry.unwrap())
                    .map(|entry| (entry.file_name(), fs::read(entry.path()).unwrap()))
                    .collect();
                files.sort();
                files
            })
        };
        let before = snapshot([".comments", ".track-changes"]);
        let store = SidecarStore::new(&root);

        run_v1_upgrade(&store, &root).unwrap();
        run_v1_upgrade(&store, &root).unwrap();

        assert_eq!(
            snapshot([".comments.v1-migrated", ".track-changes.v1-migrated"]),
            before
        );
    }
}
