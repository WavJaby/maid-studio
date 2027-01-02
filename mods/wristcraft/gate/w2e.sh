#!/usr/bin/env bash
# W2e gate (plan/mods/wristcraft W2e): the hidden game's mod connects over a real socket to the stand-in relay on 127.0.0.1 (host/src/bin/relay.rs:
# the W2b stand-in behind a port), by a real access file with a free port and an invented key.
# Prints `GATE W2e PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh. Env: lib.sh.
# W2E_MODE (or the argument, since leased.sh passes none): `build`: compile only. `frame`: only the frame time, without and with a session (a `note FRAME` line; FRAME_RUN names it).
# Recordings (game textures inside: .tmp only) and the logs: <work> = <checkout>/.tmp/watch-probe/w2e/.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2e
. "$ROOT/mods/wristcraft/gate/lib.sh"
MODE=${1:-${W2E_MODE:-}}
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }

cargo build -q --manifest-path "$MOD/host/Cargo.toml" --bin relay > "$W/relay-build.log" 2>&1 || fail "relay build, see $W/relay-build.log"
RELAY=$MOD/host/target/debug/relay.exe
PORT=$(python -I -c "import socket; s = socket.socket(); s.bind(('127.0.0.1', 0)); print(s.getsockname()[1])" | tr -d '\r')
SECRET=invented-$$-$RANDOM$RANDOM
RPID=; RELAYS=0; RLOG=
relay_stop(){ [ -z "$RPID" ] || { kill "$RPID" 2>/dev/null; wait "$RPID" 2>/dev/null; RPID=; }; }
trap 'relay_stop; quit; unlock' EXIT
# a new stand-in relay on the port, recording to $1.rec; $2: close code to refuse the sign-in with
relay(){
  relay_stop
  RELAYS=$((RELAYS + 1)); RLOG=$W/relay$RELAYS.log; CONTROL=$W/relay$RELAYS.ctl; : > "$CONTROL"
  "$RELAY" "$PORT" "$(cygpath -m "$W/$1.rec")" "$(cygpath -m "$CONTROL")" "$SECRET" ${2:-} > "$RLOG" 2>&1 &
  RPID=$!
  rawait "RELAY port=" 1 10 >/dev/null
}
rsaid(){ LOG=$RLOG said "$@"; }
rawait(){ LOG=$RLOG await "$@"; }
# to the stand-in; `next`: the relay's line it brings
w(){ echo "$*" >> "$CONTROL"; }
next(){ local n; n=$(rsaid "$1" | wc -l); w "$2"; rawait "$1" $((n + 1)) "${3:-30}"; }

# the game's own option, as the watch's trial installation has it: its firmware has no jump button
GAME_OPTIONS=autoJump:true
begin "$([ "$MODE" = build ] && echo build)"
rm -f "$W"/*.rec "$W"/relay*.log "$W"/relay*.ctl
ACCESS="$GAME/config/wristcraft"
# the setting is kept across starts: off before the access file is there
m "remote off"; await "REMOTE " >/dev/null
mkdir -p "$ACCESS"; rm -f "$ACCESS/refused"
access(){ printf 'url=%s\nkey=%s\n' "$1" "$SECRET" > "$ACCESS/link.txt"; }
URL=ws://127.0.0.1:$PORT/game
access "$URL"
stand -240 32 0

if [ "$MODE" = frame ]; then
  relay frame
  measure frame-off 8
  m "remote on"; rawait "STANDIN first set" 1 60 >/dev/null; rawait "STANDIN face=.* rounds=1 " 1 40 >/dev/null
  # the set and the first cube are over: a standing player's session
  sleep 5
  measure frame-on 8
  echo "note FRAME ${FRAME_RUN:-} $(said 'RESULT frame-' | sed 's/^\[watch\] RESULT //' | field frame_ms | tr '\n' ' ')(median/p95/max ms without, with a session)"
  m "remote off"; quit; rm -rf "$GAME/saves/$WORLD"; exit 0
fi

STATES=0
state(){ STATES=$((STATES + 1)); local n; n=$(said "STATE s$STATES " | wc -l); m "state s$STATES"; await "STATE s$STATES " $((n + 1)); }
still(){ local a b s; s=$(state); a=$(data Pos); sleep 1; b=$(data Pos); [ "$a" = "$b" ] && echo "$s" | grep -q ' held=0 '; }
pos(){ read -r X Y Z <<<"$(data Pos)"; }
moved(){ awk -v a="$1" -v b="$2" -v c="$3" -v d="$4" 'BEGIN{printf "%.1f", sqrt((c-a)^2+(d-b)^2)}'; }
home(){ run "tp @s 0.5 200 0.5 0 0"; sleep 1.5; }
# a session: the stand-in's first set and the sign in the game
session(){ m "remote on"; rawait "STANDIN first set" 1 60; }

# --- sign-in and the first set
relay first
line=$(session)
ms=$(echo "$line" | field after_ms); bytes=$(echo "$line" | field bytes)
ok=0; rsaid "STANDIN sign-in ok=true" >/dev/null && rsaid "RELAY connection from_loopback=true path=/game" >/dev/null && [ "${ms:-99999}" -le 5000 ] && ok=1
verdict $ok "sign-in over ws://127.0.0.1 and hello to the last byte of the first set: $ms ms, $bytes bytes"
line=$(state); ok=0; echo "$line" | grep -q 'running=true held=0 sign=Some("The watch is in control' && ok=1
verdict $ok "the session runs and the sign says so"
next "STANDIN stand " "report stand" >/dev/null
m "remote off"; line=$(rawait "RELAY peer" 1 10)
verdict "$(echo "$line" | grep -q 'closed code=1000' && echo 1)" "permission off: socket closed (${line#\[watch\] RELAY peer })"
line=$(python -I "$MOD/gate/record.py" first "$W/first.rec" | tr -d '\r'); echo "note $line"
verdict "$([ "${line%% *}" = OK ] && echo 1)" "recording of the socket: game on, hello, world, textures, faces in this order"

# --- walking by input, then up a one-block step with the game's auto-jump option (on in options.txt) and not without it
run "tp @s 0 200 0 0 0"; settle 6
run "gamemode creative"; run "fill -8 199 -8 8 199 30 minecraft:smooth_stone"; run "fill -8 200 -8 8 204 30 minecraft:air"; run "gamemode survival"
relay walk
session >/dev/null
home; pos; x0=$X z0=$Z; w walk 1,0; sleep 2; w walk 0,0; sleep 1; pos; d=$(moved $x0 $z0 $X $Z)
verdict "$(still && awk -v d="$d" 'BEGIN{exit !(d > 5)}' && echo 1)" "walk by input: $d blocks in 2 s, then still with nothing held"
# a wall two high ends the platform: held keys may not walk the player off it
run "fill -8 200 14 8 201 14 minecraft:smooth_stone"
# one block high from z=4 on
run "fill -8 200 4 8 200 13 minecraft:smooth_stone"
step(){ home; w walk 1,0; sleep 2; w walk 0,0; sleep 1.5; pos; }
step; up="y=$Y z=$Z"
verdict "$(awk -v y="$Y" -v z="$Z" 'BEGIN{exit !(y == 201 && z > 5)}' && echo 1)" "auto-jump on: input alone walks up a one-block step ($up)"
m "autojump off"; await "AUTOJUMP off Ok" >/dev/null
step; flat="y=$Y z=$Z"
verdict "$(awk -v y="$Y" -v z="$Z" 'BEGIN{exit !(y == 200 && z < 4)}' && echo 1)" "auto-jump off: the same input stops at the step ($flat)"
m "autojump on"; await "AUTOJUMP on Ok" >/dev/null
run "fill -8 200 4 8 200 13 minecraft:air"

# --- the relay is killed while walking: keys released, a new try
home; w walk 1,0; sleep 1; relay_stop; sleep 1
ok=0; still && state | grep -q 'running=false' && ok=1
verdict $ok "relay killed: session over, keys released"
# the same port again: the mod's next try finds it
start=$(date +%s); relay again; rawait "STANDIN sign-in ok=true" 1 40 >/dev/null
verdict 1 "relay killed: a new try signs in again after $(($(date +%s) - start)) s"
rawait "STANDIN first set" 1 40 >/dev/null
m "release off"; home; w walk 1,0; sleep 1; relay_stop; sleep 1; broke=0; still || broke=1
verdict $broke "negative control: release rule off, the same kill leaves the keys down"
m "release on"; relay back; rawait "STANDIN first set" 1 60 >/dev/null; w walk 0,0; sleep 1
m "remote off"; rawait "RELAY peer" 1 10 >/dev/null

# --- 4003: one try
relay refuse 4003
m "remote on"; rawait "STANDIN sign-in ok=false" 1 30 >/dev/null; sleep 8
tries=$(rsaid "STANDIN open" | wc -l); line=$(state); echo "note ${line#\[watch\] }"
ok=0; [ "$tries" = 1 ] && [ -s "$ACCESS/refused" ] && echo "$line" | grep -q 'refused' && ok=1
verdict $ok "4003: $tries try in 8 s after it, remembered on disk, the sign says so"
m "remote off"; sleep 1

# --- addresses that are not this PC's by the letter: the relay listens, nothing connects
relay forms
forms=0; bad=
for url in "ws://localhost:$PORT/game" "ws://127.0.0.2:$PORT/game" "ws://127.0.0.1@localhost:$PORT/game" "ws://127.0.0.1.example:$PORT/game" "ws://127.0.0.1/game"; do
  access "$url"; m "remote on"; sleep 3; line=$(state); forms=$((forms + 1))
  echo "$line" | grep -q "running=false held=0 sign=Some(\"Watch: the url is neither" || bad="$bad ${url%%/game}"
  m "remote off"; sleep 1
done
tries=$(rsaid "RELAY connection" | wc -l)
verdict "$([ -z "$bad" ] && [ "$tries" = 0 ] && echo 1)" "$forms wrong address forms: refused with a status (not so:${bad:- none}), $tries connections"
# the check can see a connection: the right form, on the same relay
access "$URL"; m "remote on"; rawait "RELAY connection" 1 20 >/dev/null; rawait "STANDIN first set" 1 60 >/dev/null
verdict 1 "the right address on the same relay connects"
m "remote off"; rawait "RELAY peer" 1 10 >/dev/null

# --- neither the key nor the address in the game's logs
found=$(cat "$W"/play*.log "$GAME/logs/latest.log" 2>/dev/null | grep -cE "$SECRET|127\.0\.0\.1:$PORT")
verdict "$([ "$found" = 0 ] && echo 1)" "key and address in the game's logs: $found lines"
quit
relay_stop
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
