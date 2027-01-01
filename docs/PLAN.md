# AgenticRemote: project plan

Status: draft 3, 2027-01-01. Nothing is built yet. Items marked **Proposed** are defaults that can still be changed.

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
| R2 | Control from Android, Linux, Windows or web | One Compose Multiplatform app, built for each platform |
| R3 | Works with Claude, Codex and other AIs | An adapter per agent behind one internal protocol |
| R4 | Agentic: type a goal, it does the work | The agent CLI runs its own loop on the host |
| R5 | Not API-only, behaves like Claude Code or Codex CLI | It drives the installed CLIs, so existing logins work and API keys are optional |
| R6 | Material 3 Expressive design | Google's own Compose components rather than an imitation (sections 3.5 and 6) |
| R7 | A visual summary of what is on the screen | Screen summary card (section 3.6) |
| R8 | British English in the app, and agents told to use it | `en-GB` by default, plus a standing instruction to every agent (section 3.7) |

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
| Compose app     |   WebSocket    | agentic-remoted (daemon)           |
|  - Android      |<-------------->|  - devices, sessions, approvals    |
|  - desktop      |                |  - event log (SQLite)              |
|  - web          |                |  - agent adapters, screen summary  |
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

`type_text` enters characters rather than key positions where the platform allows it, so a UK keyboard layout does not turn `"` into `@`.

### 3.4 Connection

1. **First version:** the daemon listens on localhost only and is reached over Tailscale. `tailscale serve` also supplies the HTTPS certificate that browsers need for an installable web app.
2. **Later:** an optional self-hostable relay for people without Tailscale. Both sides connect outwards and the relay carries only end-to-end encrypted data. Browser users still have to trust whoever serves the web page, so installed apps are the stronger option.

Pairing is a QR code shown on the host. It is short-lived and single-use. Each device gets its own key and can be revoked on its own.

### 3.5 Technology (**Proposed**)

- **Host: Rust.** Good access to Windows and Linux desktop APIs, and a single binary to install.
- **App: Kotlin with Compose Multiplatform**, one codebase for Android, Windows, Linux and web.
- **Protocol:** versioned JSON messages. The Rust definitions produce a JSON Schema, which produces the Kotlin types.

Material 3 Expressive decides the app framework:

| Option | Expressive support | Verdict |
|---|---|---|
| Compose Multiplatform 1.13.0 | Based on Google's Material3 1.5.0. Button groups, split buttons, floating toolbars, FAB menu, wavy progress and the motion scheme carry no experimental marker. The loading indicator and shape library still do | **Chosen** |
| React with `@m3e/react` 2.18.0 | Wide component coverage, MIT licence, but a community project not affiliated with Google | Fallback for the browser only |
| Google's `@material/web` | In maintenance mode, and its README does not mention Expressive | Rejected |

**Main risk: the web version.** Compose is stable on Android and desktop but still Beta on web. Its graphics runtime alone is 7.4 MB, and text entry and screen reader support need testing. M0 tests this. If it fails, only the browser app moves to React, and the daemon and protocol stay the same.

### 3.6 Screen summary

A card showing what is on the host's screen at a glance, without reading a full-size desktop on a phone.

It has two layers:

1. **Screen map, always available.** A thumbnail with the open windows outlined and labelled, the active window highlighted, and any dialog or error called out. It is built from the window list and accessibility tree, so it uses no AI tokens.
2. **Written summary, on request or after a major change.** One or two sentences plus key points, for example: "The printer installer is open and waiting for you to choose a connection type. Firefox is behind it with two tabs." It is written by the chosen agent and counts towards that account's usage.

Behaviour:

- Tapping an item in the map shows a larger crop. It can also be used in a request, such as "click this".
- During desktop control, the map marks what the agent is about to click. Approval cards show the same picture.
- Every summary shows when it was captured, and is marked out of date once the screen changes.
- Where an app exposes no accessibility information, the map shows only its window and says so.

Privacy and safety:

- The written summary sends a screenshot to the chosen AI provider, so it is off until enabled. The screen map stays between the paired devices.
- Apps can be excluded and are blacked out before an image leaves the host. Password fields are masked where the system identifies them.
- The summary runs separately with no tools, because text on the screen could contain instructions aimed at the agent.

### 3.7 British English

**App**
- `en-GB` is the default language. All text lives in resource files, so other languages can follow.
- UK formats: 1 January 2027, 24-hour time, and £ where currency appears.
- CI spell-checks interface text and documentation against a British dictionary.

**Agents**

Every session starts with a standing instruction:

> Use British English spelling, vocabulary and date formats in everything you write for the user, including summaries, documents, comments and commit messages. Do not change code identifiers, API names, commands, file paths, quotations or text that must match an existing source. If a project already uses another variety of English, follow the project within its files.

| Agent | How it is sent |
|---|---|
| Claude Code | `--append-system-prompt` |
| Codex | `developerInstructions` when the thread starts |
| ACP agents | System prompt field where supported, otherwise at the start of the first message |

The exceptions matter: without them an agent might "correct" `color` to `colour` in CSS and break it. The language is a setting, so this text follows the user's choice.

## 4. Logins and terms

This limits the design, so it is settled up front.

- Anthropic does not allow third-party developers to offer Claude.ai login in their own applications, or to collect, store or pass on those credentials. Its terms do allow a person to sign in to the **unmodified** Claude Code binary with their own subscription.
- **Rule:** AgenticRemote launches the official CLI that the user installed and signed in to. It never shows its own Claude login, never reads credential files and never proxies model traffic. The same rule applies to every agent.
- Anthropic tells developers building products to use API keys. The project is open source and users bring their own CLI and login, but the intended Claude setup should still be confirmed with Anthropic before the first public release.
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
| Secrets in screenshots or logs | Excluded apps and password fields are masked (section 3.6). Logs stay on the host with a retention limit. Notifications contain no content |
| It needs to stop now | A stop button on every screen and a hotkey on the host. Stop kills the process tree and releases input |

Approval levels per session: **Ask** (default), **Auto-edit** (file edits inside the project folder allowed) and **Full auto** (must be switched on each session, with a visible warning).

One limit to be honest about: once an agent can run shell commands or control a terminal window, per-app rules are not a hard boundary. Untrusted work belongs in a VM or a separate user account.

## 6. App design: Material 3 Expressive

### Screens

1. **Hosts:** which machines are online.
2. **Sessions:** running, waiting for you, finished.
3. **Session:** goal box, screen summary, live activity, collapsible tool calls, diffs, stop button.
4. **Approval card:** what, where, why, then Allow once, Allow for this session or Deny.
5. **Settings:** agents and their login state, devices, permissions, language, appearance.

"Waiting for you" is the most important state. It sorts first and triggers a notification.

### How Expressive is used

| Element | Use |
|---|---|
| Colour | Dynamic colour from the wallpaper on Android 12 and later, and a brand palette elsewhere. Light and dark themes |
| Motion | Expressive spring motion for navigation and state changes |
| Shape | Each session state has its own shape, which morphs when the state changes |
| Wavy progress | An agent is working |
| Floating toolbar | Session actions: summarise screen, pause, stop |
| Button group | Approval choices |
| Split button | Start a task, with the agent and approval level in its menu |
| Emphasised type | The current goal and "Waiting for you" |
| Adaptive layout | One pane on a phone, list and session side by side on larger screens |

### Rules

- Expression never slows a decision. Approval and stop controls do not move, morph or animate while they can be pressed.
- **Deny** and **Stop** are always visible and never hidden in a menu.
- State is never shown by colour or shape alone; there is always a text label.
- Respect the system's reduced motion setting, large text, screen readers and keyboard use.
- Components still marked experimental are wrapped in our own, so an upstream change affects one file.

## 7. Roadmap

Each milestone ends with something that can be demonstrated.

### M0: remove the unknowns
Small throwaway experiments. Any failure changes the plan before real code exists.
- [ ] Drive `claude` over stream-JSON, answer an approval from our code, interrupt, then resume.
- [ ] Do the same with `codex app-server`.
- [ ] A minimal MCP server returns a screenshot, and both agents can use the image.
- [ ] Click a named button through the accessibility tree on Windows and on Linux X11.
- [ ] Build one Expressive screen in Compose for Android, desktop and web. On web, check load time, typing and a screen reader.
- [ ] Build a screen map from the window list and accessibility tree on both systems.

**Done when:** each item has a written yes or no.

### M1: one complete path
Daemon, Claude adapter, Expressive app on Android and web, pairing, approvals, folder trust, event log and British English throughout. Windows and Linux hosts.
**Done when:** from a phone you can start a task, approve a command, lose signal, reconnect with nothing missing, and stop it.

### M2: desktop control and screen summary
`agentic-desktop` on Windows, Linux X11 and the Linux virtual display, with per-app permission and the host stop hotkey. Screen map and written summary.
**Done when:** the same GUI task, such as changing a setting in an app with no command line, succeeds in at least 8 of 10 runs on both systems, and the summary correctly names the active window and any open dialog each time.

### M3: more agents
Codex adapter and the generic ACP adapter.
**Done when:** the M1 and M2 demonstrations pass with Claude, Codex and one ACP agent, with no agent-specific code in the app.

### M4: desktop apps and notifications
Packaged Windows and Linux apps, larger-screen layouts, and Android notifications. Notifications use the app's own connection to the host first, so no Google service or central server is required.
**Done when:** a locked Android phone is notified of an approval and it can be answered in two taps.

### M5: wider reach
Wayland desktop control (starting with whether portal consent survives a reboot on GNOME and KDE), encrypted relay, installers, automatic updates and an external security review.
**Done when:** someone else can install and pair it without help.

### Later
Live screen view and manual takeover, voice input, scheduled tasks, passing work between agents, several hosts on one task, macOS and iOS.

## 8. Testing

- **Adapters:** replay recorded agent output in CI, so most tests need no account or tokens.
- **Compatibility:** run against pinned and latest CLI versions on a schedule, because the CLIs change often.
- **Desktop:** a small test app with known controls, run on a Windows VM and under Xvfb.
- **Connection:** drop, reorder and repeat messages during a session.
- **Interface:** screenshot tests in light, dark, large text and phone or desktop sizes, plus accessibility checks.
- **Screen summary:** known screens with known contents, including masked apps and dialogs.
- **British English:** spell-check in CI, and sample tasks confirming that prose is British while code is unchanged.
- **Security:** unpaired access, replayed pairing codes, revoked devices and injected on-screen instructions.

## 9. Biggest risks

| Risk | Response |
|---|---|
| CLI interfaces or terms change | Thin adapters, version checks and several agents. One known case: `--bare` is due to become the default for `claude -p`, and bare mode ignores subscription login |
| Wayland blocks unattended control | X11 and a virtual display first, with Wayland kept out of the early milestones |
| Desktop control is unreliable | Accessibility tree first, check the result after each action, measure success rates |
| Compose for web is not good enough | Tested in M0, with a React version of the browser app as the fallback |
| A vendor ships the same thing | Stay vendor-neutral and strongest on Linux |
| Too much scope for a small team | M1 uses one agent and one app codebase, with nothing later started before it works |

## 10. Decisions and open questions

### Decided

| Date | Decision | Effect |
|---|---|---|
| 2027-01-01 | The project is open source | No required central service, no secrets in the repository, and contributor documents before the first public release |
| 2027-01-01 | The main Linux host runs X11 | X11 is the first Linux target. Wayland moves out of M0 and stays in M5 |
| 2027-01-01 | Tailscale is acceptable for the first version | No relay is needed until M5 |

### Still open

1. Which licence? **Proposed:** Apache-2.0, which is permissive and includes a patent grant. AGPL-3.0 is the alternative if modified versions offered as a service should have to share their source.
2. Should the agent share your screen or have its own? **Proposed:** your screen on Windows, a choice on Linux.
3. Should written summaries appear automatically or only when asked? **Proposed:** only when asked, because they use AI allowance. The screen map is always live.

## 11. Sources

Checked on 2027-01-01.

- Claude Code: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [programmatic use](https://code.claude.com/docs/en/headless), [Remote Control](https://code.claude.com/docs/en/remote-control), [computer use](https://code.claude.com/docs/en/computer-use), [plan usage for the Agent SDK](https://support.claude.com/en/articles/15036540)
- Codex: [app-server](https://learn.chatgpt.com/docs/app-server), [remote connections](https://learn.chatgpt.com/docs/remote-connections), [computer use](https://developers.openai.com/codex/app/computer-use). The Windows and Linux findings come from search summaries, not a full read of the pages
- [ACP agent list](https://agentclientprotocol.com/get-started/agents)
- Design: [Compose Material 3 releases](https://developer.android.com/jetpack/androidx/releases/compose-material3), [Compose Multiplatform 1.13](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html), [platform stability](https://kotlinlang.org/docs/multiplatform/supported-platforms.html), [material-web](https://github.com/material-components/material-web), [m3e](https://github.com/matraic/m3e). Experimental markers were checked in the published 1.13.0 desktop package
- [Happy](https://github.com/slopus/happy)
- Wayland: [RemoteDesktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [KDE persistence bug](https://bugs.kde.org/show_bug.cgi?id=480235)
