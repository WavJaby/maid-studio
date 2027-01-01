//! `w2h walk BOX.scene POSES.tsv` and `w2h river BOX.scene [GLASS.scene]`: the leaf rule of the mod (`faces::Leaves`) over one dump of the world, and the
//! water-to-see-through candidate beside it (gate/w2h.sh). Prints `SUM <set> <candidate> <what>=median/p95/worst ...` (R: worst = least) and `ROW` lines
//! per set. The finder runs one set at a time, on its own 3 threads; times are this PC's and mean something only while no game runs.
use std::collections::HashMap;
use std::time::Instant;
use watch_host::candidates::{Kinds, flips, leaf_states, missing, part, unknown};
use watch_host::faces::{self, Holed, LEAF_RADII, LIMIT, Leaves, SPARE, Seen, exposed, merge, origin, within};
use watch_host::scene::{Pose, Scene};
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

/// The mod's rule run over the sets in order.
struct Run {
    name: String,
    blend: bool,
    /// Each set chosen as a first one.
    fresh: bool,
    leaves: Leaves,
    tally: Tally,
    before: HashMap<[i32; 3], bool>,
    radius: Option<f32>,
    radii: f64,
}

impl Run {
    fn new(name: impl Into<String>, spare: usize) -> Self {
        let mut leaves = Leaves::default();
        leaves.spare = spare;
        Self { name: name.into(), blend: false, fresh: false, leaves, tally: Tally::default(), before: HashMap::new(), radius: None, radii: 0.0 }
    }
    fn say(&mut self, set: &str) {
        let mean = self.radii / self.tally.sets.max(1) as f64;
        self.tally.put("R_mean", false, mean);
        self.tally.say(set, &self.name);
    }
}

/// One set of one run.
fn step(w: &World, run: &mut Run, place: &Scene, pose: &Pose, index: usize) -> Vec<String> {
    let kinds = &w.kinds;
    let zero = origin(pose);
    if run.fresh {
        run.leaves = Run::new("", run.leaves.spare).leaves;
        run.before.clear();
    }
    let had = run.leaves.clone();
    let (mut ms, mut searches, blend) = (0.0, 0, run.blend);
    let mut search = |holed: &Holed| -> Vec<Seen> {
        searches += 1;
        if blend {
            // timed is the one search a version in the mod would make; the candidate here needs a second for the water faces
            timed(&mut ms, || kinds.behind(&place.region, pose, holed));
            kinds.seen_through(&place.region, pose, holed)
        } else {
            timed(&mut ms, || kinds.seen(&place.region, pose, holed))
        }
    };
    let start = Instant::now();
    let found = search(&had.holed(had.first()));
    let (records, cut) = within(&place.region, &kinds.shapes, found, &mut search, pose, place.dark, place, LIMIT, &mut run.leaves);
    let set_ms = start.elapsed().as_secs_f64() * 1000.0;
    // the chosen search once more, untimed: its leaves, and what it misses against all faces
    let holed = had.holed(LEAF_RADII.iter().position(|&r| r == cut.leaves).expect("a step"));
    let seen = kinds.seen(&place.region, pose, &holed);
    let leaves = leaf_states(kinds, &place.region, &seen);
    let flipped = flips(&run.before, &leaves);
    let t = &mut run.tally;
    t.sets += 1;
    t.put("records", false, records.len() as f64);
    t.put("R", true, f64::from(cut.leaves));
    t.put("flips", false, flipped as f64);
    t.put("searches", false, searches as f64);
    t.put("search_ms", false, ms);
    t.put("set_ms", false, set_ms);
    if run.radius.is_some() {
        t.add("R_changes", usize::from(run.radius != Some(cut.leaves)));
    }
    t.add("solid_sets", usize::from(cut.leaves < faces::RADIUS));
    t.add("over_limit", usize::from(records.len() > LIMIT));
    t.add("cut_plants", usize::from(cut.plants > 0));
    t.add("cut_radius", usize::from(cut.radius < faces::RADIUS));
    t.add("cut_records", usize::from(cut.records > 0));
    if blend {
        t.put("blended", false, kinds.blended(&records) as f64);
    }
    let mut rows = vec![format!("ROW {index} {} records={} R={} flips={flipped} searches={searches} ms={ms:.1}", run.name, records.len(), cut.leaves)];
    if index % DRAWN == 0 && !blend {
        // what the search itself misses, whatever the limit cut
        let made = merge(&place.region, &seen, zero, place.dark, place);
        let truth = merge(&place.region, &exposed(&place.region, &kinds.shapes, pose, &holed), zero, place.dark, place);
        let [centre, worst] = missing(kinds, &w.scene.sprites, &place.region, &made, &truth, pose);
        t.add("drawn", 1);
        t.add("missing_centre", centre);
        t.put("missing_worst", false, worst as f64);
        rows.push(format!("ROW {index} {} missing centre={centre} worst={worst}", run.name));
    }
    run.before = leaves;
    run.radius = Some(cut.leaves);
    run.radii += f64::from(cut.leaves);
    rows
}

struct Row {
    pose: Pose,
}

/// `x y z yaw pitch records` (the last unused), one set a line.
fn poses(path: &str) -> Vec<Row> {
    let text = std::fs::read_to_string(path).expect("poses");
    text.lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            (v.len() == 6).then(|| Row { pose: Pose { eye: [v[0], v[1], v[2]], yaw: v[3] as f32, pitch: v[4] as f32 } })
        })
        .collect()
}

fn walk(w: &World, rows: &[Row]) {
    let mut runs: Vec<Run> = [0, 25, 50, 100, 150, 200, 300].map(|spare| Run::new(format!("spare-{spare}"), spare)).into();
    runs.push(Run::new("rule", SPARE));
    let mut both = Run::new("rule-blend", SPARE);
    both.blend = true;
    runs.push(both);
    for (i, row) in rows.iter().enumerate() {
        let place = part(&w.scene, row.pose.eye);
        for run in &mut runs {
            step(w, run, &place, &row.pose, i).iter().for_each(|r| println!("{r}"));
        }
        if i % 40 == 0 {
            eprintln!("walk {i}/{}", rows.len());
        }
    }
    for run in &mut runs {
        run.say("walk");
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

/// One dump's places at the water: the mod's set against the set seen through, both under the limit.
fn river(w: &World, set: &str, list: &[(&'static str, Pose)]) {
    let kinds = &w.kinds;
    let mut today_t = Tally::default();
    let mut through_t = Tally::default();
    let mut both = Run::new("rule-blend", SPARE);
    (both.blend, both.fresh) = (true, true);
    let mut kinds_of: HashMap<&str, [Tally; 2]> = HashMap::new();
    for (i, (kind, pose)) in list.iter().enumerate() {
        let place = part(&w.scene, pose.eye);
        let zero = origin(pose);
        let open = kinds.seen(&place.region, pose, &Holed::ALL);
        let now = |h: &Holed| kinds.seen(&place.region, pose, h);
        let (now, _) = within(&place.region, &kinds.shapes, open.clone(), now, pose, place.dark, &place, LIMIT, &mut Leaves::default());
        let mut ms = 0.0;
        timed(&mut ms, || kinds.behind(&place.region, pose, &Holed::ALL));
        let seen = kinds.seen_through(&place.region, pose, &Holed::ALL);
        let all = merge(&place.region, &seen, zero, place.dark, &place);
        let through = |h: &Holed| kinds.seen_through(&place.region, pose, h);
        let (cut_set, cut) = within(&place.region, &kinds.shapes, seen.clone(), through, pose, place.dark, &place, LIMIT, &mut Leaves::default());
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
            t.add("solid_leaves", usize::from(cut.leaves < faces::RADIUS));
            t.add("cut_plants", usize::from(cut.plants > 0));
            t.add("cut_radius", usize::from(cut.radius < faces::RADIUS));
            t.add("cut_records", usize::from(cut.records > 0));
        }
        // what lies behind, checked on the region without water against all its faces
        let dry = kinds.dry(&place.region);
        let behind = merge(&dry, &kinds.seen(&dry, pose, &Holed::ALL), zero, place.dark, &place);
        let truth = merge(&dry, &exposed(&dry, &kinds.shapes, pose, &Holed::ALL), zero, place.dark, &place);
        let [centre, worst] = missing(kinds, &w.scene.sprites, &dry, &behind, &truth, pose);
        through_t.add("missing_centre", centre);
        through_t.put("missing_worst", false, worst as f64);
        println!("ROW {set} {i} {kind} eye={:?} yaw={:.0} pitch={:.0} today={} open={} through={} marked={} behind_missing={centre}/{worst} cut={cut:?}", pose.eye.map(|v| (v * 10.0).round() / 10.0), pose.yaw, pose.pitch, now.len(), open_records.len(), all.len(), kinds.blended(&all));
        step(w, &mut both, &place, pose, i).iter().for_each(|r| println!("{r} {set} {kind}"));
    }
    today_t.say(set, "today");
    through_t.say(set, "through");
    both.say(set);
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
        _ => panic!("walk BOX POSES | river BOX [GLASS]"),
    }
}
