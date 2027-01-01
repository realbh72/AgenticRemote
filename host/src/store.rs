//! Everything that must survive a restart: devices, sessions and the event log.
use std::{path::Path, sync::Mutex};

use anyhow::{Result, bail};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    protocol::{Device, Event, Level, Session, State},
    util::{now, random},
};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS devices (id TEXT PRIMARY KEY, name TEXT, token TEXT UNIQUE, created INTEGER, seen INTEGER);
CREATE TABLE IF NOT EXISTS codes (code TEXT PRIMARY KEY, expires INTEGER);
CREATE TABLE IF NOT EXISTS failures (time INTEGER);
CREATE TABLE IF NOT EXISTS sessions (id TEXT PRIMARY KEY, title TEXT, folder TEXT, level TEXT, apps INTEGER,
  trusted INTEGER, state TEXT, claude_id TEXT, created INTEGER, updated INTEGER);
CREATE TABLE IF NOT EXISTS events (seq INTEGER PRIMARY KEY AUTOINCREMENT, session TEXT, time INTEGER, data TEXT);
CREATE INDEX IF NOT EXISTS events_by_session ON events (session, seq);
CREATE TABLE IF NOT EXISTS sent (id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS files (id TEXT PRIMARY KEY, name TEXT, path TEXT, size INTEGER, session TEXT, created INTEGER);
CREATE TABLE IF NOT EXISTS trust (folder TEXT PRIMARY KEY, trusted INTEGER);
";
pub const CODE_MINUTES: i64 = 10;
/// Wrong codes allowed before every open code is cancelled.
const MAX_FAILURES: i64 = 10;
/// Letters and digits that cannot be mistaken for each other.
const CODE_LETTERS: &[u8] = b"ABCDEFGHJKMNPQRSTVWXYZ23456789";

pub struct Store(Mutex<Connection>);

pub struct File {
    pub id: String,
    pub name: String,
    pub path: String,
    pub size: u64,
}

fn hash(secret: &str) -> String {
    Sha256::digest(secret.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn word<T: serde::Serialize>(v: T) -> String {
    serde_json::to_value(v)
        .ok()
        .and_then(|v| v.as_str().map(String::from))
        .unwrap_or_default()
}

fn unword<T: serde::de::DeserializeOwned>(s: String) -> rusqlite::Result<T> {
    serde_json::from_value(Value::String(s)).map_err(|_| rusqlite::Error::InvalidQuery)
}

fn session(r: &Row) -> rusqlite::Result<Session> {
    Ok(Session {
        id: r.get("id")?,
        title: r.get("title")?,
        folder: r.get("folder")?,
        level: unword::<Level>(r.get("level")?)?,
        apps: r.get("apps")?,
        trusted: r.get("trusted")?,
        state: unword::<State>(r.get("state")?)?,
        claude_id: r.get("claude_id")?,
        created: r.get("created")?,
        updated: r.get("updated")?,
    })
}

fn device(r: &Row) -> rusqlite::Result<Device> {
    Ok(Device {
        id: r.get("id")?,
        name: r.get("name")?,
        created: r.get("created")?,
        seen: r.get("seen")?,
    })
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self> {
        let c = Connection::open(dir.join("agenticremote.db"))?;
        c.pragma_update(None, "journal_mode", "WAL")?;
        c.busy_timeout(std::time::Duration::from_secs(5))?;
        c.execute_batch(SCHEMA)?;
        Ok(Self(Mutex::new(c)))
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    // Pairing

    /// A new single-use code, such as ABCD-EFGH.
    pub fn new_code(&self) -> Result<String> {
        // Redraw bytes that would make some letters more likely than others.
        let limit = (256 / CODE_LETTERS.len() * CODE_LETTERS.len()) as u8;
        let mut letters = String::new();
        while letters.len() < 8 {
            letters.extend(
                random::<16>()?
                    .iter()
                    .filter(|b| **b < limit)
                    .map(|b| CODE_LETTERS[*b as usize % CODE_LETTERS.len()] as char),
            );
        }
        let code = &letters[..8];
        self.db().execute(
            "INSERT INTO codes VALUES (?, ?)",
            params![hash(code), now() + CODE_MINUTES * 60_000],
        )?;
        Ok(format!("{}-{}", &code[..4], &code[4..]))
    }

    /// Swap a pairing code for a device token.
    pub fn pair(&self, code: &str, name: &str) -> Result<Option<(String, String)>> {
        let code: String = code
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_uppercase();
        let mut db = self.db();
        let tx = db.transaction()?;
        tx.execute("DELETE FROM codes WHERE expires < ?", [now()])?;
        tx.execute(
            "DELETE FROM failures WHERE time < ?",
            [now() - CODE_MINUTES * 60_000],
        )?;
        if tx.execute("DELETE FROM codes WHERE code = ?", [hash(&code)])? == 0 {
            tx.execute("INSERT INTO failures VALUES (?)", [now()])?;
            let failures: i64 = tx.query_row("SELECT count(*) FROM failures", [], |r| r.get(0))?;
            if failures >= MAX_FAILURES {
                tx.execute("DELETE FROM codes", [])?;
                tx.execute("DELETE FROM failures", [])?;
            }
            tx.commit()?;
            return Ok(None);
        }
        let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let (id, token) = (hex(&random::<8>()?), hex(&random::<32>()?));
        tx.execute(
            "INSERT INTO devices VALUES (?, ?, ?, ?, ?)",
            params![id, name, hash(&token), now(), now()],
        )?;
        tx.commit()?;
        Ok(Some((id, token)))
    }

    pub fn device(&self, token: &str) -> Result<Option<Device>> {
        let db = self.db();
        let found = db
            .query_row(
                "SELECT * FROM devices WHERE token = ?",
                [hash(token)],
                device,
            )
            .optional()?;
        if let Some(d) = &found {
            db.execute(
                "UPDATE devices SET seen = ? WHERE id = ?",
                params![now(), d.id],
            )?;
        }
        Ok(found)
    }

    pub fn devices(&self) -> Result<Vec<Device>> {
        let db = self.db();
        let mut q = db.prepare("SELECT * FROM devices ORDER BY created")?;
        Ok(q.query_map([], device)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn revoke(&self, id: &str) -> Result<bool> {
        Ok(self
            .db()
            .execute("DELETE FROM devices WHERE id = ?", [id])?
            > 0)
    }

    // Sessions

    pub fn sessions(&self) -> Result<Vec<Session>> {
        let db = self.db();
        let mut q = db.prepare("SELECT * FROM sessions ORDER BY updated DESC")?;
        Ok(q.query_map([], session)?.collect::<rusqlite::Result<_>>()?)
    }

    pub fn session(&self, id: &str) -> Result<Option<Session>> {
        Ok(self
            .db()
            .query_row("SELECT * FROM sessions WHERE id = ?", [id], session)
            .optional()?)
    }

    pub fn save(&self, s: &Session) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO sessions (id, title, folder, level, apps, trusted, state, claude_id, created, updated)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                s.id, s.title, s.folder, word(s.level), s.apps, s.trusted, word(s.state), s.claude_id, s.created, s.updated
            ],
        )?;
        Ok(())
    }

    pub fn remove(&self, id: &str) -> Result<()> {
        let mut db = self.db();
        let tx = db.transaction()?;
        for sql in [
            "DELETE FROM sessions WHERE id = ?",
            "DELETE FROM events WHERE session = ?",
            "DELETE FROM files WHERE session = ?",
        ] {
            tx.execute(sql, [id])?;
        }
        Ok(tx.commit()?)
    }

    pub fn log(&self, session: &str, data: Value) -> Result<Event> {
        let (db, time) = (self.db(), now());
        db.execute(
            "INSERT INTO events (session, time, data) VALUES (?, ?, ?)",
            params![session, time, data.to_string()],
        )?;
        Ok(Event {
            seq: db.last_insert_rowid(),
            time,
            data,
        })
    }

    pub fn events(&self, session: &str, after: i64) -> Result<Vec<Event>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT seq, time, data FROM events WHERE session = ? AND seq > ? ORDER BY seq",
        )?;
        let rows = q.query_map(params![session, after], |r| {
            Ok(Event {
                seq: r.get(0)?,
                time: r.get(1)?,
                data: serde_json::from_str(&r.get::<_, String>(2)?).unwrap_or_default(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// False if this message was already handled, so a repeat after a lost
    /// connection does nothing.
    pub fn first_time(&self, id: &str) -> Result<bool> {
        Ok(self
            .db()
            .execute("INSERT OR IGNORE INTO sent VALUES (?)", [id])?
            > 0)
    }

    // Folders and files

    pub fn recent_folders(&self) -> Result<Vec<String>> {
        let db = self.db();
        let mut q = db.prepare(
            "SELECT folder FROM sessions GROUP BY folder ORDER BY max(updated) DESC LIMIT 8",
        )?;
        Ok(q.query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    pub fn trust(&self, folder: &str) -> Result<Option<bool>> {
        Ok(self
            .db()
            .query_row(
                "SELECT trusted FROM trust WHERE folder = ?",
                [folder],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn set_trust(&self, folder: &str, trusted: bool) -> Result<()> {
        self.db().execute(
            "INSERT OR REPLACE INTO trust VALUES (?, ?)",
            params![folder, trusted],
        )?;
        Ok(())
    }

    pub fn add_file(&self, f: &File) -> Result<()> {
        self.db().execute(
            "INSERT INTO files VALUES (?, ?, ?, ?, NULL, ?)",
            params![f.id, f.name, f.path, f.size as i64, now()],
        )?;
        Ok(())
    }

    /// An uploaded file that no message has used yet.
    pub fn new_file(&self, id: &str) -> Result<File> {
        let found = self
            .db()
            .query_row(
                "SELECT id, name, path, size FROM files WHERE id = ? AND session IS NULL",
                [id],
                |r| {
                    Ok(File {
                        id: r.get(0)?,
                        name: r.get(1)?,
                        path: r.get(2)?,
                        size: r.get::<_, i64>(3)? as u64,
                    })
                },
            )
            .optional()?;
        match found {
            Some(f) => Ok(f),
            None => bail!("unknown attachment"),
        }
    }

    pub fn use_file(&self, id: &str, session: &str, path: &str) -> Result<()> {
        self.db().execute(
            "UPDATE files SET session = ?, path = ? WHERE id = ?",
            params![session, path, id],
        )?;
        Ok(())
    }

    /// Forget uploads that were never sent, returning where they are.
    pub fn stale_files(&self) -> Result<Vec<String>> {
        let db = self.db();
        let before = now() - 24 * 3_600_000;
        let mut q = db.prepare("SELECT path FROM files WHERE session IS NULL AND created < ?")?;
        let paths = q
            .query_map([before], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        db.execute(
            "DELETE FROM files WHERE session IS NULL AND created < ?",
            [before],
        )?;
        Ok(paths)
    }
}
