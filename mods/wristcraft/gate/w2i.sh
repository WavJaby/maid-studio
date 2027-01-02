#!/usr/bin/env bash
# W2i (plan/mods/wristcraft): numbers for a coarse ring behind the full blocks. Measurement only, nothing of it is in the mod.
# One hidden game run stores the blocks out to 50 blocks around w2g's walk, a village, plains and swamp, and the game's own 240 px pictures at known
# poses (what the sky picture shows); then `w2h ring` / `w2h colour` sweep them with no game. Start through .agents/skills/leased-gate/leased.sh.
# `sweep`: only the sweeps over the last dumps. `build`: compile only. REC=<walk recording> (default: the main checkout's .tmp/pm/far/final-walk.rec).
# Dumps and pictures hold game textures: <checkout>/.tmp/watch-probe/w2i/ only.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2i
. "$ROOT/mods/wristcraft/gate/lib.sh"
REC=${REC:-$MAIN/.tmp/pm/far/final-walk.rec}
EXE=$ROOT/target/watch-host/release/w2h.exe
py(){ python -I -c 'import runpy,sys; sys.path.insert(0, sys.argv[1]); sys.argv=sys.argv[2:]; runpy.run_path(sys.argv[0], run_name="__main__")' "$(cygpath -m "$MOD/gate")" "$(cygpath -m "$MOD/gate/$1")" "${@:2}" | tr -d '\r'; }
win(){ cygpath -m "$1"; }

sweep(){
  [ -s "$W/walk.scene" ] && [ -s "$W/village.scene" ] && [ -s "$W/pictures.tsv" ] || fail "no dumps in $W"
  (cd "$MOD/host" && CARGO_TARGET_DIR="$(win "$ROOT/target/watch-host")" cargo build --release --bin w2h -j 4) > "$W/host-build.log" 2>&1 || fail "host build, see $W/host-build.log"
  py w2h_poses.py "$(win "$REC")" > "$W/poses.tsv"
  [ -s "$W/poses.tsv" ] || fail "no poses from $REC"
  local start p
  start=$(date +%s)
  "$EXE" ring walk "$(win "$W/walk.scene")" "$(win "$W/poses.tsv")" > "$W/ring-walk.txt" 2> "$W/sweep.log" || fail "ring walk, see $W/sweep.log"
  for p in village plains swamp; do
    "$EXE" ring places "$p" "$(win "$W/$p.scene")" > "$W/ring-$p.txt" 2>> "$W/sweep.log" || fail "ring $p, see $W/sweep.log"
  done
  "$EXE" ring places forest "$(win "$W/walk.scene")" > "$W/ring-forest.txt" 2>> "$W/sweep.log" || fail "ring forest, see $W/sweep.log"
  py w2i_raw.py "$(win "$W")" || fail "pictures to raw"
  "$EXE" colour "$(win "$W")" > "$W/colour.txt" 2>> "$W/sweep.log" || fail "colour, see $W/sweep.log"
  echo "note sweep_s=$(($(date +%s) - start))"
  grep -h '^SUM' "$W"/ring-*.txt "$W/colour.txt" | sed 's/^/note /'
  verdict "$(grep -q '^SUM walk ring24-48' "$W/ring-walk.txt" && grep -q '^SUM colour' "$W/colour.txt" && echo 1)" "sweep ran: $(cat "$W"/ring-*.txt | grep -c '^SUM') ring and $(grep -c '^SUM' "$W/colour.txt") colour rows"
}
[ "${1:-}" != sweep ] || { sweep; [ -z "$BAD" ] && exit 0 || exit 1; }

begin "${1:-}"
# $1 name, then the box
box(){ local p; p=$(win "$W/$1.scene"); rm -f "$W/$1.scene"; run "kill @e[type=!minecraft:player]"; sleep 2; m "box $p ${*:2}"; await "DUMP $p Ok" 1 120 | sed 's/^\[watch\] /note /'; said "BOX " | tail -1 | sed 's/^\[watch\] /note /'; }
# the game's picture from a pose, and the pose as the mod holds it (a one-cell box): $1 name, $2.. x y z yaw pitch
shoot(){
  local name=$1 p q; p=$(win "$W/pic-$1.png"); q=$(win "$W/pic-$1.pose"); shift
  # the pose may come as one word
  set -- $*
  run "tp @s $*"; sleep 3
  m "view on"; sleep 2
  m "save $p"; await "saved $p" >/dev/null
  m "box $q ${1%.*} 60 ${3%.*} ${1%.*} 60 ${3%.*}"; await "DUMP $q Ok" >/dev/null
  echo "$name" >> "$W/pictures.tsv"
}
: > "$W/pictures.tsv"
stand -240 32 0
box walk -330 30 -36 -154 112 120
n=0
# every 30th set of the walk, level and looking down
while read -r x y z yaw pitch _; do
  n=$((n + 1)); [ $((n % 30)) = 1 ] || continue
  feet=$(awk -v y="$y" 'BEGIN{printf "%.4f", y - 1.62}')
  shoot "walk$n" "$x $feet $z $yaw 0"
  shoot "walk$n-down" "$x $feet $z $yaw 25"
done < <(py w2h_poses.py "$(win "$REC")")
# the banks of W2h's river
for e in "-235.5 63 32.5 70" "-235.5 63 57.5 53" "-270.5 63 35.5 -97" "-208.5 63 13.5 37"; do
  set -- $e
  shoot "river${1%.*}_${3%.*}" "$1 $2 $3 $4 15"
done
# $1 name, $2 what to locate
place(){
  local at x z y
  at=$(ask "locate $2" | grep -o 'at \[[^]]*\]' | tail -1 | tr -d '[]' | tr ',' ' ')
  set -- $1 $at
  [ -n "${5:-}" ] || fail "locate $1: $at"
  x=$3; z=$5
  stand "$x" "$z" 0
  y=$(data Pos | awk '{printf "%d", $2}')
  echo "note place $1 at $x $y $z"
  box "$1" $((x - 52)) $((y - 30)) $((z - 52)) $((x + 52)) $((y + 50)) $((z + 52))
  local yaw
  for yaw in 0 90 180 270; do shoot "$1$yaw" "$x $y $z $yaw 5"; done
}
place village "structure minecraft:village_plains"
place plains "biome minecraft:plains"
place swamp "biome minecraft:swamp"
quit
rm -rf "$GAME/saves/$WORLD"
sweep
[ -z "$BAD" ] && exit 0 || exit 1
