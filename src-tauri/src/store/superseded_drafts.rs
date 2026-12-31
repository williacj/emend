// ABOUTME: Records the session drafts a save superseded when the tab session could not be updated,
// ABOUTME: so a restart never restores an older draft over that save. Kept in app-local data.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::Path;

use serde::{Deserialize, Serialize};
use textops::Revision;

use crate::store::atomic;
use crate::store::tab_session::Session;

/// One tab's superseded draft, held as text revisions: the draft still in the session file, and
/// each text a save then put in the document's file.
#[derive(Debug, Serialize, Deserialize)]
struct Superseded {
    draft: String,
    saved: BTreeSet<String>,
}

type Records = BTreeMap<String, Superseded>;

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

fn store(file: &Path, records: &Records) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    atomic::write_json(file, records)
}

/// Records that a save of `written` is about to supersede `draft`, the session's draft for `path`.
pub fn record(file: &Path, path: &str, draft: &str, written: &str) -> io::Result<()> {
    let mut records = load(file);
    let draft = text_hash(draft);
    let entry = records
        .entry(path.to_string())
        .or_insert_with(|| Superseded {
            draft: draft.clone(),
            saved: BTreeSet::new(),
        });
    if entry.draft != draft {
        entry.draft = draft;
        entry.saved.clear();
    }
    entry.saved.insert(text_hash(written));
    store(file, &records)
}

/// Whether `draft` is older than the save that left `on_disk` in the document's file. A file that
/// holds anything else was not left by such a save, so the draft stays.
pub fn is_superseded(file: &Path, path: &str, draft: &str, on_disk: &str) -> bool {
    load(file).get(path).is_some_and(|entry| {
        entry.draft == text_hash(draft) && entry.saved.contains(&text_hash(on_disk))
    })
}

/// Drops the records whose draft `session`, now durable, no longer holds.
pub fn retain_held(file: &Path, session: &Session) -> io::Result<()> {
    let mut records = load(file);
    let before = records.len();
    records.retain(|path, entry| {
        session.tabs.iter().any(|tab| {
            &tab.path == path
                && tab
                    .unsaved_content
                    .as_deref()
                    .is_some_and(|draft| text_hash(draft) == entry.draft)
        })
    });
    if records.len() == before {
        return Ok(());
    }
    store(file, &records)
}
