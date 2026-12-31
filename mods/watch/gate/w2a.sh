#!/usr/bin/env bash
# W2a gate (plan/mods/watch W2a): face sets in the forest, a village and indoors. Host tests, then the hidden game: scene dumps with the camera's
# picture of each place, sets built on a thread while the player walks. Then the host report over the dumps, and once more with faces left out.
# Prints `GATE W2a PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh; `build` as the argument: compile only. Env: lib.sh.
# `dumps` as the argument: only the host part, over the dumps of the last run; needs no lease. Pairs of pictures: <work>/<place>-camera.png, -watch.png.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2a
. "$ROOT/mods/watch/gate/lib.sh"
PLACES="forest village indoors"
# a whole new set within this, ms (plan W2a)
WHOLE=250
# missing pixels of 57,600 a set may show from any pose of the margin: 0.1 %
HOLES=58

host(){ (cd "$ROOT/mods/watch/host" && CARGO_TARGET_DIR="$(cygpath -m "$ROOT/target/watch-host")" cargo "$@"); }
field(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p"; }

report(){
  local p scenes=() line worst ok
  host test > "$W/host-test.log" 2>&1; ok=$?
  verdict "$([ $ok = 0 ] && echo 1)" "host tests: $(grep -h 'passed' "$W/host-test.log" | awk '{n += $4} END{print n + 0}') passed"
  host build --release > "$W/host-build.log" 2>&1 || fail "host build, see $W/host-build.log"
  for p in $PLACES; do [ -s "$W/$p.scene" ] || fail "no dump $W/$p.scene"; scenes+=("$(cygpath -m "$W/$p.scene")"); done
  "$ROOT/target/watch-host/release/w2a.exe" "${scenes[@]}" | tr -d '\r' > "$W/report.txt" || fail "report"
  DROP=10 "$ROOT/target/watch-host/release/w2a.exe" "${scenes[@]}" | tr -d '\r' > "$W/report-drop.txt" || fail "report with faces left out"
  # the control wrote its pictures over the good ones
  "$ROOT/target/watch-host/release/w2a.exe" "${scenes[@]}" > /dev/null
  sed 's/^/note /' "$W/report.txt"
  for p in $PLACES; do
    line=$(grep "^SET $p " "$W/report.txt")
    verdict "$(awk -v r="$(echo "$line" | field records)" -v t="$(echo "$line" | field total)" -v w=$WHOLE 'BEGIN{print (r > 0 && r <= 1500 && t <= w)}')" "set $p: ${line#SET $p }"
    for kind in uncut uncut-solid; do
      line=$(grep "^HOLES $p $kind " "$W/report.txt"); worst=$(echo "$line" | field worst)
      verdict "$([ -n "$worst" ] && [ "$worst" -le $HOLES ] && [ "$(echo "$line" | field centre)" -le $HOLES ] && echo 1)" "holes $p $kind: ${line#HOLES $p $kind }"
    done
    worst=$(grep "^HOLES $p uncut " "$W/report-drop.txt" | field centre)
    verdict "$([ "${worst:-0}" -gt $HOLES ] && echo 1)" "negative control $p: every 10th face left out shows $worst missing pixels at the centre"
  done
}
[ "${1:-}" != dumps ] || { report; [ -z "$BAD" ] && exit 0 || exit 1; }

begin "${1:-}"
# the camera's picture and the cells from the same standing player
dump(){ local p; p=$(cygpath -m "$W/$1.scene"); rm -f "$W/$1.scene"; run "kill @e[type=!minecraft:player]"; sleep 2; picture "$1-camera"; m "view off"; m "dump $p"; await "DUMP $p Ok" | sed 's/^\[watch\] /note /'; }
stand -240 32 0
dump forest
# walks for $2 s with sets built ($3 = on) or not
walk(){ stand -240 32 0; run "gamemode survival"; sleep 1; m "live $3"; sleep 3; m "drive forward jump"; measure "$1" "$2"; m "drive stop"; sleep 0.5; m "live off"; run "gamemode creative"; }
for i in 1 2 3; do walk "walk-off$i" 10 off; walk "walk-on$i" 10 on; done
village; dump village
run "tp @s -252.5 151 43.5 0 10"; settle 3; dump indoors
said "WORLD\|LIVE" | sed 's/^\[watch\] /note /'
rows(){ said "RESULT walk-$1" | field frame_ms | tr '\n' ' '; }
sets=$(said "LIVE" | field sets | awk '$1 > 0' | wc -l)
whole=$(said "LIVE" | awk '!/ sets=0 /' | field whole_ms | cut -d/ -f2 | sort -g | tail -1)
verdict "$(awk -v s="$sets" -v w="${whole:-9999}" -v t=$WHOLE 'BEGIN{print (s == 3 && w <= t)}')" "sets while walking: whole new set 95 % within $whole ms, worst of 3 runs; frame ms median/p95/max without $(rows off)| with $(rows on)"
quit
rm -rf "$GAME/saves/$WORLD"
report
[ -z "$BAD" ] && exit 0 || exit 1
