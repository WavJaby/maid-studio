#!/usr/bin/env bash
# W2f and W2g gate (plan/mods/watch): the far cube in the hidden game against the mod's own stand-in; no socket, nothing leaves the PC.
# The walk runs under both rules of the cube (rounds; single faces by need, setting cube_single_faces) at 5 and 10 faces a second: `note TABLE` puts them side by side.
# Prints `GATE W2g PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh. Env: lib.sh. `build`: compile only.
# Recordings and pictures (game textures inside: .tmp only): <work> = <checkout>/.tmp/watch-probe/w2g/.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2g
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
# rounds on the stand-in's screen of number $1 seen so far, over all sessions of this run
rounds_said(){ said "STANDIN face=.* rounds=$1 " | wc -l; }
# a session recorded to $1.rec until its first cube is whole: FIRST rounds, six where every round is one face
FIRST=1
session(){ local n; n=$(rounds_said $FIRST); standin "$1"; next "STANDIN first set" "remote on" 60 >/dev/null; await "STANDIN face=.* rounds=$FIRST " $((n + 1)) 60 >/dev/null; }
over(){ next "STANDIN closed" "remote off" >/dev/null; }
# the faces of the last $1 taken, in the order taken
order_of(){ said "STANDIN face=" | tail -"$1" | sed 's/.* face=\([0-9]\).*/\1/' | tr '\n' ' '; }
py(){ python -I "$MOD/gate/record.py" "$@" | tr -d '\r'; }
# the stand-in's screen: how far from the present eye each face was seen from; SCREEN_ONE = 1 where all six are of the present eye
screen(){ local line; line=$(next "STANDIN screen $1 " "watch screen $1"); SCREEN=${line##*apart=}; SCREEN_ONE=$(echo "$SCREEN" | awk -F, '{for (i = 1; i <= NF; i++) if ($i == "-" || $i + 0 > 0.05) exit; print 1}'); }
# cube $1: sizes, seam, encode time. The seam check is for the mapping: a right one measures 1-3 (terrain that one face has and its neighbour lacks
# counts too), a face swapped or turned above 12.
report(){
  local d; d=$W/$1; mkdir -p "$d"
  line=$(py cube "$(cygpath -m "$W/$1.rec")" "$(cygpath -m "$d")"); echo "note $1 $line"
  verdict "$(awk -v s="$(echo "$line" | field seam)" 'BEGIN{exit !(s > 0 && s < 6)}' && [ "${line%% *}" = OK ] && echo 1)" "$1: six faces join without a seam (seam $(echo "$line" | field seam))"
}

# a number of `follow`: within BOUND
le(){ awk -v a="$1" -v b="$2" 'BEGIN{exit !(a != "" && a + 0 <= b + 0)}'; }
# walks from w2a's forest place: $1 heading, $2 seconds, each further pair a turn of the look while walking, degrees from the heading, and seconds
leg(){
  local yaw=$1 seconds=$2; shift 2
  run "tp @s -240.5 200 32.5"; run "execute positioned -240 0 32 positioned over motion_blocking_no_leaves run tp @s ~ ~ ~"; sleep 1
  w look $yaw,0; w walk 1,0; sleep $seconds
  while [ $# -gt 0 ]; do w look $((yaw + $1)),0; sleep $2; shift 2; done
  w walk 0,0
}

# which rule of the cube and how many faces a second: $1 single faces on|off, $2 faces a second
rule(){ m "single $1"; m "cube_rate $2"; if [ "$1" = on ]; then FIRST=6; else FIRST=1; fi; sleep 1; }
# --- 45 s of walking at the forest edge with jumps, three headings, turns while walking, a stop; recorded to $1.rec, the numbers in F_$1
walked(){
  local name=$1 line lost
  stand -240 32 0; rule "$2" "$3"; session "$name"
  next "STANDIN x" "watch report x" >/dev/null
  # jumping (survival: the key never starts a flight)
  run "gamemode survival"; w keys jump
  leg 0 9 50 5 0 5
  leg 120 9 -50 5 0 5
  leg 240 9 50 5 0 5
  w keys
  run "gamemode creative"; line=$(next "STANDIN walking" "watch report walking"); echo "note $name ${line#\[watch\] STANDIN }"
  sleep 5; screen "$name"; over
  line=$(py walk "$(cygpath -m "$W/$name.rec")"); echo "note $name.rec $line"
  lost=$(echo "$line" | field gaps)
  verdict "$([ "${line%% *}" = OK ] && [ "$lost" = 0 ] && echo 1)" "$name: poses without a missing tick: $lost gaps"
  line=$(py follow "$(cygpath -m "$W/$name.rec")"); echo "note FOLLOW $name $line"
  printf -v "F_$name" '%s' "$line ticks_missing=$(py walk "$(cygpath -m "$W/$name.rec")" | field ticks_missing)"
  median=$(echo "$line" | field lag_median); p95=$(echo "$line" | field lag_p95)
  verdict "$(le "$median" 4 && le "$p95" 6 && echo 1)" "$name: eye to the eye point of the farthest face in view, blocks: median $median p95 $p95"
  verdict "$(le "$(echo "$line" | field unnamed_max)" 3 && echo 1)" "$name: faces unnamed at most $(echo "$line" | field unnamed_max)"
  # W2f's walk: 299 ms between sets in the median (evidence/w2f.md); a tenth for the run's spread
  ms=$(echo "$line" | field ms_between_sets); verdict "$(le "${ms%/*}" 329 && echo 1)" "$name: sets no rarer than in W2f's walk: $ms ms between them (median/p95)"
  verdict "$([ "$SCREEN_ONE" = 1 ] && echo 1)" "$name: after a stop all six faces are of the present eye: $SCREEN"
  line=$(said 'SESSION ' | tail -1 | sed 's/^\[watch\] //'); echo "note $name $line"
  if [ "$2" = on ]; then verdict "$([ "$(echo "$line" | field cube_faces)" = "$(echo "$line" | field rounds)" ] && echo 1)" "$name: every round one face ($(echo "$line" | field cube_faces) faces, $(echo "$line" | field rounds) rounds)"
  else verdict "$([ "$(py follow "$(cygpath -m "$W/$name.rec")" | field mixed)" = 0 ] && [ "$(py follow "$(cygpath -m "$W/$name.rec")" | field judged)" -gt 100 ] && echo 1)" "$name: faces in view of one eye point"; fi
}
# the setting's default first: the watch side waits for these recordings
walked rounds5 off 5; walked single5 on 5; walked rounds10 off 10; walked single10 on 10
for key in lag_median lag_p95 lag_max each_median each_p95 weighted_median weighted_p95 step_median step_p95 step_max faces_per_s kB_per_s ms_between_sets ticks_missing mixed; do
  row="$key"; for name in rounds5 single5 rounds10 single10; do v=F_$name; row="$row $name=$(echo "${!v}" | field $key)"; done; echo "note TABLE $row"
done
for name in rounds5 single5; do report $name; echo "note RECORDING $name $(cygpath -m "$W/$name.rec") $(sha256sum "$W/$name.rec" | cut -d' ' -f1)"; done
rule off 5
thin=$(py follow "$(cygpath -m "$W/rounds5.rec")" thin); gaps_thin=$(py walk "$(cygpath -m "$W/rounds5.rec")" thin | field gaps); ms=$(echo "$thin" | field ms_between_sets)
verdict "$(! le "${ms%/*}" 329 && [ "${gaps_thin:-0}" -gt 0 ] && echo 1)" "negative control: every other set and tenth pose left out, the checks see $ms ms and $gaps_thin gaps"

# --- each rule of the cube switched off in turn, on one leg at 45 degrees to the walk: two faces in view
broken(){
  stand -240 32 0; m "break $1"; session "break-$1"; [ "$1" != cap ] || w lag 20; run "gamemode survival"; w keys jump
  leg 0 5 45 10; w keys; run "gamemode creative"; sleep 5; screen "$1"; over; m "break none"
  line=$(py follow "$(cygpath -m "$W/break-$1.rec")"); echo "note BREAK $1 $line screen=$SCREEN"
}
broken refresh
verdict "$(! le "$(echo "$line" | field lag_median)" 4 && echo 1)" "negative control: no round after the first, lag median $(echo "$line" | field lag_median)"
broken mask
verdict "$([ "$(echo "$line" | field mixed)" -gt 0 ] && echo 1)" "negative control: every face swaps alone, $(echo "$line" | field mixed) of $(echo "$line" | field judged) poses mixed"
broken cap
verdict "$(! le "$(echo "$line" | field unnamed_max)" 3 && echo 1)" "negative control: no cap of three, answers after 1 s: $(echo "$line" | field unnamed_max) faces unnamed"
broken standing
verdict "$([ "$SCREEN_ONE" != 1 ] && echo 1)" "negative control: standing rule off, after the stop $SCREEN"

# --- a face lost while nothing follows it: the round of the rest, a second after a move, loses its first; give-up brings all six to the eye
lose(){
  stand -240 32 0; session "$1"; sleep 2; n=$(said "STANDIN dropped far" | wc -l)
  run "tp @s ~3 ~ ~"; sleep 0.4; w drop far; await "STANDIN dropped far" $((n + 1)) >/dev/null; sleep 6; screen "$1"; over
}
# --- the rules of single faces switched off
rule on 5
broken none
p95=$(echo "$line" | field lag_p95); ref=$p95
verdict "$(le "$p95" 6 && echo 1)" "single faces on one leg at 45 degrees: lag p95 $p95"
broken need
verdict "$(! le "$(echo "$line" | field lag_p95)" 6 && echo 1)" "negative control: the order of the look instead of need, lag p95 $(echo "$line" | field lag_p95) (with it $ref)"
# without the standing rule six faces never come
FIRST=1; broken standing; FIRST=6
verdict "$([ "$SCREEN_ONE" != 1 ] && echo 1)" "negative control: standing rule off with single faces, after the stop $SCREEN"
# a move of 1 block, looked at within the second before the eye counts as standing; game yaw 0 = face 1 in view
step(){
  stand -240 32 0; session "$1"; sleep 3; run "tp @s ~1 ~ ~"; sleep 0.6; screen "$1"; over
  front=$(echo "$SCREEN" | cut -d, -f2)
}
step step; verdict "$(le "$front" 0.05 && echo 1)" "single faces: a move of 1 block renews the face in view before the eye stands: $front ($SCREEN)"
m "break step"; step step-off; m "break none"
verdict "$(! le "$front" 0.05 && echo 1)" "negative control: step of 2 blocks instead of 0.25, the face in view stays: $front ($SCREEN)"
lose loss-single
echo "note single faces, a face lost with others behind it (passed over by their shown, accepted): 6 s later $SCREEN"
rule off 5

lose loss
verdict "$([ "$SCREEN_ONE" = 1 ] && echo 1)" "a lost face is recovered, 6 s later all six of the present eye: $SCREEN"
m "break giveup"; lose loss-giveup; m "break none"
verdict "$([ "$SCREEN_ONE" != 1 ] && echo 1)" "negative control: nothing given up, $SCREEN"

# --- the forest edge: one cube, standing
stand -240 32 0
measure frame-off 8
session forest
echo "note FOREST $(said 'CUBE face' | tail -6 | sed 's/.*CUBE //' | tr '\n' ';')"
measure frame-cube 20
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
m "break order"; o=$(order_check order-off | tail -1); m "break none"
verdict "$([ "$o" != "1 2 0 4 3 5 " ] && echo 1)" "negative control: order rule off, the check sees $o"

# --- a village on a platform above the forest
village
session village
echo "note VILLAGE $(said 'CUBE face' | tail -6 | sed 's/.*CUBE //' | tr '\n' ';')"
over
report village

quit
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
