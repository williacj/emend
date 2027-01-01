// ABOUTME: FS watcher for externally-landed sidecar changes (P2a-10) — native OS notification
// ABOUTME: APIs via `notify`, never polling; classifies raw events into typed per-doc SidecarChanges.

//! A sync worker (or another running instance, or a reviewer's checkout) can land sidecar writes
//! on disk that this process didn't make itself — a pulled `comments/<doc-id>/<author>.jsonl`
//! append, an updated `changes/<doc-id>.json`, a `docs.json` rewrite. Subscribers need to know
//! when that happens so they can re-fold and refresh state, without Emend polling the
//! filesystem on a timer (test-plan §3: "no polling storms").
//!
//! `notify::recommended_watcher` is backed by the OS's native notification API — FSEvents on
//! macOS, inotify on Linux, `ReadDirectoryChangesW` on Windows — so watching is push-based by
//! construction; this module's only job is turning notify's raw, path-only events into typed
//! [`SidecarChange`]s a caller can match on (which doc, which kind of sidecar).

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError, Weak};
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;

use super::log::{ErrorValue, ProjectEvent, ProjectLog};
use notify::event::ModifyKind;
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use uuid::Uuid;

/// Which sidecar a [`SidecarChange`] touched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidecarKind {
    /// `.emend/comments/<doc-id>/<author>.jsonl`
    Comments,
    /// `.emend/changes/<doc-id>.json`
    Changes,
    /// `.emend/docs.json`
    DocsMap,
    /// Anything else under `.emend/` this module doesn't specifically classify (e.g. the
    /// directories themselves, or a future sidecar kind) — still reported, never dropped.
    Other,
}

/// One externally-observed change to a sidecar file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SidecarChange {
    /// The document this change belongs to — `None` only for `DocsMap` (the identity map itself
    /// isn't scoped to one doc) or an unclassifiable `Other` path.
    pub doc_id: Option<Uuid>,
    pub kind: SidecarKind,
    pub path: PathBuf,
}

/// A live watch on one project's `.emend/` directory. Dropping this stops the watch (the
/// underlying `notify` watcher is torn down with it).
pub struct SidecarWatcher {
    /// The only strong reference: the event thread holds a weak one, so dropping this tears the
    /// native watch down and so ends the thread.
    _watcher: Arc<Mutex<RecommendedWatcher>>,
    changes: Receiver<SidecarChange>,
}

impl SidecarWatcher {
    /// Starts watching `emend_dir` (a project's `.emend/` directory, which must already
    /// exist) recursively for externally-landed changes. A new folder that cannot be watched is
    /// recorded in `log`.
    pub fn watch(emend_dir: &Path, log: ProjectLog) -> notify::Result<SidecarWatcher> {
        let (raw_tx, raw_rx) = mpsc::channel();
        let mut watcher = notify::recommended_watcher(raw_tx)?;
        watcher.watch(emend_dir, RecursiveMode::Recursive)?;
        let watcher = Arc::new(Mutex::new(watcher));
        let native = Arc::downgrade(&watcher);
        let root = emend_dir.canonicalize()?;

        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            for result in raw_rx {
                let Ok(event) = result else { continue };
                // Access (open/read-only) events carry no information a sidecar consumer needs
                // and fire constantly on some platforms — everything else (create/modify/remove/
                // and the catch-all `Any`) is reported.
                if matches!(event.kind, EventKind::Access(_)) {
                    continue;
                }
                let may_bring_a_directory = matches!(
                    event.kind,
                    EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                );
                for path in event.paths {
                    if !send_change(&tx, &path) {
                        return; // no subscriber left — stop the background thread
                    }
                    // The root is exempt: macOS can report it as new just after the watch starts,
                    // and everything already under it predates the watch.
                    if may_bring_a_directory
                        && is_directory(&path)
                        && path.canonicalize().is_ok_and(|found| found != root)
                    {
                        watch_new_directory(&native, &path, &log);
                        if !send_files_under(&tx, &path) {
                            return;
                        }
                    }
                }
            }
        });

        Ok(SidecarWatcher {
            _watcher: watcher,
            changes: rx,
        })
    }

    /// Blocks until the next externally-observed change, or `timeout` elapses.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<SidecarChange, RecvTimeoutError> {
        self.changes.recv_timeout(timeout)
    }
}

/// Sends the change `path` classifies to; `false` once no subscriber is left.
fn send_change(tx: &Sender<SidecarChange>, path: &Path) -> bool {
    classify(path).is_none_or(|change| tx.send(change).is_ok())
}

fn is_directory(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_dir())
}

/// inotify watches one directory at a time, so a new directory's watch is installed some time after
/// the directory exists, and possibly after its event reaches us. This returns once the watch is in
/// place, so a listing made afterwards and the events that follow leave no gap between them. The
/// other platforms watch a whole tree natively.
fn watch_new_directory(
    native: &Weak<Mutex<RecommendedWatcher>>,
    directory: &Path,
    log: &ProjectLog,
) {
    if !cfg!(target_os = "linux") {
        return;
    }
    let Some(watcher) = native.upgrade() else {
        return;
    };
    let mut watcher = watcher.lock().unwrap_or_else(PoisonError::into_inner);
    if let Err(error) = watcher.watch(directory, RecursiveMode::Recursive) {
        log.record(ProjectEvent::SidecarWatchFailed(ErrorValue::notify(&error)));
    }
}

/// Reports the files a new directory already holds: they were created or moved in with it, or before
/// its watch existed, so no event of their own is coming. A subscriber may hear of a file twice.
fn send_files_under(tx: &Sender<SidecarChange>, directory: &Path) -> bool {
    // A directory removed since its event has nothing left to report.
    let Ok(entries) = std::fs::read_dir(directory) else {
        return true;
    };
    entries.flatten().all(|entry| {
        let path = entry.path();
        if is_directory(&path) {
            send_files_under(tx, &path)
        } else {
            send_change(tx, &path)
        }
    })
}

/// Test-only helper: a real watch can legitimately deliver more than one event for one write —
/// on macOS, FSEvents can report a spurious event for the freshly-watched root directory itself
/// before/alongside the file event a test actually cares about (#615) — so asserting on whatever
/// `recv_timeout` hands back *first* is a test-shape bug, not a watcher bug. Drains events until
/// `predicate` matches one or `overall_timeout` elapses, rather than taking event #1 on faith.
#[cfg(test)]
pub(crate) fn recv_matching(
    watcher: &SidecarWatcher,
    overall_timeout: Duration,
    mut predicate: impl FnMut(&SidecarChange) -> bool,
) -> SidecarChange {
    let deadline = Instant::now() + overall_timeout;
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        let change = watcher
            .recv_timeout(remaining)
            .expect("expected a matching notification before the deadline");
        if predicate(&change) {
            return change;
        }
    }
}

/// Classifies a raw changed path under `.emend/` into a typed [`SidecarChange`], per the
/// on-disk layout `store::service::SidecarStore` writes (`docs.json`, `comments/<uuid>/<author>
/// .jsonl`, `changes/<uuid>.json`).
fn classify(path: &Path) -> Option<SidecarChange> {
    let file_name = path.file_name()?.to_str()?;

    if file_name == "docs.json" {
        return Some(SidecarChange {
            doc_id: None,
            kind: SidecarKind::DocsMap,
            path: path.to_path_buf(),
        });
    }

    if let Some(parent) = path.parent() {
        if let Some(parent_name) = parent.file_name().and_then(|n| n.to_str()) {
            if let Ok(id) = Uuid::parse_str(parent_name) {
                return Some(SidecarChange {
                    doc_id: Some(id),
                    kind: SidecarKind::Comments,
                    path: path.to_path_buf(),
                });
            }
            if parent_name == "changes" {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    if let Ok(id) = Uuid::parse_str(stem) {
                        return Some(SidecarChange {
                            doc_id: Some(id),
                            kind: SidecarKind::Changes,
                            path: path.to_path_buf(),
                        });
                    }
                }
            }
        }
    }

    Some(SidecarChange {
        doc_id: None,
        kind: SidecarKind::Other,
        path: path.to_path_buf(),
    })
}

#[cfg(test)]
mod classify_tests {
    use super::*;

    fn uuid() -> Uuid {
        Uuid::from_bytes([9; 16])
    }

    #[test]
    fn docs_json_classifies_as_docs_map_with_no_doc_id() {
        let change = classify(Path::new("/proj/.emend/docs.json")).unwrap();
        assert_eq!(change.kind, SidecarKind::DocsMap);
        assert_eq!(change.doc_id, None);
    }

    #[test]
    fn a_comment_author_file_classifies_with_its_doc_id() {
        let path = format!("/proj/.emend/comments/{}/alice.jsonl", uuid());
        let change = classify(Path::new(&path)).unwrap();
        assert_eq!(change.kind, SidecarKind::Comments);
        assert_eq!(change.doc_id, Some(uuid()));
    }

    #[test]
    fn a_changes_file_classifies_with_its_doc_id() {
        let path = format!("/proj/.emend/changes/{}.json", uuid());
        let change = classify(Path::new(&path)).unwrap();
        assert_eq!(change.kind, SidecarKind::Changes);
        assert_eq!(change.doc_id, Some(uuid()));
    }

    #[test]
    fn an_unrecognized_path_is_still_reported_as_other_never_dropped() {
        let change = classify(Path::new("/proj/.emend/some-future-file.txt")).unwrap();
        assert_eq!(change.kind, SidecarKind::Other);
        assert_eq!(change.doc_id, None);
    }

    #[test]
    fn a_second_authors_file_in_the_same_doc_directory_names_the_same_doc_id() {
        let bob = format!("/proj/.emend/comments/{}/bob.jsonl", uuid());
        let change = classify(Path::new(&bob)).unwrap();
        assert_eq!(change.kind, SidecarKind::Comments);
        assert_eq!(change.doc_id, Some(uuid()));
    }
}

#[cfg(test)]
mod live_watch_tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn a_write_under_the_watched_directory_is_reported() {
        let dir = TempDir::new().unwrap();
        let watcher = SidecarWatcher::watch(dir.path(), ProjectLog::default()).unwrap();

        std::fs::write(
            dir.path().join("docs.json"),
            r#"{"schema_version":1,"documents":{}}"#,
        )
        .unwrap();

        // A leading self-event unrelated to this write (#615) may arrive first; drain to the
        // `DocsMap` one this test actually wants rather than asserting on event #1.
        let change = recv_matching(&watcher, Duration::from_secs(5), |c| {
            c.kind == SidecarKind::DocsMap
        });
        assert_eq!(change.kind, SidecarKind::DocsMap);
    }

    /// Regression test for #615: exercises the drain mechanism directly against a synthetic
    /// channel — deterministic, no dependence on real OS event timing/ordering — so it proves
    /// the mechanism rather than merely hoping a real watcher reproduces the flake on demand.
    /// The naive `recv_timeout(..).kind` this module used to assert on would have returned
    /// `Other` here (the exact #615 failure); `recv_matching` drains past it.
    #[test]
    fn recv_matching_drains_past_a_leading_event_that_does_not_match() {
        let (tx, rx) = mpsc::channel();
        tx.send(SidecarChange {
            doc_id: None,
            kind: SidecarKind::Other,
            path: PathBuf::from("/proj/.emend"),
        })
        .unwrap();
        tx.send(SidecarChange {
            doc_id: None,
            kind: SidecarKind::DocsMap,
            path: PathBuf::from("/proj/.emend/docs.json"),
        })
        .unwrap();
        let watcher = SidecarWatcher {
            _watcher: Arc::new(Mutex::new(
                notify::recommended_watcher(|_: notify::Result<notify::Event>| {}).unwrap(),
            )),
            changes: rx,
        };

        let change = recv_matching(&watcher, Duration::from_secs(5), |c| {
            c.kind == SidecarKind::DocsMap
        });
        assert_eq!(change.kind, SidecarKind::DocsMap);
    }

    #[test]
    fn no_event_within_the_timeout_is_a_defined_recv_timeout_error() {
        let dir = TempDir::new().unwrap();
        let watcher = SidecarWatcher::watch(dir.path(), ProjectLog::default()).unwrap();

        // No document exists to name, so any spurious self-event (the same #615 leading event
        // on the freshly-watched root) is drained and ignored on the way to the deadline —
        // the assertion is "no *further* event ever names anything", not "the very first
        // `recv_timeout` call times out".
        let deadline = Instant::now() + Duration::from_millis(200);
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            match watcher.recv_timeout(remaining) {
                Ok(_) => continue,
                Err(err) => {
                    assert_eq!(err, RecvTimeoutError::Timeout);
                    break;
                }
            }
        }
    }

    /// A native watch on a new directory can be installed only after entries already exist in it
    /// (inotify watches one directory at a time), and those entries then raise no event of their
    /// own. Renaming an already-populated tree into the watched directory produces that state on
    /// every run, with no race: the only native event names the directory.
    #[test]
    fn a_file_already_inside_a_directory_that_appears_is_reported() {
        let dir = TempDir::new().unwrap();
        let emend = dir.path().join(".emend");
        let staged = dir.path().join("staged");
        let id = Uuid::from_bytes([9; 16]);
        std::fs::create_dir(&emend).unwrap();
        std::fs::create_dir_all(staged.join(id.to_string())).unwrap();
        std::fs::write(staged.join(id.to_string()).join("alice.jsonl"), "{}\n").unwrap();
        let watcher = SidecarWatcher::watch(&emend, ProjectLog::default()).unwrap();

        std::fs::rename(&staged, emend.join("comments")).unwrap();

        let change = recv_matching(&watcher, Duration::from_secs(5), |c| c.doc_id == Some(id));
        assert_eq!(change.kind, SidecarKind::Comments);
    }

    /// Linux only: the other platforms watch a whole tree natively, so a folder that appears needs
    /// no watch of its own. A folder nobody may read is one inotify refuses to watch.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_folder_that_cannot_be_watched_is_recorded_without_its_name() {
        use std::os::unix::fs::PermissionsExt;

        use crate::store::log::AppLog;
        use crate::store::service::SidecarStore;

        let data = TempDir::new().unwrap();
        let dir = TempDir::new().unwrap();
        let emend = dir.path().join(".emend");
        let staged = dir.path().join("folder-nobody-may-log");
        std::fs::create_dir(&emend).unwrap();
        std::fs::create_dir(&staged).unwrap();
        std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o300)).unwrap();
        let log = AppLog::open(data.path());
        let watcher = SidecarStore::new(dir.path())
            .watch(log.project(dir.path()))
            .unwrap();

        let arrived = emend.join("folder-nobody-may-log");
        std::fs::rename(&staged, &arrived).unwrap();
        // The watcher handles events in order, so seeing a later one means the folder's is done.
        std::fs::write(emend.join("docs.json"), "{}").unwrap();
        recv_matching(&watcher, Duration::from_secs(5), |c| {
            c.kind == SidecarKind::DocsMap
        });
        std::fs::set_permissions(&arrived, std::fs::Permissions::from_mode(0o700)).unwrap();

        log.flush(Duration::from_secs(10));
        let folder = crate::store::project_identity::project_dir(data.path(), "logs", dir.path());
        let text = std::fs::read_to_string(folder.join("emend.jsonl")).unwrap();
        assert!(text.contains(r#""event":"sidecar.watch_failed""#), "{text}");
        assert!(text.contains(r#""kind":"permission_denied""#), "{text}");
        assert!(!text.contains("folder-nobody-may-log"), "{text}");
    }
}
