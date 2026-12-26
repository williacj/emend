// ABOUTME: Schema-validation tests — every shipped scenario satisfies the provider contract, or is
// ABOUTME: marked as a deliberate violation (test-plan §1 contract parity).

use std::path::{Path, PathBuf};

use fake_agent::{Scenario, Step};
use provider_contract::Schema;

/// Every file under `dir`, at any depth and whatever its name, so that no scenario can be left
/// unchecked.
fn scenario_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for entry in std::fs::read_dir(dir).expect("scenario directory is readable") {
        let path = entry.expect("scenario directory entry is readable").path();
        if path.is_dir() {
            files.extend(scenario_files(&path));
        } else if !is_finder_metadata(&path) {
            files.push(path);
        }
    }
    files.sort();
    files
}

/// macOS writes `.DS_Store` into folders it has shown. It is passed over only while it does not
/// parse as a scenario.
fn is_finder_metadata(path: &Path) -> bool {
    path.file_name().is_some_and(|name| name == ".DS_Store") && Scenario::from_path(path).is_err()
}

/// Why `step` breaks the provider contract, or `None` if it does not. Only `emit` and `mcp_call`
/// carry a payload the contract describes. The match is exhaustive so that a new `Step` variant
/// forces a decision here.
fn step_violation(step: &Step) -> Option<String> {
    match step {
        Step::Emit(event) => provider_contract::validate(Schema::ClaudeStreamEvent, event)
            .err()
            .map(|errors| format!("(emit) invalid: {}", errors.join("; "))),
        Step::McpCall {
            tool, arguments, ..
        } => {
            let call = serde_json::json!({ "name": tool, "arguments": arguments });
            provider_contract::validate(Schema::McpToolCall, &call)
                .err()
                .map(|errors| format!("(mcp_call {tool}) invalid: {}", errors.join("; ")))
        }
        Step::EmitRaw(_)
        | Step::EmitOversized { .. }
        | Step::WriteFile { .. }
        | Step::Hang
        | Step::Exit { .. } => None,
    }
}

/// What is wrong with `scenario`: an unmarked one must have no violating step, and a marked one
/// must violate the contract at exactly the steps its mark records.
fn contract_failures(label: &str, scenario: &Scenario) -> Vec<String> {
    let violations: Vec<(usize, String)> = scenario
        .steps
        .iter()
        .enumerate()
        .filter_map(|(i, step)| step_violation(step).map(|why| (i, why)))
        .collect();

    let Some(mark) = &scenario.contract_violation else {
        return violations
            .into_iter()
            .map(|(i, why)| format!("{label} step {i} {why}"))
            .collect();
    };

    let violating: Vec<usize> = violations.iter().map(|(i, _)| *i).collect();
    if violating.is_empty() {
        vec![format!(
            "{label} is marked as a contract violation, but every step satisfies the contract"
        )]
    } else if violating != mark.steps {
        vec![format!(
            "{label} records violating steps {:?}, but the violating steps are {violating:?}",
            mark.steps
        )]
    } else {
        Vec::new()
    }
}

/// What is wrong with every scenario under `dir`, each labelled by its path within it.
fn folder_failures(dir: &Path) -> Vec<String> {
    let files = scenario_files(dir);
    assert!(!files.is_empty(), "no scenarios found in {}", dir.display());

    files
        .iter()
        .flat_map(|path| {
            let label = path.strip_prefix(dir).unwrap().display().to_string();
            let scenario =
                Scenario::from_path(path).unwrap_or_else(|error| panic!("{label}: {error}"));
            contract_failures(&label, &scenario)
        })
        .collect()
}

/// Every `emit` and `mcp_call` step of every scenario in the folder must satisfy the published
/// provider contract, unless the scenario is marked as a deliberate violation. All failures are
/// reported together.
#[test]
fn every_shipped_scenario_is_contract_valid_or_marked_as_violating() {
    let failures = folder_failures(&PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("scenarios"));
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

/// A leading dot exempts nothing: a scenario in a dot-file or a dot-directory is checked like
/// any other. The one file passed over is a `.DS_Store` that is not a scenario.
#[test]
fn a_scenario_whose_path_begins_with_a_dot_is_still_checked() {
    let dir = std::env::temp_dir().join(format!("fake-agent-schema-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".hidden")).unwrap();
    let write = |name: &str, text: String| std::fs::write(dir.join(name), text).unwrap();
    let scenario = |step: &str| format!(r#"{{ "name": "t", "steps": [{step}] }}"#);
    write(".result.json", scenario(INVALID_RESULT));
    write(".hidden/mcp.json", scenario(INVALID_MCP_CALL));
    write(
        ".marked.json",
        format!(
            r#"{{ "name": "t", "steps": [{VALID_EVENT}],
                "contract_violation": {{ "misbehaviour": "malformed_output", "steps": [0] }} }}"#
        ),
    );
    write(".DS_Store", "\0\0\0\u{1}Bud1".to_string());

    let failures = folder_failures(&dir);
    write(".hidden/.DS_Store", scenario(INVALID_RESULT));
    let with_a_scenario_named_ds_store = folder_failures(&dir);
    std::fs::remove_dir_all(&dir).unwrap();

    assert_eq!(failures.len(), 3, "{failures:?}");
    assert_eq!(
        with_a_scenario_named_ds_store.len(),
        4,
        "{with_a_scenario_named_ds_store:?}"
    );
}

/// The contract has teeth: a plausible-but-wrong event is rejected. Without this,
/// "every scenario validates" would be vacuous. A result event omits its required
/// `session_id` — the drift-tolerant schema still pins load-bearing fields.
#[test]
fn schema_rejects_a_result_event_missing_session_id() {
    let bad = serde_json::json!({ "type": "result", "subtype": "success" });
    assert!(!provider_contract::is_valid(
        Schema::ClaudeStreamEvent,
        &bad
    ));
}

const INVALID_RESULT: &str = r#"{ "emit": { "type": "result", "subtype": "success" } }"#;
const INVALID_MCP_CALL: &str = r#"{ "mcp_call": { "tool": "teleport" } }"#;
const VALID_EVENT: &str = r#"{ "emit": { "type": "system", "subtype": "x" } }"#;

/// The failures of an inline scenario with these `steps`, marked as violating at the steps
/// `recorded` names when it is given.
fn failures_of(recorded: Option<&str>, steps: &[&str]) -> Vec<String> {
    let mark = recorded
        .map(|recorded| {
            format!(
                r#""contract_violation": {{ "misbehaviour": "mid_delivery_death", "steps": {recorded} }},"#
            )
        })
        .unwrap_or_default();
    let json = format!(
        r#"{{ "name": "t", {mark} "steps": [{}] }}"#,
        steps.join(",")
    );
    contract_failures("t.json", &Scenario::from_json_str(&json).expect("parses"))
}

#[test]
fn every_violating_step_of_an_unmarked_scenario_is_reported() {
    let failures = failures_of(None, &[INVALID_RESULT, VALID_EVENT, INVALID_MCP_CALL]);
    assert_eq!(failures.len(), 2, "{failures:?}");
    assert!(failures[0].starts_with("t.json step 0 (emit)"));
    assert!(failures[1].starts_with("t.json step 2 (mcp_call teleport)"));
}

#[test]
fn steps_the_contract_does_not_describe_neither_hide_nor_cause_a_failure() {
    let mut steps = vec![
        r#"{ "emit_raw": "junk" }"#,
        r#"{ "emit_oversized": { "bytes": 1 } }"#,
        r#"{ "write_file": { "path": "n.md" } }"#,
        r#""hang""#,
        r#"{ "exit": {} }"#,
        VALID_EVENT,
    ];
    assert_eq!(failures_of(None, &steps), Vec::<String>::new());

    steps.push(INVALID_RESULT);
    assert_eq!(failures_of(None, &steps).len(), 1);
}

#[test]
fn a_mark_that_records_the_violating_steps_is_accepted() {
    let failures = failures_of(Some("[1]"), &[VALID_EVENT, INVALID_RESULT]);
    assert_eq!(failures, Vec::<String>::new());
}

#[test]
fn a_marked_scenario_that_satisfies_the_contract_fails() {
    for recorded in ["[]", "[0]"] {
        assert_eq!(failures_of(Some(recorded), &[VALID_EVENT]).len(), 1);
    }
}

#[test]
fn a_mark_that_records_other_steps_than_the_violating_ones_fails() {
    for recorded in ["[]", "[0]", "[0, 1]"] {
        let failures = failures_of(Some(recorded), &[VALID_EVENT, INVALID_RESULT]);
        assert_eq!(failures.len(), 1, "recorded {recorded}: {failures:?}");
    }
}

#[test]
fn a_mark_must_name_a_listed_misbehaviour() {
    let json = r#"{ "name": "t", "steps": [],
        "contract_violation": { "misbehaviour": "because_i_said_so", "steps": [0] } }"#;
    assert!(Scenario::from_json_str(json).is_err());
}
