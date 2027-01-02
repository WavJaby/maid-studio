//! The sky picture's eye ahead of the player: where they will be when the picture shows on the watch. No game: the eyes and the blocks are handed in.
//! The walk's level velocity only: a jump's or a step's height speed is over before the picture shows, and carried on it doubles the error.
use crate::scene::{Region, UNKNOWN};
use crate::shapes::{RISING, Shapes, axis, plane_axes};
use std::collections::VecDeque;
use std::time::Duration;

/// Seconds ahead until enough faces were answered, and the default of the fixed setting (0 = off).
pub const LEAD: f64 = 0.5;
/// Automatic: the delay from fixing a face's eye to its `shown`, plus what the picture then stays on the screen. From the replay of a walk without
/// a lead: the best lead was 0.6 s (0.5 to 0.75 within 0.15 px) where pose to `shown` took 0.45 s, so the screen time counts for about 0.15 s;
/// a little less here, the curve being flat and an eye short of the best one nearer the player after a turn or a stop.
pub const HOLD: f64 = 0.1;
/// Bounds of the automatic lead: a stalled link must not put the eye blocks ahead, nor a fast one leave the screen time out.
pub const LEAST: f64 = 0.2;
pub const MOST: f64 = 0.75;
/// The last answers the median is over, and how many it takes to say anything.
const SAMPLES: usize = 8;
const ENOUGH: usize = 5;
/// Client ticks the velocity is taken over.
const SPAN: usize = 4;
/// A level step longer than this in one tick is no walk but a teleport (creative sprint flight is about 1.1).
const JUMP: f64 = 1.25;
/// Kept from a block's shape: a capture's eye is never in one, nor near enough to see into it.
pub const CLEAR: f64 = 0.25;

/// The delays of the last answered faces. A round on the wire is one face, so its own `shown` is the round's.
#[derive(Default)]
pub struct Delays(VecDeque<Duration>);

impl Delays {
    pub fn add(&mut self, delay: Duration) {
        self.0.push_back(delay);
        if self.0.len() > SAMPLES {
            self.0.pop_front();
        }
    }
    /// The median, so that one lost second does not move it.
    pub fn median(&self) -> Option<Duration> {
        let mut all: Vec<Duration> = self.0.iter().copied().collect();
        all.sort_unstable();
        (all.len() >= ENOUGH).then(|| (all[(all.len() - 1) / 2] + all[all.len() / 2]) / 2)
    }
    pub fn lead(&self) -> f64 {
        self.median().map_or(LEAD, |m| (m.as_secs_f64() + HOLD).clamp(LEAST, MOST))
    }
}

/// The eyes of the last `SPAN + 1` ticks.
#[derive(Default)]
pub struct Trail(VecDeque<[f64; 3]>);

impl Trail {
    /// After a view set by the game: what moved the player before says nothing now.
    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// This tick's eye in, once a tick; how far the level walk carries it in `lead` seconds. Zero until `SPAN` ticks are known, across a jump,
    /// and unless the last two steps moved (`still` = the longest step that is standing): a stop is at the true eye at once, and a single move is no walk.
    pub fn ahead(&mut self, eye: [f64; 3], lead: f64, still: f64) -> [f64; 3] {
        self.0.push_back(eye);
        if self.0.len() > SPAN + 1 {
            self.0.pop_front();
        }
        let step = |i: usize| (self.0[i + 1][0] - self.0[i][0]).hypot(self.0[i + 1][2] - self.0[i][2]);
        if lead <= 0.0 || self.0.len() <= SPAN || (0..SPAN).any(|i| step(i) > JUMP) || (SPAN - 2..SPAN).any(|i| step(i) <= still) {
            return [0.0; 3];
        }
        let ticks = lead * 20.0 / SPAN as f64;
        [(eye[0] - self.0[0][0]) * ticks, 0.0, (eye[2] - self.0[0][2]) * ticks]
    }
}

/// The corners of the box around a cell's shape, in blocks of the cell. Crossed planes (plants) and fluids stop no one; an unknown cell is whole.
fn shape(shapes: &Shapes, state: u16) -> Option<[[f64; 3]; 2]> {
    if state == UNKNOWN {
        return Some([[0.0; 3], [1.0; 3]]);
    }
    let mut corners = [[f64::INFINITY; 3], [f64::NEG_INFINITY; 3]];
    for face in shapes.models.get(usize::from(state))?.faces.iter().filter(|f| f.side < RISING) {
        let [a, b] = plane_axes(face.side);
        let [a0, b0, a1, b1] = face.rect;
        for (i, values) in [(a, [a0, a1]), (b, [b0, b1]), (axis(face.side), [face.depth; 2])] {
            corners[0][i] = corners[0][i].min(f64::from(values[0]) / 16.0);
            corners[1][i] = corners[1][i].max(f64::from(values[1]) / 16.0);
        }
    }
    (corners[0][0] <= corners[1][0]).then_some(corners)
}

/// The part of the way `from` + t x `d` at which it enters the box `low`..`high`, if it does within 0..1.
fn enters(from: [f64; 3], d: [f64; 3], low: [f64; 3], high: [f64; 3]) -> Option<f64> {
    let (mut first, mut last) = (0.0f64, 1.0f64);
    for i in 0..3 {
        if d[i] == 0.0 {
            if from[i] <= low[i] || from[i] >= high[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((low[i] - from[i]) / d[i], (high[i] - from[i]) / d[i]);
        (first, last) = (first.max(a.min(b)), last.min(a.max(b)));
    }
    (first < last).then_some(first)
}

/// `from` moved toward `to`, stopped `CLEAR` short of the first block shape on the way. Already nearer one than that, no nearer than now.
pub fn stop(region: &Region, shapes: &Shapes, from: [f64; 3], to: [f64; 3]) -> [f64; 3] {
    let d: [f64; 3] = std::array::from_fn(|i| to[i] - from[i]);
    let low: [i32; 3] = std::array::from_fn(|i| (from[i].min(to[i]) - CLEAR).floor() as i32);
    let high: [i32; 3] = std::array::from_fn(|i| (from[i].max(to[i]) + CLEAR).floor() as i32);
    let mut part = 1.0f64;
    for x in low[0]..=high[0] {
        for y in low[1]..=high[1] {
            for z in low[2]..=high[2] {
                let cell = [x, y, z];
                let Some([a, b]) = shape(shapes, region.get(cell)) else { continue };
                let (a, b): ([f64; 3], [f64; 3]) = (std::array::from_fn(|i| f64::from(cell[i]) + a[i]), std::array::from_fn(|i| f64::from(cell[i]) + b[i]));
                let gap = (0..3).map(|i| (a[i] - from[i]).max(from[i] - b[i])).fold(0.0f64, f64::max);
                let keep = (gap - 1e-9).clamp(0.0, CLEAR);
                if let Some(t) = enters(from, d, a.map(|v| v - keep), b.map(|v| v + keep)) {
                    part = part.min(t);
                }
            }
        }
    }
    std::array::from_fn(|i| from[i] + d[i] * part)
}
