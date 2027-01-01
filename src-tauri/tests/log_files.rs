// ABOUTME: Integration tests for the log files (TD-34) — what real runs and real call sites record,
// ABOUTME: and that no log file holds a token, a prompt, a path or a provider's error output.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emend_lib::agent::project::{OpenProjectRunObserver, ProjectObservers, SharedOpenProject};
use emend_lib::agent::run_queue::{NoopEmitter, RunPhase, RunQueue, RunRequest};
use emend_lib::agent::session::AgentSession;
use emend_lib::commands::diagnostics::{
    report_render_failure_logging, RenderFailureDiagnosticInput, RenderFailurePhase,
};
use emend_lib::commands::external_link::{open_external_link_logging, ALLOWED_ADDRESSES};
use emend_lib::commands::project::{new_session, open_project_on};
use emend_lib::instances::{route_startup_intent, InstanceRegistry, StartupIntent};
use emend_lib::store::log::AppLog;
use emend_lib::store::settings::{Settings, SettingsObserver, SettingsService};
use serde_json::{json, Value};
use tempfile::TempDir;

mod common;
use common::{fake_agent_bin, workdir};

const WAIT: Duration = Duration::from_secs(10);
const PROMPT: &str = "rewrite the confidential paragraph";

fn observers(log: &AppLog) -> ProjectObservers {
    ProjectObservers {
        log: log.clone(),
        ..Default::default()
    }
}

/// Every file under the log folder, with its text.
fn log_files(data: &Path) -> Vec<(PathBuf, String)> {
    let mut files = Vec::new();
    let mut folders = vec![data.join("logs")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(folder) else {
            continue;
        };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let text = std::fs::read_to_string(&path).unwrap();
                files.push((path, text));
            }
        }
    }
    files
}

fn records(data: &Path) -> Vec<Value> {
    log_files(data)
        .iter()
        .flat_map(|(_, text)| text.lines())
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn named(data: &Path, event: &str) -> Vec<Value> {
    records(data)
        .into_iter()
        .filter(|record| record["event"] == event)
        .collect()
}

/// A queue playing the fake agent over `args`, observed by the open project as the app's is.
fn queue(session: &SharedOpenProject, log: &AppLog, args: Vec<String>) -> RunQueue {
    let bin = fake_agent_bin().to_str().unwrap().to_string();
    RunQueue::with_observers(
        move |request: &RunRequest| AgentSession::spawn(&bin, &args, &request.project_root),
        Arc::new(NoopEmitter),
        Arc::new(OpenProjectRunObserver::new(Arc::clone(session)).logging(log.clone())),
    )
}

fn run(queue: &RunQueue, root: &Path) -> RunPhase {
    let id = queue.start(RunRequest {
        project_root: root.to_path_buf(),
        prompt: PROMPT.to_string(),
        operation_targets: Vec::new(),
    });
    let deadline = Instant::now() + WAIT;
    loop {
        let state = queue.state();
        if let Some(status) = state
            .finished
            .iter()
            .chain(state.active.iter())
            .find(|status| status.id == id && status.phase != RunPhase::Running)
        {
            return status.phase.clone();
        }
        assert!(Instant::now() < deadline, "run {id} never finished");
        std::thread::yield_now();
    }
}

/// A scenario that ends its turn on `result`.
fn scenario(dir: &Path, name: &str, result: Value) -> Vec<String> {
    let path = dir.join(format!("{name}.json"));
    std::fs::write(
        &path,
        json!({ "name": name, "description": name, "steps": [{ "emit": result }] }).to_string(),
    )
    .unwrap();
    vec!["--scenario".to_string(), path.to_str().unwrap().to_string()]
}

/// The end record is raised after the run's phase is published, so it is waited for.
fn run_ends(log: &AppLog, data: &Path, count: usize) -> Vec<Value> {
    let deadline = Instant::now() + WAIT;
    loop {
        log.flush(WAIT);
        let ends = named(data, "run.ended");
        if ends.len() >= count {
            return ends;
        }
        assert!(Instant::now() < deadline, "no run.ended record");
        std::thread::yield_now();
    }
}

#[test]
fn a_failed_run_is_recorded_and_no_log_file_holds_the_runs_token() {
    let data = TempDir::new().unwrap();
    let root = workdir("log-failed-run");
    let log = AppLog::open(data.path());
    let session = new_session();
    open_project_on(
        &session,
        root.to_str().unwrap().to_string(),
        observers(&log),
    )
    .unwrap();
    let token = session.lock().unwrap().as_ref().unwrap().mcp_server().token;

    // A scenario that does not exist: the provider names it, token and all, on its error output.
    let missing = root.join(&token).to_str().unwrap().to_string();
    let printed = run(
        &queue(&session, &log, vec!["--scenario".to_string(), missing]),
        &root,
    );
    assert!(matches!(printed, RunPhase::Failed { .. }), "{printed:?}");
    // A provider error Emend does not recognise, which the run's card quotes.
    let quoted = json!({
        "type": "result",
        "subtype": "success",
        "is_error": true,
        "result": format!("unrecognised failure {token}"),
    });
    let phase = run(
        &queue(&session, &log, scenario(&root, "quoted", quoted)),
        &root,
    );
    match phase {
        RunPhase::Failed { message } => assert!(message.contains(&token), "{message}"),
        other => panic!("expected a failed run, got {other:?}"),
    }

    let ends = run_ends(&log, data.path(), 2);
    for end in &ends {
        assert_eq!(end["level"], "error");
        assert_eq!(end["fields"]["outcome"], "failed");
        assert!(end["fields"]["failure"]["cause"].is_string(), "{end}");
    }
    assert!(
        ends.iter()
            .any(|end| end["fields"]["failure"]["provider_output"] == true),
        "{ends:?}"
    );
    let started: Vec<Value> = named(data.path(), "run.started")
        .into_iter()
        .map(|record| record["fields"]["run_id"].clone())
        .collect();
    for end in &ends {
        assert!(started.contains(&end["fields"]["run_id"]), "{end}");
    }

    let files = log_files(data.path());
    assert!(!files.is_empty());
    let root_name = root.file_name().unwrap().to_str().unwrap();
    for (path, text) in files {
        for part in token.as_bytes().windows(8) {
            let part = std::str::from_utf8(part).unwrap();
            assert!(!text.contains(part), "{path:?} holds part of the token");
        }
        for kept_out in [PROMPT, root_name, "unrecognised failure", "Bearer"] {
            assert!(!text.contains(kept_out), "{path:?} holds {kept_out:?}");
        }
    }
}

#[test]
fn a_completed_run_and_its_projects_opening_and_closing_are_recorded() {
    let data = TempDir::new().unwrap();
    let root = workdir("log-completed-run");
    let log = AppLog::open(data.path());
    let session = new_session();
    open_project_on(
        &session,
        root.to_str().unwrap().to_string(),
        observers(&log),
    )
    .unwrap();

    let done = json!({
        "type": "result",
        "subtype": "success",
        "is_error": false,
        "result": "a reply nobody may log",
    });
    let phase = run(&queue(&session, &log, scenario(&root, "done", done)), &root);
    assert!(!matches!(phase, RunPhase::Failed { .. }), "{phase:?}");

    let ends = run_ends(&log, data.path(), 1);
    assert_eq!(ends[0]["level"], "info");
    assert_eq!(ends[0]["fields"]["outcome"], "completed");
    assert_eq!(ends[0]["fields"]["failure"], Value::Null);
    drop(session.lock().unwrap().take());
    log.flush(WAIT);
    assert_eq!(named(data.path(), "project.opened").len(), 1);
    assert_eq!(named(data.path(), "project.closed").len(), 1);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains("a reply nobody may log"), "{path:?}");
    }
}

#[test]
fn a_log_folder_that_cannot_be_written_stops_neither_an_open_nor_a_run() {
    let data = TempDir::new().unwrap();
    // A file where the log folder belongs.
    std::fs::write(data.path().join("logs"), "").unwrap();
    let root = workdir("log-unwritable");
    let log = AppLog::open(data.path());
    let session = new_session();

    open_project_on(
        &session,
        root.to_str().unwrap().to_string(),
        observers(&log),
    )
    .unwrap();
    let done = json!({ "type": "result", "subtype": "success", "is_error": false, "result": "" });
    let phase = run(&queue(&session, &log, scenario(&root, "done", done)), &root);

    assert!(!matches!(phase, RunPhase::Failed { .. }), "{phase:?}");
    log.flush(WAIT);
    assert!(log_files(data.path()).is_empty());
}

#[test]
fn startup_failures_are_recorded_without_the_arguments_or_paths() {
    let data = TempDir::new().unwrap();
    let log = AppLog::open(data.path());
    let registry = InstanceRegistry::new(data.path());
    let session = new_session();

    for intent in [
        StartupIntent::Invalid {
            reason: "duplicate --project",
        },
        StartupIntent::DirectProject {
            root: data.path().join("folder-that-was-moved"),
        },
    ] {
        route_startup_intent(intent, &registry, &session, data.path(), observers(&log));
    }
    log.flush(WAIT);

    assert_eq!(
        named(data.path(), "startup.arguments_invalid")[0]["fields"],
        json!({ "reason": "duplicate --project" })
    );
    let failed = &named(data.path(), "project.open_failed")[0]["fields"];
    assert_eq!(failed["route"], "direct");
    assert_eq!(failed["stage"], "resolve");
    assert_eq!(failed["error"]["kind"], "not_found");
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains("folder-that-was-moved"), "{path:?}");
    }
}

struct Unheard;

impl SettingsObserver for Unheard {
    fn changed(&self, _settings: &Settings) {}
}

#[test]
fn backend_failures_that_were_printed_reach_the_app_log() {
    let data = TempDir::new().unwrap();
    let log = AppLog::open(data.path());
    let settings = data.path().join("settings.json");
    std::fs::write(&settings, "not settings").unwrap();

    let _service = SettingsService::degraded_logging(&settings, Arc::new(Unheard), log.clone());
    let _ = open_external_link_logging(ALLOWED_ADDRESSES[0], &log, |_| {
        Err(std::io::Error::other("no browser"))
    });
    let mut line = Vec::new();
    report_render_failure_logging(
        RenderFailureDiagnosticInput {
            phase: RenderFailurePhase::Remount,
        },
        &mut line,
        &log,
    )
    .unwrap();
    log.flush(WAIT);

    assert_eq!(named(data.path(), "settings.load_failed").len(), 1);
    assert_eq!(named(data.path(), "external_link.open_failed").len(), 1);
    // TD-28's line still goes to the error output, and the record holds the same three values.
    let printed: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(named(data.path(), "render.failed")[0]["fields"], printed);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains(ALLOWED_ADDRESSES[0]), "{path:?}");
    }
}
