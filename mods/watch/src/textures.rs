//! Textures of a set: one palette for the session in 8 brightnesses, and 256 slots of 16 x 16 palette indices.
use crate::faces::{LEVELS, Material};
use crate::scene::Sprite;
use crate::shapes::{Template, UV};
use std::collections::HashMap;

pub const EDGE: usize = 16;
/// Palette index of a hole.
pub const HOLE: u8 = 0;
pub type Rgb = [u8; 3];

/// The 256 texels of a template in a colour, u + 16 v along the face's axes; None = hole.
pub fn compose(template: &Template, sprites: &[Sprite], tint: Option<u32>) -> [Option<Rgb>; EDGE * EDGE] {
    let mut out = [template.flat; EDGE * EDGE];
    for layer in &template.layers {
        let Some(sprite) = sprites.get(layer.sprite as usize).filter(|s| s.edge > 0) else { continue };
        let colour = tint.filter(|_| layer.tinted).unwrap_or(0xff_ffff);
        let edge = sprite.edge as usize;
        // a finer pack: the mean of the texels under one of ours
        let fine = (edge / EDGE).max(1);
        let uv = layer.uv.map(|v| v as f32 / UV);
        for (i, texel) in out.iter_mut().enumerate() {
            let (mut sum, mut hits) = ([0u32; 3], 0u32);
            for k in 0..fine * fine {
                let at = |cell: usize, sub: usize| (cell as f32 + (sub as f32 + 0.5) / fine as f32) / EDGE as f32;
                let (a, b) = (at(i % EDGE, k % fine), at(i / EDGE, k / fine));
                let pixel = |v: f32| ((v.rem_euclid(1.0) * edge as f32) as usize).min(edge - 1);
                let (x, y) = (pixel(uv[0] + a * uv[2] + b * uv[4]), pixel(uv[1] + a * uv[3] + b * uv[5]));
                let at = (y * edge + x) * 4;
                if let Some(&[r, g, b, a]) = sprite.rgba.get(at..at + 4).and_then(|p| p.first_chunk::<4>())
                    && a > 25
                {
                    hits += 1;
                    for (s, v) in sum.iter_mut().zip([r, g, b]) {
                        *s += u32::from(v);
                    }
                }
            }
            if hits * 2 >= (fine * fine) as u32 {
                *texel = Some(std::array::from_fn(|c| (sum[c] / hits * (colour >> (16 - 8 * c) & 255) / 255) as u8));
            }
        }
    }
    if template.filled {
        // the shade between the leaves
        let known: Vec<Rgb> = out.iter().flatten().copied().collect();
        let mean: Rgb = std::array::from_fn(|c| (known.iter().map(|p| u32::from(p[c])).sum::<u32>() * 3 / 5 / known.len().max(1) as u32) as u8);
        for t in &mut out {
            t.get_or_insert(mean);
        }
    }
    out
}

/// 255 colours (index 0 is the hole) and the nearest one to any colour.
pub struct Palette {
    pub colours: [Rgb; 256],
    nearest: Vec<u8>,
}

fn key(c: Rgb) -> usize {
    usize::from(c[0] >> 3) << 10 | usize::from(c[1] >> 3) << 5 | usize::from(c[2] >> 3)
}
fn distance(a: Rgb, b: Rgb) -> i32 {
    let d = |i: usize| i32::from(a[i]) - i32::from(b[i]);
    2 * d(0) * d(0) + 4 * d(1) * d(1) + 3 * d(2) * d(2)
}

impl Palette {
    /// Median cut over colours with how much each counts, then a few rounds that move each colour to the middle of those nearest to it.
    pub fn new(colours: impl IntoIterator<Item = (Rgb, u32)>) -> Self {
        const ROUNDS: usize = 12;
        let mut sums = vec![[0u64; 4]; 1 << 15];
        for (c, weight) in colours {
            let sum = &mut sums[key(c)];
            for (s, v) in sum.iter_mut().zip([c[0], c[1], c[2], 1]) {
                *s += u64::from(v) * u64::from(weight);
            }
        }
        let middle = |k: usize| -> Rgb { [10, 5, 0].map(|s| ((k >> s & 31) << 3 | 4) as u8) };
        // the root of the count: a texture seen once in the world still gets its colours
        let all: Vec<(Rgb, u64)> = sums.iter().filter(|s| s[3] > 0).map(|s| (std::array::from_fn(|i| (s[i] / s[3]) as u8), s[3].isqrt().max(1))).collect();
        let spread = |part: &[(Rgb, u64)]| -> (u64, usize) {
            let axis = |i: usize| {
                let (lo, hi) = part.iter().fold((255, 0), |(lo, hi), (c, _)| (c[i].min(lo), c[i].max(hi)));
                u64::from(hi.saturating_sub(lo))
            };
            let widest = (0..3).max_by_key(|&i| axis(i)).unwrap_or(0);
            // a wide box of rare colours and a narrow one of common colours both deserve a cut
            (part.iter().map(|p| p.1).sum::<u64>() * axis(widest) * axis(widest), widest)
        };
        let mut boxes = vec![all.clone()];
        while boxes.len() < 255 {
            let Some((at, axis)) = boxes.iter().enumerate().filter(|(_, b)| b.len() > 1).map(|(i, b)| (i, spread(b))).max_by_key(|(_, s)| s.0).map(|(i, s)| (i, s.1)) else { break };
            let mut part = boxes.swap_remove(at);
            part.sort_by_key(|p| p.0[axis]);
            let half = part.iter().map(|p| p.1).sum::<u64>() / 2;
            let mut run = 0;
            let cut = part.iter().position(|p| {
                run += p.1;
                run > half
            });
            let rest = part.split_off(cut.unwrap_or(0).clamp(1, part.len() - 1));
            boxes.extend([part, rest]);
        }
        let mut colours = [[0; 3]; 256];
        for (c, b) in colours[1..].iter_mut().zip(&boxes) {
            let n = b.iter().map(|p| p.1).sum::<u64>().max(1);
            *c = std::array::from_fn(|i| (b.iter().map(|p| u64::from(p.0[i]) * p.1).sum::<u64>() / n) as u8);
        }
        let used = boxes.len().max(1);
        let near = |colours: &[Rgb; 256], c: Rgb| (1..=used).min_by_key(|&i| distance(colours[i], c)).unwrap_or(1);
        for _ in 0..ROUNDS {
            let mut sums = [[0u64; 4]; 256];
            for &(c, n) in &all {
                for (s, v) in sums[near(&colours, c)].iter_mut().zip([c[0], c[1], c[2], 1]) {
                    *s += u64::from(v) * n;
                }
            }
            for (c, s) in colours.iter_mut().zip(&sums).filter(|(_, s)| s[3] > 0) {
                *c = std::array::from_fn(|i| ((s[i] + s[3] / 2) / s[3]) as u8);
            }
        }
        let nearest = (0..1 << 15).map(|k| near(&colours, middle(k)) as u8).collect();
        Self { colours, nearest }
    }

    pub fn index(&self, c: Rgb) -> u8 {
        self.nearest[key(c)]
    }

    /// The `world` message's palettes: each brightness, 256 RGB565, rounded to the nearest representable value and clamped.
    pub fn levels(&self) -> [[u16; 256]; 8] {
        LEVELS.map(|l| {
            self.colours.map(|c| {
                let q = |v: u8, max: u16| ((f32::from(v) * l * f32::from(max) / 255.0).round() as u16).min(max);
                q(c[0], 31) << 11 | q(c[1], 63) << 5 | q(c[2], 31)
            })
        })
    }
}

pub type Slot = [u8; EDGE * EDGE];

/// Which texture each slot holds. A slot of the set being shown or sent is never given away.
#[derive(Default)]
pub struct Slots {
    held: HashMap<Material, u8>,
    /// Per slot the number of the last set that used it.
    used: Vec<u64>,
    set: u64,
}

/// What a set needs sent before it.
#[derive(Default)]
pub struct Assigned {
    pub slots: HashMap<Material, u8>,
    pub new: Vec<(u8, Slot)>,
    /// Textures past the last free slot; they show the same picture in another colour, or any.
    pub short: usize,
}

impl Slots {
    /// Slots for the materials of the next set; `texels` makes the picture of one not held yet.
    pub fn assign(&mut self, wanted: impl IntoIterator<Item = Material>, mut texels: impl FnMut(Material) -> Slot) -> Assigned {
        self.set += 1;
        let mut out = Assigned::default();
        let mut missing = Vec::new();
        for m in wanted {
            match self.held.get(&m) {
                Some(&slot) => {
                    self.used[slot as usize] = self.set;
                    out.slots.insert(m, slot);
                }
                None => missing.push(m),
            }
        }
        missing.sort_unstable();
        missing.dedup();
        for m in missing {
            // the set before this one may still be on the watch
            let free = if self.used.len() < 256 {
                self.used.push(0);
                Some(self.used.len() - 1)
            } else {
                (0..256).filter(|&i| self.used[i] + 1 < self.set).min_by_key(|&i| self.used[i])
            };
            let Some(slot) = free else {
                out.short += 1;
                let stand_in = self.held.iter().filter(|(h, _)| h.template == m.template).chain(self.held.iter()).map(|(_, s)| *s).next();
                out.slots.insert(m, stand_in.unwrap_or(0));
                continue;
            };
            self.held.retain(|_, s| *s as usize != slot);
            self.held.insert(m, slot as u8);
            self.used[slot] = self.set;
            out.slots.insert(m, slot as u8);
            out.new.push((slot as u8, texels(m)));
        }
        out
    }
}
