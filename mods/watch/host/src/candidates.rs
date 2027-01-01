//! The host's tools over dumps of the world, none of it in the mod: the measures of the leaf rule (`faces::Leaves`), and the candidate of W2i.
//!  - water and stained glass seen through: a search of the region without water (all that lies behind), plus the water faces of the usual search.
//!    A water face seen only through another water surface is missed (water against water has none; only against blocks that do not cover).
use crate::draw::{Flat, draw, holes};
use crate::faces::{self, Holed, Record, Seen, TURN};
use crate::scene::{Pose, Region, Scene, UNKNOWN};
use crate::shapes::{CELL, Fluid, Shapes};
use crate::textures::{HOLE, compose};
use std::collections::{HashMap, HashSet};

/// A world's shapes with the made-up states after the real ones.
pub struct Kinds {
    pub shapes: Shapes,
    dry: HashMap<u16, u16>,
    glass: HashMap<u16, u16>,
    water: u32,
    /// W2i: states that fill a ring cell as a full cube (leaves solid there), and water's cube; other states are air in the ring.
    pub cube: HashSet<u16>,
    pub cube_water: u16,
    /// Templates a record of which would carry the blend mark.
    pub blend: HashSet<u32>,
}

impl Kinds {
    /// `names`: the states' names, in the order of `shapes.models`.
    pub fn new(mut shapes: Shapes, names: &[&str]) -> Self {
        let water = shapes.fluid_face(Fluid::Water, 1, CELL).template;
        let (mut dry, mut glass, mut blend) = (HashMap::new(), HashMap::new(), HashSet::from([water]));
        for (state, name) in names.iter().enumerate() {
            let model = shapes.models[state].clone();
            let mut add = |map: &mut HashMap<u16, u16>, model| {
                map.insert(state as u16, shapes.models.len() as u16);
                shapes.models.push(model);
            };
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
        let cube = (0..names.len() as u16)
            .filter(|&state| {
                let m = &shapes.models[state as usize];
                (m.leaves || m.covers == [true; 6] && m.solid == CELL) && m.fluid.is_none() && !m.plant
            })
            .collect();
        let faces = (0..6).map(|side| shapes.fluid_face(Fluid::Water, side, CELL)).collect();
        shapes.models.push(crate::shapes::Model { faces, covers: [true; 6], solid: CELL, merges: true, ..Default::default() });
        let cube_water = shapes.models.len() as u16 - 1;
        Self { shapes, dry, glass, water, cube, cube_water, blend }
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

    /// The faces seen in `region`, as the mod finds them.
    pub fn seen(&self, region: &Region, pose: &Pose, holed: &Holed) -> Vec<Seen> {
        faces::visible(region, &self.shapes, pose, holed)
    }

    /// The region without water and with stained glass out of the way: what lies behind them.
    pub fn dry(&self, region: &Region) -> Region {
        Self::swap(&Self::swap(region, &self.glass), &self.dry)
    }

    /// The faces behind water and stained glass. One search, what a real version would spend; the water faces come from `seen_through`.
    pub fn behind(&self, region: &Region, pose: &Pose, holed: &Holed) -> Vec<Seen> {
        self.seen(&self.dry(region), pose, holed)
    }

    /// `behind` with the water faces of the usual search: the faces of a set that sends water and stained glass to see through.
    pub fn seen_through(&self, region: &Region, pose: &Pose, holed: &Holed) -> Vec<Seen> {
        let mut out = self.behind(region, pose, holed);
        let wet = Self::swap(region, &self.glass);
        out.extend(self.seen(&wet, pose, holed).into_iter().filter(|s| s.face.template == self.water));
        out
    }

    /// Records a watch would draw half mixed.
    pub fn blended(&self, records: &[Record]) -> usize {
        records.iter().filter(|r| self.blend.contains(&r.material.template)).count()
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
