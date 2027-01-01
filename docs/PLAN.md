# AgenticRemote: project plan

Status: draft 1, 2027-01-01. Nothing is built yet. Items marked **Proposed** are defaults that can still be changed.

## 1. What we are building

A remote control for a computer where you say what you want and an AI agent does it.

- The **host** is a Windows or Linux machine. Agents run there, with its files, shell and desktop.
- The **control device** is Android, Linux, Windows or a web browser. It sends goals, shows progress and answers approval requests.
- The **agents** are real agent CLIs (Claude Code, Codex and others), not a chat box wired to a model API.

Example: from a phone, "install the printer driver, print a test page and tell me if it worked". The agent uses the shell where it can, the desktop where it must, and asks before anything risky.

### Requirements from the brief

| # | Requirement | How the plan meets it |
|---|---|---|
| R1 | Host on Linux or Windows | One daemon with a desktop backend per OS |
| R2 | Control from Android, Linux, Windows or web | One web UI, packaged for each platform |
| R3 | Works with Claude, Codex and other AIs | An adapter per agent behind one internal protocol |
| R4 | Agentic: type a goal, it does the work | The agent CLI runs its own loop on the host |
| R5 | Not API-only, behaves like Claude Code or Codex CLI | It drives the installed CLIs, so existing logins work and API keys are optional |

### Not in the first version

macOS hosts, iOS, several people sharing one host, a hosted cloud service, and low-latency remote desktop for games.

## 2. Why build it

Chatting with a coding agent from a phone already exists:

- **Claude Code Remote Control** works from web, iOS and Android, but only with Claude and a Claude subscription.
- **Codex** can be controlled from the ChatGPT mobile app. Its documentation conflicts on Windows hosts, and no Linux host support was found.
- **Happy** (MIT licence) already offers Claude, Codex, Grok and other agents from mobile, web and desktop, with encryption.

A clone of these is not worth building. The gap is **desktop control**:

| | Linux desktop | Windows desktop |
|---|---|---|
| Claude Code CLI | No (macOS only) | No (macOS only) |
| Claude Desktop app | Not listed | Yes |
| Codex app | No official support found | Yes, in the foreground |

So the differentiator is: **any agent, controlling the whole computer (shell and GUI), on Linux and Windows, from any device.** Desktop control therefore comes early in the roadmap.

## 3. Architecture

```
 Control device                       Host (Windows or Linux)
+-----------------+   encrypted    +------------------------------------+
| Web UI          |   WebSocket    | agentic-remoted (daemon)           |
|  - browser/PWA  |<-------------->|  - devices, sessions, approvals    |
|  - Android app  |                |  - event log (SQLite)              |
|  - desktop app  |                |  - agent adapters                  |
+-----------------+                |      |         |          |        |
                                   |   claude     codex     ACP agents  |
                                   |      \         |          /        |
                                   |       desktop MCP server           |
                                   |   (see, click, type, windows)      |
                                   +------------------------------------+
```

### 3.1 Daemon

- Runs as the logged-in user, never as root or SYSTEM. On Windows a service in session 0 cannot see the desktop, so it starts at login instead.
- Owns sessions. A phone losing signal must not affect a running task.
- Writes every event to an append-only log with a sequence number. A client reconnects with "everything after N" and misses nothing.

### 3.2 Agent adapters

Each adapter translates one agent into the same events: text, tool call, tool result, approval request, question, usage, finished, error. Each also reports what it supports (resume, steer, images), so the UI only shows what works.

| Agent | Integration | Checked |
|---|---|---|
| Claude Code | Unmodified `claude` binary with `-p`, stream-JSON input and output, `--mcp-config`, `--resume`, and `--permission-prompt-tool` for approvals | Flags and documentation, v2.1.358 |
| Codex | `codex app-server`, JSON-RPC over stdio. Has thread start/resume, turn steer/interrupt, and approvals for commands, file changes and permissions | Schema generated from v0.180.0 |
| Gemini CLI, OpenCode, Copilot CLI and others | Agent Client Protocol (ACP) over stdio, one generic adapter | Documentation only |
| Local or API-key models | Through an ACP agent such as OpenCode, rather than writing our own agent loop | To confirm |

Codex's app-server is labelled experimental and its schema is tied to the CLI version. We generate types per tested version and check the version at startup. We use stdio because its WebSocket transport is documented as unsupported.

### 3.3 Desktop control

One MCP server, `agentic-desktop`, offered to every agent. This gives each agent the same desktop abilities without per-vendor work.

Tools: `list_windows`, `focus_window`, `launch_app`, `read_ui`, `click`, `type_text`, `press_keys`, `scroll`, `screenshot`, `wait_for`.

Order of preference: shell or an app's own interface, then the accessibility tree ("click the Save button"), then screenshots and coordinates. The accessibility tree should be faster, cheaper and more reliable where apps expose it.

| Platform | See | Act | Known problems |
|---|---|---|---|
| Windows | UI Automation, Windows Graphics Capture | UI Automation, `SendInput` | UAC prompts, the lock screen and elevated apps are out of reach for a normal user process |
| Linux X11 | AT-SPI, X11 capture | AT-SPI, XTEST | Least restrictive target, so it comes first on Linux |
| Linux Wayland | AT-SPI, ScreenCast portal | RemoteDesktop portal (libei) | A person must consent at the machine the first time. Restore tokens are single-use, and bugs are reported on KDE. Some compositors lack the portal |
| Linux virtual display | AT-SPI, Xvfb | XTEST | The agent gets its own screen, so the user can keep working. Also suits headless servers |

Only one session controls a given desktop at a time.

### 3.4 Connection

1. **First version:** the daemon listens on localhost only and is reached over Tailscale. `tailscale serve` also supplies the HTTPS certificate that browsers need for an installable web app.
2. **Later:** an optional self-hostable relay for people without Tailscale. Both sides connect outwards and the relay carries only end-to-end encrypted data. Browser users still have to trust whoever serves the web page, so installed apps are the stronger option.

Pairing is a QR code shown on the host. It is short-lived and single-use. Each device gets its own key and can be revoked on its own.

### 3.5 Technology (**Proposed**)

- **Host: Rust.** Good access to Windows and Linux desktop APIs, and a single binary to install.
- **UI: TypeScript and React**, one codebase for all clients.
- **Packaging: Tauri 2** for Android, Windows and Linux. The browser version is the same UI served by the daemon.
- **Protocol:** versioned JSON messages, with TypeScript types generated from the Rust definitions.

Main risk: Tauri push notifications on Android appear to rely on community plugins. If they prove unreliable, a small native Android wrapper around the same UI replaces that part.

## 4. Logins and terms

This limits the design, so it is settled up front.

- Anthropic does not allow third-party developers to offer Claude.ai login in their own applications, or to collect, store or pass on those credentials. Its terms do allow a person to sign in to the **unmodified** Claude Code binary with their own subscription.
- **Rule:** AgenticRemote launches the official CLI that the user installed and signed in to. It never shows its own Claude login, never reads credential files and never proxies model traffic. The same rule applies to every agent.
- Anthropic tells developers building products to use API keys. Before any public or paid release, the intended Claude setup should be confirmed with Anthropic.
- Anthropic's support page currently says `claude -p` draws from subscription limits when signed in with a plan. This has changed before.
- Claude's name and logo cannot be part of our branding. "Runs Claude Code" in plain text is fine.

## 5. Security

This product is remote code execution on purpose, so security is part of the first version.

| Threat | Mitigation |
|---|---|
| A stranger reaches the daemon | Localhost only by default, mandatory pairing, per-device keys |
| A lost phone | Revoke from the host or another device; biometric unlock in the Android app |
| The agent does something destructive | Approvals on by default, showing the exact command or action. Deny if nobody answers |
| A web page or document tricks the agent (prompt injection) | Per-app permission for desktop control, and extra confirmation for purchases, sending messages, deleting data and changing security settings |
| A malicious repository | `claude -p` runs a project's hooks and MCP servers **without a trust prompt**. We must show our own "trust this folder?" step before the first run |
| Secrets in screenshots or logs | Logs stay on the host with a retention limit. Notifications contain no content |
| It needs to stop now | A stop button on every screen and a hotkey on the host. Stop kills the process tree and releases input |

Approval levels per session: **Ask** (default), **Auto-edit** (file edits inside the project folder allowed) and **Full auto** (must be switched on each session, with a visible warning).

One limit to be honest about: once an agent can run shell commands or control a terminal window, per-app rules are not a hard boundary. Untrusted work belongs in a VM or a separate user account.

## 6. Control UI

1. **Hosts:** which machines are online.
2. **Sessions:** running, waiting for you, finished.
3. **Session:** goal box, live activity, collapsible tool calls, diffs, latest screenshot, stop button.
4. **Approval card:** what, where, why, then Allow once, Allow for this session or Deny.
5. **Settings:** agents and their login state, devices, permissions.

"Waiting for you" is the most important state. It sorts first and triggers a notification.

## 7. Roadmap

Each milestone ends with something that can be demonstrated.

### M0: remove the unknowns
Small throwaway experiments. Any failure changes the plan before real code exists.
- [ ] Drive `claude` over stream-JSON, answer an approval from our code, interrupt, then resume.
- [ ] Do the same with `codex app-server`.
- [ ] A minimal MCP server returns a screenshot, and both agents can use the image.
- [ ] Click a named button through the accessibility tree on Windows and on Linux X11.
- [ ] On GNOME and KDE Wayland, check whether portal consent survives a reboot.

**Done when:** each item has a written yes or no.

### M1: one complete path
Daemon, Claude adapter, browser UI, pairing, approvals, folder trust, event log. Windows and Linux.
**Done when:** from a phone browser you can start a task, approve a command, lose signal, reconnect with nothing missing, and stop it.

### M2: desktop control
`agentic-desktop` on Windows, Linux X11 and the Linux virtual display, with per-app permission and the host stop hotkey.
**Done when:** the same GUI task, such as changing a setting in an app with no command line, succeeds in at least 8 of 10 runs on both systems.

### M3: more agents
Codex adapter and the generic ACP adapter.
**Done when:** the M1 and M2 demonstrations pass with Claude, Codex and one ACP agent, with no agent-specific code in the UI.

### M4: installed apps
Android, Windows and Linux apps, plus notifications.
**Done when:** a locked Android phone is notified of an approval and it can be answered in two taps.

### M5: wider reach
Wayland desktop control, encrypted relay, installers, automatic updates and an external security review.
**Done when:** someone else can install and pair it without help.

### Later
Live screen view and manual takeover, voice input, scheduled tasks, passing work between agents, several hosts on one task, macOS and iOS.

## 8. Testing

- **Adapters:** replay recorded agent output in CI, so most tests need no account or tokens.
- **Compatibility:** run against pinned and latest CLI versions on a schedule, because the CLIs change often.
- **Desktop:** a small test app with known controls, run on a Windows VM and under Xvfb.
- **Connection:** drop, reorder and repeat messages during a session.
- **Security:** unpaired access, replayed pairing codes, revoked devices and injected on-screen instructions.

## 9. Biggest risks

| Risk | Response |
|---|---|
| CLI interfaces or terms change | Thin adapters, version checks and several agents. One known case: `--bare` is due to become the default for `claude -p`, and bare mode ignores subscription login |
| Wayland blocks unattended control | X11 and a virtual display first, with Wayland kept out of the early milestones |
| Desktop control is unreliable | Accessibility tree first, check the result after each action, measure success rates |
| A vendor ships the same thing | Stay vendor-neutral and strongest on Linux |
| Too much scope for a small team | M1 uses one agent and one UI, with nothing later started before it works |

## 10. Open questions

1. Personal tool, open source project or paid product? **Proposed:** open source, built for personal use first. This affects section 4 most.
2. Is Tailscale acceptable for the first version? **Proposed:** yes.
3. Should the agent share your screen or have its own? **Proposed:** your screen on Windows, a choice on Linux.
4. Which Linux desktop is used day to day, and is it X11 or Wayland? This could move Wayland earlier.

## 11. Sources

Checked on 2027-01-01.

- Claude Code: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [programmatic use](https://code.claude.com/docs/en/headless), [Remote Control](https://code.claude.com/docs/en/remote-control), [computer use](https://code.claude.com/docs/en/computer-use), [plan usage for the Agent SDK](https://support.claude.com/en/articles/15036540)
- Codex: [app-server](https://learn.chatgpt.com/docs/app-server), [remote connections](https://learn.chatgpt.com/docs/remote-connections), [computer use](https://developers.openai.com/codex/app/computer-use). The Windows and Linux findings come from search summaries, not a full read of the pages
- [ACP agent list](https://agentclientprotocol.com/get-started/agents)
- [Happy](https://github.com/slopus/happy)
- Wayland: [RemoteDesktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [KDE persistence bug](https://bugs.kde.org/show_bug.cgi?id=480235)
