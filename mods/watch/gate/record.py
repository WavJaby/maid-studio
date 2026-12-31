"""Checks a recording of the watch stand-in (layout: src/standin.rs). `first FILE`: game on, hello, then world, textures and the first face set, in this order; prints sizes and the set's origin in game axes.
`walk FILE`: poses that move and turn, at least one with the look set by the game, and a far picture whose centre is above or below the horizon."""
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


def walk(path):
    all_ = list(records(path))
    poses = [(ms, body) for ms, kind, body in all_ if kind == TO_WATCH and body[32] == 4]
    if not poses:
        return "BAD no pose"
    eyes = [tuple(struct.unpack_from("<i", body, at)[0] + struct.unpack_from("<H", body, at + 4)[0] / 65536 for at in (41, 47, 53)) for _, body in poses]
    steps = [sum((a - b) ** 2 for a, b in zip(p, q)) ** 0.5 for p, q in zip(eyes, eyes[1:])]
    looks = sum(1 for _, body in poses if body[59] & 8)
    pitched = len({struct.unpack_from("<I", body, 33)[0] for _, kind, body in all_ if kind == TO_WATCH and body[32] == 6 and struct.unpack_from("<h", body, 39)[0]})
    seconds = (all_[-1][0] - all_[0][0]) / 1000
    walked = sum(s for s in steps if s < 1)
    _, count, missing, full = gaps(all_)
    result = f"seconds={seconds:.1f} poses={len(poses)} walked={walked:.1f} look_set={looks} pitched_far={pitched} gaps={count} ticks_missing={missing} window_full={full}"
    return ("OK " if walked > 5 and looks >= 1 and pitched >= 1 else "BAD ") + result


if __name__ == "__main__":
    print({"first": first, "walk": walk}[sys.argv[1]](sys.argv[2]))
