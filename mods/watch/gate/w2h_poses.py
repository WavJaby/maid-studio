"""`w2h_poses.py FILE.rec`: one line `x y z yaw pitch records` for each face set of a recording of the watch stand-in, on the game's axes: the
eye of the last `pose` before it, the look of the last `input`, and the set's own count of records. Sets from above 80 (the walk's teleports) are left out."""
import struct
import sys

import record

eye = look = None
for _, kind, body in record.records(sys.argv[1]):
    if kind == record.TEXT:
        continue
    what = body[32]
    if kind == record.TO_WATCH and what == 4:
        eye = record.eye_at(body, 41)
    elif kind == record.FROM_WATCH and what == 129:
        yaw, pitch = struct.unpack_from("<hh", body, 43)
        look = ((yaw / 64 - 90 + 180) % 360 - 180, -pitch / 64)
    elif kind == record.TO_WATCH and what == 3 and eye and look and eye[1] <= 80:
        print(*eye, *look, struct.unpack_from("<H", body, 49)[0])
