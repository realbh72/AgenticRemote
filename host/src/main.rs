mod claude;
#[cfg(target_os = "linux")]
mod desktop;
#[cfg(target_os = "linux")]
mod desktop_tools;
mod hub;
mod protocol;
mod screen;
mod server;
mod session;
mod store;
mod util;

use std::{
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

use anyhow::{Context, Result, bail};
use store::{CODE_MINUTES, Store};

const HELP: &str = "\
AgenticRemote runs Claude Code on this computer and lets your other devices direct it.

Usage: agenticremote [COMMAND] [OPTIONS]

Commands:
  serve            Start, and show a pairing code if nothing is paired (default)
  pair             Show a new pairing code. Works while it is running
  devices          List paired devices
  revoke ID        Remove a paired device

Options:
  --tailscale      Also accept devices on your Tailscale network
  --url ADDRESS    The address other devices use, if you run `tailscale serve`
  --port PORT      Port to use (default 7717)
  --claude PATH    The claude program, if it is not found by itself
  --data FOLDER    Where to keep sessions and attachments
  --web FOLDER     The web app, if it is not next to this program
";

struct Options {
    words: Vec<String>,
    tailscale: bool,
    url: Option<String>,
    port: u16,
    claude: Option<PathBuf>,
    data: PathBuf,
    web: Option<PathBuf>,
}

fn options() -> Result<Options> {
    let mut o = Options {
        words: vec![],
        tailscale: false,
        url: None,
        port: 7717,
        claude: None,
        data: util::default_data_dir(),
        web: None,
    };
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        let mut value = || args.next().with_context(|| format!("{a} needs a value"));
        match a.as_str() {
            "--tailscale" => o.tailscale = true,
            "--url" => o.url = Some(value()?.trim_end_matches('/').into()),
            "--port" => o.port = value()?.parse().context("--port needs a number")?,
            "--claude" => o.claude = Some(value()?.into()),
            "--data" => o.data = std::path::absolute(value()?)?,
            "--web" => o.web = Some(value()?.into()),
            "-h" | "--help" => o.words = vec!["help".into()],
            "-V" | "--version" => o.words = vec!["version".into()],
            _ if a.starts_with('-') => bail!("unknown option {a}\n\n{HELP}"),
            _ => o.words.push(a),
        }
    }
    Ok(o)
}

/// This computer's address on the user's Tailscale network.
fn tailscale_ip() -> Result<Ipv4Addr> {
    let out = std::process::Command::new("tailscale")
        .args(["ip", "-4"])
        .output()
        .context("could not run `tailscale`. Is it installed?")?;
    let ip: Ipv4Addr = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .and_then(|l| l.trim().parse().ok())
        .context("Tailscale is not connected. Run `tailscale up` first")?;
    // 100.64.0.0/10, so a mistake can never open a port to everyone nearby.
    let [a, b, ..] = ip.octets();
    anyhow::ensure!(
        a == 100 && (64..128).contains(&b),
        "{ip} is not a Tailscale address"
    );
    Ok(ip)
}

fn show_code(store: &Store, url: &str) -> Result<()> {
    let code = store.new_code()?;
    // After the #, so it never reaches a server log.
    let link = format!("{url}/#pair={code}");
    if let Ok(qr) = qrcode::QrCode::new(&link) {
        println!(
            "{}",
            qr.render::<qrcode::render::unicode::Dense1x2>().build()
        );
    }
    println!("On your other device, scan this or open:\n\n  {link}\n");
    println!("Or type this into the app:\n\n  Address: {url}\n  Code:    {code}\n");
    println!("The code works once, for {CODE_MINUTES} minutes.\n");
    Ok(())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            tokio::select! { _ = term.recv() => {}, _ = tokio::signal::ctrl_c() => {} }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[tokio::main]
async fn main() -> Result<()> {
    // Claude starts this with its own arguments, so it comes before the options.
    #[cfg(target_os = "linux")]
    {
        let args: Vec<_> = std::env::args_os().skip(1).collect();
        if let [cmd, inbox] = &args[..]
            && cmd == "desktop-tools"
        {
            return tokio::task::spawn_blocking({
                let inbox = PathBuf::from(inbox);
                move || desktop_tools::serve(inbox)
            })
            .await?;
        }
    }
    let o = options()?;
    let words: Vec<&str> = o.words.iter().map(String::as_str).collect();
    let mut addresses = vec![SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), o.port)];
    let mut url = format!("http://localhost:{}", o.port);
    let saved = o.data.join("address");
    match words[..] {
        ["help"] => print!("{HELP}"),
        ["version"] => println!("agenticremote {}", env!("CARGO_PKG_VERSION")),
        ["pair"] => {
            util::private_dir(&o.data)?;
            let store = Store::open(&o.data)?;
            let used = std::fs::read_to_string(&saved).ok();
            show_code(&store, &o.url.or(used).unwrap_or(url))?;
        }
        ["devices"] => {
            util::private_dir(&o.data)?;
            let all = Store::open(&o.data)?.devices()?;
            if all.is_empty() {
                println!("Nothing is paired yet.");
            }
            for d in all {
                let days = (util::now() - d.seen) / 86_400_000;
                println!("{}  {} (last used {days} days ago)", d.id, d.name);
            }
        }
        ["revoke", id] => {
            util::private_dir(&o.data)?;
            if !Store::open(&o.data)?.revoke(id)? {
                bail!("there is no device {id}");
            }
            println!("Removed. If it is connected now, it will be disconnected within 20 seconds.");
        }
        [] | ["serve"] => {
            if o.tailscale {
                let ip = tailscale_ip()?;
                addresses.push(SocketAddr::new(ip.into(), o.port));
                url = format!("http://{ip}:{}", o.port);
            }
            let url = o.url.unwrap_or(url);
            let program = claude::find(o.claude.as_deref());
            let version = match &program {
                Some(p) => claude::version(p).await,
                None => None,
            };
            let web = o
                .web
                .or_else(|| Some(std::env::current_exe().ok()?.parent()?.join("web")));
            let web = web.filter(|d| d.join("index.html").is_file());
            let hub = hub::Hub::new(o.data, program.filter(|_| version.is_some()), version)?;
            std::fs::write(&saved, &url)?;
            println!("AgenticRemote is running at {url}");
            match &hub.version {
                Some(v) => println!("Using {v}"),
                None => println!(
                    "Claude Code was not found. Install it, run `claude` to sign in, then start this again."
                ),
            }
            if !screen::available() {
                println!("Showing and controlling the screen needs Linux with X11, so it is off.");
            }
            println!();
            if hub.store.devices()?.is_empty() {
                show_code(&hub.store, &url)?;
            }
            let app = server::router(hub.clone(), web);
            let result = server::listen(app, addresses, stop_signal()).await;
            hub.close().await;
            result?;
        }
        _ => bail!("unknown command\n\n{HELP}"),
    }
    Ok(())
}
