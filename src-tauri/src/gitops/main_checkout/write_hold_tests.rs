// ABOUTME: The checkpoint against TD-7's write hold (tech-design §3.2c (8)): real deliveries and
// ABOUTME: editor saves against a real repository. No Git process is spawned (see `tests.rs`).

use std::fs::{self, OpenOptions};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use fs4::FileExt;
use git2::{Oid, Repository, RepositoryInitOptions};
use tempfile::TempDir;
use textops::Revision;

use super::{locks, Checkpoint, CommitIdentity, Deferral, MainCheckout, NameRules, Step};
use crate::agent::state::McpContext;
use crate::commands::document::save_document_on;
use crate::commands::project::new_session;
use crate::store::atomic;

const BEFORE: &str = "hello world\n";
const REVISED: &str = "hello {++brave ++}world\n";
/// Far longer than any write takes, so reaching it means a writer never got the hold.
const PATIENCE: Duration = Duration::from_secs(30);

/// A repository on `main` whose one commit holds `files`, the project at its root.
fn repository(files: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().to_path_buf();
    let repo =
        Repository::init_opts(&root, RepositoryInitOptions::new().initial_head("main")).unwrap();
    repo.config()
        .unwrap()
        .set_bool("core.autocrlf", false)
        .unwrap();
    // `git init` sets this on macOS and Windows, where the index would then fold two spellings.
    repo.config()
        .unwrap()
        .set_bool("core.ignorecase", false)
        .unwrap();
    let mut index = repo.index().unwrap();
    for (name, content) in files {
        fs::write(root.join(name), content).unwrap();
        index.add_path(Path::new(name)).unwrap();
    }
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let author = git2::Signature::now("Author", "author@example.invalid").unwrap();
    repo.commit(Some("HEAD"), &author, &author, "start", &tree, &[])
        .unwrap();
    (dir, root)
}

fn checkpoint(root: &Path, observer: &mut dyn FnMut(Step) -> ControlFlow<()>) -> Checkpoint {
    MainCheckout::new(root)
        .checkpoint_observed(
            &CommitIdentity::without_account(),
            git2::Time::new(1_800_000_000, 0),
            observer,
        )
        .unwrap()
}

fn committed(outcome: Checkpoint) -> Oid {
    match outcome {
        Checkpoint::Committed(commit) => commit,
        other => panic!("expected a commit, got {other:?}"),
    }
}

/// What `commit` holds at `path`.
fn held(root: &Path, commit: Oid, path: &str) -> Option<String> {
    let repo = Repository::open(root).unwrap();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    let entry = tree.get_path(Path::new(path)).ok()?;
    let blob = repo.find_blob(entry.id()).unwrap();
    Some(String::from_utf8(blob.content().to_vec()).unwrap())
}

/// Whether `commit` holds a change record.
fn holds_a_change_record(root: &Path, commit: Oid) -> bool {
    let repo = Repository::open(root).unwrap();
    let tree = repo.find_commit(commit).unwrap().tree().unwrap();
    tree.get_path(Path::new(".emend/changes")).is_ok()
}

fn change_records_on_disk(root: &Path) -> usize {
    fs::read_dir(root.join(".emend/changes")).map_or(0, |records| records.count())
}

fn agent(root: &Path) -> McpContext {
    McpContext::new(root.to_path_buf(), vec!["draft.md".to_string()])
}

/// The agent's revision of `draft.md` from [`BEFORE`] to [`REVISED`].
fn deliver(context: &McpContext) {
    let response = context
        .propose_changes(&serde_json::json!({
            "doc": "draft.md",
            "revision": Revision::of(BEFORE).as_str(),
            "edits": [{ "range": { "offset": 6, "length": 0 }, "replacement": "brave " }],
        }))
        .unwrap();
    assert_eq!(response["applied"].as_array().unwrap().len(), 1);
}

fn save(root: &Path, name: &str, content: &str) {
    save_document_on(
        &new_session(),
        root.to_string_lossy().into_owned(),
        name.into(),
        content.into(),
        true,
    )
    .unwrap();
}

#[derive(Debug, PartialEq, Eq)]
enum Progress {
    AskedForTheHold,
    Done,
}

/// Starts `write` on its own thread and returns once it is about to ask for TD-7's write hold.
fn start_writer(write: impl FnOnce() + Send + 'static) -> JoinHandle<()> {
    let (asked, asking) = mpsc::channel();
    let writer = thread::spawn(move || {
        atomic::before_next_document_write_hold(move || asked.send(()).unwrap());
        write();
    });
    asking.recv_timeout(PATIENCE).unwrap();
    writer
}

/// Runs `write` to its end on another thread, failing if the write hold keeps it waiting.
fn assert_lands_now(write: impl FnOnce() + Send + 'static) {
    let (done, finished) = mpsc::channel();
    let writer = thread::spawn(move || {
        write();
        done.send(()).unwrap();
    });
    finished
        .recv_timeout(PATIENCE)
        .expect("the write is still waiting for TD-7's write hold");
    writer.join().unwrap();
}

#[test]
fn a_checkpoint_due_while_a_delivery_is_applying_commits_the_whole_delivery() {
    let (_dir, root) = repository(&[("draft.md", BEFORE)]);
    let (progress, reached) = mpsc::channel();
    let (result, outcome) = mpsc::channel();
    let mut context = agent(&root);
    context.between_records_and_document = Some(Box::new({
        let root = root.clone();
        let reached = std::sync::Mutex::new(reached);
        move || {
            let root = root.clone();
            let waiting = progress.clone();
            let done = progress.clone();
            let result = result.clone();
            thread::spawn(move || {
                atomic::before_next_document_write_hold(move || {
                    waiting.send(Progress::AskedForTheHold).unwrap()
                });
                let checkpointed = checkpoint(&root, &mut |_| ControlFlow::Continue(()));
                result.send(checkpointed).unwrap();
                done.send(Progress::Done).unwrap();
            });
            // A checkpoint that takes no hold runs to its end here, mid-delivery.
            reached.lock().unwrap().recv_timeout(PATIENCE).unwrap();
        }
    }));

    deliver(&context);

    let commit = committed(outcome.recv_timeout(PATIENCE).unwrap());
    assert_eq!(held(&root, commit, "draft.md").as_deref(), Some(REVISED));
    assert!(holds_a_change_record(&root, commit));
}

#[test]
fn a_delivery_arriving_during_the_snapshot_lands_after_it() {
    let (_dir, root) = repository(&[("a.md", "one\n"), ("draft.md", BEFORE)]);
    fs::write(root.join("a.md"), "two\n").unwrap();
    let mut writer = None;

    let commit = committed(checkpoint(&root, &mut |step| {
        // `a.md` has been read, and `draft.md` has not.
        if step == Step::Snapshotted(1) {
            let context = agent(&root);
            // Asked before the delivery starts, since the delivery takes the hold itself.
            let held = atomic::document_writes_are_held();
            let delivery = start_writer(move || deliver(&context));
            if held {
                writer = Some(delivery);
            } else {
                delivery.join().unwrap();
            }
        }
        ControlFlow::Continue(())
    }));

    assert_eq!(held(&root, commit, "draft.md").as_deref(), Some(BEFORE));
    assert!(!holds_a_change_record(&root, commit));
    writer
        .expect("the delivery did not wait for the snapshot")
        .join()
        .unwrap();
    assert_eq!(fs::read_to_string(root.join("draft.md")).unwrap(), REVISED);
    assert_eq!(change_records_on_disk(&root), 1);
}

#[test]
fn an_editor_save_arriving_during_the_snapshot_lands_after_it() {
    let (_dir, root) = repository(&[("a.md", "one\n"), ("b.md", "one\n")]);
    fs::write(root.join("a.md"), "two\n").unwrap();
    let mut writer = None;

    let commit = committed(checkpoint(&root, &mut |step| {
        if step == Step::Snapshotted(1) {
            let root = root.clone();
            let held = atomic::document_writes_are_held();
            let saving = start_writer(move || save(&root, "b.md", "typed\n"));
            if held {
                writer = Some(saving);
            } else {
                saving.join().unwrap();
            }
        }
        ControlFlow::Continue(())
    }));

    assert_eq!(held(&root, commit, "b.md").as_deref(), Some("one\n"));
    writer
        .expect("the save did not wait for the snapshot")
        .join()
        .unwrap();
    assert_eq!(fs::read_to_string(root.join("b.md")).unwrap(), "typed\n");
}

#[test]
fn the_write_hold_is_free_before_the_index_is_written() {
    let (_dir, root) = repository(&[("a.md", "one\n")]);
    fs::write(root.join("a.md"), "two\n").unwrap();
    let mut saved = false;

    committed(checkpoint(&root, &mut |step| {
        // The last step before the new index is written and the branch is moved.
        if step == Step::CommitWritten {
            let root = root.clone();
            assert_lands_now(move || save(&root, "a.md", "three\n"));
            saved = true;
        }
        ControlFlow::Continue(())
    }));

    assert!(saved);
}

#[test]
fn a_checkpoint_waiting_for_the_lane_does_not_hold_the_write_hold() {
    let (_dir, root) = repository(&[("a.md", "one\n")]);
    let lane = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join(".git/emend-checkout.lock"))
        .unwrap();
    FileExt::lock(&lane).unwrap();

    let (waiting, at_the_lane) = mpsc::channel();
    let checkpointing = thread::spawn({
        let root = root.clone();
        move || {
            locks::before_next_lane_wait(move || waiting.send(()).unwrap());
            checkpoint(&root, &mut |_| ControlFlow::Continue(()))
        }
    });
    at_the_lane.recv_timeout(PATIENCE).unwrap();

    assert_lands_now({
        let root = root.clone();
        move || save(&root, "a.md", "two\n")
    });
    FileExt::unlock(&lane).unwrap();

    let commit = committed(checkpointing.join().unwrap());
    assert_eq!(held(&root, commit, "a.md").as_deref(), Some("two\n"));
}

#[test]
fn a_checkpoint_that_fails_during_the_snapshot_leaves_the_write_hold_free() {
    let (_dir, root) = repository(&[("a.md", "one\n"), ("b.md", "one\n")]);
    fs::write(root.join("a.md"), "two\n").unwrap();

    let result = MainCheckout::new(&root).checkpoint_observed(
        &CommitIdentity::without_account(),
        git2::Time::new(1_800_000_000, 0),
        &mut |step| {
            // The listed file is gone when the snapshot comes to read it.
            if step == Step::Snapshotted(1) {
                fs::remove_file(root.join("b.md")).unwrap();
            }
            ControlFlow::Continue(())
        },
    );

    assert!(result.is_err(), "{result:?}");
    assert_lands_now(move || save(&root, "a.md", "three\n"));
}

#[test]
fn a_checkpoint_deferred_while_reading_the_files_leaves_the_write_hold_free() {
    let (_dir, root) = repository(&[("a.md", "one\n")]);
    // One document on disk that Git holds under two spellings, which the listing defers on.
    let repo = Repository::open(&root).unwrap();
    let mut index = repo.index().unwrap();
    let mut entry = index.get_path(Path::new("a.md"), 0).unwrap();
    entry.path = b"A.md".to_vec();
    index.add(&entry).unwrap();
    index.write().unwrap();
    let tree = repo.find_tree(index.write_tree().unwrap()).unwrap();
    let parent = repo.head().unwrap().peel_to_commit().unwrap();
    let author = parent.author();
    repo.commit(Some("HEAD"), &author, &author, "two", &tree, &[&parent])
        .unwrap();

    let caseless = NameRules {
        composes: false,
        ignores_case: true,
    };
    let outcome = MainCheckout::with_name_rules(&root, caseless)
        .checkpoint(
            &CommitIdentity::without_account(),
            git2::Time::new(1_800_000_000, 0),
        )
        .unwrap();

    assert_eq!(outcome, Checkpoint::Deferred(Deferral::AmbiguousSpelling));
    assert_lands_now(move || save(&root, "a.md", "two\n"));
}
