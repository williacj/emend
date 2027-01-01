// ABOUTME: A save records the author's accept and reject decisions on the change records (TD-1
// ABOUTME: amendment #92 (4)), and `get_document_state` leaves decided changes out of its list.

use emend_lib::agent::project::ProjectObservers;
use emend_lib::agent::state::McpContext;
use emend_lib::commands::adoption::{
    land_adoption_keeping_records_on, prepare_adoption_on, AdoptionCoordinator,
};
use emend_lib::commands::changes::{
    parse_changes, standing_changes, BufferChanges, ChangePosition, DocRef,
};
use emend_lib::commands::document::{
    save_document_as_keeping_records_on, save_document_keeping_records_on, CommandError,
};
use emend_lib::commands::project::{new_session, open_project_on};
use emend_lib::store::changes::Outcome;
use emend_lib::store::comments::LinkedChangeDecision::{self, Accept, Reject};
use emend_lib::store::service::SidecarStore;
use serde_json::{json, Value};
use tempfile::TempDir;

const DOC: &str = "draft.md";
const MARKER: &str = "{~~cat~>dog~~}";

/// Two substitutions with the same old and new text, and their record ids in document order.
fn twins() -> (TempDir, String, [String; 2]) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join(DOC), "cat and cat\n").unwrap();
    let context = McpContext::new(dir.path(), vec![DOC.to_string()]);
    let revision = context.get_document_state(DOC).unwrap()["revision"].clone();
    context
        .propose_changes(&json!({
            "doc": DOC,
            "revision": revision,
            "edits": [
                { "range": { "offset": 0, "length": 3 }, "replacement": "dog" },
                { "range": { "offset": 8, "length": 3 }, "replacement": "dog" }
            ],
            "summary": "twice"
        }))
        .unwrap();
    let mut listed = pending(&dir);
    listed.sort_by_key(|change| change["anchor"]["offset"].as_u64());
    let ids = [0, 1].map(|index: usize| listed[index]["id"].as_str().unwrap().to_string());
    let content = std::fs::read_to_string(dir.path().join(DOC)).unwrap();
    assert_eq!(content, format!("{MARKER} and {MARKER}\n"));
    (dir, content, ids)
}

/// Insertions `red` and `blue`, the delivered text, and their record ids in document order.
fn two_insertions() -> (TempDir, String, [String; 2]) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join(DOC), "one two\n").unwrap();
    let context = McpContext::new(dir.path(), vec![DOC.to_string()]);
    let revision = context.get_document_state(DOC).unwrap()["revision"].clone();
    context
        .propose_changes(&json!({
            "doc": DOC,
            "revision": revision,
            "edits": [
                { "range": { "offset": 0, "length": 0 }, "replacement": "red" },
                { "range": { "offset": 4, "length": 0 }, "replacement": "blue" }
            ],
            "summary": "two insertions"
        }))
        .unwrap();
    let mut listed = pending(&dir);
    listed.sort_by_key(|change| change["anchor"]["offset"].as_u64());
    let ids = [0, 1].map(|index: usize| listed[index]["id"].as_str().unwrap().to_string());
    let content = std::fs::read_to_string(dir.path().join(DOC)).unwrap();
    (dir, content, ids)
}

/// A fresh context each time, as after an app restart.
fn pending_at(dir: &TempDir, path: &str) -> Vec<Value> {
    let state = McpContext::new(dir.path(), vec![])
        .get_document_state(path)
        .unwrap();
    state["pending_changes"].as_array().unwrap().clone()
}

fn pending(dir: &TempDir) -> Vec<Value> {
    pending_at(dir, DOC)
}

fn pending_ids(dir: &TempDir) -> Vec<String> {
    pending(dir)
        .iter()
        .map(|change| change["id"].as_str().unwrap().to_string())
        .collect()
}

/// A position that names no marker, so the record is followed through the text alone.
fn nowhere(id: &str) -> ChangePosition {
    ChangePosition {
        id: id.to_string(),
        from: 0,
        to: 0,
    }
}

fn decide(held: &mut BufferChanges, id: &str, decision: LinkedChangeDecision) {
    held.decided.push(id.to_string());
    if decision == Reject {
        held.rejected.push(id.to_string());
    }
}

fn buffer(held: &[(&String, Option<LinkedChangeDecision>)]) -> BufferChanges {
    let mut changes = BufferChanges::default();
    for (id, decision) in held {
        match decision {
            Some(decision) => decide(&mut changes, id, *decision),
            None => changes.live.push(nowhere(id)),
        }
    }
    changes
}

fn save(dir: &TempDir, content: &str, held: &BufferChanges) -> Result<String, CommandError> {
    let root = dir.path().to_string_lossy().into_owned();
    save_document_keeping_records_on(
        &new_session(),
        root,
        DOC.to_string(),
        content.to_string(),
        true,
        None,
        Some(held.clone()),
    )
}

fn stored(dir: &TempDir, path: &str, change_id: &str) -> Option<Option<Outcome>> {
    let store = SidecarStore::new(dir.path());
    let id = store.doc_id_for_path(path).unwrap().unwrap();
    store.fold_changes(id).unwrap().changes[change_id].outcome
}

#[test]
fn deciding_either_of_two_identical_changes_leaves_the_other_listed() {
    for decided in [0, 1] {
        for (decision, text) in [(Accept, "dog"), (Reject, "cat")] {
            let (dir, content, ids) = twins();
            let other = 1 - decided;
            let at = content.match_indices(MARKER).nth(decided).unwrap().0;
            let mut saved = content.clone();
            saved.replace_range(at..at + MARKER.len(), text);
            // Text typed above moves both markers off their recorded offsets.
            let saved = format!("A new first line.\n{saved}");

            save(
                &dir,
                &saved,
                &buffer(&[(&ids[decided], Some(decision)), (&ids[other], None)]),
            )
            .unwrap();

            assert_eq!(pending_ids(&dir), [ids[other].clone()]);
            assert_eq!(
                stored(&dir, DOC, &ids[decided]),
                Some(Some(decision.into()))
            );
            assert_eq!(stored(&dir, DOC, &ids[other]), Some(None));
        }
    }
}

/// Insertions `red` and `blue`: `red` is decided and saved, then the pending `blue` is retyped as
/// `red`. The two markers' texts no longer tell them apart, and each keeps its identity and outcome.
#[test]
fn editing_a_pending_change_into_a_decided_ones_text_keeps_their_identities() {
    for (decision, text) in [(Accept, "red"), (Reject, "")] {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join(DOC), "one two\n").unwrap();
        let context = McpContext::new(dir.path(), vec![DOC.to_string()]);
        let revision = context.get_document_state(DOC).unwrap()["revision"].clone();
        context
            .propose_changes(&json!({
                "doc": DOC,
                "revision": revision,
                "edits": [
                    { "range": { "offset": 0, "length": 0 }, "replacement": "red" },
                    { "range": { "offset": 4, "length": 0 }, "replacement": "blue" }
                ],
                "summary": "two insertions"
            }))
            .unwrap();
        let mut listed = pending(&dir);
        listed.sort_by_key(|change| change["anchor"]["offset"].as_u64());
        let [decided, undecided] =
            [0, 1].map(|index: usize| listed[index]["id"].as_str().unwrap().to_string());
        let decisions = buffer(&[(&decided, Some(decision)), (&undecided, None)]);
        let content = std::fs::read_to_string(dir.path().join(DOC))
            .unwrap()
            .replacen("{++red++}", text, 1);
        save(&dir, &content, &decisions).unwrap();

        let edited = content.replace("{++blue++}", "{++red++}");
        save(&dir, &edited, &decisions).unwrap();

        assert_eq!(pending_ids(&dir), std::slice::from_ref(&undecided));
        assert_eq!(stored(&dir, DOC, &decided), Some(Some(decision.into())));
        assert_eq!(stored(&dir, DOC, &undecided), Some(None));
        // The editor's parse, after a restart, does not hand the marker the decided change's id.
        let root = dir.path().to_string_lossy().into_owned();
        let standing = standing_changes(root, vec![decided.clone()]).unwrap();
        assert!(standing.is_empty());
        // Nor does a save from a buffer that never held the decision.
        save(&dir, &edited, &buffer(&[])).unwrap();
        assert_eq!(pending_ids(&dir), [undecided]);
        assert_eq!(stored(&dir, DOC, &decided), Some(Some(decision.into())));
    }
}

/// The ids the editor gives the markers of `content` when it opens the document, in order.
fn reopened_ids(dir: &TempDir, content: &str) -> Vec<String> {
    let doc = DocRef {
        root: dir.path().to_string_lossy().into_owned(),
        path: DOC.into(),
    };
    parse_changes(Some(doc), content.to_string())
        .unwrap()
        .into_iter()
        .map(|change| change.id)
        .collect()
}

#[test]
fn identical_changes_moved_by_a_save_keep_their_identities_after_reopening() {
    for decided in [0, 1] {
        for (decision, text) in [(Accept, "dog"), (Reject, "cat")] {
            let (dir, content, ids) = twins();
            let other = 1 - decided;
            let drifted = format!("A new first line.\n{content}");
            save(&dir, &drifted, &BufferChanges::default()).unwrap();
            let held = reopened_ids(&dir, &drifted);
            assert_eq!(held, ids);

            let at = drifted.match_indices(MARKER).nth(decided).unwrap().0;
            let mut resolved = drifted.clone();
            resolved.replace_range(at..at + MARKER.len(), text);
            save(
                &dir,
                &resolved,
                &buffer(&[(&held[decided], Some(decision)), (&held[other], None)]),
            )
            .unwrap();

            assert_eq!(pending_ids(&dir), [ids[other].clone()]);
            assert_eq!(
                stored(&dir, DOC, &ids[decided]),
                Some(Some(decision.into()))
            );
        }
    }
}

#[test]
fn identical_changes_moved_by_a_later_delivery_keep_their_identities() {
    for (decision, text) in [(Accept, "dog"), (Reject, "cat")] {
        let (dir, content, ids) = twins();
        let context = McpContext::new(dir.path(), vec![DOC.to_string()]);
        let revision = context.get_document_state(DOC).unwrap()["revision"].clone();
        context
            .propose_changes(&json!({
                "doc": DOC,
                "revision": revision,
                "edits": [{ "range": { "offset": 0, "length": 0 }, "replacement": "Intro. " }],
                "summary": "an introduction"
            }))
            .unwrap();
        let delivered = std::fs::read_to_string(dir.path().join(DOC)).unwrap();
        assert_eq!(delivered, format!("{{++Intro. ++}}{content}"));
        let held = reopened_ids(&dir, &delivered);
        assert_eq!(held[1..], ids);

        save(
            &dir,
            &delivered.replacen(MARKER, text, 1),
            &buffer(&[
                (&held[0], None),
                (&held[1], Some(decision)),
                (&held[2], None),
            ]),
        )
        .unwrap();

        let mut listed = pending_ids(&dir);
        listed.sort();
        let mut expected = [held[0].clone(), ids[1].clone()];
        expected.sort();
        assert_eq!(listed, expected);
    }
}

/// Text typed above moves the twin that stayed pending, and undoing the other one's accept then
/// moves it again while that one returns.
#[test]
fn identical_changes_keep_their_identities_across_an_undo_that_moves_them() {
    for decided in [0, 1] {
        let (dir, content, ids) = twins();
        let other = 1 - decided;
        let at = content.match_indices(MARKER).nth(decided).unwrap().0;
        let mut accepted = content.clone();
        accepted.replace_range(at..at + MARKER.len(), "dog");
        let held = buffer(&[(&ids[decided], Some(Accept)), (&ids[other], None)]);
        save(&dir, &accepted, &held).unwrap();
        save(&dir, &format!("A new first line.\n{accepted}"), &held).unwrap();

        let undone = format!("A new first line.\n{content}");
        save(&dir, &undone, &pending_at_markers(&undone, &ids)).unwrap();

        assert_eq!(reopened_ids(&dir, &undone), ids);
    }
}

#[test]
fn an_undone_decision_is_listed_again_once_saved_and_can_be_decided_the_other_way() {
    let (dir, content, ids) = twins();
    let accepted = content.replacen(MARKER, "dog", 1);
    save(
        &dir,
        &accepted,
        &buffer(&[(&ids[0], Some(Accept)), (&ids[1], None)]),
    )
    .unwrap();
    // The buffer has undone the accept, but nothing is saved yet: the file still decides.
    assert_eq!(pending_ids(&dir), [ids[1].clone()]);

    let undone = format!("A new first line.\n{content}");
    save(&dir, &undone, &pending_at_markers(&undone, &ids)).unwrap();
    assert_eq!(pending(&dir).len(), 2);
    assert_eq!(stored(&dir, DOC, &ids[0]), Some(None));

    let rejected = undone.replacen(MARKER, "cat", 1);
    save(
        &dir,
        &rejected,
        &buffer(&[(&ids[0], Some(Reject)), (&ids[1], None)]),
    )
    .unwrap();
    assert_eq!(pending_ids(&dir), [ids[1].clone()]);
    assert_eq!(stored(&dir, DOC, &ids[0]), Some(Some(Outcome::Rejected)));
}

#[test]
fn a_later_save_that_does_not_know_a_decision_keeps_it() {
    let (dir, content, ids) = twins();
    let accepted = content.replacen(MARKER, "dog", 1);
    save(
        &dir,
        &accepted,
        &buffer(&[(&ids[0], Some(Accept)), (&ids[1], None)]),
    )
    .unwrap();

    save(
        &dir,
        &format!("More.\n{accepted}"),
        &BufferChanges::default(),
    )
    .unwrap();

    assert_eq!(pending_ids(&dir), [ids[1].clone()]);
    assert_eq!(stored(&dir, DOC, &ids[0]), Some(Some(Outcome::Accepted)));
}

#[test]
fn a_refused_save_records_no_decision() {
    let (dir, content, ids) = twins();
    // A directory in the document's place makes the document write itself fail.
    std::fs::remove_file(dir.path().join(DOC)).unwrap();
    std::fs::create_dir(dir.path().join(DOC)).unwrap();

    let refused = save(
        &dir,
        &content.replacen(MARKER, "dog", 1),
        &buffer(&[(&ids[0], Some(Accept)), (&ids[1], None)]),
    );

    assert!(refused.is_err());
    assert_eq!(stored(&dir, DOC, &ids[0]), None);
    assert_eq!(stored(&dir, DOC, &ids[1]), None);
}

#[test]
fn an_untitled_buffers_first_save_as_records_its_decisions() {
    let (source, content, ids) = twins();
    // The same records, held by an untitled buffer that has no file yet.
    let records = {
        let store = SidecarStore::new(source.path());
        let id = store.doc_id_for_path(DOC).unwrap().unwrap();
        store.fold_changes(id).unwrap().changes
    };
    let dir = TempDir::new().unwrap();
    let root = dir.path().to_string_lossy().into_owned();
    let app_data = TempDir::new().unwrap();
    let coordinator = AdoptionCoordinator::new(app_data.path().to_path_buf());
    let store = SidecarStore::new(dir.path());
    let doc_id = store.mint_doc_id();
    for record in records.values() {
        store.append_change_record(doc_id, record).unwrap();
    }
    let saved = content.replacen(MARKER, "dog", 1);
    prepare_adoption_on(
        &coordinator,
        root.clone(),
        "a1".into(),
        "old.md".into(),
        DOC.into(),
        doc_id.to_string(),
        false,
        saved.clone(),
        "2026-12-30T00:00:00.000Z".into(),
    )
    .unwrap();

    land_adoption_keeping_records_on(
        &coordinator,
        &new_session(),
        root,
        "a1".into(),
        saved,
        Some(buffer(&[(&ids[0], Some(Accept)), (&ids[1], None)])),
    )
    .unwrap();

    assert_eq!(pending_ids(&dir), [ids[1].clone()]);
    assert_eq!(stored(&dir, DOC, &ids[0]), Some(Some(Outcome::Accepted)));
}

#[test]
fn save_as_records_decisions_on_the_history_at_its_new_path() {
    let (dir, content, ids) = twins();
    let root = dir.path().to_string_lossy().into_owned();
    let session = new_session();
    open_project_on(&session, root.clone(), ProjectObservers::default()).unwrap();

    save_document_as_keeping_records_on(
        &session,
        root,
        DOC.to_string(),
        "renamed.md".to_string(),
        content.replacen(MARKER, "dog", 1),
        true,
        Some(buffer(&[(&ids[0], Some(Accept)), (&ids[1], None)])),
    )
    .unwrap();

    let listed = pending_at(&dir, "renamed.md");
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], ids[1].as_str());
    assert_eq!(
        stored(&dir, "renamed.md", &ids[0]),
        Some(Some(Outcome::Accepted))
    );
}

/// What an editor holds for the pending changes `ids` of `content`, given in document order: where
/// each one's first inner segment is, in UTF-16 units.
fn pending_at_markers(content: &str, ids: &[String]) -> BufferChanges {
    use textops::critic::MarkupKind;
    let units = |byte: usize| content[..byte].encode_utf16().count();
    let live = ids
        .iter()
        .zip(textops::critic::parse(content))
        .map(|(id, markup)| {
            let inner = match markup.kind {
                MarkupKind::Insertion { text } | MarkupKind::Deletion { text } => text,
                MarkupKind::Substitution { old, .. } => old,
            };
            ChangePosition {
                id: id.clone(),
                from: units(inner.start),
                to: units(inner.end),
            }
        })
        .collect();
    BufferChanges {
        live,
        ..Default::default()
    }
}

/// Two insertions retyped within their markers so that the first ends up with the text the second
/// had. One save carries both edits.
#[test]
fn changes_retyped_into_each_others_text_keep_their_identities_after_reopening() {
    for (decided, decision) in [(0, Accept), (0, Reject), (1, Accept), (1, Reject)] {
        let (dir, _, ids) = two_insertions();

        // A character outside the Basic Multilingual Plane, so units and bytes differ.
        let retyped = "\u{1F389} {++blue++}one {++green++}two\n";
        save(&dir, retyped, &pending_at_markers(retyped, &ids)).unwrap();
        let held = reopened_ids(&dir, retyped);
        assert_eq!(held, ids);

        let marker = ["{++blue++}", "{++green++}"][decided];
        let text = match decision {
            Accept => &marker[3..marker.len() - 3],
            Reject => "",
        };
        let resolved = retyped.replacen(marker, text, 1);
        let other = 1 - decided;
        let mut buffered = pending_at_markers(&resolved, std::slice::from_ref(&held[other]));
        decide(&mut buffered, &held[decided], decision);
        save(&dir, &resolved, &buffered).unwrap();

        assert_eq!(pending_ids(&dir), [ids[other].clone()]);
        assert_eq!(
            stored(&dir, DOC, &ids[decided]),
            Some(Some(decision.into()))
        );
        assert_eq!(stored(&dir, DOC, &ids[other]), Some(None));
    }
}

/// Two markers that change places and are retyped into each other's text leave the file's bytes as
/// they were, and the save still moves each record to the marker the editor tracked it to.
#[test]
fn changes_that_change_places_without_changing_the_bytes_keep_their_identities() {
    for decision in [Accept, Reject] {
        let (dir, content, ids) = two_insertions();
        let exchanged = [ids[1].clone(), ids[0].clone()];
        save(&dir, &content, &pending_at_markers(&content, &exchanged)).unwrap();
        let held = reopened_ids(&dir, &content);
        assert_eq!(held, exchanged);

        let text = match decision {
            Accept => "red",
            Reject => "",
        };
        let resolved = content.replacen("{++red++}", text, 1);
        let mut buffered = pending_at_markers(&resolved, std::slice::from_ref(&held[1]));
        decide(&mut buffered, &held[0], decision);
        save(&dir, &resolved, &buffered).unwrap();

        assert_eq!(pending_ids(&dir), [ids[0].clone()]);
        assert_eq!(stored(&dir, DOC, &ids[1]), Some(Some(decision.into())));
    }
}

/// A change cut and pasted elsewhere has no marker left where the buffer tracked it, and is still
/// found by its text.
#[test]
fn a_change_whose_tracked_position_holds_no_marker_is_still_followed_by_its_text() {
    let (dir, content, ids) = twins();
    let moved = format!("A new first line.\n{content}");
    let buffered = buffer(&[(&ids[0], None), (&ids[1], None)]);

    save(&dir, &moved, &buffered).unwrap();

    assert_eq!(reopened_ids(&dir, &moved), ids);
}
