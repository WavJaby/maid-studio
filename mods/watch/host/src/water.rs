//! W2m's host side over recorded walks and their dumps (gate/w2m.sh): `mark` puts water and stained glass into a recording, `behind` says why blended pixels
//! have no face behind them, `near` what leaving the near blocks out of the sky picture changes on the pixels no face covers.
use std::collections::{HashMap, HashSet};
use crate::candidates::{Kinds, part, part_of};
use crate::draw::{Flat, Picture, draw_near};
use crate::faces::{self, Holed, LIMIT, Leaves, Material, Reach, Record, basis, exposed, exposed_within, merge, origin, within};
use crate::report::World;
use crate::ring_sweep::{eye_of, records_of, write_rec};
use crate::scene::{Pose, Scene, Sprite};
use crate::textures::{HOLE, Rgb, Slots, compose};
use crate::{set, wire};

const TO_WATCH: u8 = 0;
const FROM_WATCH: u8 = 1;

/// The palette a `world` message carries, its brightest level.
fn palette_of(body: &[u8]) -> Vec<Rgb> {
    (0..256)
        .map(|i| {
            let c = u16::from_le_bytes([body[37 + 2 * i], body[38 + 2 * i]]);
            [((c >> 11) << 3) as u8, ((c >> 5 & 63) << 2) as u8, ((c & 31) << 3) as u8]
        })
        .collect()
}

fn nearest(palette: &[Rgb], c: Rgb) -> u8 {
    (1..256).min_by_key(|&i| (0..3).map(|k| (i32::from(palette[i][k]) - i32::from(c[k])).pow(2)).sum::<i32>()).expect("colour") as u8
}

/// A look of an `input`, game degrees.
fn look_of(body: &[u8]) -> (f32, f32) {
    let at = |i: usize| f32::from(i16::from_le_bytes([body[i], body[i + 1]])) / 64.0;
    ((at(43) - 90.0 + 180.0).rem_euclid(360.0) - 180.0, -at(45))
}

/// `REC SCENE OUT`: the recording with each face set made again from the dump, water and stained glass marked (bit 0 of a record's `reserved`) and what
/// lies behind them sent, within 1,500 records; textures follow the new sets. Poses and sky rounds stay as recorded.
pub fn mark(input: &str, scene: &str, out: &str) {
    let w = World::read(scene);
    let kinds = &w.kinds;
    let (mut made, mut slots, mut leaves) = (Vec::new(), Slots::default(), Leaves::default());
    let (mut eye, mut look, mut palette) = (None, None, Vec::new());
    let (mut counts, mut marked, mut kept) = (Vec::new(), Vec::new(), 0);
    for (ms, kind, body) in records_of(input) {
        if kind == FROM_WATCH && body[32] == wire::INPUT {
            look = Some(look_of(&body));
        }
        if kind != TO_WATCH {
            made.push((ms, kind, body));
            continue;
        }
        match body[32] {
            wire::WORLD => {
                (palette, slots, leaves) = (palette_of(&body), Slots::default(), Leaves::default());
                made.push((ms, kind, body));
            }
            // the new sets bring their own
            wire::TEXTURES => {}
            wire::FACES => {
                let (Some(eye), Some((yaw, pitch))) = (eye, look) else {
                    kept += 1;
                    continue;
                };
                let pose = Pose { eye, yaw, pitch };
                let place = part(&w.scene, eye);
                let search = |holed: &crate::faces::Holed| kinds.seen_through(&place.region, &pose, holed);
                let found = search(&leaves.holed(leaves.first()));
                let (records, _) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
                let assigned = slots.assign(records.iter().map(|r| r.material), |m: Material| {
                    compose(&kinds.shapes.templates[m.template as usize], &w.scene.sprites, m.tint).map(|t| t.map_or(HOLE, |c| nearest(&palette, c)))
                });
                for chunk in assigned.new.chunks(31) {
                    made.push((ms, TO_WATCH, wire::textures(chunk)));
                }
                let id = u32::from_le_bytes([body[33], body[34], body[35], body[36]]);
                let mut message = wire::faces(id, origin(&pose), records.iter().map(|r| (*r, assigned.slots[&r.material])));
                let mut water = 0;
                for (r, bytes) in records.iter().zip(message[51..].chunks_exact_mut(12)) {
                    bytes[11] = u8::from(kinds.blend.contains(&r.material.template));
                    water += usize::from(bytes[11]);
                }
                counts.push(records.len());
                marked.push(water);
                made.push((ms, TO_WATCH, message));
            }
            kind_ => {
                if kind_ == wire::POSE {
                    eye = Some(eye_of(&body, 41));
                }
                made.push((ms, kind, body));
            }
        }
    }
    write_rec(out, &made);
    let median = |v: &[usize]| {
        let mut v = v.to_vec();
        v.sort_unstable();
        (v.get(v.len() / 2).copied().unwrap_or(0), v.first().copied().unwrap_or(0), v.last().copied().unwrap_or(0))
    };
    let (r, m) = (median(&counts), median(&marked));
    println!("REC {out} sets={} dropped_before_a_pose={kept} records_median/least/most={}/{}/{} blend_marked={}/{}/{}", counts.len(), r.0, r.1, r.2, m.0, m.1, m.2);
}

const SIDE: usize = 240;
const HALF: f32 = 35.0;
/// The watch's sky box: half side about the picture's eye, blocks (vox_raster.c#vox_background_cube).
const BOX: f64 = 48.0;
/// Game yaw and pitch of the six faces, in the wire's order (camera.rs#FACES).
const FACES: [[f32; 2]; 6] = [[-90.0, 0.0], [0.0, 0.0], [90.0, 0.0], [180.0, 0.0], [-90.0, -90.0], [-90.0, 90.0]];
/// Side of the host's picture of one face.
const FACE: usize = 172;

/// Records as the drawer takes them, their textures only holes or not: enough for what is where.
fn flats(kinds: &Kinds, sprites: &[Sprite], records: &[Record]) -> (Vec<Flat>, Vec<[u8; 256]>) {
    let (mut ids, mut textures) = (HashMap::new(), Vec::new());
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

fn shot(flats: &(Vec<Flat>, Vec<[u8; 256]>), zero: [i32; 3], pose: &Pose, view: (usize, f32), near: f32) -> Picture {
    draw_near(&flats.0, &flats.1, &[[0xffff; 256]; 8], zero, pose, view, near)
}

/// The ray of pixel `i` of a view, game axes, one block forward.
fn ray(pose: &Pose, i: usize) -> [f64; 3] {
    let [f, r, u] = basis(pose.yaw, pose.pitch);
    let (half, tan) = (SIDE as f32 / 2.0, HALF.to_radians().tan());
    let (x, y) = ((i % SIDE) as f32 + 0.5, (i / SIDE) as f32 + 0.5);
    let (sx, sy) = ((x - half) / half * tan, (half - y) / half * tan);
    std::array::from_fn(|k| f64::from(f[k] + r[k] * sx + u[k] * sy))
}

/// Where the ray of a pixel ends, blocks; None: sky.
fn point(picture: &Picture, pose: &Pose, i: usize) -> Option<[f64; 3]> {
    let t = f64::from(picture.depth[i]) / 16.0;
    t.is_finite().then(|| {
        let d = ray(pose, i);
        std::array::from_fn(|k| pose.eye[k] + d[k] * t)
    })
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

fn median(v: &mut [f64]) -> (f64, f64, f64) {
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q).round() as usize).copied().unwrap_or(0.0);
    (at(0.5), at(0.95), at(1.0))
}

/// The recording's face sets with the pose each is shown at.
struct Step<'a> {
    pose: Pose,
    message: &'a [u8],
    /// Eye of the picture face on the watch, by face.
    shown: [Option<[f64; 3]>; 6],
    textures: &'a HashMap<u8, [u8; 256]>,
}

/// Replays a recording; `f` at every face set that has a pose.
fn replay(list: &[(u32, u8, Vec<u8>)], mut f: impl FnMut(Step)) {
    let (mut eye, mut look) = (None, None);
    let mut textures: HashMap<u8, [u8; 256]> = HashMap::new();
    let mut slots: Vec<(u32, usize, [f64; 3])> = Vec::new();
    let mut shown = [None; 6];
    for (_, kind, body) in list {
        if *kind != TO_WATCH && *kind != FROM_WATCH {
            continue;
        }
        match (*kind, body[32]) {
            (FROM_WATCH, wire::INPUT) => look = Some(look_of(body)),
            (FROM_WATCH, wire::SHOWN) => {
                let named = u32::from_le_bytes([body[41], body[42], body[43], body[44]]);
                let done = slots.iter().take_while(|s| s.0 <= named).count();
                for (_, face, at) in slots.drain(..done) {
                    shown[face] = Some(at);
                }
            }
            (TO_WATCH, wire::WORLD) => (slots, shown) = (Vec::new(), [None; 6]),
            (TO_WATCH, wire::POSE) => eye = Some(eye_of(body, 41)),
            (TO_WATCH, wire::TEXTURES) => {
                for t in body[33..].chunks_exact(wire::TEXTURE) {
                    textures.insert(t[0], t[1..].try_into().expect("texels"));
                }
            }
            (TO_WATCH, wire::FAR) => {
                let far = far_of(body);
                if far.offset + far.bytes.len() == far.total {
                    slots.push((far.id, far.face, far.eye));
                }
            }
            (TO_WATCH, wire::FACES) => {
                if let (Some(eye), Some((yaw, pitch))) = (eye, look) {
                    f(Step { pose: Pose { eye, yaw, pitch }, message: body, shown, textures: &textures });
                }
            }
            _ => {}
        }
    }
}

/// One piece of a face of the sky cube.
struct Piece<'a> {
    id: u32,
    face: usize,
    eye: [f64; 3],
    offset: usize,
    total: usize,
    bytes: &'a [u8],
}

fn far_of(body: &[u8]) -> Piece<'_> {
    let u32_at = |at: usize| u32::from_le_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]]);
    Piece { id: u32_at(33), face: usize::from(body[37]), eye: eye_of(body, 40), offset: u32_at(58) as usize, total: u32_at(62) as usize, bytes: &body[66..] }
}

/// `REC SCENE CSV [EVERY]`: blended pixels (water or glass in front) with no face behind, by cause, and the records that would close each.
pub fn behind(input: &str, scene: &str, csv: &str, every: usize) {
    const FAR: Reach = Reach { from: 0.0, to: 48.0, step: 2 };
    /// 1/16 block: two hits this close are one surface.
    const SAME: f32 = 8.0;
    let w = World::read(scene);
    let kinds = &w.kinds;
    let mut leaves = Leaves::default();
    let mut rows = vec!["set,records,records_uncut,marked,blended_px,no_face_px,nothing_px,beyond24_px,limit_px,search_px,farther_face_px,beyond24_records,limit_records,search_records".to_owned()];
    let mut sum = [0u64; 9];
    let mut most = [Vec::new(), Vec::new(), Vec::new()];
    let mut shares = Vec::new();
    let mut n = 0;
    replay(&records_of(input), |step| {
        let pose = step.pose;
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let search = |holed: &Holed| kinds.seen_through(&place.region, &pose, holed);
        let found = search(&leaves.holed(leaves.first()));
        let (set, _) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        n += 1;
        if (n - 1) % every != 0 {
            return;
        }
        let far = part_of(&w.scene, pose.eye, 52);
        let uncut = merge(&place.region, &kinds.seen_through(&place.region, &pose, &Holed::ALL), zero, place.dark, &place);
        let dry = kinds.dry(&place.region);
        let truth24 = merge(&dry, &exposed(&dry, &kinds.shapes, &pose, &Holed::ALL), zero, place.dark, &place);
        let dry_far = kinds.dry(&far.region);
        let truth48 = merge(&dry_far, &exposed_within(&dry_far, &kinds.shapes, &pose, &Holed::ALL, FAR), zero, far.dark, &far);
        let draw = |records: &[Record]| shot(&flats(kinds, &w.scene.sprites, records), zero, &pose, (SIDE, HALF), 0.0);
        let (marked, plain): (Vec<Record>, Vec<Record>) = set.iter().partition(|r| kinds.blend.contains(&r.material.template));
        let open: Vec<Record> = uncut.iter().filter(|r| !kinds.blend.contains(&r.material.template)).copied().collect();
        let (front, back, open, t24, t48) = (draw(&marked), draw(&plain), draw(&open), draw(&truth24), draw(&truth48));
        let (mut blended, mut px, mut farther) = (0u64, [0u64; 4], 0u64);
        let mut records: [HashSet<u32>; 3] = Default::default();
        for i in 0..SIDE * SIDE {
            if !(front.depth[i].is_finite() && front.depth[i] < back.depth[i]) {
                continue;
            }
            blended += 1;
            if back.depth[i].is_finite() {
                farther += u64::from(back.depth[i] > t48.depth[i] + 2.0 * SAME);
                continue;
            }
            let (cause, hit) = if !t48.depth[i].is_finite() {
                (0, None)
            } else if t24.depth[i] > t48.depth[i] + SAME {
                (1, Some(t48.hit[i].0))
            } else if open.depth[i] <= t24.depth[i] + SAME {
                (2, Some(open.hit[i].0))
            } else {
                (3, Some(t24.hit[i].0))
            };
            px[cause] += 1;
            if let Some(hit) = hit {
                records[cause - 1].insert(hit);
            }
        }
        let no: u64 = px.iter().sum();
        if blended > 500 {
            shares.push(100.0 * no as f64 / blended as f64);
        }
        for (s, v) in sum.iter_mut().zip([set.len() as u64, uncut.len() as u64, blended, no, px[0], px[1], px[2], px[3], farther]) {
            *s += v;
        }
        for (m, r) in most.iter_mut().zip(&records) {
            m.push(r.len() as f64);
        }
        rows.push(format!("{n},{},{},{},{blended},{no},{},{},{},{},{farther},{},{},{}", set.len(), uncut.len(), marked.len(), px[0], px[1], px[2], px[3], records[0].len(), records[1].len(), records[2].len()));
    });
    std::fs::write(csv, rows.join("\n") + "\n").expect("csv");
    let sets = rows.len() - 1;
    let pct = |v: u64, of: u64| 100.0 * v as f64 / of.max(1) as f64;
    let (p50, p95, worst) = median(&mut shares);
    println!("SUM behind sets={sets} records_mean={} uncut_mean={} blended_px_mean={} no_face={:.1}% of blended (per set with >500 blended median/p95/worst={p50:.1}/{p95:.1}/{worst:.1}%)", sum[0] / sets as u64, sum[1] / sets as u64, sum[2] / sets as u64, pct(sum[3], sum[2]));
    println!("SUM behind causes of no_face: nothing_there={:.1}% beyond24={:.1}% limit1500={:.1}% search={:.1}% ; farther_face_shown={:.1}% of blended", pct(sum[4], sum[3]), pct(sum[5], sum[3]), pct(sum[6], sum[3]), pct(sum[7], sum[3]), pct(sum[8], sum[2]));
    for (name, m) in ["beyond24", "limit1500", "search"].iter().zip(&mut most) {
        let (p50, p95, worst) = median(m);
        println!("SUM behind records_to_close {name} median/p95/worst={p50}/{p95}/{worst}");
    }
}

/// The face of the sky cube a direction falls on.
fn face_of(d: [f64; 3]) -> usize {
    let [x, y, z] = d;
    if y.abs() >= x.abs() && y.abs() >= z.abs() {
        if y > 0.0 { 4 } else { 5 }
    } else if x.abs() >= z.abs() {
        if x > 0.0 { 0 } else { 2 }
    } else if z > 0.0 {
        1
    } else {
        3
    }
}

/// Where the watch reads the sky for the ray `r` from `eye`: the direction from the picture's eye `at` to where the ray leaves the box about it.
fn sky_direction(eye: [f64; 3], r: [f64; 3], at: [f64; 3]) -> [f64; 3] {
    let t = (0..3).filter(|&i| r[i] != 0.0).map(|i| (at[i] + BOX * r[i].signum() - eye[i]) / r[i]).fold(f64::INFINITY, f64::min);
    std::array::from_fn(|i| eye[i] + r[i] * t - at[i])
}

fn face_pose(face: usize, eye: [f64; 3]) -> Pose {
    Pose { eye, yaw: FACES[face][0], pitch: FACES[face][1] }
}

/// What a picture face shows in direction `d` from its eye: the point and its record's light level.
fn seen_at(picture: &Picture, light: &[u8], face: usize, at: [f64; 3], d: [f64; 3]) -> Option<([f64; 3], u8)> {
    let [f, r, u] = basis(FACES[face][0], FACES[face][1]).map(|v| v.map(f64::from));
    let dot = |a: [f64; 3]| a[0] * d[0] + a[1] * d[1] + a[2] * d[2];
    let ahead = dot(f);
    let cell = |v: f64| (((v + 1.0) * 0.5 * FACE as f64) as usize).min(FACE - 1);
    let i = cell(-dot(u) / ahead) * FACE + cell(dot(r) / ahead);
    let t = f64::from(picture.depth[i]) / 16.0;
    t.is_finite().then(|| (std::array::from_fn(|k| at[k] + d[k] / ahead * t), light[picture.hit[i].0 as usize]))
}

/// A surface shown where another one is: within 2 blocks, or a tenth of its distance from the eye.
fn right(shown: Option<[f64; 3]>, truth: Option<[f64; 3]>, eye: [f64; 3]) -> bool {
    match (shown, truth) {
        (None, None) => true,
        (Some(a), Some(b)) => apart(a, b) <= f64::max(2.0, 0.1 * apart(b, eye)),
        _ => false,
    }
}

/// Counts of one N, in pixels over the walk.
#[derive(Clone, Copy, Default)]
struct Near {
    /// Pixels with no face of the set.
    open: u64,
    right: u64,
    /// Right before the cut and not after, and the other way.
    lost: u64,
    gained: u64,
    /// The cut removed what the picture showed there: within our faces' reach (a second copy of it) or beyond (terrain nothing else draws).
    double: u64,
    gap: u64,
    /// Of the removed and wrong after, what shows: sky or nothing, a dark surface (light level 5-7, a cave or an interior), another surface.
    sky: u64,
    dark: u64,
    other: u64,
    /// Pixels of the whole screen that only the picture can show right before the first face set, and that the cut takes away.
    joined: u64,
    /// `lost` in sets cut at 1,500 records.
    lost_full: u64,
    /// A block 5 away or nearer dug, until the next set: its pixels, and those the stale picture covers without the cut only.
    dug: u64,
    dug_open: u64,
}

impl Near {
    fn add(&mut self, o: &Near) {
        for (a, b) in [
            (&mut self.open, o.open), (&mut self.right, o.right), (&mut self.lost, o.lost), (&mut self.gained, o.gained), (&mut self.double, o.double),
            (&mut self.gap, o.gap), (&mut self.sky, o.sky), (&mut self.dark, o.dark), (&mut self.other, o.other), (&mut self.joined, o.joined),
            (&mut self.lost_full, o.lost_full), (&mut self.dug, o.dug), (&mut self.dug_open, o.dug_open),
        ] {
            *a += b;
        }
    }
}

/// `REC SCENE CSV N,N,...`: every face set of the recording, on the pixels it leaves open, with the sky picture's near plane at each N (0 first: today).
pub fn near(input: &str, scene: &str, csv: &str, cuts: &str) {
    let cuts: Vec<f32> = cuts.split(',').map(|n| n.parse().expect("N")).collect();
    assert_eq!(cuts.first(), Some(&0.0), "today first");
    let w = World::read(scene);
    let kinds = &w.kinds;
    let region = &w.scene.region;
    let centre: [f64; 3] = std::array::from_fn(|i| f64::from(region.min[i] + region.size[i] / 2));
    let all_pose = Pose { eye: centre, yaw: 0.0, pitch: 0.0 };
    let zero = origin(&all_pose);
    let every = exposed_within(region, &kinds.shapes, &all_pose, &Holed::ALL, Reach { from: 0.0, to: 400.0, step: 2 });
    let every = merge(region, &every, zero, w.scene.dark, &w.scene);
    println!("note every face of the dump: {} records", every.len());
    let all = flats(kinds, &w.scene.sprites, &every);
    let light: Vec<u8> = every.iter().map(|r| r.light).collect();
    // what lies farther from `at` than the picture can matter is left out of a view
    let about = |at: [f64; 3], reach: f64| {
        let from: [f64; 3] = std::array::from_fn(|i| (at[[0, 2, 1][i]] - f64::from(zero[[0, 2, 1][i]])) * 16.0);
        let keep: Vec<usize> = (0..every.len()).filter(|&i| (0..3).all(|k| (f64::from(every[i].at[k]) - from[k]).abs() < reach * 16.0)).collect();
        (keep.iter().map(|&i| all.0[i]).collect::<Vec<_>>(), keep)
    };

    let mut steps: Vec<(Pose, Vec<Flat>, [i32; 3], Vec<[u8; 256]>, [[f64; 3]; 6], usize)> = Vec::new();
    replay(&records_of(input), |s| {
        let shown = s.shown;
        let ahead = basis(s.pose.yaw, s.pose.pitch)[0].map(f64::from);
        // a face from before a teleport: the walk's jumps are left out
        if s.pose.eye[1] > 80.0 || shown.iter().any(Option::is_none) || shown[face_of(ahead)].is_none_or(|e| apart(e, s.pose.eye) > 12.0) {
            return;
        }
        let at = |i: usize| i32::from_le_bytes([s.message[i], s.message[i + 1], s.message[i + 2], s.message[i + 3]]);
        let count = usize::from(u16::from_le_bytes([s.message[49], s.message[50]]));
        let mut textures = vec![[0u8; 256]; 256];
        for (&slot, t) in s.textures {
            textures[usize::from(slot)] = *t;
        }
        let set = s.message[51..51 + count * 12].chunks_exact(12).map(|b| Flat::read(b.try_into().expect("record"))).collect();
        steps.push((s.pose, set, [at(37), at(45), at(41)], textures, shown.map(|e| e.unwrap_or_default()), count));
    });
    // the face straight ahead, against the present eye
    let behind: Vec<[f64; 3]> = steps.iter().map(|s| {
        let at = s.4[face_of(basis(s.0.yaw, s.0.pitch)[0].map(f64::from))];
        std::array::from_fn(|i| at[i] - s.0.eye[i])
    }).collect();
    let mut offsets: Vec<f64> = behind.iter().map(|d| apart(*d, [0.0; 3])).collect();
    let mut axis: Vec<f64> = behind.iter().map(|d| d.map(f64::abs).into_iter().fold(0.0, f64::max)).collect();
    let (a, b) = (median(&mut offsets), median(&mut axis));
    println!("SUM near sets={} picture_eye_ahead_from_present_eye median/p95/worst={:.2}/{:.2}/{:.2} (largest axis {:.2}/{:.2}/{:.2})", steps.len(), a.0, a.1, a.2, b.0, b.1, b.2);

    let bright = [[0xffff; 256]; 8];
    let one = |k: usize| -> Vec<Near> {
        let (pose, set, set_zero, textures, shown, count) = &steps[k];
        let mine = draw_near(set, textures, &bright, *set_zero, pose, (SIDE, HALF), 0.0);
        let truth = draw_near(&about(pose.eye, 72.0).0, &all.1, &bright, zero, pose, (SIDE, HALF), 0.0);
        let block_of = |p: [f64; 3], d: [f64; 3]| -> [i32; 3] { std::array::from_fn(|i| (p[i] + d[i] * 0.01).floor() as i32) };
        // the block in the middle of the view, dug
        let middle = SIDE / 2 * SIDE + SIDE / 2;
        let dug = point(&mine, pose, middle).filter(|p| apart(*p, pose.eye) <= 5.0).map(|p| block_of(p, ray(pose, middle)));
        // pictures of one face at one N, with the light of their records
        let mut cache: HashMap<(usize, usize), (Picture, Vec<u8>)> = HashMap::new();
        let mut out = vec![Near::default(); cuts.len()];
        for i in 0..SIDE * SIDE {
            let r = ray(pose, i);
            let open = !mine.depth[i].is_finite();
            let hole = dug.is_some_and(|b| point(&mine, pose, i).is_some_and(|p| block_of(p, r) == b));
            if !(open || hole || i % 7 == 0) {
                continue;
            }
            let truth = point(&truth, pose, i);
            let face = face_of(sky_direction(pose.eye, r, shown[face_of(r)]));
            let at = shown[face];
            let d = sky_direction(pose.eye, r, at);
            let face = face_of(d);
            let mut today = None;
            for (n, &cut) in cuts.iter().enumerate() {
                let (picture, light) = cache.entry((face, n)).or_insert_with(|| {
                    let (near, kept) = about(at, 72.0);
                    (draw_near(&near, &all.1, &bright, zero, &face_pose(face, at), (FACE, 45.0), cut), kept.iter().map(|&k| light[k]).collect())
                });
                let shows = seen_at(picture, light, face, at, d);
                if n == 0 {
                    today = shows;
                }
                // what today's picture shows there lies inside the cube left out
                let removed = today.filter(|(h, _)| cut > 0.0 && (0..3).all(|k| (h[k] - at[k]).abs() < f64::from(cut)));
                let o = &mut out[n];
                let (was, is) = (right(today.map(|h| h.0), truth, pose.eye), right(shows.map(|h| h.0), truth, pose.eye));
                // a seventh of all pixels stand for the screen before the first set
                if i % 7 == 0 && was && removed.is_some() {
                    o.joined += 7;
                }
                if hole {
                    o.dug += 1;
                    o.dug_open += u64::from(removed.is_some());
                }
                if !open {
                    continue;
                }
                o.open += 1;
                o.right += u64::from(is);
                if let Some((h, _)) = removed {
                    if apart(h, pose.eye) <= f64::from(faces::RADIUS) - 1.0 {
                        o.double += 1;
                    } else {
                        o.gap += 1;
                    }
                }
                o.gained += u64::from(!was && is);
                if was && !is {
                    o.lost += 1;
                    o.lost_full += u64::from(*count >= LIMIT - 5);
                }
                // what the cut laid bare and is wrong: cut terrain from inside, a cave, nothing
                if removed.is_some() && !is {
                    match shows {
                        None => o.sky += 1,
                        Some((_, level)) if level >= 5 => o.dark += 1,
                        Some(_) => o.other += 1,
                    }
                }
            }
        }
        out
    };
    let mut total = vec![Near::default(); cuts.len()];
    let mut rows = vec!["set,near,open_px,right_px,lost_px,gained_px,double_px,gap_px,lost_sky_px,lost_dark_px,lost_other_px,joined_px,dug_px,dug_uncovered_px,records".to_owned()];
    const AT_ONCE: usize = 8;
    for from in (0..steps.len()).step_by(AT_ONCE) {
        let done: Vec<Vec<Near>> = std::thread::scope(|scope| {
            let parts: Vec<_> = (from..steps.len().min(from + AT_ONCE)).map(|k| scope.spawn(move || one(k))).collect();
            parts.into_iter().map(|p| p.join().expect("set")).collect()
        });
        for (k, sets) in done.iter().enumerate() {
            for (n, o) in sets.iter().enumerate() {
                total[n].add(o);
                rows.push(format!("{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}", from + k, cuts[n], o.open, o.right, o.lost, o.gained, o.double, o.gap, o.sky, o.dark, o.other, o.joined, o.dug, o.dug_open, steps[from + k].5));
            }
        }
        eprintln!("near {from}/{}", steps.len());
    }
    std::fs::write(csv, rows.join("\n") + "\n").expect("csv");
    let sets = steps.len().max(1) as f64;
    let screen = |v: u64| 100.0 * v as f64 / (sets * (SIDE * SIDE) as f64);
    for (n, t) in total.iter().enumerate() {
        let of = |v: u64| 100.0 * v as f64 / t.open.max(1) as f64;
        println!("SUM near N={} open={:.1}% of screen; of open pixels: right={:.2}% lost={:.2}% gained={:.2}% double_removed={:.2}% gap={:.2}% ; laid_bare_and_wrong sky={:.2}% dark={:.2}% other={:.2}%", cuts[n], screen(t.open), of(t.right), of(t.lost), of(t.gained), of(t.double), of(t.gap), of(t.sky), of(t.dark), of(t.other));
        println!("SUM near N={} price: before_first_set={:.1}% of screen, lost_in_full_sets={:.1}% of lost, dug_hole_uncovered={:.1}% of {} px", cuts[n], screen(t.joined), 100.0 * t.lost_full as f64 / t.lost.max(1) as f64, 100.0 * t.dug_open as f64 / t.dug.max(1) as f64, t.dug);
    }
}

const WEIGHTS: [f64; 5] = [0.5, 0.625, 0.6875, 0.75, 0.875];

/// `DIR SCENE CSV`: the game's pictures of `DIR` (pic-NAME.rgb with its .pose dump) against the watch's own colours: at every pixel with a marked face in
/// front of another, the error of each blend weight, by the marked face's block.
pub fn fit(dir: &str, scene: &str, csv: &str) {
    let w = World::read(scene);
    let kinds = &w.kinds;
    let mut name_of: HashMap<u32, String> = HashMap::new();
    for (state, s) in w.scene.states.iter().enumerate() {
        for f in &kinds.shapes.models[state].faces {
            name_of.entry(f.template).or_insert_with(|| s.name.split('[').next().unwrap_or_default().replace("minecraft:", "").replace("_pane", ""));
        }
    }
    let mut tints: Vec<u32> = w.scene.tints.values().copied().collect();
    tints.sort_unstable();
    tints.dedup();
    let every = tints.len().div_ceil(8).max(1);
    let palette = set::palette(&kinds.shapes, &w.scene.sprites, &tints.into_iter().step_by(every).collect::<Vec<_>>());
    let levels = palette.levels();
    /// Pixels, summed error of each weight, and summed game, front and behind colours.
    #[derive(Default)]
    struct Sum {
        pixels: u64,
        error: [f64; 5],
        colours: [[f64; 3]; 3],
        alpha: f64,
    }
    let mut sums: HashMap<(String, &str), Sum> = HashMap::new();
    let mut files: Vec<_> = std::fs::read_dir(dir).expect("pictures").filter_map(|e| e.ok()?.file_name().into_string().ok()).filter(|n| n.starts_with("pic-") && n.ends_with(".rgb")).collect();
    files.sort();
    for file in files {
        let name = file.trim_end_matches(".rgb");
        let game = std::fs::read(format!("{dir}/{file}")).expect("picture");
        // a dump answers for its own pictures
        let kind = if scene.contains("gallery") { "gallery-glazed" } else { "river" };
        if !name.contains(kind) {
            continue;
        }
        let pose = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(format!("{dir}/{name}.pose")).expect("pose"))).expect("pose dump").pose;
        let place = part(&w.scene, pose.eye);
        let zero = origin(&pose);
        let search = |holed: &Holed| kinds.seen_through(&place.region, &pose, holed);
        let mut leaves = Leaves::default();
        let found = search(&leaves.holed(leaves.first()));
        let (records, _) = within(&place.region, &kinds.shapes, found, search, &pose, place.dark, &place, LIMIT, &mut leaves);
        let (marked, plain): (Vec<Record>, Vec<Record>) = records.iter().partition(|r| kinds.blend.contains(&r.material.template));
        let draw = |records: &[Record]| {
            let mut ids: HashMap<Material, usize> = HashMap::new();
            let mut textures = Vec::new();
            let flats: Vec<Flat> = records
                .iter()
                .map(|r| {
                    let id = *ids.entry(r.material).or_insert_with(|| {
                        let t = compose(&kinds.shapes.templates[r.material.template as usize], &w.scene.sprites, r.material.tint);
                        textures.push(t.map(|c| c.map_or(HOLE, |c| palette.index(c))));
                        textures.len() - 1
                    });
                    Flat::read(&r.bytes(0)).with_texture(id)
                })
                .collect();
            draw_near(&flats, &textures, &levels, zero, &pose, (SIDE, HALF), 0.0)
        };
        let (front, back) = (draw(&marked), draw(&plain));
        for i in 0..SIDE * SIDE {
            if !(front.depth[i].is_finite() && front.depth[i] < back.depth[i] && back.depth[i].is_finite()) {
                continue;
            }
            let template = marked[front.hit[i].0 as usize].material.template;
            let block = name_of.get(&template).cloned().unwrap_or_else(|| "water".into());
            let s = sums.entry((block, kind)).or_default();
            let rgb = |v: &[u8]| -> [f64; 3] { std::array::from_fn(|k| f64::from(v[3 * i + k])) };
            let (g, f, b) = (rgb(&game), rgb(&front.rgb), rgb(&back.rgb));
            s.pixels += 1;
            for (e, weight) in s.error.iter_mut().zip(WEIGHTS) {
                *e += (0..3).map(|k| (weight * f[k] + (1.0 - weight) * b[k] - g[k]).abs()).sum::<f64>() / 3.0;
            }
            for (sum, v) in s.colours.iter_mut().zip([g, f, b]) {
                (0..3).for_each(|k| sum[k] += v[k]);
            }
            let layers = &kinds.shapes.templates[template as usize].layers;
            s.alpha += layers.first().and_then(|l| w.scene.sprites.get(l.sprite as usize)).map_or(0.0, |sprite| {
                sprite.rgba.chunks_exact(4).map(|p| f64::from(p[3])).sum::<f64>() / (sprite.rgba.len().max(4) / 4) as f64 / 255.0
            });
        }
    }
    let mut rows = vec!["block,pictures,pixels,texture_alpha,err_1/2,err_5/8,err_11/16,err_3/4,err_7/8,game_r,game_g,game_b,front_r,front_g,front_b,behind_r,behind_g,behind_b".to_owned()];
    let mut keys: Vec<_> = sums.keys().cloned().collect();
    keys.sort();
    for key in keys {
        let s = &sums[&key];
        let n = s.pixels as f64;
        let errors: Vec<String> = s.error.iter().map(|e| format!("{:.1}", e / n)).collect();
        let colours: Vec<String> = s.colours.iter().flatten().map(|c| format!("{:.0}", c / n)).collect();
        rows.push(format!("{},{},{},{:.3},{},{}", key.0, key.1, s.pixels, s.alpha / n, errors.join(","), colours.join(",")));
    }
    std::fs::write(csv, rows.join("\n") + "\n").expect("csv");
    println!("{}", rows.join("\n"));
}

/// `REC DIR OUT`: the recording with every sky face whose number has a file `DIR/<id>.jpg` replaced by it.
pub fn recut(input: &str, dir: &str, out: &str) {
    let mut made = Vec::new();
    let mut replaced = 0;
    for (ms, kind, body) in records_of(input) {
        let far = (kind == TO_WATCH && body[32] == wire::FAR).then(|| far_of(&body));
        let jpeg = far.as_ref().and_then(|f| std::fs::read(format!("{dir}/{}.jpg", f.id)).ok());
        let (Some(far), Some(jpeg)) = (far, jpeg) else {
            made.push((ms, kind, body));
            continue;
        };
        // the whole face where its first piece was
        if far.offset == 0 {
            let head = wire::Far { id: far.id, face: far.face as u8, round: body[38], mask: body[39], eye: far.eye, total: jpeg.len() as u32 };
            for (i, bytes) in jpeg.chunks(8 * 1024).enumerate() {
                made.push((ms, TO_WATCH, wire::far(&head, (i * 8 * 1024) as u32, bytes)));
            }
            replaced += 1;
        }
    }
    write_rec(out, &made);
    println!("REC {out} faces_replaced={replaced}");
}
