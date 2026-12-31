"""Checks a recording of the watch stand-in (layout: src/standin.rs). `first FILE`: game on, hello, then world, textures and the first face set, in this order; prints sizes and the set's origin in game axes."""
import struct
import sys

NAMES = {1: "world", 2: "textures", 3: "faces", 4: "pose", 6: "far", 128: "hello", 129: "input", 130: "touch", 132: "shown"}
TO_WATCH, FROM_WATCH, TEXT = 0, 1, 2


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


if __name__ == "__main__":
    print(first(sys.argv[2]))
