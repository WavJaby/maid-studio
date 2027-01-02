"""`w2i_shift.py [--mode inf|box|lead|age] [--scene FILE.scene] [--leads 0,0.2,0.35,0.5,0.75,1.0] FILE.rec [OUT.csv]`:
how far the sky picture's things sit from where the blocks put them, over a recording of the watch stand-in, no game.
Modes:
  inf  (default): sky at infinity at 24, 32, 48 blocks (W2i table).
  box:  both sky at infinity and the watch's own box projection (half side 48 around the picture's eye) at 24, 32, 48 blocks.
        Rows `after_stop`: poses within AFTER_STOP of the level walk ending.
  lead: predicted eye (eye + level velocity * lead, none when standing, clipped before solid blocks in --scene) at 24 blocks with box48.
  age:  picture-age breakdown (pose->far0, far0->farLast, farLast->shown, total) and 300 KB/s wire-send estimate.
Default: read-only"""
import argparse
import math
import os
import struct
import sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import record

HALF = math.tan(math.radians(35))
GRID = [(i / 8, j / 8) for i in range(-8, 9) for j in range(-8, 9)]
DISTANCES = (24, 32, 48)
BOX_HALF = 48.0
TELEPORT = 20
# ms after the level walk ended that count as just after a stop
AFTER_STOP = 1500
PIECE = 8192
FAR_HEADER = 66


def basis(yaw, pitch):
    y, p = math.radians(yaw), math.radians(pitch)
    return ((math.cos(p) * math.cos(y), math.cos(p) * math.sin(y), math.sin(p)), (-math.sin(y), math.cos(y), 0.0),
            (-math.sin(p) * math.cos(y), -math.sin(p) * math.sin(y), math.cos(p)))


def face_of(x, y, h):
    if abs(h) > max(abs(x), abs(y)):
        return 4 if h > 0 else 5
    if abs(x) >= abs(y):
        return 0 if x > 0 else 2
    return 1 if y > 0 else 3


def dot(a, b):
    return sum(i * j for i, j in zip(a, b))


def shift_metrics(eye, of, ray, ahead, right, up, d, box_half=None):
    """Angle (deg) and watch pixels (70 deg / 240 px) between ray and picture's projection of eye + d*ray."""
    v = [eye[k] + d * ray[k] - of[k] for k in range(3)]
    if box_half is not None:
        t = box_half / max(abs(v[0]), abs(v[1]), abs(v[2]))
        seen = [of[k] + t * v[k] - eye[k] for k in range(3)]
    else:
        seen = v
    m = math.sqrt(dot(seen, seen))
    angle = math.degrees(math.acos(max(-1.0, min(1.0, dot(seen, ray) / m))))
    depth = dot(seen, ahead)
    to = (dot(seen, right) / depth, dot(seen, up) / depth)
    at = (dot(ray, right) / dot(ray, ahead), dot(ray, up) / dot(ray, ahead))
    return angle, math.hypot(to[0] - at[0], to[1] - at[1]) / HALF * 120


def load_solid_grid(scene_path):
    """Read a .scene file and return (rmin, rsize, cells, solid_state)."""
    with open(scene_path, "rb") as f:
        f.read(4 + 24 + 8 + 4)
        rmin = struct.unpack("<3i", f.read(12))
        rsize = struct.unpack("<3i", f.read(12))
        n_cells = rsize[0] * rsize[1] * rsize[2]
        cells = struct.unpack(f"<{n_cells}H", f.read(n_cells * 2))
        f.read(n_cells)
        n_states, = struct.unpack("<I", f.read(4))
        solid_state = [False] * n_states
        for i in range(n_states):
            slen, = struct.unpack("<I", f.read(4))
            name = f.read(slen).decode("utf-8")
            nquads, = struct.unpack("<I", f.read(4))
            f.read(nquads * (12 * 4 + 8 * 4 + 4 + 4 + 3))
            base = name.split("[")[0]
            non_solid = (
                nquads == 0
                or "water" in base
                or "air" in base
                or ("grass" in base and "block" not in base)
                or "seagrass" in base
                or "fern" in base
                or "flower" in base
                or "dandelion" in base
                or "poppy" in base
                or "lichen" in base
                or "vine" in base
                or "cane" in base
                or "kelp" in base
                or "lily" in base
                or "sapling" in base
                or "bush" in base
                or "moss_carpet" in base
            )
            solid_state[i] = not non_solid
    return rmin, rsize, cells, solid_state


def clip_solid(e, v, lead, grid, margin=0.25):
    """Advance e by v*lead, stopping margin blocks before any solid cell in grid (axes: x, z, y)."""
    if lead <= 0 or v == (0.0, 0.0, 0.0):
        return e
    dx, dy, dz = v[0] * lead, v[1] * lead, v[2] * lead
    dist = math.sqrt(dx * dx + dy * dy + dz * dz)
    if dist < 1e-6:
        return e
    if grid is None:
        return (e[0] + dx, e[1] + dy, e[2] + dz)
    rmin, rsize, cells, solid_state = grid
    n_states = len(solid_state)
    steps = max(1, int(math.ceil(dist / 0.05)))
    for s in range(1, steps + 1):
        t = s / steps
        px, pz, py = e[0] + dx * t, e[1] + dy * t, e[2] + dz * t
        ix, iy, iz = math.floor(px) - rmin[0], math.floor(py) - rmin[1], math.floor(pz) - rmin[2]
        if 0 <= ix < rsize[0] and 0 <= iy < rsize[1] and 0 <= iz < rsize[2]:
            st = cells[(iy * rsize[2] + iz) * rsize[0] + ix]
            if st < n_states and solid_state[st]:
                back = max(0.0, dist * (s - 1) / steps - margin)
                u = back / dist
                return (e[0] + dx * u, e[1] + dy * u, e[2] + dz * u)
    return (e[0] + dx, e[1] + dy, e[2] + dz)


def write_csv(out, lines, cmd_line=None):
    exists = os.path.exists(out)
    with open(out, "a" if exists else "w", newline="\n") as f:
        if not exists:
            if cmd_line:
                f.write(f"# {cmd_line}\n")
            f.write("\n".join(lines) + "\n")
        else:
            f.write("\n".join(lines[1:]) + "\n")


def run_shift(path, out, include_box, cmd_line):
    watch, look, born, rows = record.Watch(), (0.0, 0.0), {}, []
    before, dropped = None, 0
    # when the level walk last went on, and when it stopped
    going, stopped = False, None
    projs = (("inf", None), ("box48", BOX_HALF)) if include_box else (("inf", None),)
    for ms, kind, body in record.records(path):
        if kind == record.TO_WATCH and body[32] == 6 and record.far(body)[5] == 0:
            born[record.far(body)[4]] = ms
        watch.take(kind, body)
        if kind == record.FROM_WATCH and body[32] == 129:
            look = tuple(v / 64 for v in struct.unpack_from("<hh", body, 43))
        if kind != record.TO_WATCH or body[32] != 4:
            continue
        g = record.eye_at(body, 41)
        eye = (g[0], g[2], g[1])
        walked = before is not None and record.apart(eye, before) > 0.05
        jumped = before is not None and record.apart(eye, before) > 8
        level = before is not None and record.apart(eye[:2], before[:2]) > record.SAME
        before = eye
        if jumped:
            watch.shown, going, stopped, level = {}, False, None, False
        if going and not level:
            stopped = ms
        going = level
        after_stop = not level and stopped is not None and ms - stopped <= AFTER_STOP
        ahead, right, up = basis(*look)
        per = {(pname, d): [] for pname, _ in projs for d in DISTANCES}
        apart, age = [], []
        for a, b in GRID:
            ray = [ahead[k] + HALF * a * right[k] + HALF * b * up[k] for k in range(3)]
            n = math.sqrt(dot(ray, ray))
            ray = [v / n for v in ray]
            shown = watch.shown.get(face_of(*ray))
            if shown is None:
                break
            of = (shown[0][0], shown[0][2], shown[0][1])
            apart.append(record.apart(eye, of))
            age.append(ms - born.get(shown[0], ms))
            for pname, box_half in projs:
                for d in DISTANCES:
                    per[(pname, d)].append(shift_metrics(eye, of, ray, ahead, right, up, d, box_half))
        else:
            if max(apart) <= TELEPORT:
                rows.append((ms, walked, max(apart), max(age), per, after_stop))
            else:
                dropped += 1
    if not rows:
        raise SystemExit("BAD no pose with its faces shown")
    header = "rec,poses,which,proj,blocks,unit,median,p95,worst" if include_box else "rec,poses,which,blocks,unit,median,p95,worst"
    lines = [header]
    name = path.replace("\\", "/").rsplit("/", 1)[-1]
    for which, part in (("walking", [r for r in rows if r[1]]), ("standing", [r for r in rows if not r[1]]), ("after_stop", [r for r in rows if r[5]]), ("all", rows)):
        if not part:
            continue

        def add_row(proj, blocks, unit, values):
            qs = ",".join(f"{record.quantile(values, q):.2f}" for q in (0.5, 0.95, 1))
            if include_box:
                lines.append(f"{name},{len(part)},{which},{proj},{blocks},{unit},{qs}")
            else:
                lines.append(f"{name},{len(part)},{which},{blocks},{unit},{qs}")

        add_row("", "", "eyes_apart_blocks", [r[2] for r in part])
        add_row("", "", "picture_age_ms", [r[3] for r in part])
        for pname, _ in projs:
            for d in DISTANCES:
                add_row(pname, d, "degrees", [v[0] for r in part for v in r[4][(pname, d)]])
                add_row(pname, d, "pixels", [v[1] for r in part for v in r[4][(pname, d)]])
    text = "\n".join(lines) + "\n"
    if out:
        write_csv(out, lines, cmd_line)
    print(text, end="")
    print(f"note {name}: poses with a face from before a teleport left out: {dropped}")


def run_lead(path, scene_path, leads, out, cmd_line):
    grid = load_solid_grid(scene_path) if scene_path else None
    poses = []
    look = (0.0, 0.0)
    for ms, kind, body in record.records(path):
        if kind == record.FROM_WATCH and body[32] == 129:
            look = tuple(v / 64 for v in struct.unpack_from("<hh", body, 43))
        if kind == record.TO_WATCH and body[32] == 4:
            g = record.eye_at(body, 41)
            poses.append((ms, (g[0], g[2], g[1]), look))

    # level part only: a jump or a step up gives a height speed that is over before the picture shows, and carried on it doubles the error
    # 4-tick (200 ms) smoothed velocity, 0 when standing (last tick <= 0.05) or across a jump
    vel_by_pose = []
    for i, (ms, eye, _) in enumerate(poses):
        if i < 4 or any(record.apart(poses[k][1], poses[k - 1][1]) > 8 for k in range(i - 3, i + 1)):
            vel_by_pose.append((0.0, 0.0, 0.0))
            continue
        pms, peye, _ = poses[i - 4]
        dt = (ms - pms) / 1000.0
        if record.apart(eye, poses[i - 1][1]) <= 0.05 or dt <= 0:
            vel_by_pose.append((0.0, 0.0, 0.0))
        else:
            vel_by_pose.append(((eye[0] - peye[0]) / dt, (eye[1] - peye[1]) / dt, 0.0))

    watch, look = record.Watch(), (0.0, 0.0)
    born_pred = {}
    pose_idx = -1
    before = None
    rows = []
    for ms, kind, body in record.records(path):
        if kind == record.TO_WATCH and body[32] == 6 and record.far(body)[5] == 0:
            feye = record.far(body)[4]
            of = (feye[0], feye[2], feye[1])
            v = (0.0, 0.0, 0.0)
            for j in range(pose_idx, max(-1, pose_idx - 40), -1):
                if record.apart(poses[j][1], of) < 1e-4:
                    v = vel_by_pose[j]
                    break
            else:
                if pose_idx >= 0:
                    v = vel_by_pose[pose_idx]
            born_pred[feye] = {L: clip_solid(of, v, L, grid) for L in leads}
        watch.take(kind, body)
        if kind == record.FROM_WATCH and body[32] == 129:
            look = tuple(v / 64 for v in struct.unpack_from("<hh", body, 43))
        if kind != record.TO_WATCH or body[32] != 4:
            continue
        pose_idx += 1
        g = record.eye_at(body, 41)
        eye = (g[0], g[2], g[1])
        walked = before is not None and record.apart(eye, before) > 0.05
        jumped = before is not None and record.apart(eye, before) > 8
        before = eye
        if jumped:
            watch.shown = {}
        ahead, right, up = basis(*look)
        apart0, per_ap, per_px = [], {L: [] for L in leads}, {L: [] for L in leads}
        for a, b in GRID:
            ray = [ahead[k] + HALF * a * right[k] + HALF * b * up[k] for k in range(3)]
            n = math.sqrt(dot(ray, ray))
            ray = [v / n for v in ray]
            shown = watch.shown.get(face_of(*ray))
            if shown is None:
                break
            of0 = (shown[0][0], shown[0][2], shown[0][1])
            apart0.append(record.apart(eye, of0))
            preds = born_pred.get(shown[0], {L: of0 for L in leads})
            for L in leads:
                of = preds[L]
                per_ap[L].append(record.apart(eye, of))
                _, px = shift_metrics(eye, of, ray, ahead, right, up, 24, BOX_HALF)
                per_px[L].append(px)
        else:
            if max(apart0) <= TELEPORT:
                rows.append((ms, walked, {L: max(per_ap[L]) for L in leads}, per_px))

    lines = ["rec,poses,which,lead_s,unit,median,p95,worst"]
    name = path.replace("\\", "/").rsplit("/", 1)[-1]
    for which, part in (("walking", [r for r in rows if r[1]]), ("standing", [r for r in rows if not r[1]]), ("all", rows)):
        if not part:
            continue
        for L in leads:
            ap = [r[2][L] for r in part]
            px = [v for r in part for v in r[3][L]]
            lines.append(f"{name},{len(part)},{which},{L:.2f},eyes_apart_blocks," + ",".join(f"{record.quantile(ap, q):.2f}" for q in (0.5, 0.95, 1)))
            lines.append(f"{name},{len(part)},{which},{L:.2f},px24_box48," + ",".join(f"{record.quantile(px, q):.2f}" for q in (0.5, 0.95, 1)))
    if out:
        write_csv(out, lines, cmd_line)
    print("\n".join(lines))


def run_age(path, out, cmd_line):
    poses, far_first, far_last, shown_at, far_totals = [], {}, {}, {}, []
    for ms, kind, body in record.records(path):
        if kind == record.TO_WATCH and body[32] == 4:
            poses.append((ms, record.eye_at(body, 41)))
        elif kind == record.TO_WATCH and body[32] == 6:
            ident, _, _, _, eye, offset, total, data = record.far(body)
            if offset == 0:
                far_first[ident] = (ms, eye, total)
                far_totals.append(total)
            if offset + len(data) == total:
                far_last[ident] = ms
        elif kind == record.FROM_WATCH and body[32] == 132:
            named = struct.unpack_from("<I", body, 41)[0]
            for ident in list(far_last):
                if ident <= named and ident not in shown_at:
                    shown_at[ident] = ms

    pre_send, wire_send, watch_ans, born_to_shown, total_age = [], [], [], [], []
    wire_300, born_300, total_300 = [], [], []
    pi = 0
    for ident in sorted(far_first):
        t_first, eye, total = far_first[ident]
        while pi + 1 < len(poses) and poses[pi + 1][0] <= t_first:
            pi += 1
        match_ms = next((poses[j][0] for j in range(pi, max(-1, pi - 60), -1) if record.apart(poses[j][1], eye) < 1e-6), None)
        if match_ms is None:
            continue
        t_last, t_shown = far_last.get(ident), shown_at.get(ident)
        pre = t_first - match_ms
        pre_send.append(pre)
        if t_last is not None:
            w150 = t_last - t_first
            wire_send.append(w150)
            n_pieces = (total + PIECE - 1) // PIECE
            # At 300 KB/s (15000 B/tick), 2 pieces of 8258 B leave per 50 ms tick
            w300 = ((n_pieces - 1) // 2) * 50
            wire_300.append(w300)
            if t_shown is not None:
                ans = t_shown - t_last
                watch_ans.append(ans)
                born_to_shown.append(t_shown - t_first)
                total_age.append(t_shown - match_ms)
                born_300.append(w300 + ans)
                total_300.append(pre + w300 + ans)

    lines = ["rec,faces,part,unit,median,p95,worst"]
    name = path.replace("\\", "/").rsplit("/", 1)[-1]
    for label, unit, arr in (
        ("pre_send_pose_to_far0", "ms", pre_send),
        ("wire_send_150kbps", "ms", wire_send),
        ("watch_answer", "ms", watch_ans),
        ("born_to_shown_150kbps", "ms", born_to_shown),
        ("total_pose_to_shown_150kbps", "ms", total_age),
        ("wire_send_300kbps_est", "ms", wire_300),
        ("born_to_shown_300kbps_est", "ms", born_300),
        ("total_pose_to_shown_300kbps_est", "ms", total_300),
        ("far_face_bytes", "bytes", far_totals),
    ):
        qs = ",".join(f"{record.quantile(arr, q):.1f}" for q in (0.5, 0.95, 1))
        lines.append(f"{name},{len(arr)},{label},{unit},{qs}")
    if out:
        write_csv(out, lines, cmd_line)
    print("\n".join(lines))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("rec")
    p.add_argument("out", nargs="?")
    p.add_argument("--mode", choices=("inf", "box", "lead", "age"), default="inf")
    p.add_argument("--scene")
    p.add_argument("--leads", default="0,0.2,0.35,0.5,0.75,1.0")
    args = p.parse_args()
    cmd_line = "python mods/wristcraft/gate/w2i_shift.py " + " ".join(sys.argv[1:])
    if args.mode in ("inf", "box"):
        run_shift(args.rec, args.out, args.mode == "box", cmd_line)
    elif args.mode == "lead":
        leads = tuple(float(x) for x in args.leads.split(","))
        run_lead(args.rec, args.scene, leads, args.out, cmd_line)
    elif args.mode == "age":
        run_age(args.rec, args.out, cmd_line)


if __name__ == "__main__":
    main()
