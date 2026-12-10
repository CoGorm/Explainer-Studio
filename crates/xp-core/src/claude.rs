//! Running Claude Code headless: the tool allow-list and readable lines from `stream-json`.

use serde_json::Value;

/// Tools allowed for headless `/explainer` and `/explainer-revise` runs (never `--bare`).
pub const ALLOWED_TOOLS: &str = "Read,Edit,Write,Glob,Grep,WebSearch,WebFetch,Agent,Bash(xp *),\
Bash(ffmpeg *),Bash(ffprobe *),Bash(mkdir -p workspace/*),Bash(cp -r *)";

/// Compact progress lines for one stream-json event.
pub fn describe(ev: &Value) -> Vec<String> {
    let who = if ev["parent_tool_use_id"].is_string() { "  sub" } else { "lead" };
    match ev["type"].as_str() {
        Some("system") if ev["subtype"] == "init" => {
            vec![format!("session started (model {})", ev["model"].as_str().unwrap_or("?"))]
        }
        Some("assistant") => {
            let blocks = ev["message"]["content"].as_array().cloned().unwrap_or_default();
            blocks
                .iter()
                .filter_map(|b| match b["type"].as_str() {
                    Some("text") => {
                        let text = b["text"].as_str()?.trim();
                        let first = text.lines().find(|l| !l.trim().is_empty())?;
                        Some(format!("[{who}] {}", truncate(first, 120)))
                    }
                    Some("tool_use") => {
                        let name = b["name"].as_str().unwrap_or("?");
                        Some(format!("[{who}] -> {name} {}", truncate(&tool_summary(name, &b["input"]), 100)))
                    }
                    _ => None,
                })
                .collect()
        }
        Some("user") => {
            let blocks = ev["message"]["content"].as_array().cloned().unwrap_or_default();
            blocks
                .iter()
                .filter(|b| b["type"] == "tool_result" && b["is_error"] == true)
                .map(|b| {
                    let text = block_text(&b["content"]);
                    format!("[{who}]    tool error: {}", truncate(text.lines().next().unwrap_or(""), 100))
                })
                .collect()
        }
        Some("result") => {
            let secs = ev["duration_ms"].as_f64().unwrap_or(0.0) / 1000.0;
            let cost = ev["total_cost_usd"].as_f64().map(|c| format!(", ${c:.2}")).unwrap_or_default();
            let turns = ev["num_turns"].as_u64().unwrap_or(0);
            let status = if ev["is_error"] == true { "failed" } else { "done" };
            vec![format!("{status} in {secs:.0} s, {turns} turns{cost}")]
        }
        _ => vec![],
    }
}

/// Text of a tool_result `content`: a string, or an array of `{type:"text", text}` blocks.
fn block_text(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(|i| i["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Texts of every tool_result block in a stream-json `user` event.
pub fn tool_result_texts(ev: &Value) -> Vec<String> {
    if ev["type"] != "user" {
        return vec![];
    }
    ev["message"]["content"]
        .as_array()
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b["type"] == "tool_result")
                .map(|b| block_text(&b["content"]))
                .collect()
        })
        .unwrap_or_default()
}

/// The most telling input field of a tool call.
fn tool_summary(name: &str, input: &Value) -> String {
    let key = match name {
        "Bash" => "command",
        "Read" | "Edit" | "Write" | "NotebookEdit" => "file_path",
        "Glob" | "Grep" => "pattern",
        "WebSearch" => "query",
        "WebFetch" => "url",
        "Agent" | "Task" => "description",
        _ => "",
    };
    input[key].as_str().map(|s| s.replace('\n', " ")).unwrap_or_default()
}

pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn describes_events() {
        let ev = json!({"type":"assistant","parent_tool_use_id":"t1","message":{"content":[
            {"type":"text","text":"\nWriting chapter 2\nmore"},
            {"type":"tool_use","name":"Bash","input":{"command":"xp validate tcp --json"}}]}});
        assert_eq!(describe(&ev), vec!["[  sub] Writing chapter 2", "[  sub] -> Bash xp validate tcp --json"]);
        let res = json!({"type":"result","duration_ms":61000,"num_turns":3,"total_cost_usd":1.5,"is_error":false});
        assert_eq!(describe(&res), vec!["done in 61 s, 3 turns, $1.50"]);
        assert!(describe(&json!({"type":"stream_event"})).is_empty());
    }

    #[test]
    fn extracts_tool_results() {
        let ev = json!({"type":"user","message":{"content":[
            {"type":"tool_result","content":"slug: abc\nXP-PROGRESS {\"stage\":\"S\"}"},
            {"type":"tool_result","content":[{"type":"text","text":"two"}]}]}});
        assert_eq!(tool_result_texts(&ev), vec!["slug: abc\nXP-PROGRESS {\"stage\":\"S\"}", "two"]);
        assert!(tool_result_texts(&json!({"type":"assistant"})).is_empty());
    }
}
