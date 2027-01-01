//! W2h candidates, measured on the host only: nothing here is in the mod. The finder is not changed; a candidate is the region with some states
//! swapped for made-up ones, searched by `faces::visible` as it stands.
//!  - leaves by distance: a leaf beyond the radius becomes a solid-leaf state, so a near holed leaf does not cover it and keeps its face.
//!  - water and stained glass seen through: a search of the region without water (all that lies behind), plus the water faces of the usual search.
//!    A water face seen only through another water surface is missed (water against water has none; only against blocks that do not cover).
use crate::draw::{Flat, draw, holes};
use crate::faces::{self, Cut, LIMIT, Paint, RADIUS, Record, Seen, TURN};
use crate::scene::{Pose, Region, Scene, UNKNOWN};
use crate::shapes::{CELL, Fluid, Shapes};
use crate::textures::{HOLE, compose};
use std::collections::{HashMap, HashSet};

/// Radii within which leaves keep their holes, blocks; the first = all solid, the last = all holed.
pub const STEPS: [f32; 8] = [0.0, 4.0, 6.0, 8.0, 12.0, 16.0, 20.0, RADIUS];
/// Records a larger radius must leave free before it is taken.
pub const SPARE: usize = 100;

/// A world's shapes with the made-up states after the real ones.
pub struct Kinds {
    pub shapes: Shapes,
    solid: HashMap<u16, u16>,
    dry: HashMap<u16, u16>,
    glass: HashMap<u16, u16>,
    water: u32,
    /// W2i: a state's full cube in the ring (leaves solid), and water's; absent = air there.
    pub cube: HashMap<u16, u16>,
    pub cube_water: u16,
    /// Templates a record of which would carry the blend mark.
    pub blend: HashSet<u32>,
}

impl Kinds {
    /// `names`: the states' names, in the order of `shapes.models`.
    pub fn new(mut shapes: Shapes, names: &[&str]) -> Self {
        let water = shapes.fluid_face(Fluid::Water, 1, CELL).template;
        let (mut solid, mut dry, mut glass, mut blend) = (HashMap::new(), HashMap::new(), HashMap::new(), HashSet::from([water]));
        for (state, name) in names.iter().enumerate() {
            let model = shapes.models[state].clone();
            let mut add = |map: &mut HashMap<u16, u16>, model| {
                map.insert(state as u16, shapes.models.len() as u16);
                shapes.models.push(model);
            };
            if model.leaves {
                let mut m = model.clone();
                m.faces.iter_mut().for_each(|f| (f.template, f.holes) = (f.filled, false));
                (m.covers, m.solid) = ([true; 6], CELL);
                add(&mut solid, m);
            }
            if matches!(model.fluid, Some((Fluid::Water, _))) {
                let mut m = model.clone();
                m.fluid = None;
                add(&mut dry, m);
            }
            let block = name.split('[').next().unwrap_or_default();
            if block.ends_with("stained_glass") || block.ends_with("stained_glass_pane") {
                let mut m = model.clone();
                (m.covers, m.solid) = ([false; 6], 0);
                m.merges = (0..6).all(|s| m.faces.iter().any(|f| f.side == s && f.flush && f.rect == [0, 0, CELL, CELL]));
                blend.extend(m.faces.iter().map(|f| f.template));
                add(&mut glass, m);
            }
        }
        let mut cube = HashMap::new();
        for state in 0..names.len() as u16 {
            let full = solid.get(&state).copied().unwrap_or(state);
            let m = &shapes.models[full as usize];
            if m.covers == [true; 6] && m.solid == CELL && m.fluid.is_none() && !m.plant {
                cube.insert(state, full);
            }
        }
        let faces = (0..6).map(|side| shapes.fluid_face(Fluid::Water, side, CELL)).collect();
        shapes.models.push(crate::shapes::Model { faces, covers: [true; 6], solid: CELL, merges: true, ..Default::default() });
        let cube_water = shapes.models.len() as u16 - 1;
        Self { shapes, solid, dry, glass, water, cube, cube_water, blend }
    }

    pub fn is_leaf(&self, state: u16) -> bool {
        self.shapes.models.get(state as usize).is_some_and(|m| m.leaves)
    }
    pub fn is_water(&self, state: u16) -> bool {
        self.shapes.models.get(state as usize).is_some_and(|m| matches!(m.fluid, Some((Fluid::Water, _))))
    }

    fn swap(region: &Region, map: &HashMap<u16, u16>) -> Region {
        let cells = region.cells.iter().map(|c| map.get(c).copied().unwrap_or(*c)).collect();
        Region { cells, ..region.clone() }
    }

    /// The region with every leaf solid that `holed` does not keep; `holed` gets the block and its centre's distance from the eye.
    pub fn leaves(&self, region: &Region, eye: [f64; 3], holed: impl Fn([i32; 3], f32) -> bool) -> Region {
        let mut out = region.clone();
        for (i, cell) in out.cells.iter_mut().enumerate() {
            let Some(&solid) = self.solid.get(cell) else { continue };
            let p = region.position(i);
            if !holed(p, distance(p, eye)) {
                *cell = solid;
            }
        }
        out
    }

    /// The faces seen in `region`, as today.
    pub fn seen(&self, region: &Region, pose: &Pose) -> Vec<Seen> {
        faces::visible(region, &self.shapes, pose, false)
    }

    /// The region without water and with stained glass out of the way: what lies behind them.
    pub fn dry(&self, region: &Region) -> Region {
        Self::swap(&Self::swap(region, &self.glass), &self.dry)
    }

    /// The faces behind water and stained glass. One search, what a real version would spend; the water faces come from `seen_through`.
    pub fn behind(&self, region: &Region, pose: &Pose) -> Vec<Seen> {
        self.seen(&self.dry(region), pose)
    }

    /// `behind` with the water faces of the usual search: the faces of a set that sends water and stained glass to see through.
    pub fn seen_through(&self, region: &Region, pose: &Pose) -> Vec<Seen> {
        let mut out = self.behind(region, pose);
        let wet = Self::swap(region, &self.glass);
        out.extend(self.seen(&wet, pose).into_iter().filter(|s| s.face.template == self.water));
        out
    }

    /// Records a watch would draw half mixed.
    pub fn blended(&self, records: &[Record]) -> usize {
        records.iter().filter(|r| self.blend.contains(&r.material.template)).count()
    }
}

/// From the eye to a block's centre, as the finder counts.
pub fn distance(p: [i32; 3], eye: [f64; 3]) -> f32 {
    (0..3).map(|i| (f64::from(p[i]) + 0.5 - eye[i]).powi(2)).sum::<f64>().sqrt() as f32
}

/// Chooses the radius of a run of sets: the largest of `STEPS` that fits, kept while it fits.
#[derive(Clone, Debug)]
pub struct Chooser {
    /// Blocks past the radius a leaf keeps its holes once it had them.
    pub margin: f32,
    pub spare: usize,
    pub limit: usize,
    at: Option<usize>,
    holed: HashSet<[i32; 3]>,
}

impl Chooser {
    pub fn new(margin: f32, spare: usize) -> Self {
        Self { margin, spare, limit: LIMIT, at: None, holed: HashSet::new() }
    }

    /// Whether a leaf at `p` keeps its holes under radius `r`.
    pub fn holed(&self, r: f32, p: [i32; 3], distance: f32) -> bool {
        r > 0.0 && (distance <= r || distance <= r + self.margin && self.holed.contains(&p))
    }

    /// The step to take. `records(i)` = the records under `STEPS[i]`, asked once each. The first set and `spare` 0 with no past look from the
    /// largest down; after it the step before is kept while it fits, else stepped down, and stepped up only with `spare` records left.
    pub fn choose(&mut self, mut records: impl FnMut(usize) -> usize) -> usize {
        let top = STEPS.len() - 1;
        let mut i = self.at.unwrap_or(top);
        if records(i) > self.limit {
            while i > 0 {
                i -= 1;
                if records(i) <= self.limit {
                    break;
                }
            }
        } else if self.at.is_some() {
            while i < top && records(i + 1) + self.spare <= self.limit {
                i += 1;
            }
        }
        self.at = Some(i);
        i
    }

    /// Remembers which leaves had holes in the set just made.
    pub fn made(&mut self, kinds: &Kinds, region: &Region, eye: [f64; 3], step: usize) {
        let r = STEPS[step];
        let now = (0..region.cells.len())
            .filter(|&i| kinds.is_leaf(region.cells[i]))
            .map(|i| region.position(i))
            .filter(|&p| self.holed(r, p, distance(p, eye)))
            .collect();
        self.holed = now;
    }
}

/// The leaves with a face in the set: where, and whether with holes.
pub fn leaf_states(kinds: &Kinds, region: &Region, seen: &[Seen]) -> HashMap<[i32; 3], bool> {
    seen.iter()
        .filter(|s| kinds.is_leaf(region.cells[s.cell as usize]))
        .map(|s| (region.position(s.cell as usize), s.face.holes))
        .collect()
}

/// Leaves in both sets that changed between holed and solid.
pub fn flips(before: &HashMap<[i32; 3], bool>, now: &HashMap<[i32; 3], bool>) -> usize {
    now.iter().filter(|(p, holed)| before.get(*p).is_some_and(|b| b != *holed)).count()
}

/// The set within the limit from the faces seen under a radius and those seen with all leaves solid.
pub fn cut(region: &Region, seen: Vec<Seen>, solid: impl FnOnce() -> Vec<Seen>, pose: &Pose, dark: u8, paint: &impl Paint) -> (Vec<Record>, Cut) {
    faces::within(region, seen, solid, pose, dark, paint, LIMIT)
}

/// A part of a dump as a region of its own around `eye`, with its light and colours.
pub fn part(scene: &Scene, eye: [f64; 3]) -> Scene {
    part_of(scene, eye, faces::REACH)
}

pub fn part_of(scene: &Scene, eye: [f64; 3], reach: i32) -> Scene {
    let mut region = Region::around(eye.map(|v| v.floor() as i32), reach);
    let (mut light, mut tints) = (vec![0; region.cells.len()], HashMap::new());
    let mut by_cell: HashMap<u32, Vec<(i32, u32)>> = HashMap::new();
    for (&(cell, index), &rgb) in &scene.tints {
        by_cell.entry(cell).or_default().push((index, rgb));
    }
    for i in 0..region.cells.len() {
        let Some(from) = scene.region.index(region.position(i)) else { continue };
        region.cells[i] = scene.region.cells[from];
        light[i] = scene.light[from];
        tints.extend(by_cell.get(&(from as u32)).into_iter().flatten().map(|&(index, rgb)| ((i as u32, index), rgb)));
    }
    Scene { region, light, tints, states: Vec::new(), sprites: Vec::new(), ..*scene }
}

/// The faces that exist (no neighbour hides them) and are not in `seen`: what a merged rectangle may run over at its own light.
pub fn unseen(kinds: &Kinds, region: &Region, pose: &Pose, seen: &[Seen]) -> Vec<Seen> {
    let key = |s: &Seen| (s.cell, s.face.side, s.face.rect, s.face.depth);
    let had: HashSet<_> = seen.iter().map(key).collect();
    faces::exposed(region, &kinds.shapes, pose, false).into_iter().filter(|s| !had.contains(&key(s))).collect()
}

/// The faces on a block's own side that the neighbour covers with an opaque one: inside the ground, so a rectangle may run over them whatever
/// their light. Faces hidden against a block of the same kind (glass) are not these: glass shows what is behind.
pub fn covered(kinds: &Kinds, region: &Region, pose: &Pose) -> Vec<Seen> {
    let mut out = Vec::new();
    for (i, &state) in region.cells.iter().enumerate() {
        let Some(model) = kinds.shapes.models.get(state as usize) else { continue };
        let p = region.position(i);
        let distance = distance(p, pose.eye);
        if distance > RADIUS {
            continue;
        }
        for face in model.faces.iter().filter(|f| f.flush) {
            let n = crate::shapes::normal(face.side);
            let next = region.get(std::array::from_fn(|k| p[k] + n[k]));
            if kinds.shapes.models.get(next as usize).is_some_and(|m| m.covers[crate::shapes::opposite(face.side) as usize]) {
                out.push(Seen { cell: i as u32, lit: i as u32, face: *face, plant: model.plant, distance });
            }
        }
    }
    out
}

/// Pictures of `a` and `b` against `truth`, each texture in each light a colour of its own, from the set's eye and 8 poses up to a step and a turn
/// away: pixels where `b` differs from `a`; of those the ones that differ from `truth` too; and, for scale, where `a` differs from `truth`.
pub fn differ(kinds: &Kinds, sprites: &[crate::scene::Sprite], region: &Region, [a, b, truth]: [&[Record]; 3], pose: &Pose) -> [usize; 3] {
    let mut ids = HashMap::new();
    let mut textures = vec![[HOLE; 256]];
    let mut flats = |records: &[Record]| -> Vec<Flat> {
        records
            .iter()
            .map(|r| {
                let id = *ids.entry(r.material).or_insert_with(|| {
                    let n = textures.len();
                    let t = compose(&kinds.shapes.templates[r.material.template as usize], sprites, None);
                    textures.push(t.map(|c| if c.is_some() { (n % 255) as u8 + 1 } else { HOLE }));
                    n
                });
                Flat::read(&r.bytes(0)).with_texture(id)
            })
            .collect()
    };
    let sets = [flats(a), flats(b), flats(truth)];
    let levels: [[u16; 256]; 8] = std::array::from_fn(|l| std::array::from_fn(|i| (l << 8 | i) as u16));
    let eyes = faces::reachable(region, &kinds.shapes, pose);
    let turns = [[0.0, 0.0], [TURN, 0.0], [-TURN, 0.0], [0.0, TURN], [0.0, -TURN], [TURN, TURN], [-TURN, TURN], [TURN, -TURN], [-TURN, -TURN]];
    let poses: Vec<Pose> = (0..turns.len())
        .map(|i| {
            let [yaw, pitch] = turns[i];
            Pose { eye: eyes[i * (eyes.len() - 1) / turns.len()], yaw: pose.yaw + yaw, pitch: (pose.pitch + pitch).clamp(-90.0, 90.0) }
        })
        .collect();
    let mut total = [0; 3];
    for p in &poses {
        let [a, b, t] = sets.each_ref().map(|s| draw(s, &textures, &levels, faces::origin(pose), p));
        let same = |x: &crate::draw::Picture, y: &crate::draw::Picture, i: usize| x.rgb[i * 3..i * 3 + 3] == y.rgb[i * 3..i * 3 + 3] && (x.depth[i] - y.depth[i]).abs() < 0.5 || x.depth[i] == y.depth[i] && x.rgb[i * 3..i * 3 + 3] == y.rgb[i * 3..i * 3 + 3];
        for i in 0..a.depth.len() {
            let changed = !same(&a, &b, i);
            total[0] += usize::from(changed);
            total[1] += usize::from(changed && !same(&b, &t, i));
            total[2] += usize::from(!same(&a, &t, i));
            if changed && !same(&b, &t, i) {
                let kind = if b.depth[i] + 0.5 < t.depth[i] { 0 } else if b.depth[i] > t.depth[i] + 0.5 { 1 } else { 2 };
                DEPTHS[kind].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            }
        }
    }
    total
}

/// Of the wrong pixels of `differ` nearer than all faces, farther, at their depth with another texture or light.
pub static DEPTHS: [std::sync::atomic::AtomicUsize; 3] = [const { std::sync::atomic::AtomicUsize::new(0) }; 3];

/// Cells of the region that the dump did not know.
pub fn unknown(region: &Region) -> usize {
    region.cells.iter().filter(|&&c| c == UNKNOWN).count()
}

/// Pixels of 57,600 missing in `set` against `truth`: from the set's own eye, and the worst of poses up to a step and a turn away.
pub fn missing(kinds: &Kinds, sprites: &[crate::scene::Sprite], region: &Region, set: &[Record], truth: &[Record], pose: &Pose) -> [usize; 2] {
    const POSES: usize = 24;
    let loose = |records: &[Record]| {
        let mut ids = HashMap::new();
        let mut textures = Vec::new();
        let flats: Vec<Flat> = records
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
    };
    let (set, truth) = (loose(set), loose(truth));
    let origin = faces::origin(pose);
    let levels = [[0xffff; 256]; 8];
    let eyes = faces::reachable(region, &kinds.shapes, pose);
    let turns = [[0.0, 0.0], [TURN, 0.0], [-TURN, 0.0], [0.0, TURN], [0.0, -TURN], [TURN, TURN], [-TURN, TURN], [TURN, -TURN], [-TURN, -TURN]];
    let gone = |p: &Pose| holes(&draw(&set.0, &set.1, &levels, origin, p), &draw(&truth.0, &truth.1, &levels, origin, p));
    let margin: Vec<Pose> = (1..=POSES)
        .map(|i| {
            let [yaw, pitch] = turns[i % turns.len()];
            Pose { eye: eyes[i * (eyes.len() - 1) / POSES], yaw: pose.yaw + yaw, pitch: (pose.pitch + pitch).clamp(-90.0, 90.0) }
        })
        .collect();
    let worst = std::thread::scope(|s| {
        let parts: Vec<_> = margin.chunks(POSES.div_ceil(4)).map(|part| s.spawn(|| part.iter().map(gone).max().unwrap_or(0))).collect();
        parts.into_iter().map(|p| p.join().expect("poses")).max().unwrap_or(0)
    });
    [gone(pose), worst]
}
