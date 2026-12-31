// ABOUTME: What a failed run's card says (FR-X-5, FR-X-7, ux-design.md J7) — the five recognised
// ABOUTME: causes in plain words, unrecognised ones quoted, driven through the real run queue.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use emend_lib::agent::run_queue::{RunPhase, RunQueue, RunRequest};
use emend_lib::agent::session::AgentSession;
use emend_lib::commands::agent::start_run_on;
use emend_lib::commands::comments::{create_comment, start_address_run_on};
use serde_json::{json, Value};

mod common;
use common::{fake_agent_bin, workdir};

const NOT_INSTALLED: &str =
    "Claude Code is not installed on this computer. Install it, then try again.";
const SIGN_IN: &str =
    "Your Claude Code sign-in is missing or has expired. Sign in to Claude Code again, then retry.";
const LIMIT: &str = "Claude Code's rate or usage limit was reached. Try again later.";
const TIMEOUT: &str = "The provider took too long to answer. Try again.";
const CONNECTION: &str =
    "The connection to the provider failed. Check your internet connection, then try again.";
const ABSENT_PROGRAM: &str = "emend-test-no-such-claude";

/// A scenario whose turn ends on `result`, after any `before` events.
fn scenario(dir: &Path, name: &str, before: &[Value], result: Value) -> PathBuf {
    let steps: Vec<Value> = before
        .iter()
        .cloned()
        .chain([result])
        .map(|event| json!({ "emit": event }))
        .collect();
    write_scenario(dir, name, &steps)
}

fn write_scenario(dir: &Path, name: &str, steps: &[Value]) -> PathBuf {
    let path = dir.join(format!("{name}.json"));
    std::fs::write(
        &path,
        json!({ "name": name, "description": name, "steps": steps }).to_string(),
    )
    .unwrap();
    path
}

/// The documented shape of a turn an API error ended: `subtype: "success"` with `is_error: true`.
fn error_result(text: &str, status: Option<u16>) -> Value {
    json!({
        "type": "result",
        "subtype": "success",
        "is_error": true,
        "api_error_status": status,
        "result": text,
    })
}

fn queue_playing(scenario: PathBuf) -> RunQueue {
    let bin = fake_agent_bin().to_str().unwrap().to_string();
    RunQueue::new(move |request: &RunRequest| {
        AgentSession::spawn(
            &bin,
            &[
                "--scenario".to_string(),
                scenario.to_str().unwrap().to_string(),
            ],
            &request.project_root,
        )
    })
}

fn queue_spawning(program: &str) -> RunQueue {
    let program = program.to_string();
    RunQueue::new(move |request: &RunRequest| {
        AgentSession::spawn(&program, &[], &request.project_root)
    })
}

fn request(root: &Path) -> RunRequest {
    RunRequest {
        project_root: root.to_path_buf(),
        prompt: "revise".to_string(),
        operation_targets: Vec::new(),
    }
}

fn wait_for_end(queue: &RunQueue, id: &str) -> RunPhase {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = queue.state();
        let found = state
            .finished
            .iter()
            .chain(state.active.iter())
            .find(|status| status.id == id && status.phase != RunPhase::Running);
        if let Some(status) = found {
            return status.phase.clone();
        }
        assert!(Instant::now() < deadline, "run {id} never finished");
        std::thread::yield_now();
    }
}

fn failure_of(queue: &RunQueue, root: &Path) -> String {
    let id = queue.start(request(root));
    match wait_for_end(queue, &id) {
        RunPhase::Failed { message } => message,
        other => panic!("expected a failed run, got {other:?}"),
    }
}

fn failure_for(name: &str, before: &[Value], result: Value) -> String {
    let dir = workdir(name);
    let path = scenario(&dir, name, before, result);
    failure_of(&queue_playing(path), &dir)
}

#[test]
fn a_cli_that_is_not_installed_is_said_in_plain_words() {
    let dir = workdir("words-not-installed");

    assert_eq!(
        failure_of(&queue_spawning(ABSENT_PROGRAM), &dir),
        NOT_INSTALLED
    );
}

#[test]
fn a_missing_project_folder_is_not_reported_as_a_missing_cli() {
    let dir = workdir("words-missing-folder").join("moved-away");

    for program in [ABSENT_PROGRAM, fake_agent_bin().to_str().unwrap()] {
        let message = failure_of(&queue_spawning(program), &dir);

        assert!(
            message.starts_with("Emend could not find the project folder. "),
            "{message}"
        );
        assert!(!message.contains("not installed"), "{message}");
    }
}

#[test]
fn a_missing_or_expired_sign_in_asks_for_a_new_sign_in() {
    for (index, (text, status)) in [
        ("Not logged in · Please run /login", None),
        ("Login expired · Please run /login", None),
        ("OAuth token revoked · Please run /login", None),
        (
            "Failed to authenticate: OAuth session expired and could not be refreshed",
            None,
        ),
        (
            "Failed to authenticate. API Error: 401 OAuth access token has expired",
            Some(401),
        ),
        (
            "Please run /login · API Error: 401 Invalid authentication credentials",
            Some(401),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("words-sign-in-{index}");
        assert_eq!(
            failure_for(&name, &[], error_result(text, status)),
            SIGN_IN,
            "{text}"
        );
    }
}

#[test]
fn a_rate_or_usage_limit_is_said_first_and_the_provider_text_comes_last() {
    for (index, (text, status)) in [
        ("You've hit your session limit · resets 3:45pm", None),
        ("You've hit your weekly limit · resets Mon 12:00am", None),
        (
            "API Error: Request rejected (429) · this may be a temporary capacity issue.",
            Some(429),
        ),
        (
            "API Error: Server is temporarily limiting requests (not your usage limit)",
            None,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("words-limit-{index}");
        assert_eq!(
            failure_for(&name, &[], error_result(text, status)),
            format!("{LIMIT} {text}")
        );
    }
}

#[test]
fn the_providers_own_error_category_identifies_a_cause_its_wording_does_not() {
    for (category, expected) in [
        ("authentication_failed", SIGN_IN.to_string()),
        ("rate_limit", format!("{LIMIT} Something reworded")),
    ] {
        let assistant = json!({
            "type": "assistant",
            "error": category,
            "message": { "content": [] },
        });
        let name = format!("words-category-{category}");

        assert_eq!(
            failure_for(
                &name,
                &[assistant],
                error_result("Something reworded", None)
            ),
            expected
        );
    }
}

#[test]
fn a_request_timeout_says_the_provider_took_too_long() {
    for (index, text) in [
        "Request timed out",
        "API Error: No response from API (waited 3m, then 10m on the retry).",
        "API Error: Stream idle timeout - no chunks received",
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("words-timeout-{index}");
        assert_eq!(failure_for(&name, &[], error_result(text, None)), TIMEOUT);
    }
}

#[test]
fn an_unreachable_provider_says_the_connection_failed() {
    for (index, text) in [
        "Unable to connect to API. Check your internet connection",
        "Connection refused — a firewall or proxy may be blocking it (ConnectionRefused)",
        "Can't reach the API server — check your internet or DNS (ENOTFOUND)",
        "No internet route — check your connection or VPN (EHOSTUNREACH)",
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("words-connection-{index}");
        assert_eq!(
            failure_for(&name, &[], error_result(text, None)),
            CONNECTION,
            "{text}"
        );
    }
}

#[test]
fn an_unrecognised_cause_is_quoted_as_it_came() {
    for (index, (text, status)) in [
        ("Invalid API key · Fix external API key", Some(401)),
        ("Credit balance is too low", None),
        ("The model declined: rate limit, sign-in, timeout", None),
    ]
    .into_iter()
    .enumerate()
    {
        let name = format!("words-unknown-{index}");
        assert_eq!(failure_for(&name, &[], error_result(text, status)), text);
    }

    // An error subtype carries its reasons in `errors` and has no `result`.
    let listed = json!({
        "type": "result",
        "subtype": "error_during_execution",
        "is_error": true,
        "errors": ["An unfamiliar failure", "and its detail"],
    });
    for code in [0, 1] {
        let name = format!("words-unknown-errors-{code}");
        let dir = workdir(&name);
        let steps = [
            json!({ "emit": listed }),
            json!({ "exit": { "code": code } }),
        ];
        let path = write_scenario(&dir, &name, &steps);

        assert_eq!(
            failure_of(&queue_playing(path), &dir),
            "An unfamiliar failure and its detail",
            "exit {code}"
        );
    }
}

#[test]
fn a_successful_reply_that_mentions_the_causes_is_not_a_failure() {
    let dir = workdir("words-successful-mention");
    let reply =
        "You've hit your session limit. Request timed out. Not logged in · Please run /login";
    let path = scenario(
        &dir,
        "mention",
        &[],
        json!({ "type": "result", "subtype": "success", "is_error": false, "result": reply }),
    );
    let queue = queue_playing(path);

    let id = queue.start(request(&dir));

    assert_eq!(
        wait_for_end(&queue, &id),
        RunPhase::Completed {
            reply: Some(reply.to_string())
        }
    );
}

#[cfg(unix)]
#[test]
fn a_configured_token_in_provider_text_never_reaches_the_card() {
    let dir = workdir("words-token");
    let result = error_result("rejected header Bearer s3cr3t-token (s3cr3t-token)", None);
    // The run's configuration is read from the argv the CLI is given.
    let config = json!({ "headers": { "Authorization": "Bearer s3cr3t-token" } }).to_string();
    let queue = RunQueue::new(move |request: &RunRequest| {
        AgentSession::spawn(
            "sh",
            &[
                "-c".to_string(),
                format!("printf '%s\\n' '{result}'"),
                "sh".to_string(),
                config.clone(),
            ],
            &request.project_root,
        )
    });

    let message = failure_of(&queue, &dir);

    assert!(!message.contains("s3cr3t-token"), "{message}");
    assert!(message.contains("<redacted>"), "{message}");
}

#[cfg(unix)]
#[test]
fn a_crash_quotes_stderr_last_with_no_exit_code_or_process_term() {
    let dir = workdir("words-crash");
    let queue = RunQueue::new(move |request: &RunRequest| {
        AgentSession::spawn(
            "sh",
            &[
                "-c".to_string(),
                "printf 'fatal provider diagnostic\\n' >&2; exit 23".to_string(),
            ],
            &request.project_root,
        )
    });

    assert_eq!(
        failure_of(&queue, &dir),
        "Claude Code ended with an error. fatal provider diagnostic"
    );
}

#[test]
fn composer_address_and_address_all_report_the_same_words() {
    let dir = workdir("words-entry-points");
    std::fs::write(dir.join("doc.md"), "Hello world").unwrap();
    let root = dir.to_str().unwrap().to_string();
    let mut threads = Vec::new();
    for body in ["first", "second", "third"] {
        let folded = create_comment(
            root.clone(),
            "doc.md".into(),
            "alice".into(),
            body.into(),
            None,
            1,
        )
        .unwrap();
        for thread in folded {
            if !threads.contains(&thread.id) {
                threads.push(thread.id);
            }
        }
    }
    let queue = queue_spawning(ABSENT_PROGRAM);

    let composer = start_run_on(&queue, root.clone(), "revise".into(), vec!["doc.md".into()])
        .unwrap()
        .id;
    let composer = wait_for_end(&queue, &composer);
    let [single, all] = [
        (vec![threads[0].clone()], false),
        (threads[1..].to_vec(), true),
    ]
    .map(|(ids, batch)| {
        let outcome = start_address_run_on(
            &queue,
            root.clone(),
            "doc.md".into(),
            ids,
            "alice".into(),
            2,
            "address".into(),
            String::new(),
            batch,
            None,
        )
        .unwrap();
        wait_for_end(&queue, &outcome.run.unwrap().id)
    });

    let expected = RunPhase::Failed {
        message: NOT_INSTALLED.to_string(),
    };
    assert_eq!(composer, expected);
    assert_eq!(single, expected);
    assert_eq!(all, expected);
}

#[test]
fn a_queued_run_that_then_fails_to_start_says_the_same_words() {
    let dir = workdir("words-queued");
    let hang = dir.join("hang.json");
    std::fs::write(
        &hang,
        json!({ "name": "hang", "description": "hang", "steps": [{ "hang": {} }] }).to_string(),
    )
    .unwrap();
    let bin = fake_agent_bin().to_str().unwrap().to_string();
    let queue = RunQueue::new(move |request: &RunRequest| {
        if request.prompt == "hold" {
            AgentSession::spawn(
                &bin,
                &["--scenario".to_string(), hang.to_str().unwrap().to_string()],
                &request.project_root,
            )
        } else {
            AgentSession::spawn(ABSENT_PROGRAM, &[], &request.project_root)
        }
    });
    let holder = queue.start(RunRequest {
        prompt: "hold".into(),
        ..request(&dir)
    });
    let queued = queue.start(request(&dir));

    queue.stop(&holder);

    assert_eq!(
        wait_for_end(&queue, &queued),
        RunPhase::Failed {
            message: NOT_INSTALLED.to_string()
        }
    );
}

#[test]
fn a_rejected_start_for_a_missing_folder_names_no_module() {
    let root = workdir("words-rejected")
        .join("moved-away")
        .to_str()
        .unwrap()
        .to_string();
    let queue = queue_spawning(ABSENT_PROGRAM);

    let composer = start_run_on(&queue, root.clone(), "revise".into(), vec!["doc.md".into()])
        .map(|_| ())
        .map_err(|error| serde_json::to_value(error).unwrap());
    let address = start_address_run_on(
        &queue,
        root,
        "doc.md".into(),
        vec!["thread".into()],
        "alice".into(),
        1,
        "address".into(),
        String::new(),
        false,
        None,
    )
    .map(|_| ())
    .map_err(|error| serde_json::to_value(error).unwrap());

    for rejected in [composer, address] {
        let message = rejected.unwrap_err()["message"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(
            message.starts_with("Emend could not open the project folder. "),
            "{message}"
        );
        assert!(!message.contains("confinement"), "{message}");
        assert!(!message.contains("not installed"), "{message}");
    }
}
