//! The W2h candidates on made-up places.
use watch_host::candidates::{Chooser, Kinds, STEPS, cut, distance, flips, leaf_states, missing};
use watch_host::faces::{LIMIT, Paint, REACH, merge, origin, exposed};
use watch_host::scene::{Pose, Quad, Region, Sprite, State};
use watch_host::shapes::Shapes;

struct Day;
impl Paint for Day {
    fn light(&self, _: u32) -> u8 {
        0xf0
    }
    fn tint(&self, _: u32, _: i32) -> u32 {
        0xff_ffff
    }
}

const AIR: u16 = 0;
const STONE: u16 = 1;
const LEAVES: u16 = 2;
const WATER: u16 = 3;
const STAINED: u16 = 4;
const NAMES: [&str; 5] = ["minecraft:air", "minecraft:stone", "minecraft:oak_leaves[distance=1]", "minecraft:water[level=0]", "minecraft:red_stained_glass"];

/// Without holes, with a hole in its first pixel.
fn sprites() -> Vec<Sprite> {
    let whole = [90, 90, 90, 255].repeat(256);
    let mut holed = whole.clone();
    holed[3] = 0;
    [whole.clone(), holed, whole].map(|rgba| Sprite { edge: 16, rgba }).into()
}

fn cube(sprite: u32) -> Vec<Quad> {
    let pick = [[[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]], [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]], [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]], [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]], [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]], [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]]];
    pick.iter().map(|side| Quad { at: side.map(|c| c.map(|v| v as f32)), uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]], tint: -1, sprite, shade: true, ..Quad::default() }).collect()
}

fn place(at: impl Fn([i32; 3]) -> u16) -> (Region, Kinds, Pose) {
    let mut region = Region::around([0; 3], REACH);
    for i in 0..region.cells.len() {
        region.cells[i] = at(region.position(i));
    }
    let mut shapes = Shapes::new([0; 2]);
    let quads = [vec![], cube(0), cube(1), vec![], cube(2)];
    NAMES.iter().zip(quads).for_each(|(name, quads)| shapes.add(&State { name: (*name).into(), quads }, &sprites()));
    (region, Kinds::new(shapes, &NAMES), Pose { eye: [0.5; 3], yaw: 0.0, pitch: 0.0 })
}

/// A wall of leaves at 4 and on to 12 behind the eye's look, ground to the side.
fn thicket([_, y, z]: [i32; 3]) -> u16 {
    if y < -2 { STONE } else if (4..=12).contains(&z) { LEAVES } else { AIR }
}

#[test]
fn a_near_holed_leaf_keeps_the_face_of_the_solid_one_behind_it() {
    let (region, kinds, pose) = place(thicket);
    let mixed = kinds.leaves(&region, pose.eye, |_, d| d <= 5.0);
    let seen = kinds.seen(&mixed, &pose);
    // a solid leaf right behind a holed one: its face toward the eye is there
    let far = seen.iter().any(|s| {
        let p = region.position(s.cell as usize);
        !s.face.holes && s.face.side == 2 && kinds.is_leaf(mixed.cells[s.cell as usize]) && distance([p[0], p[1], p[2] - 1], pose.eye) <= 5.0 && distance(p, pose.eye) > 5.0
    });
    assert!(far);
    // and no pixel is missing against all faces of the same scene
    let set = merge(&mixed, &seen, origin(&pose), 0, &Day);
    let truth = merge(&mixed, &exposed(&mixed, &kinds.shapes, &pose, false), origin(&pose), 0, &Day);
    assert_eq!(missing(&kinds, &sprites(), &mixed, &set, &truth, &pose)[0], 0);
    // the check sees a loss
    let less: Vec<_> = set.iter().copied().filter(|r| !kinds.is_leaf(LEAVES) || r.holes).collect();
    assert!(missing(&kinds, &sprites(), &mixed, &less, &truth, &pose)[0] > 0);
}

#[test]
fn a_radius_past_everything_is_today_and_radius_0_is_solid_leaves() {
    let (region, kinds, pose) = place(thicket);
    let all = kinds.leaves(&region, pose.eye, |_, _| true);
    assert_eq!(kinds.seen(&all, &pose), kinds.seen(&region, &pose));
    let none = kinds.leaves(&region, pose.eye, |_, _| false);
    let today = watch_host::faces::visible(&region, &kinds.shapes, &pose, true);
    let records = |r: &Region, s: &[watch_host::faces::Seen]| merge(r, s, origin(&pose), 0, &Day).len();
    assert_eq!(records(&none, &kinds.seen(&none, &pose)), records(&region, &today));
}

#[test]
fn water_and_stained_glass_show_what_is_behind_them() {
    // a pool over a stone bed, and a stained pane of blocks before a stone wall
    let (region, kinds, mut pose) = place(|[x, y, z]| match (x, y, z) {
        (_, y, _) if y < -5 => STONE,
        (x, y, _) if x < 0 && y < -2 => WATER,
        (_, y, _) if y < -2 => STONE,
        (_, y, z) if z == 5 && y < 3 => STAINED,
        (_, y, z) if z == 8 && y < 3 => STONE,
        _ => AIR,
    });
    pose.pitch = 30.0;
    let through = kinds.seen_through(&region, &pose);
    let today = kinds.seen(&region, &pose);
    let bed = |s: &[watch_host::faces::Seen]| s.iter().any(|s| region.position(s.cell as usize)[0] < 0 && region.cells[s.cell as usize] == STONE);
    let wall = |s: &[watch_host::faces::Seen]| s.iter().any(|s| region.position(s.cell as usize)[2] == 8);
    assert!(!bed(&today) && bed(&through));
    assert!(!wall(&today) && wall(&through));
    let records = merge(&region, &through, origin(&pose), 0, &Day);
    assert!(kinds.blended(&records) > 0 && kinds.blended(&records) < records.len());
    assert!(through.iter().any(|s| region.cells[s.cell as usize] == WATER && s.face.side == 1));
}

#[test]
fn the_radius_steps_down_at_once_and_up_only_with_room() {
    let mut chooser = Chooser::new(0.0, 100);
    chooser.limit = 1000;
    let top = STEPS.len() - 1;
    // first set: the largest that fits
    assert_eq!(chooser.choose(|i| if i <= 5 { 900 } else { 1100 }), 5);
    // still fits, and the next would fit but leaves no room
    assert_eq!(chooser.choose(|i| if i <= 5 { 990 } else { 950 }), 5);
    // it does not fit: down at once
    assert_eq!(chooser.choose(|i| if i <= 2 { 800 } else { 1001 }), 2);
    // room for all
    assert_eq!(chooser.choose(|_| 100), top);
    // nothing fits: all solid
    assert_eq!(chooser.choose(|_| 2000), 0);
}

#[test]
fn a_margin_keeps_a_leaf_holed_as_the_eye_moves_back_and_forth() {
    let (region, kinds, pose) = place(thicket);
    let run = |margin: f32| {
        let mut chooser = Chooser::new(margin, 0);
        let mut before = Default::default();
        let mut changed = 0;
        for eye_z in [0.5, 0.9, 0.5, 0.9, 0.5] {
            let eye = [0.5, 0.5, eye_z];
            let mixed = kinds.leaves(&region, eye, |p, d| chooser.holed(6.0, p, d));
            let now = leaf_states(&kinds, &mixed, &kinds.seen(&mixed, &Pose { eye, ..pose }));
            changed += flips(&before, &now);
            before = now;
            chooser.made(&kinds, &region, eye, 2);
        }
        changed
    };
    assert!(run(1.0) < run(0.0), "{} {}", run(1.0), run(0.0));
    let (set, _) = cut(&region, kinds.seen(&region, &pose), || kinds.seen(&kinds.leaves(&region, pose.eye, |_, _| false), &pose), &pose, 0, &Day);
    assert!(set.len() <= LIMIT);
}

#[test]
fn a_ring_cell_wholly_beyond_the_step_is_also_one_by_its_centre_and_by_any_part() {
    use watch_host::ring::Rule;
    let eye = [0.5, 1.62, 0.5];
    let mut by = [0; 3];
    for x in -14..14 {
        for z in -14..14 {
            let c = [x, 0, z];
            let held = [Rule::Beyond, Rule::Centre, Rule::Any].map(|r| r.holds(c, eye, 24.0));
            assert!(!held[0] || held[1], "{c:?}");
            assert!(!held[1] || held[2], "{c:?}");
            held.iter().zip(&mut by).for_each(|(h, n)| *n += usize::from(*h));
        }
    }
    assert!(by[0] < by[1] && by[1] < by[2], "{by:?}");
}
