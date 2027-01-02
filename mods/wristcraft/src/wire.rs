//! Messages between the mod and the watch: a 32-byte header, one type byte, then the fields, little endian. No sockets, no game.
use crate::faces::Record;
use crate::textures::{Palette, Slot};

pub const HEADER: usize = 32;
/// Largest message, header included; the relay closes the connection above it.
pub const MAX: usize = 32_768;
const VERSION: u8 = 1;
const KIND: u8 = 7;
/// Of `hello`.
pub const FORMAT: u8 = 1;

pub const WORLD: u8 = 1;
pub const TEXTURES: u8 = 2;
pub const FACES: u8 = 3;
pub const POSE: u8 = 4;
pub const FAR: u8 = 6;
pub const HELLO: u8 = 128;
pub const INPUT: u8 = 129;
pub const TOUCH: u8 = 130;
pub const SHOWN: u8 = 132;

/// Bytes of a texture in `textures`: slot and indices.
pub const TEXTURE: usize = 257;
/// Side of one face of the far cube; the watch may ask for padding to a multiple of 16: here only.
pub const FACE_SIDE: usize = 344;
/// Largest JPEG of a face the watch takes.
pub const FACE_MAX: usize = 65_536;
/// Faces of the cube: 0-3 = wire yaw 0, 90, 180, 270; 4 up (top edge to wire yaw 180), 5 down (top edge to wire yaw 0).
pub const CUBE: usize = 6;

/// A look in the game's degrees.
pub type Look = [f32; 2];

/// Writes one message; the length goes into the header at the end.
struct Writer(Vec<u8>);

impl Writer {
    fn new(kind: u8, room: usize) -> Self {
        let mut out = Vec::with_capacity(HEADER + 1 + room);
        out.extend_from_slice(b"PAIF");
        out.extend_from_slice(&[VERSION, KIND, HEADER as u8, 0]);
        out.resize(HEADER, 0);
        out.push(kind);
        Self(out)
    }
    fn put<const N: usize>(&mut self, bytes: [u8; N]) -> &mut Self {
        self.0.extend_from_slice(&bytes);
        self
    }
    /// An eye point on the game's axes, as x, z, y of block i32 and fraction u16.
    fn eye(&mut self, at: [f64; 3]) -> &mut Self {
        for i in [0, 2, 1] {
            let block = at[i].floor();
            self.put((block as i32).to_le_bytes()).put((((at[i] - block) * 65536.0) as u16).to_le_bytes());
        }
        self
    }
    fn done(mut self) -> Vec<u8> {
        let payload = (self.0.len() - HEADER) as u32;
        self.0[24..28].copy_from_slice(&payload.to_le_bytes());
        self.0
    }
}

/// Wire yaw = game yaw + 90, pitch up positive; degrees x 64, yaw within +-180.
pub fn look([yaw, pitch]: Look) -> [i16; 2] {
    let yaw = (yaw + 90.0 + 180.0).rem_euclid(360.0) - 180.0;
    [(yaw * 64.0).round() as i16, (-pitch * 64.0).round() as i16]
}
fn game_look([yaw, pitch]: [i16; 2]) -> Look {
    [(f32::from(yaw) / 64.0 - 90.0 + 180.0).rem_euclid(360.0) - 180.0, -f32::from(pitch) / 64.0]
}

pub fn world(session: u32, palette: &Palette) -> Vec<u8> {
    let mut w = Writer::new(WORLD, 4 + 4096);
    w.put(session.to_le_bytes());
    for colour in palette.levels().as_flattened() {
        w.put(colour.to_le_bytes());
    }
    w.done()
}

pub fn textures(slots: &[(u8, Slot)]) -> Vec<u8> {
    let mut w = Writer::new(TEXTURES, slots.len() * TEXTURE);
    for (slot, texels) in slots {
        w.put([*slot]).put(*texels);
    }
    w.done()
}

/// The watch drops a whole set, without a `shown`, over any of these, and with one set in flight none would follow.
fn drawable(r: &Record) -> bool {
    let size = 1..=i32::from(u8::MAX);
    let reach = r.width.max(r.height);
    size.contains(&r.width) && size.contains(&r.height) && r.at.iter().all(|&v| v >= i32::from(i16::MIN) && v <= i32::from(i16::MAX) - reach)
}

/// `origin` on the game's axes. Records the watch cannot take are left out.
pub fn faces(id: u32, origin: [i32; 3], records: impl Iterator<Item = (Record, u8)>) -> Vec<u8> {
    let records: Vec<(Record, u8)> = records.filter(|(r, _)| drawable(r)).take(crate::faces::LIMIT).collect();
    let mut w = Writer::new(FACES, 18 + records.len() * 12);
    w.put(id.to_le_bytes());
    for i in [0, 2, 1] {
        w.put(origin[i].to_le_bytes());
    }
    w.put((records.len() as u16).to_le_bytes());
    for (record, slot) in records {
        w.put(record.bytes(slot));
    }
    w.done()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Pose {
    pub tick: u32,
    /// The last `input` applied.
    pub seq: u32,
    /// Game axes.
    pub eye: [f64; 3],
    pub flying: bool,
    pub sneaking: bool,
    pub in_water: bool,
    /// The look the game set by itself; the watch turns to it.
    pub look: Option<Look>,
}

pub fn pose(p: &Pose) -> Vec<u8> {
    let mut w = Writer::new(POSE, 31);
    w.put(p.tick.to_le_bytes()).put(p.seq.to_le_bytes()).eye(p.eye);
    w.put([u8::from(p.flying) | u8::from(p.sneaking) << 1 | u8::from(p.in_water) << 2 | u8::from(p.look.is_some()) << 3]);
    for v in p.look.map_or([0; 2], look) {
        w.put(v.to_le_bytes());
    }
    w.done()
}

/// What every piece of a face of the far cube says about it.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Far {
    /// New with every face sent, only grows.
    pub id: u32,
    pub face: u8,
    /// The same for the faces captured together, and `mask` = which they are (bit a face); the watch swaps them together.
    pub round: u8,
    pub mask: u8,
    /// Where the round was seen from, game axes.
    pub eye: [f64; 3],
    /// Bytes of the whole JPEG.
    pub total: u32,
}

/// One piece of a face's JPEG, from `offset` of `total` bytes.
pub fn far(of: &Far, offset: u32, bytes: &[u8]) -> Vec<u8> {
    let mut w = Writer::new(FAR, 32 + bytes.len());
    w.put(of.id.to_le_bytes()).put([of.face, of.round, of.mask]).eye(of.eye).put(offset.to_le_bytes()).put(of.total.to_le_bytes());
    w.0.extend_from_slice(bytes);
    w.done()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Input {
    pub seq: u32,
    /// Bytes the watch got since the last `world`, that message included.
    pub received: u32,
    /// Forward and left, -1 to 1.
    pub walk: [f32; 2],
    pub look: Look,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Tap,
    HoldStart,
    HoldMove,
    HoldEnd,
    Interact,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FromWatch {
    Hello,
    Input(Input),
    Touch { phase: Phase, ray: Look },
    Shown { session: u32, set: u32, far: u32, frame_ms: u8 },
}

/// None = not a message of this format: wrong header, length, type or value.
pub fn decode(message: &[u8]) -> Option<FromWatch> {
    let (header, rest) = message.split_first_chunk::<HEADER>()?;
    let length = u32::from_le_bytes(*header[24..].first_chunk()?);
    let right = header[..8] == [b'P', b'A', b'I', b'F', VERSION, KIND, HEADER as u8, 0] && length as usize == rest.len() && message.len() <= MAX;
    let (&kind, body) = rest.split_first().filter(|_| right)?;
    let u32_at = |at: usize| Some(u32::from_le_bytes(*body.get(at..)?.first_chunk()?));
    let look_at = |at: usize| {
        let v = |at: usize| Some(i16::from_le_bytes(*body.get(at..)?.first_chunk()?));
        let [yaw, pitch] = [v(at)?, v(at + 2)?];
        // +-180 and +-90 degrees
        (yaw.unsigned_abs() <= 180 * 64 && pitch.unsigned_abs() <= 90 * 64).then(|| game_look([yaw, pitch]))
    };
    match (kind, body.len()) {
        (HELLO, 6) => {
            let [version, angle, screen @ ..] = *body.first_chunk::<6>()?;
            (version == FORMAT && (1..180).contains(&angle) && screen != [0; 4]).then_some(FromWatch::Hello)
        }
        (INPUT, 15) => {
            let step = |at: usize| Some(body[at] as i8).filter(|v| *v != i8::MIN).map(|v| f32::from(v) / 127.0);
            let buttons = Some(body[14]).filter(|b| *b < 8)?;
            Some(FromWatch::Input(Input {
                seq: u32_at(0)?,
                received: u32_at(4)?,
                walk: [step(8)?, step(9)?],
                look: look_at(10)?,
                jump: buttons & 1 != 0,
                sneak: buttons & 2 != 0,
                sprint: buttons & 4 != 0,
            }))
        }
        (TOUCH, 9) => {
            let phase = [Phase::Tap, Phase::HoldStart, Phase::HoldMove, Phase::HoldEnd, Phase::Interact].get(usize::from(body[4])).copied()?;
            Some(FromWatch::Touch { phase, ray: look_at(5)? })
        }
        (SHOWN, 13) => Some(FromWatch::Shown { session: u32_at(0)?, set: u32_at(4)?, far: u32_at(8)?, frame_ms: body[12] }),
        _ => None,
    }
}

/// The watch's side of the codec, for the stand-in and the tests.
#[cfg(watch_probe)]
pub mod watch {
    use super::*;
    use std::collections::VecDeque;

    pub fn hello() -> Vec<u8> {
        let mut w = Writer::new(HELLO, 6);
        w.put([FORMAT, 70]).put(240u16.to_le_bytes()).put(240u16.to_le_bytes());
        w.done()
    }
    pub fn input(i: &Input) -> Vec<u8> {
        let mut w = Writer::new(INPUT, 15);
        w.put(i.seq.to_le_bytes()).put(i.received.to_le_bytes()).put(i.walk.map(|v| (v * 127.0).round() as i8 as u8));
        for v in look(i.look) {
            w.put(v.to_le_bytes());
        }
        w.put([u8::from(i.jump) | u8::from(i.sneak) << 1 | u8::from(i.sprint) << 2]);
        w.done()
    }
    pub fn touch(seq: u32, phase: Phase, ray: Look) -> Vec<u8> {
        let mut w = Writer::new(TOUCH, 9);
        w.put(seq.to_le_bytes()).put([phase as u8]);
        for v in look(ray) {
            w.put(v.to_le_bytes());
        }
        w.done()
    }
    pub fn shown(session: u32, set: u32, far: u32, frame_ms: u8) -> Vec<u8> {
        let mut w = Writer::new(SHOWN, 13);
        w.put(session.to_le_bytes()).put(set.to_le_bytes()).put(far.to_le_bytes()).put([frame_ms]);
        w.done()
    }

    /// Faces received and not yet decoded that the watch holds at most.
    pub const SLOTS: usize = 3;

    /// An eye point as `pose` and `far` carry it.
    pub fn eye(at: &[u8]) -> [f64; 3] {
        let part = |i: usize| f64::from(i32::from_le_bytes([at[i], at[i + 1], at[i + 2], at[i + 3]])) + f64::from(u16::from_le_bytes([at[i + 4], at[i + 5]])) / 65536.0;
        [part(0), part(12), part(6)]
    }

    /// A face the watch decoded: answer with `shown` of its id. `whole`: it was the last of its round, which is on the screen now.
    #[derive(Debug, PartialEq)]
    pub struct Decoded {
        pub head: Far,
        pub jpeg: Vec<u8>,
        pub whole: bool,
    }

    /// The watch's cube: pieces of one face in order, three slots until decoded in order, the faces of a round's mask swapped together.
    #[derive(Default)]
    pub struct Cube {
        /// The face being received, and whether no slot was free for it.
        piece: Option<(Far, Vec<u8>, bool)>,
        slots: VecDeque<(Far, Vec<u8>)>,
        /// A round of which nothing more is named: a face of it was refused.
        void: Option<u8>,
        /// Decoded faces of the round being gathered.
        gathered: Vec<(Far, Vec<u8>)>,
        /// Bit a face that came once since `world`: until all six did, each is shown as it is decoded.
        come: u8,
        /// Each face on the screen: its eye point and its file.
        pub shown: [Option<([f64; 3], Vec<u8>)>; CUBE],
        /// Rounds swapped, and rounds dropped unfinished.
        pub rounds: u32,
        pub dropped: u32,
    }

    impl Cube {
        /// A `far` message; Some: a face arrived whole and took a slot. Err: a piece out of order or a value the format forbids.
        pub fn take(&mut self, m: &[u8]) -> Result<Option<Far>, &'static str> {
            let body = m.get(HEADER + 1..).filter(|b| b.len() > 33).ok_or("short")?;
            let u32_at = |at: usize| u32::from_le_bytes([body[at], body[at + 1], body[at + 2], body[at + 3]]);
            let head = Far { id: u32_at(0), face: body[4], round: body[5], mask: body[6], eye: eye(&body[7..25]), total: u32_at(29) };
            let (offset, bytes) = (u32_at(25), &body[33..]);
            let bit = 1u8.checked_shl(u32::from(head.face)).unwrap_or(0);
            if usize::from(head.face) >= CUBE || head.mask >> CUBE != 0 || head.mask & bit == 0 || head.total == 0 || head.total as usize > FACE_MAX || bytes.len() > 8 * 1024 {
                return Err("value");
            }
            if offset == 0 {
                self.void = self.void.filter(|r| *r == head.round);
                self.piece = Some((head, Vec::new(), self.slots.len() >= SLOTS));
            }
            let Some((of, held, full)) = self.piece.as_mut() else { return Err("no start") };
            if *of != head || held.len() != offset as usize || held.len() + bytes.len() > head.total as usize {
                return Err("order");
            }
            held.extend_from_slice(bytes);
            if held.len() < head.total as usize {
                return Ok(None);
            }
            let full = *full;
            let jpeg = self.piece.take().map_or_else(Vec::new, |p| p.1);
            if full {
                self.refuse_round(head.round);
            }
            if self.void == Some(head.round) {
                return Ok(None);
            }
            self.slots.push_back((head, jpeg));
            Ok(Some(head))
        }

        /// A face the watch cannot take (the gates' lost face): nothing more of its round is named.
        pub fn refuse(&mut self, round: u8) {
            self.refuse_round(round);
        }

        fn refuse_round(&mut self, round: u8) {
            self.void = Some(round);
            self.slots.retain(|(h, _)| h.round != round);
            if self.gathered.first().is_some_and(|(h, _)| h.round == round) {
                self.gathered.clear();
                self.dropped += 1;
            }
        }

        /// The oldest face in a slot.
        pub fn decode(&mut self) -> Option<Decoded> {
            let (head, jpeg) = self.slots.pop_front()?;
            if self.gathered.first().is_some_and(|(h, _)| h.round != head.round) {
                self.gathered.clear();
                self.dropped += 1;
            }
            if self.come != (1 << CUBE) - 1 {
                self.come |= 1 << head.face;
                self.shown[usize::from(head.face)] = Some((head.eye, jpeg.clone()));
            }
            self.gathered.push((head, jpeg.clone()));
            let whole = self.gathered.iter().fold(0, |bits, (h, _)| bits | 1 << h.face) == head.mask;
            if whole {
                for (h, jpeg) in self.gathered.drain(..) {
                    self.shown[usize::from(h.face)] = Some((h.eye, jpeg));
                }
                self.rounds += 1;
            }
            Some(Decoded { head, jpeg, whole })
        }
    }
}
