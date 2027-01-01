//! Stands in for Claude Code in tests. What it does depends on the message.
use std::io::{BufRead, Write, stdin, stdout};

use serde_json::{Value, json};

fn say(v: Value) {
    println!("{v}");
    let _ = stdout().flush();
}

fn text(t: &str) {
    say(
        json!({"type": "assistant", "session_id": "fake", "message": {"content": [{"type": "text", "text": t}]}}),
    );
}

fn done() {
    say(
        json!({"type": "result", "subtype": "success", "session_id": "fake", "is_error": false, "duration_ms": 5}),
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args == ["--version"] {
        return println!("0.0.0 (fake)");
    }
    let mut input = stdin().lock().lines().map_while(Result::ok).map(|l| {
        serde_json::from_str::<Value>(&l).expect("the host sent something that is not JSON")
    });
    while let Some(m) = input.next() {
        let content = &m["message"]["content"];
        let last = content
            .as_array()
            .and_then(|c| c.last())
            .cloned()
            .unwrap_or_default();
        let ask = last["text"].as_str().unwrap_or("").to_string();
        match ask.split_whitespace().next().unwrap_or("") {
            "args" => text(&json!(args).to_string()),
            "content" => text(&content.to_string()),
            "crash" => {
                eprintln!("the fake broke");
                std::process::exit(3);
            }
            "fail" => {
                say(
                    json!({"type": "result", "subtype": "success", "session_id": "fake", "is_error": true, "result": "Please run /login"}),
                );
                continue;
            }
            "slow" => {
                let stop = input.next().expect("closed while waiting for stop");
                assert_eq!(stop["request"]["subtype"], "interrupt");
                say(
                    json!({"type": "result", "subtype": "error_during_execution", "session_id": "fake", "is_error": true}),
                );
                continue;
            }
            "stubborn" => std::thread::sleep(std::time::Duration::from_secs(600)),
            word @ ("ask" | "question") => {
                let (tool, given) = if word == "ask" {
                    (
                        "Bash",
                        json!({"command": "touch x", "description": "Make a file"}),
                    )
                } else {
                    (
                        "AskUserQuestion",
                        json!({"questions": [{"question": "Tea?", "header": "Drink", "multiSelect": false,
                        "options": [{"label": "Yes", "description": ""}, {"label": "No", "description": ""}]}]}),
                    )
                };
                say(
                    json!({"type": "assistant", "session_id": "fake", "message": {"content": [{"type": "tool_use", "id": "t1", "name": tool, "input": given}]}}),
                );
                say(
                    json!({"type": "control_request", "request_id": "r1", "request": {"subtype": "can_use_tool", "tool_name": tool, "input": given, "tool_use_id": "t1",
                    "permission_suggestions": [
                        {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "touch *"}], "behavior": "allow", "destination": "localSettings"},
                        {"type": "setMode", "mode": "acceptEdits", "destination": "session"}]}}),
                );
                let reply = input.next().expect("closed while waiting for an answer");
                if reply["request"]["subtype"] == "interrupt" {
                    say(
                        json!({"type": "result", "subtype": "error_during_execution", "session_id": "fake", "is_error": true}),
                    );
                    continue;
                }
                text(&reply["response"]["response"].to_string());
            }
            _ => text(&format!("You said: {ask}")),
        }
        done();
    }
}
