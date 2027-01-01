// ABOUTME: TD-8's debounced worker: decides when an open project's automatic checkpoint is due, runs
// ABOUTME: it after restoring the tab-session ignore rule, and runs a pending one when it closes.

//! The rules are tech-design §3.2c, "When an automatic checkpoint runs". [`Schedule`] holds the
//! timing alone; [`AutomaticHistory`] owns the one thread that runs checkpoints for a project.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use notify::event::{CreateKind, EventKind, ModifyKind, RemoveKind};

use super::main_checkout::{
    is_portable_sidecar, Abandonment, Checkpoint, CommitIdentity, MainCheckout,
};
use crate::commands::document::is_supported_document_path;
use crate::commands::path_confine::canonical_relative;
use crate::project_files::{is_project_path_enumerable, is_user_visible, EntryKind};
use crate::store::log::{ErrorValue, ProjectEvent, ProjectLog};
use crate::store::tab_session;

/// How long nothing may change before a pending checkpoint is due.
const QUIET_PERIOD: Duration = Duration::from_secs(60);
/// The longest that changes arriving less than [`QUIET_PERIOD`] apart may put a checkpoint off.
const CHANGE_LIMIT: Duration = Duration::from_secs(10 * 60);
/// The longest a close waits for its checkpoint.
const CLOSE_WAIT: Duration = Duration::from_secs(5);

/// The time the worker goes by, injected so that no test sleeps.
pub trait HistoryClock: Send + Sync {
    /// The time since a fixed, arbitrary origin.
    fn now(&self) -> Duration;

    /// How long a thread may really wait for `remaining` of this clock's time, or `None` for a
    /// clock that moves only when it says so, through [`on_advance`](Self::on_advance).
    fn real_wait(&self, remaining: Duration) -> Option<Duration>;

    /// Has `wake` called each time a clock that does not run by itself moves.
    fn on_advance(&self, _wake: Box<dyn Fn() + Send + Sync>) {}
}

/// The shipped clock.
pub struct MonotonicClock(Instant);

impl Default for MonotonicClock {
    fn default() -> MonotonicClock {
        MonotonicClock(Instant::now())
    }
}

impl HistoryClock for MonotonicClock {
    fn now(&self) -> Duration {
        self.0.elapsed()
    }

    fn real_wait(&self, remaining: Duration) -> Option<Duration> {
        Some(remaining)
    }
}

/// When the next checkpoint is due. Changes are counted, so that a checkpoint records exactly those
/// made before it started.
#[derive(Default)]
struct Schedule {
    changes: u64,
    recorded: u64,
    last_change: Duration,
    limit_start: Duration,
    /// Whether the timers run: from a change until the quiet period's checkpoint comes due.
    armed: bool,
}

impl Schedule {
    fn change(&mut self, now: Duration) {
        if self.changes == 0 || now.saturating_sub(self.last_change) >= QUIET_PERIOD {
            self.limit_start = now;
        }
        self.last_change = now;
        self.changes += 1;
        self.armed = true;
    }

    fn is_pending(&self) -> bool {
        self.changes > self.recorded
    }

    fn next_due(&self) -> Option<Duration> {
        (self.armed && self.is_pending())
            .then(|| (self.last_change + QUIET_PERIOD).min(self.limit_start + CHANGE_LIMIT))
    }

    /// Whether a checkpoint is due at `now`. Where the limit made it so, its count starts again,
    /// whatever then becomes of the checkpoint.
    fn take_due(&mut self, now: Duration) -> bool {
        if self.next_due().is_none_or(|due| due > now) {
            return false;
        }
        while self.limit_start + CHANGE_LIMIT <= now {
            self.limit_start += CHANGE_LIMIT;
        }
        if self.last_change + QUIET_PERIOD <= now {
            self.armed = false;
        }
        true
    }
}

#[derive(Default)]
struct State {
    schedule: Schedule,
    /// The running checkpoint: the changes made before it started, and its abandonment.
    running: Option<(u64, Arc<Abandonment>)>,
    closing: bool,
    /// The changes the checkpoint running when the close began will record, if one was running.
    covered_at_close: u64,
    /// The close stopped waiting, so nothing further may start.
    abandoned: bool,
    /// The worker has finished and starts no further checkpoint.
    done: bool,
    settle_requested: u64,
    settled: u64,
}

/// Says whether the disk holds a change that nothing has reported.
type UnreportedProbe = Box<dyn FnOnce() -> bool + Send>;

struct Shared {
    state: Mutex<State>,
    /// Asked once, as the close begins: a watcher delivers a write a little after it lands.
    unreported: Mutex<Option<UnreportedProbe>>,
    changed: Condvar,
    clock: Arc<dyn HistoryClock>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    /// Waits for a signal, or until the clock may have reached `deadline`.
    fn wait<'a>(
        &self,
        state: MutexGuard<'a, State>,
        deadline: Option<Duration>,
    ) -> MutexGuard<'a, State> {
        let real = deadline.and_then(|deadline| {
            self.clock
                .real_wait(deadline.saturating_sub(self.clock.now()))
        });
        match real {
            Some(real) => {
                self.changed
                    .wait_timeout(state, real)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0
            }
            None => self
                .changed
                .wait(state)
                .unwrap_or_else(PoisonError::into_inner),
        }
    }
}

/// One open project's automatic history. Dropping it closes it.
pub struct AutomaticHistory(HistoryHandle);

impl AutomaticHistory {
    pub fn start(project_root: &Path, clock: Arc<dyn HistoryClock>) -> AutomaticHistory {
        AutomaticHistory::start_logging(project_root, clock, ProjectLog::default())
    }

    /// [`start`](Self::start), recording what a checkpoint could not do in `log` (TD-34).
    pub fn start_logging(
        project_root: &Path,
        clock: Arc<dyn HistoryClock>,
        log: ProjectLog,
    ) -> AutomaticHistory {
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
            unreported: Mutex::new(None),
            changed: Condvar::new(),
            clock,
        });
        let weak = Arc::downgrade(&shared);
        shared.clock.on_advance(Box::new(move || {
            if let Some(shared) = weak.upgrade() {
                // Taken so the signal cannot fall between a waiter's look at the clock and its wait.
                let _state = shared.lock();
                shared.changed.notify_all();
            }
        }));
        let worker = Arc::clone(&shared);
        let root = project_root.to_path_buf();
        // Never joined: a close that stops waiting leaves it to finish behind a foreign lane.
        thread::spawn(move || run(&worker, &root, &log));
        AutomaticHistory(HistoryHandle(shared))
    }

    pub fn handle(&self) -> HistoryHandle {
        self.0.clone()
    }
}

impl Drop for AutomaticHistory {
    fn drop(&mut self) {
        self.0.close();
    }
}

/// A way to report changes to, and to close, a project's automatic history from other threads.
#[derive(Clone)]
pub struct HistoryHandle(Arc<Shared>);

impl HistoryHandle {
    /// Records that a file in the checkpoint's scope changed just now.
    pub fn changed(&self) {
        let mut state = self.0.lock();
        let now = self.0.clock.now();
        state.schedule.change(now);
        self.0.changed.notify_all();
    }

    fn probe_at_close(&self, probe: UnreportedProbe) {
        *lock(&self.0.unreported) = Some(probe);
    }

    /// Returns once the worker has run every checkpoint due by now, or has finished.
    pub fn settle(&self) {
        let mut state = self.0.lock();
        state.settle_requested += 1;
        let ticket = state.settle_requested;
        self.0.changed.notify_all();
        while state.settled < ticket && !state.done {
            state = self.0.wait(state, None);
        }
    }

    pub fn is_closing(&self) -> bool {
        self.0.lock().closing
    }

    /// Whether a close has begun and may still be waiting for its checkpoint.
    pub fn is_close_waiting(&self) -> bool {
        let state = self.0.lock();
        state.closing && !state.done && !state.abandoned
    }

    /// Stops the timers and has the worker run a pending checkpoint, without waiting for it.
    /// [`is_close_waiting`](Self::is_close_waiting) holds from here until [`close`](Self::close)
    /// would return.
    pub fn begin_close(&self) {
        self.begin_close_locked(&mut self.0.lock());
    }

    fn begin_close_locked(&self, state: &mut State) {
        if !state.closing {
            state.closing = true;
            state.covered_at_close = state.running.as_ref().map_or(0, |(covers, _)| *covers);
            self.0.changed.notify_all();
        }
    }

    /// Begins the close and waits for its checkpoint, for at most [`CLOSE_WAIT`]. A checkpoint
    /// that has not written its journal by then never does, and none starts after this returns.
    pub fn close(&self) {
        let mut state = self.0.lock();
        self.begin_close_locked(&mut state);
        let deadline = self.0.clock.now() + CLOSE_WAIT;
        while !state.done && !state.abandoned && self.0.clock.now() < deadline {
            state = self.0.wait(state, Some(deadline));
        }
        if !state.done {
            state.abandoned = true;
            if let Some((_, abandonment)) = &state.running {
                abandonment.abandon();
            }
            self.0.changed.notify_all();
        }
    }
}

fn run(shared: &Shared, project_root: &Path, log: &ProjectLog) {
    let mut state = shared.lock();
    loop {
        let ticket = state.settle_requested;
        let closing = state.closing;
        if closing {
            if let Some(probe) = lock(&shared.unreported).take() {
                // It walks the project, which must not hold up the close's wait.
                drop(state);
                let unreported = probe();
                state = shared.lock();
                if unreported {
                    state.schedule.change(shared.clock.now());
                }
                continue;
            }
        }
        let due = if closing {
            !state.abandoned
                && state.schedule.is_pending()
                && state.schedule.changes > state.covered_at_close
        } else {
            let now = shared.clock.now();
            state.schedule.take_due(now)
        };
        if due {
            let covers = state.schedule.changes;
            let abandonment = Arc::new(Abandonment::default());
            state.running = Some((covers, Arc::clone(&abandonment)));
            drop(state);
            let recorded = checkpoint(project_root, log, &abandonment);
            state = shared.lock();
            state.running = None;
            if recorded {
                state.schedule.recorded = covers;
            }
            if !closing {
                continue;
            }
        }
        if closing {
            break;
        }
        state.settled = ticket;
        shared.changed.notify_all();
        let next = state.schedule.next_due();
        state = shared.wait(state, next);
    }
    state.done = true;
    shared.changed.notify_all();
}

/// Runs one checkpoint, and says whether nothing is left for it to record.
fn checkpoint(project_root: &Path, log: &ProjectLog, abandonment: &Abandonment) -> bool {
    try_checkpoint(project_root, log, abandonment).unwrap_or_else(|error| {
        log.record(ProjectEvent::CheckpointFailed(error));
        false
    })
}

fn try_checkpoint(
    project_root: &Path,
    log: &ProjectLog,
    abandonment: &Abandonment,
) -> Result<bool, ErrorValue> {
    let checkout = MainCheckout::new(project_root).logging(log.clone());
    // D12: a folder with no repository gets no file, the ignore rule included.
    if !checkout.is_versioned().map_err(|error| error.value())? {
        return Ok(true);
    }
    tab_session::restore_ignore_rule_logging(project_root, log)
        .map_err(|error| ErrorValue::io(&error))?;
    let identity = CommitIdentity::without_account();
    // Only for the local time and offset; `identity` signs the commit (FR-X-14).
    let when = git2::Signature::now(&identity.name, &identity.email)
        .map_err(|error| ErrorValue::git(&error))?
        .when();
    let outcome = checkout
        .checkpoint_abandonable(&identity, when, abandonment)
        .map_err(|error| error.value())?;
    Ok(!matches!(outcome, Checkpoint::Deferred(_)))
}

/// How long after a folder arrives it is looked into again.
const SECOND_LOOK: Duration = Duration::from_secs(1);

/// Which events under a project are changes to something a checkpoint records. A path that has gone
/// says nothing about what it was, so this keeps the names of the recorded files and of the folders
/// it has seen. Each file's stamp lets a close find a write that no event has reported yet.
pub struct HistoryScope {
    root: PathBuf,
    recorded: BTreeMap<String, Stamp>,
    /// Paths last known to be folders. One stays after its folder leaves, because a platform may
    /// report a departed path more than once.
    folders: BTreeSet<String>,
    /// Folders that have arrived and are still to be looked into again.
    arrived: BTreeSet<String>,
}

impl HistoryScope {
    pub fn new(root: &Path) -> HistoryScope {
        let mut scope = HistoryScope {
            root: root.to_path_buf(),
            recorded: BTreeMap::new(),
            folders: BTreeSet::new(),
            arrived: BTreeSet::new(),
        };
        scope.learn("");
        scope
    }

    /// Whether a native filesystem event is such a change.
    pub fn is_change(&mut self, event: &notify::Event) -> bool {
        let mut changed = false;
        for path in &event.paths {
            if let Ok(relative) = path.strip_prefix(&self.root) {
                let relative = canonical_relative(&relative.to_string_lossy());
                // Every path is looked at, so that the names stay current.
                changed |= self.path_changed(&relative, event.kind, path);
            }
        }
        changed
    }

    /// Whether a folder has arrived that is still to be looked into again. A platform may watch a
    /// new folder only after reporting it, so what is written into it in between says nothing.
    pub fn awaits_second_look(&self) -> bool {
        !self.arrived.is_empty()
    }

    /// Looks into the folders that have arrived, and says whether any holds a file not yet seen.
    pub fn look_again(&mut self) -> bool {
        let before = self.recorded.len();
        for folder in std::mem::take(&mut self.arrived) {
            self.learn(&folder);
        }
        self.recorded.len() > before
    }

    /// Whether the recorded files on disk differ from those last seen.
    pub fn differs_from_disk(&self) -> bool {
        HistoryScope::new(&self.root).recorded != self.recorded
    }

    fn path_changed(&mut self, relative: &str, kind: EventKind, path: &Path) -> bool {
        if relative.is_empty() {
            return false;
        }
        match path.symlink_metadata() {
            Ok(found) if found.is_dir() => {
                self.folders.insert(relative.to_string());
                // A folder can arrive holding files, and say nothing else about them.
                let arrival = matches!(
                    kind,
                    EventKind::Any | EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_))
                );
                if !arrival || !is_entered(relative) {
                    return false;
                }
                self.arrived.insert(relative.to_string());
                let held = self.forget(relative);
                let holds = self.learn(relative);
                held || holds
            }
            Ok(found) if is_recorded(relative) => {
                self.folders.remove(relative);
                self.recorded.insert(relative.to_string(), stamp(&found));
                true
            }
            // Gone, or not a file a checkpoint records. A folder takes its files with it.
            found => {
                // The event may say what has gone, where this never saw it.
                match kind {
                    EventKind::Create(CreateKind::Folder)
                    | EventKind::Remove(RemoveKind::Folder) => {
                        self.folders.insert(relative.to_string());
                    }
                    EventKind::Create(CreateKind::File) | EventKind::Remove(RemoveKind::File) => {
                        self.folders.remove(relative);
                    }
                    _ => {}
                }
                // A folder's name can look like a document's; only what it held counts.
                let held = self.forget(relative);
                held || (found.is_err()
                    && !self.folders.contains(relative)
                    && is_recorded(relative))
            }
        }
    }

    /// Notes the recorded files under `folder`, and says whether there are any.
    fn learn(&mut self, folder: &str) -> bool {
        let Ok(entries) = std::fs::read_dir(self.root.join(folder)) else {
            return false;
        };
        let mut found = false;
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let relative = if folder.is_empty() {
                name
            } else {
                format!("{folder}/{name}")
            };
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                self.folders.insert(relative.clone());
                found |= is_entered(&relative) && self.learn(&relative);
            } else if is_recorded(&relative) {
                if let Ok(metadata) = entry.metadata() {
                    self.recorded.insert(relative, stamp(&metadata));
                    found = true;
                }
            }
        }
        found
    }

    /// Drops `relative` and all that was under it, and says whether anything was there.
    fn forget(&mut self, relative: &str) -> bool {
        let under = format!("{relative}/");
        let gone: Vec<String> = self
            .recorded
            .range(under.clone()..)
            .map(|(name, _)| name)
            .take_while(|name| name.starts_with(&under))
            .cloned()
            .collect();
        for name in &gone {
            self.recorded.remove(name);
        }
        let named = self.recorded.remove(relative).is_some();
        named || !gone.is_empty()
    }
}

/// What a write to a file changes.
type Stamp = (Option<SystemTime>, u64);

fn stamp(metadata: &std::fs::Metadata) -> Stamp {
    (metadata.modified().ok(), metadata.len())
}

/// Whether a folder can hold anything a checkpoint records.
fn is_entered(relative: &str) -> bool {
    let first = relative.split('/').next().unwrap_or_default();
    // The project tree hides `.emend/`, which a checkpoint records.
    first.eq_ignore_ascii_case(".emend")
        || relative
            .split('/')
            .all(|name| is_user_visible(name, EntryKind::Directory))
}

/// Whether a checkpoint records a file of this name.
fn is_recorded(relative: &str) -> bool {
    // An atomic write's temporary file; the rename onto its target is the change.
    if relative.to_ascii_lowercase().ends_with(".tmp") {
        return false;
    }
    let (first, rest) = relative.split_once('/').unwrap_or((relative, ""));
    if first.eq_ignore_ascii_case(".emend") {
        // TD-12: the tab session is machine-local. The rest is what no checkpoint records.
        !rest.is_empty()
            && is_portable_sidecar(rest)
            && !rest.eq_ignore_ascii_case("tab-session.json")
            && !rest.eq_ignore_ascii_case("conversations")
    } else {
        is_project_path_enumerable(relative) && is_supported_document_path(Path::new(relative))
    }
}

/// Reports the watcher's events to a project's automatic history.
pub(crate) struct HistoryReporter {
    /// Shared with the close's probe.
    scope: Arc<Mutex<HistoryScope>>,
    history: HistoryHandle,
    look_at: Option<Instant>,
}

impl HistoryReporter {
    pub(crate) fn new(root: &Path, history: HistoryHandle) -> HistoryReporter {
        let scope = Arc::new(Mutex::new(HistoryScope::new(root)));
        let probed = Arc::clone(&scope);
        history.probe_at_close(Box::new(move || lock(&probed).differs_from_disk()));
        HistoryReporter {
            scope,
            history,
            look_at: None,
        }
    }

    pub(crate) fn observe(&mut self, event: &notify::Event) {
        // Reported under the scope's lock, so that the close's probe never finds a write seen here
        // but not yet counted.
        let mut scope = lock(&self.scope);
        if scope.is_change(event) {
            self.history.changed();
        }
        if self.look_at.is_none() && scope.awaits_second_look() {
            self.look_at = Some(Instant::now() + SECOND_LOOK);
        }
    }

    /// How long until [`look_if_due`](Self::look_if_due) has something to do.
    pub(crate) fn next_look(&self) -> Option<Duration> {
        self.look_at
            .map(|at| at.saturating_duration_since(Instant::now()))
    }

    pub(crate) fn look_if_due(&mut self) {
        if self.next_look() == Some(Duration::ZERO) {
            self.look();
        }
    }

    fn look(&mut self) {
        self.look_at = None;
        let mut scope = lock(&self.scope);
        if scope.look_again() {
            self.history.changed();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use notify::event::{DataChange, RenameMode};

    use super::*;

    const WRITE: EventKind = EventKind::Modify(ModifyKind::Data(DataChange::Any));
    const RENAMED: EventKind = EventKind::Modify(ModifyKind::Name(RenameMode::Any));
    const ARRIVED: EventKind = EventKind::Create(CreateKind::Folder);

    fn write(root: &Path, relative: &str) {
        fs::create_dir_all(root.join(relative).parent().unwrap()).unwrap();
        fs::write(root.join(relative), "x").unwrap();
    }

    fn is_change(scope: &mut HistoryScope, relative: &str, kind: EventKind) -> bool {
        let path = scope.root.join(relative);
        scope.is_change(&notify::Event::new(kind).add_path(path))
    }

    #[test]
    fn only_a_change_to_something_a_checkpoint_records_starts_the_wait() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        for file in [
            "a.md",
            "build.bin",
            ".git/index",
            ".emend/docs.json",
            ".emend/tab-session.json",
            ".emend/conversations/one/me.jsonl",
            ".emend/.tmpAbC.tmp",
        ] {
            write(root, file);
        }
        let mut scope = HistoryScope::new(root);

        assert!(is_change(&mut scope, "a.md", WRITE));
        assert!(is_change(&mut scope, ".emend/docs.json", WRITE));
        for out_of_scope in [
            "build.bin",
            ".git/index",
            ".emend/tab-session.json",
            ".emend/conversations/one/me.jsonl",
            ".emend/conversations",
            ".emend/.tmpAbC.tmp",
        ] {
            let created = EventKind::Create(CreateKind::Any);
            assert!(
                !is_change(&mut scope, out_of_scope, created),
                "{out_of_scope}"
            );
        }
    }

    #[test]
    fn renaming_or_deleting_an_unsupported_file_is_not_a_change() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "old.bin");
        let mut scope = HistoryScope::new(root);
        fs::rename(root.join("old.bin"), root.join("new.bin")).unwrap();

        for mode in [RenameMode::From, RenameMode::To, RenameMode::Any] {
            let kind = EventKind::Modify(ModifyKind::Name(mode));
            assert!(!is_change(&mut scope, "old.bin", kind), "{mode:?}");
            assert!(!is_change(&mut scope, "new.bin", kind), "{mode:?}");
        }
        let both = EventKind::Modify(ModifyKind::Name(RenameMode::Both));
        let event = notify::Event::new(both)
            .add_path(root.join("old.bin"))
            .add_path(root.join("new.bin"));
        assert!(!scope.is_change(&event));
        // Windows does not say whether what was removed was a file or a folder.
        for kind in [RemoveKind::File, RemoveKind::Any] {
            assert!(!is_change(&mut scope, "gone.bin", EventKind::Remove(kind)));
        }
    }

    #[test]
    fn a_deletion_and_a_folder_that_arrives_or_leaves_with_documents_are_changes() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "notes/deep/a.md");
        write(root, "v1.2/b.md");
        write(root, ".emend/comments/one/c.json");
        write(root, "images/d.png");
        let mut scope = HistoryScope::new(root);
        let removed = EventKind::Remove(RemoveKind::Folder);

        let gone = EventKind::Remove(RemoveKind::File);
        assert!(is_change(&mut scope, "gone.md", gone));

        // Moved within the project: both names count, the old one only by what it held.
        fs::rename(root.join("notes"), root.join("kept")).unwrap();
        assert!(is_change(&mut scope, "notes", RENAMED));
        assert!(is_change(&mut scope, "kept", RENAMED));
        assert!(!is_change(&mut scope, "kept", WRITE));
        assert!(!is_change(&mut scope, "notes", RENAMED));

        fs::remove_dir_all(root.join("v1.2")).unwrap();
        assert!(is_change(&mut scope, "v1.2", removed));

        fs::remove_dir_all(root.join(".emend")).unwrap();
        assert!(is_change(&mut scope, ".emend", removed));

        fs::rename(root.join("images"), root.join("pictures")).unwrap();
        assert!(!is_change(&mut scope, "images", RENAMED));
        assert!(!is_change(&mut scope, "pictures", RENAMED));

        write(root, "arrived/e.md");
        assert!(is_change(&mut scope, "arrived", ARRIVED));

        // A folder's name does not make the documents in it temporary files.
        write(root, "notes.tmp/f.md");
        assert!(is_change(&mut scope, "notes.tmp", ARRIVED));
        fs::rename(root.join("notes.tmp"), root.join("kept.TMP")).unwrap();
        assert!(is_change(&mut scope, "notes.tmp", RENAMED));
        assert!(is_change(&mut scope, "kept.TMP", RENAMED));
        fs::remove_dir_all(root.join("kept.TMP")).unwrap();
        assert!(is_change(&mut scope, "kept.TMP", removed));
    }

    #[test]
    fn a_folder_holding_nothing_recorded_is_no_change_whatever_its_name() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        write(root, "build.md/out.bin");
        for folder in ["old.md", "outer/inner.md", ".emend/comments/one"] {
            fs::create_dir_all(root.join(folder)).unwrap();
        }
        let mut scope = HistoryScope::new(root);
        let removed = EventKind::Remove(RemoveKind::Any);

        // There when the project opened. inotify reports the old path again with the new one.
        fs::rename(root.join("old.md"), root.join("new.md")).unwrap();
        assert!(!is_change(&mut scope, "old.md", RENAMED));
        assert!(!is_change(&mut scope, "new.md", RENAMED));
        assert!(!is_change(&mut scope, "old.md", RENAMED));
        for folder in ["build.md", "outer", ".emend/comments/one"] {
            fs::remove_dir_all(root.join(folder)).unwrap();
            assert!(!is_change(&mut scope, folder, removed), "{folder}");
        }
        assert!(!is_change(&mut scope, "outer/inner.md", removed));

        // Arrived later, and seen while it was there.
        fs::create_dir(root.join("later.md")).unwrap();
        assert!(!is_change(&mut scope, "later.md", ARRIVED));
        fs::remove_dir(root.join("later.md")).unwrap();
        assert!(!is_change(&mut scope, "later.md", removed));

        // Gone before its events were read: they say it was a folder.
        assert!(!is_change(&mut scope, "brief.md", ARRIVED));
        assert!(!is_change(&mut scope, "brief.md", RENAMED));
        let removed_folder = EventKind::Remove(RemoveKind::Folder);
        assert!(!is_change(&mut scope, "unseen.md", removed_folder));

        // A file that takes a folder's name is a file again.
        write(root, "old.md");
        assert!(is_change(&mut scope, "old.md", WRITE));
        fs::remove_file(root.join("old.md")).unwrap();
        assert!(is_change(&mut scope, "old.md", removed));
        let removed_file = EventKind::Remove(RemoveKind::File);
        assert!(is_change(&mut scope, "later.md", removed_file));
    }

    /// inotify watches a new folder only after reporting it, so a file written in between says
    /// nothing.
    #[test]
    fn a_second_look_finds_a_document_written_into_a_new_folder_without_an_event() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let mut scope = HistoryScope::new(root);
        fs::create_dir(root.join("notes")).unwrap();
        assert!(!is_change(&mut scope, "notes", ARRIVED));
        assert!(scope.awaits_second_look());

        write(root, "notes/a.md");

        assert!(scope.look_again());
        assert!(!scope.awaits_second_look());
    }

    /// Closes a project whose watcher reports nothing, after `edit`, and counts the commits.
    fn commits_at_close(edit: impl FnOnce(&Path)) -> usize {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        let mut options = git2::RepositoryInitOptions::new();
        options.initial_head("main");
        let repo = git2::Repository::init_opts(root, &options).unwrap();
        let author = git2::Signature::now("Author", "author@example.invalid").unwrap();
        let tree = repo
            .find_tree(repo.index().unwrap().write_tree().unwrap())
            .unwrap();
        repo.commit(Some("HEAD"), &author, &author, "first", &tree, &[])
            .unwrap();
        write(root, "before.md");
        let history = AutomaticHistory::start(root, Arc::new(MonotonicClock::default()));
        let _watcher = HistoryReporter::new(root, history.handle());

        edit(root);
        history.handle().close();

        let mut walk = repo.revwalk().unwrap();
        walk.push_head().unwrap();
        walk.count()
    }

    #[test]
    fn a_close_commits_a_write_the_watcher_has_not_reported() {
        assert_eq!(commits_at_close(|root| write(root, "late.md")), 2);
        let rewrite = |root: &Path| fs::write(root.join("before.md"), "longer").unwrap();
        assert_eq!(commits_at_close(rewrite), 2);
        // With nothing written since the project opened, nothing is pending.
        assert_eq!(commits_at_close(|_| {}), 1);
        assert_eq!(commits_at_close(|root| write(root, "build.bin")), 1);
    }
}
