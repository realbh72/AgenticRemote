#!/bin/bash
# Uses the Android app on a connected emulator, against the real host program and
# a stand-in for Claude Code.
# Usage: android.sh APK HOST_PROGRAM FAKE_CLAUDE SCREENSHOT_FOLDER
set -eu
apk=$1 program=$2 claude=$3 shots=$4
mkdir -p "$shots"
dir=$(mktemp -d)
mkdir "$dir/work"
HOME=$dir/work "$program" serve --data "$dir/data" --claude "$claude" >"$dir/out" &
host=$!
n=0
shot() { n=$((n + 1)); adb exec-out screencap -p >"$shots/android-$n-$1.png"; }
finish() {
  code=$?
  [ $code = 0 ] || { shot problem; adb exec-out uiautomator dump /dev/tty || true; adb logcat -d -t 200 '*:E' || true; cat "$dir/out"; }
  kill $host 2>/dev/null || true
  rm -rf "$dir"
  exit $code
}
trap finish EXIT
# Prints the centre of the first thing with this text, description or class.
find_it() {
  adb exec-out uiautomator dump /dev/tty 2>/dev/null | python3 -c '
import re, sys
want = sys.argv[1]
for node in re.findall(r"<node [^>]*>", sys.stdin.read()):
    a = dict(re.findall(r"([\w-]+)=\"([^\"]*)\"", node))
    if want in (a.get("class"),) or want in a.get("text", "") or want in a.get("content-desc", ""):
        x1, y1, x2, y2 = map(int, re.findall(r"\d+", a["bounds"]))
        print((x1 + x2) // 2, (y1 + y2) // 2)
        break
else:
    sys.exit(1)' "$1"
}
see() { for _ in $(seq 30); do at=$(find_it "$1") && return; sleep 0.5; done; echo "never saw: $1"; return 1; }
tap() { see "$1"; sleep 0.5; at=$(find_it "$1"); adb shell input tap $at; sleep 0.7; }
step() { echo "ok  $1"; }

adb reverse tcp:7717 tcp:7717
adb install -r "$apk" >/dev/null
adb shell settings put secure show_ime_with_hard_keyboard 0
for _ in $(seq 50); do grep -q 'Code:' "$dir/out" && break; sleep 0.2; done
code=$(sed -n 's/^ *Code: *//p' "$dir/out")
adb shell am start -W -n remote.agentic.app/.MainActivity >/dev/null
see 'Connect to your computer'; shot connect
tap android.widget.EditText
adb shell input text "'localhost/#pair=$code'"
sleep 1
tap 'Connect' # The title also matches, and does nothing.
adb shell input keyevent KEYCODE_BACK || true # Put the keyboard away.
sleep 1
at=$(adb exec-out uiautomator dump /dev/tty | python3 -c '
import re, sys
nodes = [n for n in re.findall(r"<node [^>]*>", sys.stdin.read()) if "text=\"Connect\"" in n]
x1, y1, x2, y2 = map(int, re.findall(r"\d+", re.search(r"bounds=\"([^\"]*)\"", nodes[-1])[1]))
print((x1 + x2) // 2, (y1 + y2) // 2)')
adb shell input tap $at
see 'Nothing here yet'; shot empty; step 'pairing'
tap 'New task'
tap android.widget.EditText
adb shell input text 'ask%sfor%sa%sfile'
adb shell input keyevent KEYCODE_BACK; sleep 1
shot new
tap 'Start task'
see 'touch x'; shot approval; step 'start a task'
# Away and back, with the connection lost in between.
adb shell input keyevent KEYCODE_HOME
adb reverse --remove tcp:7717
sleep 3
adb reverse tcp:7717 tcp:7717
adb shell am start -W -n remote.agentic.app/.MainActivity >/dev/null
tap 'Allow once'
see 'behavior'; see 'Done'; shot done; step 'approve after losing the connection'
# Killed by the system: everything comes back.
adb shell am force-stop remote.agentic.app
adb shell am start -W -n remote.agentic.app/.MainActivity >/dev/null
see 'behavior'; step 'reopen where it was left'
adb shell input keyevent KEYCODE_BACK
see 'New task'; shot tasks; step 'the Back button'
