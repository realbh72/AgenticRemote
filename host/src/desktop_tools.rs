//! The MCP server that lets Claude see and use apps. Claude starts it, and
//! every action has already been approved by the host (see session.rs). It
//! checks again that the app in question is still the approved one.
use std::{
    io::{BufRead, Write},
    path::{Path, PathBuf},
    thread::sleep,
    time::Duration,
};

use anyhow::{Context, Result, bail, ensure};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Value, json};

use crate::desktop::{Desktop, Node, Window};

const USE_CHOOSE_FILE: &str =
    "a file dialog is open. Use choose_file with the full path of an attachment, or click Cancel";

fn tools() -> Value {
    let tool = |name: &str, description: &str, properties: Value, required: Value| {
        json!({"name": name, "description": description,
            "inputSchema": {"type": "object", "properties": properties, "required": required}})
    };
    let s = |d: &str| json!({"type": "string", "description": d});
    let n = |d: &str| json!({"type": "integer", "description": d});
    json!([
        tool(
            "read_ui",
            "Windows on the user's screen and the named controls inside them. Try this before screenshot.",
            json!({}),
            json!([])
        ),
        tool(
            "screenshot",
            "Picture of the user's screen, for things read_ui cannot see. Positions match read_ui and click_at.",
            json!({}),
            json!([])
        ),
        tool(
            "click",
            "Click a control by its name. Returns its state afterwards.",
            json!({"name": s("Exact name, from read_ui"), "role": s("Only needed if the name is ambiguous")}),
            json!(["name"])
        ),
        tool(
            "click_at",
            "Click a position. Only for things that read_ui does not name.",
            json!({"x": n("From the left"), "y": n("From the top")}),
            json!(["x", "y"])
        ),
        tool(
            "set_text",
            "Replace the contents of a text input. Prefer this to type_text.",
            json!({"name": s("Exact name, from read_ui"), "text": s("The new contents")}),
            json!(["name", "text"])
        ),
        tool(
            "type_text",
            "Type at the cursor in the window in front.",
            json!({"text": s("What to type")}),
            json!(["text"])
        ),
        tool(
            "press_key",
            "Press a key or shortcut in the window in front, such as Enter, Escape or ctrl+s.",
            json!({"key": s("The key or shortcut")}),
            json!(["key"])
        ),
        tool(
            "scroll",
            "Scroll the window in front.",
            json!({"direction": {"type": "string", "enum": ["up", "down"]}, "steps": n("1 to 30, about three lines each")}),
            json!(["direction"])
        ),
        tool(
            "focus_window",
            "Bring a window to the front.",
            json!({"title": s("Its title, from read_ui")}),
            json!(["title"])
        ),
        tool(
            "choose_file",
            "Pick one of the user's attachments in the file dialog that is in front. Open the dialog first.",
            json!({"path": s("Full path of the attachment")}),
            json!(["path"])
        ),
    ])
}

fn text<'a>(args: &'a Value, key: &str) -> Result<&'a str> {
    args[key]
        .as_str()
        .with_context(|| format!("{key} is required"))
}

fn position(args: &Value) -> Result<(i32, i32)> {
    let get = |k: &str| args[k].as_i64().and_then(|v| i32::try_from(v).ok());
    get("x").zip(get("y")).context("x and y are required")
}

/// Find a control, waiting a little in case it is still opening.
fn control(d: &Desktop, args: &Value) -> Result<Node> {
    let (name, role) = (text(args, "name")?, args["role"].as_str());
    for _ in 0..5 {
        if let Ok(n) = d.find(name, role) {
            return Ok(n);
        }
        sleep(Duration::from_millis(200));
    }
    d.find(name, role)
}

fn window(d: &Desktop, tool: &str, args: &Value) -> Result<Window> {
    match tool {
        "click" | "set_text" => d.window_of(&control(d, args)?),
        "click_at" => {
            let (x, y) = position(args)?;
            d.window_at_picture(x, y)
        }
        "focus_window" => d.window_named(text(args, "title")?),
        "type_text" | "press_key" | "scroll" | "choose_file" => d.active(),
        _ => bail!("unknown tool {tool}"),
    }
}

/// The app a call would act on, which is what the user is asked to approve.
pub fn target(d: &Desktop, tool: &str, args: &Value) -> Result<String> {
    let w = window(d, tool, args)?;
    ensure!(
        !w.app.is_empty(),
        "the app behind {:?} cannot be identified",
        w.title
    );
    Ok(w.app)
}

/// Only files the user attached may be handed to an app. Resolving the path
/// first stops `..` and links from reaching anything else.
fn attachment(inbox: &Path, path: &str) -> Result<String> {
    let refused = "only files the user attached can be chosen";
    let inbox = inbox.canonicalize()?;
    let file = Path::new(path).canonicalize().context(refused)?;
    ensure!(file.starts_with(&inbox) && file.is_file(), refused);
    Ok(file.to_str().context("unsupported file name")?.into())
}

/// In a file dialog, only Cancel can be clicked. Otherwise a click on a listed
/// file would get around the limit in `attachment`.
fn check_dialog(d: &Desktop, tool: &str, args: &Value) -> Result<()> {
    let harmless = tool == "choose_file"
        || tool == "focus_window"
        || tool == "click" && args["name"] == "Cancel"
        || tool == "press_key"
            && args["key"]
                .as_str()
                .is_some_and(|k| k.eq_ignore_ascii_case("escape"));
    if harmless {
        return Ok(());
    }
    let open = match tool {
        // The dialog blocks its whole app, wherever the click lands.
        "click" | "set_text" => {
            let bus = control(d, args)?.bus;
            d.nodes()?
                .iter()
                .any(|n| n.role == "file chooser" && n.bus == bus)
        }
        _ => d.nodes()?.iter().any(|n| n.role == "file chooser"),
    };
    ensure!(!open, USE_CHOOSE_FILE);
    Ok(())
}

fn run(d: &Desktop, inbox: &Path, tool: &str, args: &Value) -> Result<Value> {
    let say = |s: String| json!([{"type": "text", "text": s}]);
    match tool {
        "read_ui" => return Ok(say(d.screen_map()?.to_string())),
        "screenshot" => {
            return Ok(
                json!([{"type": "image", "mimeType": "image/png", "data": STANDARD.encode(d.screenshot()?)}]),
            );
        }
        _ => {}
    }
    let now = target(d, tool, args)?;
    ensure!(
        args["app"] == now.as_str(),
        "the window in front changed to {now}, so nothing was done"
    );
    check_dialog(d, tool, args)?;
    let settle = || sleep(Duration::from_millis(200));
    let front = || {
        d.active()
            .map_or("no window".into(), |w| format!("{:?}", w.title))
    };
    Ok(say(match tool {
        "click" => {
            let n = control(d, args)?;
            let how = d.activate(&n)?;
            settle(); // Let the app react before reading it back.
            let after = d
                .find(&n.name, Some(&n.role))
                .map_or("no longer visible".into(), |n| n.json(d).to_string());
            let dialog = d.file_dialog()?.map_or("", |_| USE_CHOOSE_FILE);
            format!(
                "Clicked using {how}. Now: {after}. In front: {}. {dialog}",
                front()
            )
        }
        "set_text" => {
            let n = control(d, args)?;
            d.set_text(&n, text(args, "text")?)?;
            settle();
            format!("Now: {}", d.find(&n.name, Some(&n.role))?.json(d))
        }
        "click_at" => {
            let (x, y) = position(args)?;
            d.click_picture(x, y)?;
            settle();
            format!("Clicked. In front: {}", front())
        }
        "type_text" => {
            d.type_text(text(args, "text")?)?;
            "Typed.".into()
        }
        "press_key" => {
            d.press(text(args, "key")?)?;
            settle();
            format!("Pressed. In front: {}", front())
        }
        "scroll" => {
            let steps = args["steps"].as_u64().unwrap_or(5).min(30) as u32;
            d.scroll(args["direction"] != "up", steps)?;
            settle();
            "Scrolled.".into()
        }
        "focus_window" => {
            d.focus(&d.window_named(text(args, "title")?)?)?;
            format!("In front: {}", front())
        }
        "choose_file" => {
            d.choose_file(&attachment(inbox, text(args, "path")?)?)?;
            format!("Chosen. In front: {}", front())
        }
        _ => bail!("unknown tool {tool}"),
    }))
}

pub fn serve(inbox: PathBuf) -> Result<()> {
    let desktop = Desktop::open()?;
    for line in std::io::stdin().lock().lines() {
        let msg: Value = serde_json::from_str(&line?)?;
        let Some(id) = msg.get("id") else { continue };
        let p = &msg["params"];
        let result = match msg["method"].as_str().unwrap_or("") {
            "initialize" => {
                json!({"protocolVersion": p["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "agenticremote-desktop", "version": env!("CARGO_PKG_VERSION")}})
            }
            "tools/list" => json!({"tools": tools()}),
            "tools/call" => match run(
                &desktop,
                &inbox,
                p["name"].as_str().unwrap_or(""),
                &p["arguments"],
            ) {
                Ok(content) => json!({"content": content}),
                Err(e) => {
                    json!({"content": [{"type": "text", "text": format!("{e:#}")}], "isError": true})
                }
            },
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
