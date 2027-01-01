//! Shared state: who is connected, which sessions are running, where files go.
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

use anyhow::{Context, Result};
use serde_json::Value;
use tokio::sync::{broadcast, mpsc};

use crate::{
    protocol::{Session, State, ToApp},
    session::{Actor, Command},
    store::{File, Store},
    util::{free_path, now, private_dir},
};

#[derive(Clone)]
pub enum News {
    All(ToApp),
    Revoked(String),
}

pub struct Hub {
    pub store: Store,
    pub news: broadcast::Sender<News>,
    pub claude: Option<PathBuf>,
    pub version: Option<String>,
    data: PathBuf,
    running: Mutex<HashMap<String, mpsc::Sender<Command>>>,
}

impl Hub {
    pub fn new(
        data: PathBuf,
        claude: Option<PathBuf>,
        version: Option<String>,
    ) -> Result<Arc<Self>> {
        private_dir(&data)?;
        let store = Store::open(&data)?;
        for path in store.stale_files()? {
            if let Some(dir) = Path::new(&path).parent().filter(|d| d.starts_with(&data)) {
                let _ = std::fs::remove_dir_all(dir);
            }
        }
        let hub = Arc::new(Self {
            store,
            news: broadcast::channel(1024).0,
            claude,
            version,
            data,
            running: Mutex::default(),
        });
        // Nothing can still be running after a restart. It can be resumed.
        for mut s in hub.store.sessions()? {
            if matches!(s.state, State::Working | State::Waiting) {
                hub.log(&s.id, serde_json::json!({"kind": "interrupted"}));
                s.state = State::Stopped;
                hub.update(&mut s);
            }
        }
        Ok(hub)
    }

    pub fn send(&self, m: ToApp) {
        let _ = self.news.send(News::All(m)); // Nobody listening is fine.
    }

    pub fn log(&self, session: &str, data: Value) {
        match self.store.log(session, data) {
            Ok(event) => self.send(ToApp::Event {
                session: session.into(),
                event,
            }),
            Err(e) => eprintln!("could not save an event: {e:#}"),
        }
    }

    pub fn update(&self, s: &mut Session) {
        s.updated = now();
        if let Err(e) = self.store.save(s) {
            eprintln!("could not save a session: {e:#}");
        }
        self.send(ToApp::Session { session: s.clone() });
    }

    /// Give a command to a session, starting its task if needed.
    pub async fn tell(self: &Arc<Self>, id: &str, cmd: Command) -> Result<()> {
        let tx = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            match running.get(id).filter(|tx| !tx.is_closed()) {
                Some(tx) => tx.clone(),
                None => {
                    let row = self.store.session(id)?.context("unknown session")?;
                    let tx = Actor::spawn(self.clone(), row);
                    running.insert(id.into(), tx.clone());
                    tx
                }
            }
        };
        tx.send(cmd).await.ok().context("the session has ended")
    }

    pub async fn remove(&self, id: &str) -> Result<()> {
        let tx = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if let Some(tx) = tx {
            let _ = tx.send(Command::End).await;
            // Wait for its Claude process to be gone before deleting its files.
            tx.closed().await;
        }
        if self.store.session(id)?.is_some() {
            self.store.remove(id)?;
            let _ = std::fs::remove_dir_all(self.data.join("inbox").join(id));
            self.send(ToApp::Removed { session: id.into() });
        }
        Ok(())
    }

    /// Stop every Claude process before we exit.
    pub async fn close(&self) {
        let all: Vec<_> = self
            .running
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .drain()
            .collect();
        for (_, tx) in all {
            let _ = tx.send(Command::End).await;
            tx.closed().await;
        }
    }

    pub fn uploads(&self, file: &str) -> Result<PathBuf> {
        let dir = self.data.join("uploads").join(file);
        private_dir(&dir)?;
        Ok(dir)
    }

    pub fn inbox(&self, session: &str) -> Result<PathBuf> {
        let dir = self.data.join("inbox").join(session);
        private_dir(&dir)?;
        Ok(dir)
    }

    /// Move an upload into its session's inbox.
    pub fn claim(&self, f: &File, session: &str) -> Result<PathBuf> {
        let to = free_path(&self.inbox(session)?, &f.name);
        std::fs::rename(&f.path, &to).context("the attachment is missing")?;
        if let Some(dir) = Path::new(&f.path).parent() {
            let _ = std::fs::remove_dir(dir);
        }
        self.store
            .use_file(&f.id, session, &to.display().to_string())?;
        Ok(to)
    }
}
