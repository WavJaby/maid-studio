//! One watch session: when it runs, what goes out next, what the watch's messages mean for the game. No sockets, no game; the time is handed in.
use crate::set::Set;
use crate::textures::Palette;
use crate::wire::{self, FAR_SIDE, FromWatch, Input, Look, Phase, Pose};
use std::collections::VecDeque;
use std::time::Duration;

/// Bytes sent and not yet counted by the watch, all types together; a larger message goes alone.
pub const WINDOW: u32 = 32 * 1024;
/// Bytes a second in all.
pub const RATE: f64 = 150_000.0;
/// Unused rate kept: one client tick, since messages leave once a tick.
const SAVED: f64 = RATE / 20.0;
/// Textures and far rows go in messages of at most this, so that a pose never waits long behind one.
const PIECE: usize = 8 * 1024;
const TEXTURES: usize = (PIECE - wire::HEADER - 1) / wire::TEXTURE;
/// No `input` for this long releases every key; for this long ends the sending.
pub const RELEASE: Duration = Duration::from_millis(500);
pub const STOP: Duration = Duration::from_secs(5);
/// A whole set or far picture the watch counted and did not show within this is dropped: the watch may do so, and waiting would stop us for good.
pub const UNSHOWN: Duration = Duration::from_secs(2);
/// Far pictures: least time between two, and what makes a new one due.
const FAR_EVERY: Duration = Duration::from_secs(2);
const FAR_TURN: f32 = 15.0;
const FAR_WALK: f64 = 8.0;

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

/// A set or a far picture that left whole and was not shown yet.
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

#[derive(Default)]
struct Far {
    id: u32,
    at: Option<Duration>,
    look: Look,
    eye: [f64; 3],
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
    far: Far,
    shown_far: u32,
    rows: VecDeque<Vec<u8>>,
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
}

impl Session {
    /// `seed`: any number that differs from the last start's.
    pub fn new(seed: u32) -> Self {
        Self { hello: false, running: None, last_id: seed, credit: SAVED, credited: Duration::ZERO, acts: Vec::new(), refused: 0 }
    }

    /// The running session's id.
    pub fn id(&self) -> Option<u32> {
        self.running.as_ref().map(|r| r.id)
    }

    pub fn acts(&mut self) -> Vec<Act> {
        std::mem::take(&mut self.acts)
    }

    /// The watch is not there any more, or the route is gone.
    pub fn disconnected(&mut self) {
        self.hello = false;
        self.stop();
    }

    fn stop(&mut self) {
        if self.running.take().is_some() {
            self.acts.push(Act::Release);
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
                (r.last_input, r.quiet, r.seq) = (now, false, input.seq);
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
                self.acts.push(Act::Control { input, look });
            }
            // without fresh `input` nothing would let go of a hold
            FromWatch::Touch { phase, ray } if self.running.as_ref().is_some_and(|r| !r.quiet) => self.acts.push(Act::Touch { phase, ray }),
            FromWatch::Touch { .. } => {}
            FromWatch::Shown { session, set, far, .. } => {
                if let Some(r) = self.running.as_mut().filter(|r| r.id == session) {
                    // each swap of one repeats the other's last id: that ends no wait
                    (r.shown_set, r.shown_far) = (set, far);
                    if set == r.set_id {
                        r.set_wait = None;
                    }
                    if far == r.far.id {
                        r.far_wait = None;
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
        // as never drawn: the next one is due at once
        if Unshown::lost(&r.far_wait, now) {
            (r.far_wait, r.far.at, r.shown_far) = (None, None, r.far.id);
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
            (r.tell, r.asked) = (Some(look), Some(look));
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
        r.set.extend(set.textures.new.chunks(TEXTURES).map(wire::textures));
        r.set.push_back(wire::faces(r.set_id, set.origin, set.records.iter().map(|f| (*f, set.textures.slots[&f.material]))));
    }

    pub fn wants_far(&self, look: Look, eye: [f64; 3], now: Duration) -> bool {
        self.running.as_ref().is_some_and(|r| {
            // the first set goes first
            let free = r.set_id > 0 && r.rows.is_empty() && r.shown_far == r.far.id;
            let Some(at) = r.far.at else { return free };
            let walked = (0..3).map(|i| (eye[i] - r.far.eye[i]).powi(2)).sum::<f64>().sqrt();
            free && now.saturating_sub(at) >= FAR_EVERY && (between(look, r.far.look) >= FAR_TURN || walked >= FAR_WALK)
        })
    }

    /// `pixels`: `FAR_SIDE` squared, RGB565.
    pub fn put_far(&mut self, session: u32, look: Look, eye: [f64; 3], pixels: &[u16], now: Duration) {
        let Some(r) = self.running.as_mut().filter(|r| r.id == session && r.rows.is_empty()) else { return };
        r.far = Far { id: r.far.id + 1, at: Some(now), look, eye };
        let mut row = 0;
        while row < FAR_SIDE {
            let (bytes, rows) = crate::qoi::encode(&pixels[row * FAR_SIDE..], FAR_SIDE, PIECE - wire::HEADER - 13);
            r.rows.push_back(wire::far(r.far.id, look, row as u16, rows as u16, &bytes));
            row += rows;
        }
    }

    /// Hands every message due now to `send`; one it refuses (false) stays and is offered again. A pose is due whatever the rate says.
    pub fn send(&mut self, now: Duration, mut send: impl FnMut(&[u8]) -> bool) {
        self.credit = (self.credit + now.saturating_sub(self.credited).as_secs_f64() * RATE).min(SAVED);
        self.credited = now;
        let Some(r) = &mut self.running else { return };
        loop {
            // nothing is valid before `world`; then the pose, which is small and old at once
            let pose = r.pose.filter(|_| r.sent > 0).map(|p| wire::pose(&Pose { seq: r.seq, look: r.tell, ..p }));
            // a pose leaves in its tick, only the window holds it; its bytes are charged, so the rate over time stays
            if pose.is_none() && self.credit <= 0.0 {
                return;
            }
            let from_set = r.set.front();
            let Some(message) = pose.as_ref().or(from_set).or(r.rows.front()) else { return };
            let (length, open) = (message.len() as u32, r.sent - r.received);
            if (open > 0 && open + length > WINDOW) || !send(message) {
                return;
            }
            if pose.is_some() {
                (r.pose, r.tell) = (None, None);
            } else if from_set.is_some() {
                let message = r.set.pop_front().unwrap_or_default();
                if message[wire::HEADER] == wire::FACES {
                    (r.faces, r.set_wait) = (message, Some(Unshown { end: r.sent + length, counted: None }));
                }
            } else {
                r.rows.pop_front();
                if r.rows.is_empty() {
                    r.far_wait = Some(Unshown { end: r.sent + length, counted: None });
                }
            }
            r.sent += length;
            self.credit -= f64::from(length);
        }
    }
}

/// The same look on the wire, but for its last bit.
fn same(a: Look, b: Look) -> bool {
    let (a, b) = (wire::look(a), wire::look(b));
    let off = |i: usize| (i32::from(a[i]) - i32::from(b[i])).rem_euclid([360 * 64, 1 << 20][i]);
    off(0).min(360 * 64 - off(0)) <= 1 && off(1).min((1 << 20) - off(1)) <= 1
}

/// Degrees between two looks.
fn between(a: Look, b: Look) -> f32 {
    let [(_, yc), (ps, pc), (qs, qc)] = [a[0] - b[0], a[1], b[1]].map(|d| d.to_radians().sin_cos());
    (ps * qs + pc * qc * yc).clamp(-1.0, 1.0).acos().to_degrees()
}
