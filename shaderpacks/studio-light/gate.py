"""Gate H9: load the studio-light pack in unmodified Horizon, shoot the scene, measure.

Usage: gate.py [--app DIR] [--work DIR]
Prints `GATE H9 PASS` or `GATE H9 FAIL <why>`. Screenshots and measure.csv go to --work/out.
The game home is a private one under --work, so no setting or world of another run is touched.
Runs a hidden, muted game for some minutes; writes only under --work.
Takes the game lock of --app, mutes the game, quits it and releases the lock.
Windows only: memory and VRAM come from the process counters.

Default: mutating
"""
import argparse
import csv
import json
import os
import re
import shutil
import subprocess
import sys
import time

import scene

PACK = os.path.dirname(os.path.abspath(__file__))
WORLD = 'studio'
# Camera poses: x y z yaw pitch (yaw 0 = south, 90 = west, 180 = north).
WIDE = (12.5, -54.5, 17.5, 144, 13)
SHOTS = {
    'wide': WIDE,
    'terrace': (7.5, -56.5, 11.5, 140, 30),
    'inside': (3.6, -58.0, 2.8, 137, 18),
    'shadow-close': (2.5, -57.6, 8.4, 160, 50),
}
# Two poses 2 mm apart on either side of x = 8: the shadow camera changes its 8 block cell, the view barely moves.
BORDER = {'border-a': (7.999,) + WIDE[1:], 'border-b': (8.001,) + WIDE[1:]}
STEADY = {'steady-a': (7.997,) + WIDE[1:], 'steady-b': (7.999,) + WIDE[1:]}
TIMES = {'noon': 6000, 'evening': 11000, 'night': 18000}


class Game:
    def __init__(self, app, work, keep_lock_minutes=10):
        self.app, self.work = app, work
        self.home = os.path.join(work, 'home')
        self.out = os.path.join(work, 'out')
        self.ctl_exe = os.path.join(app, 'standalone', 'horizon-ctl.exe')
        self.lock = os.path.join(app, 'launcher-data', 'hfb-gate.lock')
        self.env = dict(os.environ, HORIZON_HOME=self.home, HORIZON_LAUNCHER_HOME=os.path.join(app, 'launcher-data'),
                        HORIZON_CONTROL=os.path.join(work, 'control.json'), HORIZON_TELEMETRY_URL='off')
        for k in ('HORIZON_SHADER_PACK', 'HORIZON_STILL'):
            self.env.pop(k, None)
        self.pid = None
        self.locked = False

    def ctl(self, *a, t=90, ok=True):
        r = subprocess.run([self.ctl_exe, *a], capture_output=True, env=self.env, timeout=t)
        text = (r.stdout + r.stderr).decode('utf-8', 'replace')
        if ok and r.returncode:
            raise RuntimeError(f'ctl {" ".join(a)[:80]}: {text.strip()[:300]}')
        return text

    def prepare_home(self):
        os.makedirs(self.out, exist_ok=True)
        os.makedirs(os.path.join(self.home, 'saves'), exist_ok=True)
        source = os.path.join(self.app, 'game')
        shutil.copyfile(os.path.join(source, 'horizon-graphics.txt'), os.path.join(self.home, 'horizon-graphics.txt'))
        text = open(os.path.join(source, 'options.txt'), encoding='utf-8').read()
        for k, v in {'soundCategory_master': '0.0', 'renderDistance': '4', 'maxFps': '260', 'enableVsync': 'false',
                     'pauseOnLostFocus': 'false', 'fullscreen': 'false', 'renderClouds': '"false"',
                     'onboardAccessibility': 'false', 'tutorialStep': 'none', 'chatVisibility': '2'}.items():
            text, n = re.subn(rf'(?m)^{k}:.*$', f'{k}:{v}', text)
            if not n:
                text += f'{k}:{v}\n'
        open(os.path.join(self.home, 'options.txt'), 'w', encoding='utf-8', newline='').write(text)
        self.install_pack()

    def install_pack(self):
        target = os.path.join(self.home, 'shaderpacks', 'studio-light')
        shutil.rmtree(target, ignore_errors=True)
        shutil.copytree(PACK, target, ignore=shutil.ignore_patterns('*.py', '__pycache__', 'README.md'))

    @staticmethod
    def clients():
        r = subprocess.run(['tasklist', '/FI', 'IMAGENAME eq horizon-client.exe', '/FO', 'CSV', '/NH'], capture_output=True)
        return [int(m) for m in re.findall(rb'"horizon-client\.exe","(\d+)"', r.stdout)]

    def take_lock(self, wait=3600):
        deadline = time.time() + wait
        while True:
            try:
                os.mkdir(self.lock)
                if not self.clients():
                    self.locked = True
                    return
                os.rmdir(self.lock)  # a game runs without the lock: not ours to disturb
            except FileExistsError:
                pass
            if time.time() > deadline:
                raise RuntimeError('game lock stayed busy')
            time.sleep(2)

    def launch(self, width, height):
        # --offscreen: no window is shown, so the person at the PC keeps the focus
        with open(os.path.join(self.out, 'launch.txt'), 'wb') as f:
            subprocess.run([self.ctl_exe, 'launch', '--offscreen', '--width', str(width), '--height', str(height)],
                           stdout=f, stderr=f, env=self.env, timeout=150)
        now = self.clients()
        if len(now) != 1:
            raise RuntimeError(f'expected one client, got {now}')
        self.pid = now[0]

    def widgets(self):
        return {w['id']: w.get('label') for w in json.loads(self.ctl('ui'))['widgets']}

    def click(self, i):
        self.ctl('click', i)
        time.sleep(1)

    def open_world(self):
        """Open the scene's world, or make it (creative superflat, through the menus) and build the scene."""
        time.sleep(5)
        saved = os.path.join(self.home, 'saves', WORLD)
        made = os.path.join(self.home, 'saves', 'New World')  # the menus' name; `open` takes no spaces
        if os.path.isdir(made):
            os.rename(made, saved)
        if os.path.isdir(saved):
            self.ctl('open', WORLD)
            self.ctl('wait-for', 'loaded', '--timeout', '90', t=100)
            return
        before = set(os.listdir(os.path.join(self.home, 'saves')))
        if 'continue' in self.widgets():
            self.click('continue')
        self.click('singleplayer')
        if 'create-new-world' in self.widgets() and 'game-mode' not in self.widgets():
            self.click('create-new-world')
        for _ in range(4):
            if 'Creative' in (self.widgets().get('game-mode') or ''):
                break
            self.click('game-mode')
        self.click('world')
        self.click('world-type')
        self.click('field-0')
        self.ctl('type', '12345')
        time.sleep(1)
        self.click('create-new-world')
        self.ctl('wait-for', 'loaded', '--timeout', '150', t=160)
        self.ctl('command', 'tp @s 0 -40 22')
        self.ctl('wait-for', 'loaded', '--timeout', '90', t=100)
        script = os.path.join(self.work, 'scene.txt')
        open(script, 'w', encoding='utf-8').write('\n'.join(scene.commands()) + '\n')
        log = self.ctl('script', script, t=600, ok=False)
        open(os.path.join(self.out, 'scene.log'), 'w', encoding='utf-8').write(log)
        time.sleep(3)
        self.ctl('save')
        new = set(os.listdir(os.path.join(self.home, 'saves'))) - before
        print('built the scene in', new)

    def settle_player(self):
        """Keep the player out of every shot, still and in the air."""
        self.ctl('command', 'gamemode spectator')
        self.ctl('command', 'tp @s 0 -40 30 180 0')

    def pack(self, on):
        self.ctl('options-set', 'pickedShaderPack', 'studio-light' if on else '')
        time.sleep(4)

    def time_of_day(self, name):
        self.ctl('command', f'time set {TIMES[name]}')
        time.sleep(3)

    def shot(self, name, pose):
        x, y, z, yaw, pitch = pose
        self.ctl('camera', 'pose', str(x), str(y), str(z), str(yaw), str(pitch))
        time.sleep(1.5)
        path = os.path.join(self.out, f'{name}.png')
        self.ctl('screenshot', path)
        return path

    def sample(self, seconds=8):
        """Private working set, commit and dedicated VRAM of the game, in MB, averaged."""
        ps = f"""$p = Get-Process -Id {self.pid}; $sw = [Diagnostics.Stopwatch]::StartNew(); $r = @()
while ($sw.Elapsed.TotalSeconds -lt {seconds}) {{
  $v = ((Get-Counter '\\GPU Process Memory(pid_{self.pid}_*)\\Dedicated Usage').CounterSamples | Measure-Object CookedValue -Sum).Sum / 1MB
  $p.Refresh()
  $w = (Get-CimInstance Win32_PerfRawData_PerfProc_Process -Filter 'IDProcess={self.pid}').WorkingSetPrivate / 1MB
  $r += ,@($w, ($p.PrivateMemorySize64 / 1MB), $v) }}
0..2 | ForEach-Object {{ $i = $_; [math]::Round(($r | ForEach-Object {{ $_[$i] }} | Measure-Object -Average).Average) }}"""
        r = subprocess.run(['pwsh', '-NoProfile', '-c', ps], capture_output=True, text=True, timeout=120)
        v = r.stdout.split()
        if len(v) != 3:
            raise RuntimeError(f'memory sample failed: {r.stderr[:300]}')
        return dict(private_mb=int(v[0]), commit_mb=int(v[1]), vram_mb=int(v[2]))

    def shader_log(self):
        path = os.path.join(self.home, 'logs', 'latest.log')
        with open(path, encoding='utf-8', errors='replace') as f:
            return [line.strip() for line in f if re.search(r'(?i)shader pack|studio', line)]

    def close(self):
        try:
            if self.pid:
                try:
                    self.ctl('quit', t=40, ok=False)
                except Exception as e:
                    print('quit:', e)
                for _ in range(60):
                    if self.pid not in self.clients():
                        break
                    time.sleep(1)
                else:
                    subprocess.run(['taskkill', '/F', '/PID', str(self.pid)])
                self.pid = None
        finally:
            if self.locked:
                os.rmdir(self.lock)
                self.locked = False


def bench(game):
    reply = game.ctl('bench', '5', t=60)
    open(os.path.join(game.out, 'bench.jsonl'), 'a', encoding='utf-8').write(reply.strip() + '\n')
    return json.loads(reply)


def measure(game, size, on, rows):
    """One row: the wide view at noon, the sun where the pack's shadows are drawn."""
    game.ctl('camera', 'pose', *map(str, WIDE))
    time.sleep(12)
    row = dict(size=size, pack='on' if on else 'off', **game.sample())
    b = bench(game)
    row['frame_ms'] = round(1000 / b['avg_fps'], 2)
    row['gpu_ms'] = round(b['gpu']['avg_ms'], 3)
    row['cpu_ms'] = round(b['cpu']['avg_ms'], 2)
    row['gpu_passes'] = ' '.join(f'{k}={v:.3f}' for k, v in b.get('gpu_passes', {}).items())
    passes = b.get('shader_passes') or {}
    passes = passes.items() if isinstance(passes, dict) else ((v.get('name'), v) for v in passes)
    row['pack_passes'] = ' '.join(f'{k}={v}' for k, v in passes)
    rows.append(row)


def run(game):
    from PIL import Image, ImageChops
    rows, shots = [], []
    for width, height in ((1920, 1080), (640, 360)):
        size = f'{width}x{height}'
        game.take_lock()
        try:
            game.launch(width, height)
            game.open_world()
            game.settle_player()
            game.ctl('gpu-passes', 'on')
            game.time_of_day('noon')
            for on in (False, True):
                game.pack(on)
                measure(game, size, on, rows)
                if width != 1920:
                    shots.append(game.shot(f'{size}-{"on" if on else "off"}', WIDE))
                    continue
                for t in ('noon', 'evening'):
                    game.time_of_day(t)
                    for name, pose in SHOTS.items():
                        shots.append(game.shot(f'{t}-{"on" if on else "off"}-{name}', pose))
                game.time_of_day('night')
                for name in ('wide', 'inside'):
                    shots.append(game.shot(f'night-{"on" if on else "off"}-{name}', SHOTS[name]))
                game.time_of_day('noon')
                if on:
                    for t in ('noon', 'evening'):
                        game.time_of_day(t)
                        for name, pose in {**STEADY, **BORDER}.items():
                            shots.append(game.shot(f'{t}-{name}', pose))
                    game.time_of_day('noon')
            if width == 1920:
                log = game.shader_log()
                open(os.path.join(game.out, 'shader.log'), 'w', encoding='utf-8').write('\n'.join(log) + '\n')
                chat = game.ctl('messages', '20')
                open(os.path.join(game.out, 'messages.json'), 'w', encoding='utf-8').write(chat)
        finally:
            game.close()
    with open(os.path.join(game.out, 'measure.csv'), 'w', newline='', encoding='utf-8') as f:
        w = csv.DictWriter(f, fieldnames=list(rows[0]))
        w.writeheader()
        w.writerows(rows)

    why = []
    errors = [line for line in open(os.path.join(game.out, 'shader.log'), encoding='utf-8')
              if re.search(r'(?i)fail|error|refus|needs shader', line)]
    if errors:
        why.append('shader error: ' + errors[0].strip()[:200])
    missing = [r['size'] for r in rows if r['pack'] == 'on' and 'Composite' not in r['pack_passes']]
    if missing:
        why.append(f'pack passes did not run at {missing}')
    for path in shots:
        if not os.path.isfile(path) or max(hi - lo for lo, hi in Image.open(path).convert('RGB').getextrema()) < 20:
            why.append(f'empty screenshot {os.path.basename(path)}')
    if not why:
        for t in ('noon', 'evening'):
            diff = lambda a, b: sum(ImageChops.difference(Image.open(os.path.join(game.out, f'{t}-{a}.png')).convert('L'),
                                                         Image.open(os.path.join(game.out, f'{t}-{b}.png')).convert('L'))
                                    .point(lambda v: 255 if v > 12 else 0).histogram()[255:]) / (1920 * 1080)
            print(f'{t}: pixels changed, same cell {diff("steady-a", "steady-b"):.3%}, '
                  f'across the border {diff("border-a", "border-b"):.3%}')
        off = Image.open(os.path.join(game.out, 'noon-off-terrace.png')).convert('RGB')
        on = Image.open(os.path.join(game.out, 'noon-on-terrace.png')).convert('RGB')
        if ImageChops.difference(off, on).getbbox() is None:
            why.append('pack on and off give the same picture')
    return why


def main():
    common = subprocess.run(['git', '-C', PACK, 'rev-parse', '--path-format=absolute', '--git-common-dir'],
                            capture_output=True, text=True).stdout.strip()
    checkout = subprocess.run(['git', '-C', PACK, 'rev-parse', '--show-toplevel'], capture_output=True, text=True).stdout.strip()
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--app', default=os.environ.get('MAIDCRAFT_HORIZON_APP') or os.path.join(os.path.dirname(common), 'refs', 'horizon-app'),
                   help='the folder with standalone/, game/ and launcher-data/')
    p.add_argument('--work', default=os.path.join(checkout, '.tmp', 'h9-gate'), help='scratch: game home and results')
    a = p.parse_args()
    game = Game(os.path.abspath(a.app), os.path.abspath(a.work))
    try:
        game.prepare_home()
        why = run(game)
    except Exception as e:
        why = [f'{type(e).__name__}: {e}']
    print('GATE H9 PASS' if not why else 'GATE H9 FAIL ' + '; '.join(why))
    sys.exit(bool(why))


if __name__ == '__main__':
    main()
