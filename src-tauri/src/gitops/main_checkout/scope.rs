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
use crate::store::log::{ErrorValue, ProjectEvent, ProjectLog};

const SIDECAR_DIRECTORY: &str = ".emend";
const CONVERSATIONS_DIRECTORY: &str = "conversations";
/// Files an operating system or an interrupted atomic write leaves behind; never sidecar data.
const SIDECAR_LITTER: [&str; 3] = [".ds_store", "thumbs.db", "desktop.ini"];

/// How a checkout's disk tells names apart, which decides the spellings that name one file.
#[doc(hidden)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NameRules {
    /// Composed and decomposed forms are one name, and Git records the composed one.
    pub composes: bool,
    /// Names that differ only in letter case are one name.
    pub ignores_case: bool,
}

impl NameRules {
    /// One string for every spelling of `path` that names the same file. `/` never takes part in
    /// composition, so this is each name's own rule applied along the path.
    pub fn identity<'a>(self, path: &'a str) -> Cow<'a, str> {
        let composed = if self.composes {
            ComposingNormalizerBorrowed::new_nfc().normalize(path)
        } else {
            Cow::Borrowed(path)
        };
        if self.ignores_case {
            Cow::Owned(composed.chars().flat_map(char::to_lowercase).collect())
        } else {
            composed
        }
    }

    fn same(self, one: &str, other: &str) -> bool {
        self.identity(one) == self.identity(other)
    }

    /// The spelling Git records for `name`, one name that it reads from disk and does not hold.
    fn recorded(self, name: &str) -> Cow<'_, str> {
        if !self.composes {
            return Cow::Borrowed(name);
        }
        let composed = ComposingNormalizerBorrowed::new_nfc().normalize(name);
        // Git joins what macOS split. It never swaps one character for another, as normalization
        // does for some that were never split.
        if composed.chars().count() < name.chars().count() {
            composed
        } else {
            Cow::Borrowed(name)
        }
    }
}

/// The names Git already holds, which a file on disk keeps when it is the same file.
struct HeldNames {
    rules: NameRules,
    /// Each held path, by identity, in every spelling held.
    files: BTreeMap<String, BTreeSet<String>>,
    /// Each folder above a held path, likewise.
    folders: BTreeMap<String, BTreeSet<String>>,
}

impl HeldNames {
    fn new<'a>(rules: NameRules, held: impl Iterator<Item = &'a str>) -> HeldNames {
        let mut files = BTreeMap::new();
        let mut folders = BTreeMap::new();
        let add = |into: &mut BTreeMap<String, BTreeSet<String>>, name: &str| {
            let same = into.entry(rules.identity(name).into_owned());
            same.or_default().insert(name.to_string());
        };
        for path in held {
            add(&mut files, path);
            for (end, _) in path.match_indices('/') {
                add(&mut folders, &path[..end]);
            }
        }
        HeldNames {
            rules,
            files,
            folders,
        }
    }

    /// The path Git records for the file that is at `on_disk`, or `None` where it holds more than
    /// one spelling of the file's whole path.
    fn path_of(&self, on_disk: &str) -> Option<String> {
        let recorded = self.recorded_path(on_disk);
        let Some(held) = self.files.get(self.rules.identity(&recorded).as_ref()) else {
            return Some(self.new_path(on_disk));
        };
        let mut spellings = held.iter();
        let (Some(held), None) = (spellings.next(), spellings.next()) else {
            return None;
        };
        // The folder keeps the spelling Git holds the file under. A document renamed only in case
        // takes its new name.
        let by_case = NameRules {
            ignores_case: false,
            ..self.rules
        };
        let (folder, held_name) = split_name(held);
        let (_, name) = split_name(&recorded);
        Some(if by_case.same(held_name, name) {
            held.clone()
        } else {
            format!("{folder}{name}")
        })
    }

    /// The path for a file Git does not hold. The deepest folder above it that Git holds is spelled
    /// as on disk if Git holds that spelling, and otherwise as the held spelling that sorts first by
    /// bytes. The names below it are as on disk.
    fn new_path(&self, on_disk: &str) -> String {
        for (end, _) in on_disk.rmatch_indices('/') {
            let folder = self.recorded_path(&on_disk[..end]);
            if let Some(held) = self.folders.get(self.rules.identity(&folder).as_ref()) {
                let chosen = held.get(&folder).or_else(|| held.first());
                let below = self.recorded_path(&on_disk[end..]);
                return format!("{}{below}", chosen.unwrap_or(&folder));
            }
        }
        self.recorded_path(on_disk)
    }

    /// `path` with each of its names spelled as Git records a name it does not hold.
    fn recorded_path(&self, path: &str) -> String {
        let names: Vec<_> = path
            .split('/')
            .map(|name| self.rules.recorded(name))
            .collect();
        names.join("/")
    }
}

/// `path` split before its last name, the folder keeping its trailing `/`.
fn split_name(path: &str) -> (&str, &str) {
    path.split_at(path.rfind('/').map_or(0, |slash| slash + 1))
}

/// The open project's place inside its checkout.
pub(super) struct Scope {
    /// The folders from the working directory down to the project root, as the disk spells them.
    folders: Vec<String>,
    project_root: PathBuf,
    rules: NameRules,
    /// Where a folder the walk cannot read is recorded.
    pub log: ProjectLog,
}

/// What the working tree holds inside the scope, by repository-relative path as the disk spells it.
#[derive(Default)]
pub(super) struct Walk {
    rules: NameRules,
    /// Regular files in scope.
    files: BTreeMap<String, PathBuf>,
    /// The identities of paths that exist but cannot be read as a file, such as symlinks: left as
    /// the parent has them.
    opaque: BTreeSet<String>,
    /// The identities of directories that were not entered (unreadable, or a nested repository).
    opaque_directories: Vec<String>,
}

impl Walk {
    /// Whether the walk cannot say if `path` still exists.
    pub fn is_unknown(&self, path: &str) -> bool {
        let path = self.rules.identity(path);
        self.opaque.contains(path.as_ref())
            || self
                .opaque_directories
                .iter()
                .any(|directory| path.starts_with(directory.as_str()))
    }

    /// The files by the path Git records for each, given every path Git `held`. `None` where two
    /// spellings of one file's path leave that open.
    pub fn files_as_recorded<'a>(
        &self,
        held: impl Iterator<Item = &'a str>,
    ) -> Option<BTreeMap<String, &Path>> {
        let held = HeldNames::new(self.rules, held);
        let mut files = BTreeMap::new();
        for (on_disk, file) in &self.files {
            if files
                .insert(held.path_of(on_disk)?, file.as_path())
                .is_some()
            {
                return None;
            }
        }
        Some(files)
    }
}

impl Scope {
    pub fn new(workdir: &Path, project_root: &Path, rules: NameRules) -> io::Result<Scope> {
        let canonical = fs::canonicalize(project_root)?;
        let relative = canonical
            .strip_prefix(fs::canonicalize(workdir)?)
            .map_err(|_| io::Error::other("the project folder is outside its Git working tree"))?;
        let mut folders = Vec::new();
        // Built on libgit2's spelling of the working tree: it cannot be relied on to take the
        // `\\?\` form that Windows canonicalization returns.
        let mut project_root = workdir.to_path_buf();
        for component in relative.components() {
            let name = component
                .as_os_str()
                .to_str()
                .ok_or_else(|| io::Error::other("the project path is not valid Unicode"))?;
            folders.push(name.to_string());
            project_root.push(name);
        }
        Ok(Scope {
            folders,
            project_root,
            rules,
            log: ProjectLog::default(),
        })
    }

    pub fn rules(&self) -> NameRules {
        self.rules
    }

    /// The part of the repository-relative `path` inside the project, in whatever spelling Git or
    /// the disk gives the folders above it. Every other question about scope starts here.
    fn inside<'a>(&self, path: &'a str) -> Option<&'a str> {
        let mut rest = path;
        for folder in &self.folders {
            let (name, below) = rest.split_once('/')?;
            if !self.rules.same(name, folder) {
                return None;
            }
            rest = below;
        }
        Some(rest)
    }

    /// Whether the repository-relative `path` is inside TD-8's commit scope.
    pub fn contains(&self, path: &str) -> bool {
        if let Some(sidecar) = self.sidecar_path(path) {
            return is_portable_sidecar(sidecar);
        }
        self.inside(path).is_some_and(|relative| {
            is_project_path_enumerable(relative) && is_supported_document_path(Path::new(relative))
        })
    }

    pub fn is_sidecar(&self, path: &str) -> bool {
        self.sidecar_path(path).is_some()
    }

    /// The path of `path` inside the project's `.emend/` directory, if it is a sidecar.
    pub fn sidecar_path<'a>(&self, path: &'a str) -> Option<&'a str> {
        let (first, rest) = self.inside(path)?.split_once('/')?;
        self.rules.same(first, SIDECAR_DIRECTORY).then_some(rest)
    }

    /// The project's `.emend/.gitignore` on disk.
    pub fn emend_gitignore(&self) -> PathBuf {
        self.project_root.join(SIDECAR_DIRECTORY).join(".gitignore")
    }

    /// Whether `path` is that file.
    pub fn is_emend_gitignore(&self, path: &str) -> bool {
        self.sidecar_path(path)
            .is_some_and(|sidecar| self.rules.same(sidecar, ".gitignore"))
    }

    /// Lists the working tree's in-scope files without following any symlink.
    pub fn walk(&self) -> io::Result<Walk> {
        let mut walk = Walk {
            rules: self.rules,
            ..Walk::default()
        };
        let identity = |path: &str| self.rules.identity(path).into_owned();
        let prefix = self.folders.iter().map(|folder| format!("{folder}/"));
        // A vanished project folder is an error, never a mass deletion.
        let mut pending = vec![(self.project_root.clone(), prefix.collect::<String>(), true)];
        while let Some((directory, prefix, is_root)) = pending.pop() {
            let entries = match fs::read_dir(&directory).and_then(Iterator::collect) {
                Ok(entries) => entries,
                Err(error) if is_root => return Err(error),
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    self.log
                        .record(ProjectEvent::CheckpointFolderSkipped(ErrorValue::io(
                            &error,
                        )));
                    walk.opaque_directories.push(identity(&prefix));
                    continue;
                }
            };
            let entries: Vec<fs::DirEntry> = entries;
            for entry in entries {
                let Ok(name) = entry.file_name().into_string() else {
                    continue;
                };
                let path = format!("{prefix}{name}");
                let kind = entry.file_type()?;
                if kind.is_dir() {
                    let visible = is_user_visible(&name, EntryKind::Directory)
                        || (is_root && self.rules.same(&name, SIDECAR_DIRECTORY))
                        || self.is_sidecar(&path);
                    if !visible {
                        continue;
                    }
                    let child = format!("{path}/");
                    if entry.path().join(".git").symlink_metadata().is_ok() {
                        walk.opaque_directories.push(identity(&child));
                    } else {
                        pending.push((entry.path(), child, false));
                    }
                } else if self.contains(&path) {
                    if kind.is_file() {
                        walk.files.insert(path, entry.path());
                    } else {
                        walk.opaque.insert(identity(&path));
                    }
                }
            }
        }
        Ok(walk)
    }
}

/// Whether a path inside `.emend/` is committed data. Conversations stay uncommitted until the
/// author commits them (TD-8 amended #94).
pub(in crate::gitops) fn is_portable_sidecar(relative: &str) -> bool {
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
