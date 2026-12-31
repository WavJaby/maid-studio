#!/usr/bin/env bash
# W1 gate (plan/mods/watch W1): builds mods/watch against the pinned engine, plays it hidden on a copy of the bench world and prints
# `GATE W1 PASS|FAIL <point> <numbers>`. Start through .agents/skills/leased-gate/leased.sh. Env as the bridge's gate/game.sh;
# W1_WORLD (default <main checkout>/refs/bench/world-26.3, only ever copied). `build` as the argument: compile only, no game; through leased.sh too.
# Pictures and the full log: <checkout>/.tmp/watch-probe/gate/.
ROOT=$(git -C "$(dirname "${BASH_SOURCE[0]}")" rev-parse --show-toplevel)
ITEM=w1
export HFB_WORK=${HFB_WORK:-$ROOT/.tmp/watch-probe/gate} HFB_INSTANCE=${HFB_INSTANCE:-watch-w1}
# the launcher defaults of leased.sh
MAIN=$(dirname "$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)")
export HFB_LAUNCHER=${HFB_LAUNCHER:-$MAIN/refs/horizon-app/launcher/horizon-launcher.exe}
export HORIZON_LAUNCHER_HOME=${HORIZON_LAUNCHER_HOME:-$(cygpath -m "$MAIN")/refs/horizon-app/gate-launcher-data}
. "$ROOT/mods/horizon-fabric-bridge/gate/game.sh"
MOD=$ROOT/mods/watch
BAD=

build(){
  "$L" instance list 2>/dev/null | grep -qF "($I)" || "$L" instance create "$I" > "$W/instance.log" 2>&1 || fail "instance create, see $W/instance.log"
  pin_engine "$I" "$W/instance.log"
  rm -rf "$W/package"; mkdir -p "$W/package"
  (cd "$MOD" && cp -r horizon-mod.toml Cargo.toml Cargo.lock src "$W/package/") || fail "package copy"
  "$L" native-build "$(cygpath -w "$W/package")" --instance "$I" --trust-native-code > "$W/build.log" 2>&1 || fail "native build, see $W/build.log"
  keep_built "$I" "$W/build.log" "$W/instance.log"
  CTL=$HORIZON_LAUNCHER_HOME/versions/$BUILT/horizon-ctl.exe
  echo "engine: $BUILT"
}

# a line for the mod
m(){ echo "$*" >> "$GAME/watch-probe.txt"; }
said(){ grep -a "^\[watch\] $1" "$W/play1.log" 2>/dev/null; }
# waits for the $2nd (1) line of the mod starting with $1, at most $3 (30) seconds
await(){
  local end=$(($(date +%s) + ${3:-30}))
  until [ "$(said "$1" | wc -l)" -ge "${2:-1}" ]; do
    [ "$(date +%s)" -lt $end ] || fail "no '$1' line from the mod, see $W/play1.log"
    sleep 0.3
  done
  said "$1" | tail -1
}
ask(){ c command "$*" | tee -a "$W/ctl.log"; }
holds(){ ask "execute if $*" | grep -qi 'test passed'; }
# `x y z` or `yaw pitch` as the server holds them
data(){ ask "data get entity @s $1" | grep -o '\[[-0-9., df]*\]' | tail -1 | tr -d '[]df' | tr ',' ' '; }
verdict(){ local ok=$1; shift; if [ "$ok" = 1 ]; then echo "GATE W1 PASS $*"; else echo "GATE W1 FAIL $*"; BAD=1; fi; }
settle(){ sleep "${1:-12}"; }
# $1 label, $2 seconds
measure(){ m "measure $1 ${2:-8}"; await "RESULT $1 " 1 $((${2:-8} + 30)) | sed 's/^\[watch\] /note /'; }
picture(){ local p; p=$(cygpath -m "$W/$1.jpg"); rm -f "$W/$1.jpg"; m "view on"; sleep 2; m "save $p"; await "saved $p" >/dev/null; }

lock
[ -z "$(pids)" ] || fail "a horizon-client is already running"
clean_home
rm -f "$W"/play*.log "$W/ctl.log" "$W"/*.jpg
build
[ "${1:-}" != build ] || { echo "note build ok"; exit 0; }
rm -rf "$GAME/saves" "$GAME/watch-probe.txt" "$GAME/logs/latest.log"; mkdir -p "$GAME/saves"
# no frame cap: 260 is Unlimited, VSync off, and no AFK throttle of a game no one touches
printf 'soundCategory_master:0.0\npauseOnLostFocus:false\nfullscreen:false\nrenderDistance:8\nmaxFps:260\nenableVsync:false\ninactivityFpsLimit:"minimized"\n' > "$GAME/options.txt"
cp -r "${W1_WORLD:-$MAIN/refs/bench/world-26.3}" "$GAME/saves/$WORLD" || fail "no bench world"
rm -f "$GAME/saves/$WORLD/session.lock"
launch 1 854 480
c open "$WORLD" >> "$W/ctl.log"
c wait-for loaded --timeout 60 >> "$W/ctl.log" || { c click open-without-a-backup >> "$W/ctl.log"; c wait-for loaded --timeout 90 >> "$W/ctl.log"; }
c state | grep -q '"screen":"playing"' || fail "world not open, see $W/ctl.log"
powershell -NoProfile -c "(Get-Process -Id $PID).Modules | ForEach-Object ModuleName" | grep -qi '^mod_horizon_watch\.dll' || fail "mod not loaded"
for cmd in "gamemode creative" "time set noon" "gamerule advance_time false" "gamerule spawn_mobs false" "weather clear"; do run "$cmd"; done

# stands the player on the ground at x z, looking level along yaw $3
stand(){ run "execute positioned $1 0 $2 positioned over motion_blocking_no_leaves run tp @s ~ ~ ~ $3 0"; settle; run "kill @e[type=!minecraft:player]"; sleep 2; }

# forest: birch
stand -240 32 0
picture forest-birch
for i in 1 2 3 4 5; do
  m "view off"; sleep 2; measure "off$i"
  m "view on"; sleep 2; measure "on$i"
done
m "blocks forest"; await "BLOCKS forest radius=24 shape=cube" >/dev/null; said "BLOCKS forest" | sed 's/^\[watch\] /note /'
# forest: dark
stand -160 80 0
picture forest-dark
# village houses (the templates, placed by command on a platform above the forest: an estimate of a village)
run "tp @s -240 151 32 0 10"; settle 6
run "fill -260 149 30 -220 149 70 minecraft:grass_block"
n=0
for at in "-256 40" "-244 42" "-232 40" "-258 54" "-244 56" "-230 54" "-252 63" "-236 63"; do
  n=$((n + 1)); set -- $at
  ask "place template minecraft:village/plains/houses/plains_small_house_$n $1 150 $2" >/dev/null
done
run "tp @s -240 151 32 0 10"; settle 8
picture village
m "blocks village"; await "BLOCKS village radius=24 shape=cube" >/dev/null; said "BLOCKS village" | sed 's/^\[watch\] /note /'
m "view off"

# four far pictures (336 x 336, 88.9 degrees) for a later size measurement (.tmp/watch-probe/far/): no entities, no hand, no HUD
FAR=$ROOT/.tmp/watch-probe/far; mkdir -p "$FAR"; rm -f "$FAR"/*.png
far(){
  local p; p=$(cygpath -m "$FAR/$1.png")
  run "kill @e[type=!minecraft:player]"; sleep 3; m "view wide"; sleep 2; m "save $p"; await "saved $p" >/dev/null; m "view off"
}
run "tp @s -240 151 32 0 10"; settle 3; far village
# inside the first house
run "tp @s -252.5 151 43.5 0 10"; settle 3; far indoors
run "tp @s -400 160 40 0 10"; settle 10; run "fill -432 149 24 -368 149 88 minecraft:grass_block"; run "tp @s -399.5 150 26 0 5"; settle 6; far plain
stand -240 32 0; far forest
run "tp @s -240 151 32 0 10"; settle 8

# copy of the blocks kept current by the hooks? changes by command, by the server's own ticks and by the player
m "keep"; await "CACHE kept" >/dev/null
for cmd in "setblock -240 150 36 minecraft:stone" "fill -238 150 36 -236 151 36 minecraft:glass" "setblock -243 152 36 minecraft:water" "setblock -241 150 37 minecraft:sand" "setblock -242 153 37 minecraft:sand"; do run "$cmd"; done
sleep 6
m "check edits"; await "CACHE edits " | sed 's/^\[watch\] /note /'
m "keep"; await "CACHE kept" 2 >/dev/null
run "tp @s -100 151 32"; settle 8; run "tp @s -240 151 32 0 10"; settle 8
m "check away-and-back"; await "CACHE away-and-back " | sed 's/^\[watch\] /note /'
run "forceload add -240 40"; m "keep"; await "CACHE kept" 3 >/dev/null
run "tp @s 600 151 32"; settle 8; run "setblock -240 152 40 minecraft:gold_block"; run "tp @s -240 151 32 0 10"; settle 8
m "check changed-while-away"; await "CACHE changed-while-away " | sed 's/^\[watch\] /note /'; run "forceload remove -240 40"

# input: a clear stone floor; each result read from the server
run "tp @s 0 200 0 0 0"; settle 6
run "fill -8 199 -8 8 199 60 minecraft:smooth_stone"; run "fill -8 200 -8 8 204 60 minecraft:air"
# survival first: it ends the flight a creative tp keeps, and it is how blocks take time to break
run "gamemode survival"
home(){ m "drive stop"; sleep 0.4; run "tp @s 0.5 200 0.5 0 0"; sleep 1; }
near(){ awk -v a="$1" -v b="$2" -v t="${3:-0.05}" 'BEGIN{d = a - b; if (d < 0) d = -d; exit !(d <= t)}'; }
# drives `$*` for 1.5 s from home; sets X Z (server position a second after), ms (release delay) and STILL
walk(){
  home; local n x2 z2; n=$(said released | wc -l)
  m "drive $*"; sleep 1.5; m "drive stop"; ms=$(await released $((n + 1)) 5); ms=${ms#*after_ms=}; ms=${ms%% *}
  sleep 1; read -r X _ Z <<<"$(data Pos)"; sleep 0.7; read -r x2 _ z2 <<<"$(data Pos)"
  STILL=0; near "$X" "$x2" && near "$Z" "$z2" && STILL=1
}
walk forward; z_key=$Z
verdict "$([ $STILL = 1 ] && awk -v z="$Z" -v ms="$ms" 'BEGIN{exit !(z > 3 && ms <= 300)}' && echo 1)" "input walk by key and release: z 0.50 -> $Z, then still=$STILL, keys released $ms ms after the last message"
walk walk=1,0; z_full=$Z; walk walk=0.5,0; z_half=$Z; walk walk=0,0.5; x_side=$X
ratio=$(awk -v f="$z_full" -v h="$z_half" 'BEGIN{printf "%.2f", (h - 0.5) / (f - 0.5)}')
verdict "$([ $STILL = 1 ] && near "$ratio" 0.5 0.1 && near "$z_full" "$z_key" 1 && ! near "$x_side" 0.5 0.5 && echo 1)" "input analog walk: forward 1.0 -> z $z_full (key $z_key), 0.5 -> z $z_half (ratio $ratio), sideways +0.5 -> x 0.50 -> $x_side; released by silence, still=$STILL"

home; m "turn 90,20"; sleep 0.5; m "turn -30,5"; sleep 0.8
read -r yaw pitch <<<"$(data Rotation)"
verdict "$(near "$yaw" 60 0.5 && near "$pitch" 25 0.5 && echo 1)" "input look: turns 90,20 then -30,5 -> server rotation $yaw $pitch"

# aimed use and attack: the player looks south along +z, the targets stand to its left (east), far from the crosshair
unturned(){ yaw=? pitch=?; read -r yaw pitch <<<"$(data Rotation)"; near "$yaw" 0 0.01 && near "$pitch" 0 0.01; }
home; run "setblock 2 201 4 minecraft:stone"; run "setblock 2 201 3 minecraft:lever[face=wall,facing=north]"; sleep 1
holds "block 2 201 3 minecraft:lever[powered=false]"; before=$?
p=$(cygpath -m "$W/aim.jpg"); m "view on"; sleep 1; m "save $p"; await "saved $p" >/dev/null; m "view off"
# a tap is let go by a message: silence alone holds the key 250 ms, a second use of the lever
m "drive use aim=0.069,0.526"; sleep 0.1; m "drive aim=0.069,0.526"; sleep 0.3; m "drive stop"; sleep 1
ok=0; [ $before = 0 ] && holds "block 2 201 3 minecraft:lever[powered=true]" && unturned && ok=1
verdict $ok "input use at picture point 0.069,0.526: lever 2 blocks left switched on, view $yaw $pitch; $(said 'aim block 2 201 3' | tail -1 | sed 's/^\[watch\] //') (picture $W/aim.jpg)"

home; run "fill 0 200 2 2 203 6 minecraft:air"; run "setblock 2 201 3 minecraft:dirt"; run "setblock -2 201 3 minecraft:dirt"; sleep 1
# 2.5 3.0 and -1.5 3.0 on the blocks' near faces, from eye 0.5 201.62 0.5
m "drive attack aim=0.064,0.534"; sleep 0.4; m "drive attack aim=0.936,0.534"; sleep 2.5; m "drive stop"; sleep 1
ok=0; holds "block 2 201 3 minecraft:dirt" && holds "block -2 201 3 minecraft:air" && unturned && ok=1
moved=$(said 'breaking -\?[0-9]' | sed 's/^\[watch\] breaking //' | tr '\n' ';')
verdict $ok "input attack held at a point that moves: first dirt (0.4 s) left standing, second broken, view $yaw $pitch; progress read back: $moved"

home; m "drive attack aim=0.5,0.05"; sleep 0.5; m "drive stop"; sleep 0.3
verdict "$([ -n "$(said 'aim nothing')" ] && echo 1)" "input aim at the sky reads back 'nothing to break'"

# a held break released by silence: stone takes 7.5 s by hand
held(){ home; run "setblock 2 201 3 minecraft:stone"; sleep 0.5; m "drive attack aim=0.064,0.534"; sleep 1; m "drive stop"; sleep 9; }
held; ok=0; holds "block 2 201 3 minecraft:stone" && said 'breaking ' | tail -1 | grep -q idle && ok=1
verdict $ok "input held break released by silence: stone still there 9 s later, progress $(said 'breaking ' | tail -1 | awk '{print $3}')"
m "release off"; held; ok=0; holds "block 2 201 3 minecraft:air" && ok=1
m "release on"; sleep 0.5
verdict $ok "input negative control: release off, the same silence breaks the stone"

# an entity: a still zombie 3 blocks away, ahead and left
home; run "summon minecraft:zombie -1.0 200 3.0 {NoAI:1b,Silent:1b,PersistenceRequired:1b}"; run "time set midnight"; sleep 1
hp(){ ask "data get entity @e[type=zombie,limit=1] Health" | grep -o 'data: [0-9.]*' | cut -d' ' -f2; }
a=$(hp); m "drive attack aim=0.93,0.70"; sleep 0.15; m "drive stop"; sleep 1; b=$(hp)
ok=0; awk -v a="$a" -v b="$b" 'BEGIN{exit !(a > 0 && b < a)}' && unturned && ok=1
verdict $ok "input attack an entity at a picture point: zombie health $a -> $b, view $yaw $pitch; $(said 'aim entity' | tail -1 | sed 's/^\[watch\] //')"
run "kill @e[type=zombie]"; run "time set noon"

# the walk check must fail with the watchdog off
home; m "release off"; m "drive forward"; sleep 0.5; m "drive stop"
sleep 1; read -r _ _ z1 <<<"$(data Pos)"; sleep 1; read -r _ _ z2 <<<"$(data Pos)"
m "release on"; sleep 1; read -r _ _ z3 <<<"$(data Pos)"; sleep 1; read -r _ _ z4 <<<"$(data Pos)"
ok=0; awk -v a="$z1" -v b="$z2" 'BEGIN{exit !(b - a > 1)}' && near "$z3" "$z4" && ok=1
verdict $ok "input negative control: release off keeps walking ($z1 -> $z2), on again stops ($z3 = $z4)"

# the camera again under a 60 fps cap, where a frame is 16.7 ms
run "tp @s -240 151 32 0 10"; settle 8
m "cap 60"; m "view on"; sleep 4; measure cap60; m "view off"; m "cap 260"

# camera and cost summary
rows(){ local k; for k in "$@"; do said "RESULT $k "; done; }
col(){ sed -n "s/.* $1=\([^ ]*\).*/\1/p" | cut -d/ -f1 | sort -g | tr '\n' ' '; }
off=$(rows off1 off2 off3 off4 off5); on=$(rows on1 on2 on3 on4 on5)
verdict "$([ "$(echo "$on" | grep -c 'pictures_per_s=[1-9]')" = 5 ] && [ -s "$W/forest-birch.jpg" ] && [ -s "$W/forest-dark.jpg" ] && [ -s "$W/village.jpg" ] && echo 1)" "camera: $(said 'view format' | tail -1 | sed 's/^\[watch\] //'), pictures/s by run $(echo "$on" | col pictures_per_s)median delay ms $(echo "$on" | col delay_ms)frames $(echo "$on" | col delay_frames)(pictures $W/*.jpg)"
verdict "$([ "$(printf '%s\n%s\n' "$off" "$on" | grep -c RESULT)" = 10 ] && echo 1)" "cost: frame limit unlimited, VSync off; median frame ms off $(echo "$off" | col frame_ms)| on $(echo "$on" | col frame_ms)| fps off $(echo "$off" | col fps)| on $(echo "$on" | col fps)"
for k in forest village; do
  r=$(said "BLOCKS $k " | col ms_median); verdict "$([ -n "$r" ] && echo 1)" "blocks $k: median ms to read, radius 16 sphere cube then radius 24 sphere cube: $r"
done
r=$(said "CACHE ")
verdict "$([ "$(echo "$r" | grep -c 'missed_by_all=0 ')" = 3 ] && echo 1)" "blocks hooks: by edits, away-and-back, changed-while-away: differ $(echo "$r" | col differ)not in the block hook $(echo "$r" | col not_in_block_hook)missed by block hook and chunk load $(echo "$r" | col missed_by_all)"
rows cap60 | sed 's/^\[watch\] RESULT/GATE W1 PASS camera at 60 fps cap:/'
quit
rm -rf "$GAME/saves/$WORLD"
[ -z "$BAD" ] && exit 0 || exit 1
