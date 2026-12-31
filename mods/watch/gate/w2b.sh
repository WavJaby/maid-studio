#!/usr/bin/env bash
# W2b gate (plan/mods/watch W2b): the link played in the hidden game against the mod's own stand-in for the backend and the watch; no socket, nothing leaves the PC.
# Prints `GATE W2b PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh; `build` as the argument: compile only. Env: lib.sh.
# Recordings (game textures inside: .tmp only) and the full log: <work> = <checkout>/.tmp/watch-probe/w2b/; the layout is in src/standin.rs.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2b
. "$ROOT/mods/watch/gate/lib.sh"
begin "${1:-}"
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
rm -f "$W"/*.rec

# the setting is kept across starts: off before the access file is there
ACCESS="$GAME/config/horizon_watch"
m "remote off"; await "REMOTE " >/dev/null
mkdir -p "$ACCESS"; rm -f "$ACCESS/refused"; printf 'url=wss://watch.invalid/game\nkey=gate\n' > "$ACCESS/link.txt"

# a fresh stand-in recording to $1.rec; $2: close code to refuse the sign-in with
STANDINS=0
standin(){ STANDINS=$((STANDINS + 1)); m "standin $(cygpath -m "$W/$1.rec") ${2:-}"; await "STANDIN ready true" $STANDINS >/dev/null; }
# nth line of the mod starting with $1 that has not been seen yet
next(){ local n; n=$(said "$1" | wc -l); m "$2"; await "$1" $((n + 1)) "${3:-30}"; }

# --- a standing player: hello -> world, textures, faces; then the far picture
stand -240 32 0
measure frame-off 8
standin stand
m "remote on"
await "STANDIN sign-in ok=true" >/dev/null
line=$(await "STANDIN first set" 1 60)
ms=$(echo "$line" | field after_ms); bytes=$(echo "$line" | field bytes)
verdict "$([ "${ms:-99999}" -le 5000 ] && echo 1)" "hello to the last byte of the first set: $ms ms, $bytes bytes at 150 KB/s"
await "STANDIN far 1" 1 40 >/dev/null
next "STANDIN stand-start" "watch report stand-start" >/dev/null
measure frame-on 8
line=$(next "STANDIN stand " "watch report stand"); echo "note ${line#\[watch\] STANDIN }"
line=$(next "STATE stand" "state stand"); echo "note ${line#\[watch\] }"
verdict "$(echo "$line" | grep -q 'running=true held=0 sign=Some("The watch is in control - END' && echo 1)" "session runs, nothing held, the sign names the key"
next "STANDIN closed" "remote off" >/dev/null
line=$(python -I "$MOD/gate/record.py" first "$W/stand.rec" | tr -d '\r'); echo "note $line"
verdict "$([ "${line%% *}" = OK ] && echo 1)" "recording: game on, hello, world, textures, faces in this order: ${line#OK }"
origin=$(echo "$line" | field origin)
feet=$(data Pos | awk '{for (i = 1; i <= 3; i++) printf "%s%d", (i > 1 ? "," : ""), ($i < int($i)) ? int($i) - 1 : int($i)}')
verdict "$([ "$origin" = "$feet" ] && echo 1)" "the recording's set counts from the block the feet are in: origin $origin, feet $feet"
echo "note FRAME $(said 'RESULT frame-' | sed 's/^\[watch\] RESULT //' | field frame_ms | tr '\n' ' ')(median/p95/max ms without, with a session)"

quit
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
