#!/bin/bash
# Start a private X11 desktop with the test app, run a command in it, clean up.
# Usage: desk.sh STATE_FILE PICTURE_WORD COMMAND...
set -eu
here=$(cd "$(dirname "$0")" && pwd)
state=$1 word=$2
shift 2
export STATE=$state WORD=$word HERE=$here PY=${PY:-python3}
exec xvfb-run -a -s "-screen 0 1280x720x24" dbus-run-session -- bash -c '
  export GTK_MODULES=gail:atk-bridge NO_AT_BRIDGE=0
  # Keep recent files and settings separate from the real profile.
  export XDG_DATA_HOME=$(mktemp -d) XDG_CONFIG_HOME=$(mktemp -d)
  openbox & wm=$!
  xterm -geometry 60x12+620+40 -T "Terminal" & term=$!
  "$PY" "$HERE/target-app/target_app.py" "$STATE" "$WORD" & app=$!
  trap "kill $app $term $wm 2>/dev/null || true" EXIT
  for _ in $(seq 50); do [ -s "$STATE" ] && break; sleep 0.1; done
  sleep 1
  export M0_APPS=${M0_APPS-target_app.py}
  "$@"' bash "$@"
