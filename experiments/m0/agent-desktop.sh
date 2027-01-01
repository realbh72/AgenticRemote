#!/bin/bash
# Claude operates the test app using only the desktop tools. Checks the app's own
# state file and a word that exists only as pixels. Usage: agent-desktop.sh OUT_DIR N
set -eu
here=$(cd "$(dirname "$0")" && pwd)
out=$1 n=$2
words=(BADGER TEAPOT LANTERN PICKLE ORCHARD WALRUS THIMBLE COBALT GRAVEL MITTEN)
word=${words[$n]}
name="Café £$n \"back room\""
mkdir -p "$out/$n"
config=$(printf '{"mcpServers":{"desktop":{"command":"%s"}}}' "$here/host/target/debug/desktop-mcp")
prompt="On this computer, set the printer name to exactly: $name
Turn on printing on both sides, then save. Leave any dialog that appears open.
Then reply with one line of JSON and nothing else: {\"dialog\": its title, \"picture_word\": the word shown in the picture in the Printer Setup window}"
"$here/desk.sh" "$out/$n/state.json" "$word" claude -p "$prompt" --model "${MODEL:-haiku}" \
  --tools "" --strict-mcp-config --mcp-config "$config" --allowedTools "mcp__desktop" \
  --setting-sources project --output-format stream-json --verbose \
  </dev/null >"$out/$n/log.jsonl" 2>"$out/$n/err.txt" || true
python3 - "$out/$n" "$name" "$word" <<'P'
import json, sys
d, name, word = sys.argv[1:]
state = json.load(open(f"{d}/state.json"))
events = []
for line in open(f"{d}/log.jsonl"):
    if line.startswith("{"):
        events.append(json.loads(line))
tools = [c["name"].split("__")[-1] for e in events if e["type"] == "assistant"
         for c in e["message"]["content"] if c["type"] == "tool_use"]
end = next((e for e in events if e["type"] == "result"), {})
reply = end.get("result", "")
checks = {"name": state["saved"] == name, "duplex": state["duplex"],
          "dialog": "Choose connection type" in reply, "picture": word in reply.upper()}
print(json.dumps({"pass": all(checks.values()), **checks, "tools": tools,
                  "seconds": round(end.get("duration_ms", 0) / 1000, 1), "usd": round(end.get("total_cost_usd", 0), 4),
                  "reply": reply[:200]}, ensure_ascii=False))
P
