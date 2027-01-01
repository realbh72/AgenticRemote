# AgenticRemote

Tell your computer what to do from your phone. AgenticRemote runs the official Claude Code program on your own Linux or Windows computer and lets you direct it from Android, a browser or another computer. You type a goal, attach files if they help, and approve anything risky.

This is an early version. Keep backups, and start with "Ask me" so nothing changes without your say.

- [Website](https://realbh72.github.io/AgenticRemote/)
- [Releases](https://github.com/realbh72/AgenticRemote/releases)
- [Project plan](docs/PLAN.md)

## What works

| | Linux | Windows |
|---|---|---|
| Tasks, approvals, questions, files, Stop | Yes | Yes |
| Seeing the screen, and letting Claude use apps | With X11, not Wayland | Not yet |

## Set it up

**On the computer you want to direct:**

1. Install [Claude Code](https://code.claude.com/docs/en/setup), run `claude` once and sign in. AgenticRemote uses that program and never sees your login.
2. Download `agenticremote-linux-x64` or `agenticremote-windows-x64` from [Releases](https://github.com/realbh72/AgenticRemote/releases) and unpack it.
3. To reach it from other devices, install [Tailscale](https://tailscale.com/download) on both and sign in to the same account.
4. In the unpacked folder, run `./agenticremote --tailscale` (on Windows, `.\agenticremote.exe --tailscale`). It shows a QR code, an address and a pairing code. Leave it running.

**On your phone:** scan the QR code with the camera to use the web app, or install the Android app and paste the link or type the address and code. There is also an app for Linux and Windows desktops.

Without `--tailscale`, it only accepts connections from the same computer. It never opens itself to your local network or the internet, and the apps refuse addresses that would not be encrypted.

`agenticremote pair` shows a code for another device. `agenticremote --help` lists everything else.

## What Claude may do

You choose for each task:

- **Ask me:** Claude asks before it changes a file or runs a command that could change something.
- **Edit files:** Claude edits files in the folder without asking, and still asks before most commands.
- **Everything:** Claude never asks for permission. It can do anything your account can.

Your own Claude Code settings still apply. If you have allowed a command there, Claude will not ask about it here. A folder's own Claude settings are ignored until you say you trust them, because they can run programs.

Letting Claude use apps is off unless you turn it on for a task. Unless you chose "Everything", it then asks before it clicks or types, and you can allow one app for the whole task. Only files you attached can be put into an app's file dialog.

## Privacy

Tasks and attachments stay on your computer, in `~/.local/share/agenticremote` or `%LOCALAPPDATA%\AgenticRemote`. Deleting a task removes its conversation and attachments there. Claude Code keeps its own history and sends what it needs to Anthropic, as it does when you run it yourself. The web app gets fonts for emoji and some alphabets from Google Fonts when it needs them.

## Build it yourself

You need Rust, JDK 21 and, for the Android app, the Android SDK.

```sh
(cd app && ./gradlew :shared:wasmJsBrowserDistribution)
(cd host && cargo run -- --web ../app/shared/build/dist/wasmJs/productionExecutable)
(cd app && ./gradlew :shared:run)                 # desktop app
(cd app && ./gradlew :androidApp:assembleRelease) # Android app
```

`cargo test` in `host/` and `./gradlew :shared:jvmTest` in `app/` run the tests. `app/e2e/` has tests that use the web and Android apps the way a person would. [docs/PROTOCOL.md](docs/PROTOCOL.md) describes how the app and the host talk to each other, and [experiments/m0](experiments/m0/README.md) has the experiments that came first.

## Publishing

- **Website:** changes to `site/` on `main` are published by the Site workflow.
- **Release:** set the version in `host/Cargo.toml` and add notes such as `docs/releases/v0.2.0.md`. When they reach `main`, the Release workflow builds the downloads and publishes a pre-release.

## Licence

[Apache 2.0](LICENSE). AgenticRemote is an independent project and is not affiliated with or endorsed by Anthropic.
