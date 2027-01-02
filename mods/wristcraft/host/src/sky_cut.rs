//! W2r: what leaving the near cube out of the sky picture changes in the watch's view. `w2h sky WALK.scene VILLAGE.scene OUT_DIR`: half turns of a
//! standing player (forest edge, among trees, village, open plain of the village dump) and felled trunks (the forest's, and 5 logs set up on the plain), today against the cut; `w2r-turn.csv`, `w2r-turn-frames.csv`, `w2r-fell.csv` and 240 px pairs
//! (today | cut, game textures: never into a repo) into OUT_DIR.
//! Model: standing, so the picture's eye is the player's (e = 0) and all six faces are on the watch; a set is shown `SHOWN` after its start and the next
//! starts when it is shown; truth is every face to 48 blocks.
use crate::candidates::{Kinds, part_of};
use crate::draw::{Flat, Picture, draw_near};
use crate::faces::{self, LIMIT, Leaves, Reach, Record, exposed_within, merge, origin, within};
use crate::report::World;
use crate::ring_sweep::spots;
use crate::scene::{Pose, Scene, Sprite};
use crate::session::near_cut;
use crate::textures::Palette;
use crate::water::{FACE, HALF, SIDE, apart, face_of, face_pose, painted, point, ray, right, texel_of};
use crate::{png, set};

/// Seconds from a set's start to its `shown`: the upper end of the 250-300 ms measured.
const SHOWN: f64 = 0.3;
/// A set starts at most this often, seconds (world.rs `PER_SECOND` 4).
const APART: f64 = 0.25;
/// The first frame after the turn began, where the first set of it starts.
const FIRST: f64 = 1.0 / 60.0;
/// Seconds between the frames drawn.
const STEP: f64 = 0.05;
const PITCH: f32 = 5.0;
/// Spots of a place, and the yaws turned from at each.
const SPOTS: usize = 4;
const FROM: [f32; 2] = [0.0, 90.0];
const THREADS: usize = 3;
const DARK: u8 = 5;

const KINDS: [&str; 8] = ["near", "far_right", "far_for_near", "wrong", "dark", "void", "sky_wrong", "sky_right"];
const NEAR: usize = 0;
const RIGHT: usize = 1;
const FAR_FOR_NEAR: usize = 2;
const WRONG: usize = 3;
const CAVE: usize = 4;
const VOID: usize = 5;
const SKY_WRONG: usize = 6;
const SKY_RIGHT: usize = 7;
/// What of a picture a person would call wrong.
const BAD: [usize; 5] = [FAR_FOR_NEAR, WRONG, CAVE, VOID, SKY_WRONG];

/// Records ready to draw, and each one's light level.
struct Drawn {
    flats: (Vec<Flat>, Vec<[u8; 256]>),
    light: Vec<u8>,
    zero: [i32; 3],
}

impl Drawn {
    fn new(kinds: &Kinds, sprites: &[Sprite], palette: &Palette, records: &[Record], zero: [i32; 3]) -> Self {
        Self { flats: painted(kinds, sprites, palette, records), light: records.iter().map(|r| r.light).collect(), zero }
    }
    fn draw(&self, levels: &[[u16; 256]; 8], pose: &Pose, view: (usize, f32), near: f32) -> Picture {
        draw_near(&self.flats.0, &self.flats.1, levels, self.zero, pose, view, near)
    }
}

/// One place of a dump to measure at.
struct Place<'a> {
    w: &'a World,
    palette: &'a Palette,
    levels: [[u16; 256]; 8],
}

impl Place<'_> {
    /// Every face to 48 blocks of `part`: what the game's own picture and the truth are made of.
    fn whole(&self, part: &Scene, eye: [f64; 3]) -> Drawn {
        let pose = Pose { eye, yaw: 0.0, pitch: 0.0 };
        let zero = origin(&pose);
        let seen = exposed_within(&part.region, &self.w.kinds.shapes, &pose, &faces::Holed::ALL, Reach { from: 0.0, to: 48.0, step: 2 });
        Drawn::new(&self.w.kinds, &self.w.scene.sprites, self.palette, &merge(&part.region, &seen, zero, part.dark, part), zero)
    }

    /// The mod's face set for `pose`, and the near cut its radius allows.
    fn set(&self, part: &Scene, pose: &Pose) -> (Drawn, f32) {
        let kinds = &self.w.kinds;
        let mut leaves = Leaves::default();
        let search = |holed: &faces::Holed| kinds.seen(&part.region, pose, holed);
        let found = search(&leaves.holed(leaves.first(pose.eye)));
        let (records, cut) = within(&part.region, &kinds.shapes, found, search, pose, part.dark, part, LIMIT, &mut leaves);
        (Drawn::new(kinds, &self.w.scene.sprites, self.palette, &records, origin(pose)), near_cut(cut.radius))
    }

    /// The six faces of the sky cube from `eye` with the near plane at `near`.
    fn sky(&self, whole: &Drawn, eye: [f64; 3], near: f32) -> Vec<Picture> {
        (0..6).map(|f| whole.draw(&self.levels, &face_pose(f, eye), (FACE, 45.0), near)).collect()
    }
}

/// What the sky picture taken at `eye` shows along `r` from there: where, the light level and the colour.
fn sample(sky: &[Picture], light: &[u8], eye: [f64; 3], r: [f64; 3]) -> Option<([f64; 3], u8, [u8; 3])> {
    let face = face_of(r);
    let i = texel_of(face, r);
    let picture = &sky[face];
    let t = f64::from(picture.depth[i]) / 16.0;
    let ahead = r.map(f64::abs).into_iter().fold(0.0, f64::max);
    t.is_finite().then(|| {
        let at = std::array::from_fn(|k| eye[k] + r[k] / ahead * t);
        (at, light[picture.hit[i].0 as usize], [picture.rgb[3 * i], picture.rgb[3 * i + 1], picture.rgb[3 * i + 2]])
    })
}

/// The kind of what the picture shows at a pixel the set leaves open; `cube`: half side of the cube the cut leaves out.
fn kind(shows: Option<([f64; 3], u8, [u8; 3])>, truth: Option<[f64; 3]>, eye: [f64; 3], r: [f64; 3], cube: f32) -> usize {
    let Some((at, light, _)) = shows else {
        return if r[1] < 0.0 { VOID } else if truth.is_some() { SKY_WRONG } else { SKY_RIGHT };
    };
    if (0..3).all(|k| (at[k] - eye[k]).abs() < f64::from(cube) - 0.02) {
        NEAR
    } else if right(Some(at), truth, eye) {
        RIGHT
    } else if light >= DARK {
        CAVE
    } else if truth.is_some_and(|t| apart(t, eye) < apart(at, eye)) {
        FAR_FOR_NEAR
    } else {
        WRONG
    }
}

/// Pixels of one frame without a near face, and what each of the two pictures (today, cut) shows there.
#[derive(Clone, Copy, Default)]
struct Count {
    open: u32,
    kinds: [[u32; 8]; 2],
}

fn count(set: &Picture, truth: &Picture, pose: &Pose, skies: &[Vec<Picture>; 2], light: &[u8], cube: f32) -> Count {
    let mut out = Count::default();
    for i in (0..SIDE * SIDE).filter(|&i| !set.depth[i].is_finite()) {
        let r = ray(pose, i);
        let truth = point(truth, pose, i);
        out.open += 1;
        for (sky, into) in skies.iter().zip(&mut out.kinds) {
            into[kind(sample(sky, light, pose.eye, r), truth, pose.eye, r, cube)] += 1;
        }
    }
    out
}

/// The watch's view: its faces over the sky picture; dark grey where nothing is below the horizon.
fn view(set: &Picture, pose: &Pose, sky: &[Picture], light: &[u8]) -> Vec<u8> {
    let mut out = set.rgb.clone();
    for i in (0..SIDE * SIDE).filter(|&i| !set.depth[i].is_finite()) {
        let r = ray(pose, i);
        let colour = sample(sky, light, pose.eye, r).map_or(if r[1] < 0.0 { [40, 40, 40] } else { [120, 170, 255] }, |s| s.2);
        out[3 * i..3 * i + 3].copy_from_slice(&colour);
    }
    out
}

/// Today left, the cut right.
fn pair(path: &str, today: &[u8], cut: &[u8]) {
    const GAP: usize = 4;
    let width = 2 * SIDE + GAP;
    let mut rgb = vec![255; width * SIDE * 3];
    for y in 0..SIDE {
        for (x, from) in [(0, today), (SIDE + GAP, cut)] {
            rgb[(y * width + x) * 3..(y * width + x + SIDE) * 3].copy_from_slice(&from[y * SIDE * 3..(y + 1) * SIDE * 3]);
        }
    }
    std::fs::write(path, png::encode(&rgb, width as u32, SIDE as u32)).expect("picture");
}

struct Turn {
    eye: [f64; 3],
    from: f32,
    seconds: f64,
}

/// A turn's yaw at `t`: half a turn in `seconds`.
fn yaw(from: f32, seconds: f64, t: f64) -> f32 {
    from + 180.0 * (t / seconds).clamp(0.0, 1.0) as f32
}

/// The sets of a turn: start time and the yaw looked at then; the last one is of the final look.
fn starts(seconds: f64) -> Vec<f64> {
    let mut out = vec![FIRST];
    while out[out.len() - 1] < seconds {
        out.push(out[out.len() - 1] + SHOWN.max(APART));
    }
    out
}

fn mean(v: impl Iterator<Item = f64>) -> f64 {
    let (sum, n) = v.fold((0.0, 0usize), |(s, n), x| (s + x, n + 1));
    sum / n.max(1) as f64
}

const PIXELS: f64 = (SIDE * SIDE) as f64;

struct Measured {
    turn: usize,
    frames: Vec<Count>,
}

fn turns(w: &World, palette: &Palette, names: &[(String, Vec<[f64; 3]>)], out: &str, frames_csv: &mut Vec<String>, rows: &mut Vec<String>) {
    let place = Place { w, palette, levels: palette.levels() };
    for (name, eyes) in names {
        let n = SPOTS.min(eyes.len());
        let mut list = Vec::new();
        for k in 0..n {
            let eye = eyes[(k * eyes.len() + eyes.len() / 2) / n];
            for from in FROM {
                for seconds in [0.3, 1.0] {
                    list.push(Turn { eye, from, seconds });
                }
            }
        }
        // per spot: what all its turns share
        let mut done: Vec<Measured> = Vec::new();
        let mut worst: Vec<Option<(u32, usize, usize)>> = vec![None; 2];
        let mut shared = Vec::new();
        for spot in list.chunks(2 * FROM.len()) {
            let eye = spot[0].eye;
            let part = part_of(&w.scene, eye, 52);
            let whole = place.whole(&part, eye);
            let sets: Vec<Vec<(Drawn, f32)>> = spot
                .iter()
                .map(|turn| {
                    let yaws = std::iter::once(turn.from).chain(starts(turn.seconds).into_iter().map(|s| yaw(turn.from, turn.seconds, s)));
                    yaws.map(|y| place.set(&part, &Pose { eye, yaw: y, pitch: PITCH })).collect()
                })
                .collect();
            // the faces are taken standing before the turn, under the set in force then; nothing renews them during it
            let skies: Vec<[Vec<Picture>; 2]> = sets.iter().map(|s| [place.sky(&whole, eye, 0.0), place.sky(&whole, eye, s[0].1)]).collect();
            let frame = |turn: &Turn, sets: &[(Drawn, f32)], f: usize| -> (Picture, Pose, Picture) {
                let t = f as f64 * STEP;
                let shown = starts(turn.seconds).iter().take_while(|&&s| s + SHOWN <= t + 1e-9).count();
                let pose = Pose { eye, yaw: yaw(turn.from, turn.seconds, t), pitch: PITCH };
                (sets[shown].0.draw(&place.levels, &pose, (SIDE, HALF), 0.0), pose, whole.draw(&place.levels, &pose, (SIDE, HALF), 0.0))
            };
            let one = |k: usize| -> Vec<Count> {
                let turn = &spot[k];
                let last = starts(turn.seconds).last().expect("a set") + SHOWN;
                (0..=(last / STEP).ceil() as usize)
                    .map(|f| {
                        let (set, pose, truth) = frame(turn, &sets[k], f);
                        count(&set, &truth, &pose, &skies[k], &whole.light, sets[k][0].1)
                    })
                    .collect()
            };
            let counted: Vec<Vec<Count>> = std::thread::scope(|scope| {
                let mut all: Vec<Vec<Count>> = Vec::new();
                for from in (0..spot.len()).step_by(THREADS) {
                    let parts: Vec<_> = (from..spot.len().min(from + THREADS)).map(|k| scope.spawn({ let one = &one; move || one(k) })).collect();
                    all.extend(parts.into_iter().map(|p| p.join().expect("turn")));
                }
                all
            });
            for (k, frames) in counted.into_iter().enumerate() {
                let speed = usize::from(spot[k].seconds > 0.5);
                let index = done.len();
                for (f, c) in frames.iter().enumerate() {
                    // the worst the cut adds
                    let wrong = |v: usize| BAD.iter().map(|&b| c.kinds[v][b]).sum::<u32>();
                    let bad = wrong(1).saturating_sub(wrong(0));
                    if worst[speed].is_none_or(|(most, ..)| bad > most) {
                        worst[speed] = Some((bad, index, f));
                    }
                }
                done.push(Measured { turn: index, frames });
            }
            shared.push((part, whole, sets, skies));
        }
        for (speed, worst) in worst.iter().enumerate() {
            let Some((bad, index, f)) = *worst else { continue };
            let per_spot = 2 * FROM.len();
            let (_, whole, sets, skies) = &shared[index / per_spot];
            let (turn, k) = (&list[index], index % per_spot);
            let t = f as f64 * STEP;
            let shown = starts(turn.seconds).iter().take_while(|&&s| s + SHOWN <= t + 1e-9).count();
            let pose = Pose { eye: turn.eye, yaw: yaw(turn.from, turn.seconds, t), pitch: PITCH };
            let set = sets[k][shown].0.draw(&place.levels, &pose, (SIDE, HALF), 0.0);
            let file = format!("{out}/turn-{name}-{}.png", ["03s", "1s"][speed]);
            pair(&file, &view(&set, &pose, &skies[k][0], &whole.light), &view(&set, &pose, &skies[k][1], &whole.light));
            println!("PICTURE {file} t_ms={:.0} cut_adds_wrong={:.1}% of view", t * 1000.0, 100.0 * f64::from(bad) / PIXELS);
        }
        for (seconds, speed) in [(0.3, 0), (1.0, 1)] {
            let of: Vec<&Measured> = done.iter().filter(|m| usize::from(list[m.turn].seconds > 0.5) == speed).collect();
            let frames = of[0].frames.len();
            let at = |f: usize, g: &dyn Fn(&Count) -> u32| mean(of.iter().map(|m| 100.0 * f64::from(g(&m.frames[f])) / PIXELS));
            for f in 0..frames {
                let kinds: Vec<String> = (0..2).flat_map(|v| (0..8).map(move |k| (v, k))).map(|(v, k)| format!("{:.2}", at(f, &|c| c.kinds[v][k]))).collect();
                frames_csv.push(format!("{name},{seconds},{:.0},{:.2},{}", f as f64 * STEP * 1000.0, at(f, &|c| c.open), kinds.join(",")));
            }
            let steady = at(0, &|c| c.open);
            let open: Vec<f64> = (0..frames).map(|f| at(f, &|c| c.open)).collect();
            let peak = (0..frames).max_by(|&a, &b| open[a].total_cmp(&open[b])).expect("frames");
            let most = of.iter().flat_map(|m| m.frames.iter()).map(|c| 100.0 * f64::from(c.open) / PIXELS).fold(0.0, f64::max);
            let over = open.iter().filter(|&&o| o > steady + 5.0).count() as f64 * STEP * 1000.0;
            let shown = (starts(seconds).last().expect("a set") + SHOWN) * 1000.0;
            for (v, label) in ["today", "cut"].into_iter().enumerate() {
                for (when, f) in [("steady", Some(0)), ("peak", Some(peak)), ("turn_mean", None)] {
                    let value = |k: usize| match f {
                        Some(f) => at(f, &|c| c.kinds[v][k]),
                        None => mean((0..frames).map(|f| at(f, &|c| c.kinds[v][k]))),
                    };
                    let kinds: Vec<String> = (0..8).map(|k| format!("{:.2}", value(k))).collect();
                    let open = f.map_or_else(|| mean(open.iter().copied()), |f| open[f]);
                    rows.push(format!("{name},{seconds},{label},{when},{shown:.0},{over:.0},{open:.1},{most:.1},{}", kinds.join(",")));
                }
            }
        }
        // the records that would close the cube the cut leaves out: every face within its corner, all around
        let around: Vec<usize> = shared.iter().zip(list.chunks(2 * FROM.len())).map(|(s, spot)| {
            let pose = Pose { eye: spot[0].eye, yaw: 0.0, pitch: 0.0 };
            let corner = near_cut(faces::RADIUS) * 3f32.sqrt();
            let seen = exposed_within(&s.0.region, &w.kinds.shapes, &pose, &faces::Holed::ALL, Reach { from: 0.0, to: corner, step: 2 });
            merge(&s.0.region, &seen, origin(&pose), s.0.dark, &s.0).len()
        }).collect();
        println!("note {name}: records of every face within {:.1} blocks, by spot: {around:?} (a set holds {LIMIT})", near_cut(faces::RADIUS) * 3f32.sqrt());
        let cuts: Vec<f32> = shared.iter().flat_map(|s| s.2.iter().flat_map(|t| t.iter().map(|x| x.1))).collect();
        println!("note {name}: turns={} sets={} near_cut least/most={:.2}/{:.2} sets_below_full_radius={}", list.len(), cuts.len(), cuts.iter().fold(f32::MAX, |a, &b| a.min(b)), cuts.iter().fold(0.0, |a: f32, &b| a.max(b)), cuts.iter().filter(|&&c| c < near_cut(faces::RADIUS)).count());
    }
}

/// A trunk of 5 logs or more with a standing place `AWAY` blocks in front of it.
struct Trunk {
    /// Lowest log.
    base: [i32; 3],
    eye: [f64; 3],
    yaw: f32,
    /// Not in the dump: the logs are put there first.
    set_up: bool,
}

/// Standing spots with nothing above the ground within `OPEN` blocks: the open plain.
fn open_spots(w: &World) -> Vec<[f64; 3]> {
    const OPEN: i32 = 8;
    let region = &w.scene.region;
    let model = |p: [i32; 3]| w.kinds.shapes.models.get(region.get(p) as usize);
    let floor = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 16 && m.fluid.is_none() && !m.leaves);
    let free = |p: [i32; 3]| model(p).is_some_and(|m| m.faces.is_empty() && m.fluid.is_none() || m.plant && m.fluid.is_none());
    let (min, size) = (region.min, region.size);
    let mut out = Vec::new();
    for x in (min[0] + 20..min[0] + size[0] - 20).step_by(3) {
        for z in (min[2] + 20..min[2] + size[2] - 20).step_by(3) {
            let Some(y) = (min[1] + 1..min[1] + size[1] - 8).rev().find(|&y| floor([x, y, z])) else { continue };
            let clear = (-OPEN..=OPEN).all(|dx| (-OPEN..=OPEN).all(|dz| (y + 2..y + 8).all(|h| free([x + dx, h, z + dz]))));
            if clear {
                out.push([f64::from(x) + 0.5, f64::from(y) + 2.62, f64::from(z) + 0.5]);
            }
        }
    }
    out
}

/// 5 logs to set up `AWAY` blocks south of each open spot.
fn pillars(spots: &[[f64; 3]]) -> Vec<Trunk> {
    spots.iter().map(|&eye| Trunk { base: [eye[0].floor() as i32, (eye[1] - 1.62).floor() as i32, eye[2].floor() as i32 + AWAY], eye, yaw: 0.0, set_up: true }).collect()
}

const AWAY: i32 = 3;
const LOGS: i32 = 5;

fn trunks(w: &World) -> Vec<Trunk> {
    let region = &w.scene.region;
    let log = |p: [i32; 3]| w.scene.states.get(region.get(p) as usize).is_some_and(|s| s.name.contains("_log") && !s.name.contains("stripped"));
    let model = |p: [i32; 3]| w.kinds.shapes.models.get(region.get(p) as usize);
    let floor = |p: [i32; 3]| model(p).is_some_and(|m| m.solid == 16 && m.fluid.is_none() && !m.leaves);
    let free = |p: [i32; 3]| model(p).is_some_and(|m| (m.solid == 0 || m.plant) && m.fluid.is_none());
    let (min, size) = (region.min, region.size);
    let mut out = Vec::new();
    for x in min[0] + 20..min[0] + size[0] - 20 {
        for z in min[2] + 20..min[2] + size[2] - 20 {
            let Some(y) = (min[1] + 1..min[1] + size[1] - 8).find(|&y| (0..LOGS).all(|k| log([x, y + k, z])) && !log([x, y - 1, z])) else { continue };
            for (dx, dz) in [(AWAY, 0), (-AWAY, 0), (0, AWAY), (0, -AWAY)] {
                let stand = [x + dx, y - 1, z + dz];
                // the way to the trunk free at eye and feet
                let clear = (1..=AWAY).all(|k| (0..2).all(|h| free([x + dx / AWAY * k, y + h, z + dz / AWAY * k])));
                if floor(stand) && clear {
                    let eye = [f64::from(stand[0]) + 0.5, f64::from(y) + 1.62, f64::from(stand[2]) + 0.5];
                    let yaw = (f64::from(dx)).atan2(f64::from(-dz)).to_degrees() as f32;
                    out.push(Trunk { base: [x, y, z], eye, yaw, set_up: false });
                    break;
                }
            }
        }
    }
    out
}

/// A felled trunk: pixels of the view (percent) where it was, and what the two pictures taken before show where the new set has no face.
fn fell(w: &World, palette: &Palette, name: &str, all: &[Trunk], rows: &mut Vec<String>, worst: &mut Option<(u32, String, Vec<u8>, Vec<u8>)>) {
    let place = Place { w, palette, levels: palette.levels() };
    let air = w.scene.states.iter().position(|s| s.name == "minecraft:air").expect("air") as u16;
    let log = w.scene.states.iter().position(|s| s.name.starts_with("minecraft:oak_log[axis=y")).expect("oak log") as u16;
    let n = 8.min(all.len());
    println!("note {name}: trunks with a standing place={} taken={n}", all.len());
    for k in 0..n {
        let Trunk { base, eye, yaw, set_up } = all[(k * all.len() + all.len() / 2) / n];
        let pose = Pose { eye, yaw, pitch: -15.0 };
        let mut part = part_of(&w.scene, eye, 52);
        let mut felled = part_of(&w.scene, eye, 52);
        let gone = |p: [i32; 3]| p[0] == base[0] && p[2] == base[2] && (base[1]..base[1] + LOGS).contains(&p[1]);
        for h in 0..LOGS {
            let i = felled.region.index([base[0], base[1] + h, base[2]]).expect("inside");
            felled.region.cells[i] = air;
            if set_up {
                part.region.cells[i] = log;
            }
        }
        let (before, after) = (place.whole(&part, eye), place.whole(&felled, eye));
        let (_, n_cut) = place.set(&part, &pose);
        let (new, _) = place.set(&felled, &pose);
        let set = new.draw(&place.levels, &pose, (SIDE, HALF), 0.0);
        let old = before.draw(&place.levels, &pose, (SIDE, HALF), 0.0);
        let truth = after.draw(&place.levels, &pose, (SIDE, HALF), 0.0);
        let skies = [place.sky(&before, eye, 0.0), place.sky(&before, eye, n_cut)];
        let block = |at: [f64; 3], r: [f64; 3]| -> [i32; 3] { std::array::from_fn(|i| (at[i] + r[i] * 0.01).floor() as i32) };
        // footprint, open; per picture: ghost log, right, wrong, and ghost anywhere
        let (mut footprint, mut open, mut kinds) = (0u32, 0u32, [[0u32; 4]; 2]);
        for i in 0..SIDE * SIDE {
            let r = ray(&pose, i);
            let was = point(&old, &pose, i).is_some_and(|p| gone(block(p, r)));
            footprint += u32::from(was);
            if set.depth[i].is_finite() {
                continue;
            }
            open += u32::from(was);
            let truth = point(&truth, &pose, i);
            for (sky, into) in skies.iter().zip(&mut kinds) {
                let shows = sample(sky, &before.light, eye, r);
                let ghost = shows.is_some_and(|s| gone(block(s.0, r)));
                into[3] += u32::from(ghost);
                if was {
                    let good = match shows {
                        Some((at, ..)) => right(Some(at), truth, eye),
                        None => truth.is_none(),
                    };
                    into[if ghost { 0 } else if good { 1 } else { 2 }] += 1;
                }
            }
        }
        let pct = |v: u32| format!("{:.2}", 100.0 * f64::from(v) / PIXELS);
        for (v, label) in ["today", "cut"].into_iter().enumerate() {
            let [ghost, good, wrong, anywhere] = kinds[v];
            rows.push(format!("{name},{} {} {},{n_cut:.2},{label},{},{},{},{},{},{}", base[0], base[1], base[2], pct(footprint), pct(open), pct(ghost), pct(good), pct(wrong), pct(anywhere)));
        }
        if worst.as_ref().is_none_or(|(most, ..)| kinds[0][3] > *most) {
            *worst = Some((kinds[0][3], format!("{name} {base:?}"), view(&set, &pose, &skies[0], &before.light), view(&set, &pose, &skies[1], &before.light)));
        }
    }
}

pub fn sky(walk: &str, village: &str, out: &str) {
    let mut frames = vec![format!("place,turn_s,t_ms,open,{}", ["today", "cut"].map(|v| KINDS.map(|k| format!("{v}_{k}")).join(",")).join(","))];
    let mut turn_rows = vec![format!("place,turn_s,picture,when,set_of_final_look_shown_ms,ms_open_above_steady_5,open,worst_turn_open,{}", KINDS.join(","))];
    let mut fell_rows = vec!["place,trunk,near_cut,picture,trunk_px,open_px,ghost_log,right,wrong,ghost_anywhere".to_owned()];
    let mut worst = None;
    for (path, groups) in [(walk, "forest"), (village, "village")] {
        let w = World::read(path);
        let tints: Vec<u32> = w.scene.tints.values().copied().collect();
        let palette = set::palette(&w.kinds.shapes, &w.scene.sprites, &tints);
        let mut places = spots(&w, groups);
        if groups == "village" {
            places.push(("open-plain".into(), open_spots(&w)));
            fell(&w, &palette, "open-plain", &pillars(&places[1].1), &mut fell_rows, &mut worst);
        } else {
            fell(&w, &palette, groups, &trunks(&w), &mut fell_rows, &mut worst);
        }
        turns(&w, &palette, &places, out, &mut frames, &mut turn_rows);
    }
    if let Some((ghost, which, today, cut)) = worst {
        let file = format!("{out}/fell.png");
        pair(&file, &today, &cut);
        println!("PICTURE {file} {which} ghost={:.1}% of view today", 100.0 * f64::from(ghost) / PIXELS);
    }
    for (name, rows) in [("w2r-turn", turn_rows), ("w2r-turn-frames", frames), ("w2r-fell", fell_rows)] {
        std::fs::write(format!("{out}/{name}.csv"), rows.join("\n") + "\n").expect("csv");
    }
}
