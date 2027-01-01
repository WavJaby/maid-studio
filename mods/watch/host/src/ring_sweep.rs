//! `w2h ring|colour|rec|river-rec`: W2i's numbers over the dumps of gate/w2i.sh. `ring` prints `SUM <place> <candidate> <what>=median/p95/worst ...`;
//! record counts are of one set, pixel shares are % of the watch's 57,600 drawn from the set's own eye against every face out to the ring's end.
use crate::candidates::{Chooser, Kinds, STEPS, part, part_of};
use crate::draw::{Flat, Picture, SIDE, draw};
use crate::faces::{self, HALF_VIEW, LEVELS, LIMIT, Material, Reach, Record, Seen, brightness, exposed_within, merge, origin, within};
use crate::report::{Tally, World, timed};
use crate::ring::{self, Rule, Shape};
use crate::scene::{Pose, Region, Scene};
use crate::textures::{HOLE, Palette, Rgb, compose};
use crate::{set, wire};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// Walk sets drawn: every nth; places: every nth.
const DRAW_WALK: usize = 8;
const DRAW_PLACE: usize = 3;
const OUTER: [f32; 2] = [48.0, 32.0];
const INNER: f32 = faces::RADIUS;
/// The variants drawn: rule for the cells at the step, and fine cells of 8 that fill a coarse one.
const VARIANTS: [(&str, Rule, usize); 4] = [("centre", Rule::Centre, 4), ("beyond", Rule::Beyond, 4), ("any", Rule::Any, 4), ("centre-fill1", Rule::Centre, 1)];

fn shape(outer: f32, rule: Rule, threshold: usize) -> Shape {
    Shape { inner: INNER, outer, rule, threshold }
}

/// The set as today, and as W2h recommends (leaves solid by distance, kept while it fits, margin 1).
fn near(kinds: &Kinds, place: &Scene, pose: &Pose, chooser: &mut Chooser) -> (Vec<Record>, Vec<Record>) {
    let zero = origin(pose);
    let open = kinds.seen(&place.region, pose);
    let (today, _) = within(&place.region, open, || faces::visible(&place.region, &kinds.shapes, pose, true), pose, place.dark, place, LIMIT);
    let mut made: HashMap<u32, (Region, Vec<Seen>, Vec<Record>)> = HashMap::new();
    let before = chooser.clone();
    let mut make = |r: f32| -> usize {
        made.entry(r.to_bits())
            .or_insert_with(|| {
                let region = kinds.leaves(&place.region, pose.eye, |p, d| before.holed(r, p, d));
                let seen = kinds.seen(&region, pose);
                let records = merge(&region, &seen, zero, place.dark, place);
                (region, seen, records)
            })
            .2
            .len()
    };
    let step = chooser.choose(|i| make(STEPS[i]));
    let uncut = make(STEPS[step]);
    let spare = if uncut <= LIMIT {
        made[&STEPS[step].to_bits()].2.clone()
    } else {
        make(0.0);
        let closed = &made[&0f32.to_bits()];
        within(&closed.0, made[&STEPS[step].to_bits()].1.clone(), || closed.1.clone(), pose, place.dark, place, LIMIT).0
    };
    chooser.made(kinds, &place.region, pose.eye, step);
    (today, spare)
}

struct Ring {
    records: Vec<Record>,
    read_cells: usize,
    ms: [f64; 3],
}

fn build(kinds: &Kinds, big: &Scene, pose: &Pose, shape: Shape) -> Ring {
    let mut ms = [0.0; 3];
    let coarse = timed(&mut ms[0], || ring::coarse(kinds, big, pose.eye, shape));
    let seen = timed(&mut ms[1], || ring::search(kinds, &coarse, pose, shape));
    let records = timed(&mut ms[2], || ring::records(&coarse, &seen, big, origin(pose)));
    // the box a reader holds: twice the reach and a block each side
    let edge = 2 * shape.outer as usize + 5;
    Ring { records, read_cells: edge * edge * edge, ms }
}

/// A ring record in the world's coordinates, for comparing rings built from different eyes.
fn placed(r: &Record, zero: [i32; 3]) -> ([i32; 3], u8, i32, i32, Material, u8) {
    let z = [zero[0], zero[2], zero[1]];
    (std::array::from_fn(|i| r.at[i] + z[i] * 16), r.direction, r.width, r.height, r.material, r.light)
}

/// Records of `ring` lying in a plane of `near` over some of the same ground: one surface twice.
fn coinciding(near: &[Record], ring: &[Record]) -> usize {
    let across = |d: u8| match d {
        0 | 1 => (0, 1, 2),
        4 | 5 => (2, 0, 1),
        _ => (1, 0, 2),
    };
    let mut planes: HashMap<(u8, i32), Vec<[i32; 4]>> = HashMap::new();
    for r in near.iter().filter(|r| r.direction < 6) {
        let (n, u, v) = across(r.direction);
        planes.entry((r.direction, r.at[n])).or_default().push([r.at[u], r.at[v], r.at[u] + r.width, r.at[v] + r.height]);
    }
    ring.iter()
        .filter(|r| {
            let (n, u, v) = across(r.direction);
            let [a, b, c, d] = [r.at[u], r.at[v], r.at[u] + r.width, r.at[v] + r.height];
            planes.get(&(r.direction, r.at[n])).is_some_and(|list| list.iter().any(|q| q[0] < c && a < q[2] && q[1] < d && b < q[3]))
        })
        .count()
}

/// Records as the drawer takes them, their texels 1 where the texture is not a hole.
fn solid(kinds: &Kinds, sprites: &[crate::scene::Sprite], records: &[Record]) -> (Vec<Flat>, Vec<[u8; 256]>) {
    let mut ids = HashMap::new();
    let mut textures = Vec::new();
    let flats = records
        .iter()
        .map(|r| {
            let id = *ids.entry(r.material.template).or_insert_with(|| {
                let t = compose(&kinds.shapes.templates[r.material.template as usize], sprites, None);
                textures.push(t.map(|c| if c.is_some() { 1 } else { HOLE }));
                textures.len() - 1
            });
            Flat::read(&r.bytes(0)).with_texture(id)
        })
        .collect();
    (flats, textures)
}

fn picture(kinds: &Kinds, sprites: &[crate::scene::Sprite], records: &[Record], pose: &Pose) -> Picture {
    let (flats, textures) = solid(kinds, sprites, records);
    draw(&flats, &textures, &[[0xffff; 256]; 8], origin(pose), pose)
}

/// Blocks from the eye of each pixel's hit; infinite for sky.
fn distances(p: &Picture) -> Vec<f32> {
    let tan = HALF_VIEW.to_radians().tan();
    let half = SIDE as f32 / 2.0;
    p.depth
        .iter()
        .enumerate()
        .map(|(i, &t)| {
            let (sx, sy) = (((i % SIDE) as f32 + 0.5 - half) / half * tan, (half - (i / SIDE) as f32 - 0.5) / half * tan);
            t * (1.0 + sx * sx + sy * sy).sqrt() / 16.0
        })
        .collect()
}

/// Pixel shares, % of the screen, of the near set with a ring against all faces.
fn shares(near: &Picture, ring: &Picture, truth: &[f32], outer: f32) -> [(&'static str, f64); 6] {
    let (dn, dr) = (distances(near), distances(ring));
    let mut n = [0usize; 6];
    for i in 0..truth.len() {
        let comp = dn[i].min(dr[i]);
        let t = truth[i];
        // the step: where the full blocks end
        let behind = comp - t > 3.0;
        n[0] += usize::from(behind && (20.0..28.0).contains(&t));
        n[1] += usize::from(behind && t >= 28.0 && t <= outer - 2.0);
        n[2] += usize::from(near.depth[i].is_finite() && (near.depth[i] - ring.depth[i]).abs() <= 1.0);
        n[3] += usize::from(near.depth[i].is_finite() && ring.depth[i] < near.depth[i] - 1.0);
        n[4] += usize::from(comp.is_finite() && t.is_infinite());
        n[5] += usize::from(comp.is_infinite() && t <= outer - 2.0);
    }
    let pct = |k: usize| 100.0 * n[k] as f64 / truth.len() as f64;
    [("step_missing", pct(0)), ("ring_missing", pct(1)), ("doubled", pct(2)), ("ring_over_near", pct(3)), ("sticks_into_sky", pct(4)), ("sky_for_block", pct(5))]
}

/// One run of sets at one place, in order.
struct Place {
    name: String,
    today: Tally,
    rings: [Tally; 2],
    drawn: HashMap<(usize, &'static str), Tally>,
    chooser: Chooser,
    before: [HashSet<([i32; 3], u8, i32, i32, Material, u8)>; 2],
    built: [Option<[f64; 3]>; 3],
    moved: [usize; 3],
    changed: [usize; 2],
}

impl Place {
    fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            today: Tally::default(),
            rings: Default::default(),
            drawn: HashMap::new(),
            chooser: Chooser::new(1.0, 100),
            before: Default::default(),
            built: [None; 3],
            moved: [0; 3],
            changed: [0; 2],
        }
    }

    fn set(&mut self, w: &World, pose: &Pose, draw_it: bool) {
        let kinds = &w.kinds;
        let place = part(&w.scene, pose.eye);
        let big = part_of(&w.scene, pose.eye, OUTER[0] as i32 + 4);
        let (today, spare) = near(kinds, &place, pose, &mut self.chooser);
        self.today.sets += 1;
        self.today.put("records", false, today.len() as f64);
        self.today.put("records_spare", false, spare.len() as f64);
        for (k, &from) in [2.0, 4.0, 8.0].iter().enumerate() {
            if self.built[k].is_none_or(|b| (0..3).map(|i| (b[i] - pose.eye[i]).powi(2)).sum::<f64>().sqrt() > from) {
                self.moved[k] += 1;
                self.built[k] = Some(pose.eye);
            }
        }
        for (k, &outer) in OUTER.iter().enumerate() {
            let ring = build(kinds, &big, pose, shape(outer, Rule::Centre, 4));
            let n = ring.records.len();
            let t = &mut self.rings[k];
            t.sets += 1;
            t.put("ring_records", false, n as f64);
            for (which, base, names) in [(0, today.len(), ["sum_today", "over_today", "left_today", "ring_cut_today"]), (1, spare.len(), ["sum_spare", "over_spare", "left_spare", "ring_cut_spare"])] {
                let _ = which;
                t.put(names[0], false, (base + n) as f64);
                t.add(names[1], usize::from(base + n > LIMIT));
                // the ring cut first: what the near set leaves free is its
                let left = LIMIT.saturating_sub(base).min(n);
                t.put(names[2], true, 100.0 * left as f64 / n.max(1) as f64);
                t.add(names[3], usize::from(left < n));
            }
            t.put("downsample_ms", false, ring.ms[0]);
            t.put("cull_ms", false, ring.ms[1]);
            t.put("merge_ms", false, ring.ms[2]);
            t.put("cells_in_box", false, ring.read_cells as f64);
            t.put("coinciding_records", false, coinciding(&today, &ring.records) as f64);
            let now: HashSet<_> = ring.records.iter().map(|r| placed(r, origin(pose))).collect();
            if t.sets > 1 {
                self.changed[k] += usize::from(now != self.before[k]);
                t.put("new_records_since_last", false, now.difference(&self.before[k]).count() as f64);
            } else {
                t.put("new_records_since_last", false, n as f64);
            }
            self.before[k] = now;
        }
        if draw_it {
            for (k, &outer) in OUTER.iter().enumerate() {
                let reach = Reach { from: 0.0, to: outer, step: 2 };
                let truth = merge(&big.region, &exposed_within(&big.region, &kinds.shapes, pose, reach), origin(pose), big.dark, &big);
                let truth = distances(&picture(kinds, &w.scene.sprites, &truth, pose));
                let near = picture(kinds, &w.scene.sprites, &today, pose);
                let dn = distances(&near);
                let none = self.drawn.entry((k, "no-ring")).or_default();
                none.sets += 1;
                let left = (0..truth.len()).filter(|&i| dn[i].is_infinite() && truth[i] <= outer - 2.0).count();
                none.put("left_to_picture", false, 100.0 * left as f64 / truth.len() as f64);
                for (name, rule, threshold) in VARIANTS {
                    let ring = build(kinds, &big, pose, shape(outer, rule, threshold));
                    let t = self.drawn.entry((k, name)).or_default();
                    t.sets += 1;
                    t.put("ring_records", false, ring.records.len() as f64);
                    t.put("coinciding_records", false, coinciding(&today, &ring.records) as f64);
                    for (what, v) in shares(&near, &picture(kinds, &w.scene.sprites, &ring.records, pose), &truth, outer) {
                        t.put(what, false, v);
                    }
                }
            }
        }
    }

    fn say(&self, sets_in_order: bool) {
        self.today.say(&self.name, "near");
        for (k, outer) in OUTER.iter().enumerate() {
            let tag = format!("ring24-{outer:.0}");
            self.rings[k].say(&self.name, &tag);
            if sets_in_order {
                println!("SUM {} {tag}-rebuild sets={} changed={} moved_over_2={} moved_over_4={} moved_over_8={}", self.name, self.rings[k].sets, self.changed[k], self.moved[0], self.moved[1], self.moved[2]);
            }
            for name in ["no-ring", "centre", "beyond", "any", "centre-fill1"] {
                if let Some(t) = self.drawn.get(&(k, name)) {
                    t.say(&self.name, &format!("{tag}-drawn-{name}"));
                }
            }
        }
    }
}

fn poses(path: &str) -> Vec<Pose> {
    std::fs::read_to_string(path)
        .expect("poses")
        .lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split_whitespace().filter_map(|w| w.parse().ok()).collect();
            (v.len() == 6).then(|| Pose { eye: [v[0], v[1], v[2]], yaw: v[3] as f32, pitch: v[4] as f32 })
        })
        .collect()
}

pub fn walk(scene: &str, list: &str) {
    let w = World::read(scene);
    let mut place = Place::new("walk");
    for (i, pose) in poses(list).iter().enumerate() {
        place.set(&w, pose, i % DRAW_WALK == 0);
        if i % 40 == 0 {
            eprintln!("walk {i}");
        }
    }
    place.say(true);
}

/// Standing places of a dump: `forest` splits them into `among-trees` (leaves overhead) and `forest-edge` (open above, trees within 16 blocks).
pub fn places(name: &str, scene: &str) {
    let w = World::read(scene);
    let kinds = &w.kinds;
    let region = &w.scene.region;
    let forest = name == "forest";
    let around = if forest { [-240.0, 65.0, 32.0] } else { w.scene.pose.eye };
    let model = |p: [i32; 3]| kinds.shapes.models.get(region.get(p) as usize);
    let full = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 16 && !m.leaves && m.fluid.is_none());
    let free = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 0 && m.fluid.is_none());
    let leaves = |p: [i32; 3]| model(p).is_some_and(|m| m.leaves);
    let spread_out = if forest { 24 } else { 6 };
    let [cx, cy, cz] = around.map(|v| v.floor() as i32);
    let (mut all, mut trees, mut edge) = (Vec::new(), Vec::new(), Vec::new());
    for x in cx - spread_out..=cx + spread_out {
        for z in cz - spread_out..=cz + spread_out {
            let Some(y) = (cy - 10..cy + 6).rev().find(|&y| full([x, y, z]) && free([x, y + 1, z]) && free([x, y + 2, z])) else { continue };
            let spot = [f64::from(x) + 0.5, f64::from(y) + 2.62, f64::from(z) + 0.5];
            all.push(spot);
            if !forest {
                continue;
            }
            if (y + 3..y + 16).any(|h| leaves([x, h, z])) {
                trees.push(spot);
            } else if (-16..=16).step_by(4).any(|dx| (-16..=16).step_by(4).any(|dz| (y + 3..y + 10).any(|h| leaves([x + dx, h, z + dz])))) {
                edge.push(spot);
            }
        }
    }
    let groups: Vec<(String, Vec<[f64; 3]>)> = if forest { vec![("forest-edge".into(), edge), ("among-trees".into(), trees)] } else { vec![(name.into(), all)] };
    for (group, spots) in groups {
        let mut place = Place::new(&group);
        const SPOTS: usize = 8;
        let n = SPOTS.min(spots.len());
        println!("note {group}: standing columns={} taken={n}", spots.len());
        for k in 0..n {
            let eye = spots[(k * spots.len() + spots.len() / 2) / n];
            for (turn, yaw) in [0.0, 90.0, 180.0, 270.0].into_iter().enumerate() {
                // each set chosen on its own
                place.chooser = Chooser::new(1.0, 100);
                place.set(&w, &Pose { eye, yaw, pitch: 5.0 }, (k * 4 + turn) % DRAW_PLACE == 0);
            }
        }
        place.say(false);
    }
}

// ---- colour ----

/// One face as the colour comparison draws it.
struct Shade {
    template: u32,
    exact_tint: Option<u32>,
    coarse_tint: Option<u32>,
    exact: f32,
    level: u8,
}

const SHADE: [f32; 8] = [0.6, 0.6, 0.8, 0.8, 0.5, 1.0, 1.0, 1.0];

fn fine_faces(place: &Scene, seen: &[Seen], zero: [i32; 3]) -> Vec<(Record, Shade)> {
    seen.iter()
        .flat_map(|s| {
            let light = faces::Paint::light(place, s.lit);
            let exact_tint = s.face.tint.map(|t| faces::Paint::tint(place, s.cell, t));
            let exact = brightness(light >> 4, light & 15, place.dark).max(brightness(0, s.face.glow, 0));
            merge(&place.region, std::slice::from_ref(s), zero, place.dark, place).into_iter().map(move |r| {
                let shade = if s.face.shade { SHADE[r.direction as usize] } else { 1.0 };
                (r, Shade { template: r.material.template, exact_tint, coarse_tint: r.material.tint, exact: exact * shade, level: r.light })
            })
        })
        .collect()
}

fn ring_faces(list: Vec<(Record, u8, Option<u32>)>, dark: u8) -> Vec<(Record, Shade)> {
    list.into_iter()
        .map(|(r, light, exact_tint)| {
            let exact = brightness(light >> 4, light & 15, dark) * SHADE[r.direction as usize];
            (r, Shade { template: r.material.template, exact_tint, coarse_tint: r.material.tint, exact, level: r.light })
        })
        .collect()
}

struct Looks<'a> {
    kinds: &'a Kinds,
    sprites: &'a [crate::scene::Sprite],
    palette: &'a Palette,
    texels: HashMap<(u32, Option<u32>), [Option<Rgb>; 256]>,
}

impl Looks<'_> {
    fn texels(&mut self, template: u32, tint: Option<u32>) -> &[Option<Rgb>; 256] {
        let (kinds, sprites) = (self.kinds, self.sprites);
        self.texels.entry((template, tint)).or_insert_with(|| compose(&kinds.shapes.templates[template as usize], sprites, tint))
    }
    /// The watch's colour: the palette's, in a level, as RGB565.
    fn actual(&mut self, s: &Shade, texel: u8) -> [f64; 3] {
        let c = self.texels(s.template, s.coarse_tint)[texel as usize].unwrap_or_default();
        let c = self.palette.colours[self.palette.index(c) as usize];
        let v = c.map(|v| (f32::from(v) * LEVELS[s.level as usize]) as u16);
        [f64::from(v[0] >> 3 << 3), f64::from(v[1] >> 2 << 2), f64::from(v[2] >> 3 << 3)]
    }
    /// The same face with its own tint and light, no palette.
    fn exact(&mut self, s: &Shade, texel: u8) -> [f64; 3] {
        let c = self.texels(s.template, s.exact_tint)[texel as usize].unwrap_or_default();
        c.map(|v| f64::from((f32::from(v) * s.exact).min(255.0)))
    }
}

fn drawn(looks: &mut Looks, faces: &[(Record, Shade)], pose: &Pose) -> Picture {
    let records: Vec<Record> = faces.iter().map(|f| f.0).collect();
    picture(looks.kinds, looks.sprites, &records, pose)
}

const CLASSES: [&str; 5] = ["water", "leaves", "grass", "stone", "other"];

/// The class of each template, by the states that use it.
fn classes(w: &World) -> HashMap<u32, usize> {
    let mut out = HashMap::new();
    for (state, model) in w.scene.states.iter().zip(&w.kinds.shapes.models) {
        let name = state.name.split('[').next().unwrap_or_default().trim_start_matches("minecraft:");
        let class = if name.ends_with("leaves") {
            1
        } else if name == "grass_block" {
            2
        } else if ["stone", "andesite", "diorite", "granite", "tuff", "deepslate", "cobblestone"].contains(&name) {
            3
        } else {
            4
        };
        for f in &model.faces {
            out.entry(f.template).or_insert(class);
            out.entry(f.filled).or_insert(class);
        }
    }
    let mut water = w.kinds.shapes.clone();
    out.insert(water.fluid_face(crate::shapes::Fluid::Water, 1, crate::shapes::CELL).template, 0);
    let _ = &mut water;
    out
}

#[derive(Clone, Copy, Default)]
struct Mean {
    pixels: usize,
    /// Game, watch, exact.
    sum: [[f64; 3]; 3],
}

impl Mean {
    fn add(&mut self, c: [[f64; 3]; 3]) {
        self.pixels += 1;
        for (s, c) in self.sum.iter_mut().zip(c) {
            for i in 0..3 {
                s[i] += c[i];
            }
        }
    }
}

/// `a` against `b`: the factor in all channels alike (light), and what is left in each (tint).
fn apart(a: [f64; 3], b: [f64; 3]) -> (f64, [f64; 3]) {
    let ratio: [f64; 3] = std::array::from_fn(|i| a[i].max(1.0) / b[i].max(1.0));
    let light = (ratio[0] * ratio[1] * ratio[2]).cbrt();
    (light, ratio.map(|r| r / light))
}

pub fn colour(dir: &str) {
    let dir = Path::new(dir);
    let list = std::fs::read_to_string(dir.join("pictures.tsv")).expect("pictures.tsv");
    let mut worlds: HashMap<&str, World> = HashMap::new();
    let bands = ["near18-24", "ring24-32", "ring32-48"];
    let mut means = [[Mean::default(); 3]; 6];
    let mut own_means = [[Mean::default(); 3]; 6];
    for name in list.split_whitespace() {
        let from = ["village", "plains", "swamp"].into_iter().find(|p| name.starts_with(p)).unwrap_or("walk");
        let w = worlds.entry(from).or_insert_with(|| World::read(dir.join(format!("{from}.scene")).to_str().expect("path")));
        let pose_scene = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(dir.join(format!("pic-{name}.pose"))).expect("pose"))).expect("pose dump");
        let pose = pose_scene.pose;
        let game = std::fs::read(dir.join(format!("pic-{name}.rgb"))).expect("picture");
        let big = part_of(&w.scene, pose.eye, OUTER[0] as i32 + 4);
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let kinds = &w.kinds;
        let mut tints: Vec<u32> = w.scene.tints.values().copied().collect();
        tints.sort_unstable();
        tints.dedup();
        let every = tints.len().div_ceil(8).max(1);
        let tints: Vec<u32> = tints.into_iter().step_by(every).collect();
        let palette = set::palette(&kinds.shapes, &w.scene.sprites, &tints);
        let mut looks = Looks { kinds, sprites: &w.scene.sprites, palette: &palette, texels: HashMap::new() };
        let open = kinds.seen(&place.region, &pose);
        let closed = faces::visible(&place.region, &kinds.shapes, &pose, true);
        let (records, cut) = within(&place.region, open.clone(), || closed.clone(), &pose, place.dark, &place, LIMIT);
        let seen = if cut.solid_leaves { closed } else { open };
        let seen: Vec<Seen> = seen.into_iter().filter(|s| s.distance <= cut.radius).collect();
        let near = fine_faces(&place, &seen, zero);
        let s = shape(OUTER[0], Rule::Centre, 4);
        let coarse = ring::coarse(kinds, &big, pose.eye, s);
        let ring = ring_faces(ring::each(&coarse, &ring::search(kinds, &coarse, &pose, s), &big, zero), big.dark);
        let truth = fine_faces(&big, &exposed_within(&big.region, &kinds.shapes, &pose, Reach { from: 0.0, to: OUTER[0], step: 2 }), zero);
        let class_of = classes(w);
        let pn = drawn(&mut looks, &near, &pose);
        let pr = drawn(&mut looks, &ring, &pose);
        let pt = drawn(&mut looks, &truth, &pose);
        let (dn, dr, dt) = (distances(&pn), distances(&pr), distances(&pt));
        let mut views = [game.clone(), game.clone(), game.clone()];
        let byte = |c: [f64; 3]| c.map(|v| v as u8);
        for i in 0..SIDE * SIDE {
            let g: [f64; 3] = std::array::from_fn(|c| f64::from(game[i * 3 + c]));
            let pick = |p: &Picture, list: &[(Record, Shade)], looks: &mut Looks| -> Option<([f64; 3], [f64; 3], usize)> {
                let (r, texel) = p.hit[i];
                let (_, s) = list.get(r as usize)?;
                Some((looks.actual(s, texel), looks.exact(s, texel), class_of.get(&s.template).copied().unwrap_or(4)))
            };
            // the view the watch shows: blocks where it has them, the game's picture behind
            let near_px = pick(&pn, &near, &mut looks);
            let ring_px = pick(&pr, &ring, &mut looks);
            if let Some((a, ..)) = near_px {
                views[1][i * 3..i * 3 + 3].copy_from_slice(&byte(a));
                views[2][i * 3..i * 3 + 3].copy_from_slice(&byte(a));
            }
            if let Some((a, ..)) = ring_px
                && dr[i] < dn[i]
            {
                views[2][i * 3..i * 3 + 3].copy_from_slice(&byte(a));
            }
            let Some((_, _, class)) = pick(&pt, &truth, &mut looks) else { continue };
            let t = dt[i];
            let (band, shown) = if (18.0..24.0).contains(&t) {
                (0, near_px.map(|p| (p, dn[i])))
            } else if (24.0..32.0).contains(&t) {
                (1, ring_px.map(|p| (p, dr[i])))
            } else if (32.0..46.0).contains(&t) {
                (2, ring_px.map(|p| (p, dr[i])))
            } else {
                continue;
            };
            let Some(((actual, exact, _), d)) = shown else { continue };
            // the same surface, not the one behind a gap
            if (d - t).abs() > 2.0 {
                continue;
            }
            means[class][band].add([g, actual, exact]);
            means[5][band].add([g, actual, exact]);
            if (d - t).abs() < 0.2 {
                own_means[class][band].add([g, actual, exact]);
            }
        }
        // game | watch today | watch with the ring
        let mut sheet = Vec::with_capacity(SIDE * SIDE * 9);
        for y in 0..SIDE {
            for v in &views {
                sheet.extend_from_slice(&v[y * SIDE * 3..(y + 1) * SIDE * 3]);
            }
        }
        std::fs::write(dir.join(format!("view-{name}.png")), crate::png::encode(&sheet, 3 * SIDE as u32, SIDE as u32)).expect("sheet");
        println!("note picture {name}: records={} eye={:?} pitch={}", records.len(), pose.eye.map(|v| (v * 10.0).round() / 10.0), pose.pitch);
    }
    let rgb = |v: [f64; 3]| format!("{:.0},{:.0},{:.0}", v[0], v[1], v[2]);
    let tint = |v: [f64; 3]| format!("{:.2},{:.2},{:.2}", v[0], v[1], v[2]);
    for (class, per) in CLASSES.into_iter().chain(["all"]).zip(means) {
        for (band, m) in bands.into_iter().zip(per) {
            if m.pixels == 0 {
                continue;
            }
            let [g, a, e] = m.sum.map(|s| s.map(|v| v / m.pixels as f64));
            let (light, t) = apart(g, a);
            let (ql, qt) = apart(e, a);
            let (rl, rt) = apart(g, e);
            println!(
                "SUM colour {class}@{band} pixels={} game={} watch={} exact={} game/watch_light={light:.3} game/watch_tint={} exact/watch_light={ql:.3} exact/watch_tint={} game/exact_light={rl:.3} game/exact_tint={}",
                m.pixels, rgb(g), rgb(a), rgb(e), tint(t), tint(qt), tint(rt)
            );
        }
    }
    let _ = own_means;
}

// ---- recordings ----

const TEXT: u8 = 2;

fn records_of(path: &str) -> Vec<(u32, u8, Vec<u8>)> {
    let data = std::fs::read(path).expect("recording");
    assert_eq!(&data[..4], b"VXR1");
    let (mut at, mut out) = (4, Vec::new());
    while at + 9 <= data.len() {
        let ms = u32::from_le_bytes(data[at..at + 4].try_into().expect("ms"));
        let kind = data[at + 4];
        let n = u32::from_le_bytes(data[at + 5..at + 9].try_into().expect("length")) as usize;
        out.push((ms, kind, data[at + 9..at + 9 + n].to_vec()));
        at += 9 + n;
    }
    out
}

fn write_rec(path: &str, list: &[(u32, u8, Vec<u8>)]) {
    let mut out = b"VXR1".to_vec();
    for (ms, kind, body) in list {
        out.extend_from_slice(&ms.to_le_bytes());
        out.push(*kind);
        out.extend_from_slice(&(body.len() as u32).to_le_bytes());
        out.extend_from_slice(body);
    }
    std::fs::write(path, out).expect("write");
}

fn eye_of(body: &[u8], at: usize) -> [f64; 3] {
    let one = |i: usize| f64::from(i32::from_le_bytes(body[at + i..at + i + 4].try_into().expect("block"))) + f64::from(u16::from_le_bytes(body[at + i + 4..at + i + 6].try_into().expect("fraction"))) / 65536.0;
    [one(0), one(12), one(6)]
}

/// `REC WALK.scene OUT`: the recording with a ring 24-48 in each face set, the ring cut first, farthest first, so that a set stays within 1,500.
pub fn rec(input: &str, scene: &str, out: &str) {
    const TO_WATCH: u8 = 0;
    let w = World::read(scene);
    let kinds = &w.kinds;
    let list = records_of(input);
    let mut made = Vec::new();
    let (mut eye, mut look) = (None, None);
    let mut palette: Vec<Rgb> = Vec::new();
    // what the recording's mod believes each slot holds, and what the watch has been given
    let mut intended: HashMap<u8, [u8; 256]> = HashMap::new();
    let mut actual: HashMap<u8, [u8; 256]> = HashMap::new();
    let mut used: HashMap<u8, usize> = HashMap::new();
    let mut header = Vec::new();
    let (mut sets, mut added, mut cut, mut resent, mut without_slot) = (0, Vec::new(), 0, 0, 0);
    for (ms, kind, body) in list {
        if kind == TO_WATCH && body[32] == wire::WORLD {
            palette = (0..256)
                .map(|i| {
                    let c = u16::from_le_bytes([body[37 + 2 * i], body[38 + 2 * i]]);
                    [((c >> 11) << 3) as u8, ((c >> 5 & 63) << 2) as u8, ((c & 31) << 3) as u8]
                })
                .collect();
            (intended, actual) = Default::default();
        }
        if kind == TO_WATCH && body[32] == wire::TEXTURES {
            header = body[..32].to_vec();
            for t in body[33..].chunks_exact(wire::TEXTURE) {
                let texels: [u8; 256] = t[1..].try_into().expect("texels");
                intended.insert(t[0], texels);
                actual.insert(t[0], texels);
            }
        }
        if kind == TO_WATCH && body[32] == wire::POSE {
            eye = Some(eye_of(&body, 41));
        }
        if kind == 1 && body[32] == wire::INPUT {
            let at = |i: usize| f32::from(i16::from_le_bytes([body[i], body[i + 1]])) / 64.0;
            look = Some(((at(43) - 90.0 + 180.0).rem_euclid(360.0) - 180.0, -at(45)));
        }
        let (Some(eye), Some((yaw, pitch))) = (eye, look) else {
            made.push((ms, kind, body));
            continue;
        };
        if !(kind == TO_WATCH && body[32] == wire::FACES && eye[1] <= 80.0) {
            made.push((ms, kind, body));
            continue;
        }
        let pose = Pose { eye, yaw, pitch };
        let zero: [i32; 3] = {
            let at = |i: usize| i32::from_le_bytes(body[37 + 4 * i..41 + 4 * i].try_into().expect("origin"));
            [at(0), at(2), at(1)]
        };
        let count = usize::from(u16::from_le_bytes([body[49], body[50]]));
        let near: Vec<&[u8]> = body[51..51 + count * 12].chunks_exact(12).collect();
        let big = part_of(&w.scene, pose.eye, OUTER[0] as i32 + 4);
        let s = shape(OUTER[0], Rule::Centre, 4);
        let coarse = ring::coarse(kinds, &big, pose.eye, s);
        let mut ring = ring::records(&coarse, &ring::search(kinds, &coarse, &pose, s), &big, zero);
        let from: [f32; 3] = std::array::from_fn(|i| (pose.eye[[0, 2, 1][i]] - f64::from(zero[[0, 2, 1][i]])) as f32 * 16.0);
        ring.sort_by_cached_key(|r| (0..3).map(|i| ((r.at[i] as f32 - from[i]) / 16.0).powi(2)).sum::<f32>() as i32);
        let room = LIMIT.saturating_sub(count);
        cut += ring.len().saturating_sub(room);
        ring.truncate(room);
        sets += 1;
        let mut wanted: HashSet<u8> = near.iter().map(|r| r[9]).collect();
        let mut send: Vec<(u8, [u8; 256])> = Vec::new();
        for &slot in &wanted {
            if let Some(&t) = intended.get(&slot)
                && actual.get(&slot) != Some(&t)
            {
                send.push((slot, t));
                actual.insert(slot, t);
                resent += 1;
            }
            used.insert(slot, sets);
        }
        let mut body_ring = Vec::new();
        let mut texels: HashMap<Material, [u8; 256]> = HashMap::new();
        for r in &ring {
            let t = *texels.entry(r.material).or_insert_with(|| {
                compose(&kinds.shapes.templates[r.material.template as usize], &w.scene.sprites, r.material.tint).map(|c| {
                    c.map_or(HOLE, |c| (1..256).min_by_key(|&i| (0..3).map(|k| (i32::from(palette[i][k]) - i32::from(c[k])).pow(2)).sum::<i32>()).expect("colour") as u8)
                })
            });
            let slot = actual.iter().filter(|(_, held)| **held == t).map(|(s, _)| *s).min().or_else(|| {
                let free = (0..=255u8).filter(|s| !wanted.contains(s) && used.get(s).is_none_or(|&n| n + 1 < sets)).min_by_key(|s| (intended.contains_key(s), used.get(s).copied().unwrap_or(0)))?;
                send.push((free, t));
                actual.insert(free, t);
                Some(free)
            });
            let Some(slot) = slot else {
                without_slot += 1;
                continue;
            };
            wanted.insert(slot);
            used.insert(slot, sets);
            body_ring.extend_from_slice(&r.bytes(slot));
        }
        for chunk in send.chunks(31) {
            let mut m = header.clone();
            m.push(wire::TEXTURES);
            for (slot, t) in chunk {
                m.push(*slot);
                m.extend_from_slice(t);
            }
            let length = (m.len() - 32) as u32;
            m[24..28].copy_from_slice(&length.to_le_bytes());
            made.push((ms, TO_WATCH, m));
        }
        let total = count + body_ring.len() / 12;
        added.push((total - count) as f64);
        let mut m = body[..49].to_vec();
        m.extend_from_slice(&(total as u16).to_le_bytes());
        m.extend_from_slice(&body[51..51 + count * 12]);
        m.extend_from_slice(&body_ring);
        let length = (m.len() - 32) as u32;
        m[24..28].copy_from_slice(&length.to_le_bytes());
        made.push((ms, kind, m));
    }
    write_rec(out, &made);
    added.sort_by(f64::total_cmp);
    let at = |q: f64| added.get(((added.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(0.0);
    println!("REC {out} sets={sets} ring_records_added={}/{}/{} (median/p5/least) ring_records_cut={cut} slots_restored={resent} records_without_slot={without_slot}", at(0.5), at(0.05), at(0.0));
}

/// `GLASS.scene OUT`: a short walk and turn at the river of W2h, water and stained glass marked (bit 0 of a record's `reserved`) and what lies behind sent.
pub fn river(scene: &str, out: &str) {
    const TO_WATCH: u8 = 0;
    let w = World::read(scene);
    let kinds = &w.kinds;
    let from = [-235.5, 64.62, 32.5];
    let to = [-239.5, 63.62, 29.5];
    // walk down to the water, then turn once round in it
    let mut path: Vec<Pose> = (0..8)
        .map(|i| {
            let t = f64::from(i) / 7.0;
            Pose { eye: std::array::from_fn(|k| from[k] + (to[k] - from[k]) * t), yaw: 70.0 - t as f32 * 9.0, pitch: 20.0 }
        })
        .collect();
    path.extend((1..=16).map(|i| Pose { eye: to, yaw: ((61.0 + 22.5 * i as f32) + 180.0).rem_euclid(360.0) - 180.0, pitch: 20.0 }));
    let mut tints: Vec<u32> = w.scene.tints.values().copied().collect();
    tints.sort_unstable();
    tints.dedup();
    let every = tints.len().div_ceil(8).max(1);
    let palette = set::palette(&kinds.shapes, &w.scene.sprites, &tints.into_iter().step_by(every).collect::<Vec<_>>());
    let mut made = vec![(0, TEXT, br#"{"type":"game","on":true}"#.to_vec()), (0, TO_WATCH, wire::world(1, &palette))];
    let mut slots = crate::textures::Slots::default();
    let mut chooser = Chooser::new(1.0, 100);
    let (mut counts, mut marked) = (Vec::new(), Vec::new());
    let mut tick = 0;
    for (n, pose) in path.iter().enumerate() {
        let ms = 100 + 500 * n as u32;
        let place = part(&w.scene, pose.eye);
        let zero = origin(pose);
        let mut found: HashMap<u32, (Region, Vec<Seen>)> = HashMap::new();
        let before = chooser.clone();
        let mut make = |r: f32| -> usize {
            let m = found.entry(r.to_bits()).or_insert_with(|| {
                let region = kinds.leaves(&place.region, pose.eye, |p, d| before.holed(r, p, d));
                let seen = kinds.seen_through(&region, pose);
                (region, seen)
            });
            merge(&m.0, &m.1, zero, place.dark, &place).len()
        };
        let step = chooser.choose(|i| make(STEPS[i]));
        make(STEPS[step]);
        make(0.0);
        let closed = &found[&0f32.to_bits()];
        let (records, _) = within(&found[&STEPS[step].to_bits()].0, found[&STEPS[step].to_bits()].1.clone(), || closed.1.clone(), pose, place.dark, &place, LIMIT);
        chooser.made(kinds, &place.region, pose.eye, step);
        let assigned = slots.assign(records.iter().map(|r| r.material), |m: Material| {
            compose(&kinds.shapes.templates[m.template as usize], &w.scene.sprites, m.tint).map(|t| t.map_or(HOLE, |c| palette.index(c)))
        });
        for i in 0..5u32 {
            let pose_message = wire::Pose { tick, eye: pose.eye, look: (i == 0).then_some([pose.yaw, pose.pitch]), in_water: pose.eye[1] < 64.0, ..Default::default() };
            made.push((ms - 100 + 100 * i, TO_WATCH, wire::pose(&pose_message)));
            tick += 2;
        }
        for chunk in assigned.new.chunks(31) {
            made.push((ms, TO_WATCH, wire::textures(chunk)));
        }
        let mut message = wire::faces(n as u32 + 1, zero, records.iter().map(|r| (*r, assigned.slots[&r.material])));
        let mut water = 0;
        for (r, bytes) in records.iter().zip(message[51..].chunks_exact_mut(12)) {
            bytes[11] = u8::from(kinds.blend.contains(&r.material.template));
            water += usize::from(bytes[11]);
        }
        counts.push(records.len());
        marked.push(water);
        made.push((ms, TO_WATCH, message));
    }
    made.sort_by_key(|r| r.0);
    write_rec(out, &made);
    println!("REC {out} sets={} records={counts:?} blend_marked={marked:?}", path.len());
}
