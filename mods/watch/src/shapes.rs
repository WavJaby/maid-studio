//! Block models as faces on the 1/16 grid of the watch's record: which faces a state has, which neighbours they hide, how much of the
//! cell blocks a look. Everything that depends on the state alone, worked out once per state.
use crate::scene::{Quad, Sprite, State, WATER_TINT};
use crate::textures::{Rgb, compose};
use std::collections::HashMap;

/// 1/16 block, the unit of the record.
pub const CELL: i32 = 16;
/// Sides as the game counts them: down, up, north, south, west, east; then the two upright diagonals (z rising, z falling along x).
pub const RISING: u8 = 6;
pub const FALLING: u8 = 7;
/// A source block's surface: 8/9 of a block.
const SOURCE: i32 = 14;

pub fn axis(side: u8) -> usize {
    [1, 1, 2, 2, 0, 0, 2, 2][side as usize]
}
/// Which axes a face's rectangle counts along, the order of U and V on the wire (x, z, y).
pub fn plane_axes(side: u8) -> [usize; 2] {
    [[0, 2], [0, 2], [0, 1], [0, 1], [2, 1], [2, 1], [0, 1], [0, 1]][side as usize]
}
pub fn normal(side: u8) -> [i32; 3] {
    [[0, -1, 0], [0, 1, 0], [0, 0, -1], [0, 0, 1], [-1, 0, 0], [1, 0, 0], [0; 3], [0; 3]][side as usize]
}
pub fn opposite(side: u8) -> u8 {
    side ^ 1
}

/// How one sprite lies on the block grid: the texel whose centre is (a, b) blocks along the face's axes shows
/// `uv[0..2] + a * uv[2..4] + b * uv[4..6]` of it, in 1/4096.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Layer {
    pub sprite: u32,
    pub uv: [i32; 6],
    pub tinted: bool,
}
pub const UV: f32 = 4096.0;

/// Sprites laid over each other (a grass block's side: dirt, then the tinted grass), first below.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Template {
    pub layers: Vec<Layer>,
    /// Holes painted over: leaves drawn solid.
    pub filled: bool,
    /// One colour all over, in place of layers.
    pub flat: Option<Rgb>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Face {
    pub side: u8,
    /// `[a0, b0, a1, b1]` along `plane_axes`, 1/16 block from the block's corner.
    pub rect: [i32; 4],
    /// Along `axis`; for a diagonal the z at the low x end.
    pub depth: i32,
    /// Lies on the block's own side `side`: the neighbour there can hide it.
    pub flush: bool,
    pub template: u32,
    /// `template` with its holes painted over, for solid leaves.
    pub filled: u32,
    pub tint: Option<i32>,
    pub holes: bool,
    pub glow: u8,
    pub shade: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fluid {
    Water,
    Lava,
}

#[derive(Clone, Debug, Default)]
pub struct Model {
    pub faces: Vec<Face>,
    /// Sides wholly covered by an opaque face.
    pub covers: [bool; 6],
    /// Opaque from the bottom up to here over the whole cell, 0 to 16.
    pub solid: i32,
    pub fluid: Option<(Fluid, i32)>,
    pub leaves: bool,
    /// Only crossed planes: the first thing left out when there are too many faces.
    pub plant: bool,
    /// Hides its faces against a block of its own kind (glass, ice).
    pub merges: bool,
}

#[derive(Clone, Default)]
pub struct Shapes {
    pub models: Vec<Model>,
    pub templates: Vec<Template>,
    known: HashMap<Template, u32>,
    /// Their templates.
    fluids: [u32; 2],
    /// Quads that fit neither the grid's planes nor an upright diagonal.
    pub dropped: usize,
}

impl Shapes {
    /// `fluids`: the still sprites of water and lava.
    pub fn new(fluids: [u32; 2]) -> Self {
        let mut shapes = Self::default();
        let whole = [0, 0, UV as i32, 0, 0, UV as i32];
        shapes.fluids = [Fluid::Water, Fluid::Lava].map(|f| shapes.template(Template { layers: vec![Layer { sprite: fluids[f as usize], uv: whole, tinted: f == Fluid::Water }], ..Template::default() }));
        shapes
    }

    fn template(&mut self, t: Template) -> u32 {
        if let Some(&id) = self.known.get(&t) {
            return id;
        }
        let id = self.templates.len() as u32;
        self.templates.push(t.clone());
        self.known.insert(t, id);
        id
    }

    pub fn add(&mut self, state: &State, sprites: &[Sprite]) {
        let block = state.name.split('[').next().unwrap_or_default();
        let mut model = Model { leaves: block.ends_with("leaves"), fluid: fluid(&state.name), ..Model::default() };
        // quads that round to the same place are layers of one face
        let mut stacks: Vec<(Face, Vec<Layer>)> = Vec::new();
        for quad in &state.quads {
            let Some((mut face, layer)) = place(quad) else {
                self.dropped += 1;
                continue;
            };
            match stacks.iter_mut().find(|(f, _)| (f.side, f.rect, f.depth) == (face.side, face.rect, face.depth)) {
                // the back of a crossed plane: a diagonal is seen from both sides
                Some(_) if face.side >= RISING => {}
                Some((under, layers)) => {
                    under.tint = under.tint.or(face.tint);
                    under.glow = under.glow.max(face.glow);
                    layers.push(layer);
                }
                None => {
                    face.flush = face.side < RISING && face.depth == CELL * i32::from(face.side % 2 == 1);
                    stacks.push((face, vec![layer]));
                }
            }
        }
        for (mut face, layers) in stacks {
            let plain = Template { layers, ..Template::default() };
            // by the pixels it shows, not by the game's render layer: without the bit no texel may be a hole
            let texels = compose(&plain, sprites, None);
            let [a0, b0, a1, b1] = face.rect;
            face.holes = (b0..b1).any(|b| (a0..a1).any(|a| texels[(a.rem_euclid(CELL) + b.rem_euclid(CELL) * CELL) as usize].is_none()));
            face.filled = self.template(Template { filled: model.leaves, ..plain.clone() });
            face.template = self.template(plain);
            model.faces.push(face);
        }
        // the game draws these as entities: no quads
        if let Some((from, to, colour)) = furniture(block).filter(|_| model.faces.is_empty()) {
            let template = self.template(Template { flat: Some(colour), ..Template::default() });
            model.faces.extend((0..6).map(|side| cuboid(side, from, to, template)));
        }
        let whole = |f: &Face| f.rect == [0, 0, CELL, CELL];
        for side in 0..6 {
            model.covers[side as usize] = model.faces.iter().any(|f| f.side == side && f.flush && !f.holes && whole(f));
        }
        model.solid = solid(&model);
        model.plant = !model.faces.is_empty() && model.faces.iter().all(|f| f.side >= RISING);
        model.merges = !model.leaves && model.solid < CELL && (0..6).all(|s| model.faces.iter().any(|f| f.side == s && f.flush && whole(f)));
        self.models.push(model);
    }

    /// The face of a fluid's side; `top` in 1/16.
    pub fn fluid_face(&self, fluid: Fluid, side: u8, top: i32) -> Face {
        let template = self.fluids[fluid as usize];
        Face {
            side,
            rect: if side < 2 { [0, 0, CELL, CELL] } else { [0, 0, CELL, top] },
            depth: match side {
                1 => top,
                _ => CELL * i32::from(side % 2 == 1),
            },
            flush: side != 1 || top == CELL,
            template,
            filled: template,
            tint: (fluid == Fluid::Water).then_some(WATER_TINT),
            holes: false,
            glow: if fluid == Fluid::Lava { 15 } else { 0 },
            shade: true,
        }
    }
}

fn property<'a>(name: &'a str, key: &str) -> Option<&'a str> {
    let list = name.split_once('[')?.1.trim_end_matches(']');
    list.split(',').find_map(|p| p.split_once('=').filter(|(k, _)| *k == key).map(|(_, v)| v))
}

/// The fluid in a block and its surface height, by the state's name.
fn fluid(name: &str) -> Option<(Fluid, i32)> {
    let block = name.split('[').next().unwrap_or_default();
    let level = || property(name, "level").and_then(|l| l.parse::<i32>().ok()).unwrap_or(0);
    // level 0 is a source, 1 to 7 fall away from it by 1/9 each, 8 and more come down from above
    let height = |level: i32| if level == 0 { SOURCE } else if level < 8 { ((8 - level) * CELL + 4) / 9 } else { CELL };
    match block {
        "minecraft:water" => Some((Fluid::Water, height(level()).max(1))),
        "minecraft:lava" => Some((Fluid::Lava, height(level()).max(1))),
        "minecraft:bubble_column" | "minecraft:kelp" | "minecraft:kelp_plant" | "minecraft:seagrass" | "minecraft:tall_seagrass" => Some((Fluid::Water, SOURCE)),
        _ => (property(name, "waterlogged") == Some("true")).then_some((Fluid::Water, SOURCE)),
    }
}

/// Corners and colour of the plain box that stands for a chest or half a bed.
fn furniture(block: &str) -> Option<([i32; 3], [i32; 3], Rgb)> {
    let name = block.strip_prefix("minecraft:")?;
    if name.ends_with("chest") {
        let colour = if name == "ender_chest" { [0x2c, 0x3e, 0x40] } else if name.contains("copper") { [0xc0, 0x6c, 0x50] } else { [0xa0, 0x70, 0x30] };
        return Some(([1, 0, 1], [15, 14, 15], colour));
    }
    let dye = match name.strip_suffix("_bed")? {
        "white" => 0xf9_fffe,
        "orange" => 0xf9_801d,
        "magenta" => 0xc7_4ebd,
        "light_blue" => 0x3a_b3da,
        "yellow" => 0xfe_d83d,
        "lime" => 0x80_c71f,
        "pink" => 0xf3_8baa,
        "gray" => 0x47_4f52,
        "light_gray" => 0x9d_9d97,
        "cyan" => 0x16_9c9c,
        "purple" => 0x89_32b8,
        "blue" => 0x3c_44aa,
        "brown" => 0x83_5432,
        "green" => 0x5e_7c16,
        "black" => 0x1d_1d21,
        _ => 0xb0_2e26u32,
    };
    Some(([0; 3], [CELL, 9, CELL], [16, 8, 0].map(|s| (dye >> s) as u8)))
}

/// One side of a box within the cell.
fn cuboid(side: u8, from: [i32; 3], to: [i32; 3], template: u32) -> Face {
    let [a, b] = plane_axes(side);
    let depth = if side % 2 == 1 { to } else { from }[axis(side)];
    let flush = depth == CELL * i32::from(side % 2 == 1);
    Face { side, rect: [from[a], from[b], to[a], to[b]], depth, flush, template, filled: template, tint: None, holes: false, glow: 0, shade: true }
}

/// How high the cell is filled with something no look passes, from its bottom: a whole cube 16, a bottom slab 8.
fn solid(model: &Model) -> i32 {
    if !model.covers[0] {
        return 0;
    }
    let tops = model.faces.iter().filter(|f| f.side == 1 && !f.holes && f.rect == [0, 0, CELL, CELL]);
    let Some(top) = tops.map(|f| f.depth).max() else { return 0 };
    let walled = (2..6).all(|side| model.faces.iter().any(|f| f.side == side && f.flush && !f.holes && f.rect[0] == 0 && f.rect[1] == 0 && f.rect[2] == CELL && f.rect[3] >= top));
    if walled { top.clamp(0, CELL) } else { 0 }
}

/// The quad on the grid. None when it is neither flat on an axis, nor an upright diagonal, nor a rectangle seen along its nearest axis.
fn place(quad: &Quad) -> Option<(Face, Layer)> {
    const FLAT: f32 = 1e-3;
    let span = |i: usize| {
        let (lo, hi) = quad.at.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
        (lo, hi, hi - lo)
    };
    let edge = |i: usize, j: usize| -> [f32; 3] { std::array::from_fn(|k| quad.at[j][k] - quad.at[i][k]) };
    let (e, f) = (edge(0, 1), edge(0, 2));
    let n = [e[1] * f[2] - e[2] * f[1], e[2] * f[0] - e[0] * f[2], e[0] * f[1] - e[1] * f[0]];
    let (sx, sy, sz) = (span(0), span(1), span(2));
    let upright = n[1].abs() < FLAT && sx.2 > FLAT && sz.2 > FLAT && sy.2 > FLAT;
    // 45 degrees within a texel over the block: a plant's plane, not a tilted torch
    let diagonal = upright && (sx.2 - sz.2).abs() < 1.0 / CELL as f32;
    let side = if diagonal {
        if n[0] * n[2] < 0.0 { RISING } else { FALLING }
    } else {
        let axis = (0..3).max_by(|&i, &j| n[i].abs().total_cmp(&n[j].abs()))?;
        let positive = u8::from(n[axis] > 0.0);
        [4, 0, 2][axis] + positive
    };
    let [a, b] = plane_axes(side);
    let (sa, sb) = (span(a), span(b));
    let near = |v: f32, s: (f32, f32, f32)| (v - s.0).abs() < 0.02 || (v - s.1).abs() < 0.02;
    if sa.2 < FLAT || sb.2 < FLAT || !quad.at.iter().all(|p| near(p[a], sa) && near(p[b], sb)) {
        return None;
    }
    let grid = |v: f32| v * CELL as f32;
    let round = |lo: f32, hi: f32| {
        let (lo, hi) = (grid(lo).round() as i32, grid(hi).round() as i32);
        (lo, if hi > lo { hi } else { lo + 1 })
    };
    // a plant's planes end 0.8 texels short of the block: widened, its texture keeps all 16 columns
    let ((a0, a1), (b0, b1)) = (if diagonal { (grid(sa.0 + 1e-3).floor() as i32, grid(sa.1 - 1e-3).ceil() as i32) } else { round(sa.0, sa.1) }, round(sb.0, sb.1));
    let depth = if diagonal {
        let wide = |lo: f32, hi: f32| if side == RISING { grid(lo + 1e-3).floor() } else { grid(hi - 1e-3).ceil() };
        wide(sz.0, sz.1) as i32
    } else {
        (quad.at.iter().map(|p| grid(p[axis(side)])).sum::<f32>() / 4.0).round() as i32
    };
    // the texture is carried onto the rounded rectangle, in blocks
    let onto = |v: f32, s: (f32, f32, f32), lo: i32, hi: i32| (lo as f32 + (v - s.0) / s.2 * (hi - lo) as f32) / CELL as f32;
    let points = quad.at.map(|p| [onto(p[a], sa, a0, a1), onto(p[b], sb, b0, b1)]);
    let layer = Layer { sprite: quad.sprite, uv: affine(&points, &quad.uv)?.map(|v| (v * UV).round() as i32), tinted: quad.tint >= 0 };
    let face = Face {
        side,
        rect: [a0, b0, a1, b1],
        depth,
        flush: false,
        template: 0,
        filled: 0,
        tint: (quad.tint >= 0).then_some(quad.tint),
        holes: false,
        glow: quad.glow,
        shade: quad.shade && side < RISING,
    };
    Some((face, layer))
}

/// The map from points to UVs `[u0, v0, du/da, dv/da, du/db, dv/db]`, from three corners not in a line.
fn affine(ab: &[[f32; 2]; 4], uv: &[[f32; 2]; 4]) -> Option<[f32; 6]> {
    let sub = |p: [f32; 2], q: [f32; 2]| [p[0] - q[0], p[1] - q[1]];
    let (d1, d2) = (sub(ab[1], ab[0]), sub(ab[2], ab[0]));
    let (e1, e2) = (sub(uv[1], uv[0]), sub(uv[2], uv[0]));
    let det = d1[0] * d2[1] - d1[1] * d2[0];
    if det.abs() < 1e-7 {
        return None;
    }
    let da: [f32; 2] = std::array::from_fn(|i| (e1[i] * d2[1] - e2[i] * d1[1]) / det);
    let db: [f32; 2] = std::array::from_fn(|i| (e2[i] * d1[0] - e1[i] * d2[0]) / det);
    let o: [f32; 2] = std::array::from_fn(|i| uv[0][i] - ab[0][0] * da[i] - ab[0][1] * db[i]);
    Some([o[0], o[1], da[0], da[1], db[0], db[1]])
}
