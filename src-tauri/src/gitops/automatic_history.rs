// ABOUTME: TD-8's debounced worker: decides when an open project's automatic checkpoint is due, runs
// ABOUTME: it after restoring the tab-session ignore rule, and runs a pending one when it closes.

//! The rules are tech-design §3.2c, "When an automatic checkpoint runs". [`Schedule`] holds the
//! timing alone; [`AutomaticHistory`] owns the one thread that runs checkpoints for a project.

use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use notify::event::{EventKind, ModifyKind, RemoveKind};

use super::main_checkout::{
    is_portable_sidecar, Abandonment, Checkpoint, CommitIdentity, MainCheckout,
};
use crate::commands::document::is_supported_document_path;
use crate::commands::path_confine::canonical_relative;
use crate::project_files::is_project_path_enumerable;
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

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
    clock: Arc<dyn HistoryClock>,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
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
        let shared = Arc::new(Shared {
            state: Mutex::new(State::default()),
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
        thread::spawn(move || run(&worker, &root));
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

fn run(shared: &Shared, project_root: &Path) {
    let mut state = shared.lock();
    loop {
        let ticket = state.settle_requested;
        let closing = state.closing;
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
            let recorded = checkpoint(project_root, &abandonment);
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
fn checkpoint(project_root: &Path, abandonment: &Abandonment) -> bool {
    try_checkpoint(project_root, abandonment).unwrap_or_else(|error| {
        eprintln!("Emend could not save automatic history: {error}");
        false
    })
}

fn try_checkpoint(
    project_root: &Path,
    abandonment: &Abandonment,
) -> Result<bool, Box<dyn std::error::Error>> {
    let checkout = MainCheckout::new(project_root);
    // D12: a folder with no repository gets no file, the ignore rule included.
    if !checkout.is_versioned()? {
        return Ok(true);
    }
    tab_session::restore_ignore_rule(project_root)?;
    let identity = CommitIdentity::without_account();
    // Only for the local time and offset; `identity` signs the commit (FR-X-14).
    let when = git2::Signature::now(&identity.name, &identity.email)?.when();
    let outcome = checkout.checkpoint_abandonable(&identity, when, abandonment)?;
    Ok(!matches!(outcome, Checkpoint::Deferred(_)))
}

/// Whether a native filesystem event under `root` is a change to something a checkpoint records.
pub fn is_history_change(root: &Path, event: &notify::Event) -> bool {
    event.paths.iter().any(|path| {
        path.strip_prefix(root).is_ok_and(|relative| {
            let relative = canonical_relative(&relative.to_string_lossy());
            is_changed_path(&relative, event.kind, path)
        })
    })
}

fn is_changed_path(relative: &str, kind: EventKind, path: &Path) -> bool {
    // An atomic write's temporary file; the rename onto its target is the change.
    if relative.is_empty() || relative.to_ascii_lowercase().ends_with(".tmp") {
        return false;
    }
    let (first, rest) = relative.split_once('/').unwrap_or((relative, ""));
    let sidecar = first.eq_ignore_ascii_case(".emend").then_some(rest);
    let in_scope = match sidecar {
        // TD-12: the tab session is machine-local. The rest is what no checkpoint records.
        Some(rest) => {
            rest.is_empty()
                || (is_portable_sidecar(rest)
                    && !rest.eq_ignore_ascii_case("tab-session.json")
                    && !rest.eq_ignore_ascii_case("conversations"))
        }
        None => is_project_path_enumerable(relative),
    };
    if !in_scope {
        return false;
    }
    let renamed = matches!(kind, EventKind::Modify(ModifyKind::Name(_)));
    let found = path.symlink_metadata().ok();
    // A folder can arrive holding files, and say nothing else about them.
    if found.as_ref().is_some_and(|found| found.is_dir()) {
        return renamed || matches!(kind, EventKind::Any | EventKind::Create(_));
    }
    let is_recorded =
        sidecar.is_some_and(|rest| !rest.is_empty()) || is_supported_document_path(path);
    // A folder that has left takes its files with it.
    let may_have_been_folder = found.is_none()
        && (renamed
            || matches!(
                kind,
                EventKind::Remove(RemoveKind::Folder | RemoveKind::Any | RemoveKind::Other)
            ));
    is_recorded || may_have_been_folder
}

#[cfg(test)]
mod tests {
    use std::fs;

    use notify::event::{CreateKind, DataChange, RenameMode};

    use super::*;

    const WRITE: EventKind = EventKind::Modify(ModifyKind::Data(DataChange::Any));

    fn is_change(root: &Path, relative: &str, kind: EventKind) -> bool {
        is_history_change(
            root,
            &notify::Event::new(kind).add_path(root.join(relative)),
        )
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
            fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
            fs::write(root.join(file), "x").unwrap();
        }

        assert!(is_change(root, "a.md", WRITE));
        assert!(is_change(root, ".emend/docs.json", WRITE));
        for out_of_scope in [
            "build.bin",
            ".git/index",
            ".emend/tab-session.json",
            ".emend/conversations/one/me.jsonl",
            ".emend/conversations",
            ".emend/.tmpAbC.tmp",
        ] {
            let created = EventKind::Create(CreateKind::Any);
            assert!(!is_change(root, out_of_scope, created), "{out_of_scope}");
        }
    }

    #[test]
    fn a_deletion_and_a_folder_that_arrives_or_leaves_are_changes() {
        let project = tempfile::tempdir().unwrap();
        let root = project.path();
        fs::create_dir(root.join("notes")).unwrap();
        let removed_file = EventKind::Remove(RemoveKind::File);
        let created = EventKind::Create(CreateKind::Folder);
        let renamed = EventKind::Modify(ModifyKind::Name(RenameMode::From));
        let removed_folder = EventKind::Remove(RemoveKind::Folder);

        assert!(is_change(root, "gone.md", removed_file));
        assert!(!is_change(root, "gone.bin", removed_file));
        assert!(is_change(root, "notes", created));
        assert!(!is_change(root, "notes", WRITE));
        assert!(is_change(root, "moved-away", renamed));
        assert!(is_change(root, "deleted", removed_folder));
    }
}
