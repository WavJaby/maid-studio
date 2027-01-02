# Shared by the gates of mods/wristcraft; sourced after ROOT and ITEM are set. Builds the mod, starts the game hidden on a copy of the bench world.
# Env as the bridge's gate/game.sh; W1_WORLD (default <main checkout>/refs/bench/world-26.3, only ever copied). Work: <checkout>/.tmp/watch-probe/$ITEM/.
export HFB_WORK=${HFB_WORK:-$ROOT/.tmp/watch-probe/$ITEM} HFB_INSTANCE=${HFB_INSTANCE:-watch-$ITEM}
# the launcher defaults of leased.sh
MAIN=$(dirname "$(git -C "$ROOT" rev-parse --path-format=absolute --git-common-dir)")
export HFB_LAUNCHER=${HFB_LAUNCHER:-$MAIN/refs/horizon-app/launcher/horizon-launcher.exe}
export HORIZON_LAUNCHER_HOME=${HORIZON_LAUNCHER_HOME:-$(cygpath -m "$MAIN")/refs/horizon-app/gate-launcher-data}
. "$ROOT/mods/horizon-fabric-bridge/gate/game.sh"
MOD=$ROOT/mods/wristcraft
BAD=

build(){
  "$L" instance list 2>/dev/null | grep -qF "($I)" || "$L" instance create "$I" > "$W/instance.log" 2>&1 || fail "instance create, see $W/instance.log"
  pin_engine "$I" "$W/instance.log"
  rm -rf "$W/package"; mkdir -p "$W/package"
  (cd "$MOD" && cp -r horizon-mod.toml Cargo.toml Cargo.lock src "$W/package/") || fail "package copy"
  # the probe is in no build but the gates'; NO_PROBE=1 builds the package as it ships, to see the compiler's word on it (with BUILD_FLAGS=-v)
  [ -n "${NO_PROBE:-}" ] || grep -rl --include='*.rs' 'cfg.*watch_probe' "$W/package/src" | xargs sed -i '/cfg/s/\bwatch_probe\b/all()/g' || fail "probe cfg"
  "$L" native-build "$(cygpath -w "$W/package")" --instance "$I" --trust-native-code ${BUILD_FLAGS:-} > "$W/build.log" 2>&1 || fail "native build, see $W/build.log"
  # a compile error or a crate missing in Cargo.lock: the launcher builds on without the mod, and says only this
  ! grep -a 'switched off' "$W/build.log" || fail "mod switched off by the launcher, see $W/build.log"
  keep_built "$I" "$W/build.log" "$W/instance.log"
  CTL=$HORIZON_LAUNCHER_HOME/versions/$BUILT/horizon-ctl.exe
  echo "engine: $BUILT"
}

# a line for the mod
m(){ echo "$*" >> "$GAME/watch-probe.txt"; }
# the running game's: PLAY names the start; LOG another program's
said(){ grep -a "^\[watch\] $1" "${LOG:-$W/play${PLAY:-1}.log}" 2>/dev/null; }
# waits for the $2nd (1) line of the mod starting with $1, at most $3 (30) seconds
await(){
  local end=$(($(date +%s) + ${3:-30}))
  until [ "$(said "$1" | wc -l)" -ge "${2:-1}" ]; do
    [ "$(date +%s)" -lt $end ] || fail "no '$1' line, see ${LOG:-$W/play${PLAY:-1}.log}"
    sleep 0.3
  done
  said "$1" | tail -1
}
ask(){ c command "$*" | tee -a "$W/ctl.log"; }
holds(){ ask "execute if $*" | grep -qi 'test passed'; }
# `x y z` or `yaw pitch` as the server holds them
data(){ ask "data get entity @s $1" | grep -o '\[[-0-9., df]*\]' | tail -1 | tr -d '[]df' | tr ',' ' '; }
verdict(){ local ok=$1; shift; if [ "$ok" = 1 ]; then echo "GATE ${ITEM^} PASS $*"; else echo "GATE ${ITEM^} FAIL $*"; BAD=1; fi; }
settle(){ sleep "${1:-12}"; }
# $1 label, $2 seconds
measure(){ m "measure $1 ${2:-8}"; await "RESULT $1 " 1 $((${2:-8} + 30)) | sed 's/^\[watch\] /note /'; }
picture(){ local p; p=$(cygpath -m "$W/$1.png"); rm -f "$W/$1.png"; m "view on"; sleep 2; m "save $p"; await "saved $p" >/dev/null; }

# builds, then plays the bench world; with `build` as $1 it ends after the build
begin(){
lock
[ -z "$(pids)" ] || fail "a horizon-client is already running"
clean_home
rm -f "$W"/play*.log "$W/ctl.log" "$W"/*.png
build
[ "${1:-}" != build ] || { echo "note build ok"; exit 0; }
rm -rf "$GAME/saves" "$GAME/watch-probe.txt" "$GAME/logs/latest.log"; mkdir -p "$GAME/saves"
# no frame cap: 260 is Unlimited, VSync off, and no AFK throttle of a game no one touches
printf 'soundCategory_master:0.0\npauseOnLostFocus:false\nfullscreen:false\nrenderDistance:8\nmaxFps:260\nenableVsync:false\ninactivityFpsLimit:"minimized"\n' > "$GAME/options.txt"
[ -z "${GAME_OPTIONS:-}" ] || echo "$GAME_OPTIONS" >> "$GAME/options.txt"
cp -r "${W1_WORLD:-$MAIN/refs/bench/world-26.3}" "$GAME/saves/$WORLD" || fail "no bench world"
rm -f "$GAME/saves/$WORLD/session.lock"
launch 1 854 480
c open "$WORLD" >> "$W/ctl.log"
c wait-for loaded --timeout 60 >> "$W/ctl.log" || { c click open-without-a-backup >> "$W/ctl.log"; c wait-for loaded --timeout 90 >> "$W/ctl.log"; }
c state | grep -q '"screen":"playing"' || fail "world not open, see $W/ctl.log"
powershell -NoProfile -c "(Get-Process -Id $PID).Modules | ForEach-Object ModuleName" | grep -qi '^mod_wristcraft\.dll' || fail "mod not loaded"
for cmd in "gamemode creative" "time set noon" "gamerule advance_time false" "gamerule spawn_mobs false" "weather clear"; do run "$cmd"; done

}

# stands the player on the ground at x z, looking level along yaw $3
# The ground's height is known only where the chunk is loaded: first above the place, then down.
stand(){
  local end=$(($(date +%s) + 60))
  run "tp @s $1 200 $2"; settle 4
  until ask "execute positioned $1 0 $2 positioned over motion_blocking_no_leaves run tp @s ~ ~ ~ $3 0" | grep -q Teleported; do
    [ "$(date +%s)" -lt $end ] || fail "the chunk at $1 $2 is not loaded after 60 s"
    sleep 1
  done
  settle; run "kill @e[type=!minecraft:player]"; sleep 2
}
# houses of the village templates on a platform above the forest: an estimate of a village
village(){
  local n at
run "tp @s -240 151 32 0 10"; settle 6
run "fill -260 149 30 -220 149 70 minecraft:grass_block"
n=0
for at in "-256 40" "-244 42" "-232 40" "-258 54" "-244 56" "-230 54" "-252 63" "-236 63"; do
  n=$((n + 1)); set -- $at
  ask "place template minecraft:village/plains/houses/plains_small_house_$n $1 150 $2" >/dev/null
done
run "tp @s -240 151 32 0 10"; settle 8
}
