//! Messages between the host and the app. Documented in docs/PROTOCOL.md.
use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// Ask before anything that changes the computer.
    Ask,
    /// Edit files in the chosen folder without asking.
    Edits,
    /// Never ask.
    Full,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Working,
    Waiting,
    Done,
    Failed,
    Stopped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Once,
    Session,
    Deny,
}

#[derive(Clone, Debug, Serialize)]
pub struct Session {
    pub id: String,
    pub title: String,
    pub folder: String,
    pub level: Level,
    /// Claude may use apps on the screen.
    pub apps: bool,
    pub state: State,
    pub created: i64,
    pub updated: i64,
    #[serde(skip)]
    pub claude_id: Option<String>,
    /// The folder's own Claude settings may be used.
    #[serde(skip)]
    pub trusted: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct Event {
    pub seq: i64,
    pub time: i64,
    pub data: Value,
}

#[derive(Clone, Debug, Serialize)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub created: i64,
    pub seen: i64,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum FromApp {
    Hello {
        token: String,
    },
    Start {
        id: String,
        text: String,
        #[serde(default)]
        files: Vec<String>,
        folder: String,
        level: Level,
        #[serde(default)]
        apps: bool,
        trust: Option<bool>,
    },
    Send {
        id: String,
        session: String,
        text: String,
        #[serde(default)]
        files: Vec<String>,
    },
    Open {
        session: String,
        #[serde(default)]
        after: i64,
    },
    Answer {
        id: String,
        session: String,
        request: String,
        decision: Decision,
        #[serde(default)]
        answers: BTreeMap<String, String>,
    },
    Stop {
        session: String,
    },
    Remove {
        session: String,
    },
    Browse {
        path: Option<String>,
    },
    Devices,
    Revoke {
        device: String,
    },
}

#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ToApp {
    Welcome {
        version: u32,
        host: String,
        device: String,
        claude: Option<String>,
        home: String,
        /// This computer's screen can be shown and controlled.
        screen: bool,
        max_file: u64,
        folders: Vec<String>,
        sessions: Vec<Session>,
    },
    /// Sent regularly, so the app notices a dead connection.
    Beat,
    /// A message with this id was handled, so it need not be sent again.
    Received {
        id: String,
    },
    Session {
        session: Session,
    },
    Removed {
        session: String,
    },
    Event {
        session: String,
        #[serde(flatten)]
        event: Event,
    },
    Events {
        session: String,
        events: Vec<Event>,
    },
    /// The folder has its own Claude settings; start again with a choice.
    Trust {
        id: String,
        folder: String,
        found: Vec<String>,
    },
    Folder {
        path: String,
        parent: Option<String>,
        folders: Vec<String>,
    },
    Devices {
        devices: Vec<Device>,
    },
    Problem {
        code: &'static str,
        detail: String,
        /// The id of the message that failed, if it had one.
        id: Option<String>,
    },
}
