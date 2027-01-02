"""`w2i_raw.py DIR`: each pic-*.png of the mod's own PNG writer (8-bit RGB) beside itself as .rgb, the bytes row by row."""
import glob
import struct
import sys
import zlib


def rgb(path):
    data = open(path, "rb").read()
    at, size, packed = 8, None, b""
    while at < len(data):
        n, = struct.unpack_from(">I", data, at)
        kind, body = data[at + 4 : at + 8], data[at + 8 : at + 8 + n]
        at += 12 + n
        if kind == b"IHDR":
            size = struct.unpack_from(">IIBB", body)
        elif kind == b"IDAT":
            packed += body
    w, h, depth, colour = size
    if depth != 8 or colour != 2:
        raise SystemExit(f"BAD {path}: {size}")
    raw, out, prev = zlib.decompress(packed), bytearray(), bytearray(w * 3)
    for y in range(h):
        row = y * (w * 3 + 1)
        kind, line = raw[row], bytearray(raw[row + 1 : row + 1 + w * 3])
        for i in range(w * 3):
            a = line[i - 3] if i >= 3 else 0
            b = prev[i]
            c = prev[i - 3] if i >= 3 else 0
            if kind == 1:
                line[i] = (line[i] + a) & 255
            elif kind == 2:
                line[i] = (line[i] + b) & 255
            elif kind == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif kind == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        out += line
        prev = line
    return w, h, bytes(out)


for path in glob.glob(sys.argv[1] + "/pic-*.png"):
    w, h, out = rgb(path)
    if (w, h) != (240, 240):
        raise SystemExit(f"BAD {path}: {w}x{h}")
    open(path[:-4] + ".rgb", "wb").write(out)
