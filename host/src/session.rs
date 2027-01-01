//! One task per session: owns its Claude process, its approvals and its state.
use std::{
    collections::{BTreeMap, HashSet},
    path::PathBuf,
    sync::Arc,
    time::Duration,
};

use anyhow::{Context, Result};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};
use tokio::{
    sync::mpsc,
    time::{Instant, sleep_until},
};

use crate::{
    claude::Claude,
    hub::Hub,
    protocol::{Decision, Level, Session, State},
    screen,
    store::File,
    util::cut,
};

/// How long Claude gets to stop politely.
const STOP_GRACE: Duration = Duration::from_secs(5);
/// An unused Claude process is closed and resumed when next needed.
const IDLE: Duration = Duration::from_secs(600);
/// Larger pictures are given to Claude as files only.
const MAX_INLINE_PICTURE: u64 = 3_500_000;

pub enum Command {
    Send {
        text: String,
        files: Vec<File>,
    },
    Answer {
        request: String,
        decision: Decision,
        answers: BTreeMap<String, String>,
    },
    Stop,
    /// The session is being removed.
    End,
}

struct Pending {
    input: Value,
    /// Claude's own rule for "allow for this session".
    rules: Option<Value>,
    /// The app to approve for this session.
    app: Option<String>,
}

pub struct Actor {
    hub: Arc<Hub>,
    row: Session,
    claude: Option<Claude>,
    pending: BTreeMap<String, Pending>,
    apps: HashSet<String>,
    kill_at: Option<Instant>,
    idle_at: Instant,
}

impl Actor {
    pub fn spawn(hub: Arc<Hub>, row: Session) -> mpsc::Sender<Command> {
        let (tx, rx) = mpsc::channel(32);
        let actor = Self {
            hub,
            row,
            claude: None,
            pending: BTreeMap::new(),
            apps: HashSet::new(),
            kill_at: None,
            idle_at: Instant::now() + IDLE,
        };
        tokio::spawn(actor.run(rx));
        tx
    }

    async fn run(mut self, mut rx: mpsc::Receiver<Command>) {
        loop {
            let busy = matches!(self.row.state, State::Working | State::Waiting);
            tokio::select! {
                cmd = rx.recv() => match cmd {
                    None | Some(Command::End) => break,
                    Some(cmd) => {
                        if let Err(e) = self.command(cmd).await {
                            self.fail(&format!("{e:#}")).await;
                        }
                    }
                },
                line = async { match &mut self.claude {
                    Some(c) => c.read().await,
                    None => std::future::pending().await,
                }} => match line {
                    Some(v) => if let Err(e) = self.receive(v).await {
                        self.fail(&format!("{e:#}")).await;
                    },
                    None => self.exited(busy).await,
                },
                () = sleep_until(self.kill_at.unwrap_or_else(Instant::now)), if self.kill_at.is_some() => {
                    self.kill_at = None;
                    self.close().await;
                    self.set(State::Stopped);
                }
                () = sleep_until(self.idle_at), if self.claude.is_some() && !busy && self.kill_at.is_none() => self.close().await,
            }
        }
        self.close().await;
    }

    fn log(&self, data: Value) {
        self.hub.log(&self.row.id, data);
    }

    fn set(&mut self, state: State) {
        self.row.state = state;
        self.hub.update(&mut self.row);
    }

    async fn close(&mut self) {
        self.expire();
        if let Some(c) = self.claude.take() {
            c.kill().await;
        }
    }

    async fn fail(&mut self, why: &str) {
        self.log(json!({"kind": "error", "text": cut(why, 2000)}));
        self.close().await;
        self.kill_at = None;
        self.set(State::Failed);
    }

    /// Claude ended by itself.
    async fn exited(&mut self, busy: bool) {
        let why = match &mut self.claude {
            Some(c) => c.errors().await,
            None => String::new(),
        };
        if self.kill_at.take().is_some() {
            self.close().await;
            self.set(State::Stopped);
        } else if busy {
            let why = if why.is_empty() {
                "Claude Code stopped unexpectedly.".into()
            } else {
                why
            };
            self.fail(&why).await;
        } else {
            self.close().await;
        }
    }

    /// Requests nobody can answer any more.
    fn expire(&mut self) {
        for request in std::mem::take(&mut self.pending).into_keys() {
            self.log(json!({"kind": "answered", "request": request, "decision": "expired"}));
        }
    }

    async fn command(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::Send { text, files } => self.send(text, files).await,
            Command::Answer {
                request,
                decision,
                answers,
            } => self.answer(request, decision, answers).await,
            Command::Stop => {
                if let Some(c) = &mut self.claude
                    && matches!(self.row.state, State::Working | State::Waiting)
                {
                    self.kill_at = Some(Instant::now() + STOP_GRACE);
                    let _ = c.interrupt().await;
                    self.expire();
                } else if matches!(self.row.state, State::Working | State::Waiting) {
                    self.set(State::Stopped);
                }
                Ok(())
            }
            Command::End => Ok(()),
        }
    }

    async fn send(&mut self, text: String, files: Vec<File>) -> Result<()> {
        // A message sent just after Stop starts afresh instead of racing it.
        if self.kill_at.take().is_some() {
            self.close().await;
        }
        let inbox = self.hub.inbox(&self.row.id)?;
        let mut content = vec![];
        let mut paths = String::new();
        for f in &files {
            let path = self.hub.claim(f, &self.row.id)?;
            paths += &format!("\n- {}", path.display());
            if f.size <= MAX_INLINE_PICTURE {
                let bytes = tokio::fs::read(&path).await?;
                if let Some(kind) = picture(&bytes) {
                    content.push(json!({"type": "image", "source": {
                        "type": "base64", "media_type": kind, "data": STANDARD.encode(bytes)}}));
                }
            }
        }
        let mut full = text.clone();
        if !files.is_empty() {
            full += &format!("\n\nAttached files, saved on this computer:{paths}");
        }
        content.push(json!({"type": "text", "text": full}));
        let names: Vec<_> = files
            .iter()
            .map(|f| json!({"name": f.name, "size": f.size}))
            .collect();
        self.log(json!({"kind": "user", "text": text, "files": names}));
        self.set(State::Working);
        if self.claude.is_none() {
            let program = self.hub.claude.as_deref().context(
                "Claude Code was not found on this computer. Install it, run `claude` once to sign in, then start AgenticRemote again.",
            )?;
            let desktop = self.row.apps.then(|| screen::server(&inbox)).flatten();
            self.claude = Some(Claude::start(program, &self.row, &inbox, desktop)?);
        }
        let claude = self.claude.as_mut().context("Claude Code is not running")?;
        claude.say(content.into()).await
    }

    async fn answer(
        &mut self,
        request: String,
        decision: Decision,
        answers: BTreeMap<String, String>,
    ) -> Result<()> {
        let Some(p) = self.pending.remove(&request) else {
            return Ok(()); // Already answered, perhaps from another device.
        };
        let Some(claude) = &mut self.claude else {
            return Ok(());
        };
        let mut response = match decision {
            Decision::Deny => {
                json!({"behavior": "deny", "message": "The user said no. Do not try another way to do the same thing. Ask what they would like instead."})
            }
            _ => {
                let mut input = p.input;
                if !answers.is_empty() {
                    input["answers"] = json!(answers);
                }
                json!({"behavior": "allow", "updatedInput": input})
            }
        };
        if decision == Decision::Session {
            if let Some(rules) = p.rules {
                response["updatedPermissions"] = rules;
            }
            self.apps.extend(p.app);
        }
        claude.answer(&request, response).await?;
        self.log(json!({"kind": "answered", "request": request, "decision": decision, "answers": answers}));
        if self.pending.is_empty() {
            self.set(State::Working);
        }
        Ok(())
    }

    async fn receive(&mut self, v: Value) -> Result<()> {
        if let Some(id) = v["session_id"].as_str()
            && self.row.claude_id.as_deref() != Some(id)
        {
            self.row.claude_id = Some(id.into());
            self.hub.update(&mut self.row);
        }
        match v["type"].as_str().unwrap_or("") {
            "assistant" => {
                // It can carry on by itself, for example when a background command ends.
                if !matches!(self.row.state, State::Working | State::Waiting)
                    && self.kill_at.is_none()
                {
                    self.set(State::Working);
                }
                let helper = !v["parent_tool_use_id"].is_null();
                for part in v["message"]["content"].as_array().into_iter().flatten() {
                    self.spoke(part, helper);
                }
            }
            "user" => {
                for part in v["message"]["content"].as_array().into_iter().flatten() {
                    if part["type"] == "tool_result" {
                        self.log(json!({"kind": "result", "tool_id": part["tool_use_id"],
                            "ok": part["is_error"] != true, "text": cut(&plain(&part["content"]), 4000)}));
                    }
                }
            }
            "control_request" if v["request"]["subtype"] == "can_use_tool" => {
                let id = v["request_id"].as_str().context("request without an id")?;
                self.asked(id.into(), &v["request"]).await?;
            }
            "control_cancel_request" => {
                if let Some(id) = v["request_id"].as_str()
                    && self.pending.remove(id).is_some()
                {
                    self.log(json!({"kind": "answered", "request": id, "decision": "expired"}));
                }
            }
            "result" => {
                self.expire();
                self.idle_at = Instant::now() + IDLE;
                if self.kill_at.take().is_some() {
                    self.set(State::Stopped);
                } else if v["is_error"] == true || v["subtype"] != "success" {
                    let why = v["result"]
                        .as_str()
                        .or(v["errors"][0].as_str())
                        .unwrap_or("Claude could not finish.");
                    self.log(json!({"kind": "error", "text": cut(why, 2000)}));
                    self.set(State::Failed);
                } else {
                    self.log(json!({"kind": "finished", "ms": v["duration_ms"]}));
                    self.set(State::Done);
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn spoke(&self, part: &Value, helper: bool) {
        match part["type"].as_str() {
            Some("text") if !helper => {
                let text = part["text"].as_str().unwrap_or("").trim();
                if !text.is_empty() {
                    self.log(json!({"kind": "text", "text": text}));
                }
            }
            Some("tool_use") => {
                let name = part["name"].as_str().unwrap_or("");
                if !matches!(name, "AskUserQuestion" | "ToolSearch") {
                    let mut e = describe(name, &part["input"]);
                    e["kind"] = "tool".into();
                    e["tool_id"] = part["id"].clone();
                    self.log(e);
                }
            }
            _ => {}
        }
    }

    /// Claude wants to do something.
    async fn asked(&mut self, id: String, r: &Value) -> Result<()> {
        let name = r["tool_name"].as_str().unwrap_or("");
        let mut input = r["input"].clone();
        if self.kill_at.is_some() {
            let claude = self.claude.as_mut().context("Claude Code is not running")?;
            return claude
                .answer(
                    &id,
                    json!({"behavior": "deny", "message": "The user pressed Stop."}),
                )
                .await;
        }
        if name == "AskUserQuestion" {
            self.log(json!({"kind": "question", "request": id, "questions": input["questions"]}));
            self.pending.insert(
                id,
                Pending {
                    input,
                    rules: None,
                    app: None,
                },
            );
            self.set(State::Waiting);
            return Ok(());
        }
        let mut allow = self.row.level == Level::Full;
        let mut app = None;
        if let Some(tool) = name.strip_prefix(screen::PREFIX) {
            if screen::only_looks(tool) {
                allow = true;
            } else {
                match screen::target(tool, &input).await {
                    Ok(a) => {
                        allow |= self.apps.contains(&a);
                        // The tool checks again that this is still the app.
                        input["app"] = a.as_str().into();
                        app = Some(a);
                    }
                    Err(e) => {
                        let claude = self.claude.as_mut().context("Claude Code is not running")?;
                        return claude
                            .answer(
                                &id,
                                json!({"behavior": "deny", "message": format!("{e:#}")}),
                            )
                            .await;
                    }
                }
            }
        }
        if allow {
            let claude = self.claude.as_mut().context("Claude Code is not running")?;
            return claude
                .answer(&id, json!({"behavior": "allow", "updatedInput": input}))
                .await;
        }
        let rules = session_rules(&r["permission_suggestions"]);
        let mut e = describe(name, &r["input"]);
        e["kind"] = "approval".into();
        e["request"] = id.as_str().into();
        e["tool_id"] = r["tool_use_id"].clone();
        e["why"] = r["description"].as_str().unwrap_or("").into();
        e["app"] = json!(app);
        e["session_rule"] = match (&app, &rules) {
            (Some(_), _) => json!([]),
            (None, Some(r)) => r[0]["rules"]
                .as_array()
                .into_iter()
                .flatten()
                .map(rule_text)
                .collect(),
            _ => Value::Null,
        };
        self.log(e);
        self.pending.insert(id, Pending { input, rules, app });
        self.set(State::Waiting);
        Ok(())
    }
}

/// Only the "allow this" rules from Claude's suggestions, and only for this
/// session. The suggestions can also switch on automatic editing or write to
/// the project's settings, which the user has not been shown.
fn session_rules(suggestions: &Value) -> Option<Value> {
    let rules: Vec<Value> = suggestions
        .as_array()?
        .iter()
        .filter(|s| s["type"] == "addRules" && s["behavior"] == "allow")
        .flat_map(|s| s["rules"].as_array().cloned().unwrap_or_default())
        .collect();
    (!rules.is_empty())
        .then(|| json!([{"type": "addRules", "rules": rules, "behavior": "allow", "destination": "session"}]))
}

fn rule_text(rule: &Value) -> Value {
    match rule["ruleContent"].as_str() {
        Some(c) => c.into(),
        None => rule["toolName"].clone(),
    }
}

/// What a tool call does, for the activity list and the approval card.
fn describe(name: &str, input: &Value) -> Value {
    let text = |k: &str| input[k].as_str().unwrap_or("").to_string();
    let (detail, preview) = match name {
        "Bash" | "PowerShell" => (text("command"), String::new()),
        "Write" => (text("file_path"), text("content")),
        "Edit" => {
            let mark =
                |s: String, m: &str| s.lines().map(|l| format!("{m} {l}\n")).collect::<String>();
            (
                text("file_path"),
                mark(text("old_string"), "-") + &mark(text("new_string"), "+"),
            )
        }
        "Read" | "NotebookEdit" => (text("file_path") + &text("notebook_path"), String::new()),
        "Glob" | "Grep" => (text("pattern"), String::new()),
        "WebFetch" => (text("url"), String::new()),
        "WebSearch" => (text("query"), String::new()),
        "Task" | "Agent" => (text("description"), String::new()),
        _ if name.starts_with(screen::PREFIX) => {
            let what = ["name", "path", "text", "key", "title", "direction"];
            let what = what.iter().map(|k| text(k)).find(|t| !t.is_empty());
            let typed = if input["name"].is_string() {
                text("text")
            } else {
                String::new()
            };
            let place = || {
                input["x"]
                    .as_i64()
                    .zip(input["y"].as_i64())
                    .map(|(x, y)| format!("{x}, {y}"))
            };
            (what.or_else(place).unwrap_or_default(), typed)
        }
        _ => {
            let all = serde_json::to_string_pretty(input).unwrap_or_default();
            (if all == "{}" { String::new() } else { all }, String::new())
        }
    };
    json!({"tool": name, "detail": cut(&detail, 20_000), "preview": cut(&preview, 20_000)})
}

fn plain(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts
            .iter()
            .map(|p| p["text"].as_str().unwrap_or("[picture]"))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

fn picture(b: &[u8]) -> Option<&'static str> {
    Some(match b {
        [0x89, b'P', b'N', b'G', ..] => "image/png",
        [0xff, 0xd8, 0xff, ..] => "image/jpeg",
        [b'G', b'I', b'F', b'8', ..] => "image/gif",
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => "image/webp",
        _ => return None,
    })
}

/// Files that let a folder change what Claude runs, or what it is told.
pub fn folder_settings(folder: &std::path::Path) -> Vec<String> {
    let mut found = vec![];
    for dir in folder.ancestors() {
        for name in [".claude", ".mcp.json", "CLAUDE.md", "CLAUDE.local.md"] {
            let p: PathBuf = dir.join(name);
            // ~/.claude holds the user's own settings, not a project's.
            if p.exists() && !(name == ".claude" && dir == crate::util::home()) {
                found.push(p.display().to_string());
            }
        }
        if dir.join(".git").exists() || dir == crate::util::home() {
            break;
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_rules_leave_out_everything_the_card_does_not_show() {
        let s = json!([
            {"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "mkdir one *"}], "behavior": "allow", "destination": "localSettings"},
            {"type": "addDirectories", "directories": ["/"], "destination": "session"},
            {"type": "setMode", "mode": "acceptEdits", "destination": "session"}]);
        let got = session_rules(&s).unwrap();
        assert_eq!(
            got,
            json!([{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "mkdir one *"}],
            "behavior": "allow", "destination": "session"}])
        );
        assert!(session_rules(&json!([{"type": "setMode", "mode": "acceptEdits"}])).is_none());
        assert!(session_rules(&Value::Null).is_none());
    }

    #[test]
    fn edits_show_both_sides() {
        let d = describe(
            "Edit",
            &json!({"file_path": "a.txt", "old_string": "x\ny", "new_string": "z"}),
        );
        assert_eq!(d["preview"], "- x\n- y\n+ z\n");
    }

    #[test]
    fn every_screen_action_says_what_it_will_do() {
        for (tool, input, want) in [
            ("press_key", json!({"key": "ctrl+s"}), "ctrl+s"),
            ("click_at", json!({"x": 3, "y": 4}), "3, 4"),
            ("focus_window", json!({"title": "Files"}), "Files"),
            ("click", json!({"name": "Save"}), "Save"),
        ] {
            assert_eq!(
                describe(&format!("{}{tool}", screen::PREFIX), &input)["detail"],
                want
            );
        }
    }
}
