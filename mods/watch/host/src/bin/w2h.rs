//! `w2h walk BOX.scene POSES.tsv`, `w2h diag` (the same arguments) and `w2h river BOX.scene [GLASS.scene]`: the W2h candidates over one dump of the world (gate/w2h.sh).
//! Prints `SUM <set> <candidate> <what>=median/p95/worst ...` (R: worst = least) and `ROW` lines per set. The finder runs one set at a time, on its own
//! 3 threads; times are this PC's and mean something only while no game runs.
use std::collections::HashMap;
use std::time::Instant;
use watch_host::candidates::{Chooser, Kinds, STEPS, covered, differ, flips, leaf_states, missing, part, unknown, unseen};
use watch_host::faces::{self, LIMIT, Record, Seen, exposed, merge, merge_over, origin, within};
use watch_host::scene::{Pose, Region, Scene};
use watch_host::shapes::Shapes;

/// Every nth set is drawn and compared pixel by pixel.
const DRAWN: usize = 8;

struct World {
    scene: Scene,
    kinds: Kinds,
}

impl World {
    fn read(path: &str) -> Self {
        let scene = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(path).expect("dump"))).expect("scene dump");
        let mut shapes = Shapes::new(scene.fluids);
        scene.states.iter().for_each(|s| shapes.add(s, &scene.sprites));
        let names: Vec<&str> = scene.states.iter().map(|s| s.name.as_str()).collect();
        let kinds = Kinds::new(shapes, &names);
        println!("note {path}: cells={} unknown={} states={}", scene.region.cells.len(), unknown(&scene.region), scene.states.len());
        Self { scene, kinds }
    }
}

fn timed<T>(ms: &mut f64, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    *ms += start.elapsed().as_secs_f64() * 1000.0;
    out
}

/// median / p95 / worst of the numbers, `low`: the worst is the smallest (p95 then the 5th).
fn spread(v: &[f64], low: bool) -> String {
    if v.is_empty() {
        return "-".into();
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| if low { b.total_cmp(a) } else { a.total_cmp(b) });
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!("{:.1}/{:.1}/{:.1}", at(0.5), at(0.95), at(1.0))
}

#[derive(Default)]
struct Tally {
    columns: Vec<(&'static str, bool, Vec<f64>)>,
    counts: Vec<(&'static str, usize)>,
    sets: usize,
}

impl Tally {
    fn put(&mut self, name: &'static str, low: bool, v: f64) {
        match self.columns.iter_mut().find(|c| c.0 == name) {
            Some(c) => c.2.push(v),
            None => self.columns.push((name, low, vec![v])),
        }
    }
    fn add(&mut self, name: &'static str, n: usize) {
        match self.counts.iter_mut().find(|c| c.0 == name) {
            Some(c) => c.1 += n,
            None => self.counts.push((name, n)),
        }
    }
    fn say(&self, set: &str, candidate: &str) {
        let columns = self.columns.iter().map(|(n, low, v)| format!("{n}={}", spread(v, *low)));
        let counts = self.counts.iter().map(|(n, c)| format!("{n}={c}"));
        println!("SUM {set} {candidate} sets={} {}", self.sets, columns.chain(counts).collect::<Vec<_>>().join(" "));
    }
}

/// One candidate run over the sets in order.
struct Run {
    name: &'static str,
    /// A fixed radius; else the largest step that fits, with `chooser`'s margin and spare.
    fixed: Option<f32>,
    /// Without hysteresis: each set chosen on its own.
    fresh: bool,
    blend: bool,
    over: bool,
    chooser: Chooser,
    tally: Tally,
    before: HashMap<[i32; 3], bool>,
    radius: Option<f32>,
}

impl Run {
    fn new(name: &'static str, fixed: Option<f32>, (margin, spare): (f32, usize)) -> Self {
        Self { name, fixed, fresh: false, blend: false, over: false, chooser: Chooser::new(margin, spare), tally: Tally::default(), before: HashMap::new(), radius: None }
    }
}

struct Made {
    region: Region,
    seen: Vec<Seen>,
    records: Vec<Record>,
}

/// One set of one candidate.
fn step(w: &World, run: &mut Run, place: &Scene, pose: &Pose, index: usize) -> Vec<String> {
    let kinds = &w.kinds;
    let zero = origin(pose);
    let (mut ms, mut searches, mut merging) = (0.0, 0, 0.0);
    let mut made: HashMap<u32, Made> = HashMap::new();
    let chooser = run.chooser.clone();
    let (blend, over) = (run.blend, run.over);
    let mut make = |r: f32| -> usize {
        let m = made.entry(r.to_bits()).or_insert_with(|| {
            let region = kinds.leaves(&place.region, pose.eye, |p, d| chooser.holed(r, p, d));
            let seen = if blend {
                // timed is the one search a version in the mod would make; the candidate here needs a second for the water faces
                timed(&mut ms, || kinds.behind(&region, pose));
                kinds.seen_through(&region, pose)
            } else {
                timed(&mut ms, || kinds.seen(&region, pose))
            };
            searches += 1;
            let records = timed(&mut merging, || {
                if over {
                    let open = unseen(kinds, &region, pose, &seen);
                    merge_over(&region, &seen, &open, &covered(kinds, &region, pose), zero, place.dark, place)
                } else {
                    merge(&region, &seen, zero, place.dark, place)
                }
            });
            Made { region, seen, records }
        });
        m.records.len()
    };
    let (radius, at) = match run.fixed {
        Some(r) => (r, None),
        None => {
            if run.fresh {
                let (margin, spare, limit) = (run.chooser.margin, run.chooser.spare, run.chooser.limit);
                run.chooser = Chooser::new(margin, spare);
                run.chooser.limit = limit;
            }
            let i = run.chooser.choose(|i| make(STEPS[i]));
            (STEPS[i], Some(i))
        }
    };
    let uncut = make(radius);
    let solid = if uncut > LIMIT { make(0.0) } else { 0 };
    let chosen = &made[&radius.to_bits()];
    let (records, cut) = if uncut <= LIMIT {
        (chosen.records.clone(), None)
    } else {
        let closed = &made[&0f32.to_bits()];
        let (records, cut) = within(&closed.region, chosen.seen.clone(), || closed.seen.clone(), pose, place.dark, place, LIMIT);
        (records, Some(cut))
    };
    let leaves = leaf_states(kinds, &chosen.region, &chosen.seen);
    let flipped = flips(&run.before, &leaves);
    let t = &mut run.tally;
    t.sets += 1;
    t.put("records", false, records.len() as f64);
    t.put("uncut", false, uncut as f64);
    t.put("R", true, f64::from(radius));
    t.put("flips", false, flipped as f64);
    t.put("searches", false, searches as f64);
    t.put("search_ms", false, ms);
    t.put("merge_ms", false, merging);
    if run.radius.is_some() {
        t.add("R_changes", usize::from(run.radius != Some(radius)));
    }
    t.add("over_limit", usize::from(uncut > LIMIT));
    t.add("all_solid_too_big", usize::from(solid > LIMIT));
    if let Some(cut) = cut {
        t.add("cut_plants", usize::from(cut.plants > 0));
        t.add("cut_radius", usize::from(cut.radius < faces::RADIUS));
        t.add("cut_records", usize::from(cut.records > 0));
    }
    if blend {
        t.put("blended", false, kinds.blended(&records) as f64);
    }
    let mut rows = vec![format!("ROW {index} {} records={} uncut={uncut} R={radius} flips={flipped} searches={searches} ms={:.1}", run.name, records.len(), ms + merging)];
    if index % DRAWN == 0 && !blend {
        // what the search itself misses, whatever the limit cut
        let truth = merge(&chosen.region, &exposed(&chosen.region, &kinds.shapes, pose, false), zero, place.dark, place);
        let [centre, worst] = missing(kinds, &w.scene.sprites, &chosen.region, &chosen.records, &truth, pose);
        t.add("drawn", 1);
        t.add("missing_centre", centre);
        t.put("missing_worst", false, worst as f64);
        rows.push(format!("ROW {index} {} missing centre={centre} worst={worst}", run.name));
    }
    run.before = leaves;
    run.radius = Some(radius);
    if let Some(i) = at {
        run.chooser.made(kinds, &place.region, pose.eye, i);
    } else {
        run.chooser = Chooser::new(run.chooser.margin, run.chooser.spare);
    }
    rows
}

/// Question 1a and 4: today's set, what its open version holds, and the merge over hidden faces beside it.
fn today(w: &World, t: &mut Tally, over: &mut [Tally; 2], place: &Scene, pose: &Pose, index: usize, recorded: Option<usize>) {
    let kinds = &w.kinds;
    let zero = origin(pose);
    let (mut find, mut again, mut merged) = (0.0, 0.0, 0.0);
    let open = timed(&mut find, || kinds.seen(&place.region, pose));
    let records = timed(&mut merged, || merge(&place.region, &open, zero, place.dark, place));
    let solid = records.len() > LIMIT;
    let (set, cut) = within(&place.region, open.clone(), || timed(&mut again, || faces::visible(&place.region, &kinds.shapes, pose, true)), pose, place.dark, place, LIMIT);
    t.sets += 1;
    t.put("block_faces", false, open.len() as f64);
    t.put("open_records", false, records.len() as f64);
    t.put("records", false, set.len() as f64);
    t.put("find_ms", false, find);
    t.put("set_ms", false, find + again + merged);
    t.add("solid_sets", usize::from(solid));
    t.add("cut_plants", usize::from(cut.plants > 0));
    t.add("cut_radius", usize::from(cut.radius < faces::RADIUS));
    t.add("cut_records", usize::from(cut.records > 0));
    if let Some(n) = recorded {
        t.put("off_recorded", false, (set.len() as f64 - n as f64).abs());
    }
    // all leaves holed, and all solid
    let closed = kinds.leaves(&place.region, pose.eye, |_, _| false);
    let closed_seen = kinds.seen(&closed, pose);
    for (o, (region, seen)) in over.iter_mut().zip([(&place.region, &open), (&closed, &closed_seen)]) {
        let (mut plain_ms, mut over_ms) = (0.0, 0.0);
        let plain = timed(&mut plain_ms, || merge(region, seen, zero, place.dark, place));
        let filled = timed(&mut over_ms, || {
            let rest = unseen(kinds, region, pose, seen);
            merge_over(region, seen, &rest, &covered(kinds, region, pose), zero, place.dark, place)
        });
        o.sets += 1;
        o.put("without", false, plain.len() as f64);
        o.put("with", false, filled.len() as f64);
        o.put("saved_pct", true, 100.0 * (plain.len() - filled.len()) as f64 / plain.len().max(1) as f64);
        o.put("extra_ms", false, over_ms - plain_ms);
        o.add("over_limit_without", usize::from(plain.len() > LIMIT));
        o.add("over_limit_with", usize::from(filled.len() > LIMIT));
        if index % DRAWN == 0 {
            let truth = merge(region, &exposed(region, &kinds.shapes, pose, false), zero, place.dark, place);
            let [changed, wrong, off] = differ(kinds, &w.scene.sprites, region, [&plain, &filled, &truth], pose);
            o.add("drawn", 1);
            o.add("pixels_changed", changed);
            o.add("pixels_changed_and_wrong", wrong);
            o.add("pixels_wrong_without", off);
        }
    }
}

struct Row {
    pose: Pose,
    recorded: usize,
}

/// `x y z yaw pitch records`, one set a line.
fn poses(path: &str) -> Vec<Row> {
    let text = std::fs::read_to_string(path).expect("poses");
    text.lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            (v.len() == 6).then(|| Row { pose: Pose { eye: [v[0], v[1], v[2]], yaw: v[3] as f32, pitch: v[4] as f32 }, recorded: v[5] as usize })
        })
        .collect()
}

fn walk(w: &World, rows: &[Row]) {
    let mut runs = vec![Run::new("R-largest", None, (0.0, 0)), Run::new("R-spare", None, (0.0, 100)), Run::new("R-spare-margin1", None, (1.0, 100)), Run::new("R-spare-margin2", None, (2.0, 100))];
    runs[0].fresh = true;
    for (name, r) in [("fixed-4", 4.0), ("fixed-6", 6.0), ("fixed-8", 8.0), ("fixed-12", 12.0)] {
        runs.push(Run::new(name, Some(r), (0.0, 0)));
    }
    let mut over = Run::new("R-spare-margin1-over", None, (1.0, 100));
    over.over = true;
    let mut both = Run::new("R-spare-margin1-blend", None, (1.0, 100));
    both.blend = true;
    runs.extend([over, both]);
    let (mut t, mut hidden) = (Tally::default(), [Tally::default(), Tally::default()]);
    for (i, row) in rows.iter().enumerate() {
        let place = part(&w.scene, row.pose.eye);
        today(w, &mut t, &mut hidden, &place, &row.pose, i, Some(row.recorded));
        for run in &mut runs {
            step(w, run, &place, &row.pose, i).iter().for_each(|r| println!("{r}"));
        }
        if i % 40 == 0 {
            eprintln!("walk {i}/{}", rows.len());
        }
    }
    t.say("walk", "today");
    hidden[0].say("walk", "hidden-merge-leaves-holed");
    hidden[1].say("walk", "hidden-merge-leaves-solid");
    for run in &runs {
        run.tally.say("walk", run.name);
    }
}

/// Places at the water: eyes on the banks, and standing in and under it; each looking level and down at the water.
fn places(w: &World, around: [i32; 3]) -> Vec<(&'static str, Pose)> {
    const REACH: i32 = 40;
    let region = &w.scene.region;
    let state = |p: [i32; 3]| region.get(p);
    let solid = |p: [i32; 3]| w.kinds.shapes.models.get(state(p) as usize).is_some_and(|m| m.solid == 16 && m.fluid.is_none() && !m.leaves);
    let air = |p: [i32; 3]| w.kinds.shapes.models.get(state(p) as usize).is_some_and(|m| m.faces.is_empty() && m.fluid.is_none() || m.plant && m.fluid.is_none());
    let water = |p: [i32; 3]| w.kinds.is_water(state(p));
    let mut surface = Vec::new();
    for x in around[0] - REACH..=around[0] + REACH {
        for z in around[2] - REACH..=around[2] + REACH {
            if let Some(y) = (around[1] - 12..around[1] + 6).rev().find(|&y| water([x, y, z]) && air([x, y + 1, z])) {
                surface.push([x, y, z]);
            }
        }
    }
    println!("note water surface blocks within {REACH} of {around:?}: {}", surface.len());
    let toward = |eye: [f64; 3]| -> f32 {
        let near: Vec<&[i32; 3]> = surface.iter().filter(|s| (f64::from(s[0]) - eye[0]).hypot(f64::from(s[2]) - eye[2]) < 10.0).collect();
        let n = near.len().max(1) as f64;
        let [x, z] = [0, 2].map(|i| near.iter().map(|s| f64::from(s[i]) + 0.5).sum::<f64>() / n);
        (-(x - eye[0])).atan2(z - eye[2]).to_degrees() as f32
    };
    // columns of ground beside the water, two blocks of air above
    let mut banks = Vec::new();
    let mut shallow = Vec::new();
    let mut deep = Vec::new();
    for s in &surface {
        for d in [[1, 0], [-1, 0], [0, 1], [0, -1]] {
            let b = [s[0] + d[0], s[1], s[2] + d[1]];
            if let Some(y) = [b[1] + 1, b[1]].into_iter().find(|&y| solid([b[0], y, b[2]]) && air([b[0], y + 1, b[2]]) && air([b[0], y + 2, b[2]])) {
                banks.push([b[0], y + 1, b[2]]);
            }
        }
        let depth = (0..12).take_while(|&k| water([s[0], s[1] - k, s[2]])).count() as i32;
        if depth == 1 {
            shallow.push(*s);
        } else if depth >= 2 {
            deep.push([s[0], s[1] - depth + 1, s[2]]);
        }
    }
    banks.sort_unstable();
    banks.dedup();
    banks.sort_by_key(|b| (b[0] - around[0]).pow(2) + (b[2] - around[2]).pow(2));
    let spread = |v: &[[i32; 3]], n: usize| -> Vec<[i32; 3]> { (0..n.min(v.len())).map(|i| v[i * v.len() / n.min(v.len())]).collect() };
    println!("note bank columns={} one block deep={} deeper={}", banks.len(), shallow.len(), deep.len());
    // the dump's own standing player, then the places found
    let mut out = vec![("stand", w.scene.pose), ("stand-down", Pose { pitch: 45.0, ..w.scene.pose })];
    let stand = |p: [i32; 3], up: f64| [f64::from(p[0]) + 0.5, f64::from(p[1]) + up, f64::from(p[2]) + 0.5];
    for (kind, list, up) in [("bank", spread(&banks, 8), 1.62), ("wading", spread(&shallow, 3), 1.62), ("under", spread(&deep, 3), 0.62)] {
        for p in list {
            let eye = stand(p, up);
            let yaw = toward(eye);
            out.push((kind, Pose { eye, yaw, pitch: 0.0 }));
            out.push((if kind == "bank" { "bank-down" } else if kind == "wading" { "wading-down" } else { "under-down" }, Pose { eye, yaw, pitch: 45.0 }));
        }
    }
    out
}

/// Question 2 and 3 at one dump: today's set against the set seen through, both under the limit with and without the leaves rule.
fn river(w: &World, set: &str, list: &[(&'static str, Pose)]) {
    let kinds = &w.kinds;
    let mut today_t = Tally::default();
    let mut through_t = Tally::default();
    let mut both = Run::new("blend-R-spare-margin1", None, (1.0, 100));
    (both.blend, both.fresh) = (true, true);
    let mut kinds_of: HashMap<&str, [Tally; 2]> = HashMap::new();
    for (i, (kind, pose)) in list.iter().enumerate() {
        let place = part(&w.scene, pose.eye);
        let zero = origin(pose);
        let open = kinds.seen(&place.region, pose);
        let (now, _) = within(&place.region, open.clone(), || faces::visible(&place.region, &kinds.shapes, pose, true), pose, place.dark, &place, LIMIT);
        let mut ms = 0.0;
        timed(&mut ms, || kinds.behind(&place.region, pose));
        let seen = kinds.seen_through(&place.region, pose);
        let all = merge(&place.region, &seen, zero, place.dark, &place);
        let closed = || kinds.seen_through(&kinds.leaves(&place.region, pose.eye, |_, _| false), pose);
        let (cut_set, cut) = within(&place.region, seen.clone(), closed, pose, place.dark, &place, LIMIT);
        let open_records = merge(&place.region, &open, zero, place.dark, &place);
        // records with the blend mark today's look would carry, and the ones that the watch gets only by seeing through
        let marked = kinds.blended(&open_records);
        let more = all.len() as i64 - open_records.len() as i64;
        let tallies = kinds_of.entry(*kind).or_default();
        for t in [&mut today_t, &mut tallies[0]] {
            t.sets += 1;
            t.put("records", false, now.len() as f64);
            t.put("open_records", false, open_records.len() as f64);
            t.put("blend_marked", false, marked as f64);
        }
        for t in [&mut through_t, &mut tallies[1]] {
            t.sets += 1;
            t.put("uncut", false, all.len() as f64);
            t.put("more_than_open", false, more as f64);
            t.put("blend_marked", false, kinds.blended(&all) as f64);
            t.put("records_cut_set", false, cut_set.len() as f64);
            t.put("search_ms", false, ms);
            t.add("over_limit", usize::from(all.len() > LIMIT));
            t.add("solid_leaves", usize::from(cut.solid_leaves));
            t.add("cut_plants", usize::from(cut.plants > 0));
            t.add("cut_radius", usize::from(cut.radius < faces::RADIUS));
            t.add("cut_records", usize::from(cut.records > 0));
        }
        // what lies behind, checked on the region without water against all its faces
        let dry = kinds.dry(&place.region);
        let behind = merge(&dry, &kinds.seen(&dry, pose), zero, place.dark, &place);
        let truth = merge(&dry, &exposed(&dry, &kinds.shapes, pose, false), zero, place.dark, &place);
        let [centre, worst] = missing(kinds, &w.scene.sprites, &dry, &behind, &truth, pose);
        through_t.add("missing_centre", centre);
        through_t.put("missing_worst", false, worst as f64);
        println!("ROW {set} {i} {kind} eye={:?} yaw={:.0} pitch={:.0} today={} open={} through={} marked={} behind_missing={centre}/{worst} cut={cut:?}", pose.eye.map(|v| (v * 10.0).round() / 10.0), pose.yaw, pose.pitch, now.len(), open_records.len(), all.len(), kinds.blended(&all));
        both.before.clear();
        step(w, &mut both, &place, pose, i).iter().for_each(|r| println!("{r} {set} {kind}"));
    }
    today_t.say(set, "today");
    through_t.say(set, "through");
    both.tally.say(set, both.name);
    let mut names: Vec<_> = kinds_of.keys().copied().collect();
    names.sort_unstable();
    for name in names {
        kinds_of[name][0].say(set, &format!("today:{name}"));
        kinds_of[name][1].say(set, &format!("through:{name}"));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let w = World::read(&args[1]);
    match args[0].as_str() {
        "walk" => walk(&w, &poses(&args[2])),
        "river" => {
            let around = [-240, 63, 32];
            river(&w, "river", &places(&w, around));
            if let Some(glass) = args.get(2) {
                let g = World::read(glass);
                river(&g, "glass", &places(&g, around));
            }
        }
        "diag" => {
            let rows = poses(&args[2]);
            let mut sum = [0usize; 6];
            let mut dry_missing = [0usize; 2];
            let mut control = [0usize; 2];
            for (index, row) in rows.iter().enumerate().step_by(DRAWN) {
                let place = part(&w.scene, row.pose.eye);
                let pose = &row.pose;
                let zero = origin(pose);
                let dry = w.kinds.dry(&place.region);
                let d = merge(&dry, &w.kinds.seen(&dry, pose), zero, place.dark, &place);
                let dt = merge(&dry, &exposed(&dry, &w.kinds.shapes, pose, false), zero, place.dark, &place);
                let m = missing(&w.kinds, &w.scene.sprites, &dry, &d, &dt, pose);
                dry_missing = [dry_missing[0].max(m[0]), dry_missing[1].max(m[1])];
                let seen = w.kinds.seen(&place.region, pose);
                let plain = merge(&place.region, &seen, zero, place.dark, &place);
                let rest = unseen(&w.kinds, &place.region, pose, &seen);
                let cov = covered(&w.kinds, &place.region, pose);
                let truth = merge(&place.region, &exposed(&place.region, &w.kinds.shapes, pose, false), zero, place.dark, &place);
                let only_open = merge_over(&place.region, &seen, &rest, &[], zero, place.dark, &place);
                let only_cov = merge_over(&place.region, &seen, &[], &cov, zero, place.dark, &place);
                let a = differ(&w.kinds, &w.scene.sprites, &place.region, [&plain, &only_open, &truth], pose);
                let b = differ(&w.kinds, &w.scene.sprites, &place.region, [&plain, &only_cov, &truth], pose);
                let reversed: Vec<Record> = plain.iter().rev().copied().collect();
                let c = differ(&w.kinds, &w.scene.sprites, &place.region, [&plain, &reversed, &truth], pose);
                // control: the same records in another order, for what ties at equal depth alone change
                control = [control[0] + c[0], control[1] + c[1]];
                for k in 0..3 {
                    sum[k] += a[k];
                    sum[3 + k] += b[k];
                }
                println!("diag {index} records plain={} open={} covered={} open_px={a:?} cov_px={b:?}", plain.len(), only_open.len(), only_cov.len());
            }
            println!("diag total open={:?} covered={:?} dry_missing={dry_missing:?} control_reversed={control:?} wrong_by_depth(nearer,farther,same)={:?}", &sum[..3], &sum[3..], watch_host::candidates::DEPTHS);
        }
        _ => panic!("walk BOX POSES | diag BOX POSES | river BOX [GLASS]"),
    }
}
