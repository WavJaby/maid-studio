#!/usr/bin/env bash
# W2m (plan/mods/wristcraft): water and glass against the real background. Measurement only, nothing of it is in the mod.
# W2M_STEP=river: one hidden game run records the mod's own walk at W2h's river with red stained glass (stand-in: face sets, poses, sky rounds), stores
#   the blocks, shoots the game's 240 px pictures at poses of that walk and, over a black and white floor, every stained glass and water against the bare
#   floor; then the host sweep marks water and glass in the recording (river-blend-sky.rec).
# W2M_STEP=cut: REC recording's sky faces captured again with the cameras' near plane at each N of CUTS (default `0 11 18`), one recording per N.
# W2M_STEP=sweep (no game): the host numbers over the last dumps and recording.
# Start through .agents/skills/leased-gate/leased.sh. `build` as $1: compile only. Dumps, pictures and recordings hold game textures:
# <checkout>/.tmp/watch-probe/w2m/ only.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w2m
. "$ROOT/mods/wristcraft/gate/lib.sh"
STEP=${W2M_STEP:-river}
EXE=$ROOT/target/watch-host/release/w2h.exe
py(){ python -I -c 'import runpy,sys; sys.path.insert(0, sys.argv[1]); sys.argv=sys.argv[2:]; runpy.run_path(sys.argv[0], run_name="__main__")' "$(cygpath -m "$MOD/gate")" "$(cygpath -m "$MOD/gate/$1")" "${@:2}" | tr -d '\r'; }
win(){ cygpath -m "$1"; }
host_build(){ (cd "$MOD/host" && CARGO_TARGET_DIR="$(win "$ROOT/target/watch-host")" cargo build --release --bin w2h -j 4) > "$W/host-build.log" 2>&1 || fail "host build, see $W/host-build.log"; }

sweep(){
  [ -s "$W/river.scene" ] && [ -s "$W/river.rec" ] || fail "no dump or recording in $W, run W2M_STEP=river"
  local summary
  summary=$(python -I -c '
import struct, sys
sys.path.insert(0, sys.argv[1])
import record
sets = []; water = []; glass = []
for _, kind, body in record.records(sys.argv[2]):
    if kind == record.TO_WATCH and body[32] == 3:
        n = struct.unpack_from("<H", body, 49)[0]
        sets.append(n)
        w = sum(1 for i in range(n) if body[51 + i * 12 + 11] == 1)
        g = sum(1 for i in range(n) if body[51 + i * 12 + 11] == 3)
        water.append(w); glass.append(g)
sets.sort(); water.sort(); glass.sort()
s = lambda v: f"{v[len(v)//2]}/{v[0]}/{v[-1]}" if v else "0/0/0"
print(f"sets={len(sets)} records_median/least/most={s(sets)} water={s(water)} glass={s(glass)}")
' "$(win "$MOD/gate")" "$(win "$W/river.rec")" | tr -d '\r')
  echo "note REC $W/river.rec $summary"
  verdict "$(echo "$summary" | grep -q 'sets=[1-9]' && ! echo "$summary" | grep -q 'water=0/0/0' && echo 1)" "recording marked by mod: $summary"
}
[ "$STEP" != sweep ] || { sweep; [ -z "$BAD" ] && exit 0 || exit 1; }

GAME_OPTIONS=autoJump:true
begin "${1:-}"
box(){ local p; p=$(win "$W/$1.scene"); rm -f "$W/$1.scene"; run "kill @e[type=!minecraft:player]"; sleep 2; m "box $p ${*:2}"; await "DUMP $p Ok" 1 120 | sed 's/^\[watch\] /note /'; }
# the game's picture from a pose, and the pose as the mod holds it (a one-cell box): $1 name, $2.. x y z yaw pitch
shoot(){
  local name=$1 p q; p=$(win "$W/pic-$1.png"); q=$(win "$W/pic-$1.pose"); shift
  set -- $*
  run "tp @s $*"; sleep 2
  m "view on"; sleep 2
  m "save $p"; await "saved $p" >/dev/null
  m "box $q ${1%.*} 60 ${3%.*} ${1%.*} 60 ${3%.*}"; await "DUMP $q Ok" >/dev/null
  m "view off"
}
# red stained glass on the ground by the water, as W2h's dump had it
glaze(){
  run "execute positioned -240 0 36 positioned over motion_blocking_no_leaves run fill ~-4 ~ ~ ~4 ~2 ~ minecraft:red_stained_glass keep"
  settle 3
}
stand -240 32 0
glaze

river(){
  local ACCESS="$GAME/config/wristcraft" n
  m "remote off"; await "REMOTE " >/dev/null
  mkdir -p "$ACCESS"; rm -f "$ACCESS/refused"; printf 'url=wss://watch.invalid/game\nkey=gate\n' > "$ACCESS/link.txt"
  w(){ m "watch $*"; }
  # $1 game yaw, $2 pitch, $3 seconds walking forward, $4 standing after
  leg(){ w look "$1,$2"; sleep 0.3; [ "$3" = 0 ] || { w walk 1,0; sleep "$3"; w walk 0,0; }; sleep "$4"; }
  # $1 x, $2 z, $3 yaw: onto the ground there
  at(){ run "tp @s $1 200 $2"; run "execute positioned $1 0 $2 positioned over motion_blocking_no_leaves run tp @s ~ ~ ~ $3 15"; settle 3; w look "$3,15"; }
  rm -f "$W/river.rec"
  at -235.5 32.5 70
  m "standin $(win "$W/river.rec")"; await "STANDIN ready true" >/dev/null
  n=$(said "STANDIN face=.* rounds=6 " | wc -l); m "remote on"; await "STANDIN first set" 1 60 >/dev/null; await "STANDIN face=.* rounds=6 " $((n + 1)) 60 >/dev/null
  # at W2h's first bank: stand, walk to the water, look about, walk along it
  leg 70 15 0 3
  leg 110 25 1.2 3
  leg 70 25 0 2
  leg 20 20 0 2
  leg -30 10 0 2
  leg 160 25 1.5 3
  leg 60 35 0 3
  # two more banks of the same river
  at -270.5 35.5 -97
  leg -97 15 0 3
  leg -97 25 1.5 3
  leg -140 20 0 2
  leg -50 20 1.5 3
  at -235.5 57.5 53
  leg 53 15 0 3
  leg 53 25 1.2 3
  leg 120 15 2 2
  leg 10 15 0 2
  at -208.5 13.5 37
  leg 37 15 0 3
  leg 37 25 1.2 3
  m "watch report river"; await "STANDIN river " >/dev/null
  m "remote off"; await "STANDIN closed" >/dev/null
  [ -s "$W/river.rec" ] || fail "no recording"
  box river -308 36 -36 -154 104 100
  # pictures at every 8th set of the walk
  local i=0 x y z yaw pitch _
  py w2h_poses.py "$(win "$W/river.rec")" > "$W/river-poses.tsv"
  : > "$W/pictures.tsv"
  while read -r x y z yaw pitch _; do
    i=$((i + 1)); [ $((i % 8)) = 4 ] || continue
    shoot "river$i" "$x $(awk -v y="$y" 'BEGIN{printf "%.4f", y - 1.62}') $z $yaw $pitch"
    echo "river$i $i $x $y $z $yaw $pitch" >> "$W/pictures.tsv"
  done < <(cat "$W/river-poses.tsv")
  echo "note river sets=$(wc -l < "$W/river-poses.tsv") pictures=$(wc -l < "$W/pictures.tsv")"
}

# every glass and water over a floor of white and black concrete, seen straight down: the floor bare, then under them, from the same pose
# $1 place 0-19 of the 5 x 4, $2 block
patch(){
  local x=$((-200 + 2 * ($1 % 5))) z=$((60 + 2 * ($1 / 5)))
  run "fill $x 151 $z $((x + 1)) 151 $((z + 1)) minecraft:$2"
  echo "$1 $2" >> "$W/gallery.tsv"
}
gallery(){
  local x0=-200 z0=60 i=1 kind x z
  run "gamemode spectator"
  run "tp @s $x0 160 $z0"; settle 6
  run "fill $((x0 - 3)) 150 $((z0 - 3)) $((x0 + 12)) 156 $((z0 + 10)) minecraft:air"
  for x in $(seq 0 9); do for z in $(seq 0 7); do
    run "setblock $((x0 + x)) 150 $((z0 + z)) minecraft:$([ $(((x + z) % 2)) = 0 ] && echo white || echo black)_concrete"
  done; done
  run "fill $((x0 - 1)) 151 $((z0 - 1)) $((x0 + 10)) 151 $((z0 + 8)) minecraft:smooth_stone outline"
  # outline fills the box's faces: at one block high that is all of it, so the inside is cleared
  run "fill $x0 151 $z0 $((x0 + 9)) 151 $((z0 + 7)) minecraft:air"
  settle 6
  shoot gallery-bare "$((x0 + 5)).0 158.38 $((z0 + 4)).0 0 90"
  for kind in white_stained_glass orange_stained_glass magenta_stained_glass light_blue_stained_glass yellow_stained_glass lime_stained_glass pink_stained_glass \
      gray_stained_glass light_gray_stained_glass cyan_stained_glass purple_stained_glass blue_stained_glass brown_stained_glass green_stained_glass \
      red_stained_glass black_stained_glass glass tinted_glass; do
    patch "$i" "$kind"; i=$((i + 1))
  done
  # water last, once its neighbours stand: it would run into them
  patch 0 water
  settle 6
  shoot gallery-glazed "$((x0 + 5)).0 158.38 $((z0 + 4)).0 0 90"
  box gallery $((x0 - 2)) 149 $((z0 - 2)) $((x0 + 11)) 153 $((z0 + 9))
  run "gamemode creative"
}
rm -f "$W/gallery.tsv"

case $STEP in
  river) river; gallery;;
  cut) . "$MOD/gate/w2m_cut.sh";;
  *) fail "no step $STEP";;
esac
quit
rm -rf "$GAME/saves/$WORLD"
[ "$STEP" != river ] || sweep
[ -z "$BAD" ] && exit 0 || exit 1
