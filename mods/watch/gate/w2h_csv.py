"""`w2h_csv.py SWEEP.txt OUT_DIR`: the `SUM` lines of a W2h sweep as w2h-walk.csv, w2h-river.csv and w2h-merge.csv, each cell median/p95/worst or a count."""
import sys

TABLES = {
    "walk": ("walk", lambda c: not c.startswith("hidden"), "records open_records R R_changes flips searches search_ms set_ms merge_ms blended solid_sets"),
    "river": ("river glass", lambda c: True, "records open_records blend_marked uncut more_than_open records_cut_set R search_ms over_limit solid_leaves missing_worst"),
    "merge": ("walk", lambda c: c.startswith("hidden"), "without with saved_pct extra_ms over_limit_without over_limit_with"),
}

rows = [(w[1], w[2], dict(p.split("=", 1) for p in w[3:])) for w in (line.split() for line in open(sys.argv[1])) if w[:1] == ["SUM"]]
for name, (sets, keep, columns) in TABLES.items():
    with open(f"{sys.argv[2]}/w2h-{name}.csv", "w", newline="\n") as out:
        out.write("# bash mods/watch/gate/w2h.sh, then python -I mods/watch/gate/w2h_csv.py evidence/w2h-sweep-2027-01-01.txt evidence\n")
        out.write(",".join(["set", "candidate", "sets", *columns.split()]) + "\n")
        for where, candidate, values in rows:
            if where in sets.split() and keep(candidate):
                out.write(",".join([where, candidate, *(values.get(c, "") for c in ["sets", *columns.split()])]) + "\n")
