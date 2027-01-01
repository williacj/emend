// ABOUTME: Integration tests for how an "Address with AI" run that finishes normally leaves its
// ABOUTME: comment threads: no pending mark, no failed note, and addressable again (#300).

use std::collections::HashSet;
use std::path::Path;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use tempfile::TempDir;

use emend_lib::agent::failure::RunFailure;
use emend_lib::agent::project::{OpenProjectRunObserver, ProjectObservers};
use emend_lib::agent::run_queue::{
    NoopEmitter, RunObserver, RunPhase, RunQueue, RunRequest, StopOutcome,
};
use emend_lib::agent::session::{AgentSession, SessionError};
use emend_lib::commands::comments::{
    conclude_address_run, create_comment, load_comment_threads_on, reply_comment_for_run,
    start_address_run_on, start_address_run_on_watching, ReconciledDocs, ThreadWire,
};
use emend_lib::commands::project::{new_session, open_project_on};
use emend_lib::store::comments::RunConclusion;

mod common;
use common::{fake_agent_bin, fake_agent_scenario};

/// A run whose prompt holds this word never ends by itself; every other run finishes normally.
const BLOCKER: &str = "never-finish";

fn spawn(request: &RunRequest) -> Result<AgentSession, SessionError> {
    let scenario = if request.prompt.contains(BLOCKER) {
        "claude-never-terminates.json"
    } else {
        "claude-minimal-success.json"
    };
    AgentSession::spawn(
        fake_agent_bin().to_str().unwrap(),
        &[
            "--scenario".to_string(),
            fake_agent_scenario(scenario).display().to_string(),
        ],
        &request.project_root,
    )
}

struct Project {
    dir: TempDir,
    queue: Arc<RunQueue>,
}

impl Project {
    /// A project open over the real transition, with the queue wired as `lib.rs` wires it.
    fn open() -> Project {
        Project::open_observed(|observer| Arc::new(observer))
    }

    fn open_observed(
        observe: impl FnOnce(OpenProjectRunObserver) -> Arc<dyn RunObserver>,
    ) -> Project {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("doc.md"), "Hello world\n").unwrap();
        let session = new_session();
        let queue = RunQueue::with_observers(
            spawn as fn(&RunRequest) -> _,
            Arc::new(NoopEmitter),
            observe(OpenProjectRunObserver::new(Arc::clone(&session))),
        );
        open_project_on(
            &session,
            dir.path().display().to_string(),
            ProjectObservers::default(),
        )
        .expect("open the project");
        Project {
            dir,
            queue: Arc::new(queue),
        }
    }

    fn root(&self) -> String {
        self.dir.path().display().to_string()
    }

    fn comment(&self, body: &str) -> String {
        let threads = create_comment(
            self.root(),
            "doc.md".into(),
            "you".into(),
            body.into(),
            None,
            1,
        )
        .unwrap();
        threads
            .into_iter()
            .find(|thread| thread.body == body)
            .unwrap()
            .id
    }

    /// Admits an address run and returns its id.
    fn address(&self, thread_ids: &[&String], timestamp: i64) -> String {
        start_address_run_on(
            &self.queue,
            self.root(),
            "doc.md".into(),
            thread_ids.iter().map(|id| (*id).clone()).collect(),
            "you".into(),
            timestamp,
            "address the comment".into(),
            String::new(),
            thread_ids.len() > 1,
            None,
        )
        .expect("the threads are addressable")
        .run
        .expect("a run was admitted")
        .id
    }

    fn start_blocker(&self) -> String {
        self.queue.start(RunRequest {
            project_root: self.dir.path().to_path_buf(),
            prompt: BLOCKER.into(),
            operation_targets: Vec::new(),
        })
    }

    /// What this session's own reload of the document shows.
    fn threads(&self) -> Vec<ThreadWire> {
        load(
            self.dir.path(),
            &self.queue.state().known_run_ids(),
            &ReconciledDocs::default(),
        )
    }

    /// What a restarted app shows on first opening the document: its queue knows no run.
    fn threads_after_restart(&self) -> Vec<ThreadWire> {
        load(self.dir.path(), &HashSet::new(), &ReconciledDocs::default())
    }

    fn phase_of(&self, run_id: &str) -> RunPhase {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let finished = self.queue.state().finished;
            if let Some(status) = finished.into_iter().find(|status| status.id == run_id) {
                return status.phase;
            }
            assert!(Instant::now() < deadline, "run {run_id} never finished");
            std::thread::yield_now();
        }
    }

    fn assert_completed(&self, run_id: &str) {
        let phase = self.phase_of(run_id);
        assert!(
            matches!(phase, RunPhase::Completed { .. }),
            "expected a completed run, got {phase:?}"
        );
    }
}

fn load(root: &Path, known: &HashSet<String>, reconciled: &ReconciledDocs) -> Vec<ThreadWire> {
    load_comment_threads_on(
        &root.display().to_string(),
        "doc.md",
        known,
        reconciled,
        || i64::MAX / 2,
    )
    .unwrap()
}

fn assert_settled(threads: &[ThreadWire]) {
    for thread in threads {
        assert_eq!(thread.pending_run, None, "{}: still pending", thread.body);
        assert!(thread.pending_runs.is_empty(), "{}", thread.body);
        assert!(
            thread.concluded_run.is_none(),
            "{}: carries an exit note: {:?}",
            thread.body,
            thread.concluded_run
        );
    }
}

#[test]
fn a_completed_address_run_that_delivered_nothing_leaves_no_failed_note_after_a_restart() {
    let project = Project::open();
    let thread = project.comment("Tighten this.");

    let run = project.address(&[&thread], 2);
    project.assert_completed(&run);

    assert_settled(&project.threads_after_restart());
}

#[test]
fn a_thread_can_be_addressed_again_as_soon_as_its_run_has_completed() {
    let project = Project::open();
    let thread = project.comment("Tighten this.");
    let first = project.address(&[&thread], 2);
    project.assert_completed(&first);
    assert_settled(&project.threads());

    let second = project.address(&[&thread], 3);

    project.assert_completed(&second);
    assert_settled(&project.threads_after_restart());
}

#[test]
fn every_thread_of_a_completed_address_all_run_is_addressable_again_and_carries_no_failed_note() {
    let project = Project::open();
    let first = project.comment("Tighten this.");
    let second = project.comment("And this.");
    let run = project.address(&[&first, &second], 2);
    project.assert_completed(&run);
    assert_settled(&project.threads());
    assert_settled(&project.threads_after_restart());

    let again = project.address(&[&first, &second], 3);
    project.assert_completed(&again);

    assert_settled(&project.threads_after_restart());
}

#[test]
fn a_completed_run_after_an_ordinary_reply_keeps_the_reply_and_returns_the_thread_to_open() {
    let project = Project::open();
    let thread = project.comment("Tighten this.");
    let blocker = project.start_blocker();
    let run = project.address(&[&thread], 2);
    reply_comment_for_run(
        project.root(),
        "doc.md".into(),
        thread.clone(),
        "agent".into(),
        "Which sentence do you mean?".into(),
        false,
        false,
        3,
        run.clone(),
    )
    .unwrap();

    assert_eq!(project.queue.stop(&blocker), StopOutcome::Stopped);
    project.assert_completed(&run);

    let threads = project.threads_after_restart();
    assert_settled(&threads);
    assert_eq!(threads[0].replies.len(), 1);
    assert_eq!(threads[0].replies[0].body, "Which sentence do you mean?");
    assert!(!threads[0].replies[0].defense);
    assert!(!threads[0].resolved && !threads[0].reopened);
}

/// The stop note is the timeline's to write (`conclude_address_run`), so the backend must leave a
/// stopped run's mark for it.
#[test]
fn a_stopped_address_run_keeps_its_mark_and_then_carries_the_stopped_note() {
    let project = Project::open();
    let thread = project.comment(BLOCKER);
    let run = project.address(&[&thread], 2);

    assert_eq!(project.queue.stop(&run), StopOutcome::Stopped);
    assert!(matches!(project.phase_of(&run), RunPhase::Stopped { .. }));

    assert_eq!(
        project.threads()[0].pending_run.as_deref(),
        Some(run.as_str())
    );
    let after = conclude_address_run(
        project.root(),
        "doc.md".into(),
        thread,
        "you".into(),
        3,
        run,
        RunConclusion::Stopped,
    )
    .unwrap();
    assert_eq!(
        after[0].concluded_run.as_ref().map(|c| c.outcome),
        Some(RunConclusion::Stopped)
    );
}

/// The app died mid-run: nothing concluded the mark, and the next launch knows no such run.
#[test]
fn a_run_still_going_when_the_app_closed_shows_the_failed_note_after_a_restart() {
    let project = Project::open();
    let thread = project.comment(BLOCKER);
    let run = project.address(&[&thread], 2);

    let threads = project.threads_after_restart();

    assert_eq!(
        threads[0].concluded_run.as_ref().map(|c| c.outcome),
        Some(RunConclusion::Failed)
    );
    project.queue.stop(&run);
    project.phase_of(&run);
}

/// A real append failure at the completion write: the app's own log for the document cannot be
/// opened for writing, while the user's log still can.
#[test]
fn a_completion_that_cannot_be_recorded_reports_the_run_failed_and_its_threads_are_recoverable() {
    let project = Project::open();
    let first = project.comment("Tighten this.");
    let second = project.comment("And this.");
    let app_log = std::fs::read_dir(project.dir.path().join(".emend/comments"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path()
        .join("emend.jsonl");
    // Read-only: the document still folds, and the append is refused.
    std::fs::write(&app_log, "").unwrap();
    let writable = std::fs::metadata(&app_log).unwrap().permissions();
    let mut read_only = writable.clone();
    read_only.set_readonly(true);
    std::fs::set_permissions(&app_log, read_only).unwrap();

    let run = project.address(&[&first, &second], 2);

    let phase = project.phase_of(&run);
    let RunPhase::Failed { message } = phase else {
        panic!("expected a failed run, got {phase:?}");
    };
    assert!(
        message.starts_with("The run finished. Emend could not read or save"),
        "{message}"
    );

    // Recovery: the timeline concludes a failed run's threads, which frees them.
    std::fs::set_permissions(&app_log, writable).unwrap();
    for thread in [&first, &second] {
        conclude_address_run(
            project.root(),
            "doc.md".into(),
            thread.clone(),
            "you".into(),
            3,
            run.clone(),
            RunConclusion::Failed,
        )
        .unwrap();
    }
    let again = project.address(&[&first, &second], 4);
    project.assert_completed(&again);
    assert_settled(&project.threads_after_restart());
}

/// Where a test meets a run's completion: before the observer records it, or just after the
/// completion has taken the run from Stop.
#[derive(Clone, Copy, PartialEq)]
enum Pause {
    BeforeRecording,
    AfterClaim,
}

/// The production observer, reporting one of those two points and, after a claim, waiting there.
struct CompletionGate {
    inner: OpenProjectRunObserver,
    pause: Pause,
    reached: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl RunObserver for CompletionGate {
    fn begin_run(&self, run_id: &str, request: &RunRequest) {
        self.inner.begin_run(run_id, request);
    }
    fn observe(&self, run_id: &str, event: &serde_json::Value) {
        self.inner.observe(run_id, event);
    }
    fn end_run(&self, run_id: &str) {
        self.inner.end_run(run_id);
    }
    fn stop_requested(&self, run_id: &str) {
        self.inner.stop_requested(run_id);
    }
    fn run_completed(&self, run_id: &str, claim: &dyn Fn() -> bool) -> Result<(), RunFailure> {
        if self.pause == Pause::BeforeRecording {
            self.reached.send(()).unwrap();
        }
        self.inner.run_completed(run_id, &|| {
            let claimed = claim();
            if self.pause == Pause::AfterClaim {
                self.reached.send(()).unwrap();
                self.release.lock().unwrap().recv().unwrap();
            }
            claimed
        })
    }
}

/// A project whose completions report to the returned receiver, and wait for the sender.
fn open_gated(pause: Pause) -> (Project, mpsc::Receiver<()>, mpsc::Sender<()>) {
    let (reached_tx, reached_rx) = mpsc::channel();
    let (release_tx, release_rx) = mpsc::channel();
    let project = Project::open_observed(|observer| {
        Arc::new(CompletionGate {
            inner: observer,
            pause,
            reached: reached_tx,
            release: Mutex::new(release_rx),
        })
    });
    (project, reached_rx, release_tx)
}

const BOUND: Duration = Duration::from_secs(10);

/// One Address admission holds the comment write lane, another run's completion waits for it, and
/// the user presses Stop on that run. All three must settle.
#[test]
fn stop_and_another_address_admission_settle_while_a_completion_waits_to_be_recorded() {
    let (project, completing, _release) = open_gated(Pause::BeforeRecording);
    let first = project.comment("Tighten this.");
    let second = project.comment("And this.");
    let blocker = project.start_blocker();
    let run = project.address(&[&first], 2);
    let (lane_held_tx, lane_held) = mpsc::channel();
    let (leave_lane, leave_lane_rx) = mpsc::channel::<()>();
    let (admitted_tx, admitted) = mpsc::channel();
    let (stopped_tx, stopped) = mpsc::channel();
    let (queue, root) = (Arc::clone(&project.queue), project.root());
    std::thread::spawn(move || {
        let outcome = start_address_run_on_watching(
            &queue,
            root,
            "doc.md".into(),
            vec![second],
            "you".into(),
            3,
            "address the comment".into(),
            String::new(),
            false,
            None,
            |_, _| {
                lane_held_tx.send(()).unwrap();
                leave_lane_rx.recv().unwrap();
            },
        );
        admitted_tx
            .send(outcome.expect("the second thread is addressable").run)
            .unwrap();
    });
    lane_held.recv_timeout(BOUND).unwrap();
    assert_eq!(project.queue.stop(&blocker), StopOutcome::Stopped);
    completing.recv_timeout(BOUND).unwrap();

    let (queue, stopping) = (Arc::clone(&project.queue), run.clone());
    std::thread::spawn(move || stopped_tx.send(queue.stop(&stopping)).unwrap());
    let outcome = stopped.recv_timeout(BOUND);
    leave_lane.send(()).unwrap();

    assert_eq!(outcome, Ok(StopOutcome::Stopped));
    let next = admitted
        .recv_timeout(BOUND)
        .expect("the second Address admission deadlocked")
        .expect("a run was admitted");
    assert!(matches!(project.phase_of(&run), RunPhase::Stopped { .. }));
    project.assert_completed(&next.id);
    let threads = conclude_address_run(
        project.root(),
        "doc.md".into(),
        first.clone(),
        "you".into(),
        4,
        run,
        RunConclusion::Stopped,
    )
    .unwrap();
    let stopped_thread = threads.iter().find(|thread| thread.id == first).unwrap();
    assert_eq!(
        stopped_thread.concluded_run.as_ref().map(|c| c.outcome),
        Some(RunConclusion::Stopped)
    );
}

/// The lock order that keeps the three above apart: a completion does not hold the open project
/// while it holds the comment write lane.
#[test]
fn a_completion_is_recorded_without_holding_the_open_project() {
    let dir = TempDir::new().unwrap();
    let session = new_session();
    open_project_on(
        &session,
        dir.path().display().to_string(),
        ProjectObservers::default(),
    )
    .unwrap();
    let observer = OpenProjectRunObserver::new(Arc::clone(&session));
    let free = std::cell::Cell::new(None);

    observer
        .run_completed("run-1", &|| {
            free.set(Some(session.try_lock().is_ok()));
            true
        })
        .unwrap();

    assert_eq!(free.get(), Some(true));
}

#[test]
fn stop_no_longer_applies_once_a_completion_is_being_recorded() {
    let (project, claimed, release) = open_gated(Pause::AfterClaim);
    let thread = project.comment("Tighten this.");
    let run = project.address(&[&thread], 2);
    claimed.recv_timeout(BOUND).unwrap();

    let outcome = project.queue.stop(&run);
    release.send(()).unwrap();

    assert_eq!(outcome, StopOutcome::NotFound);
    project.assert_completed(&run);
    assert_settled(&project.threads_after_restart());
}
