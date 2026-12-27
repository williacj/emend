// ABOUTME: Production-edge integration coverage for the TD-17 watchdog's app tab/run feed.
// ABOUTME: Real spawned runs and terminal reconciliation convert correlated raw agent writes.

use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use emend_lib::agent::delivery::{DeliveryNotice, DeliveryObserver};
use emend_lib::agent::project::{OpenProjectRunObserver, ProjectObservers, SharedOpenProject};
use emend_lib::agent::run_queue::{NoopEmitter, RunObserver, RunPhase, RunQueue, RunRequest};
use emend_lib::agent::session::{AgentSession, SessionError};
use emend_lib::commands::changes::{parse_changes, DocRef};
use emend_lib::commands::document::{
    open_document_on, save_document_over_on, CommandError, DocumentPayload,
};
use emend_lib::commands::project::{new_session, open_project_on};
use emend_lib::commands::tabs::set_open_tabs_on;
use emend_lib::store::changes;
use emend_lib::store::service::SidecarStore;

mod common;
use common::{fake_agent_bin, fake_agent_scenario, mcp_call, workdir};

const PROTECTED_DOC: &str = "protected-notes.md";

fn spawn_scenario(request: &RunRequest) -> Result<AgentSession, SessionError> {
    AgentSession::spawn(
        fake_agent_bin().to_str().unwrap(),
        &["--scenario".to_string(), request.prompt.clone()],
        &request.project_root,
    )
}

fn wait_until(timeout: Duration, description: &str, predicate: impl Fn() -> bool) {
    let deadline = Instant::now() + timeout;
    while !predicate() {
        assert!(
            Instant::now() < deadline,
            "timed out waiting for {description}"
        );
        std::thread::yield_now();
    }
}

fn open_production_project(
    root: &Path,
) -> (emend_lib::agent::project::SharedOpenProject, RunQueue) {
    // The first call builds the binary and can wait on another cargo process's build lock, so it
    // is made here rather than by the spawner inside a test's timed wait.
    fake_agent_bin();
    let session = new_session();
    open_project_on(
        &session,
        root.display().to_string(),
        ProjectObservers::default(),
    )
    .expect("open the TD-17 project aggregate");
    let queue = RunQueue::with_observers(
        spawn_scenario as fn(&RunRequest) -> _,
        Arc::new(NoopEmitter),
        Arc::new(OpenProjectRunObserver::new(Arc::clone(&session))),
    );
    (session, queue)
}

#[test]
fn app_tab_and_run_state_feed_a_real_spawned_run_into_detect_and_convert() {
    let dir = workdir("watchdog-production-run-feed");
    let base = "# Notes\n\nThe original, human-authored notes.\n";
    std::fs::write(dir.join(PROTECTED_DOC), base).unwrap();
    let (session, queue) = open_production_project(&dir);

    set_open_tabs_on(
        &session,
        dir.display().to_string(),
        vec![PROTECTED_DOC.to_string()],
    )
    .expect("feed the live app tab set");

    let run_id = queue.start(RunRequest {
        project_root: dir.clone(),
        prompt: fake_agent_scenario("claude-raw-write-protected.json")
            .display()
            .to_string(),
        operation_targets: vec![PROTECTED_DOC.to_string()],
    });

    wait_until(
        Duration::from_secs(10),
        "the fake-agent run to finish",
        || {
            queue
                .state()
                .active
                .is_some_and(|run| run.id == run_id && !matches!(run.phase, RunPhase::Running))
        },
    );
    wait_until(
        Duration::from_secs(10),
        "the raw write to become tracked",
        || {
            std::fs::read_to_string(dir.join(PROTECTED_DOC)).is_ok_and(|text| {
                text.contains("{++") || text.contains("{--") || text.contains("{~~")
            })
        },
    );

    let converted = std::fs::read_to_string(dir.join(PROTECTED_DOC)).unwrap();
    assert!(
        converted.contains("# Notes"),
        "the original survives inside tracked markup"
    );
    assert!(
        textops::accept_all(&converted).contains("Rewritten by a misbehaving agent"),
        "accepting the tracked proposal reproduces the agent's intended write"
    );
    let store = SidecarStore::new(&dir);
    let doc_id = store.doc_id_for_path(PROTECTED_DOC).unwrap().unwrap();
    let changes = store.fold_changes(doc_id).unwrap();
    assert!(!changes.changes.is_empty());
    assert!(changes
        .changes
        .values()
        .all(|change| change.author == changes::AGENT_AUTHOR));
}

#[test]
fn the_open_projects_terminal_scan_converts_without_a_manual_on_write_call() {
    let dir = workdir("watchdog-production-fs-watch");
    let base = "# Notes\n\nOriginal.\n";
    std::fs::write(dir.join(PROTECTED_DOC), base).unwrap();
    let (session, _queue) = open_production_project(&dir);

    {
        let mut open = session.lock().unwrap();
        let project = open.as_mut().unwrap();
        project.watchdog_mut().open_tab(PROTECTED_DOC);
        project
            .watchdog_mut()
            .begin_run("run-native-watch", &[PROTECTED_DOC.to_string()]);
        project.watchdog_mut().observe(
            "run-native-watch",
            &serde_json::json!({
                "type": "assistant",
                "message": { "content": [{
                    "type": "tool_use",
                    "name": "Write",
                    "input": { "file_path": PROTECTED_DOC }
                }] }
            }),
        );
    }

    std::fs::write(
        dir.join(PROTECTED_DOC),
        "# Notes\n\nRewritten through a raw file write.\n",
    )
    .unwrap();
    OpenProjectRunObserver::new(Arc::clone(&session)).end_run("run-native-watch");

    wait_until(
        Duration::from_secs(10),
        "the terminal watchdog conversion",
        || {
            std::fs::read_to_string(dir.join(PROTECTED_DOC)).is_ok_and(|text| {
                text.contains("{++") || text.contains("{--") || text.contains("{~~")
            })
        },
    );
}

#[derive(Default)]
struct RecordedDeliveries(Mutex<Vec<DeliveryNotice>>);

impl DeliveryObserver for RecordedDeliveries {
    fn delivered(&self, notice: &DeliveryNotice) {
        self.0.lock().unwrap().push(notice.clone());
    }
}

#[test]
fn a_converted_raw_write_is_announced_once_as_a_delivery() {
    let dir = workdir("watchdog-production-delivery");
    std::fs::write(
        dir.join(PROTECTED_DOC),
        "# Notes\n\nThe original, human-authored notes.\n",
    )
    .unwrap();
    let deliveries = Arc::new(RecordedDeliveries::default());
    let session = new_session();
    fake_agent_bin();
    let observers = ProjectObservers {
        delivery: Some(deliveries.clone()),
        ..ProjectObservers::default()
    };
    open_project_on(&session, dir.display().to_string(), observers).unwrap();
    set_open_tabs_on(
        &session,
        dir.display().to_string(),
        vec![PROTECTED_DOC.to_string()],
    )
    .unwrap();
    let queue = RunQueue::with_observers(
        spawn_scenario as fn(&RunRequest) -> _,
        Arc::new(NoopEmitter),
        Arc::new(OpenProjectRunObserver::new(Arc::clone(&session))),
    );

    queue.start(RunRequest {
        project_root: dir.clone(),
        prompt: fake_agent_scenario("claude-raw-write-protected.json")
            .display()
            .to_string(),
        operation_targets: vec![PROTECTED_DOC.to_string()],
    });
    wait_until(Duration::from_secs(10), "the delivery notice", || {
        !deliveries.0.lock().unwrap().is_empty()
    });

    let notices = deliveries.0.lock().unwrap();
    assert_eq!(notices.len(), 1);
    let notice = &notices[0];
    let on_disk = std::fs::read_to_string(dir.join(PROTECTED_DOC)).unwrap();
    assert_eq!(notice.doc, PROTECTED_DOC);
    assert_eq!(notice.content, on_disk);
    let store = SidecarStore::new(&dir);
    let doc_id = store.doc_id_for_path(PROTECTED_DOC).unwrap().unwrap();
    let recorded = store.fold_changes(doc_id).unwrap().changes;
    let mut announced: Vec<&String> = notice.changes.iter().map(|c| &c.change_id).collect();
    announced.sort();
    assert_eq!(announced, recorded.keys().collect::<Vec<_>>());
    assert!(recorded
        .values()
        .all(|change| change.change_set.as_ref() == Some(&notice.change_set_id)));
    // The app joins the card to the text's own parse by these ids, so its controls decide them.
    let parsed = parse_changes(
        Some(DocRef {
            root: dir.display().to_string(),
            path: notice.doc.clone(),
        }),
        notice.content.clone(),
    )
    .unwrap();
    let mut joined: Vec<&String> = parsed.iter().map(|change| &change.id).collect();
    joined.sort();
    assert_eq!(joined, announced);
}

/// An open project with `base` in a tab and a run in flight, driven at the observer edge.
struct LiveRun {
    dir: std::path::PathBuf,
    session: SharedOpenProject,
    observer: OpenProjectRunObserver,
    deliveries: Arc<RecordedDeliveries>,
}

impl LiveRun {
    fn start(name: &str, base: &str) -> LiveRun {
        let dir = workdir(name);
        std::fs::write(dir.join(PROTECTED_DOC), base).unwrap();
        let deliveries = Arc::new(RecordedDeliveries::default());
        let session = new_session();
        let observers = ProjectObservers {
            delivery: Some(deliveries.clone()),
            ..ProjectObservers::default()
        };
        open_project_on(&session, dir.display().to_string(), observers).unwrap();
        set_open_tabs_on(
            &session,
            dir.display().to_string(),
            vec![PROTECTED_DOC.to_string()],
        )
        .unwrap();
        let observer = OpenProjectRunObserver::new(Arc::clone(&session));
        observer.begin_run(
            "run",
            &RunRequest {
                project_root: dir.clone(),
                prompt: "test".to_string(),
                operation_targets: vec![PROTECTED_DOC.to_string()],
            },
        );
        LiveRun {
            dir,
            session,
            observer,
            deliveries,
        }
    }

    fn announce_write(&self) {
        self.observer.observe(
            "run",
            &serde_json::json!({
                "type": "assistant",
                "message": { "content": [{
                    "type": "tool_use",
                    "name": "Write",
                    "input": { "file_path": PROTECTED_DOC }
                }] }
            }),
        );
    }

    fn write(&self, content: &str) {
        std::fs::write(self.dir.join(PROTECTED_DOC), content).unwrap();
    }

    fn on_disk(&self) -> String {
        std::fs::read_to_string(self.dir.join(PROTECTED_DOC)).unwrap()
    }

    fn read(&self) -> DocumentPayload {
        open_document_on(
            &self.session,
            self.dir.display().to_string(),
            PROTECTED_DOC.to_string(),
        )
        .unwrap()
    }

    fn save(&self, content: &str, base_revision: &str) -> Result<String, CommandError> {
        save_document_over_on(
            &self.session,
            self.dir.display().to_string(),
            PROTECTED_DOC.to_string(),
            content.to_string(),
            true,
            Some(base_revision.to_string()),
        )
    }
}

const BASE: &str = "# Notes\n\nOriginal.\n";
const RAW: &str = "# Notes\n\nRewritten.\n";
const TYPED: &str = "# Notes\n\nOriginal, and typed.\n";

#[test]
fn a_live_runs_direct_write_reads_as_pending_and_refuses_a_save_that_has_not_seen_it() {
    let run = LiveRun::start("watchdog-pending-write", BASE);
    let seen = run.read();
    assert!(!seen.agent_write_pending);

    run.announce_write();
    run.write(RAW);

    assert!(run.read().agent_write_pending);
    assert!(matches!(
        run.save(TYPED, &seen.revision),
        Err(CommandError::RevisionConflict(_))
    ));
    assert_eq!(run.on_disk(), RAW);

    run.observer.end_run("run");
    let converted = run.read();
    assert!(!converted.agent_write_pending);
    assert_eq!(textops::accept_all(&converted.content), RAW);
    let notices = run.deliveries.0.lock().unwrap();
    assert_eq!(notices.len(), 1);
    assert_eq!(notices[0].replaced.as_deref(), Some(RAW));
}

#[test]
fn a_save_based_on_the_direct_write_it_replaces_is_refused_after_the_conversion() {
    let run = LiveRun::start("watchdog-converted-stale-save", BASE);
    run.announce_write();
    run.write(RAW);
    let raw = run.read();

    run.observer.end_run("run");
    let converted = run.on_disk();

    assert!(matches!(
        run.save(TYPED, &raw.revision),
        Err(CommandError::RevisionConflict(_))
    ));
    assert_eq!(run.on_disk(), converted);
}

#[test]
fn a_save_that_has_seen_the_pending_write_may_replace_it() {
    let run = LiveRun::start("watchdog-pending-keep-mine", BASE);
    run.announce_write();
    run.write(RAW);
    let seen = run.read();

    run.save(TYPED, &seen.revision).unwrap();
    run.observer.end_run("run");

    assert_eq!(run.on_disk(), TYPED);
    assert!(run.deliveries.0.lock().unwrap().is_empty());
}

#[test]
fn a_write_the_run_never_announced_is_not_pending_and_is_not_delivered() {
    let run = LiveRun::start("watchdog-unannounced-write", BASE);
    run.write(RAW);

    assert!(!run.read().agent_write_pending);
    run.observer.end_run("run");

    assert_eq!(run.on_disk(), RAW);
    assert!(run.deliveries.0.lock().unwrap().is_empty());
}

#[test]
fn a_direct_write_that_tracked_changes_cannot_express_is_not_delivered() {
    let run = LiveRun::start("watchdog-unrepresentable-write", "A {++new++} line.\n");
    run.announce_write();
    run.write("A {++newer++} line.\n");

    run.observer.end_run("run");

    assert_eq!(run.on_disk(), "A {++newer++} line.\n");
    assert!(!run.read().agent_write_pending);
    assert!(run.deliveries.0.lock().unwrap().is_empty());
}

/// #297: `create_document` writes in Emend's own MCP server, so a Stop can kill the child before it
/// echoes the call's result. The server's record of the landed write must still reach the stopped
/// phase, and a refused call must record nothing. The stream here never mentions either call.
#[test]
fn stopping_a_run_after_its_create_document_landed_resolves_delivered_true() {
    for (path, expected) in [("draft.md", true), (PROTECTED_DOC, false)] {
        let dir = workdir(&format!("stop-after-mcp-create-{expected}"));
        std::fs::write(dir.join(PROTECTED_DOC), "already here\n").unwrap();
        let (session, queue) = open_production_project(&dir);
        let id = queue.start(RunRequest {
            project_root: dir.clone(),
            prompt: fake_agent_scenario("claude-never-terminates.json")
                .display()
                .to_string(),
            operation_targets: Vec::new(),
        });
        let server = session.lock().unwrap().as_ref().unwrap().mcp_server();

        mcp_call(
            server.addr,
            Some(&server.token),
            "create_document",
            serde_json::json!({ "path": path, "content": "text\n" }),
        );
        queue.stop(&id);
        wait_until(Duration::from_secs(10), "the stopped phase", || {
            queue
                .state()
                .active
                .is_some_and(|run| matches!(run.phase, RunPhase::Stopped { .. }))
        });

        assert_eq!(
            queue.state().active.unwrap().phase,
            RunPhase::Stopped {
                delivered: expected
            },
            "create_document({path})"
        );
    }
}
