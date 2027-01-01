//! The gates' stand-in for the backend and the watch behind it: in the game at the place of the socket (W2b), or behind a real port on
//! 127.0.0.1 in host/src/bin/relay.rs (W2e). Nothing leaves the PC.
//! It checks the sign-in, answers like the watch, and records every message both ways.
//! Recording: `VXR1`, then records, little endian: time in ms u32, kind u8 (`Kind`), length u32, then the bytes. Binary records are whole wire messages.
//! While `game` is off the watch sends nothing.
use crate::route::{Dial, Event, Sent, Socket};
use crate::wire::{self, Input, Look, Phase, watch};
use std::fs::File;
use std::io::{BufWriter, Write};
use std::sync::Mutex;
use std::time::Instant;

pub static STANDIN: Mutex<Option<Standin>> = Mutex::new(None);

/// What the access file holds where the stand-in takes the socket's place.
const URL: &str = "wss://watch.invalid/game";
#[derive(Clone, Copy)]
enum Kind {
    ToWatch = 0,
    FromWatch = 1,
    TextToWatch = 2,
}

/// Client ticks from a message to the watch's answer, there and back.
const LAG: u32 = 4;

pub struct Standin {
    begin: Instant,
    record: BufWriter<File>,
    ticket: u64,
    events: Vec<(u64, Event)>,
    /// The only sign-in taken.
    auth: String,
    /// How much the game holds just now, where this process can ask.
    held: Option<fn() -> usize>,
    /// Close code to answer the next sign-in with.
    refuse: Option<u16>,
    signed: bool,
    silent: bool,
    /// The last `input` sent; after it, when the keys were let go and when the last message of the mod came, while silent.
    input_at: Instant,
    released: bool,
    last_ms: u128,
    tick: u32,
    input: Input,
    session: u32,
    /// Swaps to tell and when.
    shown: Option<(u32, u32, u32)>,
    set: u32,
    far: u32,
    cube: watch::Cube,
    /// Set and face to take without a `shown`, once, and when that happened.
    drop: [Option<Option<Instant>>; 2],
    hello_at: Instant,
    first: bool,
    /// Bytes and messages by type since the last `report`.
    count: [(u64, u32); 8],
    since: Instant,
    eye: [f64; 3],
}

impl Standin {
    pub fn new(path: &str, refuse: Option<u16>, key: &str, held: Option<fn() -> usize>) -> std::io::Result<Self> {
        let now = Instant::now();
        let mut record = BufWriter::new(File::create(path)?);
        record.write_all(b"VXR1")?;
        Ok(Self {
            begin: now,
            record,
            ticket: 0,
            events: Vec::new(),
            auth: format!(r#"{{"type":"auth","key":"{key}"}}"#),
            held,
            refuse,
            signed: false,
            silent: false,
            input_at: now,
            released: false,
            last_ms: 0,
            tick: 0,
            input: Input::default(),
            session: 0,
            shown: None,
            set: 0,
            far: 0,
            cube: watch::Cube::default(),
            drop: [None; 2],
            hello_at: now,
            first: false,
            count: [(0, 0); 8],
            since: now,
            eye: [0.0; 3],
        })
    }

    fn note(&mut self, kind: Kind, data: &[u8]) {
        let ms = self.begin.elapsed().as_millis() as u32;
        let head = [&ms.to_le_bytes()[..], &[kind as u8], &(data.len() as u32).to_le_bytes()].concat();
        let _ = self.record.write_all(&head).and_then(|()| self.record.write_all(data));
    }
    /// A message of the watch.
    fn answer(&mut self, message: Vec<u8>) {
        if !self.signed {
            return;
        }
        self.note(Kind::FromWatch, &message);
        self.events.push((self.ticket, Event::Binary(message)));
    }
    /// A text of the backend to the mod.
    fn tell(&mut self, text: &str) {
        self.events.push((self.ticket, Event::Text(text.into())));
    }
    /// The backend's word to the watch: on while the mod is signed in.
    fn game(&mut self, on: bool) {
        if std::mem::replace(&mut self.signed, on) != on {
            self.note(Kind::TextToWatch, format!(r#"{{"type":"game","on":{on}}}"#).as_bytes());
        }
    }
    fn hello(&mut self) {
        self.answer(watch::hello());
        (self.hello_at, self.first) = (Instant::now(), true);
    }

    /// `drop set|far` `walk F,L` `look YAW,PITCH` `keys jump sneak sprint` `tap|hold|move|end|interact YAW,PITCH` `silent on|off` `hello` `device on|off` `report LABEL` `close CODE`
    pub fn command(&mut self, line: &str) {
        let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
        let pair = || rest.split_once(',').and_then(|(a, b)| Some([a.parse().ok()?, b.parse().ok()?])).unwrap_or([0.0; 2]);
        let mut touch = |phase| {
            let message = watch::touch(self.tick, phase, pair());
            self.answer(message);
        };
        match name {
            "tap" => touch(Phase::Tap),
            "hold" => touch(Phase::HoldStart),
            "move" => touch(Phase::HoldMove),
            "end" => touch(Phase::HoldEnd),
            "interact" => touch(Phase::Interact),
            "walk" => self.input.walk = pair(),
            "look" => self.input.look = pair(),
            "keys" => (self.input.jump, self.input.sneak, self.input.sprint) = (rest.contains("jump"), rest.contains("sneak"), rest.contains("sprint")),
            "silent" => {
                (self.silent, self.released, self.last_ms) = (rest == "on", false, 0);
                say!("STANDIN silent {rest}");
            }
            "drop" => self.drop[usize::from(rest == "far")] = Some(None),
            "hello" => self.hello(),
            // pressed and released within one tick
            "tapjump" => {
                for jump in [true, false] {
                    (self.input.jump, self.input.seq) = (jump, self.input.seq + 1);
                    let message = watch::input(&self.input);
                    self.answer(message);
                }
            }
            "device" => {
                self.tell(&format!(r#"{{"type":"device","connected":{}}}"#, rest == "on"));
                if rest == "on" {
                    self.hello();
                }
            }
            "close" => {
                self.game(false);
                self.events.push((self.ticket, Event::Closed(rest.parse().ok())));
            }
            "report" => {
                let seconds = self.since.elapsed().as_secs_f64();
                let of = |kind: u8| (self.count[usize::from(kind)].0 as f64 / seconds).round();
                let all: u64 = self.count.iter().map(|c| c.0).sum();
                let [x, y, z] = self.eye;
                say!(
                    "STANDIN {rest} seconds={seconds:.1} last_ms={} bytes_per_s={:.0} world={} textures={} faces={} pose={} far={} sets={} poses={} eye={x:.2},{y:.2},{z:.2} look={:.1},{:.1}",
                    self.last_ms,
                    all as f64 / seconds,
                    of(wire::WORLD),
                    of(wire::TEXTURES),
                    of(wire::FACES),
                    of(wire::POSE),
                    of(wire::FAR),
                    self.count[usize::from(wire::FACES)].1,
                    self.count[usize::from(wire::POSE)].1,
                    self.input.look[0],
                    self.input.look[1],
                );
                (self.count, self.since) = ([(0, 0); 8], Instant::now());
                let _ = self.record.flush();
            }
            _ => say!("stand-in: unknown {line}"),
        }
    }

    /// False for the one dropped; the next of its kind says how long the mod took.
    fn swaps(&mut self, of: usize, id: u32) -> bool {
        let name = ["set", "far"][of];
        match self.drop[of] {
            Some(None) => {
                self.drop[of] = Some(Some(Instant::now()));
                say!("STANDIN dropped {name} {id}");
                return false;
            }
            Some(Some(at)) => {
                self.drop[of] = None;
                say!("STANDIN again {name} {id} after_ms={}", at.elapsed().as_millis());
            }
            None => {}
        }
        true
    }

    fn got(&mut self, m: &[u8]) {
        let u32_at = |at: usize| u32::from_le_bytes([m[at], m[at + 1], m[at + 2], m[at + 3]]);
        let kind = m[32];
        if self.silent {
            self.last_ms = self.input_at.elapsed().as_millis();
        }
        self.input.received = if kind == wire::WORLD { 0 } else { self.input.received } + m.len() as u32;
        let count = &mut self.count[usize::from(kind)];
        (count.0, count.1) = (count.0 + m.len() as u64, count.1 + 1);
        match kind {
            wire::WORLD => {
                (self.session, self.set, self.far, self.cube, self.shown) = (u32_at(33), 0, 0, watch::Cube::default(), None);
                say!("STANDIN world session={}", self.session);
            }
            wire::FACES => {
                if self.swaps(0, u32_at(33)) {
                    self.set = u32_at(33);
                    self.shown = Some((self.tick + LAG, self.set, self.far));
                }
                if std::mem::take(&mut self.first) {
                    say!("STANDIN first set after_ms={} bytes={}", self.hello_at.elapsed().as_millis(), self.input.received);
                    let _ = self.record.flush();
                }
            }
            wire::FAR => match self.cube.take(m) {
                Ok(Some(face)) => {
                    if self.swaps(1, face.id) {
                        self.far = face.id;
                        self.shown = Some((self.tick + LAG, self.set, self.far));
                    }
                    say!(
                        "STANDIN face={} round={} id={} bytes={} stored={} rounds={} dropped={}",
                        face.face,
                        face.round,
                        face.id,
                        face.jpeg.as_ref().map_or(0, Vec::len),
                        face.jpeg.is_some(),
                        self.cube.rounds,
                        self.cube.dropped
                    );
                }
                Ok(None) => {}
                Err(why) => say!("STANDIN bad face piece: {why}"),
            },
            wire::POSE => {
                let part = |at: usize| f64::from(u32_at(at) as i32) + f64::from(u16::from_le_bytes([m[at + 4], m[at + 5]])) / 65536.0;
                self.eye = [part(41), part(53), part(47)];
                if m[59] & 8 != 0 {
                    let v = |at: usize| f32::from(i16::from_le_bytes([m[at], m[at + 1]])) / 64.0;
                    let look: Look = [v(60) - 90.0, -v(62)];
                    self.input.look = look;
                    say!("STANDIN look set {:.1},{:.1}", look[0], look[1]);
                }
            }
            _ => {}
        }
    }
}

impl Socket for Standin {
    fn open(&mut self, to: &Dial) -> Option<u64> {
        self.ticket += 1;
        say!("STANDIN open {} address={}", self.ticket, matches!(to, Dial::Game(url) if url == URL));
        self.events.push((self.ticket, Event::Open));
        Some(self.ticket)
    }
    fn text(&mut self, _: u64, text: &str) -> Sent {
        let ok = text == self.auth && self.refuse.is_none();
        say!("STANDIN sign-in ok={ok}");
        if !ok {
            self.events.push((self.ticket, Event::Closed(Some(self.refuse.unwrap_or(4003)))));
            return Sent::Yes;
        }
        self.tell(r#"{"type":"device","connected":true}"#);
        self.game(true);
        self.hello();
        Sent::Yes
    }
    fn binary(&mut self, _: u64, data: &[u8]) -> Sent {
        if !self.signed {
            say!("STANDIN binary before the sign-in");
        }
        self.note(Kind::ToWatch, data);
        self.got(data);
        Sent::Yes
    }
    fn close(&mut self, ticket: u64) {
        say!("STANDIN closed {ticket}");
        self.game(false);
        let _ = self.record.flush();
    }
    /// Once a client tick: also the watch's own clock.
    fn events(&mut self) -> Vec<(u64, Event)> {
        self.tick += 1;
        if self.signed && !self.silent && self.session != 0 {
            self.input.seq += 1;
            let message = watch::input(&self.input);
            self.input_at = Instant::now();
            self.answer(message);
            if let Some((_, set, far)) = self.shown.take_if(|s| s.0 <= self.tick) {
                let message = watch::shown(self.session, set, far, 30);
                self.answer(message);
            }
        }
        if self.silent && !self.released && self.held.is_some_and(|held| held() == 0) {
            self.released = true;
            say!("STANDIN released after_ms={}", self.input_at.elapsed().as_millis());
        }
        std::mem::take(&mut self.events)
    }
}
