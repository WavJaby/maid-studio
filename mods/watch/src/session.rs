//! One watch session: when it runs, what goes out next, what the watch's messages mean for the game. No sockets, no game; the time is handed in.
use crate::set::Set;
use crate::textures::Palette;
use crate::wire::{self, CUBE, FromWatch, Input, Look, Phase, Pose};
use std::collections::VecDeque;
use std::time::Duration;

/// Bytes sent and not yet counted by the watch, all types together; a larger message goes alone.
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
/// What makes the next round of the cube due: this far from the eye point of the last, or that point this old. Never a turn.
pub const CUBE_WALK: f64 = 8.0;
pub const CUBE_AGE: Duration = Duration::from_secs(15);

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

/// The round of the cube last taken; whole once the watch showed all six faces.
struct Cube {
    round: u8,
    eye: [f64; 3],
    at: Duration,
    faces: [Vec<u8>; CUBE],
    /// Bit a face the watch showed.
    shown: u8,
    /// The face on its way.
    flying: Option<usize>,
}

impl Cube {
    fn whole(&self) -> bool {
        self.shown == (1 << CUBE) - 1
    }
}

/// The faces in the order they go: the one in view, its neighbours, up, behind, down last.
pub fn order([yaw, pitch]: Look) -> [usize; CUBE] {
    let front = (((yaw + 90.0) / 90.0).round() as i32).rem_euclid(4) as usize;
    let [right, back, left] = [1, 2, 3].map(|turn| (front + turn) % 4);
    // the game's pitch is negative upwards
    if pitch < -45.0 { [4, front, right, left, back, 5] } else { [front, right, left, 4, back, 5] }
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
            "SESSION sets={} faces={} solid_sets={} bytes world={world} textures={textures} faces={faces} pose={pose} far={far} ms_between_sets={} rounds={} seconds_a_round={}",
            self.faces.len(),
            spread(&mut self.faces),
            self.solid,
            spread(&mut self.between),
            self.rounds.len(),
            spread(&mut self.rounds),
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
    far_wait: Option<Unshown>,
    pose: Option<Pose>,
    /// A look the watch still has to be told, and the one it has not repeated yet.
    tell: Option<Look>,
    asked: Option<Look>,
    /// The newest `input` as it came, and whether the buttons handed on hold more than it: a press released within the same tick.
    newest: Input,
    latched: bool,
    /// Where the watch looks, as last told.
    look: Look,
    cube: Option<Cube>,
    /// The id of the face sent last, new with every send.
    far_id: u32,
    pieces: VecDeque<Vec<u8>>,
    tally: Tally,
}

impl Running {
    /// Starts the next face of the round, one in flight; chosen when it starts, by where the watch looks then.
    fn next_face(&mut self, plain: bool) {
        let Some(cube) = self.cube.as_mut() else { return };
        if cube.flying.is_some() || !self.set.is_empty() {
            return;
        }
        cube.flying = if plain { [0, 1, 2, 3, 4, 5] } else { order(self.look) }.into_iter().find(|&f| cube.shown & (1 << f) == 0);
        self.queue_face();
    }

    fn queue_face(&mut self) {
        let Some(cube) = &self.cube else { return };
        let Some(face) = cube.flying else { return };
        self.far_id += 1;
        let jpeg = &cube.faces[face];
        self.pieces = jpeg
            .chunks(PIECE)
            .enumerate()
            .map(|(i, bytes)| wire::far(self.far_id, face as u8, cube.round, (i * PIECE) as u32, jpeg.len() as u32, bytes))
            .collect();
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
    /// Gate's break check: faces in the wire's order, not the view's.
    #[cfg(watch_probe)]
    pub plain_order: bool,
    /// Gate's break check: no cube after the first.
    #[cfg(watch_probe)]
    pub no_refresh: bool,
    /// A line for each session that ended, for the log.
    pub reports: Vec<String>,
}

impl Session {
    /// `seed`: any number that differs from the last start's.
    pub fn new(seed: u32) -> Self {
        Self { hello: false, running: None, last_id: seed, credit: SAVED, credited: Duration::ZERO, acts: Vec::new(), refused: 0, reports: Vec::new(), #[cfg(watch_probe)] plain_order: false, #[cfg(watch_probe)] no_refresh: false }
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
                for wait in [&mut r.set_wait, &mut r.far_wait].into_iter().flatten() {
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
                    let Some(cube) = r.cube.as_mut().filter(|_| far == r.far_id) else { return };
                    // the watch may answer before the last piece was counted; a face not yet all sent cannot be shown
                    if r.pieces.is_empty()
                        && let Some(face) = cube.flying.take()
                    {
                        cube.shown |= 1 << face;
                        r.far_wait = None;
                        if cube.whole() {
                            r.tally.rounds.push(now.saturating_sub(cube.at).as_secs_f64());
                        }
                    }
                }
            }
        }
    }

    /// Silence, and what the watch did not show.
    pub fn tick(&mut self, now: Duration) {
        let Some(r) = &mut self.running else { return };
        // its textures are on the watch: the faces alone again, as a new set
        if Unshown::lost(&r.set_wait, now) {
            r.set_wait = None;
            r.set_id += 1;
            let mut faces = std::mem::take(&mut r.faces);
            faces[wire::HEADER + 1..wire::HEADER + 5].copy_from_slice(&r.set_id.to_le_bytes());
            r.set.push_back(faces);
        }
        // the same face of the same round, as a new one
        if Unshown::lost(&r.far_wait, now) {
            r.far_wait = None;
            r.queue_face();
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

    /// A new round is due: none yet, or the last one is whole and the eye walked away from it or it is old.
    pub fn wants_cube(&self, eye: [f64; 3], now: Duration) -> bool {
        #[cfg(watch_probe)]
        if self.no_refresh && self.running.as_ref().is_some_and(|r| r.cube.is_some()) {
            return false;
        }
        // the first set goes first
        self.running.as_ref().filter(|r| r.set_id > 0 && !r.quiet).is_some_and(|r| {
            r.cube.as_ref().is_none_or(|c| {
                let walked = (0..3).map(|i| (eye[i] - c.eye[i]).powi(2)).sum::<f64>().sqrt();
                c.whole() && (walked >= CUBE_WALK || now.saturating_sub(c.at) >= CUBE_AGE)
            })
        })
    }

    /// Six JPEG files of one eye point, by face. Dropped while a round is still under way.
    pub fn put_cube(&mut self, session: u32, eye: [f64; 3], faces: [Vec<u8>; CUBE], now: Duration) {
        let Some(r) = self.running.as_mut().filter(|r| r.id == session) else { return };
        if r.cube.as_ref().is_some_and(|c| !c.whole()) || faces.iter().any(|f| f.is_empty() || f.len() > wire::FACE_MAX) {
            return;
        }
        let round = r.cube.as_ref().map_or(0, |c| c.round.wrapping_add(1));
        r.cube = Some(Cube { round, eye, at: now, faces, shown: 0, flying: None });
    }

    /// Hands every message due now to `send`; one it refuses (false) stays and is offered again. A pose is due whatever the rate says.
    pub fn send(&mut self, now: Duration, mut send: impl FnMut(&[u8]) -> bool) {
        self.credit = (self.credit + now.saturating_sub(self.credited).as_secs_f64() * RATE).min(SAVED);
        self.credited = now;
        let Some(r) = &mut self.running else { return };
        loop {
            #[cfg(watch_probe)]
            let plain = self.plain_order;
            #[cfg(not(watch_probe))]
            let plain = false;
            r.next_face(plain);
            // nothing is valid before `world`; then the pose, which is small and old at once
            let pose = r.pose.filter(|_| r.sent > 0).map(|p| wire::pose(&Pose { seq: r.seq, look: r.tell, ..p }));
            // a pose leaves in its tick, only the window holds it; its bytes are charged, so the rate over time stays
            if pose.is_none() && self.credit <= 0.0 {
                return;
            }
            let from_set = r.set.front();
            let Some(message) = pose.as_ref().or(from_set).or(r.pieces.front()) else { return };
            let (length, open, kind) = (message.len() as u32, r.sent - r.received, message[wire::HEADER]);
            if (open > 0 && open + length > WINDOW) || !send(message) {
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
                if r.pieces.is_empty() {
                    r.far_wait = Some(Unshown { end: r.sent + length, counted: None });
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
