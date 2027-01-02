//! The set of faces the watch draws: which block faces can be seen from any eye near the player's, merged into the 12-byte records of the
//! wire format. Works on the game's axes; `Record` holds the wire's (x, z, y).
use crate::scene::{Pose, Region, UNKNOWN};
use crate::shapes::{CELL, Face, Fluid, RISING, Shapes, axis, normal, opposite, plane_axes};
use std::collections::{HashMap, HashSet};

/// Half the watch's view, degrees.
pub const HALF_VIEW: f32 = 35.0;
/// What a set still shows without a hole: a step this far along each axis (blocks) and a turn this far to each side (degrees).
pub const STEP: f32 = 2.0;
pub const TURN: f32 = 30.0;
/// Farthest block, by its centre from the eye; and the least the limit may bring it to.
pub const RADIUS: f32 = 24.0;
pub const NEAR_RADIUS: f32 = 16.0;
/// Cells a region needs around the eye's: the farthest block and its neighbour.
pub const REACH: i32 = RADIUS as i32 + 2;
/// Records in a set at most.
pub const LIMIT: usize = 1500;
/// Radii within which leaves may keep their holes, blocks: always at least 8, then ever farther, the last all of them.
pub const LEAF_RADII: [f32; 4] = [8.0, 12.0, 16.0, RADIUS];
/// Distance the eye must move before the leaf radius may change; turning alone keeps `eye` at 0.0 in the walks and turns (smallest walk step 0.032).
pub const MOVE: f64 = 1e-6;
/// A leaf that had holes keeps them this far past the radius, so that an eye moving to and fro does not flip it.
const MARGIN: f32 = 1.0;
/// Records a larger radius must leave free before it is taken. Over w2g's walk (240 sets, gate/w2h.sh) spare 0/25/50/100/150/200/300 changes the radius
/// 21/14/12/10/10/9/9 times at a mean radius of 22.2/22.1/21.9/21.8/21.7/21.6/21.4: past 100 one change less costs radius in more sets.
pub const SPARE: usize = 100;

/// The blocks a search covers, by their centres from the eye, and how far the eye may step, whole blocks.
#[derive(Clone, Copy, Debug)]
pub struct Reach {
    pub from: f32,
    pub to: f32,
    pub step: i32,
}
/// Every set the mod sends; others are W2i's ring, measured on the host.
const TODAY: Reach = Reach { from: 0.0, to: RADIUS, step: STEP as i32 };

/// When a set is cut: far leaves turn solid above `solid` records, the rest follows above `all`.
#[derive(Clone, Copy, Debug)]
pub struct Limit {
    pub solid: usize,
    pub all: usize,
}
impl From<usize> for Limit {
    fn from(all: usize) -> Self {
        Self { solid: all, all }
    }
}
/// Longest merged side: 15 blocks, so that the texture phase stays whole in a u8.
const LONGEST: i32 = 240;
/// Turned views are tried 30 degrees apart; between two of them the view's upper edge reaches 0.9 degrees farther than either.
const SLACK: f32 = 1.5;
/// Closer than this (blocks) a face can cross the view with all its sample points outside.
const CLOSE: f32 = 3.0;
/// Threads that share the looks of one set.
const THREADS: usize = 3;
/// Points tried on a face.
const POINTS: usize = 9;

/// Brightness of the 8 light palettes: the four side shades at full light, then darker by about 1/1.5 each.
pub const LEVELS: [f32; 8] = [1.0, 0.8, 0.6, 0.5, 0.36, 0.25, 0.16, 0.08];

/// What of the scene is left out to stay within the limit, in the order it is tried.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cut {
    /// Leaves within this of the eye have holes, farther ones are solid: `RADIUS` when all have them, at least 8.
    pub leaves: f32,
    /// Faces seen only through leaf holes left out, farthest first.
    pub behind_leaves: usize,
    pub plants: usize,
    /// The radius after the cut, `RADIUS` when whole.
    pub radius: f32,
    /// Records dropped beyond all that, farthest first.
    pub records: usize,
}

/// Nothing left out.
impl Default for Cut {
    fn default() -> Self {
        Self { leaves: RADIUS, behind_leaves: 0, plants: 0, radius: RADIUS, records: 0 }
    }
}

/// A block face that can be seen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seen {
    pub cell: u32,
    /// The cell whose light falls on it.
    pub lit: u32,
    /// Second cell whose light is maxed with `lit` (fluid faces: cell and cell +/- UP).
    pub lit_also: u32,
    pub face: Face,
    pub plant: bool,
    pub distance: f32,
}

impl Seen {
    /// Light (sky << 4 | block) falling on this face, matching the game's max over both cells for fluids.
    pub fn light(&self, paint: &impl Paint) -> u8 {
        let (a, b) = (paint.light(self.lit), paint.light(self.lit_also));
        (a >> 4).max(b >> 4) << 4 | (a & 15).max(b & 15)
    }
}

/// A texture of its own: a template in a colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Material {
    pub template: u32,
    pub tint: Option<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Record {
    /// Wire axes, 1/16 block from the set's origin.
    pub at: [i32; 3],
    /// Axis x 2 + positive side, 6 and 7 the diagonals.
    pub direction: u8,
    pub holes: bool,
    pub light: u8,
    pub width: i32,
    pub height: i32,
    pub material: Material,
    pub blend: u8,
}

impl Record {
    pub fn bytes(&self, slot: u8) -> [u8; 12] {
        let [x, y, z] = self.at.map(|v| (v as i16).to_le_bytes());
        let [u, v] = match self.direction {
            0 | 1 => [self.at[1], self.at[2]],
            4 | 5 => [self.at[0], self.at[1]],
            _ => [self.at[0], self.at[2]],
        };
        let offset = (u.rem_euclid(CELL) | v.rem_euclid(CELL) << 4) as u8;
        let kind = self.direction | u8::from(self.holes) << 3 | self.light << 4;
        [x[0], x[1], y[0], y[1], z[0], z[1], kind, self.width as u8, self.height as u8, slot, offset, self.blend]
    }
}

type V3 = [f32; 3];
fn dot(a: V3, b: V3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    std::array::from_fn(|i| a[i] - b[i])
}

/// Forward, right and up of a look in the game's degrees.
pub fn basis(yaw: f32, pitch: f32) -> [V3; 3] {
    let ((sy, cy), (sp, cp)) = (yaw.to_radians().sin_cos(), pitch.to_radians().sin_cos());
    [[-sy * cp, -sp, cy * cp], [-cy, 0.0, -sy], [-sy * sp, cp, cy * sp]]
}

/// Standing, a new set starts once the look is this far from the last set's: half of `TURN`, the rest being for the turn until the set shows
/// (250-300 ms measured; at 0.3 s up to 50 degrees/s, faster outruns any threshold). The looks of a search overlap: nothing is missing before that.
/// No such share of `STEP` for the eye: the tried eyes are whole blocks apart and `RADIUS` counts from the eye, so any step starts a set.
pub const TURNED: f32 = TURN / 2.0;

/// Whether `to` is more than `moved` blocks, or `turned` degrees or more (yaw the short way round, or pitch), from `from`.
pub fn outrun(from: &Pose, to: &Pose, moved: f64, turned: f32) -> bool {
    let d: [f64; 3] = std::array::from_fn(|i| to.eye[i] - from.eye[i]);
    let yaw = (to.yaw - from.yaw + 180.0).rem_euclid(360.0) - 180.0;
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > moved * moved || yaw.abs() >= turned || (to.pitch - from.pitch).abs() >= turned
}

/// Whether to start a set now; the caller holds that none is in flight. `first`: none made yet in this session. `due`: the rate allows one.
/// `changed`: a block.
pub fn start(first: bool, due: bool, changed: bool, from: &Pose, to: &Pose) -> bool {
    first || due && (changed || outrun(from, to, MOVE, TURNED))
}

/// Which leaves of a search keep their holes; the others are solid and hide what is behind them.
#[derive(Clone, Copy, Debug)]
pub struct Holed<'a> {
    /// `RADIUS` and above: every leaf.
    pub radius: f32,
    /// Blocks whose leaves had holes before: they keep them `MARGIN` past the radius.
    pub kept: Option<&'a HashSet<[i32; 3]>>,
}

impl Holed<'_> {
    pub const ALL: Self = Self { radius: RADIUS, kept: None };
    pub const NONE: Self = Self { radius: 0.0, kept: None };

    /// Whether a leaf at `block`, its centre `distance` from the eye, has holes.
    pub fn holds(&self, block: [i32; 3], distance: f32) -> bool {
        let stays = || distance <= self.radius + MARGIN && self.kept.is_some_and(|k| k.contains(&block));
        self.radius >= RADIUS || self.radius > 0.0 && (distance <= self.radius || stays())
    }
}

/// The leaf radius of a run of sets and what damps its changes: fixed while only turning, else down at once when a set does not fit and up a step a set only with `spare` records left.
#[derive(Clone, Debug)]
pub struct Leaves {
    pub spare: usize,
    /// Of `LEAF_RADII`, the last set's.
    step: usize,
    /// Eye where the radius could last change; `None` before the first set.
    eye: Option<[f64; 3]>,
    /// Blocks whose leaves had holes in the last set.
    holed: HashSet<[i32; 3]>,
}

impl Default for Leaves {
    fn default() -> Self {
        Self { spare: SPARE, step: LEAF_RADII.len() - 1, eye: None, holed: HashSet::new() }
    }
}

impl Leaves {
    /// The leaves with holes under `LEAF_RADII[step]` in the next set.
    pub fn holed(&self, step: usize) -> Holed<'_> {
        Holed { radius: LEAF_RADII[step], kept: Some(&self.holed) }
    }

    fn moved(&self, eye: [f64; 3]) -> bool {
        self.eye.is_none_or(|e| {
            let d = [eye[0] - e[0], eye[1] - e[1], eye[2] - e[2]];
            d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > MOVE * MOVE
        })
    }

    /// The step to search first: held while only turning, else one above the last set's so one search holds every step the set may take.
    pub fn first(&self, eye: [f64; 3]) -> usize {
        if self.moved(eye) { (self.step + 1).min(LEAF_RADII.len() - 1) } else { self.step }
    }

    /// The step for the next set; `records(i)` = its records under `LEAF_RADII[i]`. Held at `self.step` unless the eye moved past `MOVE`.
    pub fn choose(&self, limit: usize, eye: [f64; 3], mut records: impl FnMut(usize) -> usize) -> usize {
        if !self.moved(eye) {
            return self.step;
        }
        let up = self.first(eye);
        if up > self.step && records(up) + self.spare <= limit {
            return up;
        }
        (1..=self.step).rev().find(|&i| records(i) <= limit).unwrap_or(0)
    }

    /// Takes `step` for the set just made.
    pub fn take(&mut self, step: usize, region: &Region, shapes: &Shapes, eye: [f64; 3]) {
        if self.moved(eye) {
            self.eye = Some(eye);
        }
        let holed = self.holed(step);
        let now = (0..region.cells.len())
            .filter(|&i| shapes.models.get(region.cells[i] as usize).is_some_and(|m| m.leaves))
            .map(|i| region.position(i))
            .filter(|&p| {
                let distance = distance(region, p, from_corner(region, eye));
                distance <= RADIUS && holed.holds(p, distance)
            })
            .collect();
        (self.step, self.holed) = (step, now);
    }
}

/// An eye in blocks from the region's corner.
fn from_corner(region: &Region, eye: [f64; 3]) -> V3 {
    std::array::from_fn(|i| (eye[i] - f64::from(region.min[i])) as f32)
}

/// From `eye` (from the region's corner) to the centre of the block at `p`.
fn distance(region: &Region, p: [i32; 3], eye: V3) -> f32 {
    let d = sub(std::array::from_fn(|i| (p[i] - region.min[i]) as f32 + 0.5), eye);
    dot(d, d).sqrt()
}

/// The cells as the finder reads them: how high each blocks a look, and where the eye may be.
struct Space<'a> {
    region: &'a Region,
    shapes: &'a Shapes,
    /// Per cell, 0 to 16: opaque from the bottom up to here.
    solid: Vec<u8>,
    /// Per cell: a leaf drawn solid.
    shut: Vec<bool>,
    /// The fluid the eye is in: not drawn, not in the way.
    inside: Option<Fluid>,
    /// Eye in blocks from the region's corner.
    eye: V3,
    reach: Reach,
}

impl<'a> Space<'a> {
    fn new(region: &'a Region, shapes: &'a Shapes, eye: [f64; 3], holed: &Holed, reach: Reach) -> Self {
        let block = eye.map(|v| v.floor() as i32);
        let above = |p: [i32; 3]| [p[0], p[1] + 1, p[2]];
        let mut space = Self {
            region,
            shapes,
            solid: Vec::new(),
            shut: Vec::new(),
            inside: None,
            eye: from_corner(region, eye),
            reach,
        };
        space.shut = region
            .cells
            .iter()
            .enumerate()
            .map(|(i, &state)| {
                shapes.models.get(state as usize).is_some_and(|m| m.leaves) && {
                    let p = region.position(i);
                    !holed.holds(p, distance(region, p, space.eye))
                }
            })
            .collect();
        space.inside = space.surface(block, above(block)).filter(|&(_, top)| (eye[1] - eye[1].floor()) * f64::from(CELL) < f64::from(top)).map(|(f, _)| f);
        // by state first: most cells hold a few states and no fluid
        space.solid = region
            .cells
            .iter()
            .enumerate()
            .map(|(i, &state)| {
                let Some(model) = shapes.models.get(state as usize) else { return 0 };
                let own = if space.shut[i] { CELL } else { model.solid };
                if model.fluid.is_none() || own == CELL {
                    return own as u8;
                }
                let p = region.position(i);
                // water is blended and hides nothing behind it; lava stays opaque
                space.surface(p, above(p)).map_or(own, |(f, top)| if f == Fluid::Water || Some(f) == space.inside { own } else { own.max(top) }) as u8
            })
            .collect();
        space
    }

    fn model(&self, p: [i32; 3]) -> Option<&'a crate::shapes::Model> {
        self.shapes.models.get(self.region.get(p) as usize)
    }

    fn shut(&self, p: [i32; 3]) -> bool {
        self.region.index(p).is_some_and(|i| self.shut[i])
    }

    fn surface(&self, p: [i32; 3], above: [i32; 3]) -> Option<(Fluid, i32)> {
        let (fluid, top) = self.model(p)?.fluid?;
        let covered = self.model(above).and_then(|m| m.fluid).is_some_and(|(f, _)| f == fluid);
        Some((fluid, if covered { CELL } else { top }))
    }

    /// Calls `f` for every face of the block at `p` that its neighbours leave open.
    fn open_faces(&self, p: [i32; 3], mut f: impl FnMut(Face, bool, bool)) {
        let state = self.region.get(p);
        let Some(model) = self.shapes.models.get(state as usize) else { return };
        let next = |side: u8| {
            let n = normal(side);
            let q = [p[0] + n[0], p[1] + n[1], p[2] + n[2]];
            (q, self.region.get(q), self.model(q))
        };
        let hidden = |side: u8| {
            let (q, other, neighbour) = next(side);
            self.shut(q) || neighbour.is_some_and(|m| m.covers[opposite(side) as usize] || (model.merges && other == state))
        };
        for face in &model.faces {
            if face.flush && hidden(face.side) {
                continue;
            }
            let mut face = *face;
            if self.shut(p) {
                (face.template, face.holes) = (face.filled, false);
            }
            f(face, model.plant, false);
        }
        let above = [p[0], p[1] + 1, p[2]];
        let Some((fluid, top)) = self.surface(p, above).filter(|(f, _)| Some(*f) != self.inside) else { return };
        for side in 0..6 {
            let n = normal(side);
            let beside = |up: i32| [p[0] + n[0], p[1] + n[1] + up, p[2] + n[2]];
            let mut face = self.shapes.fluid_face(fluid, side, top);
            // beside a lower surface of the same fluid the step between the two stays open
            match self.surface(beside(0), beside(1)).filter(|&(f, _)| f == fluid) {
                Some((_, low)) if side < 2 || low >= top => continue,
                Some((_, low)) => face.rect[1] = low,
                None if face.flush && hidden(side) => continue,
                None => {}
            }
            f(face, false, true);
        }
    }

    /// Whether the way from `from` to `to` (blocks from the region's corner) stays clear of everything solid.
    fn clear(&self, from: V3, to: V3) -> bool {
        let size = self.region.size;
        let d = sub(to, from);
        let mut cell = from.map(|v| v.floor() as i32);
        let last = to.map(|v| v.floor() as i32);
        let step = d.map(|v| if v > 0.0 { 1 } else { -1 });
        let per = d.map(|v| if v == 0.0 { f32::INFINITY } else { 1.0 / v.abs() });
        let mut next: V3 = std::array::from_fn(|i| {
            let edge = if d[i] > 0.0 { (cell[i] + 1) as f32 - from[i] } else { from[i] - cell[i] as f32 };
            if d[i] == 0.0 { f32::INFINITY } else { edge * per[i] }
        });
        let stride = [1, size[0] * size[2], size[0]];
        if (0..3).any(|i| cell[i] < 0 || cell[i] >= size[i] || last[i] < 0 || last[i] >= size[i]) {
            return true;
        }
        let mut index = (cell[1] * size[2] + cell[2]) * size[0] + cell[0];
        let mut entered = 0.0;
        loop {
            let i = if next[0] < next[1] { if next[0] < next[2] { 0 } else { 2 } } else if next[1] < next[2] { 1 } else { 2 };
            let leaves = next[i].min(1.0);
            let height = self.solid[index as usize];
            if height > 0 {
                let low = from[1] + d[1] * if d[1] > 0.0 { entered } else { leaves } - cell[1] as f32;
                if height as i32 >= CELL || low * (CELL as f32) < f32::from(height) - 1e-3 {
                    return false;
                }
            }
            if next[i] >= 1.0 {
                return true;
            }
            entered = next[i];
            next[i] += per[i];
            cell[i] += step[i];
            index += step[i] * stride[i];
        }
    }

    /// The eyes tried: the player's own first, then those of a 5 x 5 x 5 lattice that a step can reach, so none behind a wall.
    fn eyes(&self) -> Vec<V3> {
        let reach = self.reach.step;
        let edge = 2 * reach + 1;
        let at = |o: [i32; 3]| ((o[0] + reach) * edge * edge + (o[1] + reach) * edge + o[2] + reach) as usize;
        let point = |o: [i32; 3]| -> V3 { std::array::from_fn(|i| self.eye[i] + o[i] as f32) };
        let free = |o: [i32; 3]| {
            let p = point(o);
            let cell = p.map(|v| v.floor() as i32);
            let q: [i32; 3] = std::array::from_fn(|i| cell[i] + self.region.min[i]);
            self.region.index(q).is_some_and(|i| (p[1] - p[1].floor()) * CELL as f32 >= f32::from(self.solid[i]))
        };
        let mut reached = vec![false; (edge * edge * edge) as usize];
        reached[at([0; 3])] = true;
        let mut queue = vec![[0; 3]];
        let mut next = 0;
        while next < queue.len() {
            let o = queue[next];
            next += 1;
            for side in 0..6 {
                let n = normal(side);
                let q: [i32; 3] = std::array::from_fn(|i| o[i] + n[i]);
                if q.iter().all(|v| v.abs() <= reach) && !reached[at(q)] && free(q) {
                    reached[at(q)] = true;
                    queue.push(q);
                }
            }
        }
        // far ones first after the centre: they see round the most corners
        queue[1..].sort_by_key(|o| -(o[0] * o[0] + o[1] * o[1] + o[2] * o[2]));
        queue.into_iter().map(point).collect()
    }
}

/// Points of a face a look is tried to: its middle, its corners half a texel inside, and between them; all just off the surface.
fn samples(cell: V3, face: &Face) -> [V3; POINTS] {
    let unit = 1.0 / CELL as f32;
    let [a, b] = plane_axes(face.side);
    let [a0, b0, a1, b1] = face.rect.map(|v| v as f32 * unit);
    let n = normal(face.side);
    let (ia, ib) = ((a1 - a0).min(unit) * 0.5, (b1 - b0).min(unit) * 0.5);
    let ([al, ah], [bl, bh], [am, bm]) = ([a0 + ia, a1 - ia], [b0 + ib, b1 - ib], [(a0 + a1) / 2.0, (b0 + b1) / 2.0]);
    [[am, bm], [al, bl], [ah, bh], [al, bh], [ah, bl], [am, bl], [am, bh], [al, bm], [ah, bm]].map(|[pa, pb]| {
        let mut p = [0.0; 3];
        p[axis(face.side)] = face.depth as f32 * unit;
        p[a] = pa;
        p[b] = pb;
        if face.side >= RISING {
            p[2] += if face.side == RISING { pa - a0 } else { a0 - pa };
        }
        std::array::from_fn(|i| cell[i] + p[i] + n[i] as f32 * 0.004)
    })
}

/// Eyes a step can reach, a block apart, for checking a set from where it must still be whole.
pub fn reachable(region: &Region, shapes: &Shapes, pose: &Pose) -> Vec<[f64; 3]> {
    let eyes = Space::new(region, shapes, pose.eye, &Holed::ALL, TODAY).eyes();
    eyes.into_iter().map(|e| std::array::from_fn(|i| f64::from(e[i]) + f64::from(region.min[i]))).collect()
}

/// Every face within `RADIUS` that no neighbour hides, seen or not.
pub fn exposed(region: &Region, shapes: &Shapes, pose: &Pose, holed: &Holed) -> Vec<Seen> {
    every(Space::new(region, shapes, pose.eye, holed, TODAY))
}

/// `exposed` over another reach.
#[cfg(watch_probe)]
pub fn exposed_within(region: &Region, shapes: &Shapes, pose: &Pose, holed: &Holed, reach: Reach) -> Vec<Seen> {
    every(Space::new(region, shapes, pose.eye, holed, reach))
}

fn every(space: Space) -> Vec<Seen> {
    let region = space.region;
    let mut out = Vec::new();
    for i in 0..region.cells.len() {
        collect(&space, region.position(i), &mut out);
    }
    out
}

fn collect(space: &Space, p: [i32; 3], out: &mut Vec<Seen>) {
    let region = space.region;
    let Some(cell) = region.index(p).filter(|&i| region.cells[i] != UNKNOWN) else { return };
    let distance = distance(region, p, space.eye);
    if distance > space.reach.to || distance < space.reach.from {
        return;
    }
    space.open_faces(p, |face, plant, fluid| {
        let n = normal(face.side);
        let (lit, lit_also) = if fluid {
            let dy = if face.side == 0 { -1 } else { 1 };
            (region.index([p[0], p[1] + dy, p[2]]).unwrap_or(cell), cell)
        } else if face.flush {
            let to = region.index(std::array::from_fn(|i| p[i] + n[i])).unwrap_or(cell);
            (to, to)
        } else {
            (cell, cell)
        };
        out.push(Seen { cell: cell as u32, lit: lit as u32, lit_also: lit_also as u32, face, plant, distance });
    });
}

/// The faces of `candidates` seen from any eye within `STEP` blocks in any view turned by up to `TURN` degrees.
pub fn visible(region: &Region, shapes: &Shapes, pose: &Pose, holed: &Holed) -> Vec<Seen> {
    search(Space::new(region, shapes, pose.eye, holed, TODAY), pose)
}

/// `visible` over another reach.
#[cfg(watch_probe)]
pub fn visible_within(region: &Region, shapes: &Shapes, pose: &Pose, holed: &Holed, reach: Reach) -> Vec<Seen> {
    search(Space::new(region, shapes, pose.eye, holed, reach), pose)
}

fn search(space: Space, pose: &Pose) -> Vec<Seen> {
    let region = space.region;
    let candidates = connected(&space);
    let eyes = space.eyes();
    let turns = [0.0, -TURN, TURN];
    let looks: Vec<[V3; 3]> = turns.iter().flat_map(|p| turns.map(|y| basis(pose.yaw + y, (pose.pitch + p).clamp(-90.0, 90.0)))).collect();
    let tan = (HALF_VIEW + SLACK).to_radians().tan();
    let in_view = |d: V3| {
        looks.iter().any(|[f, r, u]| {
            let depth = dot(d, *f) * tan;
            depth > 0.0 && dot(d, *r).abs() <= depth && dot(d, *u).abs() <= depth
        })
    };
    let sees = |eye: V3, face: &Face, points: &[V3; POINTS]| {
        let n = normal(face.side).map(|v| v as f32);
        if face.side < RISING && dot(sub(eye, points[0]), n) <= 0.0 {
            return false;
        }
        points.iter().any(|&p| {
            let d = sub(p, eye);
            (dot(d, d) < CLOSE * CLOSE || in_view(d)) && space.clear(p, eye)
        })
    };
    let part = |part: &[Seen]| {
        let mut last = 0;
        let seen = part.iter().filter(|s| {
            let p = region.position(s.cell as usize);
            let points = samples(std::array::from_fn(|i| (p[i] - region.min[i]) as f32), &s.face);
            // the eye that saw the face before this one most likely sees this one too
            if sees(eyes[last], &s.face, &points) {
                return true;
            }
            let found = (0..eyes.len()).find(|&i| i != last && sees(eyes[i], &s.face, &points));
            last = found.unwrap_or(last);
            found.is_some()
        });
        seen.copied().collect::<Vec<_>>()
    };
    let size = candidates.len().div_ceil(THREADS).max(1);
    std::thread::scope(|scope| {
        let parts: Vec<_> = candidates.chunks(size).map(|c| scope.spawn(|| part(c))).collect();
        parts.into_iter().flat_map(|p| p.join().unwrap_or_default()).collect()
    })
}

/// The open faces that border space joined to the eye's: closed caves drop out before any look is tried.
fn connected(space: &Space) -> Vec<Seen> {
    let region = space.region;
    let mut out = Vec::new();
    let start: [i32; 3] = std::array::from_fn(|i| space.eye[i].floor() as i32 + region.min[i]);
    // 1 entered, 2 its faces are taken
    let mut mark = vec![0u8; region.cells.len()];
    let Some(first) = region.index(start) else { return out };
    mark[first] = 1;
    let mut queue = vec![start];
    let mut take = |p: [i32; 3], i: usize, mark: &mut Vec<u8>| {
        if mark[i] & 2 == 0 {
            mark[i] |= 2;
            collect(space, p, &mut out);
        }
    };
    while let Some(p) = queue.pop() {
        if let Some(i) = region.index(p) {
            take(p, i, &mut mark);
        }
        for side in 0..6 {
            let n = normal(side);
            let q: [i32; 3] = std::array::from_fn(|i| p[i] + n[i]);
            let Some(i) = region.index(q) else { continue };
            if mark[i] & 1 != 0 {
                continue;
            }
            mark[i] |= 1;
            if i32::from(space.solid[i]) < CELL {
                queue.push(q);
            } else {
                take(q, i, &mut mark);
            }
        }
    }
    out
}

/// Light on a cell as the game's default brightness shows it, 0 to 1.
pub fn brightness(sky: u8, block: u8, dark: u8) -> f32 {
    let l = f32::from(block.max(sky.saturating_sub(dark))) / 15.0;
    let f = l / (4.0 - 3.0 * l);
    // half of the way to the gamma curve of the options' middle setting
    0.04 + 0.96 * (0.5 * f + 0.5 * (1.0 - (1.0 - f).powi(4)))
}

fn level(face: &Face, light: f32) -> u8 {
    let shade = if face.shade { [0.5, 1.0, 0.8, 0.8, 0.6, 0.6, 1.0, 1.0][face.side as usize] } else { 1.0 };
    let v = (light * shade).max(1e-3).ln();
    (0..8u8).min_by(|&a, &b| (LEVELS[a as usize].ln() - v).abs().total_cmp(&(LEVELS[b as usize].ln() - v).abs())).unwrap_or(0)
}

/// A colour close to `rgb` shared by a biome border's many shades, so that they do not take a texture each.
fn coarse(rgb: u32) -> u32 {
    const STEP: u32 = 16;
    let part = |s: u32| ((rgb >> s & 255) / STEP * STEP + STEP / 2) << s;
    part(16) | part(8) | part(0)
}

/// Light (sky << 4 | block) of a cell and colour of a cell's tint index, read after the faces are known.
pub trait Paint {
    fn light(&self, cell: u32) -> u8;
    fn tint(&self, cell: u32, index: i32) -> u32;
}

/// The block all of a set's coordinates count from: the one a standing player's feet are in, since the watch stands its eye 1.62 above it until the first `pose`.
/// 0.01 short of the eye's height: `feet + 1.62 - 1.62` may round to just below the floor.
pub fn origin(pose: &Pose) -> [i32; 3] {
    let [x, y, z] = pose.eye;
    [x, y - 1.61, z].map(|v| v.floor() as i32)
}

/// The plane a face lies in and what keeps it from merging with another: side, depth, texture, light, holes, blend; and its rectangle there. Both in 1/16 from `origin`.
type Plane = (u8, i32, Material, u8, bool, u8);
fn lay(region: &Region, s: &Seen, origin: [i32; 3], curve: &[f32], paint: &impl Paint) -> (Plane, [i32; 4]) {
    let p = region.position(s.cell as usize);
    let from: [i32; 3] = std::array::from_fn(|i| (p[i] - origin[i]) * CELL);
    let face = &s.face;
    let [a, b] = plane_axes(face.side);
    let light = curve[s.light(paint) as usize].max(brightness(0, face.glow, 0));
    let material = Material { template: face.template, tint: face.tint.map(|t| coarse(paint.tint(s.cell, t))) };
    let rect = [from[a] + face.rect[0], from[b] + face.rect[1], from[a] + face.rect[2], from[b] + face.rect[3]];
    ((face.side, from[axis(face.side)] + face.depth, material, level(face, light), face.holes, face.blend), rect)
}

fn curve(dark: u8) -> Vec<f32> {
    (0..=255u8).map(|l| brightness(l >> 4, l & 15, dark)).collect()
}

fn record((side, depth, material, light, holes, blend): Plane, r: [i32; 4]) -> Record {
    let at = match side {
        0 | 1 => [r[0], r[1], depth],
        4 | 5 => [depth, r[0], r[1]],
        _ => [r[0], depth, r[1]],
    };
    let direction = [4, 5, 2, 3, 0, 1, 6, 7][side as usize];
    Record { at, direction, holes, light, width: r[2] - r[0], height: r[3] - r[1], material, blend }
}

/// Joins faces of one plane, texture, light and kind into records, `origin` being their zero.
pub fn merge(region: &Region, seen: &[Seen], origin: [i32; 3], dark: u8, paint: &impl Paint) -> Vec<Record> {
    let curve = curve(dark);
    let mut planes: HashMap<Plane, Vec<[i32; 4]>> = HashMap::new();
    let mut out = Vec::new();
    for s in seen {
        let (plane, rect) = lay(region, s, origin, &curve, paint);
        if s.face.side >= RISING {
            out.push(record(plane, rect));
        } else {
            planes.entry(plane).or_default().push(rect);
        }
    }
    for (plane, rects) in planes {
        out.extend(join(rects).into_iter().map(|r| record(plane, r)));
    }
    out
}

/// Rectangles joined along one axis and then the other, in the order that leaves fewer.
fn join(mut rects: Vec<[i32; 4]>) -> Vec<[i32; 4]> {
    rects.sort_unstable();
    rects.dedup();
    let once = |mut r: Vec<[i32; 4]>, along: usize| {
        let across = 1 - along;
        r.sort_unstable_by_key(|r| (r[across], r[across + 2], r[along]));
        let mut out: Vec<[i32; 4]> = Vec::with_capacity(r.len());
        for r in r {
            match out.last_mut() {
                Some(o) if o[across] == r[across] && o[across + 2] == r[across + 2] && o[along + 2] == r[along] && r[along + 2] - o[along] <= LONGEST => o[along + 2] = r[along + 2],
                _ => out.push(r),
            }
        }
        out
    };
    let (a, b) = (once(once(rects.clone(), 0), 1), once(once(rects, 1), 0));
    if a.len() <= b.len() { a } else { b }
}

/// The set within `limit` records: whole if it fits, else cut in the order of `Cut`. `found` are the faces `search` gives for `leaves.first(pose.eye)`;
/// `leaves` takes the radius the set took.
#[allow(clippy::too_many_arguments)]
pub fn within(
    region: &Region,
    shapes: &Shapes,
    found: Vec<Seen>,
    mut search: impl FnMut(&Holed) -> Vec<Seen>,
    pose: &Pose,
    dark: u8,
    paint: &impl Paint,
    limit: impl Into<Limit>,
    leaves: &mut Leaves,
) -> (Vec<Record>, Cut) {
    let Limit { solid, all: limit } = limit.into();
    let zero = origin(pose);
    let mut made: [Option<(Vec<Seen>, Vec<Record>)>; LEAF_RADII.len()] = Default::default();
    let mut found = Some((leaves.first(pose.eye), found));
    let mut make = |i: usize, made: &mut [Option<(Vec<Seen>, Vec<Record>)>; LEAF_RADII.len()]| {
        if made[i].is_none() {
            let seen = found.take_if(|f| f.0 == i).map_or_else(|| search(&leaves.holed(i)), |f| f.1);
            let records = merge(region, &seen, zero, dark, paint);
            made[i] = Some((seen, records));
        }
        made[i].as_ref().map_or(0, |m| m.1.len())
    };
    let step = leaves.choose(solid.min(limit), pose.eye, |i| make(i, &mut made));
    make(step, &mut made);
    let (mut seen, mut records) = made[step].take().unwrap_or_default();
    leaves.take(step, region, shapes, pose.eye);
    let mut cut = Cut { leaves: LEAF_RADII[step], ..Cut::default() };
    if records.len() > limit && region.cells.iter().any(|&c| shapes.models.get(c as usize).is_some_and(|m| m.leaves)) {
        let direct: HashSet<(u32, u8, [i32; 4], i32)> = search(&Holed::NONE).into_iter().map(|s| (s.cell, s.face.side, s.face.rect, s.face.depth)).collect();
        let mut through: Vec<usize> = (0..seen.len()).filter(|&i| !direct.contains(&(seen[i].cell, seen[i].face.side, seen[i].face.rect, seen[i].face.depth))).collect();
        if !through.is_empty() {
            through.sort_by(|&a, &b| seen[b].distance.total_cmp(&seen[a].distance).then_with(|| a.cmp(&b)));
            let drop_n = |k: usize| {
                let mut dropped = vec![false; seen.len()];
                for &i in &through[..k] {
                    dropped[i] = true;
                }
                let kept: Vec<Seen> = seen.iter().enumerate().filter(|&(i, _)| !dropped[i]).map(|(_, &s)| s).collect();
                let recs = merge(region, &kept, zero, dark, paint);
                (kept, recs)
            };
            let mut best = drop_n(through.len());
            if best.1.len() > limit {
                cut.behind_leaves = through.len();
                (seen, records) = best;
            } else {
                let (mut lo, mut hi) = (1, through.len());
                while lo < hi {
                    let mid = (lo + hi) / 2;
                    let trial = drop_n(mid);
                    if trial.1.len() <= limit {
                        best = trial;
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                cut.behind_leaves = hi;
                (seen, records) = best;
            }
        }
    }
    if records.len() > limit {
        // plants are never merged: each left out is one record less
        let over = records.len() - limit;
        let mut far: Vec<f32> = seen.iter().filter(|s| s.plant).map(|s| s.distance).collect();
        far.sort_by(|a, b| b.total_cmp(a));
        if let Some(&edge) = far.get(over.min(far.len()).wrapping_sub(1)) {
            let before = seen.len();
            seen.retain(|s| !s.plant || s.distance < edge);
            cut.plants = before - seen.len();
            records = merge(region, &seen, zero, dark, paint);
        }
    }
    while records.len() > limit && cut.radius > NEAR_RADIUS {
        cut.radius -= 1.0;
        seen.retain(|s| s.distance <= cut.radius);
        records = merge(region, &seen, zero, dark, paint);
    }
    if records.len() > limit {
        cut.records = records.len() - limit;
        let eye: V3 = std::array::from_fn(|i| (pose.eye[[0, 2, 1][i]] - f64::from(zero[[0, 2, 1][i]])) as f32 * CELL as f32);
        let far = |r: &Record| {
            let d = sub(r.at.map(|v| v as f32), eye);
            dot(d, d)
        };
        records.sort_by(|a, b| far(a).total_cmp(&far(b)));
        records.truncate(limit);
    }
    (records, cut)
}
