//! Draws records as the watch does, slowly and exactly: a ray per pixel, the nearest face wins.
use crate::faces::{HALF_VIEW, basis};
use crate::scene::Pose;

pub const SIDE: usize = 240;

/// A 12-byte record read back; `texture` is its slot, or any number of a longer list.
#[derive(Clone, Copy)]
pub struct Flat {
    at: [f32; 3],
    direction: u8,
    holes: bool,
    light: usize,
    size: [f32; 2],
    texture: usize,
    offset: [usize; 2],
}

impl Flat {
    pub fn read(b: &[u8; 12]) -> Self {
        let i = |k: usize| f32::from(i16::from_le_bytes([b[k], b[k + 1]]));
        Self {
            at: [i(0), i(2), i(4)],
            direction: b[6] & 7,
            holes: b[6] & 8 != 0,
            light: usize::from(b[6] >> 4 & 7),
            size: [f32::from(b[7]), f32::from(b[8])],
            texture: b[9].into(),
            offset: [usize::from(b[10] & 15), usize::from(b[10] >> 4)],
        }
    }
    pub fn with_texture(self, texture: usize) -> Self {
        Self { texture, ..self }
    }
}

pub struct Picture {
    pub rgb: Vec<u8>,
    /// Along the look, 1/16 block; infinite where nothing was drawn.
    pub depth: Vec<f32>,
    /// The record drawn and the texel of its texture, u + 16 v.
    pub hit: Vec<(u32, u8)>,
}

/// `origin`: the block the records count from. `textures`: 256 palette indices each. `levels`: 8 palettes of RGB565.
pub fn draw(records: &[Flat], textures: &[[u8; 256]], levels: &[[u16; 256]; 8], origin: [i32; 3], pose: &Pose) -> Picture {
    draw_view(records, textures, levels, origin, pose, (SIDE, HALF_VIEW))
}

/// `view`: the picture's side and half its angle, degrees.
pub fn draw_view(records: &[Flat], textures: &[[u8; 256]], levels: &[[u16; 256]; 8], origin: [i32; 3], pose: &Pose, view: (usize, f32)) -> Picture {
    draw_near(records, textures, levels, origin, pose, view, 0.0)
}

/// `draw_view` with a near plane `near` blocks ahead: nothing closer along the look is drawn.
pub fn draw_near(records: &[Flat], textures: &[[u8; 256]], levels: &[[u16; 256]; 8], origin: [i32; 3], pose: &Pose, (side, half_view): (usize, f32), near: f32) -> Picture {
    let swap = |v: [f32; 3]| [v[0], v[2], v[1]];
    let eye = swap(std::array::from_fn(|i| ((pose.eye[i] - f64::from(origin[i])) * 16.0) as f32));
    let [f, r, u] = basis(pose.yaw, pose.pitch).map(swap);
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let (half, tan) = (side as f32 / 2.0, half_view.to_radians().tan());
    let mut out = Picture { rgb: [120, 170, 255].repeat(side * side), depth: vec![f32::INFINITY; side * side], hit: vec![(u32::MAX, 0); side * side] };
    for (number, q) in records.iter().enumerate() {
        // u and v axes, and for a diagonal how y goes with x
        let (axis, a, b, slope) = match q.direction {
            0 | 1 => (0, 1, 2, 0.0),
            2 | 3 => (1, 0, 2, 0.0),
            4 | 5 => (2, 0, 1, 0.0),
            6 => (1, 0, 2, 1.0),
            _ => (1, 0, 2, -1.0),
        };
        let toward = eye[axis] - q.at[axis];
        if q.direction < 6 && (toward == 0.0 || (toward > 0.0) != (q.direction % 2 == 1)) {
            continue;
        }
        let (mut lo, mut hi, mut behind) = ([f32::MAX; 2], [f32::MIN; 2], 0);
        for k in 0..4 {
            let (du, dv) = (if k & 1 == 0 { 0.0 } else { q.size[0] }, if k & 2 == 0 { 0.0 } else { q.size[1] });
            let mut p = q.at;
            p[a] += du;
            p[b] += dv;
            p[axis] += slope * du;
            let d = std::array::from_fn(|i| p[i] - eye[i]);
            let depth = dot(d, f);
            if depth < 0.5 {
                behind += 1;
                continue;
            }
            let at = [half + dot(d, r) / depth / tan * half, half - dot(d, u) / depth / tan * half];
            for i in 0..2 {
                (lo[i], hi[i]) = (lo[i].min(at[i]), hi[i].max(at[i]));
            }
        }
        if behind == 4 {
            continue;
        }
        if behind > 0 {
            (lo, hi) = ([0.0; 2], [side as f32; 2]);
        }
        let range = |i: usize| (lo[i].floor().max(0.0) as usize)..(hi[i].ceil().clamp(0.0, side as f32) as usize);
        for y in range(1) {
            for x in range(0) {
                let (sx, sy) = ((x as f32 + 0.5 - half) / half * tan, (half - y as f32 - 0.5) / half * tan);
                let ray: [f32; 3] = std::array::from_fn(|i| f[i] + r[i] * sx + u[i] * sy);
                // the plane: p[axis] - slope * p[a] = const
                let t = (q.at[axis] - slope * q.at[a] - eye[axis] + slope * eye[a]) / (ray[axis] - slope * ray[a]);
                let i = y * side + x;
                if !(t > 0.0 && t >= near * 16.0 && t < out.depth[i]) {
                    continue;
                }
                let (pu, pv) = (eye[a] + ray[a] * t - q.at[a], eye[b] + ray[b] * t - q.at[b]);
                if pu < 0.0 || pv < 0.0 || pu >= q.size[0] || pv >= q.size[1] {
                    continue;
                }
                let texel = (pu as usize + q.offset[0]) % 16 + (pv as usize + q.offset[1]) % 16 * 16;
                let index = textures[q.texture][texel];
                if q.holes && index == 0 {
                    continue;
                }
                let c = levels[q.light][usize::from(index)];
                out.depth[i] = t;
                out.hit[i] = (number as u32, texel as u8);
                out.rgb[i * 3..i * 3 + 3].copy_from_slice(&[(c >> 11 << 3) as u8, (c >> 5 << 2) as u8, (c << 3) as u8]);
            }
        }
    }
    out
}

/// Pixels where `whole` shows something nearer than `set` does.
pub fn holes(set: &Picture, whole: &Picture) -> usize {
    const SAME: f32 = 0.5;
    set.depth.iter().zip(&whole.depth).filter(|(s, w)| **s > **w + SAME).count()
}
