"""Checks a recording of the watch stand-in (layout: src/standin.rs). `first FILE`: game on, hello, then world, textures and the first face set, in this order; prints sizes and the set's origin in game axes.
`cube FILE DIR [BROKEN]`: the faces' sizes, the last six faces of one eye point as DIR/face0-5.jpg, their cross picture DIR/cross.png
and the seam error of it (with BROKEN, of faces 1 and 3 swapped); `over DIR DRAWN.png`: face 0 with the drawn face set's edges over it.
`walk FILE`: poses that move and turn, at least one with the look set by the game, and more faces of the cube than the first six.
`follow FILE [THIN]`: the cube as the watch has it against the poses: how far the faces in view were seen from (the farthest of a pose, each face,
weighted by its share of the view), the step between two touching faces in view, faces unnamed, sets and bytes a second; with THIN, every tenth pose and every other set left out, to show that the gate's checks can fail."""
import math
import struct
import sys

NAMES = {1: "world", 2: "textures", 3: "faces", 4: "pose", 6: "far", 128: "hello", 129: "input", 130: "touch", 132: "shown"}
TO_WATCH, FROM_WATCH, TEXT = 0, 1, 2
# the relay's limit of unacknowledged bytes (src/session.rs WINDOW)
WINDOW = 32 * 1024


def records(path):
    data = open(path, "rb").read()
    if data[:4] != b"VXR1":
        raise SystemExit("BAD no VXR1")
    at = 4
    while at + 9 <= len(data):
        ms, kind, length = struct.unpack_from("<IBI", data, at)
        yield ms, kind, data[at + 9 : at + 9 + length]
        at += 9 + length


def first(path):
    all_ = list(records(path))
    if not all_ or all_[0][1] != TEXT or b'"game"' not in all_[0][2]:
        return "BAD the first record is not the game text"
    if len(all_) < 2 or all_[1][1] != FROM_WATCH or all_[1][2][32] != 128:
        return "BAD no hello after game on"
    sent = [body for _, kind, body in all_ if kind == TO_WATCH]
    kinds = [body[32] for body in sent]
    if not kinds or kinds[0] != 1:
        return f"BAD the first message to the watch is not world: {kinds[:3]}"
    if 3 not in kinds:
        return "BAD no face set"
    faces = kinds.index(3)
    before = kinds[1:faces]
    if 2 not in before or any(k not in (2, 4) for k in before):
        return f"BAD between world and faces: {[NAMES.get(k, k) for k in before]}"
    sizes = {}
    for body in sent[: faces + 1]:
        name = NAMES.get(body[32], body[32])
        sizes[name] = sizes.get(name, 0) + len(body)
    x, z, y = struct.unpack_from("<iii", sent[faces], 37)
    count = struct.unpack_from("<H", sent[faces], 49)[0]
    return "OK " + " ".join(f"{k}={v}" for k, v in sizes.items()) + f" records={count} origin={x},{y},{z}"


def gaps(records_):
    """Client ticks missing between consecutive poses of one session: (poses, gaps, ticks missing, gaps with the window full).
    Full = at some point between the two poses the bytes not yet counted by the watch left no room for a pose."""
    poses = count = missing = full = 0
    last = None
    sent = got = worst = 0
    for _, kind, body in records_:
        if kind == FROM_WATCH and body[32] == 129:
            got = min(struct.unpack_from("<I", body, 33 + 4)[0], sent) if len(body) >= 41 else got
        if kind != TO_WATCH:
            continue
        if body[32] == 1:
            last, sent, got, worst = None, 0, 0, 0
        if body[32] == 4:
            tick = struct.unpack_from("<I", body, 33)[0]
            poses += 1
            if last is not None and tick > last + 1:
                count += 1
                missing += tick - last - 1
                full += worst + len(body) > WINDOW
            last, worst = tick, 0
        sent += len(body)
        worst = max(worst, sent - got)
    return poses, count, missing, full


def eye_at(body, at):
    """An eye point of `pose` or `far`: x, z, y of block i32 and fraction u16."""
    return tuple(struct.unpack_from("<i", body, at + i)[0] + struct.unpack_from("<H", body, at + i + 4)[0] / 65536 for i in (0, 12, 6))


def apart(a, b):
    return sum((x - y) ** 2 for x, y in zip(a, b)) ** 0.5


# an eye point within this is the same (src/session.rs SAME_EYE)
SAME = 0.05


def far(body):
    """A piece of a face: (id, face, round, mask, eye, offset, total, bytes)."""
    ident, face, round_, mask = struct.unpack_from("<IBBB", body, 33)
    offset, total = struct.unpack_from("<II", body, 58)
    return ident, face, round_, mask, eye_at(body, 40), offset, total, body[66:]


class Watch:
    """The watch's cube replayed from a recording: a `shown` decodes the faces up to its id, each a round of its own.
    A face the stand-in refused is not marked in a recording: for runs without a loss."""

    def __init__(self):
        self.part, self.slots, self.shown, self.decoded = {}, [], {}, []

    def take(self, kind, body):
        """True where the screen changed."""
        if kind == TO_WATCH and body[32] == 1:
            self.__init__()
        elif kind == TO_WATCH and body[32] == 6:
            ident, face, _, _, eye, offset, total, data = far(body)
            self.part[ident] = (b"" if offset == 0 else self.part[ident]) + data
            if len(self.part[ident]) == total:
                self.slots.append((ident, face, eye, self.part.pop(ident)))
        elif kind == FROM_WATCH and body[32] == 132:
            named = struct.unpack_from("<I", body, 41)[0]
            changed = False
            while self.slots and self.slots[0][0] <= named:
                _, face, eye, jpeg = self.slots.pop(0)
                self.shown[face], changed = (eye, jpeg), True
                self.decoded.append(jpeg)
            return changed
        return False


def replay(all_):
    watch = Watch()
    for _, kind, body in all_:
        watch.take(kind, body)
    return watch


# faces that share no edge
OPPOSITE = ({0, 2}, {1, 3}, {4, 5})


def shares(yaw, pitch):
    """The faces the watch's square view of 70 degrees touches, each with its rays of 289, no margin; wire angles, degrees."""
    y, p = math.radians(yaw), math.radians(pitch)
    ahead, right, up = (math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), math.sin(p)), (-math.sin(y), math.cos(y), 0.0), (-math.sin(p) * math.cos(y), -math.sin(p) * math.sin(y), math.cos(p))
    reach = math.tan(math.radians(35))
    faces = {}
    for i in range(-8, 9):
        for j in range(-8, 9):
            x, z, h = (ahead[k] + reach * i / 8 * right[k] + reach * j / 8 * up[k] for k in range(3))
            if abs(h) > max(abs(x), abs(z)):
                face = 4 if h > 0 else 5
            elif abs(x) >= abs(z):
                face = 0 if x > 0 else 2
            else:
                face = 1 if z > 0 else 3
            faces[face] = faces.get(face, 0) + 1
    return faces


def quantile(values, q):
    values = sorted(values)
    return values[int((len(values) - 1) * q)] if values else float("nan")


def follow(path, thin=None):
    all_ = list(records(path))
    if thin:
        seen = {3: 0, 4: 0}

        def keep(kind, body):
            if kind != TO_WATCH or body[32] not in seen:
                return True
            seen[body[32]] += 1
            return seen[body[32]] % (2 if body[32] == 3 else 10) != 0

        all_ = [r for r in all_ if keep(r[1], r[2])]
    watch, look, eye = Watch(), (0.0, 0.0), None
    # the last jump no walking makes
    jumped = 0
    lag, unnamed, named, started, sets, kinds = [], 0, 0, [], [], {}
    each, weighted, step = [], [], []
    for ms, kind, body in all_:
        watch.take(kind, body)
        if kind == FROM_WATCH and body[32] == 129:
            yaw, pitch = (v / 64 for v in struct.unpack_from("<hh", body, 43))
            look = (yaw, pitch)
        if kind == FROM_WATCH and body[32] == 132:
            named = max(named, struct.unpack_from("<I", body, 41)[0])
        if kind != TO_WATCH:
            continue
        kinds[body[32]] = kinds.get(body[32], 0) + len(body)
        if body[32] == 3:
            sets.append(ms)
        if body[32] == 6 and far(body)[5] == 0:
            ident = far(body)[0]
            started.append(ms)
            unnamed = max(unnamed, ident - named)
        if body[32] != 4:
            continue
        now = eye_at(body, 41)
        if eye is not None and apart(now, eye) > 8:
            jumped = ms
        eye = now
        view = shares(*look)
        if len(watch.shown) < 6 or ms - jumped < 2000:
            continue
        off = {f: apart(eye, watch.shown[f][0]) for f in view}
        lag.append(max(off.values()))
        each += off.values()
        weighted.append(sum(off[f] * n for f, n in view.items()) / sum(view.values()))
        step.append(max((apart(watch.shown[a][0], watch.shown[b][0]) for a in view for b in view if a != b and {a, b} not in OPPOSITE), default=0))
    if not lag:
        return "BAD no pose with a whole cube on the watch"
    seconds = (all_[-1][0] - all_[0][0]) / 1000
    end = max(apart(eye, watch.shown[f][0]) for f in range(6)) if len(watch.shown) == 6 else float("inf")
    between = [b - a for a, b in zip(sets, sets[1:])]
    most = max((sum(1 for t in started if a <= t < a + 1000) for a in started), default=0)
    by_kind = ",".join(f"{NAMES.get(k, k)}:{v / seconds / 1000:.1f}" for k, v in sorted(kinds.items()))
    spread = lambda name, values: f"{name}_median={quantile(values, 0.5):.2f} {name}_p95={quantile(values, 0.95):.2f} "
    return (f"OK seconds={seconds:.1f} lag_median={quantile(lag, 0.5):.2f} lag_p95={quantile(lag, 0.95):.2f} lag_max={max(lag):.2f} "
            + spread("each", each) + spread("weighted", weighted) + spread("step", step) + f"step_max={max(step):.2f} "
            f"unnamed_max={unnamed} end_apart={end:.2f} faces={len(started)} faces_per_s={len(started) / seconds:.2f} faces_in_a_second={most} "
            f"shown={len(watch.decoded)} sets={len(sets)} ms_between_sets={quantile(between, 0.5)}/{quantile(between, 0.95)} kB_per_s={sum(kinds.values()) / seconds / 1000:.1f} by_kind={by_kind}")


# the cross: wire faces 3 0 1 2 left to right, 4 above and 5 below face 0
CROSS = {3: (0, 1), 0: (1, 1), 1: (2, 1), 2: (3, 1), 4: (1, 0), 5: (1, 2)}


def seams(faces):
    """Mean colour step across the 12 edges of the cube over the mean step between neighbouring lines inside the faces; 1 = no seam.
    Each face is its pixels as rows x columns x 3."""
    import numpy as np

    # edges as (face, line taken inwards by k): top, bottom, left, right
    def line(f, side, k=0):
        a = faces[f]
        return {"t": a[k], "b": a[-1 - k], "l": a[:, k], "r": a[:, -1 - k]}[side]

    # pairs of edges that meet, `flip` where the two run against each other
    pairs = [((0, "r"), (1, "l"), False), ((1, "r"), (2, "l"), False), ((2, "r"), (3, "l"), False), ((3, "r"), (0, "l"), False),
             ((4, "b"), (0, "t"), False), ((0, "b"), (5, "t"), False),
             ((4, "r"), (1, "t"), True), ((4, "t"), (2, "t"), True), ((4, "l"), (3, "t"), False),
             ((5, "r"), (1, "b"), False), ((5, "b"), (2, "b"), True), ((5, "l"), (3, "b"), True)]
    across, inside = [], []
    for (f, s), (g, t), flip in pairs:
        other = line(g, t)
        across.append(np.abs(line(f, s).astype(int) - (other[::-1] if flip else other).astype(int)).mean())
        inside += [np.abs(line(f, s).astype(int) - line(f, s, 1).astype(int)).mean(), np.abs(other.astype(int) - line(g, t, 1).astype(int)).mean()]
    return float(np.mean(across) / max(np.mean(inside), 1e-9))


def one_eye(all_):
    """(eye, jpeg) by face at the newest moment all six faces on the watch were seen from one eye point, None: never; and every face decoded."""
    watch, six = Watch(), None
    for _, kind, body in all_:
        if watch.take(kind, body) and len(watch.shown) == 6 and all(apart(watch.shown[0][0], watch.shown[f][0]) <= SAME for f in range(6)):
            six = dict(watch.shown)
    return six, watch.decoded


def recut(path, out, near):
    """The recapture list (probe `recapture`) of a session's six faces, without a near plane and with it `near` blocks ahead: OUT/list.txt."""
    six, _ = one_eye(records(path))
    if not six:
        return "BAD never six faces of one eye point"
    with open(f"{out}/list.txt", "w", newline="\n") as to:
        for f, (eye, jpeg) in six.items():
            open(f"{out}/session{f}.jpg", "wb").write(jpeg)
            for name, n in (("whole", 0), ("near", near)):
                print(*eye, f, n, f"{out}/{name}{f}.jpg", file=to)
    return "OK"


def closer(out):
    """Which recaptured face each of the session's is closer to, over the faces where the near plane shows (side and down faces near terrain always has)."""
    import numpy as np
    from PIL import Image

    load = lambda name: np.asarray(Image.open(f"{out}/{name}.jpg").convert("RGB"), dtype=float)
    apart_ = {f: [float(np.abs(load(f"session{f}") - load(f"{name}{f}")).mean()) for name in ("whole", "near")] for f in range(6)}
    # face 5 looks down at the ground the player stands on: the cube always takes it
    cut = sum(near < whole for whole, near in apart_.values())
    return f"cut down={int(apart_[5][1] < apart_[5][0])} faces_closer_to_near={cut} apart_whole/near={';'.join(f'{f}:{w:.1f}/{n:.1f}' for f, (w, n) in apart_.items())}"


def cube(path, out, broken=None):
    import io

    import numpy as np
    from PIL import Image

    all_ = list(records(path))
    six, decoded = one_eye(all_)
    if not six:
        return "BAD never six faces of one eye point"
    six = {f: jpeg for f, (_, jpeg) in six.items()}
    images = {f: Image.open(io.BytesIO(j)).convert("RGB") for f, j in six.items()}
    for f, j in six.items():
        open(f"{out}/face{f}.jpg", "wb").write(j)
    side = images[0].width
    cross = Image.new("RGB", (4 * side, 3 * side))
    for f, (x, y) in CROSS.items():
        cross.paste(images[f], (x * side, y * side))
    cross.save(f"{out}/cross.png")
    arrays = {f: np.asarray(i) for f, i in images.items()}
    if broken:
        arrays[1], arrays[3] = arrays[3], arrays[1]
    sizes = [len(j) for j in decoded]
    last = " ".join(str(len(six[f])) for f in range(6))
    return f"OK faces={len(sizes)} side={side} seam={seams(arrays):.2f} face_bytes_mean={sum(sizes) // len(sizes)} face_bytes_max={max(sizes)} last_faces={last}"


def over(out, drawn):
    from PIL import Image, ImageFilter

    face = Image.open(f"{out}/face0.jpg").convert("RGB")
    edges = Image.open(drawn).convert("L").filter(ImageFilter.FIND_EDGES).point(lambda v: 255 if v > 24 else 0)
    face.paste((255, 0, 255), mask=edges)
    face.save(f"{out}/face0-over.png")
    return "OK"


def walk(path, thin=None):
    all_ = list(records(path))
    if thin:
        all_ = [r for i, r in enumerate(all_) if not (r[1] == TO_WATCH and r[2][32] == 4 and i % 10 == 0)]
    poses = [(ms, body) for ms, kind, body in all_ if kind == TO_WATCH and body[32] == 4]
    if not poses:
        return "BAD no pose"
    eyes = [tuple(struct.unpack_from("<i", body, at)[0] + struct.unpack_from("<H", body, at + 4)[0] / 65536 for at in (41, 47, 53)) for _, body in poses]
    steps = [sum((a - b) ** 2 for a, b in zip(p, q)) ** 0.5 for p, q in zip(eyes, eyes[1:])]
    looks = sum(1 for _, body in poses if body[59] & 8)
    faces = len(replay(all_).decoded)
    seconds = (all_[-1][0] - all_[0][0]) / 1000
    walked = sum(s for s in steps if s < 1)
    _, count, missing, full = gaps(all_)
    result = f"seconds={seconds:.1f} poses={len(poses)} walked={walked:.1f} look_set={looks} faces={faces} gaps={count} ticks_missing={missing} window_full={full}"
    return ("OK " if walked > 5 and looks >= 1 and faces > 6 else "BAD ") + result


def stop(path):
    """At each stop of the walk (3 s and more without a level step after one): ms from the last step until the faces in view, and all six, on the
    watch are of the eye the player ends at; `-` where not within 5 s."""
    watch, look, poses = Watch(), (0.0, 0.0), []
    for ms, kind, body in records(path):
        watch.take(kind, body)
        if kind == FROM_WATCH and body[32] == 129:
            look = tuple(v / 64 for v in struct.unpack_from("<hh", body, 43))
        if kind == TO_WATCH and body[32] == 4:
            poses.append((ms, eye_at(body, 41), tuple(shares(*look)), {f: s[0] for f, s in watch.shown.items()}))
    level = [apart(a[1][:2], b[1][:2]) for a, b in zip(poses, poses[1:])]
    view, six = [], []
    for i in range(1, len(poses) - 60):
        if not (SAME < level[i - 1] <= 8 and all(step <= SAME for step in level[i : i + 60])):
            continue
        end = poses[i + 60][1]
        for out, faces in ((view, None), (six, range(6))):
            at = next((p[0] - poses[i][0] for p in poses[i : i + 100] if all(f in p[3] and apart(end, p[3][f]) <= SAME for f in (faces or p[2]))), None)
            out.append("-" if at is None else str(at))
    return f"OK stops={len(view)} view_ms={','.join(view)} six_ms={','.join(six)}"


if __name__ == "__main__":
    print({"first": first, "walk": walk, "cube": cube, "recut": recut, "closer": closer, "over": over, "follow": follow, "stop": stop}[sys.argv[1]](*sys.argv[2:]))
