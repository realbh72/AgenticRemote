# M0 results

Throwaway experiments that answer the unknowns in the [project plan](../../docs/PLAN.md). This code is not the start of the product.

Run on 2027-01-01 with Claude Code 2.1.358 on Ubuntu 24.04, using a virtual X11 screen, the openbox window manager and the Haiku 5.5 model.

## Summary

| Question | Answer |
|---|---|
| Can our code approve or deny Claude's actions? | **Yes** |
| Can we stop it and resume it? | **Yes** |
| Can Claude use a screenshot from our MCP server? | **Yes**, in all 40 runs of the desktop task |
| Can we click a named control on Linux X11? | **Yes** |
| Can we do that on Windows? | **Not tested**, needs a Windows machine |
| Can we build the screen map? | **Yes** on X11, not tested on Windows |
| Does one Expressive app build for desktop and Android? | **Yes**, but the Android app has not been run on a device |
| Is Compose good enough on the web? | **Good enough to continue.** One crash and one typing fault to watch |
| Can Claude use attached files and images? | **Yes**, including handing one to a desktop app |

## Driving Claude Code

`host/src/bin/claude-drive.rs` starts the unmodified `claude` binary and talks to it over stream-JSON.

| Test | Result |
|---|---|
| Allow and deny a command | Passed on both approval routes. The command never ran before the answer |
| Answer after 75 seconds, `stdio` route | Passed |
| Answer after 75 seconds, MCP route | **Failed:** Claude gave up after 60 seconds |
| Same, with `MCP_TOOL_TIMEOUT` raised | Passed |
| Interrupt a running command | The turn ended in 21 ms, the command was gone when checked half a second later, and the session stayed usable |
| Kill Claude, then resume | Passed, with the same session ID and its memory intact |
| Run in a folder with its own hook | **The hook ran without asking.** Starting with `--setting-sources user` prevented it |

## Controlling the desktop

`host/src/lib.rs` reads windows from X11 and controls from the accessibility tree. `desktop-mcp` offers that to Claude as tools.

Ten runs each of the same task: set a printer name containing `é`, `£` and quotes, tick a box, save, then report the dialog that opens and a word that exists only as pixels. The app's own state file decides whether it passed, not Claude's reply.

| Version | Passed | Typical time |
|---|---|---|
| Tools that only said "clicked" | 6 of 10 | 27 seconds |
| Tools that report the new state and can replace text | **10 of 10** | 5.5 seconds |
| After changing how clicks and typing work (see Attachments) | **10 of 10** | 6 seconds |

- In one failed run, Claude tried to type a command into an open terminal window. The tools now refuse apps that are not approved or cannot be identified.
- Typing works whatever the keyboard layout, tested with `é £ € " @ # ~ \`.
- Password fields are blacked out in screenshots and their contents are never read.
- A terminal (xterm) exposes no accessibility information, so the map shows only its window.

This is one small app on a clean desktop. Real desktops will be harder.

## Attachments

`attach.py` saves a file in an inbox folder, as the daemon will, then tells Claude where it is. Ten runs of each:

| Test | Passed |
|---|---|
| Read a word in an attached picture, with no tools | 10 of 10 |
| Read an attached PDF and copy it to a folder, checked by SHA-256 | 10 of 10 |
| Put an attached PDF into an app through its file dialog, checked by SHA-256 | 2 of 10, then 8, then **10 of 10** |

What had to change for the last one:

- **Clicking froze the app.** Pressing a GTK button through accessibility opened the dialog inside our request, and the app then stopped answering. A real mouse click works. Accessibility requests now time out after 2 seconds.
- **The refusal message did not say what to do instead.** It now names `choose_file`.
- **Claude could have picked any listed file.** It clicked "Recent" while looking for the attachment. Now only Cancel can be clicked in a file dialog.
- **Typing was garbled when the computer was busy.** Each character now has its own key, and the path is checked before it is confirmed.

`file-dialog-limits.py` tries to get other files into the app: outside the inbox, through `..`, through a link, by typing a path and by clicking. All were refused in 3 of 3 runs.

Not covered: uploading from a phone, large files, and the separate file dialogs used by Qt, KDE, browsers, sandboxed apps and Windows.

## British English

Both tasks were written with American spellings to tempt it. Each cell is the number of replies without an American spelling in the prose.

| Instruction | CSS task | Python task |
|---|---|---|
| Original wording | 2 of 5 | 3 of 3 |
| With the extra sentence now in the plan | 5 of 5 | 2 of 3 |

Code and identifiers were left alone every time. The extra sentence was written in response to the CSS failures, so the CSS score flatters it. The samples are too small to say which wording is better overall.

## The app

`app/` is one Compose Multiplatform 1.13.0 screen using Material 3 Expressive, showing a real screen map captured by the host experiment.

| Platform | Result |
|---|---|
| Desktop | Built and rendered to pictures in light and dark |
| Android | The APK builds (34 MB, debug). **Not run**, as this container cannot run an emulator |
| Web | Built and used in Chromium |

Web results:

| Test | Result |
|---|---|
| Download size | 4.5 MB compressed |
| Time until ready | About 2 seconds locally, 3.5 to 4.1 seconds at a simulated 20 Mbit/s |
| Accessibility tree | Headings, text, buttons and the input field are all present. No real screen reader was used |
| Approve with a click | Worked, and the interface moved to "Working" |
| Typing `Café £5 "quote" @home`, 0 to 200 ms between keys | 20 of 20 correct |
| Backspace, insert in the middle, select and replace, clear and retype | 16 of 16 correct |
| Typing with no gaps while three browsers shared the processor | **Letters often arrived in the wrong order** |
| Select all and delete with no gap between them | **The page crashed in 3 of 4 runs** and stopped responding. With 50 ms or more between them, 8 of 8 were fine |

The crash is an unhandled error inside Compose: `setBaseAndExtent: There is no child at offset 21`. It is unlikely by hand on a fast computer, but a slow phone could widen the gap in which it happens.

Design fixes made after looking at the first render: **Deny** was almost invisible in dark mode, and window outlines covered the text inside them.

## Running it

Needs Rust, Xvfb, openbox, xterm, at-spi2-core, GTK 3 and Cairo for Python, Node with Playwright, JDK 21 and, for the Android app, the Android SDK with platform 37.2.

```sh
(cd host && cargo build)
host/target/debug/claude-drive allow stdio      # also: deny, slow, interrupt, resume, untrusted
./agent-desktop.sh /tmp/out 0                   # Claude operates the test app
python3 attach.py /tmp/out 0 app                # also: picture, file
python3 file-dialog-limits.py /tmp/limits       # does not use Claude
(cd app && ./gradlew :shared:render)            # pictures in app/shared/build/render
(cd app && ./gradlew :androidApp:assembleDebug :shared:wasmJsBrowserDistribution)
node app/web-check.cjs app/shared/build/dist/wasmJs/productionExecutable /tmp/web
node app/web-typing.cjs app/shared/build/dist/wasmJs/productionExecutable speed   # also: edit, clear
```

If `python3` is not the system Python, set `PY=/usr/bin/python3`. The Claude tests use your Claude allowance: each one cost about a penny or less at API prices.
