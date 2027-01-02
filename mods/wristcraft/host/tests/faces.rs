//! Finding and merging on small made-up places whose answer can be counted by hand.
use watch_host::faces::{Holed, LEAF_RADII, LIMIT, Leaves, Limit, Paint, RADIUS, REACH, Record, Seen, merge, start, visible, within};
use watch_host::scene::{Pose, Quad, Region, Scene, Sprite, State};
use watch_host::shapes::{BLEND_GLASS, BLEND_WATER, FALLING, Model, RISING, Shapes};
use watch_host::textures::{HOLE, Palette, compose};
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
            sprite: u32::from(!opaque),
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
const CHEST: u16 = 7;
const FLOWING: u16 = 8;
const STAINED: u16 = 9;
const STAINED_PANE: u16 = 10;
const TINTED: u16 = 11;

/// One without holes, one with a hole in its first pixel.
fn sprites() -> Vec<Sprite> {
    let whole = [90, 90, 90, 255].repeat(256);
    let mut holed = whole.clone();
    holed[3] = 0;
    [whole, holed].map(|rgba| Sprite { edge: 16, rgba }).into()
}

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
        state("minecraft:chest[facing=north,type=single,waterlogged=false]", vec![]),
        state("minecraft:water[level=4]", vec![]),
        state("minecraft:red_stained_glass", cuboid([0.0; 3], [16.0; 3], true)),
        state("minecraft:blue_stained_glass_pane[east=false,north=false,south=false,waterlogged=false,west=false]", cuboid([7.0, 0.0, 7.0], [9.0, 16.0, 9.0], true)),
        state("minecraft:tinted_glass", cuboid([0.0; 3], [16.0; 3], true)),
    ]
}

/// A place of `at`'s blocks, the eye in the middle of block 0 0 0 looking south.
fn place(at: impl Fn([i32; 3]) -> u16) -> (Region, Shapes, Pose) {
    let mut region = Region::around([0; 3], REACH);
    for i in 0..region.cells.len() {
        region.cells[i] = at(region.position(i));
    }
    let mut shapes = Shapes::new([0; 2]);
    states().iter().for_each(|s| shapes.add(s, &sprites()));
    (region, shapes, Pose { eye: [0.5; 3], yaw: 0.0, pitch: 0.0 })
}

fn cells(region: &Region, seen: &[Seen]) -> HashSet<[i32; 3]> {
    seen.iter().map(|s| region.position(s.cell as usize)).collect()
}

#[test]
fn a_wall_hides_what_is_behind_it() {
    // endless in reach, so no step or turn sees past it
    let (region, shapes, pose) = place(|[_, _, z]| if z == 5 || z == 9 { STONE } else { AIR });
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    assert!(!seen.is_empty() && seen.iter().all(|s| s.face.side == 2 && region.position(s.cell as usize)[2] == 5));
}

#[test]
fn a_step_aside_sees_past_a_pillar() {
    // 1 wide, 3 ahead; the block 6 ahead is hidden from the middle and seen from 2 to the side
    let (region, shapes, pose) = place(|p| if p[2] == 3 && p[0] == 0 || p == [0, 0, 6] { STONE } else { AIR });
    assert!(cells(&region, &visible(&region, &shapes, &pose, &Holed::ALL)).contains(&[0, 0, 6]));
}

#[test]
fn nothing_behind_the_player_beyond_the_turn() {
    let (region, shapes, pose) = place(|p| if p == [0, 0, 10] || p == [0, 0, -10] { STONE } else { AIR });
    assert_eq!(cells(&region, &visible(&region, &shapes, &pose, &Holed::ALL)), HashSet::from([[0, 0, 10]]));
}

#[test]
fn a_closed_cave_is_left_out() {
    let hollow = |[x, y, z]: [i32; 3]| x.abs() <= 1 && y.abs() <= 1 && z.abs() <= 1 || (z - 8).abs() <= 1 && x.abs() <= 1 && y.abs() <= 1;
    let (region, shapes, pose) = place(|p| if hollow(p) { AIR } else { STONE });
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    assert!(!seen.is_empty() && cells(&region, &seen).iter().all(|p| p[2] <= 2));
}

#[test]
fn leaves_show_what_is_behind_until_they_are_solid() {
    let (region, shapes, pose) = place(|[_, _, z]| [AIR, LEAVES, STONE][usize::from(z == 4) + 2 * usize::from(z == 6)]);
    let behind = |holed| cells(&region, &visible(&region, &shapes, &pose, &holed)).iter().any(|p| p[2] == 6);
    assert!(behind(Holed::ALL) && !behind(Holed::NONE));
}

#[test]
fn the_leaf_radius_steps_down_at_once_and_up_a_step_with_room() {
    assert_eq!(LEAF_RADII, [8.0, 12.0, 16.0, 24.0]);
    let (region, shapes, pose) = place(|_| AIR);
    let moved = [pose.eye[0] + 1.0, pose.eye[1], pose.eye[2]];
    let after = |step| {
        let mut leaves = Leaves::default();
        leaves.spare = 100;
        leaves.take(step, &region, &shapes, pose.eye);
        leaves
    };
    let mut first = Leaves::default();
    first.spare = 100;
    // first set: the largest that fits
    assert_eq!(first.choose(1000, pose.eye, |i| [200, 300, 900, 1100][i]), 2);
    // still fits, and the next would fit but leaves no room
    assert_eq!(after(2).choose(1000, moved, |i| [200, 300, 990, 950][i]), 2);
    assert_eq!(after(2).choose(1000, moved, |i| [200, 300, 990, 900][i]), 3);
    // one step a set, however much room
    assert_eq!(after(0).choose(1000, moved, |_| 100), 1);
    // it does not fit: down at once
    assert_eq!(after(3).choose(1000, moved, |i| [200, 1001, 1002, 1003][i]), 0);
    // nothing fits: stays at 8 blocks
    assert_eq!(after(1).choose(1000, moved, |_| 2000), 0);
}

#[test]
fn a_leaf_that_had_holes_keeps_them_a_block_past_the_radius() {
    // its centre 8.5 blocks from the eye
    let (region, shapes, pose) = place(|p| if p == [0, 0, 8] { LEAVES } else { AIR });
    let mut leaves = Leaves::default();
    assert!(!Holed { radius: 8.0, kept: None }.holds([0, 0, 8], 8.5));
    leaves.take(3, &region, &shapes, pose.eye);
    assert!(leaves.holed(0).holds([0, 0, 8], 8.5));
    assert!(!leaves.holed(0).holds([0, 0, 8], 9.5) && !leaves.holed(0).holds([0, 1, 8], 8.5));
    assert!(!Holed::NONE.holds([0, 0, 8], 0.5), "radius 0 is all solid");
}

#[test]
fn glass_hides_no_stone_but_its_own_inner_faces() {
    let (region, shapes, pose) = place(|[x, _, z]| if (4..=5).contains(&z) && x.abs() < 3 { GLASS } else if z == 8 { STONE } else { AIR });
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    assert!(cells(&region, &seen).iter().any(|p| p[2] == 8));
    assert!(seen.iter().all(|s| !(s.face.side == 3 && region.position(s.cell as usize)[2] == 4)));
}

#[test]
fn a_floor_merges_to_strips_of_15_blocks() {
    let (region, shapes, pose) = place(|[x, y, z]| if y == -1 && (0..20).contains(&x) && (0..6).contains(&z) { STONE } else { AIR });
    let seen: Vec<Seen> = visible(&region, &shapes, &pose, &Holed::ALL).into_iter().filter(|s| s.face.side == 1).collect();
    let records = merge(&region, &seen, [0; 3], 0, &Day);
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
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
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
    let top: Vec<Seen> = visible(&region, &shapes, &pose, &Holed::ALL).into_iter().filter(|s| s.face.side == 1).collect();
    let records = merge(&region, &top, [0; 3], 0, &Day);
    // x 2 blocks, y (game z) 4 blocks, z (up) half a block below 0; up, full light; 16 x 16; slot 7; no texel offset
    assert_eq!(records[0].bytes(7), [32, 0, 64, 0, 0xf8, 0xff, 5, 16, 16, 7, 0, 0]);
}

#[test]
fn a_plant_in_block_0_has_its_corners_at_the_low_x_end() {
    let (region, shapes, _) = place(|p| if p == [0, 0, 0] { PLANT } else { AIR });
    let pose = Pose { eye: [0.5, 0.5, -3.5], yaw: 0.0, pitch: 0.0 };
    let mut records = merge(&region, &visible(&region, &shapes, &pose, &Holed::ALL), [0; 3], 0, &Day);
    records.sort_by_key(|r| r.direction);
    let got: Vec<_> = records.iter().map(|r| (r.direction, r.at, r.width, r.height)).collect();
    assert_eq!(got, [(6, [0, 0, 0], 16, 16), (7, [0, 16, 0], 16, 16)]);
}

#[test]
fn index_0_is_a_hole_and_only_where_the_bit_says_so() {
    let (_, shapes, _) = place(|_| AIR);
    let palette = Palette::new([([0, 0, 0], 1), ([90, 90, 90], 1)]);
    assert_ne!(palette.index([0, 0, 0]), HOLE);
    let holed = |m: &Model| m.faces.iter().filter(|f| f.holes).count();
    assert_eq!([STONE, LEAVES, SLAB, PLANT, GLASS, CHEST].map(|s| holed(&shapes.models[s as usize])), [0, 6, 0, 2, 6, 0]);
    for face in shapes.models.iter().flat_map(|m| &m.faces) {
        let hole = |t: u32| compose(&shapes.templates[t as usize], &sprites(), None).contains(&None);
        assert_eq!(hole(face.template), face.holes);
    }
}

#[test]
fn an_eye_under_water_sees_the_ground_and_no_water() {
    let (region, shapes, mut pose) = place(|[_, y, _]| if y < -2 { STONE } else if y < 2 { WATER } else { AIR });
    let water = |pose: &Pose| visible(&region, &shapes, pose, &Holed::ALL).iter().filter(|s| region.cells[s.cell as usize] == WATER).count();
    assert_eq!(water(&pose), 0);
    assert!(visible(&region, &shapes, &pose, &Holed::ALL).iter().any(|s| region.cells[s.cell as usize] == STONE));
    pose.eye[1] = 4.5;
    assert!(water(&pose) > 0);
}

#[test]
fn water_steps_down_to_lower_water_without_a_gap() {
    // a source, falling water two blocks high and a low flow in a row behind each other, seen from above
    let (region, shapes, mut pose) = place(|p| match p {
        [_, -1 | -2, 5] | [_, -2, 4] => WATER,
        [_, -2, 3] => FLOWING,
        [_, y, _] if y < -2 => STONE,
        _ => AIR,
    });
    pose.eye = [0.5, 1.5, -1.5];
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    let north = |z: i32| seen.iter().filter(|s| region.position(s.cell as usize) == [0, -2, z] && s.face.side == 2).map(|s| s.face.rect).collect::<Vec<_>>();
    assert_eq!(north(4), [[0, 7, 16, 14]]);
    assert_eq!(north(5), [[0, 14, 16, 16]]);
    let turned = |z: i32| seen.iter().any(|s| region.position(s.cell as usize)[2] == z && s.face.side == 3 && region.cells[s.cell as usize] != STONE);
    assert!(!turned(3) && !turned(4));
}

#[test]
fn a_chest_is_a_plain_box() {
    let (region, shapes, pose) = place(|p| match p {
        [0, -1, 4] => CHEST,
        [_, y, _] if y < -1 => STONE,
        _ => AIR,
    });
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    let top = |cell: [i32; 3]| seen.iter().find(|s| region.position(s.cell as usize) == cell && s.face.side == 1).map(|s| (s.face.rect, s.face.depth));
    assert_eq!(top([0, -1, 4]), Some(([1, 1, 15, 15], 14)));
    let side = shapes.models[CHEST as usize].faces[0];
    assert_eq!(compose(&shapes.templates[side.template as usize], &sprites(), None), [Some([0x70, 0x52, 0x24]); 256]);
}

#[test]
fn the_limit_takes_plants_first_and_holds() {
    let (region, shapes, pose) = place(|[x, y, z]| if y == -1 && (x + z) % 2 == 0 { PLANT } else if y == -2 { STONE } else { AIR });
    let open = visible(&region, &shapes, &pose, &Holed::ALL);
    // no leaves here: every radius finds the same
    let cut_to = |limit: Limit| -> (Vec<Record>, _) { within(&region, &shapes, open.clone(), |_| open.clone(), &pose, 0, &Day, limit, &mut Leaves::default()) };
    let (whole, cut) = cut_to(usize::MAX.into());
    assert!(cut.leaves == 24.0 && cut.plants == 0);
    let plants = open.iter().filter(|s| s.plant).count();
    let limit = whole.len() - plants / 2;
    let (records, cut) = cut_to(Limit { solid: whole.len() - 1, all: usize::MAX });
    assert_eq!((records.len(), cut.leaves, cut.plants, cut.records), (whole.len(), 8.0, 0, 0), "the threshold only turns leaves solid");
    let (records, cut) = cut_to(limit.into());
    assert!(records.len() <= limit && cut.leaves == 8.0 && cut.plants >= plants / 2 && cut.radius == 24.0 && cut.records == 0);
    let (records, cut) = cut_to(1.into());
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

#[test]
fn blend_marks_water_and_all_stained_glass_and_leaves_plain_and_tinted_zero() {
    let (region, shapes, pose) = place(|p| match p {
        [-2, -1, 4] => WATER,
        [-1, 0, 4] => STAINED,
        [0, 0, 4] => STAINED_PANE,
        [1, 0, 4] => GLASS,
        [2, 0, 4] => TINTED,
        [_, -2, _] => STONE,
        _ => AIR,
    });
    // plain glass stays cut-out (holes), tinted glass stays opaque (covers all 6, solid 16)
    assert!(shapes.models[GLASS as usize].faces.iter().all(|f| f.holes && f.blend == 0));
    assert!(shapes.models[TINTED as usize].covers == [true; 6] && shapes.models[TINTED as usize].solid == 16);
    assert!(shapes.models[TINTED as usize].faces.iter().all(|f| !f.holes && f.blend == 0));
    assert!(shapes.models[STAINED as usize].covers == [false; 6] && shapes.models[STAINED as usize].solid == 0 && shapes.models[STAINED as usize].merges);

    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    let blend_of = |cell: [i32; 3]| -> Vec<u8> {
        let one: Vec<Seen> = seen.iter().copied().filter(|s| region.position(s.cell as usize) == cell).collect();
        merge(&region, &one, [0; 3], 0, &Day).into_iter().map(|r| r.bytes(0)[11]).collect()
    };
    assert!(!blend_of([-2, -1, 4]).is_empty() && blend_of([-2, -1, 4]).iter().all(|&b| b == BLEND_WATER));
    assert!(!blend_of([-1, 0, 4]).is_empty() && blend_of([-1, 0, 4]).iter().all(|&b| b == BLEND_GLASS));
    assert!(!blend_of([0, 0, 4]).is_empty() && blend_of([0, 0, 4]).iter().all(|&b| b == BLEND_GLASS));
    assert!(!blend_of([1, 0, 4]).is_empty() && blend_of([1, 0, 4]).iter().all(|&b| b == 0));
    assert!(!blend_of([2, 0, 4]).is_empty() && blend_of([2, 0, 4]).iter().all(|&b| b == 0));

    // all 16 colours of stained glass and pane get 3; plain glass pane gets 0
    let mut all = Shapes::new([0; 2]);
    let colours = ["white", "orange", "magenta", "light_blue", "yellow", "lime", "pink", "gray", "light_gray", "cyan", "purple", "blue", "brown", "green", "red", "black"];
    for c in colours {
        for suffix in ["_stained_glass", "_stained_glass_pane"] {
            let idx = all.models.len();
            all.add(&State { name: format!("minecraft:{c}{suffix}"), quads: cuboid([0.0; 3], [16.0; 3], true) }, &sprites());
            assert!(all.models[idx].faces.iter().all(|f| f.blend == BLEND_GLASS), "{c}{suffix}");
        }
    }
    let plain_pane = all.models.len();
    all.add(&State { name: "minecraft:glass_pane[north=true]".into(), quads: cuboid([7.0, 0.0, 0.0], [9.0, 16.0, 9.0], false) }, &sprites());
    assert!(all.models[plain_pane].faces.iter().all(|f| f.blend == 0));
}

#[test]
fn ground_under_water_and_wall_behind_stained_glass_are_seen_without_inner_water_faces() {
    // 2-deep water pool over stone bed, stained glass wall (2 blocks thick) before stone wall, and a water face behind another water face
    let (region, shapes, mut pose) = place(|[x, y, z]| match (x, y, z) {
        (_, y, _) if y < -4 => STONE,
        (x, y, z) if (-3..=3).contains(&x) && (-4..=-2).contains(&y) && (2..=7).contains(&z) => WATER,
        (_, y, _) if y < -1 => STONE,
        // water curtain at z=4, another water block behind it at z=7 (above the pool, not touching it)
        (x, 0, 4) if (-1..=1).contains(&x) => WATER,
        (0, 0, 7) => WATER,
        // 2-thick stained glass at z=9..=10 before a stone wall at z=12
        (x, y, z) if (-2..=2).contains(&x) && (0..=2).contains(&y) && (9..=10).contains(&z) => STAINED,
        (x, y, 12) if (-2..=2).contains(&x) && (0..=2).contains(&y) => STONE,
        _ => AIR,
    });
    pose.pitch = 20.0;
    let seen = visible(&region, &shapes, &pose, &Holed::ALL);
    // stone riverbed under water is seen
    assert!(seen.iter().any(|s| region.position(s.cell as usize) == [0, -5, 4] && s.face.side == 1));
    // stone wall behind stained glass is seen
    assert!(seen.iter().any(|s| region.position(s.cell as usize) == [0, 1, 12] && s.face.side == 2));
    // no faces between water cells (internal side or horizontal faces of the pool)
    let inner_water = seen.iter().any(|s| {
        let p = region.position(s.cell as usize);
        region.cells[s.cell as usize] == WATER && (2..=7).contains(&p[2]) && (-4..=-2).contains(&p[1]) && (s.face.side != 1 || p[1] != -2)
    });
    assert!(!inner_water, "no internal faces between water cells");
    // no face between adjacent stained glass of the same colour
    assert!(seen.iter().all(|s| !(region.position(s.cell as usize) == [0, 1, 9] && s.face.side == 3)));
    // water face behind another water surface is seen (prototype flaw avoided)
    assert!(seen.iter().any(|s| region.position(s.cell as usize) == [0, 0, 7] && s.face.blend == BLEND_WATER));
}

#[test]
fn the_limit_of_1500_holds_with_a_river_in_view_and_cuts_leaves_then_plants_first() {
    // river channel in front, checkerboard of leaves and plants above so uncut records exceed 1,500
    let (region, shapes, mut pose) = place(|[x, y, z]| {
        if y < -3 {
            STONE
        } else if y < -1 && (-6..=6).contains(&x) && (2..=22).contains(&z) {
            WATER
        } else if y < -1 {
            STONE
        } else if y == -1 && (2..=22).contains(&z) && (x + z).rem_euclid(2) == 0 && x.abs() > 6 {
            PLANT
        } else if (2..=5).contains(&y) && (10..=22).contains(&z) && (-12..=12).contains(&x) && (x + y + z).rem_euclid(2) == 0 {
            LEAVES
        } else {
            AIR
        }
    });
    pose.pitch = 10.0;
    let search = |h: &Holed| visible(&region, &shapes, &pose, h);
    let open = search(&Holed::ALL);
    let uncut = merge(&region, &open, [0; 3], 0, &Day);
    assert!(uncut.len() > LIMIT, "test scene must exceed 1,500 uncut (got {})", uncut.len());
    assert!(uncut.iter().any(|r| r.blend == BLEND_WATER), "river must be in view");
    let mut leaves = Leaves::default();
    let (records, cut) = within(&region, &shapes, open, search, &pose, 0, &Day, LIMIT, &mut leaves);
    assert!(records.len() <= LIMIT);
    // leaves turn solid first before plants, radius or records are cut
    assert!(cut.leaves < RADIUS, "far leaves turn solid first: {cut:?}");
    assert_eq!((cut.plants, cut.radius, cut.records), (0, RADIUS, 0), "only leaves needed to be cut here: {cut:?}");
}

#[test]
fn fluid_faces_take_the_max_of_their_cell_and_the_cell_above_or_below() {
    struct Map(std::collections::HashMap<[i32; 3], u8>, Region);
    impl Paint for Map {
        fn light(&self, cell: u32) -> u8 {
            self.0.get(&self.1.position(cell as usize)).copied().unwrap_or(0)
        }
        fn tint(&self, _: u32, _: i32) -> u32 {
            0x3f_76e4
        }
    }
    // Floating water at [0, 0, 4] so top (side 1), north side (side 2) and bottom (side 0) are all open.
    let (region, shapes, mut pose) = place(|p| if p == [0, 0, 4] { WATER } else { AIR });
    pose.eye = [0.5, 0.5, 0.5];
    let seen: Vec<Seen> = visible(&region, &shapes, &pose, &Holed::ALL)
        .into_iter()
        .filter(|s| region.position(s.cell as usize) == [0, 0, 4])
        .collect();
    let by_side = |side: u8| seen.iter().find(|s| s.face.side == side).copied().expect("fluid face");
    let (top, side, bottom) = (by_side(1), by_side(2), by_side(0));

    // Open sky: cell has sky 14 (0xe0), cell above has sky 15 (0xf0) -> top and side take max = 15 (level 0, not 1).
    let open = Map([([0, 0, 4], 0xe0), ([0, 1, 4], 0xf0)].into(), region.clone());
    assert_eq!(top.light(&open), 0xf0);
    assert_eq!(side.light(&open), 0xf0);
    let recs = merge(&region, &[top], [0; 3], 0, &open);
    assert_eq!(recs[0].light, 0);

    // Under a ceiling: cell has block light 12 (0x0c), cell above is dark (0x00) -> max keeps 0x0c.
    let roof = Map([([0, 0, 4], 0x0c), ([0, 1, 4], 0x00)].into(), region.clone());
    assert_eq!(top.light(&roof), 0x0c);
    assert_eq!(side.light(&roof), 0x0c);

    // Underside takes max(cell - UP, cell) per channel.
    let under = Map([([0, 0, 4], 0x2a), ([0, -1, 4], 0xf4)].into(), region.clone());
    assert_eq!(bottom.light(&under), 0xfa);

    // Found::wants requests both cell and neighbour so Paints holds both cells.
    let (lit, _) = watch_host::set::Found { seen, ms: 0.0 }.wants();
    let want: HashSet<[i32; 3]> = lit.into_iter().map(|i| region.position(i as usize)).collect();
    assert!(want.contains(&[0, 0, 4]) && want.contains(&[0, 1, 4]) && want.contains(&[0, -1, 4]));
}

#[test]
fn palette_levels_round_to_nearest_rgb565_and_clamp_at_the_top() {
    let palette = Palette::new([([0, 0, 0], 1), ([15, 7, 15], 1), ([255, 255, 255], 1)]);
    let levels = palette.levels();
    let at = |rgb: [u8; 3]| levels[0][palette.index(rgb) as usize];
    // Top clamps to 31/63/31 (0xffff) with no overflow across channels.
    assert_eq!(at([255, 255, 255]), 0xffff);
    assert_eq!(at([0, 0, 0]), 0x0000);
    // [15, 7, 15] rounds to (2, 2, 2) in 5/6/5 instead of truncating to (1, 1, 1).
    assert_eq!(at([15, 7, 15]), (2 << 11) | (2 << 5) | 2);
}

#[test]
fn palette_spread_tints_keeps_rare_hues_among_many_greens() {
    let mut shapes = Shapes::new([0; 2]);
    let sprites = sprites();
    states().iter().for_each(|s| shapes.add(s, &sprites));
    // 300 green tints plus lily pad (0x208030) and water (0x3f76e4): integer-sort stride used to skip water.
    let mut tints: Vec<u32> = (0..300u32).map(|i| 0x55_743b + (i / 16) * 0x01_0000 + (i % 16) * 0x00_0100).collect();
    tints.push(0x20_8030);
    tints.push(0x3f_76e4);
    let pal = watch_host::set::palette(&shapes, &sprites, &tints);
    // Water sprite is 90 gray tinted by 0x3f76e4 -> [22, 41, 80].
    let target = [22u8, 41, 80];
    let got = pal.colours[pal.index(target) as usize];
    let err: i32 = (0..3).map(|k| (i32::from(got[k]) - i32::from(target[k])).abs()).sum();
    assert!(err <= 15, "water colour missed: target={target:?} got={got:?} L1_sum={err}");
}

#[test]
fn leaves_within_eight_blocks_keep_holes_even_over_limit() {
    // Near leaf at z=4 (3.5 blocks) plus many stone blocks behind/around so even step 0 exceeds limit.
    let (region, shapes, pose) = place(|[x, y, z]| {
        if [x, y, z] == [0, 0, 4] {
            LEAVES
        } else if y == -1 && (6..=16).contains(&z) && (-6..=6).contains(&x) && (x + z) % 2 == 0 {
            PLANT
        } else if y == -2 && (2..=18).contains(&z) && (-6..=6).contains(&x) {
            STONE
        } else {
            AIR
        }
    });
    let search = |h: &Holed| visible(&region, &shapes, &pose, h);
    let mut leaves = Leaves::default();
    let found = search(&leaves.holed(leaves.first(pose.eye)));
    let (records, cut) = within(&region, &shapes, found, search, &pose, 0, &Day, 20, &mut leaves);
    assert!(LEAF_RADII[0] >= 8.0);
    assert_eq!(cut.leaves, 8.0, "near leaf radius never drops below 8: {cut:?}");
    assert!(records.len() <= 20);
    assert!(records.iter().any(|r| r.holes && r.direction < 6), "near leaf at z=4 keeps holes: {records:?}");
}

#[test]
fn leaf_radius_stays_fixed_while_only_turning() {
    // Looking +z: sparse (fits at 24); looking -z: leaf wall at z=-10 (> 8 blocks) hiding dense plants at z=-12.
    let (region, shapes, pose) = place(|[x, y, z]| {
        if z == 4 && x == 0 && y == 0 {
            LEAVES
        } else if z == -10 && (-4..=4).contains(&x) && (-2..=2).contains(&y) {
            LEAVES
        } else if z == -12 && (-4..=4).contains(&x) && (-2..=2).contains(&y) {
            PLANT
        } else {
            AIR
        }
    });
    let search_at = |p: &Pose, h: &Holed| visible(&region, &shapes, p, h);
    let mut leaves = Leaves::default();
    let found0 = search_at(&pose, &leaves.holed(leaves.first(pose.eye)));
    let (_, cut0) = within(&region, &shapes, found0, |h| search_at(&pose, h), &pose, 0, &Day, 60, &mut leaves);
    assert_eq!(cut0.leaves, 24.0);

    // Turn 180 deg at the exact same eye: radius stays 24.0 despite exceeding 60 uncut records.
    let turned = Pose { yaw: 180.0, ..pose };
    let found1 = search_at(&turned, &leaves.holed(leaves.first(turned.eye)));
    let (records1, cut1) = within(&region, &shapes, found1, |h| search_at(&turned, h), &turned, 0, &Day, 60, &mut leaves);
    assert!(records1.len() <= 60);
    assert_eq!(cut1.leaves, 24.0, "turning alone must not drop leaf radius: {cut1:?}");

    // Move the eye: now radius drops down to 8.0 so z=-10 turns solid and hides z=-12.
    let moved = Pose { eye: [pose.eye[0], pose.eye[1], pose.eye[2] - 0.5], ..turned };
    let found2 = search_at(&moved, &leaves.holed(leaves.first(moved.eye)));
    let (records2, cut2) = within(&region, &shapes, found2, |h| search_at(&moved, h), &moved, 0, &Day, 60, &mut leaves);
    assert!(records2.len() <= 60);
    assert_eq!(cut2.leaves, 8.0, "moving eye allows radius drop: {cut2:?}");

    // Turn back to +z without moving: radius stays locked at 8.0 even with plenty of spare records.
    let back = Pose { yaw: 0.0, ..moved };
    let found3 = search_at(&back, &leaves.holed(leaves.first(back.eye)));
    let (_, cut3) = within(&region, &shapes, found3, |h| search_at(&back, h), &back, 0, &Day, 60, &mut leaves);
    assert_eq!(cut3.leaves, 8.0, "turning alone must not step leaf radius up: {cut3:?}");
}

#[test]
fn over_limit_drops_faces_seen_only_through_leaf_holes_farthest_first() {
    // Leaf wall at z=4 (<= 8 blocks) hides stone at z=6 (near) and z=18 (far) plus mid leaves at z=10..12 (> 8 blocks).
    let (region, shapes, pose) = place(|[x, y, z]| {
        if z == 4 && (-6..=6).contains(&x) && (-6..=6).contains(&y) {
            LEAVES
        } else if [x, y, z] == [0, 0, 6] || [x, y, z] == [0, 0, 18] {
            STONE
        } else if [x, y, z] == [-1, 0, 2] {
            PLANT
        } else if (10..=12).contains(&z) && (-4..=4).contains(&x) && (1..=3).contains(&y) && (x + y + z).rem_euclid(2) == 0 {
            LEAVES
        } else {
            AIR
        }
    });
    let zero = watch_host::faces::origin(&pose);
    let search_at = |p: &Pose, h: &Holed| visible(&region, &shapes, p, h);
    let all_seen = visible(&region, &shapes, &pose, &Holed::ALL);
    let far_faces = all_seen.iter().filter(|s| region.position(s.cell as usize) == [0, 0, 18]).count();
    let all_records = merge(&region, &all_seen, zero, 0, &Day);
    let direct_count = merge(&region, &visible(&region, &shapes, &pose, &Holed::NONE), zero, 0, &Day).len();
    // Lock radius at 24.0 looking away, then turn to pose so radius stays 24.0 and limit forces through-hole cut.
    let away = Pose { yaw: 180.0, ..pose };
    let mut leaves = Leaves::default();
    let found_away = search_at(&away, &leaves.holed(leaves.first(away.eye)));
    within(&region, &shapes, found_away, |h| search_at(&away, h), &away, 0, &Day, LIMIT, &mut leaves);

    let limit = all_records.len() - far_faces;
    assert!(far_faces > 0 && limit > direct_count);
    let found = search_at(&pose, &leaves.holed(leaves.first(pose.eye)));
    let (records, cut) = within(&region, &shapes, found, |h| search_at(&pose, h), &pose, 0, &Day, limit, &mut leaves);
    assert!(records.len() <= limit);
    assert_eq!(cut.leaves, 24.0);
    assert!(cut.behind_leaves > 0 && cut.plants == 0 && cut.radius == 24.0 && cut.records == 0, "through-leaf faces drop before plants/radius/records: {cut:?}");
    let near_stone_z = (6 - zero[2]) * 16;
    let far_stone_z = (18 - zero[2]) * 16;
    assert!(records.iter().any(|r| r.direction == 2 && r.at[1] == near_stone_z), "near stone behind leaf holes stays");
    assert!(!records.iter().any(|r| r.direction == 2 && r.at[1] == far_stone_z), "farthest stone behind leaf holes drops first");

    // When the eye moves, radius drops to 8.0 BEFORE dropping faces behind near leaf holes.
    let moved = Pose { eye: [pose.eye[0], pose.eye[1], pose.eye[2] + 0.2], ..pose };
    let at_8 = merge(&region, &visible(&region, &shapes, &moved, &Holed { radius: 8.0, kept: None }), watch_host::faces::origin(&moved), 0, &Day).len();
    assert!(at_8 < all_records.len(), "far leaf cluster at z=10..12 makes R=24 larger than R=8");
    let found_m = search_at(&moved, &leaves.holed(leaves.first(moved.eye)));
    let (records_m, cut_m) = within(&region, &shapes, found_m, |h| search_at(&moved, h), &moved, 0, &Day, at_8, &mut leaves);
    assert!(records_m.len() <= at_8);
    assert_eq!((cut_m.leaves, cut_m.behind_leaves, cut_m.plants), (8.0, 0, 0), "moving eye shrinks radius down to 8 before dropping through-hole faces: {cut_m:?}");
}

const FROM: Pose = Pose { eye: [0.5, 64.0, 0.5], yaw: 175.0, pitch: 10.0 };

/// A set made at `FROM`, the next one allowed, no block changed.
fn again(to: Pose) -> bool {
    start(false, true, false, &FROM, &to)
}

#[test]
fn a_turn_starts_a_set_at_15_degrees_the_short_way_round() {
    assert!(!again(FROM));
    for (yaw, starts) in [(160.1, false), (159.9, true), (-170.1, false), (-169.9, true), (-175.0, false), (535.0, false)] {
        assert_eq!(again(Pose { yaw, ..FROM }), starts, "yaw {yaw}");
    }
    for (pitch, starts) in [(24.9, false), (25.1, true), (-4.9, false), (-5.1, true)] {
        assert_eq!(again(Pose { pitch, ..FROM }), starts, "pitch {pitch}");
    }
}

#[test]
fn any_step_of_the_eye_starts_a_set() {
    for axis in 0..3 {
        for (step, starts) in [(5e-7, false), (2e-6, true), (-2e-6, true), (0.03, true)] {
            let mut to = FROM;
            to.eye[axis] += step;
            assert_eq!(again(to), starts, "axis {axis} step {step}");
        }
    }
}

#[test]
fn a_block_change_and_the_first_set_need_no_movement_and_only_the_first_no_rate() {
    assert!(start(false, true, true, &FROM, &FROM));
    assert!(!start(false, false, true, &FROM, &FROM));
    assert!(!start(false, false, false, &FROM, &Pose { yaw: 0.0, ..FROM }));
    assert!(start(true, false, false, &FROM, &FROM));
}
