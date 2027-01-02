//! W2p measurements over recorded walks and dense-forest turns on the spot.
use crate::candidates::{Kinds, part};
use crate::draw::{Flat, draw_near};
use crate::faces::{Cut, Holed, LEAF_RADII, LIMIT, Leaves, Record, Seen, merge, origin, within};
use crate::report::{Tally, World, timed};
use crate::scene::{Pose, Region};
use crate::water::{HALF, SIDE, flats, shot};
use std::collections::HashSet;
use std::time::Instant;

/// Whether any leaf block within 8 blocks of `pose.eye` is drawn solid in `seen` (or shut by `holed`).
fn solid_leaf_within_8(kinds: &Kinds, region: &Region, pose: &Pose, holed: &Holed, seen: &[Seen]) -> bool {
    let dist = |p: [i32; 3]| {
        let d: [f64; 3] = std::array::from_fn(|i| f64::from(p[i]) + 0.5 - pose.eye[i]);
        (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
    };
    seen.iter().any(|s| {
        let p = region.position(s.cell as usize);
        kinds.is_leaf(region.cells[s.cell as usize]) && dist(p) <= 8.0 && (!s.face.holes || !holed.holds(p, dist(p) as f32))
    })
}

fn eye_dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    let d: [f64; 3] = std::array::from_fn(|i| a[i] - b[i]);
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

fn leaf_templates(kinds: &Kinds) -> HashSet<u32> {
    kinds.shapes.models.iter().filter(|m| m.leaves).flat_map(|m| m.faces.iter().map(|f| f.template)).collect()
}

/// Pixels looking through a holed leaf (`set`) that had a face behind it in `uncut` and lost it (sky or farther face in `set`).
fn lost_behind_holes(w: &World, leaf_tpls: &HashSet<u32>, region: &Region, dark: u8, paint: &impl crate::faces::Paint, pose: &Pose, records: &[Record]) -> usize {
    let leaf_flats: Vec<Flat> = records
        .iter()
        .filter(|r| r.holes && leaf_tpls.contains(&r.material.template))
        .map(|r| {
            let mut b = r.bytes(0);
            b[6] &= !8;
            Flat::read(&b)
        })
        .collect();
    if leaf_flats.is_empty() {
        return 0;
    }
    let zero = origin(pose);
    let uncut = merge(region, &w.kinds.seen(region, pose, &Holed::ALL), zero, dark, paint);
    let front = draw_near(&leaf_flats, &[[1u8; 256]], &[[0xffff; 256]; 8], zero, pose, (SIDE, HALF), 0.0);
    let set_pic = shot(&flats(&w.kinds, &w.scene.sprites, records), zero, pose, (SIDE, HALF), 0.0);
    let uncut_pic = shot(&flats(&w.kinds, &w.scene.sprites, &uncut), zero, pose, (SIDE, HALF), 0.0);
    (0..SIDE * SIDE)
        .filter(|&i| front.depth[i].is_finite() && front.depth[i] + 0.5 < uncut_pic.depth[i] && set_pic.depth[i] > uncut_pic.depth[i] + 0.5)
        .count()
}

/// Evaluates a sequence of poses with `Leaves` + `within`.
pub fn eval_poses(w: &World, label: &str, poses: &[Pose], print_rows: bool) {
    let kinds = &w.kinds;
    let leaf_tpls = leaf_templates(kinds);
    let mut leaves = Leaves::default();
    let mut tally = Tally::default();
    let mut prev_r: Option<f32> = None;
    let mut prev_eye: Option<[f64; 3]> = None;
    let mut step0_sets = 0usize;
    let mut solid8_sets = 0usize;
    let mut turn_only_sets = 0usize;
    let mut turn_only_r_changes = 0usize;
    let mut r_sum = 0.0f64;

    for (i, pose) in poses.iter().enumerate() {
        let place = part(&w.scene, pose.eye);
        let had = leaves.clone();
        let (mut ms, mut searches) = (0.0, 0);
        let mut search = |holed: &Holed| -> Vec<Seen> {
            searches += 1;
            timed(&mut ms, || kinds.seen(&place.region, pose, holed))
        };
        let t0 = Instant::now();
        let found = search(&had.holed(had.first(pose.eye)));
        let (records, cut) = within(&place.region, &kinds.shapes, found, &mut search, pose, place.dark, &place, LIMIT, &mut leaves);
        let set_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let step_idx = LEAF_RADII.iter().position(|&r| r == cut.leaves).unwrap_or(0);
        let holed = had.holed(step_idx);
        let seen = kinds.seen(&place.region, pose, &holed);
        let is_step0 = cut.leaves == 0.0;
        let is_solid8 = solid_leaf_within_8(kinds, &place.region, pose, &holed, &seen);
        if is_step0 {
            step0_sets += 1;
        }
        if is_solid8 {
            solid8_sets += 1;
        }
        let moved = prev_eye.map(|e| eye_dist(e, pose.eye));
        let turning_only = moved.is_some_and(|d| d < 1e-6);
        if turning_only {
            turn_only_sets += 1;
        }
        if let Some(pr) = prev_r {
            let changed = pr != cut.leaves;
            tally.add("R_changes", usize::from(changed));
            if turning_only && changed {
                turn_only_r_changes += 1;
            }
        }
        tally.sets += 1;
        let lost_holes = if cut == Cut::default() { 0 } else { lost_behind_holes(w, &leaf_tpls, &place.region, place.dark, &place, pose, &records) };
        tally.put("records", false, records.len() as f64);
        tally.put("R", true, f64::from(cut.leaves));
        tally.put("searches", false, searches as f64);
        tally.put("search_ms", false, ms);
        tally.put("set_ms", false, set_ms);
        tally.put("lost_hole_px", false, lost_holes as f64);
        r_sum += f64::from(cut.leaves);
        if print_rows || is_step0 || is_solid8 || (turning_only && prev_r.is_some_and(|pr| pr != cut.leaves)) {
            println!(
                "ROW {label} {i} eye={:.2},{:.2},{:.2} yaw={:.1} pitch={:.1} R={} records={} searches={searches} ms={ms:.1} step0={is_step0} solid8={is_solid8} lost_hole_px={lost_holes} moved={:.4}",
                pose.eye[0], pose.eye[1], pose.eye[2], pose.yaw, pose.pitch, cut.leaves, records.len(), moved.unwrap_or(0.0)
            );
        }
        prev_r = Some(cut.leaves);
        prev_eye = Some(pose.eye);
    }
    tally.put("R_mean", false, r_sum / tally.sets.max(1) as f64);
    tally.add("step0_sets", step0_sets);
    tally.add("solid8_sets", solid8_sets);
    tally.add("turn_only_sets", turn_only_sets);
    tally.add("turn_only_R_changes", turn_only_r_changes);
    tally.say("w2p", label);
}

/// Standing spots in dense forest (`among-trees`) around [-240, 65, 32], plus `walk-1` row 26.
pub fn find_dense_spots(w: &World) -> Vec<[f64; 3]> {
    let kinds = &w.kinds;
    let region = &w.scene.region;
    let model = |p: [i32; 3]| kinds.shapes.models.get(region.get(p) as usize);
    let full = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 16 && !m.leaves && m.fluid.is_none());
    let free = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 0 && m.fluid.is_none());
    let leaves = |p: [i32; 3]| model(p).is_some_and(|m| m.leaves);

    let mut spots = Vec::new();
    for x in -264..=-216 {
        for z in 8..=56 {
            let Some(y) = (58..72).rev().find(|&y| full([x, y, z]) && free([x, y + 1, z]) && free([x, y + 2, z])) else { continue };
            let near_leaves = (x - 8..=x + 8)
                .flat_map(|lx| (y..=y + 10).flat_map(move |ly| (z - 8..=z + 8).map(move |lz| [lx, ly, lz])))
                .filter(|&p| leaves(p))
                .count();
            if near_leaves > 0 && (y + 3..y + 16).any(|h| leaves([x, h, z])) {
                spots.push((near_leaves, [f64::from(x) + 0.5, f64::from(y) + 2.62, f64::from(z) + 0.5]));
            }
        }
    }
    spots.sort_by(|a, b| b.0.cmp(&a.0));
    println!("note dense among-trees spots found: {}", spots.len());
    for (n, s) in spots.iter().take(5) {
        println!("note   near_leaves={n} eye={s:?}");
    }
    let mut out = vec![[-229.7748260498047, 65.6199951171875, 42.22517395019531]];
    out.extend(spots.into_iter().take(3).map(|(_, s)| s));
    out
}

pub fn diag_turn(scene_path: &str, step_deg: f32) {
    let w = World::read(scene_path);
    let spots = find_dense_spots(&w);
    let n = (360.0 / step_deg).round() as usize;
    for (idx, eye) in spots.into_iter().enumerate() {
        let poses: Vec<Pose> = (0..n)
            .map(|k| {
                let yaw = ((k as f32 * step_deg) + 180.0).rem_euclid(360.0) - 180.0;
                Pose { eye, yaw, pitch: 5.0 }
            })
            .collect();
        eval_poses(&w, &format!("turn-{idx}"), &poses, true);
    }
}

pub fn diag_walk(scene_path: &str, poses_path: &str, label: &str) {
    let w = World::read(scene_path);
    let text = std::fs::read_to_string(poses_path).expect("poses");
    let poses: Vec<Pose> = text
        .lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 6).then(|| Pose { eye: [v[0], v[1], v[2]], yaw: v[3] as f32, pitch: v[4] as f32 })
        })
        .collect();
    eval_poses(&w, label, &poses, false);
}
