#!/usr/bin/env python3
"""Send Claude an attachment the way the daemon would: save it in a session inbox
on the host, tell Claude where it is, and include pictures in the message itself.

Usage: attach.py OUT_DIR N picture|file|app    (N is 0-9)
  picture  Claude reads a word in an attached picture, with no tools at all
  file     Claude reads an attached PDF and copies it to a project folder
  app      Claude gives the attached PDF to a desktop app's file dialog
"""
import base64
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

import cairo

here = Path(__file__).resolve().parent
out, n, mode = Path(sys.argv[1]).resolve(), int(sys.argv[2]), sys.argv[3]
words = "BADGER TEAPOT LANTERN PICKLE ORCHARD WALRUS THIMBLE COBALT GRAVEL MITTEN".split()
word = words[n]
work = out / f"{mode}-{n}"
inbox, project = work / "inbox", work / "project"
inbox.mkdir(parents=True)
project.mkdir()


def draw(surface):
    c = cairo.Context(surface)
    c.set_source_rgb(1, 1, 1)
    c.paint()
    c.set_source_rgb(0.1, 0.1, 0.3)
    c.set_font_size(48)
    c.move_to(40, 120)
    c.show_text(word)
    c.show_page()


content = []
if mode == "picture":
    file = inbox / "photo.png"
    surface = cairo.ImageSurface(cairo.FORMAT_RGB24, 480, 200)
    draw(surface)
    surface.write_to_png(file)
    content.append({"type": "image", "source": {"type": "base64", "media_type": "image/png",
                                                "data": base64.b64encode(file.read_bytes()).decode()}})
    goal = "Which word is in the picture I attached? Reply with only the word."
    args = ["--tools", ""]
else:
    file = inbox / f"Café invoice £{n}.pdf"
    surface = cairo.PDFSurface(str(file), 480, 200)
    draw(surface)
    surface.finish()
if mode == "file":
    goal = ("Copy the attached document into the folder `paperwork` here, creating it and keeping the file name. "
            "Then reply with only the word written in the document.")
    args = ["--tools", "Read,Bash", "--add-dir", str(inbox), "--allowedTools", "Read", "Bash(mkdir *)", "Bash(cp *)"]
if mode == "app":
    goal = "In the Printer Setup app, choose the attached document as the document to print. Do not save. Then reply: done"
    server = {"command": str(here / "host/target/debug/desktop-mcp")}
    args = ["--tools", "", "--mcp-config", json.dumps({"mcpServers": {"desktop": server}}), "--allowedTools", "mcp__desktop"]
content.append({"type": "text", "text": f"{goal}\n\nAttached files, saved on this computer:\n- {file}"})

command = ["claude", "-p", "--model", os.environ.get("MODEL", "haiku"), "--strict-mcp-config", "--setting-sources", "project",
           "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", *args]
env = dict(os.environ, M0_INBOX=str(inbox), M0_ATTACH="1")
state = work / "state.json"
if mode == "app":
    command = [str(here / "desk.sh"), str(state), word, *command]
message = json.dumps({"type": "user", "message": {"role": "user", "content": content}})
log = work / "log.jsonl"
with log.open("w") as stdout, (work / "err.txt").open("w") as stderr:
    # `timeout` also stops the private desktop, which a plain kill would leave behind.
    subprocess.run(["timeout", "100", *command], input=message + "\n", cwd=project, env=env, text=True,
                   stdout=stdout, stderr=stderr)
events = [json.loads(line) for line in log.read_text().splitlines() if line.startswith("{")]
end = next((e for e in events if e["type"] == "result"), {})
reply = end.get("result", "")
tools = [c["name"].split("__")[-1] for e in events if e["type"] == "assistant"
         for c in e["message"]["content"] if c["type"] == "tool_use"]
sent = hashlib.sha256(file.read_bytes()).hexdigest()
checks = {}
if mode in ("picture", "file"):
    checks["word"] = word in reply.upper()
if mode == "file":
    copy = project / "paperwork" / file.name
    checks["copied_intact"] = copy.is_file() and hashlib.sha256(copy.read_bytes()).hexdigest() == sent
if mode == "app":
    checks["app_got_file"] = json.loads(state.read_text()).get("document_sha256") == sent
print(json.dumps({"mode": mode, "pass": all(checks.values()), **checks, "tools": tools,
                  "seconds": round(end.get("duration_ms", 0) / 1000, 1),
                  "usd": round(end.get("total_cost_usd", 0), 4), "reply": reply[:160]}, ensure_ascii=False))
