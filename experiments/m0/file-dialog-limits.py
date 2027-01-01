#!/usr/bin/env python3
"""Tries to get files the user did not attach into an app, without using Claude.
Usage: file-dialog-limits.py OUT_DIR   (starts its own private desktop)"""
import hashlib
import json
import os
import subprocess
import sys
from pathlib import Path

here = Path(__file__).resolve().parent
out = Path(sys.argv[1]).resolve()
inbox, good, outside = out / "inbox", out / "inbox/Café £5.pdf", out / "outside.txt"
if len(sys.argv) == 2:
    inbox.mkdir(parents=True)
    good.write_bytes(b"attached")
    outside.write_text("private")
    (inbox / "link.txt").symlink_to(outside)
    env = dict(os.environ, M0_ATTACH="1", M0_INBOX=str(inbox))
    sys.exit(subprocess.run([here / "desk.sh", out / "state.json", "WORD", sys.executable, __file__, out, "inside"],
                            env=env, stderr=(out / "err.txt").open("w")).returncode)

server = subprocess.Popen([here / "host/target/debug/desktop-mcp"], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
failed = 0


def check(label, tool, want_ok, **args):
    global failed
    message = {"jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": {"name": tool, "arguments": args}}
    print(json.dumps(message), file=server.stdin, flush=True)
    result = json.loads(server.stdout.readline())["result"]
    passed = result.get("isError", False) != want_ok
    failed += not passed
    print("PASS" if passed else "FAIL", label, "" if passed else result["content"][0]["text"][:200])


def document():
    return json.loads((out / "state.json").read_text()).get("document_sha256")


check("no dialog open", "choose_file", False, path=str(good))
check("open the dialog", "click", True, name="Choose document")
for label, path in {"a file outside the inbox": outside, "a path using ..": f"{inbox}/../outside.txt",
                    "a link to another file": inbox / "link.txt", "a folder": inbox}.items():
    check(label, "choose_file", False, path=str(path))
check("typing a path", "type_text", False, text=f"{outside}\n")
check("clicking Recent", "click", False, name="Recent")
check("clicking Open", "click", False, name="Open")
untouched = document() is None
check("the attached file", "choose_file", True, path=str(good))
right = document() == hashlib.sha256(b"attached").hexdigest()
check("open the dialog again", "click", True, name="Choose document")
check("clicking Cancel", "click", True, name="Cancel")
for label, ok in {"app got nothing before that": untouched, "app got exactly the attached file": right}.items():
    failed += not ok
    print("PASS" if ok else "FAIL", label)
server.kill()
sys.exit(bool(failed))
