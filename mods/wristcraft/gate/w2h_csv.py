"""`w2h_csv.py SWEEP.txt OUT_DIR [ITEM]`: the `SUM` lines of a sweep as ITEM-walk.csv and ITEM-river.csv (w2h), each cell median/p95/worst or a count."""
import sys

TABLES = {
    "walk": ("walk", "records R R_mean R_changes flips searches search_ms set_ms blended solid_sets over_limit"),
    "river": ("river glass", "records open_records blend_marked uncut more_than_open records_cut_set R search_ms over_limit solid_leaves missing_worst"),
}

rows = [(w[1], w[2], dict(p.split("=", 1) for p in w[3:])) for w in (line.split() for line in open(sys.argv[1])) if w[:1] == ["SUM"]]
item = sys.argv[3] if len(sys.argv) > 3 else "w2h"
for name, (sets, columns) in TABLES.items():
    with open(f"{sys.argv[2]}/{item}-{name}.csv", "w", newline="\n") as out:
        out.write(f"# bash mods/wristcraft/gate/w2h.sh sweep, then python -I mods/wristcraft/gate/w2h_csv.py <walk.txt + river.txt> evidence {item}\n")
        out.write(",".join(["set", "candidate", "sets", *columns.split()]) + "\n")
        for where, candidate, values in rows:
            if where in sets.split():
                out.write(",".join([where, candidate, *(values.get(c, "") for c in ["sets", *columns.split()])]) + "\n")
