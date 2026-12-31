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


# --- walking and turning by the watch's input, a teleport in the middle: a recording for the watch
STATES=0
w(){ m "watch $*"; }
run "gamemode creative"
standin walk
next "STANDIN first set" "remote on" 60 >/dev/null
sleep 2; w walk 1,0; w look 30,0; sleep 3; w look -45,5; sleep 2
run "tp @s -240 ~1 32 90 0"; sleep 2; w look 140,-5; sleep 2; w look 140,35; sleep 4; w look 140,0; w walk 0,1; sleep 2; w walk 0,0; sleep 1
next "STANDIN closed" "remote off" >/dev/null
line=$(python -I "$MOD/gate/record.py" walk "$W/walk.rec" | tr -d '\r'); echo "note walk.rec $line"
verdict "$([ "${line%% *}" = OK ] && echo 1)" "recording while walking and turning, with a teleport: ${line#OK }"
# a pose a client tick; only the watch's window may hold one back
lost=$(echo "$line" | field gaps); full=$(echo "$line" | field window_full)
verdict "$([ -n "$lost" ] && [ "$lost" = "$full" ] && echo 1)" "poses of one session without a missing tick: $lost gaps, $(echo "$line" | field ticks_missing) ticks, $full of them with the window full, of $(echo "$line" | field poses) poses"

# --- the rest: each thing the watch may do, and every way a session ends
state(){ STATES=$((STATES + 1)); next "STATE s$STATES " "state s$STATES"; }
# no key held, and the player stays where it is
still(){ local a b s; s=$(state); a=$(data Pos); sleep 1; b=$(data Pos); [ "$a" = "$b" ] && echo "$s" | grep -q ' held=0 '; }
pos(){ read -r X Y Z <<<"$(data Pos)"; }
moved(){ awk -v a="$1" -v b="$2" -v c="$3" -v d="$4" 'BEGIN{printf "%.1f", sqrt((c-a)^2+(d-b)^2)}'; }
home(){ run "tp @s 0.5 200 0.5 0 0"; sleep 1.5; }
run "tp @s 0 200 0 0 0"; settle 6
run "fill -8 199 -8 8 199 60 minecraft:smooth_stone"; run "fill -8 200 -8 8 204 60 minecraft:air"; run "gamemode survival"

standin play
next "STANDIN first set" "remote on" 60 >/dev/null
home; next "STANDIN flat-start" "watch report flat-start" >/dev/null
pos; x0=$X z0=$Z; w walk 1,0; sleep 2; w walk 0,0; sleep 1; pos; d=$(moved $x0 $z0 $X $Z)
verdict "$(still && awk -v d="$d" 'BEGIN{exit !(d > 5)}' && echo 1)" "walk: $d blocks in 2 s, then still with nothing held"
w look 90,20; sleep 1; read -r yaw pitch <<<"$(data Rotation)"
verdict "$(awk -v y="$yaw" -v p="$pitch" 'BEGIN{exit !((y-90)^2 < 1 && (p-20)^2 < 1)}' && echo 1)" "look 90,20: server rotation $yaw $pitch"
# the game's own turn goes back to the watch
run "tp @s 0.5 200 0.5 -45 10"; sleep 2; read -r yaw pitch <<<"$(data Rotation)"
verdict "$(awk -v y="$yaw" -v p="$pitch" 'BEGIN{exit !((y+45)^2 < 1 && (p-10)^2 < 1)}' && echo 1)" "a teleport turns the watch too: rotation stays $yaw $pitch"
w look 0,0

# dig: dirt by holding, at a ray beside the view
home; run "setblock 2 201 3 minecraft:dirt"; sleep 1
w hold -38.66,2.1; sleep 2.5; w end -38.66,2.1; sleep 0.5
verdict "$(holds "block 2 201 3 minecraft:air" && still && echo 1)" "dig: a held touch breaks the dirt 3 blocks away and lets go"
# place: one tap on the floor with a block in hand
run "item replace entity @s weapon.mainhand with minecraft:cobblestone 8"; sleep 0.5
w tap 0,28.4; sleep 1
verdict "$(holds "block 0 200 3 minecraft:cobblestone" && still && echo 1)" "place: one tap puts the block in hand on the floor"
run "setblock 0 200 3 minecraft:air"
# interact does nothing yet; the ray meets the lever itself, which fills a small part of its block
lever(){ home; run "setblock 2 201 4 minecraft:stone"; run "setblock 2 201 3 minecraft:lever[face=wall,facing=north]"; sleep 0.5; w interact -31.2,1.8; sleep 1.5; holds "block 2 201 3 minecraft:lever[powered=false]"; }
ok=0; lever && ok=1
verdict $ok "interact does nothing: the lever stays off"
m "list off"; broke=0; lever || broke=1; m "list on"
verdict $broke "negative control: an action outside the list (interact used as a tap) is seen by that check"
run "fill 0 200 2 2 203 6 minecraft:air"

hp(){ ask "data get entity @e[type=zombie,limit=1] Health" | grep -o 'data: [0-9.]*' | cut -d' ' -f2; }
zombie(){ home; run "kill @e[type=zombie]"; run "summon minecraft:zombie $1 {NoAI:1b,Silent:1b,PersistenceRequired:1b}"; run "time set midnight"; sleep 1.5; }
zombie "-1.0 200 3.0"; a=$(hp); w tap 31,12; sleep 1.5; b=$(hp)
verdict "$(awk -v a="$a" -v b="$b" 'BEGIN{exit !(a > 0 && b < a)}' && still && echo 1)" "one hit on a creature: health $a -> $b"
zombie "0.5 200 6.0"; run "setblock 0 201 7 minecraft:dirt"; a=$(hp)
w tap 0,7; sleep 1; w hold 0,1; sleep 2; w end 0,1; sleep 0.5; b=$(hp)
verdict "$([ -n "$a" ] && [ "$a" = "$b" ] && holds "block 0 201 7 minecraft:dirt" && echo 1)" "miss out of reach: creature 5.5 blocks away $a -> $b, dirt 6.5 blocks away stands"
run "kill @e[type=zombie]"; run "setblock 0 201 7 minecraft:air"; run "time set noon"

# silence: walking, then no input
quiet(){ home; w walk 1,0; sleep 1; next "STANDIN silent" "watch silent on" >/dev/null; }
quiet; line=$(await "STANDIN released" 1 5); ms=$(echo "$line" | field after_ms); sleep 1
verdict "$(still && [ "${ms:-0}" -ge 450 ] && [ "${ms:-9999}" -le 700 ] && echo 1)" "silence: keys released $ms ms after the last input"
sleep 4; next "STANDIN sent-silent" "watch report sent-silent" >/dev/null; line=$(said "STANDIN sent-silent" | tail -1); last=$(echo "$line" | field last_ms)
verdict "$([ "${last:-0}" -ge 4700 ] && [ "${last:-9999}" -le 5300 ] && state | grep -q 'running=false held=0' && echo 1)" "silence: sending stops, the last message $last ms after the last input"
# coming back
w walk 0,0; n=$(said "STANDIN world" | wc -l); w silent off; ok=0; await "STANDIN world" $((n + 1)) 10 >/dev/null && ok=1; sleep 2
verdict "$([ $ok = 1 ] && state | grep -q 'running=true' && echo 1)" "coming back: a new session by the next input"
m "release off"; quiet; sleep 1.5; broke=0; still || broke=1; m "release on"; w walk 0,0; w silent off; sleep 1
verdict $broke "negative control: release rule off, the same silence leaves the keys down"

# far picture after a turn
next "STANDIN look-far" "watch report look-far" >/dev/null; n=$(said "STANDIN far" | wc -l); w look 120,0; ok=0; await "STANDIN far" $((n + 1)) 15 >/dev/null && ok=1
verdict $ok "a turn of 120 degrees brings a new far picture"
w look 0,0; sleep 3
# a set and a far picture taken without a `shown`
w drop set; w walk 1,0; line=$(await "STANDIN dropped set" 1 10); w walk 0,0; line=$(await "STANDIN again set" 1 10); ms=$(echo "$line" | field after_ms)
verdict "$([ "${ms:-0}" -ge 1900 ] && [ "${ms:-9999}" -le 2800 ] && echo 1)" "a set not shown goes again as a new one after $ms ms"
sleep 3; w drop far; w look -120,0; line=$(await "STANDIN dropped far" 1 15); line=$(await "STANDIN again far" 1 10); ms=$(echo "$line" | field after_ms)
verdict "$([ "${ms:-0}" -ge 1900 ] && [ "${ms:-9999}" -le 2800 ] && echo 1)" "a far picture not shown is drawn again after $ms ms"
w look 0,0; sleep 3
# bytes a second by type, standing and walking
home; next "STANDIN x" "watch report x" >/dev/null; sleep 10; line=$(next "STANDIN stand-flat" "watch report stand-flat"); echo "note ${line#\[watch\] STANDIN }"
w walk 1,0; sleep 8; line=$(next "STANDIN walking" "watch report walking"); echo "note ${line#\[watch\] STANDIN }"; w walk 0,0

# pause menu during a session
home; w walk 1,0; sleep 1; line=$(next "PAUSE" "pause"); echo "note ${line#\[watch\] }"; sleep 1
ok=0; still && ok=1
verdict $ok "pause menu: nothing held, the player stands"
w walk 0,0; c key escape tap >> "$W/ctl.log"; sleep 1

# the End key
w walk 1,0; sleep 1; c key end tap >> "$W/ctl.log"; sleep 1
verdict "$(still && state | grep -q 'running=false' && said "STANDIN closed" >/dev/null && echo 1)" "End key: session over, connection closed, nothing held"
w walk 0,0
line=$(next "REMOTE" "remote"); echo "note ${line#\[watch\] } after End"

# the world is left
standin leave; next "STANDIN first set" "remote on" 60 >/dev/null; w walk 1,0; sleep 1
closed=$(said "STANDIN closed" | wc -l); c key escape tap >> "$W/ctl.log"; sleep 1; c screen > "$W/pause-screen.json"; c click save-and-quit-to-title >> "$W/ctl.log"
ok=0; c wait-for screen title --timeout 40 >> "$W/ctl.log" && await "STANDIN closed" $((closed + 1)) 10 >/dev/null && ok=1
verdict $ok "world left: the connection is closed"
w walk 0,0; n=$(said "STANDIN world" | wc -l); c open "$WORLD" >> "$W/ctl.log"; c wait-for loaded --timeout 90 >> "$W/ctl.log"
ok=0; await "STANDIN world" $((n + 1)) 30 >/dev/null && ok=1; sleep 2
verdict "$([ $ok = 1 ] && still && echo 1)" "world opened again: a session by itself, nothing held"
next "STANDIN closed" "remote off" >/dev/null

# a refused key, kept over a restart
opens=$(said "STANDIN open" | wc -l); standin refuse 4003; next "STANDIN sign-in ok=false" "remote on" >/dev/null; sleep 6
tries=$(($(said "STANDIN open" | wc -l) - opens)); line=$(state); echo "note ${line#\[watch\] }"
ok=0; [ $tries = 1 ] && [ -s "$ACCESS/refused" ] && echo "$line" | grep -q 'refused' && ok=1
verdict $ok "4003: $tries try, remembered on disk, the sign says so"
quit
rm -f "$GAME/watch-probe.txt"; STANDINS=0; STATES=0; PLAY=2
launch 2 854 480; c open "$WORLD" >> "$W/ctl.log"; c wait-for loaded --timeout 90 >> "$W/ctl.log"
standin restart; sleep 8; line=$(state); echo "note ${line#\[watch\] }"
verdict "$(echo "$line" | grep -q 'running=false.*refused' && [ -z "$(said "STANDIN open")" ] && ! grep -q 'watch.invalid' "$W/play2.log" && echo 1)" "4003 kept over a restart: no new try"
m "remote off"; sleep 2; next "STANDIN first set" "remote on" 60 >/dev/null
verdict "$([ -n "$(said "STANDIN sign-in ok=true")" ] && echo 1)" "permission off and on again: one new try, a session"
next "STANDIN closed" "remote off" >/dev/null

quit
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
