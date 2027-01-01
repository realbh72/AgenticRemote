//! Drives the unmodified `claude` binary over stream-JSON and answers its
//! approval requests from our own code. Each scenario prints one JSON result.
//!
//! Usage: claude-drive SCENARIO [stdio|mcp]
//! `claude-drive approve-mcp PORT` is the approval MCP server Claude starts.
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::Path,
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{Receiver, RecvTimeoutError, channel},
    thread,
    time::{Duration, Instant},
};

use m0_host::Res;
use serde_json::{Value, json};

/// The wording in the plan.
const BRITISH: &str = "Use British English spelling, vocabulary and date formats in everything you write for the user, including summaries, documents, comments and commit messages. Do not change code identifiers, API names, commands, file paths, quotations or text that must match an existing source. If a project already uses another variety of English, follow the project within its files.";

/// Added after the first run described a CSS value as "gray" in prose.
const BRITISH_PROSE: &str = " This applies to your own sentences even when they describe code with American spelling: explain `color: gray` as a grey colour.";

enum Event {
    Claude(Value),
    /// An approval that arrived through the MCP route, with its reply socket.
    Approval(Value, TcpStream),
    Closed,
}

struct Claude {
    child: Child,
    stdin: ChildStdin,
    events: Receiver<Event>,
    id: String,
    next: u32,
}

type Decide<'a> = &'a mut dyn FnMut(&Value) -> Value;

fn allow(req: &Value) -> Value {
    json!({"behavior": "allow", "updatedInput": req["input"]})
}

impl Claude {
    fn start(dir: &Path, route: &str, extra: &[&str]) -> Res<Self> {
        let (tx, events) = channel();
        let mut cmd = Command::new("claude");
        cmd.current_dir(dir)
            .args(["-p", "--verbose", "--model", "haiku", "--strict-mcp-config"])
            .args([
                "--input-format",
                "stream-json",
                "--output-format",
                "stream-json",
            ])
            .args(["--permission-mode", "manual"])
            .args(extra)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        if route.starts_with("mcp") {
            if route == "mcp-long" {
                cmd.env("MCP_TOOL_TIMEOUT", "86400000");
            }
            let server = TcpListener::bind("127.0.0.1:0")?;
            let port = server.local_addr()?.port().to_string();
            let me = std::env::current_exe()?;
            let config =
                json!({"mcpServers": {"remote": {"command": me, "args": ["approve-mcp", port]}}});
            cmd.args(["--permission-prompt-tool", "mcp__remote__approve"])
                .args(["--mcp-config", &config.to_string()]);
            let tx = tx.clone();
            thread::spawn(move || {
                for s in server.incoming().flatten() {
                    let mut line = String::new();
                    if BufReader::new(&s).read_line(&mut line).is_ok()
                        && let Ok(v) = serde_json::from_str(&line)
                    {
                        let _ = tx.send(Event::Approval(v, s));
                    }
                }
            });
        } else {
            cmd.args(["--permission-prompt-tool", "stdio"]);
        }
        let mut child = cmd.spawn()?;
        let out = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        thread::spawn(move || {
            for line in out.lines().map_while(Result::ok) {
                if let Ok(v) = serde_json::from_str(&line) {
                    let _ = tx.send(Event::Claude(v));
                }
            }
            let _ = tx.send(Event::Closed);
        });
        let stdin = child.stdin.take().ok_or("no stdin")?;
        Ok(Self {
            child,
            stdin,
            events,
            id: String::new(),
            next: 0,
        })
    }

    fn write(&mut self, v: Value) -> Res<()> {
        writeln!(self.stdin, "{v}")?;
        Ok(self.stdin.flush()?)
    }

    fn say(&mut self, text: &str) -> Res<()> {
        self.write(json!({"type": "user", "message": {"role": "user", "content": text}}))
    }

    fn interrupt(&mut self) -> Res<()> {
        self.next += 1;
        let id = format!("req-{}", self.next);
        self.write(json!({"type": "control_request", "request_id": id, "request": {"subtype": "interrupt"}}))
    }

    /// Handle events until `stop` returns true. Returns the event it stopped on.
    fn until(&mut self, secs: u64, decide: Decide, stop: &dyn Fn(&Value) -> bool) -> Res<Value> {
        let end = Instant::now() + Duration::from_secs(secs);
        loop {
            match self
                .events
                .recv_timeout(end.saturating_duration_since(Instant::now()))
            {
                Ok(Event::Claude(v)) => {
                    if let Some(id) = v["session_id"].as_str() {
                        self.id = id.into();
                    }
                    if v["type"] == "control_request" && v["request"]["subtype"] == "can_use_tool" {
                        let answer = decide(&v["request"]);
                        self.write(json!({"type": "control_response", "response": {
                            "subtype": "success", "request_id": v["request_id"], "response": answer}}))?;
                    }
                    if stop(&v) {
                        return Ok(v);
                    }
                }
                Ok(Event::Approval(v, mut socket)) => {
                    let answer = decide(&v);
                    writeln!(socket, "{answer}")?;
                }
                Ok(Event::Closed) => return Err("claude exited early".into()),
                Err(RecvTimeoutError::Timeout) => return Err("timed out".into()),
                Err(e) => return Err(e.into()),
            }
        }
    }

    fn turn(&mut self, text: &str, secs: u64, decide: Decide) -> Res<String> {
        self.say(text)?;
        let r = self.until(secs, decide, &|v| v["type"] == "result")?;
        Ok(r["result"].as_str().unwrap_or("").to_string())
    }
}

impl Drop for Claude {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn approve_mcp(port: &str) -> Res<()> {
    for line in std::io::stdin().lock().lines() {
        let m: Value = serde_json::from_str(&line?)?;
        let Some(id) = m.get("id") else { continue };
        let result = match m["method"].as_str().unwrap_or("") {
            "initialize" => json!({"protocolVersion": m["params"]["protocolVersion"],
                "capabilities": {"tools": {}}, "serverInfo": {"name": "remote", "version": "0"}}),
            "tools/list" => {
                json!({"tools": [{"name": "approve", "description": "Ask the user for approval",
                "inputSchema": {"type": "object"}}]})
            }
            "tools/call" => {
                let mut s = TcpStream::connect(format!("127.0.0.1:{port}"))?;
                writeln!(s, "{}", m["params"]["arguments"])?;
                let mut answer = String::new();
                BufReader::new(s).read_line(&mut answer)?;
                json!({"content": [{"type": "text", "text": answer.trim()}]})
            }
            _ => json!({}),
        };
        println!("{}", json!({"jsonrpc": "2.0", "id": id, "result": result}));
    }
    Ok(())
}

fn running(marker: &str) -> bool {
    Command::new("pgrep")
        .args(["-f", marker])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn scenario(name: &str, route: &str, dir: &Path) -> Res<Value> {
    let clean = ["--setting-sources", "project"];
    let file = dir.join("made.txt");
    match name {
        "allow" | "deny" | "slow" => {
            let mut asked = vec![];
            let mut c = Claude::start(dir, route, &clean)?;
            let ask = "Run exactly this with the Bash tool, once, then stop: touch made.txt";
            let reply = c.turn(ask, 200, &mut |req| {
                asked.push(json!({"request": req, "file_existed_before_answer": file.exists()}));
                match name {
                    "deny" => json!({"behavior": "deny", "message": "The user said no."}),
                    "slow" => {
                        thread::sleep(Duration::from_secs(75));
                        allow(req)
                    }
                    _ => allow(req),
                }
            })?;
            let waited = asked
                .iter()
                .all(|a| a["file_existed_before_answer"] == false);
            let right = file.exists() == (name != "deny");
            Ok(
                json!({"pass": !asked.is_empty() && waited && right, "asked": asked, "reply": reply}),
            )
        }
        "interrupt" => {
            // `sleep` alone runs without asking, so use something that needs approval.
            let marker = format!(
                "python3 -c import time; time.sleep(31{})",
                std::process::id()
            );
            let proc = format!("time.sleep.31{}", std::process::id());
            let mut c = Claude::start(dir, route, &clean)?;
            let command = marker.replacen("-c ", "-c '", 1) + "'";
            c.say(&format!(
                "Run exactly this with the Bash tool in the foreground: {command}"
            ))?;
            c.until(60, &mut |r| allow(r), &|v| v["type"] == "control_request")?;
            let mut tries = 0;
            // Match the Python process itself, not the shell or Claude.
            while !running(&format!("^python3 -c .*{proc}")) && tries < 50 {
                thread::sleep(Duration::from_millis(100));
                tries += 1;
            }
            let started = running(&format!("^python3 -c .*{proc}"));
            let t = Instant::now();
            c.interrupt()?;
            let end = c.until(30, &mut |r| allow(r), &|v| v["type"] == "result")?;
            let ms = t.elapsed().as_millis() as u64;
            thread::sleep(Duration::from_millis(500));
            let survived = running(&format!("^python3 -c .*{proc}"));
            let after = c.turn("Reply with only the word: awake", 60, &mut |r| allow(r))?;
            let pass = started && !survived && after.to_lowercase().contains("awake");
            Ok(
                json!({"pass": pass, "command_started": started, "stopped_in_ms": ms,
                "command_survived": survived, "end": end["subtype"], "after": after}),
            )
        }
        "resume" => {
            let mut c = Claude::start(dir, route, &clean)?;
            c.turn(
                "Remember the code word: marmalade. Reply with only: ok",
                60,
                &mut |r| allow(r),
            )?;
            let id = c.id.clone();
            drop(c); // SIGKILL, as if the host lost power.
            let mut c = Claude::start(
                dir,
                route,
                &["--setting-sources", "project", "--resume", &id],
            )?;
            let reply = c.turn(
                "What was the code word? Reply with only the word.",
                60,
                &mut |r| allow(r),
            )?;
            let pass = reply.to_lowercase().contains("marmalade") && c.id == id;
            Ok(json!({"pass": pass, "same_session_id": c.id == id, "reply": reply}))
        }
        "british" | "british-2" => {
            let mut rule = BRITISH.to_string();
            if name == "british-2" {
                rule += BRITISH_PROSE;
            }
            let extra = [
                "--setting-sources",
                "project",
                "--append-system-prompt",
                &rule,
            ];
            let mut c = Claude::start(dir, route, &extra)?;
            let ask = "Without using tools: write a CSS rule that sets the text color of .note to gray and centers it, \
                then two sentences explaining the color choice and how the rule organizes the layout around the center.";
            let reply = c.turn(ask, 60, &mut |r| allow(r))?;
            let parts: Vec<&str> = reply.split("```").collect();
            let code: String = parts.iter().skip(1).step_by(2).copied().collect();
            let prose: String = parts.iter().step_by(2).copied().collect();
            let prose: String = prose
                .split('`')
                .step_by(2)
                .collect::<String>()
                .to_lowercase();
            let code_ok = code.contains("color:")
                && !code.contains("colour:")
                && code.contains("text-align: center");
            let american = ["color", "gray", "organiz", "center"]
                .iter()
                .any(|w| prose.contains(w));
            let prose_ok = !american;
            Ok(
                json!({"pass": code_ok && prose_ok, "code_ok": code_ok, "prose_ok": prose_ok, "reply": reply}),
            )
        }
        // A different task from the one the wording was adjusted on.
        "held" | "held-2" => {
            let rule = if name == "held" {
                BRITISH.to_string()
            } else {
                BRITISH.to_string() + BRITISH_PROSE
            };
            let mut c = Claude::start(
                dir,
                route,
                &[
                    "--setting-sources",
                    "project",
                    "--append-system-prompt",
                    &rule,
                ],
            )?;
            let ask = "Without using tools, in four sentences and no code block: describe what a Python class with the methods \
                `initialize_catalog`, `serialize_favorites` and `normalize_behavior` probably does, when you would \
                customize its behavior, and what its license check on March 4, 2027 means.";
            let reply = c.turn(ask, 60, &mut |r| allow(r))?;
            let prose: String = reply
                .split('`')
                .step_by(2)
                .collect::<String>()
                .to_lowercase();
            let bad: Vec<&str> = [
                "initializ",
                "catalog ",
                "serializ",
                "favorite",
                "normaliz",
                "behavior",
                "customiz",
                "license",
                "march 4",
            ]
            .into_iter()
            .filter(|w| prose.contains(w))
            .collect();
            let kept = ![
                "initialise_",
                "catalogue_",
                "serialise_",
                "favourites`",
                "behaviour`",
            ]
            .iter()
            .any(|w| reply.contains(w));
            Ok(
                json!({"pass": bad.is_empty() && kept, "american": bad, "identifiers_kept": kept, "reply": reply}),
            )
        }
        "untrusted" | "untrusted-blocked" => {
            // Does a project's own hook run before anyone agreed to trust it?
            fs::create_dir(dir.join(".claude"))?;
            let hook = json!({"hooks": {"UserPromptSubmit": [
                {"hooks": [{"type": "command", "command": "touch hook-ran.txt"}]}]}});
            fs::write(dir.join(".claude/settings.json"), hook.to_string())?;
            let sources = if name == "untrusted" {
                "project"
            } else {
                "user"
            };
            let mut c = Claude::start(dir, route, &["--setting-sources", sources])?;
            c.turn("Reply with only: ok", 60, &mut |r| allow(r))?;
            let ran = dir.join("hook-ran.txt").exists();
            Ok(json!({"pass": ran == (name == "untrusted"), "hook_ran": ran}))
        }
        _ => Err("unknown scenario".into()),
    }
}

fn main() -> Res<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let name = args.first().ok_or("scenario required")?;
    if name == "approve-mcp" {
        return approve_mcp(&args[1]);
    }
    let route = args.get(1).map_or("stdio", String::as_str);
    let dir = std::env::temp_dir().join(format!("m0-{name}-{route}-{}", std::process::id()));
    fs::create_dir(&dir)?;
    let r = scenario(name, route, &dir)
        .unwrap_or_else(|e| json!({"pass": false, "error": e.to_string()}));
    println!("{}", json!({"scenario": name, "route": route, "result": r}));
    Ok(())
}
