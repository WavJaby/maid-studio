#!/usr/bin/env bash
# W2f and W2g gate (plan/mods/wristcraft): the far cube in the hidden game against the mod's own stand-in; no socket, nothing leaves the PC.
# Prints `GATE W2g PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh. Env: lib.sh. `build`: compile only.
# Recordings and pictures (game textures inside: .tmp only): <work> = <checkout>/.tmp/watch-probe/w2g/.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2g
. "$ROOT/mods/wristcraft/gate/lib.sh"
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }
cargo build -q --manifest-path "$MOD/host/Cargo.toml" --bin face_over > "$W/over-build.log" 2>&1 || fail "face_over build, see $W/over-build.log"
# the game's own option, as the watch's trial installation has it: a walk among trees goes up a step by itself
GAME_OPTIONS=autoJump:true
begin "${1:-}"
rm -f "$W"/*.rec "$W"/*.jpg
ACCESS="$GAME/config/wristcraft"
m "remote off"; await "REMOTE " >/dev/null
mkdir -p "$ACCESS"; rm -f "$ACCESS/refused"; printf 'url=wss://watch.invalid/game\nkey=gate\n' > "$ACCESS/link.txt"
STANDINS=0
standin(){ STANDINS=$((STANDINS + 1)); m "standin $(cygpath -m "$W/$1.rec")"; await "STANDIN ready true" $STANDINS >/dev/null; }
next(){ local n; n=$(said "$1" | wc -l); m "$2"; await "$1" $((n + 1)) "${3:-30}"; }
w(){ m "watch $*"; }
# rounds on the stand-in's screen of number $1 seen so far, over all sessions of this run
rounds_said(){ said "STANDIN face=.* rounds=$1 " | wc -l; }
# a session recorded to $1.rec until the watch has FIRST faces, each a round on the wire: six = the whole cube
FIRST=6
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

# `lead`: W2n's comparison instead of the gate: one route walked with the sky picture's eye not ahead, 0.5 s ahead and automatic, the stand-in
# answering after 100, 200 and 500 ms, each leg with a stop of 5 s.
RUNS="0:4 0.5:2 auto:2 0.5:4 auto:4 0.5:10 auto:10"
lead_run(){
  local s name=lead$1-$(($2 * 50))
  stand -240 32 0
  m "lead $1"; await "SETLEAD " $3 >/dev/null
  session "$name"; w lag $2; run "gamemode survival"
  for s in "0 50" "120 -50" "240 50"; do
    set -- $1 $2 $3 $s
    w keys jump; leg $4 9 $5 5 0 5; w keys; sleep 5
  done
  run "gamemode creative"; over
}
if [ "${1:-}" = lead ]; then
  n=0; for r in $RUNS; do n=$((n + 1)); lead_run ${r%:*} ${r#*:} $n; done
  rm -f "$W/lead.csv"
  for r in $RUNS; do
    name=lead${r%:*}-$((${r#*:} * 50)); rec=$(cygpath -m "$W/$name.rec")
    echo "note $name $(py follow "$rec")"
    stops=$(py stop "$rec"); echo "note $name STOP $stops"
    python -I "$MOD/gate/w2i_shift.py" --mode box "$rec" "$(cygpath -m "$W/lead.csv")" | tr -d '\r' | grep -E 'eyes_apart|,box48,24,pixels' | sed "s/^/note $name SHIFT /"
    verdict "$(case "$stops" in *stops=3*) [[ $stops != *[=,]-* ]] && echo 1;; esac)" "$name: after each of three stops the true eye's faces come: $stops"
  done
  python -I "$MOD/gate/w2i_shift.py" --mode lead --leads 0,0.35,0.5,0.6,0.75,0.9 "$(cygpath -m "$W/lead0-200.rec")" | tr -d '\r' | grep ',walking,.*px24' | sed 's/^/note SWEEP /'
  python -I "$MOD/gate/w2i_shift.py" --mode age "$(cygpath -m "$W/lead0-200.rec")" | tr -d '\r' | grep total_pose_to_shown_150 | sed 's/^/note AGE /'
  said "LEAD delay" | sed 's/^\[watch\]/note/'
  px(){ sed -n "s/^$1\.rec,[0-9]*,walking,box48,24,pixels,\([^,]*\),.*/\1/p" "$W/lead.csv"; }
  verdict "$(awk -v a="$(px lead0-200)" -v b="$(px lead0.5-200)" 'BEGIN{exit !(a != "" && b != "" && b + 0 < a + 0)}' && echo 1)" "walking, shift at 24 blocks, median px: $(px lead0-200) with no lead, $(px lead0.5-200) with 0.5 s"
  quit; rm -rf "$GAME/saves/$WORLD"
  [ -z "$BAD" ] && exit 0 || exit 1
fi

# --- 45 s of walking at the forest edge with jumps, three headings, turns while walking, a stop; first, since the watch side waits for this recording
stand -240 32 0
session walk
next "STANDIN x" "watch report x" >/dev/null
# jumping (survival: the key never starts a flight)
run "gamemode survival"; w keys jump
leg 0 9 50 5 0 5
leg 120 9 -50 5 0 5
leg 240 9 50 5 0 5
w keys
run "gamemode creative"; line=$(next "STANDIN walking" "watch report walking"); echo "note ${line#\[watch\] STANDIN }"
sleep 5; screen stopped; over
report walk
line=$(py walk "$(cygpath -m "$W/walk.rec")"); echo "note walk.rec $line"
lost=$(echo "$line" | field gaps)
verdict "$([ "${line%% *}" = OK ] && [ "$lost" = 0 ] && echo 1)" "a walk with more faces than the first six, poses without a missing tick: $lost gaps"
line=$(py follow "$(cygpath -m "$W/walk.rec")"); echo "note FOLLOW $line"
median=$(echo "$line" | field lag_median); p95=$(echo "$line" | field lag_p95)
verdict "$(le "$median" 4 && le "$p95" 6 && echo 1)" "eye to the eye point of the farthest face in view, blocks: median $median p95 $p95"
verdict "$(le "$(echo "$line" | field unnamed_max)" 3 && echo 1)" "faces unnamed at most $(echo "$line" | field unnamed_max)"
# W2f's walk: 299 ms between sets in the median (evidence/w2f.md); a tenth for the run's spread
ms=$(echo "$line" | field ms_between_sets); verdict "$(le "${ms%/*}" 329 && echo 1)" "sets no rarer than in W2f's walk: $ms ms between them (median/p95)"
verdict "$([ "$SCREEN_ONE" = 1 ] && echo 1)" "after a stop all six faces are of the present eye: $SCREEN"
echo "note $(said 'SESSION ' | tail -1 | sed 's/^\[watch\] //')"
echo "note RECORDING $(cygpath -m "$W/walk.rec") $(sha256sum "$W/walk.rec" | cut -d' ' -f1)"
thin=$(py follow "$(cygpath -m "$W/walk.rec")" thin); gaps_thin=$(py walk "$(cygpath -m "$W/walk.rec")" thin | field gaps); ms=$(echo "$thin" | field ms_between_sets)
verdict "$(! le "${ms%/*}" 329 && [ "${gaps_thin:-0}" -gt "$lost" ] && echo 1)" "negative control: every other set and tenth pose left out, the checks see $ms ms and $gaps_thin gaps"

# --- each rule of the cube switched off in turn, on one leg at 45 degrees to the walk: two faces in view
broken(){
  stand -240 32 0; m "break $1"; session "break-$1"; [ "$1" != cap ] || w lag 20; run "gamemode survival"; w keys jump
  leg 0 5 45 10; w keys; run "gamemode creative"; sleep 5; screen "$1"; over; m "break none"
  line=$(py follow "$(cygpath -m "$W/break-$1.rec")"); echo "note BREAK $1 $line screen=$SCREEN"
}
broken refresh
verdict "$(! le "$(echo "$line" | field lag_median)" 4 && echo 1)" "negative control: no face after the first six, lag median $(echo "$line" | field lag_median)"
broken cap
verdict "$(! le "$(echo "$line" | field unnamed_max)" 3 && echo 1)" "negative control: no cap of three, answers after 1 s: $(echo "$line" | field unnamed_max) faces unnamed"
broken none
ref=$(echo "$line" | field lag_p95)
verdict "$(le "$ref" 6 && echo 1)" "one leg at 45 degrees to the walk, two faces in view: lag p95 $ref"
broken need
verdict "$(! le "$(echo "$line" | field lag_p95)" 6 && echo 1)" "negative control: the order of the look instead of need, lag p95 $(echo "$line" | field lag_p95) (with it $ref)"
# without the standing rule six faces never come
FIRST=1; broken standing; FIRST=6
verdict "$([ "$SCREEN_ONE" != 1 ] && echo 1)" "negative control: standing rule off, after the stop $SCREEN"

# a move of 1 block, looked at within the second before the eye counts as standing; game yaw 0 = face 1 in view
step(){
  stand -240 32 0; session "$1"; sleep 3; run "tp @s ~1 ~ ~"; sleep 0.6; screen "$1"; over
  front=$(echo "$SCREEN" | cut -d, -f2)
}
step step; verdict "$(le "$front" 0.05 && echo 1)" "a move of 1 block renews the face in view before the eye stands: $front ($SCREEN)"
m "break step"; step step-off; m "break none"
verdict "$(! le "$front" 0.05 && echo 1)" "negative control: step of 2 blocks instead of 0.25, the face in view stays: $front ($SCREEN)"

# --- a face lost while nothing follows it: of the six after a move the last; give-up brings it to the eye
# Where the eye settles a tick late one face goes twice and another follows the lost one: its `shown` passes over the lost face, which only the 15 s age
# repairs. That is another case: tried again, told by the next face coming before the 2 s of the give-up.
lose(){
  local try n after
  for try in 1 2 3 4; do
    stand -240 32 0; session "$1"; sleep 2; n=$(said "STANDIN dropped far" | wc -l)
    w drop far 5; run "tp @s ~3 ~ ~"; await "STANDIN dropped far" $((n + 1)) >/dev/null; sleep 6; screen "$1"; over
    after=$(said "STANDIN dropped far\|STANDIN again far" | tail -1 | sed -n 's/.*after_ms=\([0-9]*\).*/\1/p')
    [ "${after:-9999}" -lt 1900 ] || return 0
    echo "note LOSS try $try: a face followed the lost one after $after ms"
  done
  SCREEN_ONE=; SCREEN="no run with the lost face as the last"
}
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
# W2r: the session's faces leave out the near terrain. NOT RUN YET in a game. Each is compared with the same face captured again from its eye
# without a near plane and with it N blocks ahead: N = (24 - 0.9 - 4.4) / sqrt(3), session.rs#near_cut at the full radius (the set of this place is whole).
mkdir -p "$W/cut"
line=$(py recut "$(cygpath -m "$W/forest.rec")" "$(cygpath -m "$W/cut")" 10.8); [ "$line" = OK ] || fail "cut: $line"
next "RECAPTURE done" "recapture $(cygpath -m "$W/cut/list.txt")" 120 >/dev/null
line=$(py closer "$(cygpath -m "$W/cut")"); echo "note CUT $line"
verdict "$([ "$(echo "$line" | field down)" = 1 ] && echo 1)" "a real session's faces are cut: the down face is closer to the one with the near plane than to the one without ($line)"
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
