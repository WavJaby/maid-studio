"""`w2r_csv.py DIR OUT`: the tables of evidence/w2r.md from the csv of `w2h sky` in DIR, into OUT: w2r-turn-summary.csv and w2r-fell-summary.csv."""
import csv
import sys

BAD = ("far_for_near", "wrong", "dark", "void", "sky_wrong")
HEAD = "# bin w2h sky WALK.scene VILLAGE.scene OUT, then python -I mods/wristcraft/gate/w2r_csv.py OUT evidence\n"


def read(name):
    return list(csv.DictReader(open(f"{sys.argv[1]}/{name}.csv")))


def table(name, head, rows):
    with open(f"{sys.argv[2]}/{name}.csv", "w", newline="\n") as out:
        out.write(HEAD + head + "\n" + "".join(",".join(row) + "\n" for row in rows))


turn = {(r["place"], r["turn_s"], r["picture"], r["when"]): r for r in read("w2r-turn")}
rows = []
for place, seconds in dict.fromkeys((k[0], k[1]) for k in turn):
    today, cut = ([turn[place, seconds, v, w] for w in ("steady", "peak")] for v in ("today", "cut"))
    wrong = lambda r: f"{sum(float(r[k]) for k in BAD):.1f}"
    part = lambda k: f"{float(cut[1][k]):.1f}"
    rows.append([place, seconds, cut[1]["set_of_final_look_shown_ms"], f"{float(cut[0]['open']):.0f} / {float(cut[1]['open']):.0f} / {float(cut[1]['worst_turn_open']):.0f}",
                 cut[1]["ms_open_above_steady_5"], f"{wrong(today[0])} -> {wrong(cut[0])}", f"{wrong(today[1])} -> {wrong(cut[1])}",
                 f"{float(today[1]['near']):.1f}", f"{float(today[1]['far_right']):.1f} -> {float(cut[1]['far_right']):.1f}",
                 " / ".join(part(k) for k in BAD)])
table("w2r-turn-summary", '"place",turn s,final set ms,open % steady / peak / worst turn,ms above steady+5,wrong % steady,wrong % peak,near blocks % at peak (today),far right % peak,cut at peak: farther-for-nearer / other / dark / void / sky', rows)

fell = {}
for r in read("w2r-fell"):
    fell.setdefault((r["place"], r["trunk"]), {})[r["picture"]] = r
rows = []
for place in dict.fromkeys(k[0] for k in fell):
    of = [v for k, v in fell.items() if k[0] == place]
    for label in ("today", "cut"):
        def spread(k):
            v = sorted(float(t[label][k]) for t in of)
            return f"{v[len(v) // 2]:.1f} / {v[-1]:.1f}"
        rows.append([place, str(len(of)), label, spread("trunk_px"), spread("open_px"), spread("ghost_anywhere"), spread("right"), spread("wrong")])
table("w2r-fell-summary", "place,trunks,picture,where the logs were: % of view (median / most),of it without a face,felled logs still shown %,right %,wrong %", rows)
