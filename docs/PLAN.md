# AgenticRemote: project plan

Status: draft 5, 2027-01-01. M0 is finished except for Windows and a real phone ([results](../experiments/m0/README.md)). Items marked **Proposed** are defaults that can still be changed.

## 1. What we are building

A remote control for a computer where you say what you want and an AI agent does it.

- The **host** is a Windows or Linux machine. Agents run there, with its files, shell and desktop.
- The **control device** is Android, Linux, Windows or a web browser. It sends goals, shows progress and answers approval requests.
- The **agent** is the real Claude Code CLI, not a chat box wired to a model API. Other agents may follow later.

Example: from a phone, "install the printer driver, print a test page and tell me if it worked". The agent uses the shell where it can, the desktop where it must, and asks before anything risky.

### Requirements from the brief

| # | Requirement | How the plan meets it |
|---|---|---|
| R1 | Host on Linux or Windows | One daemon with a desktop backend per OS |
| R2 | Control from Android, Linux, Windows or web | One Compose Multiplatform app, built for each platform |
| R3 | Works with Claude. Other AIs were in the original brief and are deferred | Claude Code sits behind a small internal interface, so another agent can be added without changing the app |
| R4 | Agentic: type a goal, it does the work | The agent CLI runs its own loop on the host |
| R5 | Not API-only, behaves like Claude Code or Codex CLI | It drives the installed `claude` CLI, so the existing login works and API keys are optional |
| R6 | Material 3 Expressive design | Google's own Compose components rather than an imitation (sections 3.5 and 6) |
| R7 | A visual summary of what is on the screen | Screen summary card (section 3.6) |
| R8 | British English in the app, and the agent told to use it | `en-GB` by default, plus a standing instruction to Claude (section 3.7) |
| R9 | Attach files and images, for Claude to read and to use on the host | Attachments are saved on the host and given to Claude (section 3.8) |

### Not in the first version

Agents other than Claude, macOS hosts, iOS, several people sharing one host, a hosted cloud service, and low-latency remote desktop for games.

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

So the differentiator is: **Claude controlling the whole computer (shell and GUI), on Linux and Windows, from any device.** Desktop control therefore comes early in the roadmap.

## 3. Architecture

```
 Control device                       Host (Windows or Linux)
+-----------------+   encrypted    +------------------------------------+
| Compose app     |   WebSocket    | agentic-remoted (daemon)           |
|  - Android      |<-------------->|  - devices, sessions, approvals    |
|  - desktop      |                |  - event log (SQLite)              |
|  - web          |                |  - Claude adapter, screen summary  |
+-----------------+                |                |                   |
                                   |            claude CLI              |
                                   |                |                   |
                                   |       desktop MCP server           |
                                   |   (see, click, type, windows)      |
                                   +------------------------------------+
```

### 3.1 Daemon

- Runs as the logged-in user, never as root or SYSTEM. On Windows a service in session 0 cannot see the desktop, so it starts at login instead.
- Owns sessions. A phone losing signal must not affect a running task.
- Writes every event to an append-only log with a sequence number. A client reconnects with "everything after N" and misses nothing.

### 3.2 Claude adapter

The adapter runs the unmodified `claude` binary with `-p` and stream-JSON in both directions. It turns Claude's output into the app's own events: text, tool call, tool result, approval request, question, usage, finished, error.

M0 settled how it works:

| Need | Method | Result |
|---|---|---|
| Approvals | `--permission-prompt-tool stdio`, answered on the same pipe | Works, and waited 75 seconds without trouble |
| Stop | An `interrupt` control message | Ended the turn and its running command, and the session stayed usable |
| Recovery | `--resume` with the session ID | Kept its memory after the process was killed |
| Extra tools | `--mcp-config` | Works |

The `stdio` approval route is what Anthropic's SDK uses, but it is not in the CLI's public documentation. The documented alternative, an MCP approval tool, **gives up after 60 seconds by default**. That would break tasks whenever the user is slow to answer. It works when `MCP_TOOL_TIMEOUT` is raised, so it is the fallback if the first route changes.

### 3.3 Desktop control

One MCP server, `agentic-desktop`, given to Claude.

Tools: `list_windows`, `focus_window`, `launch_app`, `read_ui`, `click`, `set_text`, `type_text`, `press_keys`, `scroll`, `screenshot`, `choose_file`, `wait_for`.

Rules from M0:

- **Every action reports the result.** With clicks that only said "clicked", Claude completed 6 of 10 runs and often undid its own work. Once tools returned the new state and text could be replaced, it completed 10 of 10.
- **Apps are refused unless approved, including apps we cannot identify.** In one failed run Claude tried to type into an open terminal to find another way forward.
- **Click with the mouse when the control is visible**, and use its accessibility action only when it is covered. A GTK 3 app that opens a modal dialog from inside an accessibility action stops answering until the dialog closes. Every accessibility request also has a time limit.
- **Give each typed character its own key.** Reusing one spare key garbled text when the computer was busy.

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

**Web version: keep Compose, and watch typing.** Compose is still Beta on web, so M0 tested it in Chromium:

- It downloads 4.5 MB and was ready in about 3.5 seconds on a simulated 20 Mbit/s connection.
- Headings, buttons, text and the input field all appear in the browser's accessibility tree. A real screen reader has not been tried.
- Typing and editing were correct in all 36 runs on an idle computer. With three browsers competing for the processor, **letters typed very quickly could arrive in the wrong order**. M1 found the cause in Compose and works around it in `page.js`. `app/e2e/typing.cjs` checks it on a slowed-down browser. A real phone is still to be tried.

- Selecting all and deleting with no gap between them **crashed the page** in 3 of 4 runs. A 50 ms gap was enough to avoid it.

The web app therefore reloads itself after such an error, keeps the unsent message, and reconnects. The task is unaffected because it runs on the host. If typing proves unreliable on real devices, only the browser app moves to React, and the daemon and protocol stay the same.

### 3.6 Screen summary

A card showing what is on the host's screen at a glance, without reading a full-size desktop on a phone.

It has two layers:

1. **Screen map, always available.** A thumbnail with the open windows outlined and labelled, the active window highlighted, and any dialog or error called out. It is built from the window list and accessibility tree, so it uses no AI tokens.
2. **Written summary, on request or after a major change.** One or two sentences plus key points, for example: "The printer installer is open and waiting for you to choose a connection type. Firefox is behind it with two tabs." It is written by Claude and counts towards that account's usage.

Behaviour:

- Tapping an item in the map shows a larger crop. It can also be used in a request, such as "click this".
- During desktop control, the map marks what the agent is about to click. Approval cards show the same picture.
- Every summary shows when it was captured, and is marked out of date once the screen changes.
- Where an app exposes no accessibility information, the map shows only its window and says so.

Privacy and safety:

- The written summary sends a screenshot to Anthropic, so it is off until enabled. The screen map stays between the paired devices.
- Apps can be excluded and are blacked out before an image leaves the host. Password fields are masked where the system identifies them.
- The summary runs separately with no tools, because text on the screen could contain instructions aimed at the agent.

### 3.7 British English

**App**
- `en-GB` is the default language. All text lives in resource files, so other languages can follow.
- UK formats: 1 January 2027, 24-hour time, and £ where currency appears.
- CI spell-checks interface text and documentation against a British dictionary.

**Claude**

Every session starts with a standing instruction, sent with `--append-system-prompt`:

> Use British English spelling, vocabulary and date formats in everything you write for the user, including summaries, documents, comments and commit messages. Do not change code identifiers, API names, commands, file paths, quotations or text that must match an existing source. If a project already uses another variety of English, follow the project within its files. This applies to your own sentences even when they describe code with American spelling: explain `color: gray` as a grey colour.

In M0 this never altered code. An American spelling still slipped into prose occasionally, so it is a strong preference rather than a guarantee.

The exceptions matter: without them Claude might "correct" `color` to `colour` in CSS and break it. The language is a setting, so this text follows the user's choice.

### 3.8 Attachments

Attach files and images to any message, for example "print this" with a PDF, or a photo of an error with "fix this".

**Adding them:** the system file picker and photo picker, the camera and the share menu on Android, drag and drop and paste on desktop and web. Each attachment shows its name, size, progress and a remove button before sending.

**Getting them to the host:** the app uploads over the same encrypted connection, in pieces, so a lost signal resumes instead of starting again. The daemon checks the size and SHA-256 before Claude is told about the file.

**What Claude receives:**

| Attachment | How Claude gets it | M0 result |
|---|---|---|
| Image | In the message itself, and as a file on the host | Read correctly in 10 of 10 runs |
| Any other file | As a file on the host, with its path in the message | A PDF was read and copied intact in 10 of 10 runs |
| Either, for a desktop app | `choose_file` enters it in the app's file dialog | A test app received the exact file in 10 of 10 runs |

**Rules:**

- Each session has its own inbox folder, readable only by the user. It is deleted with the session, or sooner if the user chooses. Claude can copy a file elsewhere, which follows the normal approval level.
- The sender does not control the location. The daemon removes folders, control characters and reserved Windows names from file names, and never overwrites an existing file.
- Attachments are never opened or run automatically and are never marked executable. On Windows they carry the "from the internet" mark, so the usual warnings appear.
- `choose_file` accepts only attachments from the current session. In a file dialog, Claude can click Cancel and nothing else. Without that, it could hand any file on the computer to any app.
- Text inside an attachment is content, not instructions. It gets no extra permission.
- Attachments go to Anthropic when Claude reads them, and the app says so the first time.
- **Proposed** limits: 100 MB per file and 10 files per message, both adjustable on the host.

## 4. Logins and terms

This limits the design, so it is settled up front.

- Anthropic does not allow third-party developers to offer Claude.ai login in their own applications, or to collect, store or pass on those credentials. Its terms do allow a person to sign in to the **unmodified** Claude Code binary with their own subscription.
- **Rule:** AgenticRemote launches the official CLI that the user installed and signed in to. It never shows its own Claude login, never reads credential files and never proxies model traffic.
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
| A malicious repository | `claude -p` runs a project's hooks and MCP servers **without a trust prompt**. M0 confirmed it. We must show our own "trust this folder?" step first, and use `--setting-sources user` until the folder is trusted, which stopped the hook in M0 |
| Secrets in screenshots or logs | Excluded apps and password fields are masked (section 3.6). Logs stay on the host with a retention limit. Notifications contain no content |
| An attachment is used to attack the host, or Claude passes private files to an app | Cleaned names, a private inbox, nothing opened automatically, and `choose_file` limited to attachments (section 3.8) |
| It needs to stop now | A stop button on every screen and a hotkey on the host. Stop kills the process tree and releases input |

Approval levels per session: **Ask** (default), **Auto-edit** (file edits inside the project folder allowed) and **Full auto** (must be switched on each session, with a visible warning).

One limit to be honest about: once an agent can run shell commands or control a terminal window, per-app rules are not a hard boundary. Untrusted work belongs in a VM or a separate user account.

## 6. App design: Material 3 Expressive

### Screens

1. **Hosts:** which machines are online.
2. **Sessions:** running, waiting for you, finished.
3. **Session:** goal box with an attach button, screen summary, live activity, collapsible tool calls, diffs, stop button.
4. **Approval card:** what, where, why, then Allow once, Allow for this session or Deny.
5. **Settings:** Claude login state, devices, permissions, language, appearance.

"Waiting for you" is the most important state. It sorts first and triggers a notification.

### How Expressive is used

| Element | Use |
|---|---|
| Colour | Dynamic colour from the wallpaper on Android 12 and later, and a brand palette elsewhere. Light and dark themes |
| Motion | Expressive spring motion for navigation and state changes |
| Shape | Each session state has its own shape, which morphs when the state changes |
| Wavy progress | Claude is working |
| Floating toolbar | Session actions: summarise screen, pause, stop |
| Button group | Approval choices |
| Split button | Start a task, with the model and approval level in its menu |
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

| Item | Result |
|---|---|
| Drive `claude`: approve, deny, stop, resume | **Yes** |
| Image from our MCP server reaches Claude | **Yes** |
| Control a named button on Linux X11 | **Yes** |
| Screen map on Linux X11 | **Yes** |
| Attachments: read, save and hand to an app | **Yes** on Linux X11 |
| One Expressive screen on desktop, Android and web | **Yes**, all three build. Android has not run on a device |
| Compose on the web: load time, typing, screen reader | **Yes**, with a typing fault and a crash to watch (section 3.5) |
| Named button and screen map on Windows | **Not tested** |

**Done when:** each item has a written yes or no. Windows is the only one left.

### M1: one complete path
Daemon, Claude adapter, Expressive app on Android and web, pairing, approvals, attachments, folder trust, event log and British English throughout. Windows and Linux hosts.
**Done when:** from a phone you can start a task with a photo attached, approve a command, lose signal, reconnect with nothing missing, and stop it.

**State:** built, in `host/` and `app/`. It passes this test in a phone-sized browser. It still has to pass on a real phone over Tailscale, and on Windows with the real Claude Code. Desktop control on Linux X11, the written summary and the desktop apps came early, from M2 and M3. Left for M2: Windows desktop control, the virtual display and the host stop hotkey.

### M2: desktop control and screen summary
`agentic-desktop` on Windows, Linux X11 and the Linux virtual display, with per-app permission, `choose_file` and the host stop hotkey. Screen map and written summary.
**Done when:** the same GUI task, such as changing a setting in an app with no command line, succeeds in at least 8 of 10 runs on both systems, and the summary correctly names the active window and any open dialog each time.

### M3: desktop apps and notifications
Packaged Windows and Linux apps, larger-screen layouts, and Android notifications. Notifications use the app's own connection to the host first, so no Google service or central server is required.
**Done when:** a locked Android phone is notified of an approval and it can be answered in two taps.

### M4: wider reach
Wayland desktop control (starting with whether portal consent survives a reboot on GNOME and KDE), encrypted relay, installers, automatic updates and an external security review.
**Done when:** someone else can install and pair it without help.

### Later
Live screen view and manual takeover, voice input, scheduled tasks, other agents (Codex through its app-server, others through the Agent Client Protocol), several hosts on one task, macOS and iOS.

## 8. Testing

- **Claude adapter:** replay recorded output in CI, so most tests need no account or tokens.
- **Compatibility:** run against pinned and latest Claude Code versions on a schedule, because it changes often.
- **Desktop:** a small test app with known controls, run on a Windows VM and under Xvfb.
- **Connection:** drop, reorder and repeat messages during a session.
- **Interface:** screenshot tests in light, dark, large text and phone or desktop sizes, plus accessibility checks.
- **Screen summary:** known screens with known contents, including masked apps and dialogs.
- **Attachments:** interrupted uploads, hostile file names, oversized files, and attempts to choose files that were not attached.
- **British English:** spell-check in CI, and sample tasks confirming that prose is British while code is unchanged.
- **Security:** unpaired access, replayed pairing codes, revoked devices and injected on-screen instructions.

## 9. Biggest risks

| Risk | Response |
|---|---|
| CLI interfaces or terms change | A thin adapter, version checks and a documented fallback for approvals. One known case: `--bare` is due to become the default for `claude -p`, and bare mode ignores subscription login |
| Wayland blocks unattended control | X11 and a virtual display first, with Wayland kept out of the early milestones |
| Desktop control is unreliable | Accessibility tree first, check the result after each action, measure success rates |
| Compose for web is not good enough | It passed M0 with two text entry faults, and the page recovers by reloading. A React version of the browser app is the fallback |
| Depending on one vendor | Keep the internal interface narrow enough to add another agent later |
| Anthropic ships the same thing | Be strongest on Linux, and open source |
| Too much scope for a small team | One agent and one app codebase, with nothing later started before it works |

## 10. Decisions and open questions

### Decided

| Date | Decision | Effect |
|---|---|---|
| 2027-01-01 | The project is open source | No required central service, no secrets in the repository, and contributor documents before the first public release |
| 2027-01-01 | The main Linux host runs X11 | X11 is the first Linux target. Wayland moves out of M0 and stays in the last milestone, M4 |
| 2027-01-01 | Tailscale is acceptable for the first version | No relay is needed until M4 |
| 2027-01-01 | Apache-2.0 licence | `LICENSE` added |
| 2027-01-01 | Claude only for now | The Codex and ACP adapters leave the roadmap and move to "Later" |
| 2027-01-01 | Files and images can be attached | Added to M1 for Claude, and to M2 for desktop apps |
| 2027-01-01 | A website and preview releases on GitHub | Both are published from `main`. Until M1 they offer only the demo, which does not run Claude. Confirming the Claude setup with Anthropic (section 4) still comes before the first release that does |

### Still open

1. Should the agent share your screen or have its own? **Proposed:** your screen on Windows, a choice on Linux.
2. Should written summaries appear automatically or only when asked? **Proposed:** only when asked, because they use AI allowance. The screen map is always live.
3. Should Claude be able to send files back to the control device, such as a finished document? **Proposed:** yes, using the same transfer in reverse. Not built yet.

## 11. Sources

Checked on 2027-01-01.

- Claude Code: [legal and compliance](https://code.claude.com/docs/en/legal-and-compliance), [programmatic use](https://code.claude.com/docs/en/headless), [Remote Control](https://code.claude.com/docs/en/remote-control), [computer use](https://code.claude.com/docs/en/computer-use), [plan usage for the Agent SDK](https://support.claude.com/en/articles/15036540)
- Codex: [app-server](https://learn.chatgpt.com/docs/app-server), [remote connections](https://learn.chatgpt.com/docs/remote-connections), [computer use](https://developers.openai.com/codex/app/computer-use). The Windows and Linux findings come from search summaries, not a full read of the pages
- [ACP agent list](https://agentclientprotocol.com/get-started/agents)
- Design: [Compose Material 3 releases](https://developer.android.com/jetpack/androidx/releases/compose-material3), [Compose Multiplatform 1.13](https://kotlinlang.org/docs/multiplatform/whats-new-compose-113.html), [platform stability](https://kotlinlang.org/docs/multiplatform/supported-platforms.html), [material-web](https://github.com/material-components/material-web), [m3e](https://github.com/matraic/m3e). Experimental markers were checked in the published 1.13.0 desktop package
- [Happy](https://github.com/slopus/happy)
- Wayland: [RemoteDesktop portal](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.RemoteDesktop.html), [KDE persistence bug](https://bugs.kde.org/show_bug.cgi?id=480235)
