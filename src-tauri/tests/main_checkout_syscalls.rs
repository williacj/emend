// ABOUTME: What the automatic checkpoint asks of the filesystem on Linux: every object flushed before
// ABOUTME: a ref names it, and a deferral where hard links are refused (tech-design §3.2c (2), (5)).
#![cfg(target_os = "linux")]

// This binary defines `fsync` and `linkat` itself, so it sees the calls that both libgit2 and std
// make and passes them on to the kernel. libgit2's fsync option is process-wide, and the first
// checkpoint of a process is the one that can miss it, so only one test here may get as far as
// writing objects: the other two defer before that.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, c_int};
use std::fs;
use std::os::unix::fs::{symlink, MetadataExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use emend_lib::gitops::main_checkout::{Checkpoint, CommitIdentity, Deferral, MainCheckout};
use tempfile::TempDir;

thread_local! {
    static FLUSHED: RefCell<BTreeSet<u64>> = const { RefCell::new(BTreeSet::new()) };
    static LINKS_REFUSED: Cell<bool> = const { Cell::new(false) };
}

#[no_mangle]
extern "C" fn fsync(descriptor: c_int) -> c_int {
    if let Ok(metadata) = fs::metadata(format!("/proc/self/fd/{descriptor}")) {
        FLUSHED.with_borrow_mut(|flushed| flushed.insert(metadata.ino()));
    }
    // SAFETY: the arguments are the caller's own, for the system call this function stands for.
    unsafe { libc::syscall(libc::SYS_fsync, descriptor) as c_int }
}

#[no_mangle]
extern "C" fn linkat(
    from_directory: c_int,
    from: *const c_char,
    to_directory: c_int,
    to: *const c_char,
    flags: c_int,
) -> c_int {
    // SAFETY: as in `fsync`; `__errno_location` is always valid to write on its own thread.
    unsafe {
        if LINKS_REFUSED.get() {
            *libc::__errno_location() = libc::EPERM;
            return -1;
        }
        libc::syscall(
            libc::SYS_linkat,
            from_directory,
            from,
            to_directory,
            to,
            flags,
        ) as c_int
    }
}

fn git(directory: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// A repository on `main` with one commit, then an edited document.
fn edited_repository() -> TempDir {
    let repo = tempfile::tempdir().unwrap();
    for args in [
        &["init", "--quiet", "--initial-branch=main"][..],
        &["config", "user.name", "Author"],
        &["config", "user.email", "author@example.invalid"],
        &["config", "commit.gpgsign", "false"],
    ] {
        git(repo.path(), args);
    }
    fs::write(repo.path().join("a.md"), "one\n").unwrap();
    git(repo.path(), &["add", "-A"]);
    git(repo.path(), &["commit", "--quiet", "-m", "start"]);
    fs::write(repo.path().join("a.md"), "two\n").unwrap();
    repo
}

/// Every file under `directory`, with its inode.
fn files_under(directory: &Path) -> BTreeMap<PathBuf, u64> {
    let mut found = BTreeMap::new();
    for entry in fs::read_dir(directory).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files_under(&path));
        } else {
            found.insert(path.clone(), fs::metadata(path).unwrap().ino());
        }
    }
    found
}

fn checkpoint(project: &Path) -> Result<Checkpoint, String> {
    MainCheckout::new(project)
        .checkpoint(
            &CommitIdentity::without_account(),
            git2::Time::new(1_800_000_000, 0),
        )
        .map_err(|error| error.to_string())
}

#[test]
fn the_first_checkpoint_of_a_process_flushes_every_object_it_writes() {
    let repo = edited_repository();
    fs::create_dir(repo.path().join("deep")).unwrap();
    fs::write(repo.path().join("deep/b.md"), "b\n").unwrap();
    let objects = repo.path().join(".git/objects");
    let before = files_under(&objects);

    let outcome = checkpoint(repo.path());

    assert!(
        matches!(outcome, Ok(Checkpoint::Committed(_))),
        "{outcome:?}"
    );
    let mut written = files_under(&objects);
    written.retain(|path, _| !before.contains_key(path));
    // Two blobs, two trees and the commit.
    assert_eq!(written.len(), 5);
    let unflushed: Vec<_> = FLUSHED.with_borrow(|flushed| {
        written
            .iter()
            .filter(|(_, inode)| !flushed.contains(inode))
            .collect()
    });
    assert!(unflushed.is_empty(), "never flushed: {unflushed:?}");
}

/// Checks that a checkpoint defers for want of hard links, leaving the Git directory as it was.
fn assert_defers_having_written_nothing(repo: &Path) {
    // The lane file is created once and never removed.
    fs::write(repo.join(".git/emend-checkout.lock"), "").unwrap();
    let before = files_under(&repo.join(".git"));

    let outcome = checkpoint(repo);

    assert_eq!(
        outcome,
        Ok(Checkpoint::Deferred(Deferral::LinksUnsupported))
    );
    assert_eq!(files_under(&repo.join(".git")), before);
}

#[test]
fn a_filesystem_that_refuses_hard_links_defers_having_written_nothing() {
    let repo = edited_repository();
    LINKS_REFUSED.set(true);

    assert_defers_having_written_nothing(repo.path());
}

#[test]
fn branches_on_another_filesystem_defer_having_written_nothing() {
    let repo = edited_repository();
    let elsewhere = tempfile::tempdir_in("/dev/shm").unwrap();
    let branches = repo.path().join(".git/refs/heads");
    let device = |path: &Path| fs::metadata(path).unwrap().dev();
    assert_ne!(device(elsewhere.path()), device(&branches));
    fs::copy(branches.join("main"), elsewhere.path().join("main")).unwrap();
    fs::remove_dir_all(&branches).unwrap();
    symlink(elsewhere.path(), &branches).unwrap();

    assert_defers_having_written_nothing(repo.path());
}
