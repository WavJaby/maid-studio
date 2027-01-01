#!/usr/bin/env bash
# W2f gate (plan/mods/watch W2f): the far cube in the hidden game against the mod's own stand-in; no socket, nothing leaves the PC.
# Prints `GATE W2f PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh. Env: lib.sh. `build`: compile only.
# Recordings and pictures (game textures inside: .tmp only): <work> = <checkout>/.tmp/watch-probe/w2f/.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2f
. "$ROOT/mods/watch/gate/lib.sh"
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
cargo build -q --manifest-path "$MOD/host/Cargo.toml" --bin face_over > "$W/over-build.log" 2>&1 || fail "face_over build, see $W/over-build.log"
# the game's own option, as the watch's trial installation has it: a walk among trees goes up a step by itself
GAME_OPTIONS=autoJump:true
begin "${1:-}"
rm -f "$W"/*.rec "$W"/*.jpg
ACCESS="$GAME/config/horizon_watch"
m "remote off"; await "REMOTE " >/dev/null
mkdir -p "$ACCESS"; rm -f "$ACCESS/refused"; printf 'url=wss://watch.invalid/game\nkey=gate\n' > "$ACCESS/link.txt"
STANDINS=0
standin(){ STANDINS=$((STANDINS + 1)); m "standin $(cygpath -m "$W/$1.rec")"; await "STANDIN ready true" $STANDINS >/dev/null; }
next(){ local n; n=$(said "$1" | wc -l); m "$2"; await "$1" $((n + 1)) "${3:-30}"; }
w(){ m "watch $*"; }
faces_seen(){ said "STANDIN face=" | wc -l; }
# whole cubes of number $1 seen so far, over all sessions of this run
rounds_said(){ said "STANDIN face=.* rounds=$1 " | wc -l; }
# a session recorded to $1.rec until its first cube is whole; SEEN2: second cubes of earlier sessions
session(){ local n; n=$(rounds_said 1); SEEN2=$(rounds_said 2); standin "$1"; next "STANDIN first set" "remote on" 60 >/dev/null; await "STANDIN face=.* rounds=1 " $((n + 1)) 60 >/dev/null; }
over(){ next "STANDIN closed" "remote off" >/dev/null; }
# the faces of the last $1 taken, in the order taken
order_of(){ said "STANDIN face=" | tail -"$1" | sed 's/.* face=\([0-9]\).*/\1/' | tr '\n' ' '; }
py(){ python -I "$MOD/gate/record.py" "$@" | tr -d '\r'; }
# cube $1: sizes, seam, encode time. The seam check is for the mapping: a right one measures 1-3 (terrain that one face has and its neighbour lacks
# counts too), a face swapped or turned above 12.
report(){
  local d; d=$W/$1; mkdir -p "$d"
  line=$(py cube "$(cygpath -m "$W/$1.rec")" "$(cygpath -m "$d")"); echo "note $1 $line"
  verdict "$(awk -v s="$(echo "$line" | field seam)" 'BEGIN{exit !(s > 0 && s < 6)}' && [ "${line%% *}" = OK ] && echo 1)" "$1: six faces join without a seam (seam $(echo "$line" | field seam))"
}

# --- 60 s of walking at the forest edge (w2a's forest place), three headings in turn, on foot; first, since the watch side waits for this recording
stand -240 32 0
session walk
next "STANDIN x" "watch report x" >/dev/null
# as w2a walks: from its forest place, each heading anew, jumping (survival: the key never starts a flight)
run "gamemode survival"; w keys jump
for yaw in 0 120 240; do run "tp @s -240.5 200 32.5"; run "execute positioned -240 0 32 positioned over motion_blocking_no_leaves run tp @s ~ ~ ~"; sleep 1; w look $yaw,0; w walk 1,0; sleep 19; w walk 0,0; done
w keys
w walk 0,0; run "gamemode creative"; line=$(next "STANDIN walking" "watch report walking"); echo "note ${line#\[watch\] STANDIN }"
over
report walk
line=$(py walk "$(cygpath -m "$W/walk.rec")"); echo "note walk.rec $line"
lost=$(echo "$line" | field gaps)
verdict "$([ "${line%% *}" = OK ] && [ "$lost" = "$(echo "$line" | field window_full)" ] && echo 1)" "a walk with two whole cubes or more, poses without a missing tick: $lost gaps"
echo "note AGE $(py age "$(cygpath -m "$W/walk.rec")")"
echo "note $(said 'SESSION ' | tail -1 | sed 's/^\[watch\] //')"
echo "note RECORDING $(cygpath -m "$W/walk.rec") $(sha256sum "$W/walk.rec" | cut -d' ' -f1)"

# --- the forest edge: one cube, standing
stand -240 32 0
measure frame-off 8
n=$(said "CUBE face" | wc -l)
session forest
echo "note FOREST $(said 'CUBE face' | tail -6 | sed 's/.*CUBE //' | tr '\n' ';')"
measure frame-cube 20
# the next round is due by age: a window of 20 s holds one
await "STANDIN face=.* rounds=2 " $((SEEN2 + 1)) 40 >/dev/null
over
report forest
broken=$(py cube "$(cygpath -m "$W/forest.rec")" "$(cygpath -m "$W/forest")" broken)
verdict "$(awk -v s="$(echo "$broken" | field seam)" 'BEGIN{exit !(s > 6)}' && echo 1)" "negative control: two faces swapped is a seam ($(echo "$broken" | field seam))"
cargo run -q --manifest-path "$MOD/host/Cargo.toml" --bin face_over -- "$(cygpath -m "$W/forest.rec")" "$(cygpath -m "$W/forest/drawn.png")" > "$W/over.log" 2>&1 && echo "note OVER $(cat "$W/over.log") $(py over "$(cygpath -m "$W/forest")" "$(cygpath -m "$W/forest/drawn.png")")"
echo "note FRAME $(said 'RESULT frame-' | sed 's/^\[watch\] RESULT //' | sed 's/\(frame-[a-z]*\) .*frame_ms=\([^ ]*\).*face_frames=\([^ ]*\) face_frame_ms=\([^ ]*\).*/\1 frame_ms=\2 face_frames=\3 face_frame_ms=\4/' | tr '\n' ';')"

# --- a jump tapped within one tick still leaves the ground
run "tp @s 0.5 200 0.5 0 0"; settle 6; run "fill -3 199 -3 3 199 3 minecraft:smooth_stone"; run "fill -3 200 -3 3 204 3 minecraft:air"; run "tp @s 0.5 200 0.5 0 0"; run "gamemode survival"; sleep 3
session tap; sleep 1
read -r _ y0 _ <<<"$(data Pos)"; top=$y0
m "watch tapjump"
for i in 1 2 3 4 5 6; do read -r _ y _ <<<"$(data Pos)"; top=$(awk -v a="$top" -v b="$y" 'BEGIN{print (b > a ? b : a)}'); done
over; run "gamemode creative"
verdict "$(awk -v a="$y0" -v b="$top" 'BEGIN{exit !(b - a > 0.3)}' && echo 1)" "a tap of jump within one tick leaves the ground: $y0 -> $top"

# --- the order follows the view: game yaw 0 = wire yaw 90 in front
order_check(){
  stand -240 32 0; session "$1"; local o; o=$(order_of 6); over; echo "$o"
}
o=$(order_check order | tail -1)
verdict "$([ "$o" = "1 2 0 4 3 5 " ] && echo 1)" "in view first, neighbours, up, behind, down: $o"
m "order off"; o=$(order_check order-off | tail -1); m "order on"
verdict "$([ "$o" != "1 2 0 4 3 5 " ] && echo 1)" "negative control: order rule off, the check sees $o"

# --- the refresh rule: a turn starts nothing, 8 blocks and 15 s do. At least one cube each: a fall after the teleport is another 8 blocks
refresh_check(){
  stand -240 32 0; session "$1"; local n; n=$(faces_seen)
  w look 90,0; sleep 2; w look 180,0; sleep 2; w look 0,0
  TURNED=$(($(faces_seen) - n))
  run "tp @s -240 ~ 44 0 0"; sleep 4; WALKED=$(($(faces_seen) - n)); n=$(faces_seen)
  sleep 17; AGED=$(($(faces_seen) - n)); over
}
refresh_check refresh
verdict "$([ "$TURNED" = 0 ] && [ "$WALKED" -ge 6 ] && [ "$AGED" -ge 6 ] && echo 1)" "faces after a turn $TURNED, 12 blocks on $WALKED, 17 s later $AGED"
m "refresh off"; refresh_check refresh-off; m "refresh on"
verdict "$([ "$WALKED" = 0 ] && [ "$AGED" = 0 ] && echo 1)" "negative control: refresh rule off, the check sees $WALKED and $AGED"

# --- a village on a platform above the forest
village
session village
echo "note VILLAGE $(said 'CUBE face' | tail -6 | sed 's/.*CUBE //' | tr '\n' ';')"
over
report village

quit
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
