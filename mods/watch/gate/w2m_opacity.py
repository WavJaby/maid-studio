"""`w2m_opacity.py DIR OUT.csv`: how opaque the game draws water and each glass, from gate/w2m.sh's gallery: the same black and white floor seen straight
down, bare and under them. In the picture's own values, as the watch mixes: opacity = 1 - (white - black under it) / (white - black bare)."""
import math
import sys

from w2i_raw import rgb

D, out = sys.argv[1], sys.argv[2]
bare, glazed = rgb(D + "/pic-gallery-bare.png")[2], rgb(D + "/pic-gallery-glazed.png")[2]
kinds = dict(line.split() for line in open(D + "/gallery.tsv"))
# eye over the middle of the 10 x 8 floor, 8 blocks above the glass; yaw 0 looking down: the screen's right is -x, its top +z
reach = 8 * math.tan(math.radians(35))
sums = {}
for py in range(240):
    for px in range(240):
        x = 5 - (px + 0.5 - 120) / 120 * reach
        z = 4 + (120 - py - 0.5) / 120 * reach
        # inside a 2 x 2 patch, off its edges: the sides of the glass beside it show there
        if not (0 <= x < 10 and 0 <= z < 8 and 0.25 < x % 2 < 1.75 and 0.25 < z % 2 < 1.75):
            continue
        at = (py * 240 + px) * 3
        before = bare[at : at + 3]
        floor = "white" if min(before) > 128 else "black" if max(before) < 64 else None
        if floor:
            s = sums.setdefault((int(z // 2) * 5 + int(x // 2), floor), [0] * 7)
            for i, v in enumerate(before + glazed[at : at + 3]):
                s[i] += v
            s[6] += 1
rows = ["block,opacity_r,opacity_g,opacity_b,opacity,nearest_of_5/8_11/16_3/4_7/8,own_r,own_g,own_b,floor_pixels"]
for place in range(19):
    w, b = (sums[(place, f)] for f in ("white", "black"))
    mean = lambda s, i: s[i] / s[6]
    a = [1 - (mean(w, 3 + c) - mean(b, 3 + c)) / (mean(w, c) - mean(b, c)) for c in range(3)]
    all_ = sum(a) / 3
    # the colour it adds: glazed = opacity x own + (1 - opacity) x bare, over the black floor
    own = [(mean(b, 3 + c) - (1 - all_) * mean(b, c)) / max(all_, 0.05) for c in range(3)]
    near = min((0.625, 0.6875, 0.75, 0.875), key=lambda v: abs(v - all_))
    rows.append(f"{kinds[str(place)]},{a[0]:.3f},{a[1]:.3f},{a[2]:.3f},{all_:.3f},{near},{own[0]:.0f},{own[1]:.0f},{own[2]:.0f},{w[6] + b[6]}")
open(out, "w", newline="\n").write("\n".join(rows) + "\n")
print("\n".join(rows))
