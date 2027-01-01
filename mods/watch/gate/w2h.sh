#!/usr/bin/env bash
# W2h (plan/mods/watch): numbers for leaves by distance, water seen through and merging over hidden faces. Measurement only, nothing of it is in the mod.
# One hidden game run stores the blocks around w2g's walk and the river of `forest`, and once more with stained glass added; then the host sweep runs over
# the dumps, with no game. Start through .agents/skills/leased-gate/leased.sh (the times need the PC to itself). `sweep`: only the sweep over the last dumps,
# `build`: compile only. REC=<walk recording> (default: the main checkout's .tmp/pm/far/final-walk.rec). Env: lib.sh.
# Dumps hold game textures: <checkout>/.tmp/watch-probe/w2h/ only. The sweep's tables: <work>/walk.txt, <work>/river.txt.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2h
. "$ROOT/mods/watch/gate/lib.sh"
REC=${REC:-$MAIN/.tmp/pm/far/final-walk.rec}
sweep(){
  [ -s "$W/walk.scene" ] && [ -s "$W/glass.scene" ] || fail "no dumps in $W"
  (cd "$MOD/host" && CARGO_TARGET_DIR="$(cygpath -m "$ROOT/target/watch-host")" cargo build --release --bin w2h -j 4) > "$W/host-build.log" 2>&1 || fail "host build, see $W/host-build.log"
  python -I -c 'import runpy,sys; sys.path.insert(0, sys.argv[1]); sys.argv=[sys.argv[1]+"/w2h_poses.py", sys.argv[2]]; runpy.run_path(sys.argv[0], run_name="__main__")' "$(cygpath -m "$MOD/gate")" "$(cygpath -m "$REC")" | tr -d '\r' > "$W/poses.tsv"
  [ -s "$W/poses.tsv" ] || fail "no poses from $REC"
  local exe=$ROOT/target/watch-host/release/w2h.exe start
  start=$(date +%s)
  "$exe" walk "$(cygpath -m "$W/walk.scene")" "$(cygpath -m "$W/poses.tsv")" > "$W/walk.txt" 2> "$W/sweep.log" || fail "walk sweep, see $W/sweep.log"
  "$exe" river "$(cygpath -m "$W/walk.scene")" "$(cygpath -m "$W/glass.scene")" > "$W/river.txt" 2>> "$W/sweep.log" || fail "river sweep, see $W/sweep.log"
  # pixels of the hidden-face merge by kind of filler, and the search with no water against all faces; no times
  "$exe" diag "$(cygpath -m "$W/walk.scene")" "$(cygpath -m "$W/poses.tsv")" > "$W/diag.txt" 2>> "$W/sweep.log" || fail "diag, see $W/sweep.log"
  grep '^diag total' "$W/diag.txt" | sed 's/^/note /'
  echo "note sweep_s=$(($(date +%s) - start)) sets=$(wc -l < "$W/poses.tsv") rec=$(sha256sum "$REC" | cut -d' ' -f1)"
  grep -h '^SUM\|^note' "$W/walk.txt" "$W/river.txt" | sed 's/^/note /'
  verdict "$(grep -q '^SUM walk today' "$W/walk.txt" && grep -q '^SUM glass through' "$W/river.txt" && echo 1)" "sweep ran: $(grep -c '^SUM' "$W/walk.txt") walk and $(grep -c '^SUM' "$W/river.txt") river rows"
}
[ "${1:-}" != sweep ] || { sweep; [ -z "$BAD" ] && exit 0 || exit 1; }

begin "${1:-}"
box(){ local p; p=$(cygpath -m "$W/$1.scene"); rm -f "$W/$1.scene"; run "kill @e[type=!minecraft:player]"; sleep 2; m "box $p -308 36 -36 -174 104 100"; await "DUMP $p Ok" 1 120 | sed 's/^\[watch\] /note /'; said "BOX " | tail -1 | sed 's/^\[watch\] /note /'; }
stand -240 32 0
box walk
run "execute positioned -240 0 36 positioned over motion_blocking_no_leaves run fill ~-4 ~ ~ ~4 ~2 ~ minecraft:red_stained_glass keep"
settle 3
box glass
quit
rm -rf "$GAME/saves/$WORLD"
sweep
[ -z "$BAD" ] && exit 0 || exit 1
