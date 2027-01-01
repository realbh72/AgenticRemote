//! HTTP and WebSocket endpoints. Only paired devices get past `device`.
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use anyhow::{Context, Result, bail, ensure};
use axum::{
    Json, Router,
    body::Body,
    extract::{
        DefaultBodyLimit, Query, State as Shared, WebSocketUpgrade,
        ws::{Message, WebSocket},
    },
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
    routing::{any, get, post},
};
use futures_util::StreamExt;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{io::AsyncWriteExt, sync::broadcast::error::RecvError, time::timeout};
use tower_http::{services::ServeDir, set_header::SetResponseHeaderLayer};

use crate::{
    claude,
    hub::{Hub, News},
    protocol::{Device, FromApp, Session, State, ToApp, VERSION},
    screen,
    session::{Command, folder_settings},
    store::File,
    util::{cut, home, now, random, safe_name},
};

pub const MAX_FILE: u64 = 100 * 1024 * 1024;
const MAX_FILES: usize = 10;
const MAX_TEXT: usize = 200_000;
/// Scripts only from this server. Compose needs WebAssembly, inline styles and
/// pictures made in memory, and fetches fonts for emoji and for alphabets that
/// it does not include from Google Fonts.
const POLICY: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; connect-src 'self' ws: wss: https://fonts.gstatic.com; frame-ancestors 'none'; base-uri 'none'; form-action 'none'";

type App = Shared<Arc<Hub>>;

pub fn router(hub: Arc<Hub>, web: Option<PathBuf>) -> Router {
    let set = |name: &'static str, value: &'static str| {
        SetResponseHeaderLayer::overriding(
            HeaderName::from_static(name),
            HeaderValue::from_static(value),
        )
    };
    let api = Router::new()
        .route("/v1/pair", post(pair).layer(DefaultBodyLimit::max(4096)))
        .route("/v1/files", post(upload).layer(DefaultBodyLimit::disable()))
        .route("/v1/screen", get(show_screen))
        .route("/v1/screen/summary", post(summarise))
        .route("/v1/live", any(live))
        .with_state(hub);
    let all = match web {
        Some(dir) => api.fallback_service(ServeDir::new(dir)),
        None => api.fallback(|| async {
            "AgenticRemote is running, but this build does not include the web app.\n"
        }),
    };
    all.layer(set("content-security-policy", POLICY))
        .layer(set("x-content-type-options", "nosniff"))
        .layer(set("referrer-policy", "no-referrer"))
        // Updates must not leave an old app talking to a new host.
        .layer(set("cache-control", "no-cache"))
}

fn problem(status: StatusCode, code: &str, detail: impl ToString) -> Response {
    (
        status,
        Json(json!({"code": code, "detail": detail.to_string()})),
    )
        .into_response()
}

#[allow(clippy::result_large_err)]
fn device(hub: &Hub, headers: &HeaderMap) -> Result<Device, Response> {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok()?.strip_prefix("Bearer "))
        .and_then(|t| hub.store.device(t).ok().flatten())
        .ok_or_else(|| problem(StatusCode::UNAUTHORIZED, "not_paired", ""))
}

#[derive(Deserialize)]
struct PairRequest {
    code: String,
    name: String,
}

async fn pair(Shared(hub): App, Json(r): Json<PairRequest>) -> Response {
    let name: String = r
        .name
        .chars()
        .filter(|c| !c.is_control())
        .take(60)
        .collect();
    match hub.store.pair(&r.code, &name) {
        Ok(Some((id, token))) => {
            println!("Paired with {name}.");
            Json(json!({"device": id, "token": token, "host": host_name()})).into_response()
        }
        Ok(None) => problem(StatusCode::FORBIDDEN, "wrong_code", ""),
        Err(e) => problem(StatusCode::INTERNAL_SERVER_ERROR, "failed", e),
    }
}

#[derive(Deserialize)]
struct Upload {
    name: String,
    sha256: String,
}

async fn upload(
    Shared(hub): App,
    Query(q): Query<Upload>,
    headers: HeaderMap,
    body: Body,
) -> Response {
    if let Err(r) = device(&hub, &headers) {
        return r;
    }
    match save(&hub, &q, body).await {
        Ok(f) => Json(json!({"id": f.id, "name": f.name, "size": f.size})).into_response(),
        Err(e) => problem(StatusCode::BAD_REQUEST, "upload_failed", format!("{e:#}")),
    }
}

async fn save(hub: &Hub, q: &Upload, body: Body) -> Result<File> {
    let id: String = random::<12>()?.iter().map(|b| format!("{b:02x}")).collect();
    let dir = hub.uploads(&id)?;
    let name = safe_name(&q.name);
    let path = dir.join(&name);
    let got = async {
        let mut options = tokio::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        options.mode(0o600); // Private, and never a program.
        let mut file = options.open(&path).await?;
        let (mut hash, mut size) = (Sha256::new(), 0u64);
        let mut parts = body.into_data_stream();
        while let Some(part) = timeout(Duration::from_secs(60), parts.next())
            .await
            .context("the upload stalled")?
        {
            let part = part.context("the upload was cut off")?;
            size += part.len() as u64;
            ensure!(
                size <= MAX_FILE,
                "the file is larger than {} MB",
                MAX_FILE / 1024 / 1024
            );
            hash.update(&part);
            file.write_all(&part).await?;
        }
        file.flush().await?;
        let sum: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        ensure!(
            sum.eq_ignore_ascii_case(&q.sha256),
            "the file changed on the way"
        );
        // Marks it as downloaded, so Windows warns before opening it.
        #[cfg(windows)]
        let _ = tokio::fs::write(
            format!("{}:Zone.Identifier", path.display()),
            "[ZoneTransfer]\r\nZoneId=3\r\n",
        )
        .await;
        Ok(size)
    }
    .await;
    match got {
        Ok(size) => {
            let f = File {
                id,
                name,
                path: path.display().to_string(),
                size,
            };
            hub.store.add_file(&f)?;
            Ok(f)
        }
        Err(e) => {
            let _ = tokio::fs::remove_dir_all(&dir).await;
            Err(e)
        }
    }
}

async fn show_screen(Shared(hub): App, headers: HeaderMap) -> Response {
    if let Err(r) = device(&hub, &headers) {
        return r;
    }
    match screen::capture().await {
        Ok(v) => Json(v).into_response(),
        Err(e) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "no_screen",
            format!("{e:#}"),
        ),
    }
}

async fn summarise(Shared(hub): App, headers: HeaderMap) -> Response {
    if let Err(r) = device(&hub, &headers) {
        return r;
    }
    let run = async {
        let program = hub.claude.as_deref().context("Claude Code was not found")?;
        let mut v = screen::capture().await?;
        let folder = hub.uploads("summary")?;
        let text = claude::describe(program, &folder, v["picture"].as_str().unwrap_or("")).await?;
        v["summary"] = text.into();
        Ok::<Value, anyhow::Error>(v)
    };
    match run.await {
        Ok(v) => Json(v).into_response(),
        Err(e) => problem(
            StatusCode::SERVICE_UNAVAILABLE,
            "no_summary",
            format!("{e:#}"),
        ),
    }
}

async fn live(Shared(hub): App, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(1 << 20)
        .on_upgrade(|socket| async move {
            let _ = Live { hub, socket }.run().await;
        })
}

struct Live {
    hub: Arc<Hub>,
    socket: WebSocket,
}

impl Live {
    async fn send(&mut self, m: &ToApp) -> Result<()> {
        let text = serde_json::to_string(m)?;
        timeout(
            Duration::from_secs(30),
            self.socket.send(Message::text(text)),
        )
        .await??;
        Ok(())
    }

    async fn run(mut self) -> Result<()> {
        // Listen before taking the snapshot, so nothing falls between them.
        let mut news = self.hub.news.subscribe();
        let hello = timeout(Duration::from_secs(10), self.socket.recv()).await?;
        let me = match hello
            .context("closed")??
            .to_text()
            .map(serde_json::from_str)
        {
            Ok(Ok(FromApp::Hello { token })) => self.hub.store.device(&token)?,
            _ => None,
        };
        let Some(me) = me else {
            let m = ToApp::Problem {
                code: "not_paired",
                detail: String::new(),
                id: None,
            };
            return self.send(&m).await;
        };
        let welcome = ToApp::Welcome {
            version: VERSION,
            host: host_name(),
            device: me.id.clone(),
            claude: self.hub.version.clone(),
            home: home().display().to_string(),
            screen: screen::available(),
            max_file: MAX_FILE,
            folders: self.hub.store.recent_folders()?,
            sessions: self.hub.store.sessions()?,
        };
        self.send(&welcome).await?;
        let mut beat = tokio::time::interval(Duration::from_secs(20));
        let mut quiet = 0;
        loop {
            tokio::select! {
                n = news.recv() => match n {
                    Ok(News::All(m)) => self.send(&m).await?,
                    Ok(News::Revoked(id)) if id == me.id => {
                        let m = ToApp::Problem { code: "not_paired", detail: String::new(), id: None };
                        return self.send(&m).await;
                    }
                    Ok(News::Revoked(_)) => {}
                    // Too far behind. Reconnecting fetches what was missed.
                    Err(RecvError::Lagged(_) | RecvError::Closed) => return Ok(()),
                },
                _ = beat.tick() => {
                    quiet += 1;
                    if quiet > 3 { return Ok(()); }
                    // `agenticremote revoke` runs separately, so look for it.
                    if !self.hub.store.devices()?.iter().any(|d| d.id == me.id) {
                        let m = ToApp::Problem { code: "not_paired", detail: String::new(), id: None };
                        return self.send(&m).await;
                    }
                    self.socket.send(Message::Ping(Default::default())).await?;
                    self.send(&ToApp::Beat).await?;
                }
                m = self.socket.recv() => {
                    quiet = 0;
                    match m {
                        None | Some(Err(_) | Ok(Message::Close(_))) => return Ok(()),
                        Some(Ok(Message::Text(t))) => {
                            let v: Value = serde_json::from_str(&t).unwrap_or_default();
                            let id = v["id"].as_str().map(String::from);
                            let done = match serde_json::from_value(v) {
                                Ok(m) => self.handle(m).await,
                                Err(e) => Err(e.into()),
                            };
                            if let Err(e) = done {
                                let detail = format!("{e:#}");
                                self.send(&ToApp::Problem { code: "failed", detail, id }).await?;
                            }
                        }
                        Some(Ok(_)) => {}
                    }
                }
            }
        }
    }

    fn files(&self, ids: &[String]) -> Result<Vec<File>> {
        ensure!(
            ids.len() <= MAX_FILES,
            "at most {MAX_FILES} files can be attached"
        );
        ids.iter().map(|id| self.hub.store.new_file(id)).collect()
    }

    async fn handle(&mut self, m: FromApp) -> Result<()> {
        let hub = self.hub.clone();
        match m {
            FromApp::Hello { .. } => bail!("already connected"),
            FromApp::Start {
                id,
                text,
                files,
                folder,
                level,
                apps,
                trust,
            } => {
                // It becomes a folder name.
                ensure!(
                    (8..=64).contains(&id.len())
                        && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'),
                    "invalid session id"
                );
                ensure!(text.len() <= MAX_TEXT, "the message is too long");
                if hub.store.session(&id)?.is_some() {
                    return self.send(&ToApp::Received { id }).await; // Sent again after a lost connection.
                }
                let files = self.files(&files)?;
                let path = std::path::absolute(&folder)?;
                ensure!(path.is_dir(), "there is no folder called {folder}");
                let folder = path.display().to_string();
                let found = folder_settings(&path);
                let trusted = match trust.or(hub.store.trust(&folder)?) {
                    Some(t) => t,
                    None if found.is_empty() => false,
                    None => return self.send(&ToApp::Trust { id, folder, found }).await,
                };
                if let Some(t) = trust {
                    hub.store.set_trust(&folder, t)?;
                }
                let first = text.lines().find(|l| !l.trim().is_empty());
                let title = first
                    .map(|l| cut(l.trim(), 120))
                    .or(files.first().map(|f| f.name.clone()));
                let mut row = Session {
                    id: id.clone(),
                    title: title.context("there is nothing to do")?,
                    folder,
                    level,
                    apps: apps && screen::available(),
                    trusted: trusted && !found.is_empty(),
                    state: State::Working,
                    claude_id: None,
                    created: now(),
                    updated: now(),
                };
                hub.update(&mut row);
                hub.tell(&id, Command::Send { text, files }).await?;
                self.send(&ToApp::Received { id }).await
            }
            FromApp::Send {
                id,
                session,
                text,
                files,
            } => {
                ensure!(text.len() <= MAX_TEXT, "the message is too long");
                ensure!(
                    hub.store.session(&session)?.is_some(),
                    "this task no longer exists"
                );
                if !hub.store.first_time(&id)? {
                    return self.send(&ToApp::Received { id }).await;
                }
                let files = self.files(&files)?;
                hub.tell(&session, Command::Send { text, files }).await?;
                self.send(&ToApp::Received { id }).await
            }
            FromApp::Open { session, after } => {
                let events = hub.store.events(&session, after)?;
                self.send(&ToApp::Events { session, events }).await
            }
            FromApp::Answer {
                id,
                session,
                request,
                decision,
                answers,
            } => {
                hub.tell(
                    &session,
                    Command::Answer {
                        request,
                        decision,
                        answers,
                    },
                )
                .await?;
                self.send(&ToApp::Received { id }).await
            }
            FromApp::Stop { session } => hub.tell(&session, Command::Stop).await,
            FromApp::Remove { session } => hub.remove(&session).await,
            FromApp::Browse { path } => {
                let m = tokio::task::spawn_blocking(move || browse(path)).await??;
                self.send(&m).await
            }
            FromApp::Devices => {
                let devices = hub.store.devices()?;
                self.send(&ToApp::Devices { devices }).await
            }
            FromApp::Revoke { device } => {
                if hub.store.revoke(&device)? {
                    let _ = hub.news.send(News::Revoked(device));
                }
                let devices = hub.store.devices()?;
                self.send(&ToApp::Devices { devices }).await
            }
        }
    }
}

fn browse(path: Option<String>) -> Result<ToApp> {
    let path = std::path::absolute(path.map_or_else(home, PathBuf::from))?;
    let mut folders: Vec<String> = std::fs::read_dir(&path)
        .with_context(|| format!("could not open {}", path.display()))?
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| !n.starts_with('.'))
        .collect();
    folders.sort_by_key(|n| n.to_lowercase());
    folders.truncate(1000);
    Ok(ToApp::Folder {
        parent: path.parent().map(|p| p.display().to_string()),
        path: path.display().to_string(),
        folders,
    })
}

pub fn host_name() -> String {
    let named = if cfg!(windows) {
        std::env::var("COMPUTERNAME").ok()
    } else {
        std::fs::read_to_string("/etc/hostname")
            .ok()
            .map(|s| s.trim().into())
    };
    named
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "This computer".into())
}

pub async fn listen(
    app: Router,
    addresses: Vec<SocketAddr>,
    stop: impl Future<Output = ()>,
) -> Result<()> {
    let mut tasks = tokio::task::JoinSet::new();
    for a in addresses {
        let listener = tokio::net::TcpListener::bind(a)
            .await
            .with_context(|| format!("could not use {a}. Is AgenticRemote already running?"))?;
        let app = app.clone();
        tasks.spawn(async move { axum::serve(listener, app).await });
    }
    tokio::select! {
        () = stop => Ok(()),
        Some(r) = tasks.join_next() => Ok(r??),
    }
}
