//! W2q: when to start a face set. Movements at 20 ticks a second, each set in force 0.3 s after its start; every tick's picture against every
//! face around the eye of that tick. Also the set rate over recorded pose lists.
use crate::candidates::part;
use crate::faces::{self, Holed, LIMIT, Leaves, Record, RADIUS, merge, origin, within};
use crate::report::World;
use crate::scene::{Pose, Scene};
use crate::water::{HALF, SIDE, flats, shot};

pub const HZ: f64 = 20.0;
/// From the start of a set to its picture on the watch, ticks: 0.3 s.
const DELAY: usize = 6;
/// The 4 sets a second, ticks.
const DUE: usize = 5;
/// The eye unmoved this long rests, ticks.
const REST: usize = 5;
/// Ticks of movement and of standing after it.
const MOVE: usize = 40;
const STAND: usize = 30;
/// Depth along the look, blocks, up to which a missing pixel is also counted as near: the rest is the rim of `RADIUS`.
const NEAR: f32 = RADIUS - 2.0;

#[derive(Clone, Copy)]
pub enum Rule {
    /// Any change of the pose: the rule before W2q.
    Today,
    /// `faces::outrun` with these; `rest`: also a set from where the player came to stand.
    Margin { moved: f64, turned: f32, rest: bool },
    /// `faces::start` as the mod calls it.
    Mod,
}

impl Rule {
    fn start(self, first: bool, due: bool, changed: bool, rest: bool, from: &Pose, to: &Pose) -> bool {
        match self {
            Rule::Today => first || due && (changed || from != to),
            Rule::Margin { moved, turned, rest: settle } => first || due && (changed || faces::outrun(from, to, moved, turned) || settle && rest && from != to),
            Rule::Mod => faces::start(first, due, changed, from, to),
        }
    }

    pub fn read(s: &str) -> Self {
        match s {
            "today" => Rule::Today,
            "mod" => Rule::Mod,
            _ => {
                let mut v = s.split(':');
                let mut next = || v.next().expect("moved:turned[:rest]").to_string();
                let (moved, turned) = (next().parse().expect("moved"), next().parse().expect("turned"));
                Rule::Margin { moved, turned, rest: s.ends_with(":rest") }
            }
        }
    }
}

/// The ticks at which the rule starts a set over `poses`, one a tick, and the tick each is shown.
pub fn starts(rule: Rule, poses: &[Pose]) -> Vec<usize> {
    let (mut out, mut from, mut still) = (Vec::new(), Pose::default(), 0);
    for (t, pose) in poses.iter().enumerate() {
        still = if t > 0 && poses[t - 1] == *pose { still + 1 } else { 0 };
        let last: Option<usize> = out.last().copied();
        // one in flight: the former must be shown
        if last.is_some_and(|b| t < b + DELAY) {
            continue;
        }
        if rule.start(last.is_none(), last.is_none_or(|b| t >= b + DUE), false, still >= REST, &from, pose) {
            out.push(t);
            from = *pose;
        }
    }
    out
}

struct Movement {
    name: &'static str,
    poses: Vec<Pose>,
}

/// The height the feet stand at in the column of `p`, from `near` down: a full cube under two free cells.
fn ground(w: &World, x: f64, z: f64, near: f64) -> Option<f64> {
    let (region, shapes) = (&w.scene.region, &w.kinds.shapes);
    let solid = |p: [i32; 3]| shapes.models.get(region.get(p) as usize).map_or(0, |m| m.solid);
    let [x, z] = [x.floor() as i32, z.floor() as i32];
    let top = near.floor() as i32 + 1;
    (top - 8..=top).rev().find(|&y| solid([x, y - 1, z]) == 16 && solid([x, y, z]) == 0 && solid([x, y + 1, z]) == 0).map(f64::from)
}

/// The yaw, of 16, along which the eye can go farthest from `start`, and how far (blocks, at most `length`).
fn way(w: &World, start: [f64; 3], length: f64) -> (f32, f64) {
    let far = |yaw: f32| {
        let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
        let (mut feet, mut d) = (start[1] - 1.62, 0.0);
        while d < length {
            let next = d + 0.5;
            match ground(w, start[0] - sin * next, start[2] + cos * next, feet) {
                Some(y) if (y - feet).abs() <= 1.0 => (feet, d) = (y, next),
                _ => break,
            }
        }
        d
    };
    let mut best = (0.0, -1.0);
    for i in 0..16 {
        let yaw = i as f32 * 22.5 - 180.0;
        let d = far(yaw);
        if d > best.1 {
            best = (yaw, d);
        }
    }
    best
}

/// Level movement from `start` along `yaw`, over the ground; there and back where the way is short.
fn walk(w: &World, start: [f64; 3], (yaw, length): (f32, f64), speed: f64, hop: bool, turn: f32) -> Vec<Pose> {
    let (sin, cos) = f64::from(yaw).to_radians().sin_cos();
    let (mut feet, mut height) = (start[1] - 1.62, start[1] - 1.62);
    (0..MOVE + STAND)
        .map(|t| {
            let secs = t.min(MOVE) as f64 / HZ;
            let mut d = speed * secs;
            if length > 0.0 {
                d %= 2.0 * length;
                d = if d > length { 2.0 * length - d } else { d };
            }
            let (x, z) = (start[0] - sin * d, start[2] + cos * d);
            feet = ground(w, x, z, feet).unwrap_or(feet);
            // steps are climbed at 5 blocks a second
            height += (feet - height).clamp(-5.0 / HZ, 5.0 / HZ);
            let s = (secs / 0.6).fract();
            let up = if hop && t < MOVE { 1.25 * 4.0 * s * (1.0 - s) } else { 0.0 };
            let turned = (f64::from(turn) * secs) as f32;
            Pose { eye: [x, height + 1.62 + up, z], yaw: wrap(yaw + turned), pitch: 5.0 }
        })
        .collect()
}

fn wrap(yaw: f32) -> f32 {
    (yaw + 180.0).rem_euclid(360.0) - 180.0
}

fn movements(w: &World, spot: [f64; 3]) -> Vec<Movement> {
    let path = way(w, spot, 16.0);
    println!("note path yaw={} length={}", path.0, path.1);
    let mut out = Vec::new();
    let turning = |name, speed: f32, pitched: bool| Movement {
        name,
        poses: (0..MOVE + STAND)
            .map(|t| {
                let turned = speed * t.min(MOVE) as f32 / HZ as f32;
                if pitched {
                    // down and up between -60 and 60
                    let s = (turned + 60.0) % 240.0;
                    Pose { eye: spot, yaw: path.0, pitch: if s > 120.0 { 180.0 - s } else { s - 60.0 } }
                } else {
                    Pose { eye: spot, yaw: wrap(path.0 + turned), pitch: 5.0 }
                }
            })
            .collect(),
    };
    out.push(turning("yaw-30", 30.0, false));
    out.push(turning("yaw-90", 90.0, false));
    out.push(turning("yaw-180", 180.0, false));
    out.push(turning("yaw-360", 360.0, false));
    out.push(turning("pitch-30", 30.0, true));
    out.push(turning("pitch-90", 90.0, true));
    out.push(turning("pitch-180", 180.0, true));
    out.push(turning("pitch-360", 360.0, true));
    for (name, speed, hop) in [("sneak-1.3", 1.3, false), ("slow-2.6", 2.6, false), ("walk-4.3", 4.3, false), ("sprint-5.6", 5.6, false), ("jump-7.1", 7.1, true)] {
        out.push(Movement { name, poses: walk(w, spot, path, speed, hop, 0.0) });
    }
    out.push(Movement { name: "sprint-turn-90", poses: walk(w, spot, path, 5.6, false, 90.0) });
    // from 35 blocks up, 20 blocks/s down at first, the game's gravity, up to 40; then stands
    let (mut y, mut v) = (spot[1] + 35.0, 20.0);
    let fall = (0..MOVE + STAND)
        .map(|_| {
            let pose = Pose { eye: [spot[0], y, spot[2]], yaw: path.0, pitch: 30.0 };
            v = f64::min(v + 32.0 / HZ, 40.0);
            y = f64::max(y - v / HZ, spot[1]);
            pose
        })
        .collect();
    out.push(Movement { name: "fall-40", poses: fall });
    out
}

/// A face set of `pose`, and the block its records count from.
fn set(w: &World, pose: &Pose, leaves: &mut Leaves) -> (Vec<Record>, [i32; 3]) {
    let place = part(&w.scene, pose.eye);
    let mut search = |holed: &Holed| w.kinds.seen(&place.region, pose, holed);
    let found = search(&leaves.holed(leaves.first(pose.eye)));
    let (records, _) = within(&place.region, &w.kinds.shapes, found, &mut search, pose, place.dark, &place, LIMIT, leaves);
    (records, origin(pose))
}

#[derive(Default)]
struct Count {
    sets: usize,
    /// Missing pixels a tick, all and near.
    holes: Vec<[usize; 2]>,
}

fn run(w: &World, rules: &[Rule], m: &Movement, threads: usize) -> Vec<Count> {
    let plans: Vec<Vec<usize>> = rules.iter().map(|&r| starts(r, &m.poses)).collect();
    let made: Vec<Vec<(Vec<Record>, [i32; 3])>> = plans
        .iter()
        .map(|plan| {
            let mut leaves = Leaves::default();
            plan.iter().map(|&t| set(w, &m.poses[t], &mut leaves)).collect()
        })
        .collect();
    let tick = |t: usize| -> Vec<[usize; 2]> {
        let pose = &m.poses[t];
        let place: Scene = part(&w.scene, pose.eye);
        let seen = faces::exposed(&place.region, &w.kinds.shapes, pose, &Holed::ALL);
        let zero = origin(pose);
        let whole = shot(&flats(&w.kinds, &w.scene.sprites, &merge(&place.region, &seen, zero, place.dark, &place)), zero, pose, (SIDE, HALF), 0.0);
        plans
            .iter()
            .zip(&made)
            .map(|(plan, sets)| {
                // the first set is shown before the movement starts
                let i = plan.iter().rposition(|&b| b + DELAY <= t).unwrap_or(0);
                let (records, zero) = &sets[i];
                let picture = shot(&flats(&w.kinds, &w.scene.sprites, records), *zero, pose, (SIDE, HALF), 0.0);
                let missing = picture.depth.iter().zip(&whole.depth).filter(|(s, t)| **s > **t + 0.5);
                missing.fold([0, 0], |[all, near], (_, &at)| [all + 1, near + usize::from(at <= NEAR * 16.0)])
            })
            .collect()
    };
    let ticks: Vec<Vec<[usize; 2]>> = std::thread::scope(|s| {
        let parts: Vec<_> = (0..threads).map(|k| s.spawn(move || (k..MOVE + STAND).step_by(threads).map(|t| (t, tick(t))).collect::<Vec<_>>())).collect();
        let mut all: Vec<_> = parts.into_iter().flat_map(|p| p.join().expect("ticks")).collect();
        all.sort_by_key(|a| a.0);
        all.into_iter().map(|a| a.1).collect()
    });
    plans.iter().enumerate().map(|(r, plan)| Count { sets: plan.iter().filter(|&&t| t < MOVE).count(), holes: ticks.iter().map(|t| t[r]).collect() }).collect()
}

/// `names` are the rules as given. One row a movement and rule: sets a second while moving; missing pixels of 57,600 while moving (sum and worst
/// tick, all and near) and standing after it, once the last set could be shown (worst tick).
pub fn places(scene: &str, label: &str, spot: [f64; 3], names: &[String]) {
    let w = World::read(scene);
    let rules: Vec<Rule> = names.iter().map(|n| Rule::read(n)).collect();
    let only = std::env::var("ONLY").unwrap_or_default();
    for m in movements(&w, spot).iter().filter(|m| m.name.starts_with(&only)) {
        for (name, c) in names.iter().zip(run(&w, &rules, m, 4)) {
            let moving = &c.holes[..MOVE + DELAY];
            let after = &c.holes[MOVE + DUE + 2 * DELAY..];
            let sum = |i: usize| moving.iter().map(|h| h[i]).sum::<usize>();
            let worst = |v: &[[usize; 2]], i: usize| v.iter().map(|h| h[i]).max().unwrap_or(0);
            println!(
                "ROW {label},{},{name},{:.1},{},{},{},{},{},{}",
                m.name,
                c.sets as f64 / (MOVE as f64 / HZ),
                sum(0),
                worst(moving, 0),
                sum(1),
                worst(moving, 1),
                worst(after, 0),
                worst(after, 1)
            );
        }
    }
}

/// Sets a second of each rule over a recorded walk: lines `seconds x y z yaw pitch`, resampled at the tick rate. No block changes.
pub fn rates(path: &str, label: &str, names: &[String]) {
    let text = std::fs::read_to_string(path).expect("poses");
    let list: Vec<(f64, Pose)> = text
        .lines()
        .filter_map(|l| {
            let v: Vec<f64> = l.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (v.len() == 6).then(|| (v[0], Pose { eye: [v[1], v[2], v[3]], yaw: v[4] as f32, pitch: v[5] as f32 }))
        })
        .collect();
    let (first, last) = (list[0].0, list[list.len() - 1].0);
    let mut next = 0;
    let poses: Vec<Pose> = (0..((last - first) * HZ) as usize)
        .map(|t| {
            while next + 1 < list.len() && list[next + 1].0 <= first + t as f64 / HZ {
                next += 1;
            }
            list[next].1
        })
        .collect();
    for name in names {
        let n = starts(Rule::read(name), &poses).len();
        println!("RATE {label},{name},{:.0},{n},{:.2}", last - first, n as f64 / (last - first));
    }
}
