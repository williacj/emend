// ABOUTME: The welcome screen's Recent list (J8 Screen 1): the ten project roots this computer
// ABOUTME: opened most recently, kept under app-local data and shared safely by every instance.

//! `<app_local_data_dir>/recent-projects.json`, newest first. It belongs to this computer, so
//! nothing is written inside a project (TD-4: `.emend/` travels with the project). Like
//! `settings.json` it is app-internal, so it has no `docs/formats/` schema.
//!
//! **Every instance writes one file.** [`record`] takes a companion lock, reloads the durable
//! list, puts its project first and atomically replaces the file, so one window never drops
//! another's entry.

use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use fs4::FileExt;
use serde::{Deserialize, Serialize};

use crate::store::atomic;
use crate::store::log::{AppEvent, AppLog, ErrorValue};

pub const SCHEMA_VERSION: u32 = 1;
/// The ten newest (#321 question 15, accepted by the owner on 2026-12-26).
pub const MAX_RECENT_PROJECTS: usize = 10;

/// One stored project.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The canonical project root.
    pub root: PathBuf,
    /// When it was last opened, in milliseconds since the Unix epoch.
    pub opened_at_ms: i64,
}

#[derive(Serialize, Deserialize)]
struct RecentProjectsFile {
    schema_version: u32,
    /// Most recently opened first.
    projects: Vec<Entry>,
}

fn list_file(app_local_data_dir: &Path) -> PathBuf {
    app_local_data_dir.join("recent-projects.json")
}

/// The stored projects, newest first. A list never written is empty; one that cannot be read or
/// understood is an error.
pub fn load(app_local_data_dir: &Path) -> io::Result<Vec<Entry>> {
    let content = match fs::read_to_string(list_file(app_local_data_dir)) {
        Ok(content) => content,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    // The version is read on its own first: a newer file may not have this build's shape.
    let raw: serde_json::Value = serde_json::from_str(&content).map_err(invalid_data)?;
    if raw["schema_version"].as_u64() > Some(u64::from(SCHEMA_VERSION)) {
        return Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "the recent-projects list was written by a newer Emend",
        ));
    }
    let file: RecentProjectsFile = serde_json::from_value(raw).map_err(invalid_data)?;
    Ok(file.projects)
}

fn invalid_data(error: serde_json::Error) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, error)
}

/// Puts `canonical_root` first in the stored list. A damaged list is replaced; a newer Emend's
/// list, or one that cannot be read at all, is left as it is and reported.
pub fn record(
    app_local_data_dir: &Path,
    canonical_root: &Path,
    opened_at_ms: i64,
) -> io::Result<()> {
    let root = canonical_root.to_str().ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "a project path that is not Unicode cannot be listed",
        )
    })?;
    let root = PathBuf::from(without_verbatim_prefix(root));

    fs::create_dir_all(app_local_data_dir)?;
    let lock_file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(app_local_data_dir.join("recent-projects.lock"))?;
    FileExt::lock(&lock_file)?;
    let result = (|| {
        let mut projects = match load(app_local_data_dir) {
            Ok(projects) => projects,
            Err(error) if error.kind() == io::ErrorKind::InvalidData => Vec::new(),
            Err(error) => return Err(error),
        };
        projects.retain(|stored| stored.root != root);
        projects.insert(0, Entry { root, opened_at_ms });
        projects.truncate(MAX_RECENT_PROJECTS);
        atomic::write_json(
            &list_file(app_local_data_dir),
            &RecentProjectsFile {
                schema_version: SCHEMA_VERSION,
                projects,
            },
        )
    })();
    let _ = FileExt::unlock(&lock_file);
    result
}

/// [`record`] for a project that has just opened: the list is a convenience, so failing to write
/// it is logged and never fails the open (FR-X-5).
pub fn remember(app_local_data_dir: &Path, canonical_root: &Path, opened_at_ms: i64, log: &AppLog) {
    if let Err(error) = record(app_local_data_dir, canonical_root, opened_at_ms) {
        log.record(AppEvent::RecentListWriteFailed(ErrorValue::io(&error)));
    }
}

/// Windows canonicalization returns a `\\?\` spelling the author never chose and should not be
/// shown.
pub(crate) fn without_verbatim_prefix(root: &str) -> String {
    if let Some(share) = root.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{share}")
    } else {
        root.strip_prefix(r"\\?\").unwrap_or(root).to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Barrier};
    use std::thread;

    use tempfile::TempDir;

    use super::*;

    fn roots(dir: &Path) -> Vec<PathBuf> {
        load(dir).unwrap().into_iter().map(|e| e.root).collect()
    }

    fn paths(values: &[&str]) -> Vec<PathBuf> {
        values.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn a_list_never_written_is_empty() {
        let data = TempDir::new().unwrap();
        assert_eq!(load(data.path()).unwrap(), Vec::<Entry>::new());
    }

    #[test]
    fn recorded_projects_are_listed_newest_first_and_each_once_with_its_latest_time() {
        let data = TempDir::new().unwrap();
        for (at, root) in [(1, "/p/a"), (2, "/p/b"), (3, "/p/c"), (4, "/p/a")] {
            record(data.path(), Path::new(root), at).unwrap();
        }
        assert_eq!(
            load(data.path()).unwrap(),
            [("/p/a", 4), ("/p/c", 3), ("/p/b", 2)].map(|(root, opened_at_ms)| Entry {
                root: root.into(),
                opened_at_ms
            })
        );
    }

    #[test]
    fn only_the_ten_newest_projects_are_kept() {
        let data = TempDir::new().unwrap();
        for n in 1..=12 {
            record(data.path(), Path::new(&format!("/p/{n}")), n).unwrap();
        }
        let expected: Vec<PathBuf> = (3..=12).rev().map(|n| format!("/p/{n}").into()).collect();
        assert_eq!(roots(data.path()), expected);
    }

    #[test]
    fn instances_recording_at_once_keep_every_entry() {
        let data = TempDir::new().unwrap();
        for round in 0..20 {
            let dir = data.path().join(round.to_string());
            let start = Arc::new(Barrier::new(8));
            let writers: Vec<_> = (0..8)
                .map(|n| {
                    let (dir, start) = (dir.clone(), Arc::clone(&start));
                    thread::spawn(move || {
                        start.wait();
                        record(&dir, Path::new(&format!("/p/{n}")), n).unwrap();
                    })
                })
                .collect();
            writers.into_iter().for_each(|w| w.join().unwrap());
            assert_eq!(load(&dir).unwrap().len(), 8);
        }
    }

    #[test]
    fn a_windows_verbatim_prefix_is_not_stored() {
        let data = TempDir::new().unwrap();
        record(data.path(), Path::new(r"\\?\C:\work\notes"), 1).unwrap();
        record(data.path(), Path::new(r"\\?\UNC\server\share\notes"), 2).unwrap();
        assert_eq!(
            roots(data.path()),
            paths(&[r"\\server\share\notes", r"C:\work\notes"])
        );
    }

    #[test]
    fn a_damaged_list_is_an_error_to_read_and_is_replaced_by_the_next_record() {
        let data = TempDir::new().unwrap();
        fs::write(data.path().join("recent-projects.json"), "{ torn").unwrap();
        assert!(load(data.path()).is_err());

        record(data.path(), Path::new("/p/a"), 1).unwrap();
        assert_eq!(roots(data.path()), paths(&["/p/a"]));
    }

    #[test]
    fn a_list_from_a_newer_emend_is_left_as_it_is() {
        let data = TempDir::new().unwrap();
        let newer = r#"{"schema_version":2,"projects":[],"added_later":true}"#;
        fs::write(data.path().join("recent-projects.json"), newer).unwrap();

        assert!(load(data.path()).is_err());
        assert!(record(data.path(), Path::new("/p/b"), 1).is_err());
        assert_eq!(
            fs::read_to_string(data.path().join("recent-projects.json")).unwrap(),
            newer
        );
    }
}
