//! What the rest of the host needs from the screen. Only Linux with X11 is
//! supported so far; elsewhere the app is told there is no screen.
use std::path::Path;

use anyhow::Result;
use serde_json::{Value, json};

/// How Claude names the tools in desktop_mcp.rs.
pub const PREFIX: &str = "mcp__desktop__";

/// Tools that change nothing. Claude can use them once the user has let it use
/// apps in this session.
pub fn only_looks(tool: &str) -> bool {
    matches!(tool, "read_ui" | "screenshot")
}

/// How Claude should start the desktop tools, if this computer has them.
pub fn server(inbox: &Path) -> Option<Value> {
    if !available() {
        return None;
    }
    let me = std::env::current_exe().ok()?;
    Some(json!({"command": me, "args": ["desktop-tools", inbox]}))
}

#[cfg(target_os = "linux")]
mod imp {
    use super::*;
    use crate::{desktop::Desktop, desktop_tools};
    use base64::{Engine, engine::general_purpose::STANDARD};

    pub fn available() -> bool {
        std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("XDG_SESSION_TYPE").is_none_or(|t| t != "wayland")
    }

    /// The app a tool call would act on.
    pub async fn target(tool: &str, input: &Value) -> Result<String> {
        let (tool, input) = (tool.to_string(), input.clone());
        tokio::task::spawn_blocking(move || desktop_tools::target(&Desktop::open()?, &tool, &input))
            .await?
    }

    pub async fn capture() -> Result<Value> {
        tokio::task::spawn_blocking(|| {
            let d = Desktop::open()?;
            let mut map = d.screen_map()?;
            map["time"] = crate::util::now().into();
            map["picture"] = STANDARD.encode(d.screenshot()?).into();
            Ok(map)
        })
        .await?
    }
}

#[cfg(not(target_os = "linux"))]
mod imp {
    use super::*;

    pub fn available() -> bool {
        false
    }

    pub async fn target(_: &str, _: &Value) -> Result<String> {
        anyhow::bail!("controlling apps is not supported on this computer yet")
    }

    pub async fn capture() -> Result<Value> {
        anyhow::bail!("showing the screen is not supported on this computer yet")
    }
}

pub use imp::{available, capture, target};
