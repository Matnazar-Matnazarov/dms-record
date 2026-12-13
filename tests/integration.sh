#!/usr/bin/env bash
# Drives dms-record against a fake recorder, so nothing is actually recorded.
# Usage: tests/integration.sh [path-to-dms-record]
set -u
here="$(cd "$(dirname "$0")" && pwd)"
bin="${1:-$here/../helper/target/release/dms-record}"
tmp="$(mktemp -d)"; trap 'rm -rf "$tmp"' EXIT
export XDG_RUNTIME_DIR="$tmp/run" HOME="$tmp/home"; mkdir -p "$XDG_RUNTIME_DIR" "$HOME"
cat > "$tmp/fake-recorder" <<'FAKE'
#!/usr/bin/env bash
printf '%s\n' "$@" > "$(dirname "$0")/args.txt"
file=""; while [ $# -gt 0 ]; do [ "$1" = "-f" ] && file="$2"; shift; done
trap 'echo video > "$file"; exit 0' INT
while true; do sleep 0.1; done
FAKE
chmod +x "$tmp/fake-recorder"; export DMS_RECORD_BIN="$tmp/fake-recorder"
fail=0; check() { if eval "$2"; then echo "ok   $1"; else echo "FAIL $1"; fail=1; fi; }

check "idle status"            '[ "$("$bin" status | grep -c "\"recording\":false")" = 1 ]'
check "stop when idle fails"   '! "$bin" stop >/dev/null 2>&1'
check "start succeeds"         '"$bin" start --no-notify --fps 60 --quality high --dir "$tmp/out" | grep -q "\"status\":\"started\""'
check "recorder got options"   'grep -q "^60$" "$tmp/args.txt" && grep -q "crf=20" "$tmp/args.txt"'
check "status recording"       '"$bin" status | grep -q "\"recording\":true"'
check "second start refused"   '! "$bin" start --no-notify --dir "$tmp/out" >/dev/null 2>&1'
sleep 1
check "stop writes the file"   '"$bin" stop | grep -q "\"status\":\"stopped\"" && ls "$tmp"/out/recording_*.mp4 >/dev/null'
check "status after stop"      '"$bin" status | grep -q "\"recording\":false"'
check "list shows the file"    '"$bin" list --dir "$tmp/out" | grep -q "recording_"'
if command -v pactl >/dev/null && pactl get-default-sink >/dev/null 2>&1; then
  check "system audio flag"    '"$bin" start --no-notify --audio system --dir "$tmp/out" >/dev/null && grep -q -- "--audio=.*monitor" "$tmp/args.txt"; "$bin" stop >/dev/null'
fi
check "toggle starts"          '"$bin" toggle --no-notify --dir "$tmp/out" | grep -q started'
sleep 1
check "toggle stops"           '"$bin" toggle | grep -q stopped'
"$bin" start --no-notify --dir "$tmp/dead" >/dev/null
pid="$(sed -n 's/^pid=//p' "$XDG_RUNTIME_DIR/dms-record/state")"; sleep 0.5; kill -INT "$pid"; sleep 0.5
check "crashed recorder clears"  '"$bin" status | grep -q "\"recording\":false" && [ ! -e "$XDG_RUNTIME_DIR/dms-record/state" ]'
check "devices is JSON"        '"$bin" devices | grep -q "\"sources\""'
exit $fail
