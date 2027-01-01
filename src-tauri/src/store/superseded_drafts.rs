// ABOUTME: Records the session drafts a save superseded when the tab session could not be updated,
// ABOUTME: so a restart never restores an older draft over that save. Kept in app-local data.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use textops::Revision;

use crate::store::atomic;

/// The superseded drafts of one session write. A later write makes the whole record inert, since
/// what that write holds is current, even where it repeats a superseded draft.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Records {
    /// The session file's `write_id`: `None` for a file written without one.
    write_id: Option<String>,
    /// By tab path, each text a save then put in the document's file, as a text revision.
    tabs: BTreeMap<String, BTreeSet<String>>,
}

/// Line endings are ignored: a save may normalize the text it was given (TD-2).
fn text_hash(text: &str) -> String {
    Revision::of(&textops::normalize_line_endings(text))
        .as_str()
        .to_string()
}

/// A missing or unreadable record file means no draft is known to be superseded.
fn load(file: &Path) -> Records {
    fs::read(file)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

/// Records that a save of `written` is about to supersede the draft that the session write
/// `write_id` holds for `path`.
pub fn record(file: &Path, write_id: Option<&str>, path: &str, written: &str) -> io::Result<()> {
    let mut records = load(file);
    if records.write_id.as_deref() != write_id {
        records = Records {
            write_id: write_id.map(str::to_string),
            tabs: BTreeMap::new(),
        };
    }
    records
        .tabs
        .entry(path.to_string())
        .or_default()
        .insert(text_hash(written));
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    atomic::write_json(file, &records)
}

/// Whether the draft that the session write `write_id` holds for `path` is older than the save that
/// left `on_disk` in the document's file. A file that holds anything else was not left by such a
/// save, so the draft stays.
pub fn is_superseded(file: &Path, write_id: Option<&str>, path: &str, on_disk: &str) -> bool {
    let records = load(file);
    records.write_id.as_deref() == write_id
        && records
            .tabs
            .get(path)
            .is_some_and(|saved| saved.contains(&text_hash(on_disk)))
}
