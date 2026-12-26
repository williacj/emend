// ABOUTME: The automatic checkpoint's commit scope (TD-8): which paths are the open project's
// ABOUTME: supported documents and portable `.emend/` sidecars, and what the working tree holds.

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use icu_normalizer::ComposingNormalizerBorrowed;

use crate::commands::document::is_supported_document_path;
use crate::project_files::{is_project_path_enumerable, is_user_visible, EntryKind};

const SIDECAR_DIRECTORY: &str = ".emend";
const CONVERSATIONS_DIRECTORY: &str = "conversations";
/// Files an operating system or an interrupted atomic write leaves behind; never sidecar data.
const SIDECAR_LITTER: [&str; 3] = [".ds_store", "thumbs.db", "desktop.ini"];

/// The open project's place inside its checkout.
pub(super) struct Scope {
    /// The project root relative to the working directory, `/`-separated, empty or ending in `/`.
    prefix: String,
    project_root: PathBuf,
    /// Whether Git composes the names it reads from this checkout's disk.
    composes_names: bool,
}

/// What the working tree holds inside the scope.
#[derive(Default)]
pub(super) struct Walk {
    /// Regular files in scope, keyed by repository-relative path in Git's spelling.
    pub files: BTreeMap<String, PathBuf>,
    /// Paths that exist but cannot be read as a file, such as symlinks: left as the parent has them.
    opaque: BTreeSet<String>,
    /// Directories that were not entered (unreadable, or a nested repository).
    opaque_directories: Vec<String>,
}

impl Walk {
    /// Whether the walk cannot say if `path` still exists.
    pub fn is_unknown(&self, path: &str) -> bool {
        self.opaque.contains(path)
            || self
                .opaque_directories
                .iter()
                .any(|directory| path.starts_with(directory.as_str()))
    }
}

impl Scope {
    pub fn new(workdir: &Path, project_root: &Path, composes_names: bool) -> io::Result<Scope> {
        let canonical = fs::canonicalize(project_root)?;
        let relative = canonical
            .strip_prefix(fs::canonicalize(workdir)?)
            .map_err(|_| io::Error::other("the project folder is outside its Git working tree"))?;
        let mut prefix = String::new();
        let mut project_root = workdir.to_path_buf();
        for component in relative.components() {
            let name = component
                .as_os_str()
                .to_str()
                .ok_or_else(|| io::Error::other("the project path is not valid Unicode"))?;
            prefix.push_str(&git_spelling(name, composes_names));
            prefix.push('/');
            // Built on libgit2's spelling of the working tree: it cannot be relied on to take the
            // `\\?\` form that Windows canonicalization returns.
            project_root.push(name);
        }
        Ok(Scope {
            prefix,
            project_root,
            composes_names,
        })
    }

    /// Whether the repository-relative `path` is inside TD-8's commit scope.
    pub fn contains(&self, path: &str) -> bool {
        let Some(relative) = path.strip_prefix(&self.prefix) else {
            return false;
        };
        match relative.split_once('/') {
            Some((SIDECAR_DIRECTORY, sidecar)) => is_portable_sidecar(sidecar),
            _ => {
                is_project_path_enumerable(relative)
                    && is_supported_document_path(Path::new(relative))
            }
        }
    }

    pub fn is_sidecar(&self, path: &str) -> bool {
        path.strip_prefix(&self.prefix)
            .and_then(|relative| relative.split_once('/'))
            .is_some_and(|(first, _)| first == SIDECAR_DIRECTORY)
    }

    /// The path of `path` inside the project's `.emend/` directory, if it is a sidecar.
    pub fn sidecar_path<'a>(&self, path: &'a str) -> Option<&'a str> {
        path.strip_prefix(&self.prefix)?
            .split_once('/')
            .filter(|(first, _)| *first == SIDECAR_DIRECTORY)
            .map(|(_, rest)| rest)
    }

    /// The project's `.emend/.gitignore`, on disk and as a repository-relative path.
    pub fn emend_gitignore(&self) -> (PathBuf, String) {
        (
            self.project_root.join(SIDECAR_DIRECTORY).join(".gitignore"),
            format!("{}{SIDECAR_DIRECTORY}/.gitignore", self.prefix),
        )
    }

    /// `path` as Git records it when it reads it from this checkout's disk.
    pub fn git_spelling<'a>(&self, path: &'a str) -> Cow<'a, str> {
        git_spelling(path, self.composes_names)
    }

    /// Lists the working tree's in-scope files without following any symlink.
    pub fn walk(&self) -> io::Result<Walk> {
        let mut walk = Walk::default();
        // A vanished project folder is an error, never a mass deletion.
        let mut pending = vec![(self.project_root.clone(), self.prefix.clone(), true)];
        while let Some((directory, prefix, is_root)) = pending.pop() {
            let entries = match fs::read_dir(&directory).and_then(Iterator::collect) {
                Ok(entries) => entries,
                Err(error) if is_root => return Err(error),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    eprintln!("Emend's checkpoint skipped an unreadable folder: {error}");
                    walk.opaque_directories.push(prefix);
                    continue;
                }
            };
            let entries: Vec<fs::DirEntry> = entries;
            for entry in entries {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let path = format!("{prefix}{}", self.git_spelling(&name));
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    let visible = is_user_visible(&name, EntryKind::Directory)
                        || (is_root && name == SIDECAR_DIRECTORY)
                        || self.is_sidecar(&path);
                    if !visible {
                        continue;
                    }
                    let child = format!("{path}/");
                    if entry.path().join(".git").symlink_metadata().is_ok() {
                        walk.opaque_directories.push(child);
                    } else {
                        pending.push((entry.path(), child, false));
                    }
                } else if self.contains(&path) {
                    if kind.is_file() {
                        walk.files.insert(path, entry.path());
                    } else {
                        walk.opaque.insert(path);
                    }
                }
            }
        }
        Ok(walk)
    }
}

fn git_spelling(path: &str, composes: bool) -> Cow<'_, str> {
    if !composes || path.is_ascii() {
        return Cow::Borrowed(path);
    }
    let composed = ComposingNormalizerBorrowed::new_nfc().normalize(path);
    // Git joins what macOS split. It never swaps one character for another, as normalization does
    // for some that were never split.
    if composed.chars().count() < path.chars().count() {
        composed
    } else {
        Cow::Borrowed(path)
    }
}

/// Whether a path inside `.emend/` is committed data. Conversations stay uncommitted until the
/// author commits them (TD-8 amended #94).
fn is_portable_sidecar(relative: &str) -> bool {
    let mut components = relative.split('/');
    let first = components.next().unwrap_or_default();
    if first.eq_ignore_ascii_case(CONVERSATIONS_DIRECTORY) {
        return false;
    }
    let name = relative
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    !name.is_empty() && !name.ends_with(".tmp") && !SIDECAR_LITTER.contains(&name.as_str())
}
