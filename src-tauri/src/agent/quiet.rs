// ABOUTME: J7's quiet run: how long one run's provider has sent no output, on an injected clock.
// ABOUTME: Waiting for permission is not quiet; nothing here ever stops a run.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How long a run goes without output before it is quiet.
pub const QUIET_AFTER: Duration = Duration::from_secs(5 * 60);

/// Where a run queue reads the time for [`QuietWatch`].
pub type Now = Arc<dyn Fn() -> Instant + Send + Sync>;

struct Silence {
    since: Instant,
    waiting_for_permission: bool,
    permission_revision: u64,
    /// Counts the restarts of `since`, so a second quiet spell differs from the first.
    spell: u64,
    pushed: (u64, Option<u64>),
}

/// One run's silence. Its lock is a leaf: nothing is called while it is held but the clock.
pub struct QuietWatch {
    now: Now,
    silence: Mutex<Silence>,
}

impl QuietWatch {
    pub fn new(now: Now) -> QuietWatch {
        let since = now();
        QuietWatch {
            now,
            silence: Mutex::new(Silence {
                since,
                waiting_for_permission: false,
                permission_revision: 0,
                spell: 0,
                pushed: (0, None),
            }),
        }
    }

    fn lock(&self) -> MutexGuard<'_, Silence> {
        self.silence.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn restart(&self, silence: &mut Silence) {
        silence.since = (self.now)();
        silence.spell += 1;
    }

    /// The provider sent something for the run.
    pub fn heard(&self) {
        self.restart(&mut self.lock());
    }

    /// Whether the run now waits for the user's permission, as of the permission `revision`. The
    /// five minutes start again when the last waiting request is answered.
    pub fn waiting_for_permission(&self, waiting: bool, revision: u64) {
        let mut silence = self.lock();
        silence.permission_revision = revision;
        if silence.waiting_for_permission && !waiting {
            self.restart(&mut silence);
        }
        silence.waiting_for_permission = waiting;
    }

    fn minutes_of(&self, silence: &Silence) -> Option<u64> {
        let quiet = (self.now)().saturating_duration_since(silence.since);
        (!silence.waiting_for_permission && quiet >= QUIET_AFTER).then_some(quiet.as_secs() / 60)
    }

    /// Whole minutes without output, once the run is quiet, with the permission revision they were
    /// read at: a reader who has since seen a later one holds an out-of-date count.
    pub fn reading(&self) -> Option<(u64, u64)> {
        let silence = self.lock();
        self.minutes_of(&silence)
            .map(|minutes| (minutes, silence.permission_revision))
    }

    /// Whether the quiet line has appeared, gone or changed its count since the last time this
    /// answered `true`.
    pub fn take_change(&self) -> bool {
        let mut silence = self.lock();
        let (spell, minutes) = (silence.spell, self.minutes_of(&silence));
        let (pushed_spell, pushed_minutes) = silence.pushed;
        let changed = minutes != pushed_minutes || (minutes.is_some() && spell != pushed_spell);
        if changed {
            silence.pushed = (spell, minutes);
        }
        changed
    }
}
