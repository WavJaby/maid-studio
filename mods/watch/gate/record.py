"""Checks a recording of the watch stand-in (layout: src/standin.rs). `first FILE`: game on, hello, then world, textures and the first face set, in this order; prints sizes and the set's origin in game axes.
`cube FILE DIR [BROKEN]`: every whole cube's sizes and timing, the last one's faces as DIR/face0-5.jpg, its cross picture DIR/cross.png
and the seam error of it (with BROKEN, of faces 1 and 3 swapped); `over DIR DRAWN.png`: face 0 with the drawn face set's edges over it.
`walk FILE`: poses that move and turn, at least one with the look set by the game, and two whole cubes."""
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


def cubes(all_):
    """Whole cubes of the faces in a recording: (round, {face: jpeg}) in the order made whole. A face of a round already whole is not kept."""
    part, whole, held, done = b"", [], {}, None
    for _, kind, body in all_:
        if kind != TO_WATCH or body[32] == 1:
            if kind == TO_WATCH:
                held, done = {}, None
            continue
        if body[32] != 6:
            continue
        face, round_, offset, total = struct.unpack_from("<BBII", body, 37)
        part = (b"" if offset == 0 else part) + body[47:]
        if len(part) < total or round_ == done:
            continue
        if held.get("round") != round_:
            held = {"round": round_}
        held[face] = part
        if len(held) == 7:
            whole.append((round_, {f: held[f] for f in range(6)}))
            held, done = {}, round_
    return whole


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


def cube(path, out, broken=None):
    import io

    import numpy as np
    from PIL import Image

    all_ = list(records(path))
    whole = cubes(all_)
    if not whole:
        return "BAD no whole cube"
    # time of the first and last piece of each round as sent
    times = {}
    for ms, kind, body in all_:
        if kind == TO_WATCH and body[32] == 6:
            times.setdefault(body[38], [ms, ms])[1] = ms
    images = {f: Image.open(io.BytesIO(j)).convert("RGB") for f, j in whole[-1][1].items()}
    for f, j in whole[-1][1].items():
        open(f"{out}/face{f}.jpg", "wb").write(j)
    side = images[0].width
    cross = Image.new("RGB", (4 * side, 3 * side))
    for f, (x, y) in CROSS.items():
        cross.paste(images[f], (x * side, y * side))
    cross.save(f"{out}/cross.png")
    arrays = {f: np.asarray(i) for f, i in images.items()}
    if broken:
        arrays[1], arrays[3] = arrays[3], arrays[1]
    sizes = [len(j) for _, faces in whole for j in faces.values()]
    rounds = " ".join(f"{r}:{sum(map(len, f.values()))}B:{(times[r][1] - times[r][0]) / 1000:.2f}s" for r, f in whole)
    last = " ".join(str(len(whole[-1][1][f])) for f in range(6))
    return f"OK cubes={len(whole)} side={side} seam={seams(arrays):.2f} face_bytes_mean={sum(sizes) // len(sizes)} face_bytes_max={max(sizes)} last_faces={last} rounds={rounds}"


def over(out, drawn):
    from PIL import Image, ImageFilter

    face = Image.open(f"{out}/face0.jpg").convert("RGB")
    edges = Image.open(drawn).convert("L").filter(ImageFilter.FIND_EDGES).point(lambda v: 255 if v > 24 else 0)
    face.paste((255, 0, 255), mask=edges)
    face.save(f"{out}/face0-over.png")
    return "OK"


def age(path):
    """Seconds the shown cube was old: a cube is held from its first piece, shown from its last piece to the next one's."""
    all_ = list(records(path))
    first, last = {}, {}
    for ms, kind, body in all_:
        if kind == TO_WATCH and body[32] == 6:
            first.setdefault(body[38], ms)
            last[body[38]] = ms
    rounds = [r for r, _ in cubes(all_)]
    old = [(last[b] - first[a]) / 1000 for a, b in zip(rounds, rounds[1:])]
    if not old:
        return "BAD fewer than two cubes"
    old.sort()
    return f"OK cubes={len(rounds)} shown_age_s median={old[len(old) // 2]:.2f} max={old[-1]:.2f}"


def walk(path):
    all_ = list(records(path))
    poses = [(ms, body) for ms, kind, body in all_ if kind == TO_WATCH and body[32] == 4]
    if not poses:
        return "BAD no pose"
    eyes = [tuple(struct.unpack_from("<i", body, at)[0] + struct.unpack_from("<H", body, at + 4)[0] / 65536 for at in (41, 47, 53)) for _, body in poses]
    steps = [sum((a - b) ** 2 for a, b in zip(p, q)) ** 0.5 for p, q in zip(eyes, eyes[1:])]
    looks = sum(1 for _, body in poses if body[59] & 8)
    whole = len(cubes(all_))
    seconds = (all_[-1][0] - all_[0][0]) / 1000
    walked = sum(s for s in steps if s < 1)
    _, count, missing, full = gaps(all_)
    result = f"seconds={seconds:.1f} poses={len(poses)} walked={walked:.1f} look_set={looks} cubes={whole} gaps={count} ticks_missing={missing} window_full={full}"
    return ("OK " if walked > 5 and looks >= 1 and whole >= 2 else "BAD ") + result


if __name__ == "__main__":
    print({"first": first, "walk": walk, "cube": cube, "over": over, "age": age}[sys.argv[1]](*sys.argv[2:]))
