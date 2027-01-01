#!/usr/bin/env python3
"""Collect the licence texts of everything built into the host program.
Usage: licences.py > THIRD-PARTY.txt"""
import json
import subprocess
import sys
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8")
here = Path(__file__).resolve().parent
meta = json.loads(subprocess.check_output(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=here))
print("The AgenticRemote host includes the packages below. The app is built with Kotlin, Compose Multiplatform,")
print("Ktor and OkHttp (Apache License 2.0, see LICENSE) and Skia (BSD 3-Clause, https://skia.org).\n")
for p in sorted(meta["packages"], key=lambda p: p["name"]):
    if not p["source"]:
        continue
    print("=" * 80 + f"\n{p['name']} {p['version']}: {p['license']}\n{p['repository'] or ''}\n")
    for f in sorted(Path(p["manifest_path"]).parent.iterdir()):
        if f.is_file() and f.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "UNLICENSE")):
            print(f.read_text(encoding="utf-8", errors="replace").strip() + "\n")
