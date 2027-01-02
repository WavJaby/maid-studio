//! One face set from the world as it is: find, ask the game for light and colours of what was found, merge, give out texture slots.
use crate::faces::{self, Cut, Leaves, Limit, Material, Paint, Record, Seen};
use crate::scene::{Pose, Region, Sprite};
use crate::shapes::Shapes;
use crate::textures::{Assigned, Palette, Slots, compose};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;

/// The world a set is made from. Cheap to hand to a thread.
#[derive(Clone)]
pub struct View {
    pub region: Arc<Region>,
    pub shapes: Arc<Shapes>,
    pub sprites: Arc<Vec<Sprite>>,
    pub pose: Pose,
    pub dark: u8,
}

/// The faces seen, before light and colour are known.
pub struct Found {
    pub seen: Vec<Seen>,
    pub ms: f64,
}

/// The search `finish` starts from, under the widest leaf radius the set may take.
pub fn find(view: &View, leaves: &Leaves) -> Found {
    let start = Instant::now();
    let seen = faces::visible(&view.region, &view.shapes, &view.pose, &leaves.holed(leaves.first(view.pose.eye)));
    Found { seen, ms: ms(start) }
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

/// Light and colours of the cells a set asked for.
#[derive(Default)]
pub struct Paints {
    pub light: HashMap<u32, u8>,
    pub tints: HashMap<(u32, i32), u32>,
}

impl Found {
    /// The cells whose light and the (cell, tint index) pairs whose colour the set needs, each once.
    pub fn wants(&self) -> (Vec<u32>, Vec<(u32, i32)>) {
        let mut lit: Vec<u32> = self.seen.iter().flat_map(|s| [s.lit, s.lit_also]).collect();
        let mut tinted: Vec<(u32, i32)> = self.seen.iter().filter_map(|s| Some((s.cell, s.face.tint?))).collect();
        lit.sort_unstable();
        lit.dedup();
        tinted.sort_unstable();
        tinted.dedup();
        (lit, tinted)
    }
}

impl Paint for Paints {
    fn light(&self, cell: u32) -> u8 {
        self.light.get(&cell).copied().unwrap_or(0)
    }
    fn tint(&self, cell: u32, index: i32) -> u32 {
        self.tints.get(&(cell, index)).copied().unwrap_or(0xff_ffff)
    }
}

pub struct Set {
    pub origin: [i32; 3],
    pub records: Vec<Record>,
    pub textures: Assigned,
    pub cut: Cut,
    /// Block faces seen, before merging.
    pub seen: usize,
    pub times: Times,
}

/// Milliseconds by part. `again` = the searches under smaller leaf radii, only when the limit asks for them.
#[derive(Clone, Copy, Debug, Default)]
pub struct Times {
    pub find: f64,
    pub again: f64,
    pub merge: f64,
    pub textures: f64,
}

impl Set {
    pub fn holed(&self) -> usize {
        self.records.iter().filter(|r| r.holes).count()
    }
}

impl Times {
    pub fn total(&self) -> f64 {
        self.find + self.again + self.merge + self.textures
    }
}

#[allow(clippy::too_many_arguments)]
pub fn finish(view: &View, found: Found, paint: &impl Paint, palette: &Palette, slots: &mut Slots, limit: impl Into<Limit>, leaves: &mut Leaves) -> Set {
    let start = Instant::now();
    let (seen, mut again) = (found.seen.len(), 0.0);
    let search = |holed: &faces::Holed| {
        let start = Instant::now();
        let seen = faces::visible(&view.region, &view.shapes, &view.pose, holed);
        again += ms(start);
        seen
    };
    let (records, cut) = faces::within(&view.region, &view.shapes, found.seen, search, &view.pose, view.dark, paint, limit, leaves);
    let merge = ms(start) - again;
    let start = Instant::now();
    let textures = slots.assign(records.iter().map(|r| r.material), |m: Material| {
        compose(&view.shapes.templates[m.template as usize], &view.sprites, m.tint).map(|t| t.map_or(crate::textures::HOLE, |c| palette.index(c)))
    });
    let times = Times { find: found.ms, again, merge, textures: ms(start) };
    Set { origin: faces::origin(&view.pose), records, textures, cut, seen, times }
}

/// Up to `cap` maximally-spread tints in RGB space so rare hues (water among many greens) are never skipped.
fn spread_tints(tints: &[u32], cap: usize) -> Vec<u32> {
    let mut all: Vec<u32> = tints.to_vec();
    all.sort_unstable();
    all.dedup();
    if all.len() <= cap {
        return all;
    }
    let rgb = |c: u32| [(c >> 16 & 255) as i32, (c >> 8 & 255) as i32, (c & 255) as i32];
    let dist = |a: u32, b: u32| {
        let (a, b) = (rgb(a), rgb(b));
        let d = |i: usize| a[i] - b[i];
        2 * d(0) * d(0) + 4 * d(1) * d(1) + 3 * d(2) * d(2)
    };
    let mut picked = vec![all[0]];
    while picked.len() < cap {
        let Some(&next) = all.iter().max_by_key(|&&c| picked.iter().map(|&p| dist(c, p)).min().unwrap_or(0)) else { break };
        if picked.contains(&next) {
            break;
        }
        picked.push(next);
    }
    picked
}

/// The session's palette: every block texture, those of the states around the player counted `NEARBY` times, in the colours given.
pub fn palette(shapes: &Shapes, sprites: &[Sprite], tints: &[u32]) -> Palette {
    const NEARBY: u32 = 96;
    const TINTS: usize = 8;
    let picked = spread_tints(tints, TINTS);
    let texels = |s: &Sprite| s.rgba.chunks_exact(4).filter(|p| p[3] > 25).map(|p| [p[0], p[1], p[2]]).collect::<Vec<_>>();
    let mut all: Vec<([u8; 3], u32)> = sprites.iter().flat_map(texels).map(|c| (c, 1)).collect();
    for t in &shapes.templates {
        let colours: &[u32] = if t.layers.iter().any(|l| l.tinted) { &picked } else { &[0xff_ffff] };
        for &tint in colours {
            all.extend(compose(t, sprites, Some(tint)).into_iter().flatten().map(|c| (c, NEARBY)));
        }
    }
    Palette::new(all)
}
