// ABOUTME: Integration tests for the log files (TD-34) — what real runs and real call sites record,
// ABOUTME: and that no log file holds a token, a prompt, a path or a provider's error output.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use emend_lib::agent::project::{OpenProjectRunObserver, ProjectObservers, SharedOpenProject};
use emend_lib::agent::run_queue::{NoopEmitter, RunPhase, RunQueue, RunRequest};
use emend_lib::agent::session::AgentSession;
use emend_lib::commands::agent::claude_invocation;
use emend_lib::commands::diagnostics::{
    report_render_failure_logging, RenderFailureDiagnosticInput, RenderFailurePhase,
};
#[cfg(unix)]
use emend_lib::commands::document::save_document_keeping_records_on;
use emend_lib::commands::external_link::{
    open_external_link_logging, open_web_link_logging, ALLOWED_ADDRESSES,
};
use emend_lib::commands::project::{list_recent_projects_logging, new_session, open_project_on};
use emend_lib::instances::{route_startup_intent, InstanceRegistry, StartupIntent};
use emend_lib::store::log::AppLog;
use emend_lib::store::recent_projects;
#[cfg(unix)]
use emend_lib::store::service::SidecarStore;
use emend_lib::store::settings::{Settings, SettingsObserver, SettingsService};
use serde_json::{json, Value};
use tempfile::TempDir;
use textops::Document;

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

/// The `--mcp-config` value the production argv builder makes for the open project: its bound
/// server's address and bearer token.
fn bound_config(session: &SharedOpenProject, root: &Path) -> Value {
    let server = session.lock().unwrap().as_ref().unwrap().mcp_server();
    let request = RunRequest {
        project_root: root.to_path_buf(),
        prompt: PROMPT.to_string(),
        operation_targets: Vec::new(),
    };
    let (_binary, args, _cwd, _stdin) = claude_invocation(&request, server, None);
    let at = args.iter().position(|arg| arg == "--mcp-config").unwrap();
    serde_json::from_str(&args[at + 1]).unwrap()
}

/// `args` with the fake agent told to authenticate to the server `config` names.
fn authenticated(mut args: Vec<String>, config: &Value) -> Vec<String> {
    args.extend(["--mcp-config".to_string(), config.to_string()]);
    args
}

/// A scenario that ends its turn on `result`.
fn scenario(dir: &Path, name: &str, result: Value) -> Vec<String> {
    stepped(dir, name, json!([{ "emit": result }]))
}

fn stepped(dir: &Path, name: &str, steps: Value) -> Vec<String> {
    let path = dir.join(format!("{name}.json"));
    std::fs::write(
        &path,
        json!({ "name": name, "description": name, "steps": steps }).to_string(),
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
    let content = "# Draft\n";
    std::fs::write(root.join("draft.md"), content).unwrap();
    let log = AppLog::open(data.path());
    let session = new_session();
    open_project_on(
        &session,
        root.to_str().unwrap().to_string(),
        observers(&log),
    )
    .unwrap();
    let token = session.lock().unwrap().as_ref().unwrap().mcp_server().token;
    let config = bound_config(&session, &root);

    // A scenario that does not exist: the provider names it, token and all, on its error output.
    let missing = root.join(&token).to_str().unwrap().to_string();
    let args = authenticated(vec!["--scenario".to_string(), missing], &config);
    let printed = run(&queue(&session, &log, args), &root);
    assert!(matches!(printed, RunPhase::Failed { .. }), "{printed:?}");
    // An authenticated run that delivers over the bound server, then ends on a provider error
    // Emend does not recognise, which the run's card quotes.
    let delivery = json!({ "mcp_call": { "tool": "propose_changes", "arguments": {
        "doc": "draft.md",
        "revision": Document::new(content).revision().as_str(),
        "edits": [{ "range": { "offset": content.len(), "length": 0 }, "replacement": "more\n" }],
        "summary": "add a line",
    }}});
    let quoted = json!({ "emit": {
        "type": "result",
        "subtype": "success",
        "is_error": true,
        "result": format!("unrecognised failure {token}"),
    }});
    let args = stepped(&root, "quoted", json!([delivery, quoted]));
    let phase = run(&queue(&session, &log, authenticated(args, &config)), &root);
    match phase {
        // The card quotes the provider, with the token its arguments carried taken out.
        RunPhase::Failed { message } => {
            assert!(message.contains("unrecognised failure"), "{message}")
        }
        other => panic!("expected a failed run, got {other:?}"),
    }
    let delivered = std::fs::read_to_string(root.join("draft.md")).unwrap();
    assert!(delivered.contains("more"), "not authenticated: {delivered}");
    // A run whose token the server refuses.
    let mut refused = config.clone();
    refused["mcpServers"]["emend"]["headers"]["Authorization"] =
        json!(format!("Bearer {token}-refused"));
    let done = json!({ "type": "result", "subtype": "success", "is_error": false, "result": "" });
    let args = authenticated(scenario(&root, "refused", done), &refused);
    let phase = run(&queue(&session, &log, args), &root);
    assert!(matches!(phase, RunPhase::Failed { .. }), "{phase:?}");

    let ends = run_ends(&log, data.path(), 3);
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
    std::fs::write(data.path().join("recent-projects.json"), "not JSON").unwrap();
    assert!(list_recent_projects_logging(data.path(), None, &log).is_err());
    // A folder where the list belongs: it can be neither read nor replaced.
    let unwritable = data.path().join("unwritable");
    std::fs::create_dir_all(unwritable.join("recent-projects.json")).unwrap();
    recent_projects::remember(&unwritable, &data.path().canonicalize().unwrap(), 1, &log);
    log.flush(WAIT);

    assert_eq!(named(data.path(), "recent_list.read_failed").len(), 1);
    assert_eq!(named(data.path(), "recent_list.write_failed").len(), 1);
    assert_eq!(named(data.path(), "settings.load_failed").len(), 1);
    assert_eq!(named(data.path(), "external_link.open_failed").len(), 1);
    // TD-28's line still goes to the error output, and the record holds the same three values.
    let printed: Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(named(data.path(), "render.failed")[0]["fields"], printed);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains(ALLOWED_ADDRESSES[0]), "{path:?}");
    }
}

#[test]
fn a_web_link_that_cannot_be_opened_is_recorded_without_its_address() {
    let data = TempDir::new().unwrap();
    let log = AppLog::open(data.path());

    let _ = open_web_link_logging("https://private.example/token", &log, |_| {
        Err(std::io::Error::other("no browser"))
    });
    log.flush(WAIT);

    assert_eq!(named(data.path(), "external_link.open_failed").len(), 1);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains("private.example"), "{path:?}");
    }
}

#[test]
fn a_version_1_import_that_fails_is_recorded_without_its_paths() {
    let data = TempDir::new().unwrap();
    let log = AppLog::open(data.path());
    let broken_file = workdir("log-v1-file");
    std::fs::create_dir_all(broken_file.join(".comments")).unwrap();
    std::fs::write(broken_file.join(".comments/secret-name.md.json"), "[").unwrap();
    let broken_folder = workdir("log-v1-folder");
    std::fs::write(broken_folder.join(".comments"), "not a folder").unwrap();

    for root in [&broken_file, &broken_folder] {
        open_project_on(
            &new_session(),
            root.to_str().unwrap().to_string(),
            observers(&log),
        )
        .unwrap();
    }
    log.flush(WAIT);

    assert_eq!(named(data.path(), "v1_import.file_failed").len(), 1);
    assert_eq!(named(data.path(), "v1_import.failed").len(), 1);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains("secret-name"), "{path:?}");
    }
}

#[cfg(unix)]
#[test]
fn change_records_a_save_cannot_read_or_keep_are_recorded() {
    use std::os::unix::fs::PermissionsExt;

    let data = TempDir::new().unwrap();
    let root = workdir("log-change-record-failures");
    let content = "# Draft\n";
    std::fs::write(root.join("secret-name.md"), content).unwrap();
    let log = AppLog::open(data.path());
    let session = new_session();
    open_project_on(
        &session,
        root.to_str().unwrap().to_string(),
        observers(&log),
    )
    .unwrap();
    let server = session.lock().unwrap().as_ref().unwrap().mcp_server();
    common::mcp_call_ok(
        server.addr,
        &server.token,
        "propose_changes",
        json!({
            "doc": "secret-name.md",
            "revision": Document::new(content).revision().as_str(),
            "edits": [{ "range": { "offset": content.len(), "length": 0 }, "replacement": "more\n" }],
            "summary": "add a line",
        }),
    );
    let delivered = std::fs::read_to_string(root.join("secret-name.md")).unwrap();
    let store = SidecarStore::new(&root);
    let doc_id = store.doc_id_for_path("secret-name.md").unwrap().unwrap();
    let folder = root.join(".emend/changes");
    let save = |content: &str| {
        save_document_keeping_records_on(
            &session,
            root.to_str().unwrap().to_string(),
            "secret-name.md".into(),
            content.to_string(),
            false,
            None,
            None,
        )
        .unwrap();
    };
    // Text typed above the marker makes the save rewrite its record.
    let moved = format!("Typed above.\n{delivered}");

    let mode = |mode| std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(mode));
    // A first save stores the record's `outcome`, which TD-1 amendment #92 (4) does not let a save
    // skip. What the next one cannot rewrite is then only the anchor, which never fails a save.
    save(&delivered);
    mode(0o500).unwrap();
    save(&moved);
    mode(0o700).unwrap();
    std::fs::write(folder.join(format!("{doc_id}.json")), "not records").unwrap();
    save(&delivered);
    log.flush(WAIT);

    let written = named(data.path(), "change_records.write_failed");
    assert_eq!(written.len(), 1, "{:?}", records(data.path()));
    assert_eq!(written[0]["fields"]["error"]["kind"], "permission_denied");
    assert_eq!(named(data.path(), "change_records.read_failed").len(), 1);
    for (path, text) in log_files(data.path()) {
        assert!(!text.contains("secret-name"), "{path:?}");
    }
}
