// ABOUTME: Shared `.emend/.gitignore` maintenance (TD-12) for every machine-local runtime sidecar:
// ABOUTME: keeps an exclusion rule in force by appending only, and asks what a version ignores.

//! TD-12: TD-4 commits all of `.emend/` by default, but per-machine runtime state is meaningless
//! off-machine and must never travel through checkpoint commits or review sync. The recorded
//! exclusion mechanism is a **committed** `.emend/.gitignore` that each runtime sidecar's own
//! module maintains; this module is the one shared implementation, so a caller never reimplements
//! the same idempotent append.
//!
//! **The excluded list is exactly `tab-session.json`, and `store::tab_session` is the one
//! production caller** (TD-12 amended, 2026-08-14). TD-20 moved the ownership registry — formerly
//! `.cowrite/lock*`, this module's other caller — out of the project folder entirely and into
//! per-user app-local data, where nothing needs excluding because nothing is committed. TD-12's
//! standing rule is unchanged and now covers the whole list: **every future addition names its own
//! file in its own decision-log line**, so a new caller is a recorded decision, never a quiet
//! second `ensure_pattern` call.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use git2::Repository;

use super::log::{ErrorValue, ProjectEvent, ProjectLog};

/// Ensures a `pattern` line in `emend_dir`'s `.gitignore` is in force, appending `comment` and that
/// line where the rule is missing or a later line cancels it (TD-12 amended #265). Only ever
/// appends, so every existing byte stays where it is, and writes nothing while the rule is in
/// force. `pattern` is a plain file name in `emend_dir`, which is the project's `.emend/` directory
/// itself (not the project root) and is created if missing. An error means the rule is not in force.
pub fn ensure_pattern(
    emend_dir: &Path,
    pattern: &str,
    comment: &str,
    log: &ProjectLog,
) -> io::Result<()> {
    fs::create_dir_all(emend_dir)?;
    let path = emend_dir.join(".gitignore");
    // Git does not read a `.gitignore` that is a symbolic link, so no rule in one is in force.
    if fs::symlink_metadata(&path).is_ok_and(|found| found.is_symlink()) {
        return Err(io::Error::other(
            ".emend/.gitignore is a symbolic link, which Git does not read",
        ));
    }
    let existing = match fs::read(&path) {
        Ok(content) => content,
        Err(e) if e.kind() == io::ErrorKind::NotFound => Vec::new(),
        Err(e) => return Err(e),
    };
    if is_in_force(emend_dir, &existing, pattern, log)? {
        return Ok(());
    }
    let separator = if existing.is_empty() || existing.ends_with(b"\n") {
        ""
    } else {
        "\n"
    };
    OpenOptions::new()
        .append(true)
        .create(true)
        .open(&path)?
        .write_all(format!("{separator}{comment}\n{pattern}\n").as_bytes())
}

/// Whether `content` holds the `pattern` line and no later line cancels it. Git goes by the last
/// line that matches a name, so only the lines after the rule can.
fn is_in_force(
    emend_dir: &Path,
    content: &[u8],
    pattern: &str,
    log: &ProjectLog,
) -> io::Result<bool> {
    let content = content.strip_prefix(b"\xef\xbb\xbf").unwrap_or(content);
    let lines: Vec<&[u8]> = content
        .split(|&byte| byte == b'\n')
        .map(as_git_reads)
        .collect();
    let Some(rule) = lines.iter().rposition(|line| *line == pattern.as_bytes()) else {
        return Ok(false);
    };
    let later = &lines[rule + 1..];
    if !later.iter().any(|line| line.starts_with(b"!")) {
        return Ok(true);
    }
    // Each line is asked alone and without its `!`, so that the answer is only whether it matches.
    let alone: Vec<Vec<u8>> = later
        .iter()
        .map(|line| for_libgit2(line.strip_prefix(b"!").unwrap_or(line)))
        .collect();
    let scratch = tempfile::tempdir()?;
    let mut probe = IgnoreProbe::load(scratch.path().join("probe"), &alone)?;
    probe.log = log.clone();
    probe.fold_case_as(emend_dir)?;
    for (version, line) in later.iter().enumerate().rev() {
        if probe
            .version_ignores(version, pattern)
            .map_err(io::Error::other)?
        {
            return Ok(!line.starts_with(b"!"));
        }
    }
    Ok(true)
}

/// A line without what Git disregards: the carriage return of a CRLF ending, a NUL and all after
/// it, and trailing spaces.
fn as_git_reads(line: &[u8]) -> &[u8] {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let mut line = line.split(|&byte| byte == 0).next().unwrap_or(line);
    while let Some(shorter) = line.strip_suffix(b" ") {
        line = shorter;
    }
    line
}

/// `line` with every byte outside printable ASCII replaced, so that libgit2 matches it as Git does.
/// libgit2 ends a pattern at a vertical tab or form feed (and never returns from one that starts
/// with either), trims a trailing tab, and reads a leading byte-order mark as the file's. The names
/// asked about are printable ASCII, and each replacement is on the same side of all of them as the
/// byte it replaces, so a line matches the same names, bracket ranges included. A line ending in a
/// backslash that escapes nothing matches no name in Git, but can in libgit2, so it is left empty.
fn for_libgit2(line: &[u8]) -> Vec<u8> {
    let backslashes = line.iter().rev().take_while(|&&byte| byte == b'\\').count();
    if backslashes % 2 == 1 {
        return Vec::new();
    }
    line.iter()
        .map(|&byte| match byte {
            0x00..=0x1f => 0x01,
            0x20..=0x7e => byte,
            _ => 0x7f,
        })
        .collect()
}

/// Versions of `.emend/.gitignore` alone, asked through a scratch repository so that none of the
/// author's other ignore rules answer for them. Each version has a folder of its own there, so that
/// none can negate another's rule.
pub(crate) struct IgnoreProbe {
    directory: PathBuf,
    repo: Repository,
    versions: usize,
    /// Where a probe that cannot be removed is recorded.
    pub(crate) log: ProjectLog,
}

impl IgnoreProbe {
    /// Creates `directory`, and removes it when the probe is dropped.
    pub(crate) fn load(directory: PathBuf, versions: &[Vec<u8>]) -> io::Result<IgnoreProbe> {
        let repo = Repository::init(&directory).map_err(io::Error::other)?;
        let probe = IgnoreProbe {
            directory,
            repo,
            versions: versions.len(),
            log: ProjectLog::default(),
        };
        probe
            .repo
            .config()
            .and_then(|mut config| {
                let absent = probe.directory.join("no-excludes");
                config.set_str("core.excludesfile", &absent.to_string_lossy())
            })
            .map_err(io::Error::other)?;
        let exclude = probe.repo.path().join("info").join("exclude");
        if exclude.exists() {
            fs::remove_file(exclude)?;
        }
        for (version, bytes) in versions.iter().enumerate() {
            let folder = probe.directory.join(version.to_string());
            fs::create_dir(&folder)?;
            fs::write(folder.join(".gitignore"), bytes)?;
        }
        Ok(probe)
    }

    /// Matches names with the case folding of the repository `project_path` lies in, if any.
    fn fold_case_as(&self, project_path: &Path) -> io::Result<()> {
        let folds = Repository::discover(project_path)
            .and_then(|project| project.config()?.get_bool("core.ignorecase"));
        if let Ok(folds) = folds {
            self.repo
                .config()
                .and_then(|mut config| config.set_bool("core.ignorecase", folds))
                .map_err(io::Error::other)?;
        }
        Ok(())
    }

    /// Whether any version ignores `sidecar`, a path inside `.emend/`.
    pub(crate) fn ignores(&self, sidecar: &str) -> Result<bool, git2::Error> {
        for version in 0..self.versions {
            if self.version_ignores(version, sidecar)? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn version_ignores(&self, version: usize, sidecar: &str) -> Result<bool, git2::Error> {
        self.repo.is_path_ignored(format!("{version}/{sidecar}"))
    }
}

impl Drop for IgnoreProbe {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.directory) {
            self.log
                .record(ProjectEvent::IgnoreProbeRemovalFailed(ErrorValue::io(
                    &error,
                )));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    /// TD-12's excluded list, and the sample this module's own behavior tests append — the one
    /// pattern a production caller actually passes.
    const SESSION_PATTERN: &str = "tab-session.json";

    #[test]
    fn adds_the_pattern_and_comment_to_a_fresh_gitignore() {
        let dir = TempDir::new().unwrap();
        let emend_dir = dir.path().join(".emend");

        ensure_pattern(
            &emend_dir,
            SESSION_PATTERN,
            "# comment",
            &ProjectLog::default(),
        )
        .unwrap();

        let content = fs::read_to_string(emend_dir.join(".gitignore")).unwrap();
        assert!(content.lines().any(|l| l == "# comment"));
        assert!(content.lines().any(|l| l == SESSION_PATTERN));
    }

    #[test]
    fn preserves_existing_entries_when_appending() {
        let dir = TempDir::new().unwrap();
        let emend_dir = dir.path().join(".emend");
        fs::create_dir_all(&emend_dir).unwrap();
        fs::write(emend_dir.join(".gitignore"), "custom-entry\n").unwrap();

        ensure_pattern(
            &emend_dir,
            SESSION_PATTERN,
            "# comment",
            &ProjectLog::default(),
        )
        .unwrap();

        let content = fs::read_to_string(emend_dir.join(".gitignore")).unwrap();
        assert!(content.lines().any(|l| l == "custom-entry"));
        assert!(content.lines().any(|l| l == SESSION_PATTERN));
    }

    #[test]
    fn is_byte_identical_when_the_pattern_is_already_present() {
        let dir = TempDir::new().unwrap();
        let emend_dir = dir.path().join(".emend");
        fs::create_dir_all(&emend_dir).unwrap();
        let existing = format!("custom-entry\n{SESSION_PATTERN}\n");
        fs::write(emend_dir.join(".gitignore"), &existing).unwrap();

        ensure_pattern(
            &emend_dir,
            SESSION_PATTERN,
            "# comment",
            &ProjectLog::default(),
        )
        .unwrap();

        assert_eq!(
            fs::read_to_string(emend_dir.join(".gitignore")).unwrap(),
            existing
        );
    }

    #[test]
    fn distinct_patterns_from_distinct_callers_coexist() {
        let dir = TempDir::new().unwrap();
        let emend_dir = dir.path().join(".emend");

        ensure_pattern(
            &emend_dir,
            SESSION_PATTERN,
            "# tab session",
            &ProjectLog::default(),
        )
        .unwrap();
        ensure_pattern(
            &emend_dir,
            "some-future-sidecar.json",
            "# a future addition",
            &ProjectLog::default(),
        )
        .unwrap();

        let content = fs::read_to_string(emend_dir.join(".gitignore")).unwrap();
        assert!(content.lines().any(|l| l == SESSION_PATTERN));
        assert!(content.lines().any(|l| l == "some-future-sidecar.json"));
    }

    #[test]
    fn creates_the_emend_dir_if_it_does_not_exist_yet() {
        let dir = TempDir::new().unwrap();
        let emend_dir = dir.path().join(".emend");
        assert!(!emend_dir.exists());

        ensure_pattern(
            &emend_dir,
            SESSION_PATTERN,
            "# comment",
            &ProjectLog::default(),
        )
        .unwrap();

        assert!(emend_dir.join(".gitignore").exists());
    }
}

/// TD-12 amended (2026-08-14): the excluded list is exactly `tab-session.json`, so exactly one
/// module may reach [`ensure_pattern`], and the relocated ownership registry's pattern must survive
/// nowhere. Both are properties of the *source tree*, not of any one call, so both are checked by
/// reading it (card #1746 criterion 6). A source scan is the weaker of the two available
/// mechanisms — module privacy would enforce the caller set by construction — but TD-12's amendment
/// and this card both keep `store::gitignore` a `store::` sibling, so privacy is not available
/// without contradicting them.
#[cfg(test)]
mod caller_set_tests {
    use crate::test_support;

    /// This module's own file, which necessarily names anything the scan looks for.
    const SELF: &str = "src/store/gitignore.rs";

    /// Shipped backend sources containing `needle`, excluding this module's own file.
    fn shipped_sources_naming(needle: &str) -> Vec<String> {
        test_support::shipped_sources_naming(needle, SELF)
    }

    #[test]
    fn ensure_pattern_has_exactly_one_production_caller() {
        // The bare identifier, not a `gitignore::`-qualified call: a caller that does
        // `use crate::store::gitignore::ensure_pattern;` and then calls it unqualified adds exactly
        // the caller this pins, and a qualified-call needle would not see it.
        let callers = shipped_sources_naming("ensure_pattern");

        // A positive allowlist. Naming the one sanctioned caller fails on *any* new one, where a
        // denylist of the callers this card removed would pass for every caller added next.
        assert_eq!(callers, vec!["src/store/tab_session.rs".to_string()]);
    }

    #[test]
    fn no_shipped_source_still_writes_the_relocated_registrys_gitignore_pattern() {
        // Assembled rather than written out, so this assertion is not itself an occurrence.
        let survivors = shipped_sources_naming(&format!("\"lock{}\"", '*'));

        assert!(
            survivors.is_empty(),
            "the relocated registry's `.emend/.gitignore` pattern survives in {survivors:?}"
        );
    }
}
