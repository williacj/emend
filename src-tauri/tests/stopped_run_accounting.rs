// ABOUTME: Integration tests for J7's run-level accounting (#333): what a stopped or failed run's
// ABOUTME: status says it landed, over the real queue, open project, MCP server and fake agent.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tempfile::TempDir;
use textops::Document;

use emend_lib::agent::activity::ActivityLine;
use emend_lib::agent::claude::mcp_config;
use emend_lib::agent::project::{OpenProjectRunObserver, ProjectObservers};
use emend_lib::agent::run_queue::{NoopEmitter, RunQueue, RunRequest, RunStatus, StopOutcome};
use emend_lib::agent::session::{AgentSession, SessionError};
use emend_lib::commands::comments::create_comment;
use emend_lib::commands::project::{new_session, open_project_on};

mod common;
use common::fake_agent_bin;

const ORIGINAL: &str = "one two three\n";

struct Project {
    dir: TempDir,
    queue: RunQueue,
}

impl Project {
    fn open() -> Project {
        let dir = TempDir::new().unwrap();
        std::fs::write(dir.path().join("doc.md"), ORIGINAL).unwrap();
        let session = new_session();
        let bound = Arc::clone(&session);
        // The spawned agent is wired to the open project's server exactly as `claude` is.
        let queue = RunQueue::with_observers(
            move |request: &RunRequest| -> Result<AgentSession, SessionError> {
                let server = bound.lock().unwrap().as_ref().unwrap().mcp_server();
                AgentSession::spawn(
                    fake_agent_bin().to_str().unwrap(),
                    &[
                        "--scenario".to_string(),
                        request.prompt.clone(),
                        "--mcp-config".to_string(),
                        mcp_config(&server).to_string(),
                    ],
                    &request.project_root,
                )
            },
            Arc::new(NoopEmitter),
            Arc::new(OpenProjectRunObserver::new(Arc::clone(&session))),
        );
        open_project_on(
            &session,
            dir.path().display().to_string(),
            ProjectObservers::default(),
        )
        .expect("open the project");
        Project { dir, queue }
    }

    fn root(&self) -> &Path {
        self.dir.path()
    }

    fn comment(&self, body: &str) -> String {
        create_comment(
            self.root().display().to_string(),
            "doc.md".into(),
            "you".into(),
            body.into(),
            None,
            1,
        )
        .unwrap()
        .into_iter()
        .find(|thread| thread.body == body)
        .unwrap()
        .id
    }

    fn start(&self, targets: &[&str], steps: Vec<Value>) -> String {
        let scenario = tempfile::Builder::new()
            .suffix(".json")
            .tempfile_in(self.root())
            .unwrap();
        let (_, path) = scenario.keep().unwrap();
        std::fs::write(
            &path,
            json!({ "name": "accounting", "steps": steps }).to_string(),
        )
        .unwrap();
        self.queue.start(RunRequest {
            project_root: self.root().to_path_buf(),
            prompt: path.display().to_string(),
            operation_targets: targets.iter().map(|t| t.to_string()).collect(),
        })
    }

    /// Waits for the run to reach the marker step, after which nothing else happens in it.
    fn wait_for_marker(&self, run_id: &str) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let state = self.queue.state();
            let reached = state.active.is_some_and(|run| {
                run.id == run_id
                    && run
                        .activity
                        .iter()
                        .map(ActivityLine::label)
                        .any(|label| label.starts_with("Planning"))
            });
            if reached {
                return;
            }
            assert!(Instant::now() < deadline, "run {run_id} never got there");
            std::thread::yield_now();
        }
    }

    fn finished(&self, run_id: &str) -> Value {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let finished: Vec<RunStatus> = self.queue.state().finished;
            if let Some(status) = finished.into_iter().find(|status| status.id == run_id) {
                return serde_json::to_value(status).unwrap();
            }
            assert!(Instant::now() < deadline, "run {run_id} never finished");
            std::thread::yield_now();
        }
    }

    fn stop_after(&self, targets: &[&str], mut steps: Vec<Value>) -> Value {
        steps.push(marker());
        steps.push(json!("hang"));
        let run = self.start(targets, steps);
        self.wait_for_marker(&run);
        assert_eq!(self.queue.stop(&run), StopOutcome::Stopped);
        self.finished(&run)
    }

    fn fail_after(&self, targets: &[&str], mut steps: Vec<Value>) -> Value {
        steps.push(json!({ "exit": { "code": 3 } }));
        let run = self.start(targets, steps);
        self.finished(&run)
    }
}

fn tool_use(id: &str, name: &str, input: Value) -> Value {
    json!({ "emit": { "type": "assistant", "message": { "role": "assistant", "content": [
        { "type": "tool_use", "id": id, "name": name, "input": input }
    ] } } })
}

fn tool_result(id: &str, is_error: bool) -> Value {
    json!({ "emit": { "type": "user", "message": { "role": "user", "content": [
        { "type": "tool_result", "tool_use_id": id, "is_error": is_error, "content": "result" }
    ] } } })
}

fn marker() -> Value {
    tool_use("toolu_marker", "TodoWrite", json!({}))
}

fn call(tool: &str, arguments: Value) -> Value {
    json!({ "mcp_call": { "tool": tool, "arguments": arguments } })
}

/// A file tool call on `path` under the project root, answered with a result.
fn file_tool(id: &str, name: &str, path: &str, is_error: bool) -> [Value; 2] {
    let input = json!({ "file_path": format!("${{PROJECT_ROOT}}/{path}") });
    [tool_use(id, name, input), tool_result(id, is_error)]
}

fn propose(revision_of: &str, edits: &[(usize, usize, &str)]) -> Value {
    let edits: Vec<Value> = edits
        .iter()
        .map(|(offset, length, replacement)| {
            json!({ "range": { "offset": offset, "length": length }, "replacement": replacement })
        })
        .collect();
    call(
        "propose_changes",
        json!({
            "doc": "doc.md",
            "revision": Document::new(revision_of).revision().as_str(),
            "edits": edits,
            "summary": "capitals"
        }),
    )
}

fn add_two_comments() -> Value {
    call(
        "add_comments",
        json!({ "doc": "doc.md", "comments": [{ "body": "first" }, { "body": "second" }] }),
    )
}

fn reply(comment_id: &str) -> Value {
    call(
        "reply_to_comment",
        json!({ "comment_id": comment_id, "body": "noted", "kind": "reply" }),
    )
}

/// `landed` entries of one kind.
fn of_kind<'a>(status: &'a Value, kind: &str) -> Vec<&'a Value> {
    status["landed"]
        .as_array()
        .map(|items| items.iter().filter(|item| item["kind"] == kind).collect())
        .unwrap_or_default()
}

fn assert_accounts_for_one_of_each(status: &Value, thread: &str) {
    let changes = of_kind(status, "changes");
    assert_eq!(changes.len(), 1, "{status}");
    assert_eq!(changes[0]["doc"], "doc.md");
    assert_eq!(changes[0]["count"], 2);
    assert!(changes[0]["changeSetId"]
        .as_str()
        .unwrap()
        .starts_with("cs-"));
    assert_eq!(of_kind(status, "comment").len(), 2, "{status}");
    let replies = of_kind(status, "reply");
    assert_eq!(replies.len(), 1, "{status}");
    assert_eq!(replies[0]["threadId"], thread);
    assert_eq!(replies[0]["doc"], "doc.md");
    assert_eq!(
        of_kind(status, "document"),
        vec![&json!({ "kind": "document", "path": "draft.md" })]
    );
    assert_eq!(
        of_kind(status, "file"),
        vec![&json!({ "kind": "file", "path": "notes.md" })]
    );
}

fn one_of_each(thread: &str) -> Vec<Value> {
    let mut steps = vec![
        propose(ORIGINAL, &[(0, 3, "ONE"), (8, 5, "THREE")]),
        add_two_comments(),
        reply(thread),
        call(
            "create_document",
            json!({ "path": "draft.md", "content": "a draft\n" }),
        ),
    ];
    steps.extend(file_tool("toolu_1", "Write", "notes.md", false));
    steps.extend(file_tool("toolu_2", "Edit", "notes.md", false));
    steps
}

#[test]
fn a_stopped_run_accounts_for_everything_it_landed() {
    let project = Project::open();
    let thread = project.comment("Capitals, please.");

    let status = project.stop_after(&["doc.md"], one_of_each(&thread));

    assert_eq!(status["phase"]["phase"], "stopped");
    assert_eq!(status["phase"]["delivered"], true);
    assert_accounts_for_one_of_each(&status, &thread);
}

#[test]
fn a_failed_run_accounts_for_everything_it_landed_and_keeps_its_reason() {
    let project = Project::open();
    let thread = project.comment("Capitals, please.");

    let status = project.fail_after(&["doc.md"], one_of_each(&thread));

    assert_eq!(status["phase"]["phase"], "failed");
    assert!(!status["phase"]["message"].as_str().unwrap().is_empty());
    assert_accounts_for_one_of_each(&status, &thread);
}

#[test]
fn a_delivery_that_applied_nothing_or_was_refused_is_not_counted() {
    let project = Project::open();
    // A revision the server never served, against a document that does not have it.
    let mut steps = vec![propose("never on disk\n", &[(0, 3, "ONE")])];
    steps.extend(file_tool("toolu_1", "Write", "notes.md", true));
    let status = project.stop_after(&["doc.md"], steps);
    assert_eq!(status.get("landed"), None, "{status}");

    // A refusal the fake agent dies on: the run fails having landed nothing.
    let status = project.fail_after(
        &["doc.md"],
        vec![call(
            "create_document",
            json!({ "path": "doc.md", "content": "over it\n" }),
        )],
    );
    assert_eq!(status["phase"]["phase"], "failed");
    assert_eq!(status.get("landed"), None, "{status}");
}

#[test]
fn a_run_that_only_read_or_ran_a_command_accounts_for_nothing() {
    let project = Project::open();
    let steps = vec![
        call("get_document_state", json!({ "doc": "doc.md" })),
        tool_use("toolu_1", "Read", json!({ "file_path": "doc.md" })),
        tool_result("toolu_1", false),
        tool_use("toolu_2", "Bash", json!({ "command": "touch other.md" })),
        tool_result("toolu_2", false),
    ];

    let stopped = project.stop_after(&["doc.md"], steps.clone());
    let failed = project.fail_after(&["doc.md"], steps);

    assert_eq!(stopped.get("landed"), None, "{stopped}");
    assert_eq!(failed.get("landed"), None, "{failed}");
}

#[test]
fn each_run_accounts_only_for_its_own_work() {
    let project = Project::open();

    let first = project.stop_after(&["doc.md"], vec![add_two_comments()]);
    let second = project.stop_after(&["doc.md"], Vec::new());
    let third = project.fail_after(&["doc.md"], vec![propose(ORIGINAL, &[(0, 3, "ONE")])]);

    assert_eq!(of_kind(&first, "comment").len(), 2, "{first}");
    assert_eq!(second.get("landed"), None, "{second}");
    assert_eq!(third["landed"].as_array().unwrap().len(), 1, "{third}");
    assert_eq!(of_kind(&third, "changes").len(), 1, "{third}");
}

/// The D21 watchdog turns a direct write to a protected document into tracked changes when the run
/// ends, so those are changes the run delivered.
#[test]
fn a_direct_write_converted_to_tracked_changes_is_counted() {
    let project = Project::open();
    let mut steps = vec![
        tool_use(
            "toolu_1",
            "Write",
            json!({ "file_path": "${PROJECT_ROOT}/doc.md" }),
        ),
        json!({ "write_file": { "path": "doc.md", "contents": "one 2 three\n" } }),
        tool_result("toolu_1", false),
    ];
    steps.push(marker());
    steps.push(json!("hang"));

    let run = project.start(&["doc.md"], steps);
    project.wait_for_marker(&run);
    assert_eq!(project.queue.stop(&run), StopOutcome::Stopped);
    let status = project.finished(&run);

    let changes = of_kind(&status, "changes");
    assert_eq!(changes.len(), 1, "{status}");
    assert_eq!(changes[0]["count"], 1);
}

#[test]
fn a_run_that_completes_names_the_replies_it_posted() {
    let project = Project::open();
    let answered = project.comment("Reword this.");

    let run = project.start(
        &["doc.md"],
        vec![
            reply(&answered),
            json!({ "emit": { "type": "result", "subtype": "success", "is_error": false,
                "result": "Done." } }),
        ],
    );
    let status = project.finished(&run);

    assert_eq!(
        status["replies"],
        json!([{ "threadId": answered, "defense": false }]),
        "{status}"
    );
}

#[test]
fn a_run_that_completes_carries_no_account() {
    let project = Project::open();
    let run = project.start(
        &["doc.md"],
        vec![
            add_two_comments(),
            json!({ "emit": { "type": "result", "subtype": "success", "is_error": false,
                "result": "Done." } }),
        ],
    );

    let status = project.finished(&run);

    assert_eq!(status["phase"]["phase"], "completed", "{status}");
    assert_eq!(status.get("landed"), None, "{status}");
}
