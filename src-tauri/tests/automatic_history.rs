// ABOUTME: Integration tests for TD-8's automatic history: when an open project's debounced worker
// ABOUTME: commits, and what it leaves alone, over real repositories and an injected clock.

use std::collections::BTreeMap;
use std::fs;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use emend_lib::agent::project::{OpenProject, ProjectObservers, SharedOpenProject};
use emend_lib::agent::run_queue::{RunQueue, RunRequest};
use emend_lib::agent::session::{AgentSession, SessionError};
use emend_lib::commands::comments::create_comment;
use emend_lib::commands::project::{
    close_history_before_exit_on, close_history_before_exit_spawning, close_project_on,
    ClosingHistory,
};
use emend_lib::gitops::automatic_history::{
    AutomaticHistory, HistoryClock, HistoryHandle, HistoryScope,
};
use emend_lib::gitops::main_checkout::{
    Abandonment, Checkpoint, CommitIdentity, Deferral, MainCheckout, Step,
};
use emend_lib::store::log::AppLog;
use emend_lib::store::project_identity::project_dir;
use notify::event::{EventKind, ModifyKind, RemoveKind, RenameMode};

const MINUTE: Duration = Duration::from_secs(60);
const SECOND: Duration = Duration::from_secs(1);
const EMEND: &str = "Emend <noreply@emend.invalid>";

#[derive(Default)]
struct ManualClock {
    now: Mutex<Duration>,
    wakers: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
}

impl ManualClock {
    fn advance(&self, by: Duration) {
        *self.now.lock().unwrap() += by;
        for wake in self.wakers.lock().unwrap().iter() {
            wake();
        }
    }
}

impl HistoryClock for ManualClock {
    fn now(&self) -> Duration {
        *self.now.lock().unwrap()
    }

    fn real_wait(&self, _remaining: Duration) -> Option<Duration> {
        None
    }

    fn on_advance(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.wakers.lock().unwrap().push(wake);
    }
}

/// An empty stand-in for the machine's global and system Git configuration, so that no test reads
/// the real one. libgit2 holds the search paths for the whole process.
fn config_home() -> &'static Path {
    static HOME: OnceLock<tempfile::TempDir> = OnceLock::new();
    HOME.get_or_init(|| {
        let home = tempfile::tempdir().unwrap();
        for level in [
            git2::ConfigLevel::ProgramData,
            git2::ConfigLevel::System,
            git2::ConfigLevel::XDG,
            git2::ConfigLevel::Global,
        ] {
            // SAFETY: every test passes through this `OnceLock` before it uses libgit2.
            unsafe { git2::opts::set_search_path(level, home.path()).unwrap() };
        }
        home
    })
    .path()
}

struct Repo {
    directory: tempfile::TempDir,
}

impl Repo {
    /// A repository on `main` whose one commit holds `a.md`.
    fn new() -> Repo {
        config_home();
        let repo = Repo {
            directory: tempfile::tempdir().unwrap(),
        };
        repo.git(&["init", "--quiet", "--initial-branch=main"]);
        repo.write("a.md", "first\n");
        repo.git(&["add", "a.md"]);
        repo.git(&[
            "-c",
            "user.name=Author",
            "-c",
            "user.email=author@example.invalid",
            "commit",
            "--quiet",
            "-m",
            "first",
        ]);
        repo
    }

    fn path(&self) -> &Path {
        self.directory.path()
    }

    fn write(&self, relative: &str, content: &str) {
        let path = self.path().join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn git(&self, args: &[&str]) -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(self.path())
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", config_home().join("unused"))
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn commits(&self) -> usize {
        self.git(&["rev-list", "--count", "main"])
            .trim()
            .parse()
            .unwrap()
    }

    fn committed(&self, path: &str) -> String {
        self.git(&["show", &format!("main:{path}")])
    }

    fn tracked(&self) -> Vec<String> {
        self.git(&["ls-tree", "-r", "--name-only", "main"])
            .lines()
            .map(str::to_string)
            .collect()
    }

    /// `HEAD`, every ref and the index's bytes.
    fn checkout_state(&self) -> (String, String, Vec<u8>) {
        (
            fs::read_to_string(self.path().join(".git/HEAD")).unwrap(),
            self.git(&["for-each-ref"]),
            fs::read(self.path().join(".git/index")).unwrap(),
        )
    }
}

/// A worker with no watcher: the test reports each change itself.
struct Worker {
    clock: Arc<ManualClock>,
    history: AutomaticHistory,
}

impl Worker {
    fn start(root: &Path) -> Worker {
        let clock = Arc::new(ManualClock::default());
        let history = AutomaticHistory::start(root, Arc::clone(&clock) as Arc<_>);
        Worker { clock, history }
    }

    fn change(&self, repo: &Repo, path: &str, content: &str) {
        repo.write(path, content);
        self.history.handle().changed();
    }

    fn pass(&self, time: Duration) {
        self.clock.advance(time);
        self.history.handle().settle();
    }

    /// Renames a file no checkpoint records, and reports it as the watcher would: by the old path
    /// alone, as Windows can, or by both.
    fn rename_unsupported(&self, repo: &Repo, mode: RenameMode) {
        let (old, new) = (repo.path().join("old.bin"), repo.path().join("new.bin"));
        repo.write("old.bin", "binary\n");
        let mut scope = HistoryScope::new(repo.path());
        fs::rename(&old, &new).unwrap();
        let mut event = notify::Event::new(EventKind::Modify(ModifyKind::Name(mode))).add_path(old);
        if mode == RenameMode::Both {
            event = event.add_path(new);
        }
        if scope.is_change(&event) {
            self.history.handle().changed();
        }
    }

    /// Renames an empty folder that has a document's name, and reports it as inotify does: the old
    /// path, the new one, then both.
    fn rename_empty_folder(&self, repo: &Repo) {
        let (old, new) = (repo.path().join("old.md"), repo.path().join("new.md"));
        fs::create_dir(&old).unwrap();
        let mut scope = HistoryScope::new(repo.path());
        fs::rename(&old, &new).unwrap();
        for (mode, paths) in [
            (RenameMode::From, vec![&old]),
            (RenameMode::To, vec![&new]),
            (RenameMode::Both, vec![&old, &new]),
        ] {
            let mut event = notify::Event::new(EventKind::Modify(ModifyKind::Name(mode)));
            event.paths = paths.into_iter().cloned().collect();
            if scope.is_change(&event) {
                self.history.handle().changed();
            }
        }
    }
}

fn open(root: &Path) -> (OpenProject, Arc<ManualClock>) {
    let clock = Arc::new(ManualClock::default());
    let project = OpenProject::open_with_history_clock(
        root,
        Arc::clone(&clock) as Arc<_>,
        ProjectObservers::default(),
    )
    .unwrap();
    (project, clock)
}

/// Moves quiet minutes on until `done`: the watcher reports a write a little after it lands.
fn pass_quiet_minutes_until(clock: &ManualClock, history: &HistoryHandle, done: impl Fn() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "no automatic commit arrived"
        );
        clock.advance(MINUTE);
        history.settle();
        thread::yield_now();
    }
}

#[test]
fn a_document_changed_in_an_open_project_is_committed_after_the_quiet_period() {
    let repo = Repo::new();
    let (project, clock) = open(repo.path());

    repo.write("a.md", "second\n");
    pass_quiet_minutes_until(&clock, &project.history(), || repo.commits() > 1);

    assert_eq!(repo.commits(), 2);
    assert_eq!(repo.committed("a.md"), "second\n");
}

#[test]
fn a_new_comment_alone_is_committed_after_the_quiet_period() {
    let repo = Repo::new();
    let (project, clock) = open(repo.path());

    create_comment(
        repo.path().to_string_lossy().into_owned(),
        "a.md".into(),
        "alice".into(),
        "Why first?".into(),
        None,
        1_800_000_000,
    )
    .unwrap();
    let holds_comment = || {
        repo.tracked()
            .iter()
            .any(|path| path.starts_with(".emend/comments/"))
    };
    pass_quiet_minutes_until(&clock, &project.history(), holds_comment);

    assert_eq!(repo.committed("a.md"), "first\n");
}

#[test]
fn a_commit_is_made_one_minute_after_the_last_change() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());

    worker.change(&repo, "a.md", "second\n");
    worker.pass(MINUTE - SECOND);
    worker.change(&repo, "a.md", "third\n");
    worker.pass(30 * SECOND);
    worker.rename_unsupported(&repo, RenameMode::From);
    worker.rename_empty_folder(&repo);
    worker.pass(30 * SECOND - SECOND);
    assert_eq!(repo.commits(), 1);

    worker.pass(SECOND);

    assert_eq!(repo.commits(), 2);
    assert_eq!(repo.committed("a.md"), "third\n");
}

#[test]
fn removing_a_folder_whose_name_ends_in_tmp_commits_its_documents_deletion() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    worker.change(&repo, "notes.tmp/b.md", "draft\n");
    worker.pass(MINUTE);
    assert_eq!(repo.committed("notes.tmp/b.md"), "draft\n");
    let commits = repo.commits();

    let folder = repo.path().join("notes.tmp");
    let mut scope = HistoryScope::new(repo.path());
    fs::remove_dir_all(&folder).unwrap();
    let removed = notify::Event::new(EventKind::Remove(RemoveKind::Folder)).add_path(folder);
    if scope.is_change(&removed) {
        worker.history.handle().changed();
    }
    worker.pass(MINUTE);

    assert_eq!(repo.commits(), commits + 1);
    assert!(!repo.tracked().contains(&"notes.tmp/b.md".to_string()));
}

#[test]
fn continuous_changes_are_committed_every_ten_minutes_and_not_before() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    let step = Duration::from_secs(30);

    // No document has changed yet, so this starts no count.
    worker.rename_unsupported(&repo, RenameMode::Both);
    worker.rename_empty_folder(&repo);
    worker.pass(step);

    // A change every thirty seconds for twenty-five minutes, noting when each commit appears.
    let mut committed_at = Vec::new();
    for tick in 0..50u32 {
        worker.change(&repo, "a.md", &format!("edit {tick}\n"));
        worker.pass(step - SECOND);
        let before = repo.commits();
        worker.pass(SECOND);
        if repo.commits() > before {
            committed_at.push(step * (tick + 1));
        }
        assert_eq!(repo.commits(), 1 + committed_at.len(), "at tick {tick}");
    }

    assert_eq!(committed_at, [10 * MINUTE, 20 * MINUTE]);
}

#[test]
fn the_ten_minutes_start_again_after_a_minute_without_a_change() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    worker.change(&repo, "a.md", "early\n");
    worker.pass(5 * MINUTE);
    assert_eq!(repo.commits(), 2);

    for tick in 0..19u32 {
        worker.change(&repo, "a.md", &format!("edit {tick}\n"));
        worker.pass(Duration::from_secs(30));
    }
    assert_eq!(
        repo.commits(),
        2,
        "nine and a half minutes into the new run"
    );

    worker.change(&repo, "a.md", "last\n");
    worker.pass(Duration::from_secs(30));
    assert_eq!(repo.commits(), 3);
}

#[test]
fn a_deleted_ignore_rule_is_restored_before_each_commit() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    worker.change(&repo, "a.md", "second\n");
    worker.pass(MINUTE);
    assert!(repo.tracked().contains(&".emend/.gitignore".to_string()));

    repo.write(".emend/tab-session.json", "{}\n");
    repo.write(".emend/.gitignore", "");
    worker.change(&repo, "a.md", "third\n");
    worker.pass(MINUTE);

    assert_eq!(repo.commits(), 3);
    assert!(repo
        .committed(".emend/.gitignore")
        .contains("tab-session.json"));
    assert!(!repo
        .tracked()
        .contains(&".emend/tab-session.json".to_string()));
}

#[test]
fn no_commit_is_made_while_the_ignore_rule_cannot_be_restored() {
    let repo = Repo::new();
    let data = tempfile::tempdir().unwrap();
    let log = AppLog::open(data.path());
    let clock = Arc::new(ManualClock::default());
    let history = AutomaticHistory::start_logging(
        repo.path(),
        Arc::clone(&clock) as Arc<_>,
        log.project(repo.path()),
    );
    let worker = Worker { clock, history };
    // A folder where the file belongs cannot be appended to.
    fs::create_dir_all(repo.path().join(".emend/.gitignore")).unwrap();
    worker.change(&repo, "a.md", "second\n");
    worker.change(&repo, "b.md", "new\n");
    worker.pass(MINUTE);
    assert_eq!(repo.commits(), 1);
    log.flush(Duration::from_secs(30));
    let folder = project_dir(data.path(), "logs", repo.path());
    let logged: String = fs::read_dir(folder)
        .unwrap()
        .filter_map(|entry| fs::read_to_string(entry.unwrap().path()).ok())
        .collect();
    assert!(logged.contains("\"checkpoint.failed\""), "{logged}");

    fs::remove_dir(repo.path().join(".emend/.gitignore")).unwrap();
    worker.change(&repo, "a.md", "third\n");
    worker.pass(MINUTE);

    assert_eq!(repo.commits(), 2);
    assert_eq!(repo.committed("a.md"), "third\n");
    assert_eq!(repo.committed("b.md"), "new\n");
}

#[test]
fn another_branch_is_left_alone_and_its_changes_are_committed_once_main_is_back() {
    let repo = Repo::new();
    repo.git(&["switch", "--quiet", "-c", "draft"]);
    let worker = Worker::start(repo.path());
    let before = repo.checkout_state();

    worker.change(&repo, "b.md", "new\n");
    worker.pass(MINUTE);
    assert_eq!(repo.checkout_state(), before);

    repo.git(&["switch", "--quiet", "main"]);
    worker.change(&repo, "a.md", "second\n");
    worker.pass(MINUTE);

    assert_eq!(repo.commits(), 2);
    assert_eq!(repo.committed("a.md"), "second\n");
    assert_eq!(repo.committed("b.md"), "new\n");
}

/// Every file under `root` outside `.git`, with its bytes and modification time.
fn working_files(root: &Path) -> BTreeMap<PathBuf, (Vec<u8>, SystemTime)> {
    let mut found = BTreeMap::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            if entry.file_name() == ".git" {
                continue;
            }
            if entry.file_type().unwrap().is_dir() {
                pending.push(entry.path());
            } else {
                let modified = entry.metadata().unwrap().modified().unwrap();
                found.insert(entry.path(), (fs::read(entry.path()).unwrap(), modified));
            }
        }
    }
    found
}

#[test]
fn a_folder_without_a_repository_gets_no_repository_and_no_file() {
    config_home();
    let plain = tempfile::tempdir().unwrap();
    fs::write(plain.path().join("a.md"), "draft\n").unwrap();
    let before = working_files(plain.path());
    let worker = Worker::start(plain.path());

    worker.history.handle().changed();
    worker.pass(MINUTE);
    drop(worker);

    assert_eq!(working_files(plain.path()), before);
    let names: Vec<_> = fs::read_dir(plain.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    assert_eq!(names, ["a.md"]);
}

#[test]
fn a_commit_writes_no_working_file_and_pushes_nothing() {
    let repo = Repo::new();
    let remote = tempfile::tempdir().unwrap();
    repo.git(&[
        "init",
        "--quiet",
        "--bare",
        &remote.path().to_string_lossy(),
    ]);
    repo.git(&["remote", "add", "origin", &remote.path().to_string_lossy()]);
    let worker = Worker::start(repo.path());
    worker.change(&repo, "a.md", "second\n");
    // The rule is already in force, so nothing at all is left for the worker to write.
    repo.write(".emend/.gitignore", "tab-session.json\n");
    let before = working_files(repo.path());

    worker.pass(MINUTE);

    assert_eq!(repo.commits(), 2);
    assert_eq!(working_files(repo.path()), before);
    assert_eq!(repo.git(&["ls-remote", "origin"]), "");
}

#[test]
fn a_commit_is_signed_by_emend_whatever_git_is_configured_with() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    let signatures = || repo.git(&["log", "-1", "--format=%an <%ae>|%cn <%ce>", "main"]);
    let configs = [
        repo.path().join(".git/config"),
        config_home().join(".gitconfig"),
        config_home().join("gitconfig"),
    ];
    let read_configs = || configs.each_ref().map(|path| fs::read(path).ok());

    let unset = read_configs();
    let merged = git2::Repository::open(repo.path())
        .unwrap()
        .config()
        .unwrap();
    assert!(merged.get_entry("user.name").is_err());
    assert!(merged.get_entry("user.email").is_err());
    worker.change(&repo, "a.md", "second\n");
    worker.pass(MINUTE);
    assert_eq!(repo.commits(), 2);
    assert_eq!(signatures().trim(), format!("{EMEND}|{EMEND}"));
    assert_eq!(read_configs(), unset);

    for path in &configs {
        let mut text = fs::read_to_string(path).unwrap_or_default();
        text.push_str("[user]\n\tname = Someone\n\temail = someone@example.invalid\n");
        fs::write(path, text).unwrap();
    }
    let set = read_configs();
    worker.change(&repo, "a.md", "third\n");
    worker.pass(MINUTE);

    assert_eq!(repo.commits(), 3);
    assert_eq!(signatures().trim(), format!("{EMEND}|{EMEND}"));
    assert_eq!(read_configs(), set);
    for path in &configs[1..] {
        fs::remove_file(path).unwrap();
    }
}

#[test]
fn closing_the_project_commits_what_is_pending_and_nothing_afterwards() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    let history = worker.history.handle();
    worker.change(&repo, "a.md", "second\n");

    history.close();
    assert_eq!(repo.commits(), 2);

    worker.change(&repo, "a.md", "third\n");
    worker.pass(20 * MINUTE);
    assert_eq!(repo.commits(), 2);
}

#[test]
fn closing_a_project_through_the_command_commits_its_pending_change() {
    let repo = Repo::new();
    let (project, _clock) = open(repo.path());
    let history = project.history();
    let session: SharedOpenProject = Arc::new(Mutex::new(Some(project)));
    let queue = RunQueue::new(|_: &RunRequest| -> Result<AgentSession, SessionError> {
        unreachable!("this test never starts a run")
    });
    repo.write("a.md", "second\n");
    history.changed();

    close_project_on(&session, &queue).unwrap();

    assert_eq!(repo.commits(), 2);
}

#[test]
fn an_app_exit_waits_for_the_closing_commit() {
    let repo = Repo::new();
    let (project, _clock) = open(repo.path());
    repo.write("a.md", "second\n");
    project.history().changed();
    let session: SharedOpenProject = Arc::new(Mutex::new(Some(project)));
    let closing = ClosingHistory::default();
    let (exit, exited) = mpsc::channel();
    let refused = || panic!("the exit was already under way");
    let mut waiting = None;

    let held = close_history_before_exit_spawning(
        &session,
        &closing,
        |close| waiting = Some(close),
        move || exit.send(()).unwrap(),
    );
    assert!(held);
    // Asked again before the waiting thread has run at all.
    assert!(close_history_before_exit_on(&session, &closing, refused));

    thread::spawn(waiting.unwrap());
    exited.recv_timeout(Duration::from_secs(30)).unwrap();
    assert_eq!(repo.commits(), 2);
    assert!(!close_history_before_exit_on(&session, &closing, refused));
}

#[test]
fn a_checkpoint_abandoned_while_preparing_its_journal_moves_no_ref() {
    let repo = Repo::new();
    repo.write("a.md", "second\n");
    let abandonment = Abandonment::default();
    let journal = repo.path().join(".git/emend-checkpoint.json");

    let outcome = MainCheckout::new(repo.path())
        .checkpoint_abandonable_observed(
            &CommitIdentity::without_account(),
            git2::Time::new(1_800_000_000, 0),
            &abandonment,
            &mut |step| {
                if step == Step::JournalStaged {
                    assert!(!journal.exists());
                    abandonment.abandon();
                }
                ControlFlow::Continue(())
            },
        )
        .unwrap();

    assert_eq!(outcome, Checkpoint::Deferred(Deferral::Abandoned));
    assert_eq!(repo.commits(), 1);
    let left: Vec<_> = fs::read_dir(repo.path().join(".git"))
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("emend-") && name != "emend-checkout.lock")
        .collect();
    assert_eq!(left, Vec::<String>::new());
}

#[test]
fn a_close_gives_up_after_five_seconds_and_its_checkpoint_commits_nothing() {
    let repo = Repo::new();
    let worker = Worker::start(repo.path());
    let history = worker.history.handle();

    // Another holder of the main-checkout lane, which the closing checkpoint must wait for.
    let (held, holding) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let root = repo.path().to_path_buf();
    let holder = thread::spawn(move || {
        let _ = MainCheckout::new(&root).checkpoint_observed(
            &CommitIdentity::without_account(),
            git2::Time::new(1_800_000_000, 0),
            &mut |step| {
                if step != Step::HeadRead {
                    return ControlFlow::Continue(());
                }
                held.send(()).unwrap();
                released.recv().unwrap();
                ControlFlow::Break(())
            },
        );
    });
    holding.recv().unwrap();
    worker.change(&repo, "a.md", "second\n");

    let returned = Arc::new(AtomicBool::new(false));
    let closer = {
        let (history, returned) = (history.clone(), Arc::clone(&returned));
        thread::spawn(move || {
            history.close();
            returned.store(true, Ordering::SeqCst);
        })
    };
    while !history.is_closing() {
        thread::yield_now();
    }
    worker.clock.advance(4 * SECOND);
    assert!(!returned.load(Ordering::SeqCst));
    worker.clock.advance(SECOND);
    closer.join().unwrap();

    release.send(()).unwrap();
    holder.join().unwrap();
    history.settle();
    assert_eq!(repo.commits(), 1);
}
