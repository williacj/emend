// ABOUTME: J7's quiet run through the real run queue: a real child process sends output on request,
// ABOUTME: a real permission broker holds requests, and the five minutes run on an injected clock.

use std::io::{self, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emend_lib::agent::permission::{PermissionBroker, PermissionDecision};
use emend_lib::agent::project::{OpenProject, OpenProjectRunObserver, ProjectObservers};
use emend_lib::agent::run_queue::{
    ActivityEmitter, RunObserver, RunPhase, RunQueue, RunRequest, RunStatus, StopOutcome,
};
use emend_lib::agent::session::{AgentSession, SessionError};
use serde_json::{json, Value};

/// A file the test writes to make the fixture child send something; the child removes it.
const SEND: &str = "send";
const FINISH: &str = "finish";

/// A real provider-shaped child that sends only what the test asks for, on the pipe it asks for.
#[test]
#[ignore = "subprocess fixture for the quiet-run tests"]
fn provider_that_sends_on_request_fixture() {
    // Follows the test harness's own banner, so reading this means the banner has been read too.
    println!("\n{{\"type\":\"system\",\"subtype\":\"ready\"}}");
    io::stdout().flush().unwrap();
    loop {
        if let Ok(kind) = std::fs::read_to_string(SEND) {
            match kind.as_str() {
                "telemetry" => println!("\n{{\"type\":\"system\",\"subtype\":\"status\"}}"),
                "garbage" => println!("\nnot json"),
                "stderr" => eprintln!("a warning"),
                other => panic!("unknown output {other}"),
            }
            io::stdout().flush().unwrap();
            std::fs::remove_file(SEND).unwrap();
        }
        if Path::new(FINISH).exists() {
            println!(
                "\n{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,\"result\":\"ok\"}}"
            );
            io::stdout().flush().unwrap();
            std::process::exit(0);
        }
        std::thread::yield_now();
    }
}

fn spawn_fixture(request: &RunRequest) -> Result<AgentSession, SessionError> {
    AgentSession::spawn(
        std::env::current_exe().unwrap().to_str().unwrap(),
        &[
            "--ignored",
            "--exact",
            "provider_that_sends_on_request_fixture",
            "--nocapture",
        ]
        .map(String::from),
        &request.project_root,
    )
}

#[derive(Clone)]
struct Clock {
    base: Instant,
    seconds: Arc<AtomicU64>,
}

impl Clock {
    fn advance(&self, seconds: u64) {
        self.seconds.fetch_add(seconds, Ordering::SeqCst);
    }
}

#[derive(Default)]
struct Pushes(Mutex<Vec<RunStatus>>);

impl ActivityEmitter for Pushes {
    fn emit(&self, status: &RunStatus) {
        self.0.lock().unwrap().push(status.clone());
    }
}

impl Pushes {
    fn take_quiet(&self) -> Vec<Option<u64>> {
        std::mem::take(&mut *self.0.lock().unwrap())
            .iter()
            .map(|status| status.quiet_minutes)
            .collect()
    }
}

/// The production observer over a real open project, counting the events it was shown.
struct Counting {
    inner: OpenProjectRunObserver,
    seen: Arc<AtomicUsize>,
}

impl RunObserver for Counting {
    fn begin_run(&self, run_id: &str, request: &RunRequest) {
        self.inner.begin_run(run_id, request);
    }
    fn watch_permission(&self, run_id: &str, waiting: Box<dyn Fn(bool, u64) + Send>) {
        self.inner.watch_permission(run_id, waiting);
    }
    fn stop_requested(&self, run_id: &str) {
        self.inner.stop_requested(run_id);
    }
    fn observe(&self, run_id: &str, event: &Value) {
        self.inner.observe(run_id, event);
        self.seen.fetch_add(1, Ordering::SeqCst);
    }
    fn end_run(&self, run_id: &str) {
        self.inner.end_run(run_id);
    }
}

struct Harness {
    queue: RunQueue,
    clock: Clock,
    pushes: Arc<Pushes>,
    seen: Arc<AtomicUsize>,
    permissions: Arc<PermissionBroker>,
    project: tempfile::TempDir,
}

impl Harness {
    fn new() -> Harness {
        let project = tempfile::TempDir::new().unwrap();
        let open = OpenProject::open(project.path(), ProjectObservers::default()).unwrap();
        let permissions = open.permissions();
        let session = Arc::new(Mutex::new(Some(open)));
        let clock = Clock {
            base: Instant::now(),
            seconds: Arc::default(),
        };
        let now = clock.clone();
        let pushes = Arc::new(Pushes::default());
        let seen = Arc::new(AtomicUsize::new(0));
        let queue = RunQueue::with_observers(
            spawn_fixture as fn(&RunRequest) -> _,
            pushes.clone(),
            Arc::new(Counting {
                inner: OpenProjectRunObserver::new(session),
                seen: seen.clone(),
            }),
        )
        .with_clock(Arc::new(move || {
            now.base + Duration::from_secs(now.seconds.load(Ordering::SeqCst))
        }));
        Harness {
            queue,
            clock,
            pushes,
            seen,
            permissions,
            project,
        }
    }

    /// Starts a run and waits until its child is up, so that nothing it sends unasked can land
    /// after the test moves the clock.
    fn start(&self) -> String {
        let seen = self.seen.load(Ordering::SeqCst);
        let id = self.queue_run();
        wait_until("the provider is ready", || {
            self.seen.load(Ordering::SeqCst) > seen
        });
        id
    }

    fn queue_run(&self) -> String {
        self.queue.start(RunRequest {
            project_root: self.project.path().to_path_buf(),
            prompt: String::new(),
            operation_targets: Vec::new(),
        })
    }

    fn quiet(&self) -> Option<u64> {
        self.queue.state().active.unwrap().quiet_minutes
    }

    fn send(&self, kind: &str) {
        let staged = self.project.path().join("send.staged");
        std::fs::write(&staged, kind).unwrap();
        std::fs::rename(staged, self.project.path().join(SEND)).unwrap();
    }

    /// Asks for permission on its own thread, which waits for the decision as a provider does.
    fn ask(&self, run_id: &str, command: &str) -> std::thread::JoinHandle<()> {
        let waiting = self.permissions.state().requests.len();
        let (permissions, run_id) = (self.permissions.clone(), run_id.to_string());
        let arguments = json!({"action": "Bash", "detail": command, "why": "to check"});
        let asking = std::thread::spawn(move || {
            permissions
                .request_canonical(Some(&run_id), None, &arguments)
                .unwrap();
        });
        wait_until("the permission request is waiting", || {
            self.permissions.state().requests.len() > waiting
        });
        asking
    }

    fn answer(&self, run_id: &str) {
        let request = self.permissions.state().requests[0].id.clone();
        self.permissions
            .decide(run_id, &request, PermissionDecision::AllowOnce)
            .unwrap();
    }

    fn finish(&self) {
        std::fs::write(self.project.path().join(FINISH), "").unwrap();
        wait_until("the run ends", || {
            self.queue.state().active.unwrap().phase != RunPhase::Running
        });
    }
}

fn wait_until(what: &str, condition: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting until {what}");
        std::thread::yield_now();
    }
}

#[test]
fn a_run_is_quiet_at_five_minutes_without_output_and_not_before() {
    let run = Harness::new();
    run.start();
    assert_eq!(run.quiet(), None);
    run.clock.advance(299);
    assert_eq!(run.quiet(), None);
    run.clock.advance(1);
    assert_eq!(run.quiet(), Some(5));
    run.clock.advance(59);
    assert_eq!(run.quiet(), Some(5));
    run.clock.advance(1);
    assert_eq!(run.quiet(), Some(6));
    run.finish();
    assert_eq!(run.quiet(), None, "an ended run is not quiet");
}

#[test]
fn output_the_card_does_not_show_still_restarts_the_five_minutes() {
    let run = Harness::new();
    run.start();
    run.clock.advance(240);
    let seen = run.seen.load(Ordering::SeqCst);
    run.send("telemetry");
    wait_until("the telemetry event is read", || {
        run.seen.load(Ordering::SeqCst) > seen
    });
    assert!(run.queue.state().active.unwrap().activity.is_empty());
    run.clock.advance(299);
    assert_eq!(run.quiet(), None);
    run.clock.advance(1);
    assert_eq!(run.quiet(), Some(5));

    for kind in ["telemetry", "garbage", "stderr"] {
        run.send(kind);
        wait_until("the output ends the quiet", || run.quiet().is_none());
        run.clock.advance(300);
        assert_eq!(run.quiet(), Some(5), "after {kind}");
    }
    run.finish();
}

#[test]
fn a_quiet_run_is_never_ended_by_emend() {
    let run = Harness::new();
    let id = run.start();
    run.clock.advance(24 * 60 * 60);
    run.queue.push_quiet_change();
    let status = run.queue.state().active.unwrap();
    assert_eq!(status.phase, RunPhase::Running);
    assert_eq!(status.quiet_minutes, Some(24 * 60));
    // The child is still there to answer.
    run.send("telemetry");
    wait_until("the output ends the quiet", || run.quiet().is_none());
    assert_eq!(run.queue.stop(&id), StopOutcome::Stopped);
    wait_until("the run stops", || {
        run.queue.state().active.unwrap().phase != RunPhase::Running
    });
}

#[test]
fn a_run_waiting_for_permission_or_queued_is_not_quiet() {
    let run = Harness::new();
    let id = run.start();
    let queued = run.queue_run();
    run.clock.advance(300);
    run.queue.push_quiet_change();
    assert_eq!(run.pushes.take_quiet().last(), Some(&Some(5)));
    let state = run.queue.state();
    assert_eq!(state.queued[0].id, queued);
    assert_eq!(state.active.unwrap().id, id);

    let asking = run.ask(&id, "ls");
    assert_eq!(run.quiet(), None);
    run.queue.push_quiet_change();
    assert_eq!(run.pushes.take_quiet(), vec![None]);
    run.clock.advance(3_600);
    assert_eq!(run.quiet(), None);
    run.answer(&id);
    asking.join().unwrap();

    // The queued run's five minutes start when it does, not while it waits its turn.
    run.queue.stop(&id);
    wait_until("the queued run starts", || {
        run.queue
            .state()
            .active
            .is_some_and(|active| active.id == queued)
    });
    assert_eq!(run.quiet(), None);
    run.queue.stop(&queued);
}

#[test]
fn the_five_minutes_restart_when_the_last_permission_request_is_answered() {
    let run = Harness::new();
    let id = run.start();
    run.clock.advance(300);
    // A push read now may arrive after the answers; its revision says it is out of date.
    let before = run.queue.state().active.unwrap();
    assert_eq!(before.quiet_minutes, Some(5));
    let first = run.ask(&id, "ls");
    let second = run.ask(&id, "pwd");
    run.clock.advance(600);
    run.answer(&id);
    first.join().unwrap();
    assert_eq!(run.quiet(), None, "a request still waits");
    run.clock.advance(600);
    run.answer(&id);
    second.join().unwrap();
    assert_eq!(run.quiet(), None);
    let answered = run.permissions.state().revision;
    assert!(before.quiet_permission_revision.unwrap() < answered);
    run.clock.advance(299);
    assert_eq!(run.quiet(), None);
    run.clock.advance(1);
    let after = run.queue.state().active.unwrap();
    assert_eq!(after.quiet_minutes, Some(5));
    assert_eq!(after.quiet_permission_revision, Some(answered));
    run.finish();
}

#[test]
fn the_quiet_line_is_pushed_only_when_it_appears_counts_or_goes() {
    let run = Harness::new();
    run.start();
    run.pushes.take_quiet();
    let tick = |seconds| {
        run.clock.advance(seconds);
        run.queue.push_quiet_change();
        run.pushes.take_quiet()
    };
    assert_eq!(tick(299), vec![]);
    assert_eq!(tick(1), vec![Some(5)]);
    assert_eq!(tick(59), vec![]);
    assert_eq!(tick(1), vec![Some(6)]);
    run.send("telemetry");
    wait_until("the output ends the quiet", || run.quiet().is_none());
    assert_eq!(tick(0), vec![None]);
    assert_eq!(tick(0), vec![]);
    run.finish();
}

#[test]
fn a_watched_queue_pushes_the_quiet_line_on_its_own() {
    let run = Harness::new();
    run.start();
    run.queue.watch_for_quiet(Duration::from_millis(1));
    run.clock.advance(300);
    wait_until("the quiet line is pushed", || {
        run.pushes
            .0
            .lock()
            .unwrap()
            .iter()
            .any(|status| status.quiet_minutes == Some(5))
    });
    run.finish();
}
