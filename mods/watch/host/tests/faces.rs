//! Finding and merging on small made-up places whose answer can be counted by hand.
use watch_host::faces::{Paint, REACH, Seen, merge, origin, visible, within};
use watch_host::scene::{Pose, Quad, Region, Scene, Sprite, State};
use watch_host::shapes::{FALLING, RISING, Shapes};
use std::collections::HashSet;

struct Day;
impl Paint for Day {
    fn light(&self, _: u32) -> u8 {
        0xf0
    }
    fn tint(&self, _: u32, _: i32) -> u32 {
        0xff_ffff
    }
}

/// The six quads of a box (1/16 block), as the game winds them: counterclockwise from outside.
fn cuboid(from: [f32; 3], to: [f32; 3], opaque: bool) -> Vec<Quad> {
    let pick = [[[0, 0, 1], [0, 0, 0], [1, 0, 0], [1, 0, 1]], [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]], [[1, 1, 0], [1, 0, 0], [0, 0, 0], [0, 1, 0]], [[0, 1, 1], [0, 0, 1], [1, 0, 1], [1, 1, 1]], [[0, 1, 0], [0, 0, 0], [0, 0, 1], [0, 1, 1]], [[1, 1, 1], [1, 0, 1], [1, 0, 0], [1, 1, 0]]];
    pick.iter()
        .map(|side| Quad {
            at: side.map(|c| std::array::from_fn(|i| if c[i] == 0 { from[i] } else { to[i] } / 16.0)),
            uv: [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0], [1.0, 0.0]],
            tint: -1,
            opaque,
            shade: true,
            ..Quad::default()
        })
        .collect()
}

const AIR: u16 = 0;
const STONE: u16 = 1;
const LEAVES: u16 = 2;
const SLAB: u16 = 3;
const PLANT: u16 = 4;
const WATER: u16 = 5;
const GLASS: u16 = 6;

fn states() -> Vec<State> {
    let state = |name: &str, quads| State { name: name.into(), quads };
    let (lo, hi) = (0.8 / 16.0, 15.2 / 16.0);
    let plane = |z0: f32, z1: f32| Quad { at: [[lo, 1.0, z0], [lo, 0.0, z0], [hi, 0.0, z1], [hi, 1.0, z1]], ..cuboid([0.0; 3], [16.0; 3], false)[0].clone() };
    vec![
        state("minecraft:air", vec![]),
        state("minecraft:stone", cuboid([0.0; 3], [16.0; 3], true)),
        state("minecraft:oak_leaves[distance=1]", cuboid([0.0; 3], [16.0; 3], false)),
        state("minecraft:stone_slab[type=bottom,waterlogged=false]", cuboid([0.0; 3], [16.0, 8.0, 16.0], true)),
        state("minecraft:poppy", vec![plane(lo, hi), plane(hi, lo)]),
        state("minecraft:water[level=0]", vec![]),
        state("minecraft:glass", cuboid([0.0; 3], [16.0; 3], false)),
    ]
}

/// A place of `at`'s blocks, the eye in the middle of block 0 0 0 looking south.
fn place(at: impl Fn([i32; 3]) -> u16) -> (Region, Shapes, Pose) {
    let mut region = Region::around([0; 3], REACH);
    for i in 0..region.cells.len() {
        region.cells[i] = at(region.position(i));
    }
    let mut shapes = Shapes::new([0; 2]);
    states().iter().for_each(|s| shapes.add(s));
    (region, shapes, Pose { eye: [0.5; 3], yaw: 0.0, pitch: 0.0 })
}

fn cells(region: &Region, seen: &[Seen]) -> HashSet<[i32; 3]> {
    seen.iter().map(|s| region.position(s.cell as usize)).collect()
}

#[test]
fn a_wall_hides_what_is_behind_it() {
    // endless in reach, so no step or turn sees past it
    let (region, shapes, pose) = place(|[_, _, z]| if z == 5 || z == 9 { STONE } else { AIR });
    let seen = visible(&region, &shapes, &pose, false, 2);
    assert!(!seen.is_empty() && seen.iter().all(|s| s.face.side == 2 && region.position(s.cell as usize)[2] == 5));
}

#[test]
fn a_step_aside_sees_past_a_pillar() {
    // 1 wide, 3 ahead; the block 6 ahead is hidden from the middle and seen from 2 to the side
    let (region, shapes, pose) = place(|p| if p[2] == 3 && p[0] == 0 || p == [0, 0, 6] { STONE } else { AIR });
    assert!(cells(&region, &visible(&region, &shapes, &pose, false, 2)).contains(&[0, 0, 6]));
}

#[test]
fn nothing_behind_the_player_beyond_the_turn() {
    let (region, shapes, pose) = place(|p| if p == [0, 0, 10] || p == [0, 0, -10] { STONE } else { AIR });
    assert_eq!(cells(&region, &visible(&region, &shapes, &pose, false, 2)), HashSet::from([[0, 0, 10]]));
}

#[test]
fn a_closed_cave_is_left_out() {
    let hollow = |[x, y, z]: [i32; 3]| x.abs() <= 1 && y.abs() <= 1 && z.abs() <= 1 || (z - 8).abs() <= 1 && x.abs() <= 1 && y.abs() <= 1;
    let (region, shapes, pose) = place(|p| if hollow(p) { AIR } else { STONE });
    let seen = visible(&region, &shapes, &pose, false, 2);
    assert!(!seen.is_empty() && cells(&region, &seen).iter().all(|p| p[2] <= 2));
}

#[test]
fn leaves_show_what_is_behind_until_they_are_solid() {
    let (region, shapes, pose) = place(|[_, _, z]| [AIR, LEAVES, STONE][usize::from(z == 4) + 2 * usize::from(z == 6)]);
    let behind = |solid| cells(&region, &visible(&region, &shapes, &pose, solid, 2)).iter().any(|p| p[2] == 6);
    assert!(behind(false) && !behind(true));
}

#[test]
fn glass_hides_no_stone_but_its_own_inner_faces() {
    let (region, shapes, pose) = place(|[x, _, z]| if (4..=5).contains(&z) && x.abs() < 3 { GLASS } else if z == 8 { STONE } else { AIR });
    let seen = visible(&region, &shapes, &pose, false, 2);
    assert!(cells(&region, &seen).iter().any(|p| p[2] == 8));
    assert!(seen.iter().all(|s| !(s.face.side == 3 && region.position(s.cell as usize)[2] == 4)));
}

#[test]
fn a_floor_merges_to_strips_of_15_blocks() {
    let (region, shapes, pose) = place(|[x, y, z]| if y == -1 && (0..20).contains(&x) && (0..6).contains(&z) { STONE } else { AIR });
    let seen: Vec<Seen> = visible(&region, &shapes, &pose, false, 2).into_iter().filter(|s| s.face.side == 1).collect();
    let records = merge(&region, &seen, origin(&pose), 0, &Day);
    let area: i32 = records.iter().map(|r| r.width * r.height).sum();
    assert_eq!(area, seen.len() as i32 * 256, "nothing lost, nothing twice");
    assert!(records.len() < seen.len() / 4 && records.iter().all(|r| r.width <= 240 && r.height <= 240 && r.at[2] == 0 && r.direction == 5));
}

#[test]
fn slabs_plants_and_water_keep_their_shape() {
    let (region, shapes, pose) = place(|p| match p {
        [0, -1, 4] => SLAB,
        [2, -1, 4] => PLANT,
        [-2, -2, 4] => WATER,
        [_, y, _] if y < -1 => STONE,
        _ => AIR,
    });
    let seen = visible(&region, &shapes, &pose, false, 2);
    let of = |cell: [i32; 3]| seen.iter().filter(|s| region.position(s.cell as usize) == cell).map(|s| s.face).collect::<Vec<_>>();
    assert!(of([0, -1, 4]).iter().any(|f| f.side == 1 && f.depth == 8));
    let plant = of([2, -1, 4]);
    assert_eq!(plant.iter().map(|f| f.side).collect::<HashSet<_>>(), HashSet::from([RISING, FALLING]));
    assert!(plant.iter().all(|f| f.rect == [0, 0, 16, 16]));
    assert!(of([-2, -2, 4]).iter().any(|f| f.side == 1 && f.depth == 14));
}

#[test]
fn a_record_is_the_twelve_bytes_of_the_format() {
    let (region, shapes, pose) = place(|p| if p == [2, -1, 4] { SLAB } else { AIR });
    let top: Vec<Seen> = visible(&region, &shapes, &pose, false, 2).into_iter().filter(|s| s.face.side == 1).collect();
    let records = merge(&region, &top, origin(&pose), 0, &Day);
    // x 2 blocks, y (game z) 4 blocks, z (up) half a block below 0; up, full light; 16 x 16; slot 7; no texel offset
    assert_eq!(records[0].bytes(7), [32, 0, 64, 0, 0xf8, 0xff, 5, 16, 16, 7, 0, 0]);
}

#[test]
fn the_limit_takes_plants_first_and_holds() {
    let (region, shapes, pose) = place(|[x, y, z]| if y == -1 && (x + z) % 2 == 0 { PLANT } else if y == -2 { STONE } else { AIR });
    let open = visible(&region, &shapes, &pose, false, 2);
    let (whole, cut) = within(&region, open.clone(), || open.clone(), &pose, 0, &Day, usize::MAX);
    assert!(!cut.solid_leaves && cut.plants == 0);
    let plants = open.iter().filter(|s| s.plant).count();
    let limit = whole.len() - plants / 2;
    let (records, cut) = within(&region, open.clone(), || open.clone(), &pose, 0, &Day, limit);
    assert!(records.len() <= limit && cut.solid_leaves && cut.plants >= plants / 2 && cut.radius == 24.0 && cut.records == 0);
    let (records, cut) = within(&region, open.clone(), || open.clone(), &pose, 0, &Day, 1);
    assert!(records.len() == 1 && cut.plants == plants && cut.radius == 16.0 && cut.records > 0);
}

#[test]
fn a_dump_reads_back_as_written() {
    let (region, _, pose) = place(|[x, _, _]| if x == 3 { STONE } else { AIR });
    let light = vec![0xf0; region.cells.len()];
    let sprites = vec![Sprite { edge: 1, rgba: vec![1, 2, 3, 255] }];
    let scene = Scene { pose, dark: 4, light, region, states: states(), sprites, fluids: [0, 0], tints: [((5, -2), 0x3f_76e4)].into() };
    let mut bytes = Vec::new();
    scene.write(&mut bytes).unwrap();
    assert_eq!(Scene::read(&mut bytes.as_slice()).unwrap(), scene);
}
