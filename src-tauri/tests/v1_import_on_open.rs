// ABOUTME: D22 as the author meets it: a project holding version 1 folders is opened, then its
// ABOUTME: comments are loaded and its documents saved through the commands the app calls.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::Path;

use tempfile::TempDir;

use emend_lib::agent::project::{ProjectObservers, SharedOpenProject};
use emend_lib::commands::comments::{load_comment_threads_on, ReconciledDocs, ThreadWire};
use emend_lib::commands::document::save_document_on;
use emend_lib::commands::project::{new_session, open_project_on};
use emend_lib::store::service::SidecarStore;

fn write(root: &Path, relative: &str, contents: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, contents).unwrap();
}

/// A v1 root comment whose offsets are UTF-16 code units into `document`, as v1 stored them.
fn comment(id: &str, document: &str, quote: &str, resolved: bool) -> serde_json::Value {
    let start = document
        .find(quote)
        .map_or(0, |at| document[..at].encode_utf16().count());
    serde_json::json!({
        "id": id,
        "range": {
            "start_offset": start,
            "end_offset": start + quote.encode_utf16().count(),
            "text_snapshot": quote,
        },
        "author": "user",
        "content": format!("note {id}"),
        "created_at": "2025-01-01T00:00:00Z",
        "resolved": resolved,
        "parent_id": null,
    })
}

fn reply(id: &str, parent: &str) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "range": null,
        "author": "assistant",
        "content": format!("reply {id}"),
        "created_at": "2025-01-01T00:01:00Z",
        "resolved": false,
        "parent_id": parent,
    })
}

fn write_comments(root: &Path, file: &str, rows: &[serde_json::Value]) {
    write(
        root,
        &format!(".comments/{file}"),
        &serde_json::to_string(rows).unwrap(),
    );
}

fn change(id: &str, kind: &str, start: usize) -> serde_json::Value {
    serde_json::json!({
        "id": id, "type": kind, "startOffset": start, "author": "user",
        "authorType": "human", "timestamp": "2025-01-01T00:00:00Z",
    })
}

fn write_changes(root: &Path, file: &str, rows: &[serde_json::Value]) {
    write(
        root,
        &format!(".track-changes/{file}"),
        &serde_json::json!({ "trackingEnabled": true, "changes": rows }).to_string(),
    );
}

fn open(root: &Path) -> (SharedOpenProject, String) {
    let session = new_session();
    let root = root.to_string_lossy().into_owned();
    open_project_on(&session, root.clone(), ProjectObservers::default()).unwrap();
    (session, root)
}

fn threads(root: &str, path: &str) -> BTreeMap<String, ThreadWire> {
    load_comment_threads_on(
        root,
        path,
        &HashSet::new(),
        &ReconciledDocs::default(),
        || 0,
    )
    .unwrap()
    .into_iter()
    .map(|thread| (thread.id.clone(), thread))
    .collect()
}

fn quoted<'a>(document: &'a str, thread: &ThreadWire) -> &'a str {
    let anchor = thread.anchor.as_ref().unwrap();
    &document[anchor.offset..anchor.offset + anchor.length]
}

/// Every file under `dir`, by relative path, with its bytes.
fn files_under(dir: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut files = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(dir).unwrap().to_string_lossy();
                files.insert(name.replace('\\', "/"), fs::read(&path).unwrap());
            }
        }
    }
    files
}

#[test]
fn opening_a_v1_project_shows_its_comments_replies_and_resolutions() {
    let dir = TempDir::new().unwrap();
    let document = "The quick brown fox jumps over the lazy dog.\n";
    write(dir.path(), "chapters/01.md", document);
    write_comments(
        dir.path(),
        "chapters__01.md.json",
        &[
            comment("open", document, "quick brown", false),
            reply("answer", "open"),
            comment("done", document, "lazy dog", true),
        ],
    );

    let (_session, root) = open(dir.path());
    let threads = threads(&root, "chapters/01.md");

    assert_eq!(threads["open"].body, "note open");
    assert_eq!(threads["open"].replies.len(), 1);
    assert_eq!(threads["open"].replies[0].body, "reply answer");
    assert!(!threads["open"].resolved);
    assert!(!threads["open"].orphaned);
    assert_eq!(quoted(document, &threads["open"]), "quick brown");
    assert!(threads["done"].resolved);
    assert_eq!(quoted(document, &threads["done"]), "lazy dog");
}

#[test]
fn a_v1_comment_stays_on_the_occurrence_its_utf16_offsets_name() {
    for document in [
        "é — “quoted” home,\nthen home, again.\n",
        "é — “quoted” home,\r\nthen home, again.\r\n",
        "\u{feff}é — “quoted” home,\nthen home, again.\n",
    ] {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "notes.md", document);
        // v1's editor counted over LF text without the byte-order mark.
        let shown = document
            .trim_start_matches('\u{feff}')
            .replace("\r\n", "\n");
        let start = shown[..shown.rfind("home").unwrap()].encode_utf16().count();
        let mut second = comment("second", "", "home", false);
        second["range"]["start_offset"] = start.into();
        second["range"]["end_offset"] = (start + 4).into();
        write_comments(dir.path(), "notes.md.json", &[second]);

        let (_session, root) = open(dir.path());
        let thread = &threads(&root, "notes.md")["second"];

        assert!(!thread.orphaned, "{document:?}");
        assert_eq!(
            thread.anchor.as_ref().unwrap().offset,
            document.rfind("home").unwrap(),
            "{document:?}"
        );
    }
}

#[test]
fn a_v1_quote_beside_punctuation_is_attached_after_text_was_added_before_it() {
    // Each case is the text v1 commented on, the quote, the text now and the passage expected.
    for (commented, quote, document, passage) in [
        (
            "We went home, then slept.\n",
            "home",
            "A new first line.\nWe went home, then slept.\n",
            "home",
        ),
        // A quote that starts at a line ending is still one passage when the endings are CRLF.
        (
            "before\nunique passage\n",
            "\nunique passage",
            "prefix before\r\nunique passage\r\n",
            "\r\nunique passage",
        ),
        // Here the stored offset falls between the CR and the LF.
        (
            "before\nunique passage\n",
            "\nunique passage",
            "intro\r\nunique passage\r\n",
            "\r\nunique passage",
        ),
    ] {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "notes.md", document);
        write_comments(
            dir.path(),
            "notes.md.json",
            &[comment("c1", commented, quote, false)],
        );

        let (_session, root) = open(dir.path());
        let thread = &threads(&root, "notes.md")["c1"];

        assert!(!thread.orphaned, "{document:?}");
        assert_eq!(quoted(document, thread), passage, "{document:?}");
    }
}

#[test]
fn a_v1_comment_whose_quote_is_gone_is_shown_orphaned_with_its_quote() {
    let quote = "quick brown fox jumps over the very lazy dog today.";
    let dir = TempDir::new().unwrap();
    // Close enough for D17's fuzzy match, which must not stand in for the quote.
    write(
        dir.path(),
        "notes.md",
        "The quick brown fox jumps over the very lazy cat today.\n",
    );
    write_comments(
        dir.path(),
        "notes.md.json",
        &[comment("c1", quote, quote, false)],
    );

    let (_session, root) = open(dir.path());
    let thread = &threads(&root, "notes.md")["c1"];

    assert!(thread.orphaned);
    assert_eq!(thread.anchor.as_ref().unwrap().text_snapshot, quote);
}

#[test]
fn opening_a_v1_project_records_each_change_still_marked_in_its_document() {
    let marked = "Café — {++new++} {++more++} and {--old--} and {~~a~>b~~}.\n";
    let at = |marker: &str| {
        marked[..marked.find(marker).unwrap()]
            .encode_utf16()
            .count()
    };
    let changes = [
        ("ins", "insertion", "{++new++}", "ann"),
        ("ins2", "insertion", "{++more++}", "bo"),
        ("del", "deletion", "{--old--}", "cy"),
        ("sub", "substitution", "{~~a~>b~~}", "dee"),
    ];
    // Text typed above the markers since v1 recorded them: none, exactly as much as lies between
    // the two insertions (so one's stored offset names the other's marker), and a whole line.
    // Then the first marker is gone: overwritten by text of its length, or accepted.
    let gap = at("{++more") - at("{++new");
    let overwritten = marked.replace("{++new++}", "xxxxxxxxx");
    let accepted = marked.replace("{++new++}", "new");
    for document in [
        marked.to_string(),
        format!("{}{marked}", "x".repeat(gap)),
        format!("A line added later.\n{marked}"),
        overwritten,
        accepted,
    ] {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "notes.md", &document);
        let rows = changes.map(|(id, kind, marker, author)| {
            let mut row = change(id, kind, at(marker));
            row["author"] = author.into();
            row["groupId"] = format!("group {id}").into();
            row
        });
        write_changes(dir.path(), "notes.md.json", &rows);

        open(dir.path());

        let store = SidecarStore::new(dir.path());
        let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
        let records = store.fold_changes(id).unwrap().changes;
        let marked_still: Vec<_> = changes
            .into_iter()
            .filter(|(_, _, marker, _)| document.contains(marker))
            .collect();
        assert_eq!(records.len(), marked_still.len(), "{document:?}");
        for (change_id, _, marker, author) in marked_still {
            let record = &records[change_id];
            assert_eq!(record.anchor.text_snapshot, marker, "{document:?}");
            assert_eq!(record.anchor.offset, document.find(marker).unwrap());
            assert_eq!(record.author, author, "{document:?}");
            assert_eq!(record.group, Some(format!("group {change_id}")));
        }
        assert!(dir.path().join(".emend/changes").is_dir());
    }
}

#[test]
fn reopening_a_v1_project_leaves_its_comment_logs_and_documents_byte_identical() {
    let dir = TempDir::new().unwrap();
    let document = "\u{feff}---\r\ntitle: x\r\n---\r\n\r\nSome {++new++} text";
    write(dir.path(), "notes.md", document);
    write_comments(
        dir.path(),
        "notes.md.json",
        &[comment("c1", document, "text", true), reply("r1", "c1")],
    );
    write_changes(
        dir.path(),
        "notes.md.json",
        &[change("ins", "insertion", 25)],
    );

    let (session, root) = open(dir.path());
    threads(&root, "notes.md");
    let logs = files_under(&dir.path().join(".emend/comments"));
    assert!(!logs.is_empty());
    drop(session);
    let (_session, root) = open(dir.path());
    threads(&root, "notes.md");

    assert_eq!(files_under(&dir.path().join(".emend/comments")), logs);
    assert_eq!(
        fs::read(dir.path().join("notes.md")).unwrap(),
        document.as_bytes()
    );

    #[cfg(unix)]
    opening_leaves_a_document_that_a_sidecar_output_links_to(document);
    opening_leaves_a_document_that_a_sidecar_output_is_another_name_for(document);
}

/// A version 1 project with something for every output of the import, and the id that names the
/// files it writes for `notes.md`.
fn v1_project_with_a_known_id(document: &str) -> (TempDir, String) {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "notes.md", document);
    let comments = [comment("c1", document, "text", false)];
    write_comments(dir.path(), "notes.md.json", &comments);
    write_changes(
        dir.path(),
        "notes.md.json",
        &[change("ins", "insertion", 25)],
    );
    // A second document, so the import also has an id to add to the map.
    write_comments(dir.path(), "other.md.json", &comments);
    // An id the project already holds names the files the import will write.
    let id = SidecarStore::new(dir.path())
        .get_or_mint_for_path("notes.md")
        .unwrap();
    (dir, id.to_string())
}

/// Opens the project and checks that `files` still hold the document, and that the version 1
/// folders are left for a later open.
fn open_leaves(dir: &Path, files: &[&str], document: &str, output: &str) {
    open(dir);

    for file in files {
        assert_eq!(
            fs::read(dir.join(file)).ok().as_deref(),
            Some(document.as_bytes()),
            "{output}: {file}"
        );
    }
    assert!(
        dir.join(".comments/notes.md.json").exists(),
        "{output}: a refused import must be left for a later open"
    );
}

/// A hard link is a second name for a document's own bytes, so writing to it changes them.
fn opening_leaves_a_document_that_a_sidecar_output_is_another_name_for(document: &str) {
    for output in [
        "docs.json.tmp",
        "changes/{id}.json.tmp",
        "comments/{id}/user.jsonl",
    ] {
        let (dir, id) = v1_project_with_a_known_id(document);
        let link = dir.path().join(".emend").join(output.replace("{id}", &id));
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        fs::hard_link(dir.path().join("notes.md"), &link).unwrap();

        open_leaves(dir.path(), &["notes.md"], document, output);
    }
}

/// A project can bring links with it, and a write through one of them would land in a document.
#[cfg(unix)]
fn opening_leaves_a_document_that_a_sidecar_output_links_to(document: &str) {
    for output in [
        "docs.json.tmp",
        "changes/{id}.json.tmp",
        "comments/{id}/user.jsonl",
        "comments/{id}",
        "comments",
        ".emend",
    ] {
        let (dir, id) = v1_project_with_a_known_id(document);
        // The link, what it leads to, and the file there that the import would write.
        let emend = dir.path().join(".emend");
        let name = output.replace("{id}", &id);
        let (link, target, written) = match output {
            "comments/{id}" => (emend.join(name), "book", "book/user.jsonl".to_string()),
            "comments" => (emend.join(name), "book", format!("book/{id}/user.jsonl")),
            ".emend" => (emend.clone(), "book", "book/docs.json.tmp".to_string()),
            _ => (emend.join(name), "notes.md", "notes.md".to_string()),
        };
        if output == ".emend" {
            fs::rename(&emend, dir.path().join(target)).unwrap();
        }
        if target != written {
            write(dir.path(), &written, document);
        }
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(dir.path().join(target), &link).unwrap();

        open_leaves(dir.path(), &[&written, "notes.md"], document, output);
    }
}

#[test]
fn opening_a_project_without_v1_folders_creates_nothing_for_the_import() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "notes.md", "text\n");

    open(dir.path());

    assert_eq!(
        files_under(dir.path()).into_keys().collect::<Vec<_>>(),
        ["notes.md"]
    );
    assert!(!dir.path().join(".emend").exists());
}

#[test]
fn a_damaged_v1_file_does_not_hide_the_comments_of_the_others() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "notes.md", "{++new++} text\n");
    write(dir.path(), ".comments/broken.md.json", "[{\"id\":");
    // Offsets no document has: a change is placed by its offset alone, a comment by its quote.
    write(dir.path(), "damaged.md", "{++new++}\n");
    write_changes(
        dir.path(),
        "damaged.md.json",
        &[change("lost", "insertion", 1 << 63)],
    );
    let mut far = comment("c2", "", "text", false);
    far["range"]["start_offset"] = u64::MAX.into();
    far["range"]["end_offset"] = u64::MAX.into();
    write_comments(
        dir.path(),
        "notes.md.json",
        &[comment("c1", "{++new++} text\n", "text", false), far],
    );
    write_changes(
        dir.path(),
        "notes.md.json",
        &[change("ins", "insertion", 0)],
    );

    let (_session, root) = open(dir.path());

    let threads = threads(&root, "notes.md");
    assert_eq!(threads["c1"].body, "note c1");
    assert_eq!(threads["c2"].body, "note c2");
    assert!(!threads["c2"].orphaned);
    let store = SidecarStore::new(dir.path());
    let id = store.doc_id_for_path("notes.md").unwrap().unwrap();
    assert!(store.fold_changes(id).unwrap().changes.contains_key("ins"));
}

#[test]
fn a_v1_import_that_fails_as_a_whole_leaves_the_project_open_and_writable() {
    for failure in [
        "unreadable v1 folder",
        "damaged document map",
        "damaged change offset",
    ] {
        let dir = TempDir::new().unwrap();
        write(dir.path(), "notes.md", "{++new++}\n");
        if failure == "unreadable v1 folder" {
            write(dir.path(), ".comments", "not a folder");
        } else if failure == "damaged change offset" {
            write_changes(
                dir.path(),
                "notes.md.json",
                &[change("lost", "insertion", 1 << 63)],
            );
        } else {
            write(dir.path(), ".emend/docs.json", "{not json");
            write_comments(
                dir.path(),
                "notes.md.json",
                &[comment("c1", "text\n", "text", false)],
            );
        }

        let (session, root) = open(dir.path());
        save_document_on(
            &session,
            root,
            "notes.md".to_string(),
            "edited\n".to_string(),
            false,
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(dir.path().join("notes.md")).unwrap(),
            "edited\n",
            "{failure}"
        );
    }
}

#[test]
fn a_v1_import_the_store_could_not_write_is_finished_by_a_later_open() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "notes.md", "text\n");
    write(dir.path(), ".emend/docs.json", "{not json");
    write_comments(
        dir.path(),
        "notes.md.json",
        &[comment("c1", "text\n", "text", false)],
    );
    drop(open(dir.path()));

    fs::remove_file(dir.path().join(".emend/docs.json")).unwrap();
    let (_session, root) = open(dir.path());

    assert_eq!(threads(&root, "notes.md")["c1"].body, "note c1");
}

#[test]
fn a_v1_author_name_cannot_place_a_comment_log_outside_its_folder() {
    let dir = TempDir::new().unwrap();
    write(dir.path(), "notes.md", "text\n");
    let authors = ["../../../escaped", "a/b", ""];
    let rows = authors.map(|author| {
        let mut row = comment(&format!("by {author}"), "text\n", "text", false);
        row["author"] = author.into();
        row
    });
    write_comments(dir.path(), "notes.md.json", &rows);

    let (_session, root) = open(dir.path());

    let threads = threads(&root, "notes.md");
    assert_eq!(threads.len(), 3);
    assert_eq!(threads["by ../../../escaped"].author, "../../../escaped");
    assert!(!dir.path().join("escaped.jsonl").exists());
}
