//! W2i candidate, measured on the host only: full blocks to 24 as today, then a ring of 2x2x2 cells out to `outer`. A cell is a full cube of the block most
//! of its columns show from above (water if that is most), in the record's texture repeating per block; the search runs on the coarse grid, whose own cubes
//! and the near blocks wholly opaque are what hides. Cells of the coarse grid start at even world coordinates.
use crate::candidates::Kinds;
use crate::faces::{self, Holed, Paint, Reach, Record, Seen, merge};
use crate::scene::{Pose, Region, Scene, UNKNOWN};
use std::collections::HashMap;

/// Longest side of a record, 1/16 block: 14 blocks, whole coarse cells.
const SPLIT: i32 = 224;

/// Which cells belong to the ring: by their centre, only those wholly beyond `inner`, or every one with a part beyond it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Centre,
    Beyond,
    Any,
}

impl Rule {
    /// `c`: a coarse cell; `eye` in blocks.
    pub fn holds(self, c: [i32; 3], eye: [f64; 3], inner: f32) -> bool {
        let far = |i: usize| {
            let lo = f64::from(2 * c[i]);
            match self {
                Rule::Centre => lo + 1.0 - eye[i],
                Rule::Beyond => eye[i].clamp(lo, lo + 2.0) - eye[i],
                Rule::Any => (eye[i] - lo).abs().max((lo + 2.0 - eye[i]).abs()),
            }
        };
        (0..3).map(|i| far(i).powi(2)).sum::<f64>().sqrt() as f32 > inner
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shape {
    pub inner: f32,
    pub outer: f32,
    pub rule: Rule,
    /// Fine cells of 8 that must be cube or water for a ring cell to be filled.
    pub threshold: usize,
}

/// The coarse grid around an eye.
pub struct Coarse {
    pub region: Region,
    light: Vec<u8>,
    /// The fine cell a coarse one takes its colour from.
    tint_cell: Vec<u32>,
}

/// Cells of `part` (fine, reaching `outer` + 4 from the eye) as a coarse grid.
pub fn coarse(kinds: &Kinds, part: &Scene, eye: [f64; 3], shape: Shape) -> Coarse {
    let center = eye.map(|v| (v / 2.0).floor() as i32);
    let mut region = Region::around(center, (shape.outer / 2.0).ceil() as i32 + 2);
    let (mut light, mut tint_cell) = (vec![0; region.cells.len()], vec![0; region.cells.len()]);
    for i in 0..region.cells.len() {
        let c = region.position(i);
        let (mut sky, mut block, mut water, mut water_at) = (0, 0, 0, 0);
        // the highest cube of each column: what is seen from above, grass over its dirt
        let mut tops: [Option<(u16, u32, i32)>; 4] = [None; 4];
        let (mut cubes, mut known) = (0, 0);
        for k in 0..8 {
            let p = [2 * c[0] + (k & 1), 2 * c[1] + (k >> 1 & 1), 2 * c[2] + (k >> 2 & 1)];
            let Some(at) = part.region.index(p) else { continue };
            let state = part.region.cells[at];
            if state == UNKNOWN {
                continue;
            }
            known += 1;
            if kinds.cube.contains(&state) {
                cubes += 1;
                let column = (k & 1 | (k >> 2 & 1) << 1) as usize;
                if tops[column].is_none_or(|t| p[1] > t.2) {
                    tops[column] = Some((state, at as u32, p[1]));
                }
            } else {
                if kinds.is_water(state) {
                    water += 1;
                    water_at = at as u32;
                }
                sky = sky.max(part.light[at] >> 4);
                block = block.max(part.light[at] & 15);
            }
        }
        light[i] = sky << 4 | block;
        let ring = shape.rule.holds(c, eye, shape.inner);
        // near cells only hide, and only where all 8 do
        let filled = if ring { cubes + water >= shape.threshold } else { known == 8 && cubes == 8 };
        region.cells[i] = if !filled {
            UNKNOWN - 1
        } else if water >= cubes {
            tint_cell[i] = water_at;
            kinds.cube_water
        } else {
            let tops: Vec<(u16, u32, i32)> = tops.into_iter().flatten().collect();
            let count = |s: u16| tops.iter().filter(|t| t.0 == s).count();
            let best = tops.iter().max_by_key(|t| (count(t.0), t.2, t.0)).expect("a cube");
            tint_cell[i] = best.1;
            best.0
        };
    }
    Coarse { region, light, tint_cell }
}

struct Colours<'a> {
    coarse: &'a Coarse,
    tints: &'a HashMap<(u32, i32), u32>,
}

impl Paint for Colours<'_> {
    fn light(&self, cell: u32) -> u8 {
        self.coarse.light[cell as usize]
    }
    fn tint(&self, cell: u32, index: i32) -> u32 {
        self.tints.get(&(self.coarse.tint_cell[cell as usize], index)).copied().unwrap_or(0xff_ffff)
    }
}

/// The ring's faces seen, on the coarse grid: any eye within 1 cell (2 blocks) of the player's. Every leaf solid, here and in `all`.
pub fn search(kinds: &Kinds, coarse: &Coarse, pose: &Pose, shape: Shape) -> Vec<Seen> {
    let small = Pose { eye: pose.eye.map(|v| v / 2.0), ..*pose };
    let reach = Reach { from: (shape.inner / 2.0 - 2.0).max(0.0), to: shape.outer / 2.0, step: 1 };
    let mut seen = faces::visible_within(&coarse.region, &kinds.shapes, &small, &Holed::NONE, reach);
    seen.retain(|s| shape.rule.holds(coarse.region.position(s.cell as usize), pose.eye, shape.inner));
    seen
}

/// Every face of the ring's cells no neighbour hides, on the coarse grid.
pub fn all(kinds: &Kinds, coarse: &Coarse, pose: &Pose, shape: Shape) -> Vec<Seen> {
    let small = Pose { eye: pose.eye.map(|v| v / 2.0), ..*pose };
    let reach = Reach { from: (shape.inner / 2.0 - 2.0).max(0.0), to: shape.outer / 2.0, step: 1 };
    let mut seen = faces::exposed_within(&coarse.region, &kinds.shapes, &small, &Holed::NONE, reach);
    seen.retain(|s| shape.rule.holds(coarse.region.position(s.cell as usize), pose.eye, shape.inner));
    seen
}

/// A record of the coarse grid as records of the watch's blocks counted from `origin`, at most `SPLIT` a side.
fn widen(r: Record, origin: [i32; 3], out: &mut Vec<Record>) {
    let zero = [origin[0], origin[2], origin[1]];
    let at: [i32; 3] = std::array::from_fn(|i| r.at[i] * 2 - zero[i] * 16);
    let (u, v) = match r.direction {
        0 | 1 => (1, 2),
        4 | 5 => (0, 1),
        _ => (0, 2),
    };
    let (width, height) = (r.width * 2, r.height * 2);
    for a in (0..width).step_by(SPLIT as usize) {
        for b in (0..height).step_by(SPLIT as usize) {
            let mut piece = Record { at, width: (width - a).min(SPLIT), height: (height - b).min(SPLIT), ..r };
            piece.at[u] += a;
            piece.at[v] += b;
            out.push(piece);
        }
    }
}

/// The records of faces found on the coarse grid, for a set counting from `origin`.
pub fn records(coarse: &Coarse, seen: &[Seen], part: &Scene, origin: [i32; 3]) -> Vec<Record> {
    let paint = Colours { coarse, tints: &part.tints };
    let mut out = Vec::new();
    for r in merge(&coarse.region, seen, [0; 3], part.dark, &paint) {
        widen(r, origin, &mut out);
    }
    out
}

/// One record for each face, unmerged, with the light (0 to 255, sky << 4 | block) and the exact colour of its tint: for the colour comparison.
pub fn each(coarse: &Coarse, seen: &[Seen], part: &Scene, origin: [i32; 3]) -> Vec<(Record, u8, Option<u32>)> {
    let paint = Colours { coarse, tints: &part.tints };
    let mut out = Vec::new();
    for s in seen {
        let mut one = Vec::new();
        for r in merge(&coarse.region, std::slice::from_ref(s), [0; 3], part.dark, &paint) {
            widen(r, origin, &mut one);
        }
        let tint = s.face.tint.map(|t| paint.tint(s.cell, t));
        out.extend(one.into_iter().map(|r| (r, paint.light(s.lit), tint)));
    }
    out
}
