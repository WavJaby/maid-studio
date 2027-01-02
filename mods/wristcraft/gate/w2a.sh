#!/usr/bin/env bash
# W2a gate (plan/mods/wristcraft W2a): face sets at a forest's edge, among its trees, in a village, a yard of odd shapes and indoors. Host tests, then the hidden game: scene dumps with the camera's
# picture of each place, sets built on a thread while the player walks. Then the host report over the dumps, and once more with faces left out.
# Prints `GATE W2a PASS|FAIL <point> <numbers>`. Only one gate may run on a PC at a time; `build` as the argument: compile only. Env: lib.sh.
# `dumps` as the argument: only the host part, over the dumps of the last run; needs no lease. Pairs of pictures: <work>/<place>-camera.png, -watch.png.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2a
. "$ROOT/mods/wristcraft/gate/lib.sh"
PLACES="forest woods village yard indoors"
# a whole new set within this, ms (plan W2a)
WHOLE=250
# missing pixels of 57,600 a set may show from any pose of the margin, thin slivers between the eyes tried; none from the player's own eye
HOLES=10
# blocks a walk must cover, else it stood at a tree
FAR=15

host(){ (cd "$ROOT/mods/wristcraft/host" && CARGO_TARGET_DIR="$(cygpath -m "$ROOT/target/watch-host")" cargo "$@"); }
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }

report(){
  local p scenes=() line worst ok
  host test > "$W/host-test.log" 2>&1; ok=$?
  verdict "$([ $ok = 0 ] && echo 1)" "host tests: $(grep -h 'passed' "$W/host-test.log" | awk '{n += $4} END{print n + 0}') passed"
  host build --release > "$W/host-build.log" 2>&1 || fail "host build, see $W/host-build.log"
  for p in $PLACES; do [ -s "$W/$p.scene" ] || fail "no dump $W/$p.scene"; scenes+=("$(cygpath -m "$W/$p.scene")"); done
  "$ROOT/target/watch-host/release/w2a.exe" "${scenes[@]}" | tr -d '\r' > "$W/report.txt" || fail "report"
  # after the timed run, so that it spoils no time
  for p in $PLACES; do DROP=10 "$ROOT/target/watch-host/release/w2a.exe" "$(cygpath -m "$W/$p.scene")" | tr -d '\r' > "$W/report-drop-$p.txt" & done
  wait
  sed 's/^/note /' "$W/report.txt"
  for p in $PLACES; do
    line=$(grep "^SET $p " "$W/report.txt")
    verdict "$(awk -v r="$(echo "$line" | field records)" -v t="$(echo "$line" | field total)" -v w=$WHOLE 'BEGIN{print (r > 0 && r <= 1500 && t <= w)}')" "set $p: ${line#SET $p }"
    for kind in uncut uncut-solid uncut-near; do
      line=$(grep "^HOLES $p $kind " "$W/report.txt"); worst=$(echo "$line" | field worst)
      verdict "$([ -n "$worst" ] && [ "$worst" -le $HOLES ] && [ "$(echo "$line" | field centre)" = 0 ] && echo 1)" "holes $p $kind: ${line#HOLES $p $kind }"
    done
    worst=$(grep "^HOLES $p uncut " "$W/report-drop-$p.txt" | field centre)
    verdict "$([ "${worst:-0}" -gt $HOLES ] && echo 1)" "negative control $p: every 10th face left out shows $worst missing pixels at the centre"
  done
}
[ "${1:-}" != dumps ] || { report; [ -z "$BAD" ] && exit 0 || exit 1; }

begin "${1:-}"
# the camera's picture and the cells from the same standing player
dump(){ local p; p=$(cygpath -m "$W/$1.scene"); rm -f "$W/$1.scene"; run "kill @e[type=!minecraft:player]"; sleep 2; picture "$1-camera"; m "view off"; m "dump $p"; await "DUMP $p Ok" | sed 's/^\[watch\] /note /'; }
stand -240 32 0
dump forest
stand -240 62 0
dump woods
# walks along yaw $4 for $2 s with sets built ($3 = on) or not
walk(){ local x z x2 z2; stand -240 32 "$4"; read -r x _ z <<<"$(data Pos)"; run "gamemode survival"; sleep 1; m "live $3"; sleep 3; m "drive forward jump"; measure "$1" "$2"; m "drive stop"; sleep 0.5; read -r x2 _ z2 <<<"$(data Pos)"; echo "note MOVED $1 $(awk -v a="$x" -v b="$z" -v c="$x2" -v d="$z2" 'BEGIN{printf "%.1f", sqrt((c-a)^2+(d-b)^2)}')" | tee -a "$W/moved.txt"; m "live off"; run "gamemode creative"; }
rm -f "$W/moved.txt"
for i in 1 2 3; do walk "walk-off$i" 10 off $((i * 120 - 120)); walk "walk-on$i" 10 on $((i * 120 - 120)); done
village; dump village
for at in "-243 150 36 oak_stairs" "-242 150 36 chest" "-240 150 36 red_bed[part=foot,facing=south]" "-240 150 37 red_bed[part=head,facing=south]" "-238 150 36 oak_fence" "-237 150 36 poppy" "-236 150 36 red_stained_glass" "-241 149 35 water"; do run "setblock ${at% *} minecraft:${at##* }"; done
settle 2; dump yard
run "tp @s -252.5 151 43.5 0 10"; settle 3; dump indoors
said "WORLD\|LIVE" | sed 's/^\[watch\] /note /'
rows(){ said "RESULT walk-$1" | field frame_ms | tr '\n' ' '; }
sets=$(said "LIVE" | field sets | awk '$1 > 0' | wc -l)
whole=$(said "LIVE" | awk '!/ sets=0 /' | field whole_ms | cut -d/ -f2 | sort -g | tail -1)
near=$(awk '{print $4}' "$W/moved.txt" | sort -g | head -1)
verdict "$(awk -v n="$near" -v f=$FAR 'BEGIN{print (n >= f)}')" "the shortest walk covers $near blocks"
over=$(said "LIVE" | awk '!/ sets=0 /' | sed 's/.* records=[^/]*\/[^/]*\/\([0-9]*\).* short=\([0-9]*\).*/\1 \2/' | sort -g | tail -1)
short=$(said "LIVE" | awk '!/ sets=0 /' | field short | sort -g | tail -1)
verdict "$(awk -v r="${over%% *}" -v s="${short:-1}" 'BEGIN{print (r > 0 && r <= 1500 && s == 0)}')" "while walking: at most ${over%% *} faces in a set, $short textures without a slot"
verdict "$(awk -v s="$sets" -v w="${whole:-9999}" -v t=$WHOLE 'BEGIN{print (s == 3 && w <= t)}')" "sets while walking: whole new set 95 % within $whole ms, worst of 3 runs; frame ms median/p95/max without $(rows off)| with $(rows on)"
quit
rm -rf "$GAME/saves/$WORLD"
report
[ -z "$BAD" ] && exit 0 || exit 1
