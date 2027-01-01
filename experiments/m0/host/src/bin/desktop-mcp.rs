//! Minimal MCP server over stdio exposing the desktop to an agent.
//! `desktop-mcp map` prints the screen map, `desktop-mcp shot FILE` saves a PNG.
use std::{
    io::{BufRead, Write},
    thread::sleep,
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use m0_host::{Desktop, Node, Res};
use serde_json::{Value, json};

fn tools() -> Value {
    let named = json!({"type": "object", "required": ["name"], "properties": {
        "name": {"type": "string", "description": "Exact accessible name, from read_ui"},
        "role": {"type": "string", "description": "Role, only needed if the name is ambiguous"}}});
    json!([
        {"name": "read_ui", "description": "Windows on screen and the named controls inside them. Try this before screenshot.",
         "inputSchema": {"type": "object", "properties": {}}},
        {"name": "click", "description": "Click a control by its accessible name. Returns its state afterwards.", "inputSchema": named},
        {"name": "set_text", "description": "Replace the contents of a text input. Prefer this to type_text.",
         "inputSchema": {"type": "object", "required": ["name", "text"], "properties": {
            "name": {"type": "string"}, "text": {"type": "string"}}}},
        {"name": "type_text", "description": "Type text at the cursor, adding to what is there. Click the control first.",
         "inputSchema": {"type": "object", "required": ["text"], "properties": {"text": {"type": "string"}}}},
        {"name": "choose_file", "description": "Pick one of the user's attachments in the file dialog that is in front. Open the dialog first.",
         "inputSchema": {"type": "object", "required": ["path"], "properties": {"path": {"type": "string", "description": "Full path of the attachment"}}}},
        {"name": "screenshot", "description": "Picture of the screen, for things read_ui cannot see.",
         "inputSchema": {"type": "object", "properties": {}}},
    ])
}

/// Apps the user has approved, from M0_APPS (comma separated). An app we cannot
/// identify is refused, because keystrokes would go somewhere unknown.
fn check_app(app: Option<&str>) -> Res<()> {
    let allowed = std::env::var("M0_APPS").unwrap_or_default();
    match app {
        Some(a) if allowed.split(',').any(|x| x == a) => Ok(()),
        _ => Err(format!(
            "the user has not approved control of this app ({})",
            app.unwrap_or("unidentified")
        )
        .into()),
    }
}

/// Only files the user attached may be handed to an app. Resolving the path first
/// stops `..` and links from reaching anything else.
fn attachment(path: &str) -> Res<String> {
    let refused = "only files the user attached can be chosen";
    let inbox = std::env::var("M0_INBOX").map_err(|_| refused)?;
    let (inbox, file) = (
        std::fs::canonicalize(inbox)?,
        std::fs::canonicalize(path).map_err(|_| refused)?,
    );
    if !file.starts_with(&inbox) || !file.is_file() {
        return Err(refused.into());
    }
    Ok(file.to_str().ok_or("unsupported file name")?.into())
}

const USE_CHOOSE_FILE: &str =
    "a file dialog is open. Use choose_file with the full path of an attachment, or click Cancel";

/// In a file dialog, only Cancel can be clicked. Otherwise a click on a listed
/// file would get around the limit in `attachment`.
fn check_file_dialog(d: &Desktop, n: &Node) -> Res<()> {
    let open = d
        .nodes()?
        .iter()
        .any(|f| f.role == "file chooser" && f.bus == n.bus);
    if open && n.name != "Cancel" {
        return Err(USE_CHOOSE_FILE.into());
    }
    Ok(())
}

fn target(d: &Desktop, args: &Value) -> Res<Node> {
    let name = args["name"].as_str().ok_or("name is required")?;
    let mut found = d.find(name, args["role"].as_str());
    for _ in 0..5 {
        if found.is_ok() {
            break;
        }
        sleep(Duration::from_millis(200)); // It may still be opening.
        found = d.find(name, args["role"].as_str());
    }
    let n = found?;
    check_app(Some(&n.app))?;
    check_file_dialog(d, &n)?;
    Ok(n)
}

fn run(d: &Desktop, name: &str, args: &Value) -> Res<Value> {
    let text = |s: String| json!([{"type": "text", "text": s}]);
    Ok(match name {
        "read_ui" => text(d.screen_map()?.to_string()),
        "click" => {
            let n = target(d, args)?;
            let how = d.activate(&n)?;
            sleep(Duration::from_millis(150)); // Let the app react before reading it back.
            let now = d
                .find(&n.name, Some(&n.role))
                .map_or("no longer visible".into(), |n| n.json().to_string());
            let dialog = d
                .nodes()?
                .iter()
                .any(|f| f.role == "file chooser" && f.bus == n.bus);
            let next = if dialog { USE_CHOOSE_FILE } else { "" };
            text(format!("Clicked using {how}. Now: {now} {next}"))
        }
        "set_text" => {
            let n = target(d, args)?;
            d.set_text(&n, args["text"].as_str().ok_or("text is required")?)?;
            sleep(Duration::from_millis(50));
            text(format!("Now: {}", d.find(&n.name, Some(&n.role))?.json()))
        }
        "type_text" => {
            if d.file_dialog()?.is_some() {
                return Err(USE_CHOOSE_FILE.into());
            }
            let app = d.active_app()?;
            check_app(app.as_deref())?;
            d.type_text(args["text"].as_str().ok_or("text is required")?)?;
            text("Typed.".into())
        }
        "choose_file" => {
            let path = attachment(args["path"].as_str().ok_or("path is required")?)?;
            let dialog = d
                .file_dialog()?
                .ok_or("no file dialog is in front; open one first")?;
            check_app(Some(&dialog.app))?;
            d.choose_file(&path)?;
            text(format!("Chosen. Screen now: {}", d.screen_map()?))
        }
        "screenshot" => {
            json!([{"type": "image", "mimeType": "image/png", "data": STANDARD.encode(d.screenshot()?)}])
        }
        _ => return Err(format!("unknown tool {name}").into()),
    })
}

fn main() -> Res<()> {
    let desktop = Desktop::open()?;
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("map") => {
            println!("{}", serde_json::to_string_pretty(&desktop.screen_map()?)?);
            return Ok(());
        }
        Some("shot") => return Ok(std::fs::write(&args[1], desktop.screenshot()?)?),
        _ => {}
    }
    for line in std::io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line?)?;
        let Some(id) = msg.get("id") else { continue };
        let p = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "agentic-desktop", "version": "0"}})
            }
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => {
                match run(&desktop, p["name"].as_str().unwrap_or(""), &p["arguments"]) {
                    Ok(content) => json!({"content": content}),
                    Err(e) => {
                        json!({"content": [{"type": "text", "text": e.to_string()}], "isError": true})
                    }
                }
            }
            "ping" => json!({}),
            other => {
                println!(
                    "{}",
                    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": other}})
                );
                continue;
            }
        };
        println!("{}", json!({"jsonrpc": "2.0", "id": id, "result": result}));
        std::io::stdout().flush()?;
    }
    Ok(())
}
