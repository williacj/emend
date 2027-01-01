// ABOUTME: Deterministic Claude argv-compatible process for the `Address all` browser journey.
// ABOUTME: Reads each comment out of the real prompt and answers it through the real MCP server.
use fake_agent::{HttpToolServer, ToolServer};
use serde_json::{json, Value};
use std::io::{Read, Write};

/// One comment as the prompt states it. Its body scripts the answer: `rewrite as <word>` replaces
/// the quoted passage, in the document named by a leading `in <file>` where there is one;
/// `then reply` posts a reply and `defend` posts a defense.
struct Comment<'a> {
    id: &'a str,
    passage: Option<&'a str>,
    body: &'a str,
}

fn comments(prompt: &str) -> Vec<Comment<'_>> {
    prompt
        .split("Comment id: ")
        .skip(1)
        .filter_map(|block| {
            let mut lines = block.lines();
            let id = lines.next()?;
            let mut passage = None;
            for line in lines {
                if let Some(quoted) = line.strip_prefix("Quoted passage: ") {
                    passage = Some(quoted.trim_matches('"'));
                } else if let Some(body) = line.strip_prefix("Comment: ") {
                    return Some(Comment { id, passage, body });
                }
            }
            None
        })
        .collect()
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        println!("2.1.263 (address fixture)");
        return Ok(());
    }
    let config_at = args
        .iter()
        .position(|arg| arg == "--mcp-config")
        .ok_or("missing injected config")?;
    let config: Value =
        serde_json::from_str(args.get(config_at + 1).ok_or("missing config value")?)?;
    let mut prompt = String::new();
    std::io::stdin().read_to_string(&mut prompt)?;
    let comments = comments(&prompt);
    if comments.is_empty() {
        return Err("the prompt states no comment".into());
    }

    let mut client = HttpToolServer::from_mcp_config(&config)?;
    client.initialize()?;
    emit(
        json!({"type":"system","subtype":"init","model":"address-fixture","session_id":"address-fixture","claude_code_version":"2.1.263","mcp_servers":[{"name":"emend","status":"connected"}]}),
    )?;

    let listed = client.call("list_documents", &json!({}))?;
    let doc = listed["documents"][0]["path"]
        .as_str()
        .ok_or("no document to address")?;

    // One delivery for each document a comment's rewrite names.
    let mut targets: Vec<(&str, Vec<&Comment>)> = Vec::new();
    for comment in comments.iter().filter(|c| c.body.contains("rewrite as ")) {
        let target = comment
            .body
            .strip_prefix("in ")
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap_or(doc);
        match targets.iter_mut().find(|(path, _)| *path == target) {
            Some((_, answered)) => answered.push(comment),
            None => targets.push((target, vec![comment])),
        }
    }
    for (target, answered) in targets {
        let state = client.call("get_document_state", &json!({ "doc": target }))?;
        let content = state["content"].as_str().ok_or("no document content")?;
        let mut edits = Vec::new();
        for comment in answered {
            let (_, rest) = comment.body.split_once("rewrite as ").ok_or("no rewrite")?;
            let replacement: String = rest.chars().take_while(|c| c.is_alphanumeric()).collect();
            let passage = comment.passage.ok_or("nothing quoted to rewrite")?;
            let offset = content.find(passage).ok_or("quoted passage not found")?;
            edits.push(json!({
                "range": { "offset": offset, "length": passage.len() },
                "replacement": replacement,
                "answers": [comment.id],
            }));
        }
        let delivered = client.call(
            "propose_changes",
            &json!({"doc": target, "revision": state["revision"], "edits": edits, "summary": "Address the comments"}),
        )?;
        if delivered["applied"].as_array().map(Vec::len) != Some(edits.len()) {
            return Err(format!("not every edit applied: {delivered}").into());
        }
    }

    for comment in &comments {
        let kind = if comment.body.contains("defend") {
            "defense"
        } else if comment.body.contains("then reply") {
            "reply"
        } else {
            continue;
        };
        client.call(
            "reply_to_comment",
            &json!({"comment_id": comment.id, "body": format!("Scripted {kind}."), "kind": kind}),
        )?;
    }

    emit(
        json!({"type":"result","subtype":"success","session_id":"address-fixture","is_error":false,"result":"Comments addressed"}),
    )
}

fn emit(event: Value) -> Result<(), Box<dyn std::error::Error>> {
    provider_contract::validate(provider_contract::Schema::ClaudeStreamEvent, &event)
        .map_err(|errors| errors.join("; "))?;
    println!("{event}");
    std::io::stdout().flush()?;
    Ok(())
}
