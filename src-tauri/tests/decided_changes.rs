// ABOUTME: `get_document_state` lists a tracked change only while it is undecided: delivery,
// ABOUTME: decision and save through the real MCP context, save command and sidecar files.

use emend_lib::agent::state::McpContext;
use emend_lib::commands::changes::{parse_changes, BufferChanges, ChangePosition, DocRef};
use emend_lib::commands::document::{save_document_keeping_records_on, save_document_over_on};
use emend_lib::commands::project::new_session;
use emend_lib::store::comments::LinkedChangeDecision;
use serde_json::{json, Value};
use tempfile::TempDir;

const DOC: &str = "draft.md";

/// A project whose one document holds `original`, with `edits` delivered as tracked changes.
fn delivered(original: &str, edits: Value) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    std::fs::write(dir.path().join(DOC), original).unwrap();
    let context = McpContext::new(dir.path(), vec![DOC.to_string()]);
    let revision = context.get_document_state(DOC).unwrap()["revision"].clone();
    context
        .propose_changes(&json!({
            "doc": DOC, "revision": revision, "edits": edits, "summary": "edit"
        }))
        .unwrap();
    let content = std::fs::read_to_string(dir.path().join(DOC)).unwrap();
    (dir, content)
}

fn one_substitution() -> (TempDir, String) {
    delivered(
        "The cat sat.\n",
        json!([{ "range": { "offset": 4, "length": 3 }, "replacement": "dog" }]),
    )
}

fn save(dir: &TempDir, content: &str) {
    let root = dir.path().to_string_lossy().into_owned();
    save_document_over_on(
        &new_session(),
        root,
        DOC.to_string(),
        content.to_string(),
        true,
        None,
    )
    .unwrap();
}

/// A fresh context each time, as after an app restart.
fn pending(dir: &TempDir) -> Vec<Value> {
    let state = McpContext::new(dir.path(), vec![])
        .get_document_state(DOC)
        .unwrap();
    state["pending_changes"].as_array().unwrap().clone()
}

/// Two different changes, both retyped by the author and saved, then one decided after a reopen:
/// the decided one leaves the list and the other stays under its own identity.
fn decide_one_of_two_retyped_changes(decision: LinkedChangeDecision, texts: [&str; 2]) {
    for (decided, marker) in ["{~~cat~>hound~~}", "{~~bird~>whale~~}"]
        .into_iter()
        .enumerate()
    {
        let (dir, content) = delivered(
            "The cat saw a bird.\n",
            json!([
                { "range": { "offset": 4, "length": 3 }, "replacement": "dog" },
                { "range": { "offset": 14, "length": 4 }, "replacement": "fish" }
            ]),
        );
        let root = dir.path().to_string_lossy().into_owned();
        let save_deciding = |content: &str, held: &BufferChanges| {
            save_document_keeping_records_on(
                &new_session(),
                root.clone(),
                DOC.to_string(),
                content.to_string(),
                true,
                None,
                Some(held.clone()),
            )
            .unwrap();
        };
        // Positions that name no marker, so the records are followed through the text alone.
        let mut held = BufferChanges {
            live: pending(&dir)
                .iter()
                .map(|change| ChangePosition {
                    id: change["id"].as_str().unwrap().to_string(),
                    from: 0,
                    to: 0,
                })
                .collect(),
            ..Default::default()
        };
        let retyped = content.replace("dog", "hound").replace("fish", "whale");
        save_deciding(&retyped, &held);

        let document = DocRef {
            root: root.clone(),
            path: DOC.to_string(),
        };
        let reopened = parse_changes(Some(document), retyped.clone()).unwrap();
        let id = reopened[decided].id.clone();
        held.live.retain(|position| position.id != id);
        if decision == LinkedChangeDecision::Reject {
            held.rejected.push(id.clone());
        }
        held.decided.push(id);
        save_deciding(&retyped.replace(marker, texts[decided]), &held);

        let listed = pending(&dir);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["id"], json!(reopened[1 - decided].id));
    }
}

#[test]
fn an_accepted_change_is_not_listed_once_saved() {
    let (dir, content) = one_substitution();

    save(&dir, &content.replace("{~~cat~>dog~~}", "dog"));

    assert_eq!(pending(&dir), Vec::<Value>::new());
    decide_one_of_two_retyped_changes(LinkedChangeDecision::Accept, ["hound", "whale"]);
}

#[test]
fn a_rejected_change_is_not_listed_once_saved() {
    let (dir, content) = one_substitution();

    save(&dir, &content.replace("{~~cat~>dog~~}", "cat"));

    assert_eq!(pending(&dir), Vec::<Value>::new());
    decide_one_of_two_retyped_changes(LinkedChangeDecision::Reject, ["cat", "bird"]);
}

#[test]
fn an_undecided_change_is_listed_with_the_same_fields() {
    let (dir, content) = one_substitution();

    save(&dir, &format!("A new first line.\n{content}"));

    let listed = pending(&dir);
    assert_eq!(listed.len(), 1);
    let fields: Vec<&str> = listed[0]
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(fields, ["anchor", "author", "change_set", "id", "kind"]);
}

#[test]
fn a_change_the_author_edited_inside_stays_listed() {
    let (dir, content) = one_substitution();

    save(&dir, &content.replace("dog", "hound"));

    assert_eq!(pending(&dir).len(), 1);
}

#[test]
fn a_decided_change_is_not_listed_while_another_stays_pending() {
    let (dir, content) = delivered(
        "The cat saw a bird.\n",
        json!([
            { "range": { "offset": 4, "length": 3 }, "replacement": "dog" },
            { "range": { "offset": 14, "length": 4 }, "replacement": "fish" }
        ]),
    );
    let before = pending(&dir);
    assert_eq!(before.len(), 2);

    save(&dir, &content.replace("{~~cat~>dog~~}", "dog"));

    let listed = pending(&dir);
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0]["anchor"]["length"],
        json!("{~~bird~>fish~~}".len())
    );
}
