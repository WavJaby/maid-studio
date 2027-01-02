"""`w2i_csv.py WORK OUT_DIR`: the `SUM` lines of gate/w2i.sh's sweeps (ring-*.txt, colour.txt in WORK) as w2i-ring.csv (one row a number of a place and
candidate) and w2i-colour.csv."""
import glob
import sys


def sums(path):
    return [(w[1], w[2], [p.split("=", 1) for p in w[3:]]) for w in (line.split() for line in open(path, encoding="utf-8")) if w[:1] == ["SUM"]]


work, out = sys.argv[1], sys.argv[2]
head = "# bash mods/wristcraft/gate/w2i.sh, then python -I mods/wristcraft/gate/w2i_csv.py <checkout>/.tmp/watch-probe/w2i evidence\n"
with open(f"{out}/w2i-ring.csv", "w", newline="\n") as f:
    f.write(head + "place,candidate,metric,median,p95,worst,count\n")
    for path in sorted(glob.glob(f"{work}/ring-*.txt")):
        for place, candidate, values in sums(path):
            for name, v in values:
                three = v.split("/") if "/" in v else ["", "", ""]
                f.write(",".join([place, candidate, name, *three, "" if "/" in v else v]) + "\n")
with open(f"{out}/w2i-colour.csv", "w", newline="\n") as f:
    rows = sums(f"{work}/colour.txt")
    names = [n for n, _ in rows[0][2]]
    f.write(head + "class_band," + ",".join(names) + "\n")
    for _, candidate, values in rows:
        f.write(candidate + "," + ",".join(f'"{v}"' if "," in v else v for _, v in values) + "\n")
