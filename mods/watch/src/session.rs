//! One watch session: when it runs, what goes out next, what the watch's messages mean for the game. No sockets, no game; the time is handed in.
use crate::set::Set;
use crate::textures::Palette;
use crate::wire::{self, CUBE, FromWatch, Input, Look, Phase, Pose};
use std::collections::VecDeque;
use std::time::Duration;

/// Bytes sent and not yet counted by the watch, above which only a pose still goes; a larger message goes alone. Poses count too: at most 6.4 KB over it, 64 B a tick until `STOP`.
pub const WINDOW: u32 = 32 * 1024;
/// Bytes a second in all.
pub const RATE: f64 = 150_000.0;
/// Unused rate kept: one client tick, since messages leave once a tick.
const SAVED: f64 = RATE / 20.0;
/// Textures and pieces of a face go in messages of at most this, so that a pose never waits long behind one.
const PIECE: usize = 8 * 1024;
const TEXTURES: usize = (PIECE - wire::HEADER - 1) / wire::TEXTURE;
/// No `input` for this long releases every key; for this long ends the sending.
pub const RELEASE: Duration = Duration::from_millis(500);
pub const STOP: Duration = Duration::from_secs(5);
/// A whole set or face the watch counted and did not show within this is dropped: the watch may do so, and waiting would stop us for good.
pub const UNSHOWN: Duration = Duration::from_secs(2);
/// A face in view is due this far from the eye point it was seen from, and every face once one is this old. Never for a turn alone.
pub const CUBE_WALK: f64 = 2.0;
/// Single faces: one is due this far from its own eye point, and goes as soon as a slot and the faces a second allow; no interval.
pub const CUBE_STEP: f64 = 0.25;
pub const CUBE_AGE: Duration = Duration::from_secs(15);
/// An eye that moved no farther for `STILL` stands, and an eye point within this is the present one: under half a pixel of the watch at the 24 blocks where the sets end.
pub const SAME_EYE: f64 = 0.05;
pub const STILL: Duration = Duration::from_secs(1);
/// Degrees each side of the watch's square view, and the yaw it may turn while a round is on its way. Their sum under 45, or a straight look asks three faces.
/// No margin in pitch: at 45 degrees yaw it would take the top and bottom face into every round.
const VIEW_HALF: f32 = 35.0;
const VIEW_TURN: f32 = 8.0;
/// Faces sent and not yet named by a `shown`, over all rounds: the watch has as many slots.
const UNNAMED: usize = 3;
/// `UNNAMED`, or no cap for the gate's break check.
fn slots(broken: &str) -> usize {
    if broken == "cap" { CUBE } else { UNNAMED }
}
/// Faces of the cube a second at most, unless the setting says otherwise.
pub const FACES_A_SECOND: u8 = 5;

/// What the game has to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// A session begins: tell it the look (`turn`), then give poses and a set.
    Start,
    /// `look` is None while the watch has not taken over a look the game set.
    Control { input: Input, look: Option<Look> },
    Touch { phase: Phase, ray: Look },
    /// Let go of everything.
    Release,
}

/// A set or a face that left whole and was not shown yet.
#[derive(Clone, Copy)]
struct Unshown {
    /// Bytes since `world` with its last byte.
    end: u32,
    /// When the watch's count reached that: on a stalled link no time runs and nothing is added to the queue.
    counted: Option<Duration>,
}

impl Unshown {
    fn count(&mut self, received: u32, now: Duration) {
        if received >= self.end {
            self.counted.get_or_insert(now);
        }
    }
    fn lost(wait: &Option<Self>, now: Duration) -> bool {
        wait.and_then(|w| w.counted).is_some_and(|t| now.saturating_sub(t) >= UNSHOWN)
    }
}

/// The faces captured together, until a `shown` named them all.
struct Round {
    number: u8,
    mask: u8,
    eye: [f64; 3],
    at: Duration,
    /// Faces not yet started, with their files.
    waiting: Vec<(u8, Vec<u8>)>,
    /// The id of the face of it started last.
    last: u32,
}

/// The faces in the order they go: the one in view, its neighbours, up, behind, down last.
pub fn order([yaw, pitch]: Look) -> [usize; CUBE] {
    let front = (((yaw + 90.0) / 90.0).round() as i32).rem_euclid(4) as usize;
    let [right, back, left] = [1, 2, 3].map(|turn| (front + turn) % 4);
    // the game's pitch is negative upwards
    if pitch < -45.0 { [4, front, right, left, back, 5] } else { [front, right, left, 4, back, 5] }
}

/// Of 81 rays over the watch's view at this look, turned by `turn` of yaw, the number ending on each face (the face of the ray's largest part).
fn rays([yaw, pitch]: Look, turn: f32) -> [u8; CUBE] {
    let (sp, cp) = (-pitch).to_radians().sin_cos();
    let (sy, cy) = (yaw + 90.0 + turn).to_radians().sin_cos();
    let reach = VIEW_HALF.to_radians().tan();
    // ahead, right, up in the wire's axes: x = wire yaw 0, y = wire yaw 90, z up
    let (ahead, right, up) = ([cp * cy, cp * sy, sp], [-sy, cy, 0.0], [-sp * cy, -sp * sy, cp]);
    let mut hits = [0; CUBE];
    for i in -4i8..=4 {
        for j in -4i8..=4 {
            let (a, b) = (reach * f32::from(i) / 4.0, reach * f32::from(j) / 4.0);
            let [x, y, z]: [f32; 3] = std::array::from_fn(|k| ahead[k] + a * right[k] + b * up[k]);
            let face = if z.abs() > x.abs().max(y.abs()) { if z > 0.0 { 4 } else { 5 } } else if x.abs() >= y.abs() { if x > 0.0 { 0 } else { 2 } } else if y > 0.0 { 1 } else { 3 };
            hits[face] += 1;
        }
    }
    hits
}

/// Each face's share of the watch's view at this look, in rays. A face only a turn of `VIEW_TURN` reaches counts as one ray: little, not nothing.
pub fn shares(look: Look) -> [u8; CUBE] {
    let [left, now, right] = [-VIEW_TURN, 0.0, VIEW_TURN].map(|turn| rays(look, turn));
    std::array::from_fn(|f| if now[f] > 0 { now[f] } else { u8::from(left[f] > 0 || right[f] > 0) })
}

/// The faces (bit each) the watch's view touches at this look or a turn of `VIEW_TURN` from it.
pub fn in_view(look: Look) -> u8 {
    shares(look).iter().enumerate().fold(0, |mask, (f, &share)| mask | u8::from(share > 0) << f)
}

fn apart(a: [f64; 3], b: [f64; 3]) -> f64 {
    (0..3).map(|i| (a[i] - b[i]).powi(2)).sum::<f64>().sqrt()
}

/// What a session did, told in one line at its end. No content, only counts and times.
#[derive(Default)]
struct Tally {
    faces: Vec<usize>,
    solid: usize,
    bytes: [u64; 8],
    between: Vec<u128>,
    last_set: Option<Duration>,
    rounds: Vec<f64>,
    cube_faces: usize,
    /// Client ticks a face was due, and of those the ones it could not be captured in, by what held it: a set or face still leaving, the window, the slots, the faces a second.
    due: u32,
    held: [u32; 4],
}

impl Tally {
    fn line(mut self) -> String {
        fn spread<T: Copy + PartialOrd + std::fmt::Display>(v: &mut [T]) -> String {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let at = |percent: usize| v.get((v.len().saturating_sub(1)) * percent / 100).map_or("-".into(), |x| format!("{x:.1}"));
            format!("{}/{}/{}", at(50), at(95), at(100))
        }
        let [_, world, textures, faces, pose, _, far, _] = self.bytes;
        format!(
            "SESSION sets={} faces={} solid_sets={} bytes world={world} textures={textures} faces={faces} pose={pose} far={far} ms_between_sets={} cube_faces={} rounds={} seconds_a_round={} due_ticks={} held_queue/window/slots/rate={}/{}/{}/{}",
            self.faces.len(),
            spread(&mut self.faces),
            self.solid,
            spread(&mut self.between),
            self.cube_faces,
            self.rounds.len(),
            spread(&mut self.rounds),
            self.due,
            self.held[0],
            self.held[1],
            self.held[2],
            self.held[3],
        )
    }
}

/// What exists only while a session runs; a new one starts from nothing.
#[derive(Default)]
struct Running {
    id: u32,
    last_input: Duration,
    quiet: bool,
    seq: u32,
    /// Bytes since `world`, sent and counted by the watch.
    sent: u32,
    received: u32,
    /// `world`, then textures and faces of the one set, in order.
    set: VecDeque<Vec<u8>>,
    set_id: u32,
    shown_set: u32,
    /// The `faces` sent last, to send again.
    faces: Vec<u8>,
    set_wait: Option<Unshown>,
    pose: Option<Pose>,
    /// A look the watch still has to be told, and the one it has not repeated yet.
    tell: Option<Look>,
    asked: Option<Look>,
    /// The newest `input` as it came, and whether the buttons handed on hold more than it: a press released within the same tick.
    newest: Input,
    latched: bool,
    /// Where the watch looks, as last told.
    look: Look,
    /// Each face of the cube as the watch has it by the rounds it named whole: eye point and when captured.
    on_watch: [Option<([f64; 3], Duration)>; CUBE],
    /// Rounds not yet named whole, oldest first.
    rounds: VecDeque<Round>,
    next_round: u8,
    /// Faces on their way: id, and the wait for its `shown` once its last piece left.
    unnamed: VecDeque<(u32, Option<Unshown>)>,
    /// The id a `shown` named last, and when one last named more.
    named: u32,
    progressed: Duration,
    /// When the first piece of each face of the last second left, and whether the face started last still has its own to leave.
    started: VecDeque<Duration>,
    fresh: bool,
    /// Where the eye last moved to, and when; None while it has not moved at all.
    moved: Option<([f64; 3], Option<Duration>)>,
    /// The id of the face started last.
    far_id: u32,
    pieces: VecDeque<Vec<u8>>,
    tally: Tally,
}

impl Running {
    /// A face's eye point and age as the watch has it once all that was sent arrives: the one state that says what is due.
    fn expected(&self, face: usize) -> Option<([f64; 3], Duration)> {
        self.rounds.iter().rev().find(|r| r.mask & 1 << face != 0).map(|r| (r.eye, r.at)).or(self.on_watch[face])
    }

    fn started_lately(&mut self, now: Duration) -> usize {
        while self.started.front().is_some_and(|t| now.saturating_sub(*t) >= Duration::from_secs(1)) {
            self.started.pop_front();
        }
        self.started.len()
    }

    /// Starts the next face captured, as the slots and the faces a second allow; of a round chosen when it starts, by where the watch looks then.
    fn next_face(&mut self, now: Duration, rate: u8, broken: &str) {
        if !self.pieces.is_empty() || !self.set.is_empty() || self.unnamed.len() >= slots(broken) || self.started_lately(now) >= usize::from(rate) {
            return;
        }
        let order = if broken == "order" { [0, 1, 2, 3, 4, 5] } else { order(self.look) };
        let Some(round) = self.rounds.iter_mut().find(|r| !r.waiting.is_empty()) else { return };
        let Some(at) = order.iter().find_map(|&f| round.waiting.iter().position(|w| usize::from(w.0) == f)) else { return };
        let (face, jpeg) = round.waiting.remove(at);
        self.far_id += 1;
        round.last = self.far_id;
        let head = wire::Far { id: self.far_id, face, round: round.number, mask: round.mask, eye: round.eye, total: jpeg.len() as u32 };
        self.pieces = jpeg.chunks(PIECE).enumerate().map(|(i, bytes)| wire::far(&head, (i * PIECE) as u32, bytes)).collect();
        self.unnamed.push_back((self.far_id, None));
        self.fresh = true;
        self.tally.cube_faces += 1;
    }

    /// The watch decoded this face and all before it. Older than named last, or not yet wholly sent: says nothing.
    fn shown_far(&mut self, far: u32, now: Duration) {
        if far < self.named || far > self.far_id - u32::from(!self.pieces.is_empty()) {
            return;
        }
        self.named = far;
        while self.unnamed.front().is_some_and(|u| u.0 <= far) {
            self.unnamed.pop_front();
            self.progressed = now;
        }
        while let Some(round) = self.rounds.pop_front_if(|r| r.waiting.is_empty() && r.last <= far) {
            for face in (0..CUBE).filter(|f| round.mask & 1 << f != 0) {
                self.on_watch[face] = Some((round.eye, round.at));
            }
            self.tally.rounds.push(now.saturating_sub(round.at).as_secs_f64());
        }
    }

    /// No `shown` went further for `UNSHOWN` after the oldest unnamed face was counted: all unnamed is given up, what is due follows anew.
    fn give_up(&mut self, now: Duration) {
        let counted = self.unnamed.front().and_then(|u| u.1.and_then(|w| w.counted));
        if counted.is_some_and(|t| now.saturating_sub(t.max(self.progressed)) >= UNSHOWN) {
            self.unnamed.clear();
            self.rounds.clear();
            self.pieces.clear();
            self.fresh = false;
        }
    }

    /// The faces to capture now from `eye`, if a round of them could start to leave. Only the choice of faces differs by `single`.
    fn due(&mut self, eye: [f64; 3], now: Duration, rate: u8, single: bool, broken: &str) -> Option<u8> {
        match self.moved {
            None => self.moved = Some((eye, None)),
            Some((at, _)) if apart(at, eye) > SAME_EYE => self.moved = Some((eye, Some(now))),
            Some(_) => {}
        }
        let standing = broken != "standing" && self.moved.is_some_and(|m| m.1.is_none_or(|t| now.saturating_sub(t) >= STILL));
        let started = self.started_lately(now);
        // the first set goes first, and so does every other
        if self.set_id == 0 || self.quiet || (broken == "refresh" && self.next_round > 0) {
            return None;
        }
        let faces: [Option<([f64; 3], Duration)>; CUBE] = std::array::from_fn(|f| self.expected(f));
        let mask = if single { self.neediest(&faces, eye, now, standing, broken) } else { self.in_rounds(&faces, eye, now, standing) };
        if mask == 0 {
            return None;
        }
        // a round is never captured behind one still waiting, and the whole of it starts within this second
        let held = [
            !self.set.is_empty() || !self.pieces.is_empty() || self.rounds.iter().any(|r| !r.waiting.is_empty()),
            self.sent - self.received >= WINDOW,
            self.unnamed.len() >= slots(broken),
            usize::from(rate).saturating_sub(started) < (mask.count_ones() as usize).min(usize::from(rate)),
        ];
        self.tally.due += 1;
        for (count, held) in self.tally.held.iter_mut().zip(held) {
            *count += u32::from(held);
        }
        (!held.contains(&true)).then_some(mask)
    }

    /// Rounds: all faces in view once one is `CUBE_WALK` off; standing all that are not of the present eye; all six once one is `CUBE_AGE` old.
    fn in_rounds(&self, faces: &[Option<([f64; 3], Duration)>; CUBE], eye: [f64; 3], now: Duration, standing: bool) -> u8 {
        let stale = |f: usize, by: f64| faces[f].is_none_or(|(at, _)| apart(at, eye) >= by);
        let bits = |wanted: &dyn Fn(usize) -> bool| (0..CUBE).filter(|&f| wanted(f)).fold(0u8, |m, f| m | 1 << f);
        if faces.iter().flatten().any(|(_, at)| now.saturating_sub(*at) >= CUBE_AGE) {
            bits(&|_| true)
        } else if standing {
            bits(&|f| stale(f, SAME_EYE))
        } else {
            let view = in_view(self.look);
            if (0..CUBE).any(|f| view & 1 << f != 0 && stale(f, CUBE_WALK)) { view } else { 0 }
        }
    }

    /// Single faces: of the faces due (in view and `CUBE_STEP` off; standing any not of the present eye; any `CUBE_AGE` old) one.
    /// First a face in view the watch has not, then an old one (else walking starves those out of view), then the largest distance x share of view; ties in `order`.
    fn neediest(&self, faces: &[Option<([f64; 3], Duration)>; CUBE], eye: [f64; 3], now: Duration, standing: bool, broken: &str) -> u8 {
        let share = shares(self.look);
        let order = order(self.look);
        let step = if broken == "step" { CUBE_WALK } else { CUBE_STEP };
        let mut best: Option<((u8, f64), usize)> = None;
        for f in order {
            let seen = share[f] > 0;
            let off = faces[f].map_or(f64::INFINITY, |(at, _)| apart(at, eye));
            let old = faces[f].is_some_and(|(_, at)| now.saturating_sub(at) >= CUBE_AGE);
            if !(old || if standing { off >= SAME_EYE } else { seen && off >= step }) {
                continue;
            }
            let first = if seen && faces[f].is_none() { 2 } else { u8::from(old) };
            let need = if seen && faces[f].is_some() && broken != "need" { off * f64::from(share[f]) } else { 0.0 };
            if best.is_none_or(|(most, _)| (first, need) > most) {
                best = Some(((first, need), f));
            }
        }
        best.map_or(0, |(_, f)| 1 << f)
    }
}

pub struct Session {
    /// The watch's screen is open, as far as known: kept over a stall, forgotten with the watch's connection.
    hello: bool,
    running: Option<Running>,
    last_id: u32,
    credit: f64,
    credited: Duration,
    acts: Vec<Act>,
    /// Messages refused by the decoder.
    pub refused: u32,
    /// Faces of the cube a second at most.
    pub faces_a_second: u8,
    /// Every round one face with its own eye point, chosen by need, instead of the faces in view together.
    pub single_faces: bool,
    /// The rule a gate's break check switches off: `order` `refresh` `standing` `mask` `cap` `giveup` `step` `need`.
    #[cfg(watch_probe)]
    pub broken: &'static str,
    /// A line for each session that ended, for the log.
    pub reports: Vec<String>,
}

impl Session {
    /// `seed`: any number that differs from the last start's.
    pub fn new(seed: u32) -> Self {
        Self { hello: false, running: None, last_id: seed, credit: SAVED, credited: Duration::ZERO, acts: Vec::new(), refused: 0, reports: Vec::new(), faces_a_second: FACES_A_SECOND, single_faces: false, #[cfg(watch_probe)] broken: "" }
    }

    fn broken(&self) -> &'static str {
        #[cfg(watch_probe)]
        return self.broken;
        #[cfg(not(watch_probe))]
        return "";
    }

    /// The running session's id.
    pub fn id(&self) -> Option<u32> {
        self.running.as_ref().map(|r| r.id)
    }

    /// Once a client tick. A button down in any `input` since the last call counts as down for this one; from the next the newest rules.
    pub fn acts(&mut self) -> Vec<Act> {
        let mut acts = std::mem::take(&mut self.acts);
        if let Some(r) = self.running.as_mut().filter(|_| !acts.contains(&Act::Release)) {
            let given = acts.iter().rev().find_map(|a| if let Act::Control { input, .. } = a { Some(buttons(input)) } else { None });
            match given {
                Some(given) => r.latched = given != buttons(&r.newest),
                // no new `input`: the latched press ends all the same
                None if std::mem::take(&mut r.latched) => acts.push(Act::Control { input: r.newest, look: None }),
                None => {}
            }
        }
        acts
    }

    /// The watch is not there any more, or the route is gone.
    pub fn disconnected(&mut self) {
        self.hello = false;
        self.stop();
    }

    fn stop(&mut self) {
        if let Some(r) = self.running.take() {
            self.acts.push(Act::Release);
            self.reports.push(r.tally.line());
        }
    }

    /// Also for a change of the world under a running session: the watch drops all it holds at the next `world`.
    pub fn restart(&mut self, now: Duration) {
        if self.running.is_some() {
            self.start(now);
        }
    }

    fn start(&mut self, now: Duration) {
        self.stop();
        self.last_id = self.last_id.wrapping_add(1).max(1);
        self.running = Some(Running { id: self.last_id, last_input: now, ..Running::default() });
        self.acts.push(Act::Start);
    }

    pub fn receive(&mut self, message: &[u8], now: Duration) {
        let Some(message) = wire::decode(message) else {
            self.refused += 1;
            return;
        };
        match message {
            FromWatch::Hello => {
                self.hello = true;
                self.start(now);
            }
            FromWatch::Input(input) => {
                // back after a stall without a `connected: false`: as a repeated hello
                if self.running.is_none() && self.hello {
                    self.start(now);
                }
                let Some(r) = &mut self.running else { return };
                (r.last_input, r.quiet, r.seq, r.look) = (now, false, input.seq, input.look);
                // more than was sent: still the count of the session before
                if input.received <= r.sent {
                    r.received = input.received;
                }
                for wait in r.set_wait.iter_mut().chain(r.unnamed.iter_mut().filter_map(|u| u.1.as_mut())) {
                    wait.count(r.received, now);
                }
                if r.asked.is_some_and(|asked| same(asked, input.look)) {
                    r.asked = None;
                }
                let look = r.asked.is_none().then_some(input.look);
                r.newest = input;
                let mut input = input;
                if let Some(Act::Control { input: before, .. }) = self.acts.iter().rev().find(|a| matches!(a, Act::Control { .. })) {
                    input.jump |= before.jump;
                    input.sneak |= before.sneak;
                    input.sprint |= before.sprint;
                }
                self.acts.push(Act::Control { input, look });
            }
            // without fresh `input` nothing would let go of a hold
            FromWatch::Touch { phase, ray } if self.running.as_ref().is_some_and(|r| !r.quiet) => self.acts.push(Act::Touch { phase, ray }),
            FromWatch::Touch { .. } => {}
            FromWatch::Shown { session, set, far, .. } => {
                if let Some(r) = self.running.as_mut().filter(|r| r.id == session) {
                    // each swap of one repeats the other's last id: that ends no wait
                    r.shown_set = set;
                    if set == r.set_id {
                        r.set_wait = None;
                    }
                    r.shown_far(far, now);
                }
            }
        }
    }

    /// Silence, and what the watch did not show.
    pub fn tick(&mut self, now: Duration) {
        let broken = self.broken();
        let Some(r) = &mut self.running else { return };
        // its textures are on the watch: the faces alone again, as a new set
        if Unshown::lost(&r.set_wait, now) {
            r.set_wait = None;
            r.set_id += 1;
            let mut faces = std::mem::take(&mut r.faces);
            faces[wire::HEADER + 1..wire::HEADER + 5].copy_from_slice(&r.set_id.to_le_bytes());
            r.set.push_back(faces);
        }
        if !matches!(broken, "giveup") {
            r.give_up(now);
        }
        let silent = now.saturating_sub(r.last_input);
        if silent >= STOP {
            self.stop();
        } else if silent >= RELEASE && !std::mem::replace(&mut r.quiet, true) {
            self.acts.push(Act::Release);
        }
    }

    /// The game turned the view by itself: the watch follows, and its own look counts again once it repeated this one.
    pub fn turn(&mut self, look: Look) {
        if let Some(r) = &mut self.running {
            (r.tell, r.asked, r.look) = (Some(look), Some(look), look);
        }
    }

    /// The newest one replaces one still waiting. `seq` and `look` are filled in here.
    pub fn put_pose(&mut self, pose: Pose) {
        if let Some(r) = &mut self.running {
            r.pose = Some(pose);
        }
    }

    /// The set sent last is on the watch's screen, or there was none yet.
    pub fn wants_set(&self) -> bool {
        self.running.as_ref().is_some_and(|r| r.set.is_empty() && r.shown_set == r.set_id)
    }

    /// `session`: the one the set was made for; a set of an earlier one names textures the watch no longer holds.
    pub fn put_set(&mut self, session: u32, palette: &Palette, set: &Set) {
        let Some(r) = self.running.as_mut().filter(|r| r.id == session && r.set.is_empty()) else { return };
        if r.set_id == 0 {
            r.set.push_back(wire::world(r.id, palette));
        }
        r.set_id += 1;
        r.tally.faces.push(set.records.len());
        r.tally.solid += usize::from(set.cut.solid_leaves);
        r.set.extend(set.textures.new.chunks(TEXTURES).map(wire::textures));
        r.set.push_back(wire::faces(r.set_id, set.origin, set.records.iter().map(|f| (*f, set.textures.slots[&f.material]))));
    }

    /// Once a client tick: the faces to capture from `eye` now, bit each.
    pub fn next_cube(&mut self, eye: [f64; 3], now: Duration) -> Option<u8> {
        let (rate, single, broken) = (self.faces_a_second, self.single_faces, self.broken());
        self.running.as_mut()?.due(eye, now, rate, single, broken)
    }

    /// The JPEG files of faces seen from one eye point: a round. Dropped while one still has faces to start.
    pub fn put_cube(&mut self, session: u32, eye: [f64; 3], faces: Vec<(u8, Vec<u8>)>, now: Duration) {
        let broken = self.broken();
        let Some(r) = self.running.as_mut().filter(|r| r.id == session) else { return };
        if faces.is_empty() || r.rounds.iter().any(|r| !r.waiting.is_empty()) || faces.iter().any(|(_, f)| f.is_empty() || f.len() > wire::FACE_MAX) {
            return;
        }
        let mut rounds = vec![faces];
        // the gate's break check: every face swaps alone
        if broken == "mask" {
            rounds = rounds.remove(0).into_iter().map(|f| vec![f]).collect();
        }
        for waiting in rounds {
            let mask = waiting.iter().fold(0, |m, f| m | 1 << f.0);
            r.rounds.push_back(Round { number: r.next_round, mask, eye, at: now, waiting, last: 0 });
            r.next_round = r.next_round.wrapping_add(1);
        }
    }

    /// Hands every message due now to `send`; one it refuses (false) stays and is offered again. A pose is due whatever the rate says.
    pub fn send(&mut self, now: Duration, mut send: impl FnMut(&[u8]) -> bool) {
        self.credit = (self.credit + now.saturating_sub(self.credited).as_secs_f64() * RATE).min(SAVED);
        self.credited = now;
        let (rate, broken) = (self.faces_a_second, self.broken());
        let Some(r) = &mut self.running else { return };
        loop {
            r.next_face(now, rate, broken);
            // nothing is valid before `world`; then the pose, which is small and old at once
            let pose = r.pose.filter(|_| r.sent > 0).map(|p| wire::pose(&Pose { seq: r.seq, look: r.tell, ..p }));
            // a pose leaves in its tick, past rate and window: held back, it is a visible stop on the watch. Its bytes are charged, so the rate over time stays
            if pose.is_none() && self.credit <= 0.0 {
                return;
            }
            let from_set = r.set.front();
            let Some(message) = pose.as_ref().or(from_set).or(r.pieces.front()) else { return };
            let (length, open, kind) = (message.len() as u32, r.sent - r.received, message[wire::HEADER]);
            if (pose.is_none() && open > 0 && open + length > WINDOW) || !send(message) {
                return;
            }
            if pose.is_some() {
                (r.pose, r.tell) = (None, None);
            } else if from_set.is_some() {
                let message = r.set.pop_front().unwrap_or_default();
                if kind == wire::FACES {
                    if let Some(last) = r.tally.last_set.replace(now) {
                        r.tally.between.push(now.saturating_sub(last).as_millis());
                    }
                    (r.faces, r.set_wait) = (message, Some(Unshown { end: r.sent + length, counted: None }));
                }
            } else {
                r.pieces.pop_front();
                if std::mem::take(&mut r.fresh) {
                    r.started.push_back(now);
                }
                if r.pieces.is_empty()
                    && let Some(last) = r.unnamed.back_mut()
                {
                    last.1 = Some(Unshown { end: r.sent + length, counted: None });
                }
            }
            r.tally.bytes[usize::from(kind)] += u64::from(length);
            r.sent += length;
            self.credit -= f64::from(length);
        }
    }
}

fn buttons(i: &Input) -> [bool; 3] {
    [i.jump, i.sneak, i.sprint]
}

/// The same look on the wire, but for its last bit.
fn same(a: Look, b: Look) -> bool {
    let (a, b) = (wire::look(a), wire::look(b));
    let off = |i: usize| (i32::from(a[i]) - i32::from(b[i])).rem_euclid([360 * 64, 1 << 20][i]);
    off(0).min(360 * 64 - off(0)) <= 1 && off(1).min((1 << 20) - off(1)) <= 1
}
