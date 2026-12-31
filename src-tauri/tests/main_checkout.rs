// ABOUTME: Real-repository tests for the automatic checkpoint (TD-8): its scope, its deferrals and
// ABOUTME: the §3.2c (10) race cases, driving real libgit2 and real Git. Its own binary, because the
// ABOUTME: Git processes it spawns would briefly inherit other tests' OS locks.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, SystemTime};

use emend_lib::agent::project::OpenProject;
use emend_lib::gitops::main_checkout::{
    Checkpoint, CheckpointError, CommitIdentity, Deferral, MainCheckout, NameRules, Reflog, Step,
};
use fs4::{FileExt, TryLockError};
use tempfile::TempDir;

/// A real repository on `main` with one commit, and the project inside it.
struct Repo {
    dir: TempDir,
}

impl Repo {
    fn empty() -> Repo {
        let repo = Repo {
            dir: tempfile::tempdir().unwrap(),
        };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.git(&["config", "user.name", "Author"]);
        repo.git(&["config", "user.email", "author@example.invalid"]);
        repo.git(&["config", "commit.gpgsign", "false"]);
        repo.git(&["config", "core.autocrlf", "false"]);
        repo
    }

    fn new() -> Repo {
        let repo = Repo::empty();
        repo.write("a.md", "one\n");
        repo.write("code.rs", "fn main() {}\n");
        repo.commit_all("start");
        repo
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn file(&self, relative: &str) -> PathBuf {
        self.path().join(relative)
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.file(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn try_git(&self, args: &[&str]) -> bool {
        git_in(self.path(), args).status.success()
    }

    fn git(&self, args: &[&str]) -> String {
        let output = git_in(self.path(), args);
        assert!(
            output.status.success(),
            "git {args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8(output.stdout).unwrap().trim().to_string()
    }

    fn commit_all(&self, message: &str) {
        self.git(&["add", "-A"]);
        self.git(&["commit", "--quiet", "-m", message]);
    }

    fn head(&self) -> String {
        self.git(&["rev-parse", "main"])
    }

    fn index_bytes(&self) -> Vec<u8> {
        fs::read(self.file(".git/index")).unwrap()
    }

    /// Every ref with its value, and `HEAD` as written.
    fn refs(&self) -> String {
        format!(
            "{}\n{}",
            fs::read_to_string(self.file(".git/HEAD")).unwrap(),
            self.git(&["for-each-ref"])
        )
    }

    /// The paths the last commit on `main` changed, with Git's status letter.
    fn changed(&self) -> BTreeMap<String, String> {
        self.git(&[
            "diff-tree",
            "-r",
            "--no-commit-id",
            "--no-renames",
            "--name-status",
            "main",
        ])
        .lines()
        .map(|line| {
            let (status, path) = line.split_once('\t').unwrap();
            (path.to_string(), status.to_string())
        })
        .collect()
    }

    fn changed_paths(&self) -> Vec<String> {
        self.changed().into_keys().collect()
    }

    /// The reflogs' bytes, `None` for one that does not exist.
    fn reflogs(&self) -> [Option<Vec<u8>>; 2] {
        [".git/logs/refs/heads/main", ".git/logs/HEAD"].map(|log| fs::read(self.file(log)).ok())
    }

    /// Emend's and Git's lock, pin and journal files still present.
    fn leftovers(&self) -> Vec<String> {
        leftovers_in(&self.file(".git"))
    }

    fn checkpoint(&self) -> Checkpoint {
        checkpoint_at(self.path())
    }

    fn checkpoint_observed(
        &self,
        observer: &mut dyn FnMut(Step) -> ControlFlow<()>,
    ) -> Result<Checkpoint, CheckpointError> {
        MainCheckout::new(self.path()).checkpoint_observed(&identity(), when(), observer)
    }

    /// Runs `action` once, at `step`.
    fn checkpoint_injecting(&self, step: Step, action: impl FnOnce(&Repo)) -> Checkpoint {
        let mut action = Some(action);
        let outcome = self
            .checkpoint_observed(&mut |reached| {
                if reached == step {
                    if let Some(action) = action.take() {
                        action(self);
                    }
                }
                ControlFlow::Continue(())
            })
            .unwrap();
        assert!(action.is_none(), "the checkpoint never reached {step:?}");
        outcome
    }

    /// Simulates the process dying at `step`.
    fn crash_at(&self, step: Step) {
        let mut reached = false;
        let result = self.checkpoint_observed(&mut |at| {
            if at == step {
                reached = true;
                return ControlFlow::Break(());
            }
            ControlFlow::Continue(())
        });
        assert!(reached, "the checkpoint never reached {step:?}");
        assert!(result.is_err());
    }
}

fn git_in(directory: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .args(args)
        .current_dir(directory)
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap()
}

fn leftovers_in(git_dir: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(git_dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .filter(|name| {
            name != "emend-checkout.lock" && (name.ends_with(".lock") || name.starts_with("emend-"))
        })
        .collect();
    if git_dir.join("refs/heads/main.lock").exists() {
        found.push("refs/heads/main.lock".into());
    }
    found.sort();
    found
}

fn identity() -> CommitIdentity {
    CommitIdentity::without_account()
}

fn when() -> git2::Time {
    git2::Time::new(1_800_000_000, 60)
}

fn checkpoint_at(project: &Path) -> Checkpoint {
    MainCheckout::new(project)
        .checkpoint(&identity(), when())
        .unwrap()
}

fn assert_committed(outcome: Checkpoint) {
    assert!(
        matches!(outcome, Checkpoint::Committed(_)),
        "expected a commit, got {outcome:?}"
    );
}

#[test]
fn a_folder_without_a_repository_is_left_alone() {
    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("a.md"), "draft\n").unwrap();

    assert_eq!(checkpoint_at(plain.path()), Checkpoint::Unversioned);

    let names: Vec<_> = fs::read_dir(plain.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.md"]);
}

/// Runs a checkpoint that must defer for `reason` and leave `HEAD`, the index and every ref alone.
fn assert_defers_untouched(repo: &Repo, reason: Deferral) {
    let (refs, index) = (repo.refs(), repo.index_bytes());

    assert_eq!(repo.checkpoint(), Checkpoint::Deferred(reason));

    assert_eq!(repo.refs(), refs);
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_detached_head_defers() {
    let repo = Repo::new();
    repo.git(&["switch", "--quiet", "--detach"]);
    repo.write("a.md", "two\n");

    assert_defers_untouched(&repo, Deferral::DetachedHead);
}

/// `main` and `other` each change `a.md` differently.
fn diverged() -> Repo {
    let repo = Repo::new();
    repo.git(&["switch", "--quiet", "-c", "other"]);
    repo.write("a.md", "other\n");
    repo.commit_all("other");
    repo.git(&["switch", "--quiet", "main"]);
    repo.write("a.md", "main\n");
    repo.commit_all("main");
    repo
}

#[test]
fn a_merge_in_progress_defers() {
    let repo = diverged();
    assert!(!repo.try_git(&["merge", "other"]));

    assert_defers_untouched(&repo, Deferral::OperationInProgress);
}

#[test]
fn a_rebase_in_progress_defers() {
    let repo = diverged();
    assert!(!repo.try_git(&["rebase", "other"]));
    let (refs, index) = (repo.refs(), repo.index_bytes());

    // A stopped rebase detaches HEAD, so either reason is a true one.
    assert!(matches!(repo.checkpoint(), Checkpoint::Deferred(_)));

    assert_eq!(repo.refs(), refs);
    assert_eq!(repo.index_bytes(), index);
}

#[test]
fn a_cherry_pick_in_progress_defers() {
    let repo = diverged();
    assert!(!repo.try_git(&["cherry-pick", "other"]));

    assert_defers_untouched(&repo, Deferral::OperationInProgress);
}

#[test]
fn another_checked_out_branch_defers_and_commits_nothing() {
    let repo = Repo::new();
    repo.git(&["switch", "--quiet", "-c", "feature"]);
    repo.write("a.md", "two\n");

    assert_defers_untouched(&repo, Deferral::NotMain);
}

#[test]
fn an_unborn_main_defers() {
    let repo = Repo::empty();
    repo.write("a.md", "one\n");

    assert_eq!(
        repo.checkpoint(),
        Checkpoint::Deferred(Deferral::UnbornBranch)
    );
}

#[test]
fn a_reftable_repository_defers() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    let index = repo.index_bytes();
    let config = repo.file(".git/config");
    let mut text = fs::read_to_string(&config).unwrap();
    text.push_str("[core]\n\trepositoryformatversion = 1\n[extensions]\n\trefStorage = reftable\n");
    fs::write(config, text).unwrap();

    assert_eq!(
        repo.checkpoint(),
        Checkpoint::Deferred(Deferral::UnsupportedRefStorage)
    );
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_commit_holds_only_supported_documents_and_portable_sidecars() {
    let repo = Repo::new();
    let start = repo.head();
    for path in [
        "a.md",
        "notes.markdown",
        "b.mdown",
        "c.mkd",
        "d.MKDN",
        "plain.txt",
        "chapters/deep.md",
        ".claude/skills/s/SKILL.md",
        ".emend/docs.json",
        ".emend/comments/doc/author.jsonl",
        ".emend/changes/x.json",
        ".emend/conversations/c1/author-device.jsonl",
        ".emend/docs.json.tmp",
        ".emend/.DS_Store",
        "code.rs",
        "data.json",
        "node_modules/pkg/README.md",
        "build/out.md",
    ] {
        repo.write(path, "changed\n");
    }

    assert_committed(repo.checkpoint());

    assert_eq!(
        repo.changed_paths(),
        [
            ".claude/skills/s/SKILL.md",
            ".emend/changes/x.json",
            ".emend/comments/doc/author.jsonl",
            ".emend/docs.json",
            "a.md",
            "b.mdown",
            "c.mkd",
            "chapters/deep.md",
            "d.MKDN",
            "notes.markdown",
            "plain.txt",
        ]
    );
    assert_eq!(repo.git(&["rev-parse", "main^"]), start);
    assert_eq!(
        repo.git(&["log", "-1", "--format=%an <%ae>|%cn <%ce>", "main"]),
        "Emend <noreply@emend.invalid>|Emend <noreply@emend.invalid>"
    );
    // The index followed the ref: nothing committed shows as staged.
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "");
    assert_eq!(repo.leftovers(), Vec::<String>::new());
    let reflog = repo.git(&["reflog", "show", "main", "-1", "--format=%H %gs"]);
    assert!(reflog.starts_with(&repo.head()) && reflog.contains("checkpoint: "));
}

#[test]
fn the_message_names_the_document() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    repo.write(".emend/docs.json", "{}\n");

    assert_committed(repo.checkpoint());

    assert_eq!(
        repo.git(&["log", "-1", "--format=%s", "main"]),
        "checkpoint: a.md and 1 more"
    );
}

#[test]
fn a_project_in_a_subfolder_commits_only_its_own_files() {
    let repo = Repo::new();
    repo.write("a.md", "outside\n");
    repo.write("book/chapter.md", "inside\n");
    repo.write("book/.emend/docs.json", "{}\n");
    repo.write(".emend/docs.json", "{}\n");

    assert_committed(checkpoint_at(&repo.file("book")));

    assert_eq!(
        repo.changed_paths(),
        ["book/.emend/docs.json", "book/chapter.md"]
    );
}

#[test]
fn deleted_documents_and_sidecars_are_recorded() {
    let repo = Repo::new();
    repo.write("gone/b.md", "b\n");
    repo.write(".emend/changes/x.json", "{}\n");
    repo.commit_all("more");
    fs::remove_file(repo.file("a.md")).unwrap();
    fs::remove_dir_all(repo.file("gone")).unwrap();
    fs::remove_file(repo.file(".emend/changes/x.json")).unwrap();
    fs::remove_file(repo.file("code.rs")).unwrap();

    assert_committed(repo.checkpoint());

    let deleted: Vec<_> = repo.changed().into_iter().collect();
    let expected = [".emend/changes/x.json", "a.md", "gone/b.md"]
        .map(|path| (path.to_string(), "D".to_string()));
    assert_eq!(deleted, expected);
}

#[test]
fn a_case_only_rename_leaves_one_name() {
    let repo = Repo::new();
    fs::rename(repo.file("a.md"), repo.file("A.md")).unwrap();

    assert_committed(repo.checkpoint());

    assert_eq!(
        repo.git(&["ls-tree", "--name-only", "main"]),
        "A.md\ncode.rs"
    );
}

#[test]
fn files_the_emend_gitignore_ignores_are_never_committed() {
    let repo = Repo::new();
    repo.write(".emend/.gitignore", "tab-session.json\n");
    repo.write(".emend/tab-session.json", "{}\n");

    assert_committed(repo.checkpoint());
    assert_eq!(repo.changed_paths(), [".emend/.gitignore"]);

    // Still left out once someone has forced it into history.
    repo.git(&["add", "-f", ".emend/tab-session.json"]);
    repo.git(&["commit", "--quiet", "-m", "forced"]);
    repo.write(".emend/tab-session.json", "{\"changed\":true}\n");
    let forced = repo.head();

    assert_eq!(repo.checkpoint(), Checkpoint::Unchanged);
    assert_eq!(repo.head(), forced);
}

#[test]
fn a_tracked_sidecar_that_only_another_rule_ignores_is_still_recorded() {
    let repo = Repo::new();
    repo.write(".emend/docs.json", "{}\n");
    repo.commit_all("sidecar");
    repo.write(".git/info/exclude", "*.json\n");
    repo.write(".emend/docs.json", "{\"a\":1}\n");
    repo.write(".emend/untracked.json", "{}\n");

    assert_committed(repo.checkpoint());

    assert_eq!(repo.changed_paths(), [".emend/docs.json"]);
}

#[test]
fn an_unchanged_tree_creates_no_commit() {
    let repo = Repo::new();
    repo.write("code.rs", "out of scope\n");
    let (refs, index) = (repo.refs(), repo.index_bytes());

    assert_eq!(repo.checkpoint(), Checkpoint::Unchanged);

    assert_eq!(repo.refs(), refs);
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_checkpoint_pushes_nothing() {
    let repo = Repo::new();
    let remote = tempfile::tempdir().unwrap();
    git_in(remote.path(), &["init", "--quiet", "--bare"]);
    repo.git(&["remote", "add", "origin", remote.path().to_str().unwrap()]);
    repo.git(&["push", "--quiet", "-u", "origin", "main"]);
    repo.git(&["config", "push.default", "current"]);
    let pushed = repo.head();
    repo.write("a.md", "two\n");

    assert_committed(repo.checkpoint());

    let remote_head = git_in(remote.path(), &["rev-parse", "main"]).stdout;
    assert_eq!(String::from_utf8(remote_head).unwrap().trim(), pushed);
    assert_eq!(repo.git(&["rev-parse", "origin/main"]), pushed);
}

#[test]
fn in_scope_staging_defers_and_survives() {
    for stage in [
        |repo: &Repo| {
            repo.write("a.md", "staged\n");
            repo.git(&["add", "a.md"]);
            repo.write("a.md", "then edited\n");
        },
        |repo: &Repo| {
            repo.write("new.md", "staged\n");
            repo.git(&["add", "new.md"]);
        },
        |repo: &Repo| {
            repo.git(&["rm", "--quiet", "--cached", "a.md"]);
        },
    ] {
        let repo = Repo::new();
        stage(&repo);
        let staged = repo.git(&["diff", "--cached"]);

        assert_defers_untouched(&repo, Deferral::Staged);

        assert_eq!(repo.git(&["diff", "--cached"]), staged);
    }
}

#[test]
fn out_of_scope_staging_survives_and_is_not_committed() {
    let repo = Repo::new();
    repo.write("code.rs", "staged\n");
    repo.git(&["add", "code.rs"]);
    let staged = repo.git(&["diff", "--cached"]);
    repo.write("a.md", "two\n");

    assert_committed(repo.checkpoint());

    assert_eq!(repo.changed_paths(), ["a.md"]);
    assert_eq!(repo.git(&["diff", "--cached"]), staged);
}

#[test]
fn staging_during_the_snapshot_aborts_the_checkpoint() {
    for skip_hash in [None, Some("index.skipHash"), Some("feature.manyFiles")] {
        let repo = Repo::new();
        if let Some(key) = skip_hash {
            repo.git(&["config", key, "true"]);
        }
        // Between the snapshot's read and the lock, and after the new index is already built.
        for (step, staged) in [
            (Step::Snapshotted(1), "two\n"),
            (Step::JournalWritten, "three\n"),
        ] {
            repo.git(&["reset", "--quiet"]);
            repo.write("a.md", "two\n");
            let head = repo.head();

            let outcome = repo.checkpoint_injecting(step, |repo| {
                repo.write("a.md", staged);
                repo.git(&["add", "a.md"]);
            });

            assert_eq!(outcome, Checkpoint::Deferred(Deferral::CheckoutChanged));
            assert_eq!(repo.head(), head);
            assert_eq!(repo.git(&["show", ":a.md"]), staged.trim_end());
            assert_eq!(repo.leftovers(), Vec::<String>::new());
        }
    }
}

#[test]
fn main_moving_after_it_was_read_is_not_overwritten() {
    for step in [Step::HeadRead, Step::JournalWritten] {
        let repo = Repo::new();
        repo.write("a.md", "two\n");
        let index = repo.index_bytes();
        let mut moved = String::new();

        let outcome = repo.checkpoint_injecting(step, |repo| {
            let tree = repo.git(&["rev-parse", "main^{tree}"]);
            moved = repo.git(&["commit-tree", &tree, "-p", "main", "-m", "theirs"]);
            repo.git(&["update-ref", "refs/heads/main", &moved]);
        });

        assert_eq!(outcome, Checkpoint::Deferred(Deferral::CheckoutChanged));
        assert_eq!(repo.head(), moved);
        assert_eq!(repo.index_bytes(), index);
        assert_eq!(repo.leftovers(), Vec::<String>::new());
    }
}

#[test]
fn git_refuses_to_move_the_branch_while_emend_holds_its_lock() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    let start = repo.head();

    let outcome = repo.checkpoint_injecting(Step::BranchLocked, |repo| {
        assert!(!repo.try_git(&["update-ref", "refs/heads/main", &start]));
    });

    assert_committed(outcome);
    repo.git(&["update-ref", "refs/heads/main", &start]);
}

#[test]
fn git_refuses_index_writes_and_branch_switches_until_publication() {
    let repo = Repo::new();
    repo.git(&["branch", "other"]);
    repo.write("a.md", "two\n");
    repo.write("code.rs", "staged\n");

    let outcome = repo.checkpoint_injecting(Step::Validated, |repo| {
        assert!(!repo.try_git(&["add", "code.rs"]));
        assert!(!repo.try_git(&["switch", "other"]));
        assert!(!repo.try_git(&["symbolic-ref", "HEAD", "refs/heads/other"]));
    });

    assert_committed(outcome);
    repo.git(&["add", "code.rs"]);
    assert_eq!(repo.git(&["diff", "--cached", "--name-only"]), "code.rs");
    repo.git(&["symbolic-ref", "HEAD", "refs/heads/other"]);
}

#[test]
fn a_switch_to_a_branch_at_the_same_commit_aborts() {
    let commands: [&[&str]; 3] = [
        &["switch", "--quiet", "other"],
        &["switch", "--quiet", "--detach"],
        &["symbolic-ref", "HEAD", "refs/heads/other"],
    ];
    // Every boundary before step 8 takes the locks.
    let steps = [
        Step::HeadRead,
        Step::IndexRead,
        Step::Snapshotted(1),
        Step::CommitWritten,
        Step::PinsWritten,
        Step::JournalWritten,
    ];
    for command in commands {
        for step in steps {
            let repo = Repo::new();
            repo.git(&["branch", "other"]);
            repo.write("a.md", "two\n");
            let start = repo.head();
            let mut chosen = (String::new(), Vec::new());

            let outcome = repo.checkpoint_injecting(step, |repo| {
                repo.git(command);
                chosen = (repo.refs(), repo.index_bytes());
            });

            assert_eq!(outcome, Checkpoint::Deferred(Deferral::CheckoutChanged));
            assert_eq!((repo.refs(), repo.index_bytes()), chosen, "{step:?}");
            assert_eq!(repo.head(), start);
            assert_eq!(repo.git(&["diff", "--name-only"]), "a.md");
            assert_eq!(repo.leftovers(), Vec::<String>::new());
        }
    }
}

#[test]
fn unmerged_entries_defer_after_the_merge_state_is_gone() {
    let repo = diverged();
    assert!(!repo.try_git(&["merge", "other"]));
    for state in ["MERGE_HEAD", "MERGE_MODE", "MERGE_MSG"] {
        fs::remove_file(repo.file(".git").join(state)).unwrap();
    }

    assert_defers_untouched(&repo, Deferral::Staged);
}

#[test]
fn a_hand_removed_index_lock_leaves_the_stale_index_to_the_author() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    repo.crash_at(Step::BranchMoved);
    fs::remove_file(repo.file(".git/index.lock")).unwrap();
    let index = repo.index_bytes();

    assert_eq!(repo.checkpoint(), Checkpoint::Deferred(Deferral::Staged));

    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_foreign_lock_defers_and_is_left_alone() {
    for (step, lock) in [
        (Step::JournalWritten, ".git/index.lock"),
        (Step::IndexLocked, ".git/HEAD.lock"),
        (Step::Validated, ".git/refs/heads/main.lock"),
        (Step::HeadRead, ".git/index.lock"),
    ] {
        let repo = Repo::new();
        repo.write("a.md", "two\n");
        let (head, reflogs) = (repo.head(), repo.reflogs());

        let outcome = repo.checkpoint_injecting(step, |repo| repo.write(lock, "theirs"));

        assert_eq!(outcome, Checkpoint::Deferred(Deferral::Locked), "{lock}");
        assert_eq!(fs::read_to_string(repo.file(lock)).unwrap(), "theirs");
        assert_eq!(repo.head(), head);
        assert_eq!(repo.reflogs(), reflogs);
        assert_eq!(
            repo.leftovers(),
            [lock.strip_prefix(".git/").unwrap().to_string()]
        );
    }
}

const CRASH_STEPS: [Step; 14] = [
    Step::PinsWritten,
    Step::JournalWritten,
    Step::IndexLocked,
    Step::HeadLocked,
    Step::Validated,
    Step::BranchLocked,
    Step::BranchChecked,
    Step::ReflogsRecorded,
    Step::ReflogAppended(Reflog::Branch),
    Step::ReflogAppended(Reflog::Head),
    Step::BranchMoved,
    Step::IndexPublished,
    Step::HeadUnlocked,
    Step::JournalRemoved,
];

#[test]
fn a_crash_at_any_step_is_recovered() {
    for reflogs in [true, false] {
        for step in CRASH_STEPS {
            // With no reflog there is no append to crash after.
            if !reflogs && matches!(step, Step::ReflogAppended(_)) {
                continue;
            }
            let repo = Repo::new();
            if !reflogs {
                repo.git(&["config", "core.logAllRefUpdates", "false"]);
                fs::remove_dir_all(repo.file(".git/logs")).unwrap();
            }
            repo.write("code.rs", "staged\n");
            repo.git(&["add", "code.rs"]);
            repo.write("a.md", "two\n");
            let (head, logs) = (repo.head(), repo.reflogs());

            repo.crash_at(step);
            MainCheckout::new(repo.path()).recover().unwrap();

            assert_eq!(repo.leftovers(), Vec::<String>::new(), "{step:?}");
            assert_eq!(
                repo.git(&["diff", "--cached", "--name-only"]),
                "code.rs",
                "{step:?}"
            );
            if repo.head() == head {
                assert_eq!(repo.reflogs(), logs, "{step:?}");
            }
            // The next checkpoint moves the branch on from wherever recovery left it.
            repo.write("a.md", "three\n");
            let recovered = repo.head();
            assert_committed(repo.checkpoint());
            assert_eq!(repo.git(&["rev-parse", "main^"]), recovered, "{step:?}");
            repo.git(&["update-ref", "refs/heads/main", "main"]);
            repo.git(&["commit", "--quiet", "-m", "theirs"]);
        }
    }
}

#[test]
fn a_cut_short_reflog_entry_is_truncated() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    let logs = repo.reflogs();

    repo.crash_at(Step::ReflogAppended(Reflog::Branch));
    let log = repo.file(".git/logs/refs/heads/main");
    let written = fs::metadata(&log).unwrap().len();
    OpenOptions::new()
        .write(true)
        .open(&log)
        .unwrap()
        .set_len(written - 20)
        .unwrap();
    MainCheckout::new(repo.path()).recover().unwrap();

    assert_eq!(repo.reflogs(), logs);
}

#[test]
fn recovery_leaves_a_foreign_lock_alone() {
    for step in [Step::HeadLocked, Step::BranchMoved] {
        for lock in [
            ".git/index.lock",
            ".git/HEAD.lock",
            ".git/refs/heads/main.lock",
        ] {
            let repo = Repo::new();
            repo.write("a.md", "two\n");
            repo.crash_at(step);
            // Someone removed Emend's lock by hand and a later Git writer took its own.
            let _ = fs::remove_file(repo.file(lock));
            repo.write(lock, "theirs");
            let logs = repo.reflogs();

            MainCheckout::new(repo.path()).recover().unwrap();

            assert_eq!(fs::read_to_string(repo.file(lock)).unwrap(), "theirs");
            assert_eq!(repo.reflogs(), logs);
            assert_eq!(
                repo.leftovers(),
                [lock.strip_prefix(".git/").unwrap().to_string()]
            );
        }
    }
}

#[test]
fn a_reversal_staged_after_a_late_crash_survives_recovery() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    repo.crash_at(Step::HeadUnlocked);
    repo.git(&["reset", "--quiet", "HEAD^", "--", "a.md"]);
    let index = repo.index_bytes();

    assert_eq!(repo.checkpoint(), Checkpoint::Deferred(Deferral::Staged));

    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_journal_already_present_aborts_and_is_left_for_recovery() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");

    let result = repo.checkpoint_observed(&mut |step| {
        if step == Step::PinsWritten {
            repo.write(".git/emend-checkpoint.json", "another");
        }
        ControlFlow::Continue(())
    });

    assert!(result.is_err());
    assert_eq!(repo.leftovers(), ["emend-checkpoint.json"]);
}

#[test]
fn a_packed_only_branch_takes_the_checkpoint() {
    let repo = Repo::new();
    repo.git(&["pack-refs", "--all", "--prune"]);
    assert!(!repo.file(".git/refs/heads/main").exists());
    repo.write("a.md", "two\n");

    let outcome = repo.checkpoint_injecting(Step::BranchLocked, |repo| {
        let _ = repo.try_git(&["pack-refs", "--all", "--prune"]);
    });

    let Checkpoint::Committed(commit) = outcome else {
        panic!("expected a commit, got {outcome:?}");
    };
    assert_eq!(repo.head(), commit.to_string());
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_linked_worktree_on_main_keeps_its_files_in_its_own_git_directory() {
    let repo = Repo::new();
    repo.git(&["switch", "--quiet", "-c", "elsewhere"]);
    let parent = tempfile::tempdir().unwrap();
    let linked = parent.path().join("linked");
    repo.git(&[
        "worktree",
        "add",
        "--quiet",
        linked.to_str().unwrap(),
        "main",
    ]);
    fs::write(linked.join("a.md"), "two\n").unwrap();

    assert_committed(checkpoint_at(&linked));

    let status = git_in(&linked, &["status", "--porcelain"]).stdout;
    assert!(status.is_empty());
    assert_eq!(
        leftovers_in(&repo.file(".git/worktrees/linked")),
        Vec::<String>::new()
    );
}

#[test]
fn the_checkout_lane_is_held_from_the_first_read_to_the_last_removal() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    repo.write("book/b.md", "b\n");
    let mut steps = 0;

    // A project opened on a subfolder of the same checkout takes this same lock file.
    let outcome = repo
        .checkpoint_observed(&mut |_| {
            let lane = fs::File::open(repo.file(".git/emend-checkout.lock")).unwrap();
            assert!(matches!(
                FileExt::try_lock(&lane),
                Err(TryLockError::WouldBlock)
            ));
            steps += 1;
            ControlFlow::Continue(())
        })
        .unwrap();

    assert_committed(outcome);
    assert!(steps > 10);
    // Released: waiting for it returns. A Git process another test is starting can hold an
    // inherited handle for an instant, so this waits rather than trying once.
    let lane = fs::File::open(repo.file(".git/emend-checkout.lock")).unwrap();
    FileExt::lock(&lane).unwrap();
}

#[test]
fn recovery_clears_an_ignore_probe_a_dead_checkpoint_left() {
    let repo = Repo::new();
    repo.write(".git/emend-ignore-dead/HEAD", "ref: refs/heads/main\n");

    MainCheckout::new(repo.path()).recover().unwrap();

    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn opening_the_project_recovers_an_interrupted_checkpoint() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    repo.crash_at(Step::HeadLocked);

    let _project = OpenProject::open(repo.path(), Default::default()).unwrap();

    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

/// Rewrites the journal as if the volume had been given another device number by a remount.
fn renumber_the_journals_volume(repo: &Repo) {
    let path = repo.file(".git/emend-checkpoint.json");
    let text = fs::read_to_string(&path).unwrap();
    let mut parts = text.split("\"volume\":");
    let mut renumbered = parts.next().unwrap().to_string();
    let mut volumes = 0;
    for part in parts {
        let digits = part.find(|c: char| !c.is_ascii_digit()).unwrap();
        let volume: u64 = part[..digits].parse().unwrap();
        renumbered.push_str(&format!("\"volume\":{}{}", volume ^ 1, &part[digits..]));
        volumes += 1;
    }
    assert_eq!(volumes, 3);
    fs::write(path, renumbered).unwrap();
}

#[test]
fn recovery_knows_its_own_locks_after_the_volume_is_renumbered() {
    for (step, moved) in [(Step::BranchLocked, false), (Step::BranchMoved, true)] {
        let repo = Repo::new();
        repo.write("a.md", "two\n");
        let (head, index, logs) = (repo.head(), repo.index_bytes(), repo.reflogs());
        repo.crash_at(step);
        renumber_the_journals_volume(&repo);

        MainCheckout::new(repo.path()).recover().unwrap();

        assert_eq!(repo.leftovers(), Vec::<String>::new(), "{step:?}");
        assert_eq!(repo.head() != head, moved);
        if moved {
            assert_eq!(repo.git(&["status", "--porcelain"]), "");
        } else {
            assert_eq!(repo.index_bytes(), index);
            assert_eq!(repo.reflogs(), logs);
        }
        repo.write("a.md", "three\n");
        assert_committed(repo.checkpoint());
        repo.git(&["commit", "--quiet", "--allow-empty", "-m", "theirs"]);
    }
}

#[test]
fn an_edit_as_old_as_the_index_stays_visible_to_git() {
    let repo = Repo::new();
    // The one cached field a test cannot set; everything else Git compares is made equal below.
    repo.git(&["config", "core.trustctime", "false"]);
    let second = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let set_time = |relative: &str| {
        let file = OpenOptions::new().write(true).open(repo.file(relative));
        file.unwrap().set_modified(second).unwrap();
    };
    repo.write("code.rs", "let x = 1;\n");
    set_time("code.rs");
    repo.git(&["add", "code.rs"]);
    repo.write("code.rs", "let x = 2;\n");
    set_time("code.rs");
    set_time(".git/index");
    // `diff-files` reads the index and never refreshes it.
    assert!(repo.git(&["diff-files", "--name-only"]).contains("code.rs"));
    repo.write("a.md", "two\n");

    assert_committed(repo.checkpoint());

    assert_eq!(repo.git(&["status", "--porcelain"]), "MM code.rs");
    repo.git(&["commit", "--quiet", "-a", "-m", "theirs"]);
    assert_eq!(repo.git(&["show", "main:code.rs"]), "let x = 2;");
}

#[test]
fn recovery_finishes_when_main_no_longer_exists() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");
    let index = repo.index_bytes();
    repo.crash_at(Step::IndexLocked);
    repo.git(&["branch", "-m", "main", "trunk"]);

    MainCheckout::new(repo.path()).recover().unwrap();

    assert_eq!(repo.leftovers(), Vec::<String>::new());
    assert_eq!(repo.index_bytes(), index);
    assert_eq!(repo.checkpoint(), Checkpoint::Deferred(Deferral::NotMain));
    repo.git(&["add", "a.md"]);
}

#[test]
fn main_deleted_after_it_was_read_is_not_recreated() {
    let repo = Repo::new();
    repo.write("a.md", "two\n");

    let outcome = repo.checkpoint_injecting(Step::JournalWritten, |repo| {
        repo.git(&["update-ref", "-d", "refs/heads/main"]);
    });

    assert_eq!(outcome, Checkpoint::Deferred(Deferral::CheckoutChanged));
    assert!(!repo.try_git(&["rev-parse", "--verify", "--quiet", "main"]));
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn files_the_last_commits_emend_gitignore_ignores_are_never_committed() {
    // The rule deleted on disk, and the rule overridden there.
    for (on_disk, status) in [(None, "D"), (Some("!tab-session.json\n"), "M")] {
        for tracked in [false, true] {
            let repo = Repo::new();
            repo.write(".emend/.gitignore", "tab-session.json\n");
            repo.commit_all("rules");
            repo.write(".emend/tab-session.json", "{}\n");
            if tracked {
                repo.git(&["add", "-f", ".emend/tab-session.json"]);
                repo.git(&["commit", "--quiet", "-m", "forced"]);
                repo.write(".emend/tab-session.json", "{\"changed\":true}\n");
            }
            match on_disk {
                Some(rules) => repo.write(".emend/.gitignore", rules),
                None => fs::remove_file(repo.file(".emend/.gitignore")).unwrap(),
            }

            assert_committed(repo.checkpoint());

            assert_eq!(
                repo.changed().into_iter().collect::<Vec<_>>(),
                [(".emend/.gitignore".to_string(), status.to_string())],
                "tracked: {tracked}"
            );
        }
    }
}

#[test]
fn a_document_in_the_place_of_an_out_of_scope_entry_defers() {
    // A file that became a folder, and a folder that became a file.
    for (gone, document) in [("data", "data/x.md"), ("notes.md/x.rs", "notes.md")] {
        for state in ["staged", "committed", "removal staged"] {
            let repo = Repo::new();
            repo.write(gone, "theirs\n");
            repo.git(&["add", "-A"]);
            if state != "staged" {
                repo.git(&["commit", "--quiet", "-m", "theirs"]);
            }
            if state == "removal staged" {
                repo.git(&["rm", "--quiet", "--cached", gone]);
            }
            fs::remove_file(repo.file(gone)).unwrap();
            if let Some((folder, _)) = gone.split_once('/') {
                fs::remove_dir(repo.file(folder)).unwrap();
            }
            repo.write(document, "words\n");

            assert_defers_untouched(&repo, Deferral::PathCollision);
        }
    }
}

#[test]
fn a_document_that_becomes_a_folder_of_documents_is_recorded() {
    let repo = Repo::new();
    fs::remove_file(repo.file("a.md")).unwrap();
    repo.write("a.md/x.md", "x\n");

    assert_committed(repo.checkpoint());

    assert_eq!(repo.changed_paths(), ["a.md", "a.md/x.md"]);
}

#[test]
fn a_symbolic_main_defers_and_stays_symbolic() {
    let repo = Repo::new();
    repo.git(&["branch", "other"]);
    repo.git(&["symbolic-ref", "refs/heads/main", "refs/heads/other"]);
    repo.write("a.md", "two\n");

    assert_defers_untouched(&repo, Deferral::SymbolicBranch);

    let target = repo.git(&["symbolic-ref", "refs/heads/main"]);
    assert_eq!(target, "refs/heads/other");
}

#[test]
fn main_made_symbolic_after_it_was_read_stays_symbolic() {
    let repo = Repo::new();
    repo.git(&["branch", "other"]);
    repo.write("a.md", "two\n");

    // It still resolves to the commit the checkpoint read.
    let outcome = repo.checkpoint_injecting(Step::JournalWritten, |repo| {
        repo.git(&["symbolic-ref", "refs/heads/main", "refs/heads/other"]);
    });

    assert_eq!(outcome, Checkpoint::Deferred(Deferral::CheckoutChanged));
    let target = repo.git(&["symbolic-ref", "refs/heads/main"]);
    assert_eq!(target, "refs/heads/other");
    assert_eq!(repo.leftovers(), Vec::<String>::new());
}

#[test]
fn a_decomposed_accented_name_is_one_document() {
    let repo = Repo::new();
    let name = "cafe\u{301}.md";
    repo.write(name, "one\n");
    // Git on macOS commits the composed name (`core.precomposeunicode`), and elsewhere this one.
    repo.commit_all("accented");

    assert_eq!(repo.checkpoint(), Checkpoint::Unchanged);

    for status in ["M", "D"] {
        match status {
            "M" => repo.write(name, "two\n"),
            _ => fs::remove_file(repo.file(name)).unwrap(),
        }
        assert_committed(repo.checkpoint());
        assert_eq!(repo.changed().into_values().collect::<Vec<_>>(), [status]);
        assert_eq!(repo.git(&["status", "--porcelain"]), "");
    }
}

/// macOS: one name whatever its Unicode form.
const COMPOSING: NameRules = NameRules {
    composes: true,
    ignores_case: false,
};
/// Windows, and macOS too: one name whatever its letter case.
const CASELESS: NameRules = NameRules {
    composes: false,
    ignores_case: true,
};

impl Repo {
    /// A repository where Git records and prints every name exactly as it is given.
    fn with_literal_names() -> Repo {
        let repo = Repo::new();
        repo.git(&["config", "core.precomposeunicode", "false"]);
        repo.git(&["config", "core.quotepath", "false"]);
        repo
    }

    /// Stages `path` holding `content` without touching the disk, which may hold another spelling.
    fn stage_only(&self, path: &str, content: &str) {
        self.write("blob.tmp", content);
        let blob = self.git(&["hash-object", "-w", "blob.tmp"]);
        fs::remove_file(self.file("blob.tmp")).unwrap();
        let entry = format!("100644,{blob},{path}");
        self.git(&["update-index", "--add", "--cacheinfo", &entry]);
    }

    /// Checkpoints the project at `project` under `rules` rather than this platform's own.
    fn checkpoint_under(&self, rules: NameRules, project: &str) -> Checkpoint {
        MainCheckout::with_name_rules(&self.file(project), rules)
            .checkpoint(&identity(), when())
            .unwrap()
    }

    fn assert_defers_under(&self, rules: NameRules, project: &str, reason: Deferral) {
        let (refs, index) = (self.refs(), self.index_bytes());
        assert_eq!(
            self.checkpoint_under(rules, project),
            Checkpoint::Deferred(reason),
            "{rules:?} {project:?}"
        );
        assert_eq!((self.refs(), self.index_bytes()), (refs, index));
        assert_eq!(self.leftovers(), Vec::<String>::new());
    }
}

/// Git holds a folder as `held`, the disk holds it as `on_disk`, and `rules` make them one folder.
/// Checks a project opened on it, and one opened on the whole checkout.
fn assert_the_held_folder_is_the_projects(rules: NameRules, held: &str, on_disk: &str) {
    for project in [on_disk, ""] {
        let repo = Repo::with_literal_names();
        for (file, content) in [
            ("a.md", "one\n"),
            ("gone.md", "gone\n"),
            ("code.rs", "code\n"),
            (".emend/.gitignore", "tab-session.json\n"),
        ] {
            // The rules belong to the project, so they are in its own folder.
            let folder = if project.is_empty() && file.starts_with(".emend") {
                String::new()
            } else {
                format!("{held}/")
            };
            repo.write(&format!("{folder}{file}"), content);
        }
        repo.commit_all("held");
        repo.write(&format!("{held}/a.md"), "staged\n");
        repo.git(&["add", "-A"]);
        fs::rename(repo.file(held), repo.file(on_disk)).unwrap();
        repo.write(&format!("{on_disk}/a.md"), "edited\n");
        repo.assert_defers_under(rules, project, Deferral::Staged);

        repo.git(&["reset", "--quiet"]);
        fs::remove_file(repo.file(&format!("{on_disk}/gone.md"))).unwrap();
        repo.write(&format!("{on_disk}/new.md"), "new\n");
        let sidecars = repo.file(project).join(".emend");
        fs::remove_file(sidecars.join(".gitignore")).unwrap();
        fs::write(sidecars.join("tab-session.json"), "{}\n").unwrap();

        assert_committed(repo.checkpoint_under(rules, project));

        let rules_file = if project.is_empty() {
            ".emend/.gitignore".to_string()
        } else {
            format!("{held}/.emend/.gitignore")
        };
        let expected: BTreeMap<String, String> = [
            (rules_file, "D"),
            (format!("{held}/a.md"), "M"),
            (format!("{held}/gone.md"), "D"),
            (format!("{held}/new.md"), "A"),
        ]
        .map(|(path, status)| (path, status.to_string()))
        .into();
        assert_eq!(repo.changed(), expected, "project {project:?}");
    }
}

#[test]
fn a_project_folder_git_holds_decomposed_keeps_that_name() {
    assert_the_held_folder_is_the_projects(COMPOSING, "re\u{301}s", "re\u{301}s");
}

#[test]
fn a_project_folder_git_holds_in_another_case_keeps_that_name() {
    assert_the_held_folder_is_the_projects(CASELESS, "Docs", "docs");
}

#[test]
fn each_part_of_a_path_is_spelled_on_its_own() {
    let repo = Repo::with_literal_names();
    // The first name must not be composed and the second one is, which the whole path cannot say.
    repo.write("\u{fa19}/cafe\u{301}.md", "one\n");
    repo.commit_all("names");

    assert_eq!(repo.checkpoint_under(COMPOSING, ""), Checkpoint::Unchanged);
}

#[test]
fn a_name_git_holds_in_two_spellings_defers() {
    let (composed, decomposed) = ("r\u{e9}s", "re\u{301}s");
    for (rules, spellings) in [
        (COMPOSING, [composed, decomposed]),
        (CASELESS, ["Docs", "docs"]),
    ] {
        for on_disk in spellings {
            let repo = Repo::with_literal_names();
            for held in spellings {
                repo.stage_only(&format!("{held}/a.md"), "theirs\n");
            }
            repo.git(&["commit", "--quiet", "-m", "two folders"]);
            repo.write(&format!("{on_disk}/a.md"), "edited\n");
            for project in [on_disk, ""] {
                repo.assert_defers_under(rules, project, Deferral::AmbiguousSpelling);
            }

            let repo = Repo::with_literal_names();
            for held in spellings {
                repo.stage_only(&format!("{held}.md"), "theirs\n");
            }
            repo.git(&["commit", "--quiet", "-m", "two documents"]);
            repo.write(&format!("{on_disk}.md"), "edited\n");
            repo.assert_defers_under(rules, "", Deferral::AmbiguousSpelling);
        }
    }
}

/// A checkout that records `core.ignorecase`, where Git holds each path in `held`, spelled as
/// given, and the disk has a file at each path in `on_disk`.
fn two_spellings(held: &[&str], on_disk: &[&str]) -> Repo {
    let repo = Repo::with_literal_names();
    repo.git(&["config", "core.ignorecase", "false"]);
    for path in held {
        repo.stage_only(path, "held\n");
    }
    repo.git(&["commit", "--quiet", "-m", "two spellings"]);
    repo.git(&["config", "core.ignorecase", "true"]);
    for path in on_disk {
        repo.write(path, "held\n");
    }
    repo
}

impl Repo {
    /// The entry the last commit on `main` holds at exactly `path`, empty if none.
    fn entry(&self, path: &str) -> String {
        self.git(&["--literal-pathspecs", "ls-tree", "-r", "main", "--", path])
    }
}

fn statuses(changes: &[(&str, &str)]) -> BTreeMap<String, String> {
    changes
        .iter()
        .map(|(path, status)| (path.to_string(), status.to_string()))
        .collect()
}

#[test]
fn an_edit_keeps_the_folder_spelling_git_holds_the_file_under() {
    for folder in ["docs", "Docs"] {
        let [image, document] = ["pic.png", "a.md"].map(|name| format!("{folder}/{name}"));
        let repo = two_spellings(&["Docs/pic.png", "docs/a.md"], &[&image, &document]);
        let picture = repo.entry("Docs/pic.png");
        repo.write(&document, "edited\n");

        assert_committed(repo.checkpoint());

        assert_eq!(repo.changed(), statuses(&[("docs/a.md", "M")]), "{folder}");
        assert_eq!(repo.git(&["show", "main:docs/a.md"]), "edited");
        assert!(!picture.is_empty());
        assert_eq!(repo.entry("Docs/pic.png"), picture);
    }
}

#[test]
fn a_file_git_holds_in_two_spellings_commits_nothing() {
    for folder in ["docs", "Docs"] {
        let document = format!("{folder}/a.md");
        let repo = two_spellings(&["Docs/a.md", "docs/a.md"], &[&document]);
        repo.write(&document, "edited\n");

        assert_defers_untouched(&repo, Deferral::AmbiguousSpelling);
    }
}

#[test]
fn a_new_document_takes_the_disks_folder_spelling_or_the_first_held_by_bytes() {
    // By bytes `Docs` sorts ahead of `docs`.
    for (folder, recorded) in [("docs", "docs"), ("Docs", "Docs"), ("DOCS", "Docs")] {
        let image = format!("{folder}/pic.png");
        let repo = two_spellings(&["Docs/pic.png", "docs/b.png"], &[&image]);
        repo.write(&format!("{folder}/Deeper/New.md"), "new\n");

        assert_committed(repo.checkpoint());

        let expected = format!("{recorded}/Deeper/New.md");
        assert_eq!(repo.changed(), statuses(&[(&expected, "A")]), "{folder}");
    }

    // Every folder down to the document is held twice, each spelling with rules of its own. There
    // are 2^24 ways to take one spelling per folder, too many to build.
    let repo = Repo::with_literal_names();
    let mut folder = String::new();
    for _ in 0..24 {
        repo.stage_only(&format!("{folder}D/.gitattributes"), "*.md text\n");
        repo.stage_only(&format!("{folder}d/.gitattributes"), "*.md eol=lf\n");
        folder.push_str("d/");
    }
    repo.git(&["commit", "--quiet", "-m", "nested folders"]);
    let document = format!("{folder}New.md");
    repo.write(&document, "new\n");

    assert_committed(repo.checkpoint_under(CASELESS, ""));

    assert_eq!(repo.changed(), statuses(&[(&document, "A")]));

    // Here the ways to read the attributes differ in which macros they leave open, by the
    // thousand, and the root disables the filter in every one.
    let every: String = (0..11).map(|level| format!(" m{level}")).collect();
    let (repo, document) = macros_settled_by_one_spelling(&format!("*.md{every} -filter\n"));
    let answer = repo.git(&["check-attr", "filter", "--", &document]);
    assert!(answer.ends_with(": unset"), "{answer}");

    assert_committed(repo.checkpoint_under(CASELESS, ""));

    assert_eq!(repo.changed(), statuses(&[(&document, "A")]));
}

#[test]
fn a_case_only_rename_keeps_the_folder_spelling_git_held_the_file_under() {
    for (held, other) in [("docs", "Docs"), ("Docs", "docs")] {
        let [old, new] = ["a.md", "A.md"].map(|name| format!("{held}/{name}"));
        let image = format!("{other}/pic.png");
        let repo = two_spellings(&[&old, &image], &[&format!("{other}/A.md")]);

        assert_committed(repo.checkpoint());

        let expected = statuses(&[(&old, "D"), (&new, "A")]);
        assert_eq!(repo.changed(), expected, "{held}");
    }
}

#[test]
fn an_edit_in_a_folder_git_holds_in_two_compositions_is_recorded() {
    let (composed, decomposed) = ("r\u{e9}s", "re\u{301}s");
    for (held, other) in [(composed, decomposed), (decomposed, composed)] {
        for on_disk in [composed, decomposed] {
            let document = format!("{held}/a.md");
            let repo = Repo::with_literal_names();
            repo.stage_only(&document, "held\n");
            repo.stage_only(&format!("{other}/pic.png"), "held\n");
            repo.git(&["commit", "--quiet", "-m", "two folders"]);
            repo.write(&format!("{on_disk}/a.md"), "edited\n");

            assert_committed(repo.checkpoint_under(COMPOSING, ""));

            assert_eq!(repo.changed(), statuses(&[(&document, "M")]), "{on_disk}");

            // A new document takes the disk's spelling in the composed form, which is held.
            repo.write(&format!("{on_disk}/new.md"), "new\n");

            assert_committed(repo.checkpoint_under(COMPOSING, ""));

            let new = format!("{composed}/new.md");
            assert_eq!(repo.changed(), statuses(&[(&new, "A")]), "{on_disk}");
        }
    }
}

#[test]
fn a_filter_in_either_spelling_of_a_committed_folder_defers() {
    for (filtered, plain) in [("Docs", "docs"), ("docs", "Docs")] {
        let repo = Repo::with_literal_names();
        let rules = format!("{filtered}/.gitattributes");
        repo.stage_only(&rules, "*.md filter=emend-undefined\n");
        repo.stage_only(&format!("{plain}/.gitattributes"), "*.txt text\n");
        repo.git(&["commit", "--quiet", "-m", "attributes"]);
        repo.write("docs/a.md", "secret\n");

        repo.assert_defers_under(CASELESS, "", Deferral::ExternalFilter);

        assert!(!repo.holds_plain_text_of("docs/a.md"), "{filtered}");
    }
}

/// A repository that holds 11 nested folders twice each, where one spelling of each settles a
/// macro of that folder's own, which leads to `filter`, and the other leaves it open. `root`
/// follows the macros' definitions in the root's attributes. Returns a new document in the deepest
/// folder too.
fn macros_settled_by_one_spelling(root: &str) -> (Repo, String) {
    let repo = Repo::with_literal_names();
    let mut macros = String::new();
    let mut folder = String::new();
    for level in 0..11 {
        macros.push_str(&format!("[attr]m{level} filter=emend-undefined\n"));
        repo.stage_only(
            &format!("{folder}D/.gitattributes"),
            &format!("*.md !m{level}\n"),
        );
        repo.stage_only(&format!("{folder}d/.gitattributes"), "*.md text\n");
        folder.push_str("d/");
    }
    repo.stage_only(".gitattributes", &format!("{macros}{root}"));
    repo.git(&["commit", "--quiet", "-m", "attributes"]);
    let document = format!("{folder}a.md");
    repo.write(&document, "draft\n");
    (repo, document)
}

#[test]
fn macros_that_no_line_sets_leave_one_way_to_read_the_attributes() {
    let (repo, document) = macros_settled_by_one_spelling("");

    assert_committed(repo.checkpoint_under(CASELESS, ""));

    assert_eq!(repo.changed(), statuses(&[(&document, "A")]));
}

#[test]
fn a_filter_left_by_some_of_many_ways_to_read_the_attributes_defers() {
    // A reading that leaves any one of the macros open gives its filter to the document.
    let every: String = (0..11).map(|level| format!(" m{level}")).collect();
    let (repo, document) = macros_settled_by_one_spelling(&format!("*.md{every}\n"));

    repo.assert_defers_under(CASELESS, "", Deferral::ExternalFilter);

    assert!(!repo.holds_plain_text_of(&document));
}

#[test]
fn folders_that_differ_in_case_are_two_folders_where_case_counts() {
    let repo = Repo::with_literal_names();
    repo.stage_only("Docs/a.md", "theirs\n");
    repo.git(&["commit", "--quiet", "-m", "theirs"]);
    repo.stage_only("Docs/a.md", "staged\n");
    repo.write("docs/new.md", "new\n");

    assert_committed(repo.checkpoint_under(NameRules::default(), "docs"));

    assert_eq!(repo.changed_paths(), ["docs/new.md"]);
    assert_eq!(repo.git(&["show", "main:Docs/a.md"]), "theirs");
    assert_eq!(repo.git(&["show", ":Docs/a.md"]), "staged");
}

#[test]
fn a_document_collides_with_an_entry_in_another_case() {
    for (gone, document) in [("Data", "data/x.md"), ("Notes.md/x.rs", "notes.md")] {
        let repo = Repo::with_literal_names();
        repo.stage_only(gone, "theirs\n");
        repo.git(&["commit", "--quiet", "-m", "theirs"]);
        repo.write(document, "words\n");

        repo.assert_defers_under(CASELESS, "", Deferral::PathCollision);
    }
}

#[test]
fn a_document_left_off_disk_by_a_sparse_checkout_is_not_given_a_second_spelling() {
    let repo = Repo::with_literal_names();
    repo.stage_only("Notes.md", "theirs\n");
    repo.git(&["commit", "--quiet", "-m", "theirs"]);
    repo.git(&["update-index", "--skip-worktree", "Notes.md"]);
    repo.write("notes.md", "words\n");

    repo.assert_defers_under(CASELESS, "", Deferral::PathCollision);
}

impl Repo {
    /// Whether the object database holds the content `relative` has on disk, byte for byte.
    fn holds_plain_text_of(&self, relative: &str) -> bool {
        let id = self.git(&["hash-object", "--no-filters", relative]);
        self.try_git(&["cat-file", "-e", &id])
    }
}

/// A repository with a document and a sidecar committed, and `attributes` as its committed
/// `.gitattributes`. No Git configuration defines the filters the attributes name.
fn attributed(attributes: &str) -> Repo {
    let repo = Repo::new();
    repo.write(".emend/changes/a.json", "{}\n");
    repo.write(".gitattributes", attributes);
    repo.commit_all("attributes");
    repo
}

const FILTERED_DOCUMENTS: &str = "*.md filter=emend-undefined diff=emend-undefined\n";

#[test]
fn a_filtered_document_gets_no_commit() {
    let repo = attributed(FILTERED_DOCUMENTS);
    repo.write("a.md", "secret\n");
    let (refs, index) = (repo.refs(), repo.index_bytes());

    let outcome = repo.checkpoint();

    assert!(!matches!(outcome, Checkpoint::Committed(_)), "{outcome:?}");
    assert_eq!(repo.refs(), refs);
    assert_eq!(repo.index_bytes(), index);
}

#[test]
fn a_filtered_project_defers_for_the_filter_and_stores_no_plain_text() {
    let repo = attributed(FILTERED_DOCUMENTS);
    let edited = ["a.md", "new.md", ".emend/changes/a.json"];
    for path in edited {
        repo.write(path, &format!("secret of {path}\n"));
    }

    assert_defers_untouched(&repo, Deferral::ExternalFilter);

    for path in edited {
        assert!(!repo.holds_plain_text_of(path), "{path}");
    }
}

#[test]
fn a_filtered_sidecar_defers() {
    let repo = attributed(".emend/changes/*.json filter=emend-undefined\n");
    repo.write("a.md", "two\n");
    repo.write(".emend/changes/a.json", "{\"secret\":1}\n");

    assert_defers_untouched(&repo, Deferral::ExternalFilter);

    assert!(!repo.holds_plain_text_of("a.md"));
    assert!(!repo.holds_plain_text_of(".emend/changes/a.json"));
}

#[test]
fn a_filter_only_the_last_commit_names_defers() {
    for working_copy in [Some("*.md -filter\n"), Some(""), None] {
        let repo = attributed(FILTERED_DOCUMENTS);
        match working_copy {
            Some(attributes) => repo.write(".gitattributes", attributes),
            None => {
                repo.git(&["rm", "--quiet", "--cached", ".gitattributes"]);
                fs::remove_file(repo.file(".gitattributes")).unwrap();
            }
        }
        repo.write("a.md", "secret\n");

        assert_defers_untouched(&repo, Deferral::ExternalFilter);
    }
}

#[test]
fn a_filter_only_the_working_copy_names_defers() {
    let repo = attributed("*.md text\n");
    repo.write(".gitattributes", FILTERED_DOCUMENTS);
    repo.write("a.md", "secret\n");

    assert_defers_untouched(&repo, Deferral::ExternalFilter);
}

/// Git also takes the index's copy where the working tree's file is a symbolic link, which it
/// does not follow.
#[test]
fn a_staged_attributes_file_missing_from_disk_still_applies() {
    for folder in ["", "d/"] {
        for linked in [false, true] {
            // Only Unix lets a test make a symbolic link without extra rights.
            if linked && !cfg!(unix) {
                continue;
            }
            let attributes = format!("{folder}.gitattributes");
            let document = format!("{folder}b.md");
            let repo = attributed("code.rs text\n");
            repo.write(&attributes, FILTERED_DOCUMENTS);
            repo.git(&["add", &attributes]);
            fs::remove_file(repo.file(&attributes)).unwrap();
            #[cfg(unix)]
            if linked {
                repo.write("attributes-target", "*.md text\n");
                let target = repo.file("attributes-target");
                std::os::unix::fs::symlink(target, repo.file(&attributes)).unwrap();
            }
            repo.write(&document, "secret\n");

            assert_defers_untouched(&repo, Deferral::ExternalFilter);

            assert!(!repo.holds_plain_text_of(&document), "{document} {linked}");
        }
    }
}

/// A disk that ignores case makes Git lowercase the path, but not a letter inside a class.
#[test]
fn a_class_keeps_its_case_where_the_disk_ignores_case() {
    let repo = attributed("[^B]* filter=emend-undefined\n");
    repo.git(&["config", "core.ignorecase", "true"]);
    repo.write("b.md", "secret\n");
    assert_eq!(
        repo.git(&["check-attr", "filter", "--", "b.md"]),
        "b.md: filter: emend-undefined"
    );

    repo.assert_defers_under(CASELESS, "", Deferral::ExternalFilter);

    assert!(!repo.holds_plain_text_of("b.md"));
}

#[test]
fn a_filtered_document_deleted_from_disk_defers() {
    let repo = Repo::new();
    repo.write("gone.md", "gone\n");
    repo.write(".gitattributes", "gone.md filter=emend-undefined\n");
    repo.commit_all("attributes");
    fs::remove_file(repo.file("gone.md")).unwrap();
    repo.write("a.md", "two\n");

    assert_defers_untouched(&repo, Deferral::ExternalFilter);
}

#[test]
fn a_filter_on_files_outside_the_scope_does_not_stop_a_commit() {
    let repo = Repo::new();
    repo.write(
        ".gitattributes",
        "*.png filter=lfs diff=lfs merge=lfs -text\n\
         .emend/conversations/** filter=emend-undefined\n\
         .emend/tab-session.json filter=emend-undefined\n\
         private.md filter=emend-undefined\n",
    );
    repo.write(".gitignore", "private.md\n");
    repo.write(".emend/.gitignore", "tab-session.json\n");
    repo.write("image.png", "pixels\n");
    repo.commit_all("attributes");
    // Forced into history, and still left out.
    repo.write(".emend/tab-session.json", "{}\n");
    repo.git(&["add", "-f", ".emend/tab-session.json"]);
    repo.git(&["commit", "--quiet", "-m", "forced"]);
    repo.write("image.png", "more pixels\n");
    repo.write("private.md", "ignored\n");
    repo.write(".emend/tab-session.json", "{}\n");
    repo.write(".emend/conversations/c.json", "{}\n");
    repo.write("a.md", "two\n");

    assert_committed(repo.checkpoint());

    assert_eq!(repo.changed_paths(), ["a.md"]);
}

#[test]
fn line_ending_conversion_does_not_stop_a_commit() {
    for attributes in ["*.md text eol=crlf\n", "* text=auto\n", "*.md text\n"] {
        let repo = attributed(attributes);
        repo.write("a.md", "two\r\n");

        assert_committed(repo.checkpoint());

        assert_eq!(repo.changed_paths(), ["a.md"], "{attributes:?}");
        assert_eq!(repo.git(&["cat-file", "-s", "main:a.md"]), "4");
    }
}

/// Where a case's attributes files are when the checkpoint runs.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Held {
    Disk,
    /// Staged and missing from disk.
    Index,
    /// Only the last commit holds them.
    Commit,
    /// Committed, and checked out unchanged.
    Checkout,
}

/// Git's `check-attr` is the judge of which attribute files give a document a filter.
#[test]
fn a_checkpoint_reads_attributes_as_git_does() {
    const ROOT: &str = ".gitattributes";
    const NESTED: &str = "d/.gitattributes";
    const INFO: &str = ".git/info/attributes";
    const GLOBAL: &str = ".git/global-attributes";
    const SIDECARS: &str = ".emend/changes/.gitattributes";
    // Git takes a line of 2047 bytes and not one of 2048, and counts a CR only in a blob.
    let longest = format!("{:<2047}\r\n", "*.md filter=x");
    let long_after_nul = format!("*.md filter=x\0{}\n", "a".repeat(3000));
    let cases: &[(&[(&str, &str)], &str)] = &[
        (&[(ROOT, "*.md filter=x\n")], "d/b.md"),
        (&[(ROOT, "d/** filter=x\n")], "d/e/b.md"),
        (&[(ROOT, "**/b.md filter=x\n")], "b.md"),
        (&[(ROOT, "d/**/b.md filter=x\n")], "d/b.md"),
        (&[(ROOT, "d/*.md filter=x\n")], "d/e/b.md"),
        (&[(ROOT, "d**b.md filter=x\n")], "d/b.md"),
        (&[(ROOT, "d**/b.md filter=x\n")], "d/e/f/b.md"),
        (&[(ROOT, "/b.md filter=x\n")], "d/b.md"),
        (&[(ROOT, "d/**\\/b.md filter=x\n")], "d/e/f/b.md"),
        (&[(ROOT, "d/**\\/b.md filter=x\n")], "d/b.md"),
        (&[(ROOT, "**\\/b.md filter=x\n")], "d/e/b.md"),
        (&[(ROOT, "d/**\\/**\\/b.md filter=x\n")], "d/e/f/b.md"),
        (&[(ROOT, "**/b.md filter=x\n")], "db.md"),
        (&[(ROOT, "[z-a].md filter=x\n")], "z.md"),
        (&[(ROOT, "*.md -filter=y filter=x\n")], "b.md"),
        (&[(ROOT, "*.md filter=x\nb.md !filter=y\n")], "b.md"),
        (&[(ROOT, "*.md filter=x bad\0\n")], "b.md"),
        (&[(ROOT, "d/ filter=x\n")], "d/b.md"),
        (&[(ROOT, "\"my b.md\" filter=x\n")], "my b.md"),
        (&[(ROOT, "\"my\\040b.md\" filter=x\n")], "my b.md"),
        (&[(ROOT, "\"d/a \\\"b\\\".md\" filter=x\n")], "d/a \"b\".md"),
        (&[(ROOT, "[ab].md filter=x\n")], "b.md"),
        (&[(ROOT, "[!ab].md filter=x\n")], "b.md"),
        (&[(ROOT, "[a-c]?.md filter=x\n")], "b1.md"),
        (&[(ROOT, "[[:digit:]]*.md filter=x\n")], "1b.md"),
        (&[(ROOT, "\\#b.md filter=x\n")], "#b.md"),
        (&[(ROOT, "é*.md filter=x\n")], "éb.md"),
        (&[(ROOT, "\u{feff}*.md filter=x\r\n")], "b.md"),
        (&[(ROOT, "  # *.md filter=x\n")], "b.md"),
        (&[(ROOT, "!b.md filter=x\n")], "b.md"),
        (&[(ROOT, "*.md filter\n")], "b.md"),
        (&[(ROOT, "*.md filter=\n")], "b.md"),
        (&[(ROOT, "*.md filter=x\nb.md -filter\n")], "b.md"),
        (&[(ROOT, "*.md filter=x\nb.md !filter\n")], "b.md"),
        (&[(ROOT, "*.md -filter filter=x\n")], "b.md"),
        (&[(ROOT, "*.md filter=x\nb.md -filter bad$name\n")], "b.md"),
        (&[(ROOT, "*.md crypt\n[attr]crypt filter=x\n")], "b.md"),
        (
            &[(ROOT, "[attr]one filter=x\n[attr]two one\n*.md two\n")],
            "b.md",
        ),
        (&[(ROOT, "[attr]crypt filter=x\n*.md -crypt\n")], "b.md"),
        (
            &[(ROOT, "[attr]crypt filter=x\n*.md crypt -filter\n")],
            "b.md",
        ),
        (
            &[(ROOT, "[attr]crypt filter=x\n"), (NESTED, "*.md crypt\n")],
            "d/b.md",
        ),
        (&[(NESTED, "[attr]crypt filter=x\n*.md crypt\n")], "d/b.md"),
        (
            &[(ROOT, "*.md -filter\n"), (NESTED, "b.md filter=x\n")],
            "d/b.md",
        ),
        (
            &[(ROOT, "*.md filter=x\n"), (NESTED, "b.md -filter\n")],
            "d/b.md",
        ),
        (&[(NESTED, "e/b.md filter=x\n")], "d/e/b.md"),
        (&[(INFO, "*.md filter=x\n")], "b.md"),
        (
            &[(INFO, "*.md -filter\n"), (ROOT, "*.md filter=x\n")],
            "b.md",
        ),
        (
            &[(INFO, "[attr]crypt filter=x\n"), (ROOT, "*.md crypt\n")],
            "b.md",
        ),
        (&[(GLOBAL, "*.md filter=x\n")], "b.md"),
        (
            &[(GLOBAL, "*.md filter=x\n"), (ROOT, "*.md -filter\n")],
            "b.md",
        ),
        (
            &[(GLOBAL, "*.md crypt\n"), (ROOT, "[attr]crypt filter=x\n")],
            "b.md",
        ),
        // Git strips a byte-order mark from a file it reads on disk, and from no blob.
        (
            &[
                (ROOT, "*.md filter=x\n"),
                (NESTED, "\u{feff}*.md -filter\n"),
            ],
            "d/b.md",
        ),
        (
            &[
                (ROOT, "*.json filter=x\n"),
                (SIDECARS, "\u{feff}*.json -filter\n"),
            ],
            ".emend/changes/a.json",
        ),
        // A NUL ends a line of a file on disk, and the whole of a blob.
        (
            &[(ROOT, "*.md filter=x\n"), (NESTED, "# \0\n*.md -filter\n")],
            "d/b.md",
        ),
        (&[(ROOT, "# \0\n*.md filter=x\n")], "b.md"),
        (&[(ROOT, &longest)], "b.md"),
        (&[(ROOT, &long_after_nul)], "b.md"),
        // Git reads a quoted pattern only up to a NUL it decodes.
        (&[(ROOT, "\"*.md\\000\" filter=x\n")], "b.md"),
        (
            &[(ROOT, "\"*.json\\000\" filter=x\n")],
            ".emend/changes/a.json",
        ),
        // A quoted line may define a macro, and `[attr]` on its own is a pattern.
        (&[(ROOT, "\"[attr]crypt\" filter=x\n*.md crypt\n")], "b.md"),
        (&[(ROOT, "[attr] crypt filter=x\n*.md crypt\n")], "b.md"),
        // Git's own names and macro.
        (&[(ROOT, "*.md filter=x builtin_x\n")], "b.md"),
        (&[(ROOT, "[attr]diff filter=x\n*.md diff binary\n")], "b.md"),
    ];
    let mut differences = Vec::new();
    for (files, document) in cases {
        // Windows allows no quotation mark in a file name.
        if cfg!(windows) && document.contains('"') {
            continue;
        }
        let in_tree: Vec<&str> = files
            .iter()
            .map(|(file, _)| *file)
            .filter(|file| !file.starts_with(".git/"))
            .collect();
        for (held, deleted) in [Held::Disk, Held::Index, Held::Commit, Held::Checkout]
            .into_iter()
            .flat_map(|held| [(held, false), (held, true)])
        {
            // A sidecar attributes file that is staged, or removed from the index, defers as
            // staged.
            if matches!(held, Held::Index | Held::Commit)
                && in_tree.iter().any(|file| file.starts_with(".emend/"))
            {
                continue;
            }
            // The case's document is the only file in scope, so the outcome answers for it alone.
            let repo = Repo::empty();
            repo.write("code.rs", "fn main() {}\n");
            if deleted {
                repo.write(document, "old\n");
            }
            repo.commit_all("start");
            repo.git(&["config", "core.quotepath", "false"]);
            repo.git(&["config", "core.attributesfile", GLOBAL]);
            for (file, attributes) in *files {
                repo.write(file, attributes);
            }
            if held != Held::Disk && !in_tree.is_empty() {
                repo.git(&[&["add", "--"], in_tree.as_slice()].concat());
                if held != Held::Index {
                    repo.git(&["commit", "--quiet", "-m", "attributes"]);
                }
                if held == Held::Commit {
                    let unstage = ["rm", "--quiet", "--cached", "--"];
                    repo.git(&[&unstage[..], in_tree.as_slice()].concat());
                }
                if held != Held::Checkout {
                    for file in &in_tree {
                        fs::remove_file(repo.file(file)).unwrap();
                    }
                }
            }
            if deleted {
                fs::remove_file(repo.file(document)).unwrap();
            } else {
                repo.write(document, "words\n");
            }
            let (refs, index) = (repo.refs(), repo.index_bytes());

            // What Git answers from the working tree, and from the last commit.
            let values = [None, Some("--source=main")].map(|source| {
                let mut args = vec!["check-attr", "-z"];
                args.extend(source);
                args.extend(["filter", "--", document]);
                let answer = repo.git(&args);
                let value = answer.trim_end_matches('\0').rsplit('\0').next();
                value.unwrap().to_string()
            });
            let filtered = values
                .iter()
                .any(|value| !["set", "unset", "unspecified"].contains(&value.as_str()));
            let outcome = repo.checkpoint();

            let case = format!("{held:?} deleted={deleted} {document:?} {files:?}");
            if (outcome == Checkpoint::Deferred(Deferral::ExternalFilter)) != filtered {
                let case: String = case.chars().take(160).collect();
                differences.push(format!("{case}: Git says {values:?}, {outcome:?}"));
            } else if filtered {
                assert_eq!(repo.refs(), refs, "{case}");
                assert_eq!(repo.index_bytes(), index, "{case}");
                assert!(deleted || !repo.holds_plain_text_of(document), "{case}");
            }
        }
    }
    assert!(differences.is_empty(), "{}", differences.join("\n"));
}

/// `text` followed by blank lines up to the size at which Git ignores an attributes file whole.
fn too_large_for_git(text: &str) -> String {
    let mut huge = text.to_string();
    huge.push_str(&"\n".repeat(100 * 1024 * 1024 - huge.len()));
    huge
}

#[test]
fn an_attributes_file_too_large_for_git_overrides_nothing() {
    // Git measures the whole file, the byte-order mark it goes on to strip included.
    for mark in ["", "\u{feff}"] {
        for (path, deleted) in [
            ("d/b.md", false),
            (".emend/changes/a.json", false),
            ("d/b.md", true),
        ] {
            // Only the working tree names the filter, and `path` is the only file in scope, so
            // nothing else can answer for the override.
            let repo = Repo::empty();
            repo.write("code.rs", "fn main() {}\n");
            if deleted {
                repo.write(path, "old\n");
            }
            repo.commit_all("start");
            repo.write(
                ".gitattributes",
                "*.md filter=emend-undefined\n*.json filter=emend-undefined\n",
            );
            let (folder, name) = path.rsplit_once('/').unwrap();
            repo.write(
                &format!("{folder}/.gitattributes"),
                &too_large_for_git(&format!("{mark}{name} -filter\n")),
            );
            if deleted {
                fs::remove_file(repo.file(path)).unwrap();
            } else {
                repo.write(path, "secret\n");
            }
            assert_eq!(
                repo.git(&["check-attr", "filter", "--", path]),
                format!("{path}: filter: emend-undefined")
            );

            assert_defers_untouched(&repo, Deferral::ExternalFilter);

            assert!(deleted || !repo.holds_plain_text_of(path), "{path}");
        }
    }
}

/// Git takes the index's copy of an attributes file that is too large to read on disk.
#[test]
fn a_staged_attributes_file_applies_where_the_one_on_disk_is_too_large_for_git() {
    let repo = attributed("code.rs text\n");
    repo.write(".gitattributes", FILTERED_DOCUMENTS);
    repo.git(&["add", ".gitattributes"]);
    repo.write(".gitattributes", &too_large_for_git(""));
    repo.write("a.md", "secret\n");
    assert!(repo
        .git(&["check-attr", "filter", "--", "a.md"])
        .ends_with("a.md: filter: emend-undefined"));

    assert_defers_untouched(&repo, Deferral::ExternalFilter);

    assert!(!repo.holds_plain_text_of("a.md"));
}

/// A disk that ignores case has one file for `.GitAttributes` and `.gitattributes`.
#[test]
fn a_committed_attributes_file_applies_in_any_case_where_the_disk_ignores_case() {
    let repo = Repo::with_literal_names();
    repo.stage_only(".GitAttributes", "*.md filter=emend-undefined\n");
    repo.git(&["commit", "--quiet", "-m", "attributes"]);
    repo.write("a.md", "secret\n");

    repo.assert_defers_under(CASELESS, "", Deferral::ExternalFilter);
}
