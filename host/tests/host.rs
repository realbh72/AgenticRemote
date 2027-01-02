//! Runs the real program with a stand-in for Claude Code, over real sockets.
use std::{
    net::TcpStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::atomic::{AtomicU32, Ordering},
    thread::sleep,
    time::{Duration, Instant},
};

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio_tungstenite::tungstenite::{Message, WebSocket, connect, stream::MaybeTlsStream};

static NEXT: AtomicU32 = AtomicU32::new(0);

struct Host {
    child: Child,
    dir: PathBuf,
    port: u16,
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn program() -> Command {
    Command::new(env!("CARGO_BIN_EXE_agenticremote"))
}

fn fake() -> PathBuf {
    let name = format!("fake_claude{}", std::env::consts::EXE_SUFFIX);
    Path::new(env!("CARGO_BIN_EXE_agenticremote"))
        .with_file_name("examples")
        .join(name)
}

fn launch(dir: &Path, port: u16) -> Child {
    // A relative path, because tasks run in other folders and must still find it.
    launch_with(dir, port, &Path::new(".").join(fake().file_name().unwrap()))
}

fn launch_with(dir: &Path, port: u16, claude: &Path) -> Child {
    let mut child = program()
        .arg("serve")
        .arg("--data")
        .arg(dir.join("data"))
        .arg("--claude")
        .arg(claude)
        .args(["--port", &port.to_string()])
        .current_dir(fake().parent().unwrap())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(child.try_wait().unwrap().is_none(), "the host stopped");
        assert!(Instant::now() < end, "the host did not start");
        sleep(Duration::from_millis(50));
    }
    child
}

fn start() -> Host {
    let dir = std::env::temp_dir().join(format!(
        "agenticremote-test-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir_all(dir.join("work")).unwrap();
    // Below the range used for outgoing connections. Inside it, another program
    // can take the port first, or a connection can even reach itself.
    let port = (0..)
        .map(|_| {
            20_000
                + ((std::process::id() * 31 + NEXT.fetch_add(1, Ordering::Relaxed)) % 10_000) as u16
        })
        // Not by listening on it: programs that other tests start at that moment
        // would keep it open briefly, and then look like a host that is ready.
        .find(|p| TcpStream::connect(("127.0.0.1", *p)).is_err())
        .unwrap();
    Host {
        child: launch(&dir, port),
        dir,
        port,
    }
}

impl Host {
    fn post(&self, path: &str, token: &str, body: &[u8]) -> (u16, Value) {
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .build()
            .into();
        let mut r = agent
            .post(format!("http://127.0.0.1:{}{path}", self.port))
            .header("authorization", format!("Bearer {token}"))
            .header("content-type", "application/json")
            .send(body)
            .unwrap();
        let text = r.body_mut().read_to_string().unwrap();
        (
            r.status().as_u16(),
            serde_json::from_str(&text).unwrap_or_default(),
        )
    }

    fn code(&self) -> String {
        let out = program()
            .arg("pair")
            .arg("--data")
            .arg(self.dir.join("data"))
            .output()
            .unwrap();
        let out = String::from_utf8(out.stdout).unwrap();
        out.lines()
            .find_map(|l| l.trim().strip_prefix("Code:"))
            .unwrap()
            .trim()
            .into()
    }

    fn pair(&self, code: &str) -> (u16, Value) {
        self.post(
            "/v1/pair",
            "",
            json!({"code": code, "name": "Test"}).to_string().as_bytes(),
        )
    }

    fn token(&self) -> String {
        self.pair(&self.code()).1["token"].as_str().unwrap().into()
    }

    fn upload(&self, token: &str, name: &str, bytes: &[u8]) -> (u16, Value) {
        let sum: String = Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        self.post(&format!("/v1/files?name={name}&sha256={sum}"), token, bytes)
    }

    fn connect(&self, token: &str) -> Link {
        let (mut socket, _) = connect(format!("ws://127.0.0.1:{}/v1/live", self.port)).unwrap();
        if let MaybeTlsStream::Plain(s) = socket.get_mut() {
            s.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        }
        let mut link = Link {
            socket,
            welcome: Value::Null,
        };
        link.send(json!({"type": "hello", "token": token}));
        link.welcome = link.next();
        link
    }

    fn work(&self) -> String {
        self.dir.join("work").display().to_string()
    }

    fn begin(&self, link: &mut Link, id: &str, text: &str, more: Value) {
        let mut m =
            json!({"type": "start", "id": id, "text": text, "folder": self.work(), "level": "ask"});
        m.as_object_mut()
            .unwrap()
            .extend(more.as_object().cloned().unwrap_or_default());
        link.send(m);
    }
}

struct Link {
    socket: WebSocket<MaybeTlsStream<std::net::TcpStream>>,
    welcome: Value,
}

impl Link {
    fn send(&mut self, v: Value) {
        self.socket.send(Message::text(v.to_string())).unwrap();
    }

    fn next(&mut self) -> Value {
        loop {
            match self.socket.read().expect("no message in time") {
                Message::Text(t) => return serde_json::from_str(&t).unwrap(),
                Message::Close(_) => panic!("closed"),
                _ => {}
            }
        }
    }

    fn until(&mut self, what: impl Fn(&Value) -> bool) -> Value {
        loop {
            let v = self.next();
            if what(&v) {
                return v;
            }
        }
    }

    fn state(&mut self, state: &str) {
        self.until(|v| v["type"] == "session" && v["session"]["state"] == state);
    }

    fn kind(&mut self, kind: &str) -> Value {
        self.until(|v| v["type"] == "event" && v["data"]["kind"] == kind)["data"].clone()
    }

    fn history(&mut self, session: &str, after: i64) -> Vec<Value> {
        self.send(json!({"type": "open", "session": session, "after": after}));
        self.until(|v| v["type"] == "events")["events"]
            .as_array()
            .unwrap()
            .clone()
    }
}

#[test]
fn codes_work_once_and_strangers_are_refused() {
    let h = start();
    let code = h.code();
    let (status, paired) = h.pair(&code.to_lowercase());
    assert_eq!(status, 200);
    assert_eq!(h.pair(&code).0, 403, "a code must only work once");
    assert_eq!(h.connect("wrong").welcome["code"], "not_paired");
    assert_eq!(h.upload("wrong", "a.txt", b"x").0, 401);
    assert_eq!(
        h.connect(paired["token"].as_str().unwrap()).welcome["type"],
        "welcome"
    );
    // Guessing cancels the codes that are still open.
    let open = h.code();
    for _ in 0..10 {
        assert_eq!(h.pair("AAAA-AAAA").0, 403);
    }
    assert_eq!(h.pair(&open).0, 403);
}

#[test]
fn a_revoked_device_is_cut_off() {
    let h = start();
    let (one, two) = (h.token(), h.token());
    let (mut a, mut b) = (h.connect(&one), h.connect(&two));
    b.send(json!({"type": "revoke", "device": a.welcome["device"]}));
    assert_eq!(a.until(|v| v["type"] == "problem")["code"], "not_paired");
    assert_eq!(h.connect(&one).welcome["code"], "not_paired");
    assert_eq!(
        b.until(|v| v["type"] == "devices")["devices"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn approvals_reach_claude_as_given() {
    let h = start();
    let mut l = h.connect(&h.token());
    for (id, decision, want) in [
        (
            "session-once",
            "once",
            json!({"behavior": "allow", "updatedInput": {"command": "touch x", "description": "Make a file"}}),
        ),
        ("session-deny", "deny", json!({"behavior": "deny"})),
        ("session-always", "session", json!({"behavior": "allow"})),
    ] {
        h.begin(&mut l, id, "ask", json!({}));
        let card = l.kind("approval");
        assert_eq!(
            (&card["tool"], &card["detail"]),
            (&json!("Bash"), &json!("touch x"))
        );
        assert_eq!(card["session_rule"], json!(["touch *"]));
        l.state("waiting");
        l.send(json!({"type": "answer", "id": "a", "session": id, "request": "r1", "decision": decision}));
        let got: Value = serde_json::from_str(l.kind("text")["text"].as_str().unwrap()).unwrap();
        for (k, v) in want.as_object().unwrap() {
            assert_eq!(&got[k], v, "{decision}");
        }
        // Never more than the card showed, and never saved for later.
        let rules = (decision == "session").then(|| {
            json!([{"type": "addRules", "rules": [{"toolName": "Bash", "ruleContent": "touch *"}], "behavior": "allow", "destination": "session"}])
        });
        assert_eq!(got["updatedPermissions"], json!(rules));
        l.state("done");
    }
}

#[test]
fn questions_and_full_auto() {
    let h = start();
    let mut l = h.connect(&h.token());
    h.begin(&mut l, "session-q", "question", json!({"level": "full"}));
    assert_eq!(l.kind("question")["questions"][0]["question"], "Tea?");
    l.send(json!({"type": "answer", "id": "a", "session": "session-q", "request": "r1", "decision": "once", "answers": {"Tea?": "Yes"}}));
    assert!(
        l.kind("text")["text"]
            .as_str()
            .unwrap()
            .contains(r#""answers":{"Tea?":"Yes"}"#)
    );
    l.state("done");
    l.send(json!({"type": "send", "id": "m1", "session": "session-q", "text": "ask"}));
    assert!(
        l.kind("text")["text"].as_str().unwrap().contains("allow"),
        "full auto does not ask"
    );
}

#[test]
fn nothing_is_missed_or_repeated_after_losing_signal() {
    let h = start();
    let token = h.token();
    let mut l = h.connect(&token);
    h.begin(&mut l, "session-1", "ask", json!({}));
    l.kind("approval");
    let seen = l.history("session-1", 0).last().unwrap()["seq"]
        .as_i64()
        .unwrap();
    drop(l); // No goodbye.
    let mut l = h.connect(&token);
    assert_eq!(l.welcome["sessions"][0]["state"], "waiting");
    // The app cannot know whether these arrived, so it sends them again.
    h.begin(&mut l, "session-1", "ask", json!({}));
    l.send(json!({"type": "answer", "id": "a", "session": "session-1", "request": "r1", "decision": "once"}));
    l.send(json!({"type": "answer", "id": "a", "session": "session-1", "request": "r1", "decision": "deny"}));
    l.state("done");
    for _ in 0..2 {
        l.send(json!({"type": "send", "id": "m1", "session": "session-1", "text": "hello"}));
    }
    l.state("working");
    l.state("done");
    let all = l.history("session-1", 0);
    let missed = l.history("session-1", seen);
    assert_eq!(
        all.iter().filter(|e| e["data"]["kind"] == "user").count(),
        2
    );
    assert_eq!(
        all.iter()
            .filter(|e| e["data"]["kind"] == "answered")
            .count(),
        1
    );
    assert_eq!(
        missed,
        all.iter()
            .filter(|e| e["seq"].as_i64() > Some(seen))
            .cloned()
            .collect::<Vec<_>>()
    );
}

#[test]
fn stop_works_even_if_claude_ignores_it() {
    let h = start();
    let mut l = h.connect(&h.token());
    for (id, text) in [
        ("session-slow", "slow"),
        ("session-asking", "ask"),
        ("session-stubborn", "stubborn"),
    ] {
        h.begin(&mut l, id, text, json!({}));
        l.state(if text == "ask" { "waiting" } else { "working" });
        sleep(Duration::from_millis(500));
        let t = Instant::now();
        l.send(json!({"type": "stop", "session": id}));
        l.state("stopped");
        assert!(
            t.elapsed() < Duration::from_secs(if text == "stubborn" { 8 } else { 2 }),
            "{text}"
        );
        l.send(
            json!({"type": "send", "id": format!("again-{id}"), "session": id, "text": "hello"}),
        );
        assert_eq!(
            l.kind("text")["text"],
            "You said: hello",
            "{text}: still usable"
        );
        l.state("done");
    }
}

#[test]
fn failures_are_reported_and_can_be_retried() {
    let h = start();
    let mut l = h.connect(&h.token());
    for (id, text, why) in [
        ("session-crash", "crash", "the fake broke"),
        ("session-fail", "fail", "Please run /login"),
    ] {
        h.begin(&mut l, id, text, json!({}));
        assert_eq!(l.kind("error")["text"], why);
        l.state("failed");
        l.send(json!({"type": "send", "id": format!("m-{id}"), "session": id, "text": "hi"}));
        l.state("done");
    }
    h.begin(
        &mut l,
        "session-nowhere",
        "hi",
        json!({"folder": "/no/such/folder"}),
    );
    assert!(
        l.until(|v| v["type"] == "problem")["detail"]
            .as_str()
            .unwrap()
            .contains("no folder")
    );
    h.begin(&mut l, "../../escape", "hi", json!({}));
    assert_eq!(l.until(|v| v["type"] == "problem")["id"], "../../escape");
}

#[test]
fn a_restart_keeps_everything_and_resumes() {
    let mut h = start();
    let token = h.token();
    let mut l = h.connect(&token);
    h.begin(&mut l, "session-1", "hello", json!({}));
    l.state("done");
    h.begin(&mut l, "session-2", "ask", json!({}));
    l.state("waiting");
    drop(l);
    h.child.kill().unwrap();
    h.child.wait().unwrap();
    h.child = launch(&h.dir, h.port);
    let mut l = h.connect(&token);
    let states: Vec<_> = l.welcome["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| (s["id"].clone(), s["state"].clone()))
        .collect();
    assert!(
        states.contains(&(json!("session-1"), json!("done")))
            && states.contains(&(json!("session-2"), json!("stopped")))
    );
    l.send(json!({"type": "send", "id": "m1", "session": "session-1", "text": "args"}));
    assert!(
        l.kind("text")["text"]
            .as_str()
            .unwrap()
            .contains(r#""--resume","fake""#)
    );
}

#[test]
fn a_folders_own_settings_need_permission() {
    let h = start();
    let mut l = h.connect(&h.token());
    let sources = |l: &mut Link| {
        let args: Vec<String> =
            serde_json::from_str(l.kind("text")["text"].as_str().unwrap()).unwrap();
        args[args.iter().position(|a| a == "--setting-sources").unwrap() + 1].clone()
    };
    h.begin(&mut l, "session-plain", "args", json!({}));
    assert_eq!(sources(&mut l), "user");
    std::fs::create_dir(h.dir.join("work/.claude")).unwrap();
    h.begin(&mut l, "session-asks", "args", json!({}));
    let ask = l.until(|v| v["type"] == "trust");
    assert!(ask["found"][0].as_str().unwrap().ends_with(".claude"));
    h.begin(&mut l, "session-asks", "args", json!({"trust": false}));
    assert_eq!(sources(&mut l), "user");
    h.begin(&mut l, "session-trusts", "args", json!({"trust": true}));
    assert_eq!(sources(&mut l), "user,project,local");
}

#[test]
fn attachments_arrive_intact_and_in_their_own_folder() {
    let h = start();
    let token = h.token();
    let mut l = h.connect(&token);
    let png = [b"\x89PNG\r\n\x1a\n".as_slice(), &[7; 5000]].concat();
    let big: Vec<u8> = (0..5_000_000u32).map(|i| (i * 7) as u8).collect();
    let (_, picture) = h.upload(&token, "..%2F..%2Fphoto.png", &png);
    let (_, file) = h.upload(&token, "Caf%C3%A9%20%C2%A35.pdf", &big);
    let (_, same) = h.upload(&token, "Caf%C3%A9%20%C2%A35.pdf", b"other");
    assert_eq!(picture["name"], "photo.png");
    assert_eq!(
        h.post(
            &format!("/v1/files?name=a&sha256={}", "0".repeat(64)),
            &token,
            b"x"
        )
        .0,
        400
    );
    h.begin(
        &mut l,
        "session-files",
        "content",
        json!({"files": [picture["id"], file["id"], same["id"]]}),
    );
    let sent: Value = serde_json::from_str(l.kind("text")["text"].as_str().unwrap()).unwrap();
    assert_eq!(sent[0]["source"]["media_type"], "image/png");
    let inbox = h.dir.join("data/inbox/session-files");
    assert_eq!(std::fs::read(inbox.join("photo.png")).unwrap(), png);
    assert_eq!(std::fs::read(inbox.join("Café £5.pdf")).unwrap(), big);
    assert_eq!(
        std::fs::read(inbox.join("Café £5 (2).pdf")).unwrap(),
        b"other"
    );
    assert!(
        sent[1]["text"]
            .as_str()
            .unwrap()
            .contains("Café £5 (2).pdf")
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &Path| std::fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(
            (mode(&inbox), mode(&inbox.join("photo.png"))),
            (0o700, 0o600)
        );
    }
    l.state("done");
    // A file belongs to one message, and goes when its task does.
    l.send(json!({"type": "send", "id": "m1", "session": "session-files", "text": "x", "files": [file["id"]]}));
    l.until(|v| v["type"] == "problem");
    l.send(json!({"type": "remove", "session": "session-files"}));
    l.until(|v| v["type"] == "removed");
    assert!(!inbox.exists());
}

/// npm installs Claude Code as a batch file, which needs care with arguments.
#[cfg(windows)]
#[test]
fn a_batch_file_launcher_works() {
    let mut h = start();
    h.child.kill().unwrap();
    h.child.wait().unwrap();
    let shim = h.dir.join("claude.cmd");
    std::fs::write(&shim, format!("@\"{}\" %*\r\n", fake().display())).unwrap();
    h.child = launch_with(&h.dir, h.port, &shim);
    let mut l = h.connect(&h.token());
    h.begin(&mut l, "session-1", "args", json!({}));
    let args: Vec<String> = serde_json::from_str(l.kind("text")["text"].as_str().unwrap()).unwrap();
    assert!(
        args.iter()
            .any(|a| a.contains("`color: gray` as a grey colour"))
    );
    l.state("done");
    h.begin(&mut l, "session-2", "stubborn", json!({}));
    l.state("working");
    l.send(json!({"type": "stop", "session": "session-2"}));
    l.state("stopped");
}
