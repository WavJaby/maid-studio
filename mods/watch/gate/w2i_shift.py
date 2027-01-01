"""`w2i_shift.py FILE.rec [OUT.csv]`: how far the sky picture's things sit from where the blocks put them, over a recording of the watch stand-in, no game.
A pixel of the watch's view shows the blocks from the present eye (last `pose`) and the picture from the eye its cube face was captured at (the last face a `shown`
reached). For the world point D blocks along that pixel's ray the picture draws it towards (point - face eye): the angle to the ray, and the pixels on the
240 px, 70 degree screen. Sampled over a grid of the screen's rays, every pose with all its faces in view shown. Also the eyes' distance and the picture's age
(since the face's first piece left, so the link's own delay on a real watch comes on top)."""
import math
import sys

import record

HALF = math.tan(math.radians(35))
GRID = [(i / 8, j / 8) for i in range(-8, 9) for j in range(-8, 9)]
DISTANCES = (24, 48)
TELEPORT = 20


def basis(yaw, pitch):
    y, p = math.radians(yaw), math.radians(pitch)
    return ((math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), math.sin(p)), (-math.sin(y), math.cos(y), 0.0),
            (-math.sin(p) * math.cos(y), -math.sin(p) * math.sin(y), math.cos(p)))


def face_of(x, y, h):
    if abs(h) > max(abs(x), abs(y)):
        return 4 if h > 0 else 5
    if abs(x) >= abs(y):
        return 0 if x > 0 else 2
    return 1 if y > 0 else 3


def dot(a, b):
    return sum(i * j for i, j in zip(a, b))


def main(path, out=None):
    import struct
    watch, look, born, rows, moving = record.Watch(), (0.0, 0.0), {}, [], []
    before, dropped = None, 0
    for ms, kind, body in record.records(path):
        if kind == record.TO_WATCH and body[32] == 6 and record.far(body)[5] == 0:
            born[record.far(body)[4]] = ms
        watch.take(kind, body)
        if kind == record.FROM_WATCH and body[32] == 129:
            look = tuple(v / 64 for v in struct.unpack_from("<hh", body, 43))
        if kind != record.TO_WATCH or body[32] != 4:
            continue
        # wire axes: x, y flat, z up
        g = record.eye_at(body, 41)
        eye = (g[0], g[2], g[1])
        walked = before is not None and record.apart(eye, before) > 0.05
        jumped = before is not None and record.apart(eye, before) > 8
        before = eye
        if jumped:
            watch.shown = {}
        ahead, right, up = basis(*look)
        per = {d: [] for d in DISTANCES}
        apart, age = [], []
        for a, b in GRID:
            ray = [ahead[k] + HALF * a * right[k] + HALF * b * up[k] for k in range(3)]
            n = math.sqrt(dot(ray, ray))
            ray = [v / n for v in ray]
            shown = watch.shown.get(face_of(*ray))
            if shown is None:
                break
            of = (shown[0][0], shown[0][2], shown[0][1])
            apart.append(record.apart(eye, of))
            age.append(ms - born.get(shown[0], ms))
            for d in DISTANCES:
                seen = [eye[k] + d * ray[k] - of[k] for k in range(3)]
                m = math.sqrt(dot(seen, seen))
                angle = math.degrees(math.acos(max(-1.0, min(1.0, dot(seen, ray) / m))))
                depth = dot(seen, ahead)
                to = (dot(seen, right) / depth, dot(seen, up) / depth)
                at = (dot(ray, right) / dot(ray, ahead), dot(ray, up) / dot(ray, ahead))
                per[d].append((angle, math.hypot(to[0] - at[0], to[1] - at[1]) / HALF * 120))
        else:
            # faces of the place before a teleport of the recording: no walking leaves one this far
            if max(apart) <= TELEPORT:
                rows.append((ms, walked, max(apart), max(age), per))
            else:
                dropped += 1
    if not rows:
        raise SystemExit("BAD no pose with its faces shown")
    lines = ["rec,poses,which,blocks,unit,median,p95,worst"]
    name = path.replace("\\", "/").rsplit("/", 1)[-1]
    for which, part in (("walking", [r for r in rows if r[1]]), ("standing", [r for r in rows if not r[1]]), ("all", rows)):
        if not part:
            continue

        def row(blocks, unit, values):
            lines.append(f"{name},{len(part)},{which},{blocks},{unit}," + ",".join(f"{record.quantile(values, q):.2f}" for q in (0.5, 0.95, 1)))

        row("", "eyes_apart_blocks", [r[2] for r in part])
        row("", "picture_age_ms", [r[3] for r in part])
        for d in DISTANCES:
            row(d, "degrees", [v[0] for r in part for v in r[4][d]])
            row(d, "pixels", [v[1] for r in part for v in r[4][d]])
    text = "\n".join(lines) + "\n"
    if out:
        open(out, "a" if __import__("os").path.exists(out) else "w", newline="\n").write(text if not __import__("os").path.exists(out) else "\n".join(lines[1:]) + "\n")
    print(text, end="")
    print(f"note {name}: poses with a face from before a teleport left out: {dropped}")


if __name__ == "__main__":
    main(*sys.argv[1:])
