//! The eye ahead: the walk's velocity and the stop before blocks.
use std::time::Duration;
use watch_host::lead::{CLEAR, Delays, HOLD, LEAD, LEAST, MOST, Trail, stop};
use watch_host::scene::{Quad, Region, State, UNKNOWN};
use watch_host::shapes::Shapes;

fn close(a: [f64; 3], b: [f64; 3]) {
    assert!((0..3).all(|i| (a[i] - b[i]).abs() < 1e-6), "{a:?} {b:?}");
}

/// A full cube's six quads.
fn cube() -> State {
    let quad = |axis: usize, at: f32| {
        let [a, b] = [(axis + 1) % 3, (axis + 2) % 3];
        let corner = |u: f32, v: f32| {
            let mut p = [at; 3];
            (p[a], p[b]) = (u, v);
            p
        };
        let mut q = Quad { at: [corner(0.0, 0.0), corner(1.0, 0.0), corner(1.0, 1.0), corner(0.0, 1.0)], uv: [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], tint: -1, ..Quad::default() };
        // wound to face outward
        if at == 0.0 {
            q.at.reverse();
            q.uv.reverse();
        }
        q
    };
    State { name: "minecraft:stone".into(), quads: (0..3).flat_map(|axis| [quad(axis, 0.0), quad(axis, 1.0)]).collect() }
}

/// Air (state 0) with stone (state 1) at the cells given.
fn place(stone: &[[i32; 3]]) -> (Region, Shapes) {
    let mut shapes = Shapes::new([0, 0]);
    let sprites = [watch_host::scene::Sprite { edge: 16, rgba: vec![255; 1024] }];
    shapes.add(&State { name: "minecraft:air".into(), quads: Vec::new() }, &sprites);
    shapes.add(&cube(), &sprites);
    let mut region = Region { min: [-8; 3], size: [16; 3], cells: vec![0; 4096] };
    for &p in stone {
        let i = region.index(p).unwrap();
        region.cells[i] = 1;
    }
    (region, shapes)
}

#[test]
fn the_way_ahead_stops_short_of_a_wall() {
    let (region, shapes) = place(&[[2, 1, 0]]);
    close(stop(&region, &shapes, [0.5, 1.6, 0.5], [3.5, 1.6, 0.5]), [2.0 - CLEAR, 1.6, 0.5]);
    // clear way, and one past the wall's side
    close(stop(&region, &shapes, [0.5, 1.6, 0.5], [1.5, 1.6, 0.5]), [1.5, 1.6, 0.5]);
    close(stop(&region, &shapes, [0.5, 1.6, 1.5], [3.5, 1.6, 1.5]), [3.5, 1.6, 1.5]);
    // under a block one level up
    close(stop(&region, &shapes, [0.5, 0.6, 0.5], [3.5, 0.6, 0.5]), [3.5, 0.6, 0.5]);
}

#[test]
fn a_one_block_gap_is_passed_and_its_jambs_are_not_crossed() {
    let (region, shapes) = place(&[[2, 1, -1], [2, 1, 1]]);
    close(stop(&region, &shapes, [0.5, 1.6, 0.5], [3.5, 1.6, 0.5]), [3.5, 1.6, 0.5]);
    // slanting into a jamb
    let end = stop(&region, &shapes, [0.5, 1.6, 0.5], [3.5, 1.6, 2.5]);
    assert!(end[0] <= 2.0 - CLEAR + 1e-6 || end[2] <= 1.0 - CLEAR + 1e-6, "{end:?}");
    // nearer a jamb than the clearance: along it on, into it not
    close(stop(&region, &shapes, [2.5, 1.6, 0.9], [3.5, 1.6, 0.9]), [3.5, 1.6, 0.9]);
    close(stop(&region, &shapes, [2.5, 1.6, 0.9], [2.5, 1.6, 1.5]), [2.5, 1.6, 0.9]);
}

#[test]
fn a_corner_is_not_cut_and_an_unknown_cell_is_whole() {
    // the diagonal from (0.5,0.5) to (2.5,2.5) clips the block at x 1, z 0 only near its corner
    let (mut region, shapes) = place(&[[1, 0, 0]]);
    let end = stop(&region, &shapes, [0.5, 0.5, 0.5], [2.5, 0.5, 2.5]);
    close(end, [1.0 - CLEAR, 0.5, 1.0 - CLEAR]);
    let i = region.index([1, 0, 0]).unwrap();
    region.cells[i] = UNKNOWN;
    close(stop(&region, &shapes, [0.5, 0.5, 0.5], [2.5, 0.5, 2.5]), end);
}

#[test]
fn the_velocity_is_the_level_walk_and_none_unless_moving() {
    let mut trail = Trail::default();
    let mut ahead = |x: f64, y: f64| trail.ahead([x, y, 0.0], 0.5, 0.05);
    // 0.2 a tick, jumping: 0.5 s is 10 ticks, the height speed left out
    let all: Vec<[f64; 3]> = (0..6).map(|i| ahead(0.2 * f64::from(i), f64::from(i % 2))).collect();
    assert_eq!(all[..4], [[0.0; 3]; 4]);
    close(all[5], [2.0, 0.0, 0.0]);
    // the first tick standing ends it
    assert_eq!(ahead(1.0, 0.0), [0.0; 3]);
    // a lead of 0 is none at all
    let mut off = Trail::default();
    assert!((0..8).all(|i| off.ahead([f64::from(i) * 0.2, 0.0, 0.0], 0.0, 0.05) == [0.0; 3]));
}

#[test]
fn the_automatic_lead_is_the_median_delay_plus_the_hold_within_bounds() {
    let of = |all: &[u64]| {
        let mut d = Delays::default();
        all.iter().for_each(|&ms| d.add(Duration::from_millis(ms)));
        d.lead()
    };
    assert_eq!(of(&[900; 4]), LEAD, "too few to say");
    assert!((of(&[400; 5]) - (0.4 + HOLD)).abs() < 1e-9);
    // one lost second does not move it
    assert_eq!(of(&[400, 400, 5000, 400, 400]), of(&[400; 5]));
    assert_eq!((of(&[10; 5]), of(&[2000; 5])), (LEAST, MOST));
    // only the last eight count
    assert_eq!(of(&[[2000; 8], [300; 8]].concat()), of(&[300; 5]));
}
