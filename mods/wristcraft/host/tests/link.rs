//! The messages, the sender's rules, the session and the relay, each with the time handed in.
use std::time::Duration;
use watch_host::faces::{Cut, Material, Record};
use watch_host::route::{ANSWER, Access, Dial, Event, FIRST, News, Relay, Route, STEADY, Sent, Socket};
use watch_host::session::{Act, RATE, Session, WINDOW, near_cut};
use watch_host::set::{Set, Times};
use watch_host::textures::{Assigned, Palette};
use watch_host::wire::{self, CUBE, FromWatch, Input, Phase, Pose, decode, watch};

fn ms(v: u64) -> Duration {
    Duration::from_millis(v)
}

fn palette() -> Palette {
    Palette::new([([255, 0, 0], 1), ([0, 0, 255], 1)])
}

/// `new` textures, `faces` records.
fn set(new: usize, faces: usize) -> Set {
    let material = Material { template: 0, tint: None };
    let record = Record { at: [16, 32, 48], direction: 5, holes: true, light: 2, width: 16, height: 240, material, blend: 0 };
    let textures = Assigned { slots: [(material, 9)].into(), new: (0..new).map(|i| (i as u8, [i as u8; 256])).collect(), short: 0 };
    Set { origin: [1, 2, 3], records: vec![record; faces], textures, cut: Cut::default(), seen: faces, times: Times::default() }
}

fn input(seq: u32, received: u32) -> Input {
    Input { seq, received, ..Input::default() }
}

/// A watch that gets everything, `lag` ticks late, and answers as the format asks.
struct Bench {
    session: Session,
    now: u64,
    /// Time, type and length of what was sent.
    sent: Vec<(u64, u8, usize)>,
    /// Count since `world`.
    got: u32,
    answers: bool,
    slots: Vec<u8>,
}

impl Bench {
    fn new() -> Self {
        let mut b = Self { session: Session::new(41), now: 0, sent: Vec::new(), got: 0, answers: true, slots: Vec::new() };
        b.session.receive(&watch::hello(), ms(0));
        b
    }
    fn send(&mut self) -> usize {
        let before = self.sent.len();
        let (now, sent, got, slots) = (self.now, &mut self.sent, &mut self.got, &mut self.slots);
        self.session.send(ms(now), |m| {
            assert_eq!((&m[..8], m.len() - 32), (&b"PAIF\x01\x07\x20\0"[..], u32::from_le_bytes(m[24..28].try_into().unwrap()) as usize));
            assert!(m.len() <= wire::MAX);
            *got = if m[32] == wire::WORLD { 0 } else { *got } + m.len() as u32;
            if m[32] == wire::TEXTURES {
                slots.extend(m[33..].chunks(wire::TEXTURE).map(|t| t[0]));
            }
            sent.push((now, m[32], m.len()));
            true
        });
        self.sent.len() - before
    }
    fn tick(&mut self) {
        if self.answers {
            self.session.receive(&watch::input(&input(1, self.got)), ms(self.now));
        }
        self.session.tick(ms(self.now));
        self.send();
        self.now += 50;
    }
    fn kinds(&self) -> Vec<u8> {
        self.sent.iter().map(|s| s.1).collect()
    }
}

#[test]
fn a_face_set_is_laid_out_as_agreed() {
    let set = set(0, 1);
    let m = wire::faces(7, set.origin, set.records.iter().map(|r| (*r, 9)));
    // type, id, origin x z y, count, then x y z, direction 5 + holes + light 2, 16 x 240, slot, offset
    let body = [3, 7, 0, 0, 0, 1, 0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 16, 0, 32, 0, 48, 0, 5 | 8 | 2 << 4, 16, 240, 9, 0, 0];
    assert_eq!(m[32..], body);
    assert_eq!(m[..32], [&b"PAIF\x01\x07\x20\0"[..], &[0; 16], &[31, 0, 0, 0], &[0; 4]].concat());
}

#[test]
fn a_pose_uses_the_wire_axes_and_angles() {
    let m = wire::pose(&Pose { tick: 1, seq: 2, eye: [-0.5, 64.25, 3.0], flying: false, sneaking: true, in_water: false, look: Some([0.0, 45.0]) });
    let body = [4, 1, 0, 0, 0, 2, 0, 0, 0, 255, 255, 255, 255, 0, 128, 3, 0, 0, 0, 0, 0, 64, 0, 0, 0, 0, 64, 2 | 8, 128, 22, 192, 244];
    assert_eq!(m[32..], body, "yaw 0 is 90 x 64 = 5760, pitch 45 down is -2880");
    assert_eq!(wire::look([180.0, 0.0]), [-90 * 64, 0]);
}

#[test]
fn the_world_holds_eight_palettes() {
    let m = wire::world(5, &palette());
    assert_eq!((m.len(), m[32], m[33]), (32 + 1 + 4 + 4096, 1, 5));
}

#[test]
fn only_whole_messages_of_the_watch_are_taken() {
    let i = Input { seq: 9, received: 77, walk: [1.0, -1.0], look: [-90.0, -30.0], jump: true, sneak: false, sprint: true };
    assert_eq!(decode(&watch::input(&i)), Some(FromWatch::Input(i)));
    assert_eq!(decode(&watch::hello()), Some(FromWatch::Hello));
    assert_eq!(decode(&watch::shown(1, 2, 3, 36)), Some(FromWatch::Shown { session: 1, set: 2, far: 3, frame_ms: 36 }));
    assert_eq!(decode(&watch::touch(1, Phase::HoldEnd, [10.0, 20.0])), Some(FromWatch::Touch { phase: Phase::HoldEnd, ray: [10.0, 20.0] }));
    for good in [watch::hello(), watch::input(&i), watch::shown(1, 2, 3, 36), watch::touch(1, Phase::Tap, [0.0; 2])] {
        for end in 0..good.len() {
            assert_eq!(decode(&good[..end]), None);
            // the length in the header made to fit
            let mut short = good[..end].to_vec();
            if end >= 32 {
                short[24..28].copy_from_slice(&(end as u32 - 32).to_le_bytes());
                assert_eq!(decode(&short), None, "{end} bytes of type {}", good[32]);
            }
        }
        let mut long = good.clone();
        long.push(0);
        assert_eq!(decode(&long), None);
        long[24] += 1;
        assert_eq!(decode(&long), None);
    }
    for by in [1, 255] {
        let mut other = watch::hello();
        other[24] = other[24].wrapping_add(by);
        assert_eq!(decode(&other), None, "a length that is not the message's");
    }
    // each wrong value alone: header, version, screen, walk -128, a fourth button, yaw past 180, phase 5, a type of ours
    let wrong = |m: Vec<u8>, at: usize, v: &[u8]| {
        let mut m = m;
        m[at..at + v.len()].copy_from_slice(v);
        assert_eq!(decode(&m), None, "{at} {v:?}");
    };
    for at in [0, 4, 5, 6, 7] {
        wrong(watch::hello(), at, &[99]);
    }
    wrong(watch::hello(), 33, &[2]);
    wrong(watch::hello(), 34, &[0]);
    wrong(watch::hello(), 35, &[0; 4]);
    wrong(watch::input(&i), 41, &[128]);
    wrong(watch::input(&i), 43, &11521i16.to_le_bytes());
    wrong(watch::input(&i), 45, &5761i16.to_le_bytes());
    wrong(watch::input(&i), 47, &[8]);
    wrong(watch::touch(1, Phase::Tap, [0.0; 2]), 37, &[5]);
    wrong(watch::hello(), 32, &[1]);
}

#[test]
fn a_hello_is_answered_with_world_textures_faces() {
    let mut b = Bench::new();
    assert_eq!(b.session.acts(), [Act::Start]);
    assert!(b.session.wants_set());
    // no pose before the world
    b.session.put_pose(Pose::default());
    assert_eq!(b.send(), 0);
    b.session.put_set(42, &palette(), &set(40, 1500));
    assert!(!b.session.wants_set());
    (0..12).for_each(|_| b.tick());
    assert_eq!(b.kinds(), [1, 4, 2, 2, 3]);
    assert!(!b.session.wants_set(), "one set in flight");
    b.session.receive(&watch::shown(41, 1, 0, 30), ms(b.now));
    assert!(!b.session.wants_set(), "shown of another session");
    b.session.receive(&watch::shown(42, 1, 0, 30), ms(b.now));
    assert!(b.session.wants_set());
    // a second hello begins again with a new id and the count at 0; a set made for the old one is not sent
    b.session.receive(&watch::hello(), ms(b.now));
    b.session.put_set(42, &palette(), &set(1, 1));
    assert!(b.session.wants_set());
    b.session.put_set(43, &palette(), &set(1, 1));
    b.sent.clear();
    (0..3).for_each(|_| b.tick());
    assert_eq!(b.kinds(), [1, 2, 3]);
}

#[test]
fn the_near_cut_of_the_sky_fits_inside_what_the_faces_cover() {
    // (radius - 0.9 - 4.4) / sqrt(3), by hand
    for (radius, n) in [(24.0, 10.797), (16.0, 6.178), (8.0, 1.559)] {
        assert!((near_cut(radius) - n).abs() < 0.002, "radius {radius}: {}", near_cut(radius));
    }
    assert_eq!(near_cut(5.0), 0.0, "never behind the eye");
}

#[test]
fn the_sky_is_cut_by_the_radius_of_the_set_handed_over_last() {
    let mut b = Bench::new();
    assert_eq!(b.session.near(), 0.0, "nothing covers a hole before the first set");
    b.session.put_set(42, &palette(), &set(0, 1));
    assert_eq!(b.session.near(), near_cut(24.0));
    let mut small = set(0, 1);
    small.cut.radius = 16.0;
    // one still waiting to leave: refused, and so is its radius
    b.session.put_set(42, &palette(), &small);
    assert_eq!(b.session.near(), near_cut(24.0));
    (0..6).for_each(|_| b.tick());
    b.session.put_set(41, &palette(), &small);
    assert_eq!(b.session.near(), near_cut(24.0), "a set of another session");
    b.session.put_set(42, &palette(), &small);
    assert_eq!(b.session.near(), near_cut(16.0));
    b.session.receive(&watch::hello(), ms(b.now));
    assert_eq!(b.session.near(), 0.0, "a new session has no set yet");
}

#[test]
fn many_new_textures_go_before_their_set_over_several_windows() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(186, 1500));
    while b.kinds().last() != Some(&wire::FACES) {
        b.tick();
        assert!(b.now < 1000, "{:?}", b.sent);
    }
    assert_eq!(b.slots, (0..186).collect::<Vec<u8>>());
    assert_eq!(b.kinds().iter().filter(|k| **k == wire::FACES).count(), 1);
    assert!(b.sent.iter().map(|s| s.2 as u32).sum::<u32>() > 2 * WINDOW);
}

#[test]
fn at_most_a_window_is_unacknowledged() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(186, 1500));
    b.answers = false;
    (0..80).for_each(|_| b.tick());
    let open = b.got;
    assert!(open <= WINDOW && open > WINDOW - 8192, "{open}");
    // a count above what was sent is an older session's: nothing more goes out
    b.session.receive(&watch::hello(), ms(b.now));
    b.session.put_set(43, &palette(), &set(186, 1500));
    (0..60).for_each(|_| {
        b.session.receive(&watch::input(&input(1, 1 << 20)), ms(b.now));
        b.tick();
    });
    assert!(b.got <= WINDOW, "{}", b.got);
    b.answers = true;
    b.tick();
    assert!(b.got > open);
}

#[test]
fn the_rate_holds_over_every_second() {
    let mut b = Bench::new();
    // a long quiet time saves up no burst
    b.now = 4000;
    let mut set_id = 0;
    for _ in 0..200 {
        if b.session.wants_set() {
            set_id += 1;
            b.session.put_set(42, &palette(), &set(100, 1500));
        }
        b.session.put_pose(Pose::default());
        b.tick();
        if b.sent.last().is_some_and(|s| s.1 == wire::FACES) {
            b.session.receive(&watch::shown(42, set_id, 0, 30), ms(b.now));
        }
    }
    let in_second = |from: u64| b.sent.iter().filter(|s| (from..from + 1000).contains(&s.0)).map(|s| s.2).sum::<usize>();
    let worst = (80..260).map(|t| in_second(t * 50)).max().unwrap();
    let mean = b.sent.iter().map(|s| s.2).sum::<usize>() as f64 / 10.0;
    // one message may start on the last byte of credit
    assert!(worst <= RATE as usize + 7_500 + 18_051, "{worst}");
    assert!(mean <= RATE + 2_000.0 && mean > RATE * 0.9, "{mean}");
}

#[test]
fn only_the_newest_pose_waits_and_a_look_set_is_not_lost_with_an_older_one() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(0, 1));
    b.tick();
    b.now += 1000;
    b.session.turn([10.0, 20.0]);
    for tick in 1..=3 {
        b.session.put_pose(Pose { tick, ..Pose::default() });
    }
    let mut poses = Vec::new();
    b.session.send(ms(b.now), |m| {
        poses.push(m.to_vec());
        true
    });
    assert_eq!(poses, [wire::pose(&Pose { tick: 3, seq: 1, look: Some([10.0, 20.0]), ..Pose::default() })]);
    // the watch's look counts again only once it repeats this one
    let look = |b: &mut Bench, look| {
        b.session.acts();
        b.session.receive(&watch::input(&Input { look, ..input(2, 0) }), ms(b.now));
        b.session.acts().into_iter().find_map(|a| if let Act::Control { look, .. } = a { Some(look) } else { None }).unwrap()
    };
    assert_eq!(look(&mut b, [0.0, 0.0]), None);
    assert_eq!(look(&mut b, [10.0, 20.0]), Some([10.0, 20.0]));
    assert_eq!(look(&mut b, [50.0, 0.0]), Some([50.0, 0.0]));
}

/// A message well over one tick's budget (7,500 bytes) leaves the credit negative: the pose of each following tick still goes, and is charged.
#[test]
fn a_pose_leaves_in_its_tick_however_far_the_credit_is_behind() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(0, 1));
    b.tick();
    b.session.receive(&watch::shown(42, 1, 0, 30), ms(b.now));
    b.tick();
    b.session.put_set(42, &palette(), &set(0, 1500));
    b.tick();
    assert_eq!(b.sent.last().map(|s| s.1), Some(wire::FACES), "one message of over 18,000 bytes");
    // the next set waits for the credit, the pose does not
    b.session.receive(&watch::shown(42, 2, 0, 30), ms(b.now));
    b.session.put_set(42, &palette(), &set(0, 1));
    for (tick, then) in [vec![wire::POSE], vec![wire::POSE, wire::FACES]].into_iter().enumerate() {
        let before = b.sent.len();
        b.session.put_pose(Pose { tick: tick as u32, ..Pose::default() });
        b.tick();
        assert_eq!(b.kinds()[before..], then, "tick {tick}");
    }
}

/// A watch whose count stands still: no set or texture passes the window, every pose does, and the rest follows once it counts.
#[test]
fn a_full_window_holds_no_pose() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(186, 1500));
    b.answers = false;
    (0..20).for_each(|_| b.tick());
    let (held, open) = (b.sent.len(), b.got);
    // more than the room a waiting piece of 8 KB leaves
    for tick in 0..150 {
        b.session.receive(&watch::input(&input(1, 0)), ms(b.now));
        b.session.put_pose(Pose { tick, ..Pose::default() });
        b.tick();
    }
    assert_eq!(b.kinds()[held..], [wire::POSE; 150]);
    assert!(b.got > WINDOW && b.got - open == 150 * 64, "counted like the rest");
    b.answers = true;
    b.tick();
    assert!(b.kinds()[held + 150..].iter().any(|k| *k != wire::POSE));
}

#[test]
fn a_refused_message_is_offered_again() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(0, 1));
    b.session.send(ms(0), |_| false);
    (0..3).for_each(|_| b.tick());
    assert_eq!(b.kinds(), [1, 3]);
}

#[test]
fn silence_releases_then_stops_and_late_input_is_a_hello() {
    let mut b = Bench::new();
    let at = |b: &mut Bench, t: u64| {
        b.session.tick(ms(t));
        b.session.acts()
    };
    b.session.receive(&watch::input(&input(1, 0)), ms(0));
    b.session.acts();
    assert_eq!(at(&mut b, 499), []);
    assert_eq!(at(&mut b, 500), [Act::Release]);
    assert_eq!(at(&mut b, 900), []);
    b.session.receive(&watch::touch(1, Phase::HoldStart, [0.0; 2]), ms(950));
    assert_eq!(b.session.acts(), [], "nothing would release it");
    assert_eq!(at(&mut b, 4999), []);
    assert!(b.session.id().is_some());
    assert_eq!(at(&mut b, 5000), [Act::Release]);
    assert_eq!(b.session.id(), None);
    b.session.put_set(42, &palette(), &set(0, 1));
    assert_eq!(b.send(), 0);
    b.session.receive(&watch::input(&input(2, 0)), ms(9000));
    assert_eq!((b.session.id(), b.session.acts().first()), (Some(43), Some(&Act::Start)));
    // after the watch's connection was gone only a hello starts
    b.session.disconnected();
    assert_eq!(b.session.acts(), [Act::Release]);
    b.session.receive(&watch::input(&input(3, 0)), ms(9100));
    assert_eq!(b.session.id(), None);
}

const HOME: [f64; 3] = [1.0, 64.0, 1.0];
/// Game yaw -90 = wire yaw 0: face 0 ahead.
const AHEAD: [f32; 2] = [-90.0, 0.0];

/// A capture: its bytes tell the capture and the face; face 0 is longer than two pieces.
fn capture(n: usize, face: u8) -> Vec<u8> {
    vec![(n as u8).wrapping_mul(7).wrapping_add(face); if face == 0 { 20_000 } else { 100 + usize::from(face) }]
}

/// The player and the watch behind a Bench: captures what is due at once, takes the faces that leave and answers.
struct Watch {
    cube: watch::Cube,
    set: u32,
    far: u32,
    eye: [f64; 3],
    look: [f32; 2],
    /// Faces captured, in order.
    captured: Vec<u8>,
    /// Faces that arrived whole, in order, with the time.
    taken: Vec<(u64, wire::Far)>,
    /// Arrivals (by index) the watch cannot take, and those it does not answer yet.
    lose: Vec<usize>,
    deaf: bool,
}

impl Watch {
    fn tick(&mut self, b: &mut Bench) {
        b.session.receive(&watch::input(&Input { look: self.look, ..input(1, b.got) }), ms(b.now));
        b.session.tick(ms(b.now));
        if let Some((face, from)) = b.session.face_due(self.eye, false, ms(b.now), |_, to| to) {
            b.session.put_face(42, from.unwrap_or(self.eye), face, capture(self.captured.len(), face), ms(b.now));
            self.captured.push(face);
        }
        let mut messages = Vec::new();
        let mut got = b.got;
        b.session.send(ms(b.now), |m| {
            got = if m[32] == wire::WORLD { 0 } else { got } + m.len() as u32;
            messages.push(m.to_vec());
            true
        });
        b.got = got;
        for m in messages {
            if m[32] == wire::FACES {
                self.set = u32::from_le_bytes(m[33..37].try_into().unwrap());
                b.session.receive(&watch::shown(42, self.set, self.far, 30), ms(b.now));
            }
            if m[32] == wire::FAR
                && let Some(head) = self.cube.take(&m).unwrap()
            {
                self.taken.push((b.now, head));
                if self.lose.contains(&(self.taken.len() - 1)) {
                    self.cube.refuse(head.round);
                }
            }
        }
        while !self.deaf
            && let Some(face) = self.cube.decode()
        {
            self.far = face.head.id;
            b.session.receive(&watch::shown(42, self.set, self.far, 30), ms(b.now));
        }
        b.now += 50;
    }
    fn run(&mut self, b: &mut Bench, ms: u64) {
        (0..ms / 50).for_each(|_| self.tick(b));
    }
    /// The eye point of each face on the watch, as x.
    fn xs(&self) -> [Option<f64>; CUBE] {
        std::array::from_fn(|f| self.cube.shown[f].as_ref().map(|s| s.0[0]))
    }
}

fn cubed() -> (Bench, Watch) {
    let mut b = Bench::new();
    // the rules as without a lead; the lead has its own tests
    b.session.lead = Some(0.0);
    assert_eq!(b.session.face_due(HOME, false, ms(0), |_, to| to), None, "the first set goes first");
    b.session.put_set(42, &palette(), &set(0, 1));
    (b, Watch { cube: watch::Cube::default(), set: 0, far: 0, eye: HOME, look: AHEAD, captured: Vec::new(), taken: Vec::new(), lose: Vec::new(), deaf: false })
}

#[test]
fn a_session_starts_with_all_six_one_by_one_in_the_order_of_the_look() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    // front, right, left, up, back, down
    assert_eq!(w.captured, [0, 1, 3, 4, 2, 5]);
    for (n, (_, head)) in w.taken.iter().enumerate() {
        // on the wire each is a round of one face
        assert_eq!((head.id, head.round, head.mask, head.eye), (n as u32 + 1, n as u8, 1 << head.face, HOME));
        assert_eq!(w.cube.shown[usize::from(head.face)].as_ref().unwrap().1, capture(n, head.face));
    }
    assert_eq!((w.cube.rounds, w.cube.dropped, w.xs()), (6, 0, [Some(1.0); CUBE]));
    // standing with all of the present eye sends nothing, whatever the look
    w.look = [90.0, -60.0];
    w.run(&mut b, 5000);
    assert_eq!(w.captured.len(), 6);
}

#[test]
fn the_order_follows_the_view() {
    use watch_host::session::order;
    // wire yaw 90 (game 0) in front
    assert_eq!(order([0.0, 0.0]), [1, 2, 0, 4, 3, 5]);
    assert_eq!(order([90.0, 30.0]), [2, 3, 1, 4, 0, 5]);
    assert_eq!(order([180.0, -60.0]), [4, 3, 0, 2, 1, 5]);
}

#[test]
fn the_faces_in_view_are_those_the_square_view_touches() {
    use watch_host::session::shares;
    let faces = |look| (0..6).filter(|&f| shares(look)[f] > 0).collect::<Vec<usize>>();
    assert_eq!(faces(AHEAD), [0]);
    assert_eq!(faces([-45.0, 0.0]), [0, 1]);
    // 20 degrees down (the game's pitch): the bottom face, and its corners reach the side faces
    assert_eq!(faces([-90.0, 20.0]), [0, 1, 3, 5]);
    assert_eq!(faces([0.0, -90.0]), [4]);
    assert_eq!(faces([135.0, 0.0]), [2, 3]);
}

#[test]
fn a_face_goes_again_a_quarter_block_off_without_an_interval() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    w.eye[0] = 1.2;
    w.run(&mut b, 500);
    assert_eq!(w.captured.len(), 6);
    w.eye[0] = 1.25;
    w.run(&mut b, 100);
    assert_eq!(w.captured[6..], [0], "the face in view alone, from 0.25");
    // walking on: nothing but the faces a second holds it
    let from = w.taken.len();
    for _ in 0..80 {
        w.eye[0] += 0.3;
        w.tick(&mut b);
    }
    assert!(w.captured[6..].iter().all(|&f| f == 0), "{:?}", w.captured);
    assert!((19..=21).contains(&(w.taken.len() - from)), "5 a second for 4 s: {}", w.taken.len() - from);
    assert!(w.taken[from..].windows(2).all(|t| t[1].1.eye[0] > t[0].1.eye[0]), "a fresh eye point each");
}

#[test]
fn the_face_with_the_most_distance_times_share_goes_first() {
    use watch_host::session::shares;
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    // between faces 0 and 1, more of 0; the order of the look starts with 0 too
    w.look = [-50.0, 0.0];
    let share = shares(w.look);
    assert!(share[0] > share[1] && share[1] > 0, "{share:?}");
    b.session.faces_a_second = 1;
    w.eye[0] = 2.0;
    w.run(&mut b, 50);
    assert_eq!(w.captured[6..], [0]);
    // face 0 now 0.3 off, face 1 1.3: 1 by need, against the order
    for n in 1..=24 {
        w.eye = [2.3, 64.0, if n % 2 == 0 { 1.0 } else { 1.06 }];
        w.tick(&mut b);
    }
    assert!(0.3 * f64::from(share[0]) < 1.3 * f64::from(share[1]));
    assert_eq!(w.captured[7..8], [1]);
}

#[test]
fn a_face_in_view_the_watch_has_not_goes_before_any_need() {
    let (mut b, mut w) = cubed();
    // walking from the start, between faces 1 and 0 (the order of the look: 1 first)
    w.look = [-45.0, 0.0];
    for _ in 0..6 {
        w.eye[0] += 3.0;
        w.tick(&mut b);
    }
    assert_eq!(w.captured[..2], [1, 0], "face 1 is 3 blocks off by then, face 0 not seen yet");
    for _ in 0..60 {
        w.eye[0] += 0.3;
        w.tick(&mut b);
    }
    assert!(w.captured.iter().all(|&f| f < 2), "{:?}", w.captured);
}

#[test]
fn a_face_only_a_turn_reaches_counts_little_not_nothing() {
    use watch_host::session::shares;
    assert_eq!(shares(AHEAD), [81, 0, 0, 0, 0, 0]);
    // 7 degrees off: the view itself stays on face 0, a turn of 8 more reaches face 3
    assert_eq!(shares([-97.0, 0.0]), [81, 0, 0, 1, 0, 0]);
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    w.look = [-97.0, 0.0];
    w.eye[0] = 5.0;
    w.run(&mut b, 300);
    assert_eq!(w.captured[6..], [0, 3]);
}

#[test]
fn standing_the_other_faces_follow_one_by_one() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    w.eye[0] = 5.0;
    w.run(&mut b, 500);
    assert_eq!(w.captured[6..], [0]);
    w.run(&mut b, 3000);
    assert_eq!(w.captured[7..], [1, 3, 4, 2, 5]);
    assert_eq!(w.xs(), [Some(5.0); CUBE]);
}

#[test]
fn old_faces_go_one_by_one_also_out_of_view_while_walking() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 17_000);
    assert_eq!(w.captured, [0, 1, 3, 4, 2, 5, 0, 1, 3, 4, 2, 5]);
    // walking: the face in view is always due; the others still get their turn once 15 s old
    let from = w.captured.len();
    for _ in 0..340 {
        w.eye[0] += 0.3;
        w.tick(&mut b);
    }
    let sent = &w.captured[from..];
    assert!((0..6).all(|f| sent.contains(&f)), "{sent:?}");
    assert!(sent.iter().filter(|&&f| f != 0).count() <= 10, "{sent:?}");
}

#[test]
fn after_a_jump_of_the_eye_the_faces_in_view_go_before_old_ones() {
    let (mut b, mut w) = cubed();
    // faces 0 and 1 in view
    w.look = [-45.0, 0.0];
    w.run(&mut b, 3000);
    // one a second, so that the others, 15 s old, are still queuing when the eye jumps
    b.session.faces_a_second = 1;
    w.run(&mut b, 12_200);
    let from = w.captured.len();
    w.eye[0] = 100.0;
    w.run(&mut b, 2000);
    let mut first = w.captured[from..from + 2].to_vec();
    first.sort_unstable();
    assert_eq!(first, [0, 1], "{:?}", &w.captured[from..]);
}

#[test]
fn at_most_three_faces_are_unnamed_and_a_lost_one_is_given_up_after_two_seconds() {
    let (mut b, mut w) = cubed();
    w.deaf = true;
    w.run(&mut b, 1500);
    assert_eq!(w.taken.len(), 3);
    w.deaf = false;
    w.run(&mut b, 1500);
    assert_eq!((w.cube.rounds, w.cube.dropped), (6, 0));
    // the last of the six after a move is refused: nothing follows to pass over it
    w.lose = vec![11];
    w.eye[0] = 5.0;
    w.run(&mut b, 1500);
    let (refused, head) = w.taken[11];
    w.run(&mut b, 3000);
    let (at, again) = w.taken[12];
    assert!((refused + 2000..refused + 2200).contains(&at) && (again.face, again.id) == (head.face, 13), "{:?}", w.taken);
    assert_eq!(w.xs(), [Some(5.0); CUBE]);
}

#[test]
fn a_face_lost_with_others_behind_it_is_passed_over() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    // the first after a move, refused; the `shown` of the faces behind it passes over it
    w.lose = vec![6];
    w.eye[0] = 5.0;
    w.run(&mut b, 2500);
    assert_eq!(w.xs(), [Some(1.0), Some(5.0), Some(5.0), Some(5.0), Some(5.0), Some(5.0)]);
    // the mod cannot know: movement or age repairs it
    w.run(&mut b, 16_000);
    assert_eq!(w.xs(), [Some(5.0); CUBE]);
}

#[test]
fn faces_a_second_are_limited() {
    let (mut b, mut w) = cubed();
    b.session.faces_a_second = 2;
    w.run(&mut b, 4000);
    // two a second: six need a third second
    let times: Vec<u64> = w.taken.iter().map(|t| t.0).collect();
    assert_eq!(times.len(), 6);
    assert!(times[5] - times[0] >= 1800, "{times:?}");
}

#[test]
fn a_shown_of_an_unsent_or_older_id_says_nothing() {
    let (mut b, mut w) = cubed();
    w.deaf = true;
    w.run(&mut b, 1500);
    b.session.receive(&watch::shown(42, 1, 9, 30), ms(b.now));
    w.run(&mut b, 100);
    assert_eq!(w.taken.len(), 3, "id 9 never left");
    assert!(w.cube.decode().is_some() && w.cube.decode().is_some());
    b.session.receive(&watch::shown(42, 1, 2, 30), ms(b.now));
    w.run(&mut b, 100);
    assert_eq!(w.taken.len(), 5);
    b.session.receive(&watch::shown(42, 1, 1, 30), ms(b.now));
    w.run(&mut b, 100);
    assert_eq!(w.taken.len(), 5);
}

#[test]
fn the_round_number_wraps() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    for n in 1..258u32 {
        w.eye[0] = f64::from(n) * 9.0;
        w.run(&mut b, 1000);
    }
    assert!(w.taken.len() > 256 && w.taken.iter().enumerate().all(|(n, t)| t.1.round == n as u8), "{:?}", w.taken.last());
    assert_eq!(w.cube.dropped, 0);
    w.run(&mut b, 3000);
    assert_eq!(w.xs(), [Some(2313.0); CUBE]);
}

#[test]
fn no_cube_in_a_quiet_or_ended_session_and_its_line_counts_them() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    b.session.tick(ms(b.now + 600));
    assert_eq!(b.session.face_due([50.0, 64.0, 1.0], false, ms(b.now + 20_000), |_, to| to), None);
    b.session.disconnected();
    assert_eq!(b.session.face_due([50.0, 64.0, 1.0], false, ms(b.now + 20_000), |_, to| to), None);
    let report = b.session.reports.pop().unwrap();
    assert!(report.starts_with("SESSION sets=1 faces=1/1/1 solid_sets=0 bytes world=4133 ") && report.contains("cube_faces=6 cube_shown=6 "), "{report}");
}

#[test]
fn a_face_above_the_watchs_limit_gets_a_lower_quality() {
    let mut seed = 1u32;
    let noise: Vec<u8> = (0..344 * 344 * 3).map(|_| { seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345); (seed >> 16) as u8 }).collect();
    let jpeg = watch_host::jpeg::encode(&noise, 344, 95);
    assert!(jpeg.len() <= wire::FACE_MAX && jpeg.starts_with(&[0xff, 0xd8]) && jpeg.ends_with(&[0xff, 0xd9]), "{}", jpeg.len());
    // baseline, no restart markers
    assert!(jpeg.windows(2).any(|w| w == [0xff, 0xc0]) && !jpeg.windows(2).any(|w| w == [0xff, 0xdd]));
}

/// A socket that notes what is asked of it.
#[derive(Default)]
struct Wire {
    opened: u64,
    said: Vec<String>,
    binary: usize,
    closed: Vec<u64>,
    events: Vec<(u64, Event)>,
}
impl Socket for Wire {
    fn open(&mut self, _: &Dial) -> Option<u64> {
        self.opened += 1;
        Some(self.opened)
    }
    fn text(&mut self, _: u64, text: &str) -> Sent {
        self.said.push(text.into());
        Sent::Yes
    }
    fn binary(&mut self, _: u64, _: &[u8]) -> Sent {
        self.binary += 1;
        Sent::Yes
    }
    fn close(&mut self, ticket: u64) {
        self.closed.push(ticket);
    }
    fn events(&mut self) -> Vec<(u64, Event)> {
        std::mem::take(&mut self.events)
    }
}

fn relay() -> (Relay, Wire) {
    (Relay::new(Access::parse("url = wss://example.invalid/game\nkey=a\"b\n").ok().unwrap()), Wire::default())
}
const DEVICE: &str = r#"{"type":"device","connected":true}"#;

impl Wire {
    fn tell(&mut self, events: impl IntoIterator<Item = Event>) {
        let ticket = self.opened;
        self.events.extend(events.into_iter().map(|e| (ticket, e)));
    }
}

#[test]
fn the_relay_signs_in_before_anything_else() {
    let (mut r, mut w) = relay();
    assert_eq!(r.step(&mut w, false, ms(0)), []);
    assert_eq!(w.opened, 0);
    r.step(&mut w, true, ms(0));
    w.tell([Event::Open, Event::Binary(vec![1])]);
    assert_eq!(r.step(&mut w, true, ms(50)), []);
    assert_eq!(w.said, [r#"{"type":"auth","key":"a\"b"}"#]);
    assert!(!r.send(&mut w, &[1]) && w.binary == 0);
    w.tell([Event::Text(r#"{"type":"hint","connected":true}"#.into()), Event::Text(r#"{ "type" : "device", "connected" : false }"#.into()), Event::Text(DEVICE.into()), Event::Binary(vec![2])]);
    assert_eq!(r.step(&mut w, true, ms(100)), [News::Watch(false), News::Watch(true), News::Message(vec![2])]);
    assert!(r.send(&mut w, &[1]));
    assert_eq!(r.step(&mut w, false, ms(150)), [News::Watch(false)]);
    assert_eq!(w.closed, [1]);
}

#[test]
fn a_lost_connection_is_tried_again_after_growing_pauses() {
    let (mut r, mut w) = relay();
    let (mut tries, mut now) = (Vec::new(), 0);
    while tries.len() < 9 {
        let before = w.opened;
        r.step(&mut w, true, ms(now));
        if w.opened > before {
            tries.push(now / 1000);
            w.tell([Event::Closed(None)]);
        }
        now += 50;
    }
    assert_eq!(tries.windows(2).map(|t| t[1] - t[0]).collect::<Vec<_>>(), [5, 10, 20, 40, 80, 160, 300, 300]);
    // short stays do not shorten the pause, a steady one does
    for (stay, pause) in [(ms(1000), 300), (STEADY, FIRST.as_secs())] {
        w.tell([Event::Open, Event::Text(DEVICE.into())]);
        w.events.retain(|e| e.1 != Event::Closed(None));
        r.step(&mut w, true, ms(now));
        now += stay.as_millis() as u64;
        w.tell([Event::Closed(Some(1006))]);
        assert_eq!(r.step(&mut w, true, ms(now)), [News::Watch(false)]);
        let (from, before) = (now, w.opened);
        while w.opened == before {
            now += 50;
            r.step(&mut w, true, ms(now));
        }
        assert_eq!((now - from) / 1000, pause);
    }
    // no answer to the sign-in
    w.tell([Event::Open]);
    r.step(&mut w, true, ms(now));
    r.step(&mut w, true, ms(now) + ANSWER);
    assert_eq!(w.closed, [w.opened]);
}

#[test]
fn replaced_and_refused_are_never_tried_again_by_themselves() {
    for (code, news) in [(4000, News::Replaced), (4003, News::Refused)] {
        let (mut r, mut w) = relay();
        r.step(&mut w, true, ms(0));
        w.tell([Event::Open, Event::Closed(Some(code))]);
        assert_eq!(r.step(&mut w, true, ms(50)), [news]);
        (0..100_000).for_each(|t| drop(r.step(&mut w, true, ms(t * 50))));
        assert_eq!(w.opened, 1);
        r.step(&mut w, false, ms(1));
        r.step(&mut w, true, ms(2));
        assert_eq!(w.opened, 2, "after the permission was turned off and on");
    }
}

#[test]
fn a_key_travels_only_encrypted() {
    assert!(Access::parse("url=ws://example.invalid\nkey=x").is_err());
    assert!(Access::parse("url=wss://example.invalid\nkey=").is_err());
}

#[test]
fn no_set_the_watch_would_drop_leaves_the_encoder() {
    let good = set(0, 1).records[0];
    let bad = [Record { width: 0, ..good }, Record { height: 0, ..good }, Record { width: 256, ..good }, Record { at: [32_760, 0, 0], ..good }, Record { at: [0, -40_000, 0], ..good }];
    let m = wire::faces(1, [0; 3], bad.into_iter().chain(vec![good; 1600]).map(|r| (r, 9)));
    let count = usize::from(u16::from_le_bytes([m[49], m[50]]));
    assert_eq!((count, m.len()), (1500, 51 + 1500 * 12));
    assert!(m[51..].chunks_exact(12).all(|r| r == &good.bytes(9)[..]));
}

#[test]
fn a_standing_players_set_counts_from_the_feet() {
    for feet in [-61.0_f64, 0.0, 64.0, 72.5] {
        let pose = watch_host::scene::Pose { eye: [-0.5, feet + f64::from(1.62_f32), 3.5], yaw: 0.0, pitch: 0.0 };
        assert_eq!(watch_host::faces::origin(&pose), [-1, feet.floor() as i32, 3]);
    }
}

/// Sends until the last of `kind` left, the watch counting nothing.
fn send_without_input(b: &mut Bench, ticks: u32) {
    b.answers = false;
    (0..ticks).for_each(|_| b.tick());
    b.answers = true;
}

#[test]
fn a_set_the_watch_counted_and_did_not_show_goes_again_as_a_new_one() {
    let mut b = Bench::new();
    b.session.put_set(42, &palette(), &set(1, 3));
    // stalled: no time runs while the watch has not counted the last byte
    send_without_input(&mut b, 80);
    assert_eq!(b.kinds(), [1, 2, 3]);
    let counted = b.now;
    while b.kinds().len() == 3 {
        b.tick();
        assert!(b.now < counted + 2500);
    }
    assert_eq!(b.kinds(), [1, 2, 3, 3]);
    assert!((counted + 2000..=counted + 2100).contains(&b.sent[3].0), "{:?}", b.sent);
    b.session.receive(&watch::shown(42, 1, 0, 30), ms(b.now));
    assert!(!b.session.wants_set(), "the old id is not the one in flight");
    b.session.receive(&watch::shown(42, 2, 0, 30), ms(b.now));
    assert!(b.session.wants_set());
    (0..60).for_each(|_| b.tick());
    assert_eq!(b.kinds().len(), 4, "a shown set is not sent again");
}

#[test]
fn a_press_released_within_one_tick_counts_for_exactly_that_tick() {
    let mut b = Bench::new();
    b.session.acts();
    let send = |b: &mut Bench, jump: bool, t: u64| b.session.receive(&watch::input(&Input { jump, ..input(1, 0) }), ms(t));
    let held = |b: &mut Bench| b.session.acts().into_iter().filter_map(|a| if let Act::Control { input, .. } = a { Some(input.jump) } else { None }).next_back();
    // press and release in one tick: one tick of jump, then off, without a further input
    send(&mut b, true, 0);
    send(&mut b, false, 10);
    assert_eq!(held(&mut b), Some(true));
    assert_eq!(held(&mut b), Some(false));
    assert_eq!(held(&mut b), None);
    // and when the next tick has an input of its own, that rules
    send(&mut b, true, 100);
    send(&mut b, false, 110);
    assert_eq!(held(&mut b), Some(true));
    send(&mut b, false, 150);
    assert_eq!((held(&mut b), held(&mut b)), (Some(false), None));
    // held over ticks: held, and no tick more after the release
    send(&mut b, true, 200);
    assert_eq!((held(&mut b), held(&mut b)), (Some(true), None));
    send(&mut b, true, 250);
    assert_eq!(held(&mut b), Some(true));
    send(&mut b, false, 300);
    assert_eq!((held(&mut b), held(&mut b)), (Some(false), None));
    // silence and a lost connection drop a latched press too
    send(&mut b, true, 400);
    send(&mut b, false, 410);
    b.session.tick(ms(1000));
    assert_eq!(b.session.acts().last(), Some(&Act::Release));
    assert_eq!(b.session.acts(), []);
    send(&mut b, true, 1100);
    send(&mut b, false, 1110);
    b.session.disconnected();
    assert_eq!(b.session.acts().last(), Some(&Act::Release));
    assert_eq!(b.session.acts(), []);
}


/// The face in view on the watch against the player, after `ticks` of walking east at 4 blocks a second.
fn stroll(b: &mut Bench, w: &mut Watch, ticks: usize) -> f64 {
    for _ in 0..ticks {
        w.eye[0] += 0.2;
        w.tick(b);
    }
    w.xs()[0].unwrap() - w.eye[0]
}

#[test]
fn walking_the_faces_are_taken_ahead_and_after_a_stop_from_the_true_eye() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    let behind = stroll(&mut b, &mut w, 60);
    assert!(behind < 0.0, "without a lead the picture is behind: {behind}");
    let (mut b, mut w) = cubed();
    b.session.lead = Some(0.5);
    w.run(&mut b, 3000);
    assert_eq!(w.xs(), [Some(1.0); CUBE], "standing: no lead");
    // 0.5 s at 4 blocks a second is 2 blocks, less what was walked since the face was taken
    let ahead = stroll(&mut b, &mut w, 60);
    assert!((0.5..2.0).contains(&ahead) && (ahead - behind - 2.0).abs() < 0.01, "{ahead} {behind}");
    // the stop: every face from the true eye, those in view at once
    w.run(&mut b, 500);
    assert!((w.xs()[0].unwrap() - w.eye[0]).abs() < 0.01, "{:?} {}", w.xs(), w.eye[0]);
    w.run(&mut b, 3000);
    assert!(w.xs().iter().all(|x| (x.unwrap() - w.eye[0]).abs() < 0.01), "{:?} {}", w.xs(), w.eye[0]);
    let sent = w.captured.len();
    w.run(&mut b, 5000);
    assert_eq!(w.captured.len(), sent, "standing with all of the true eye sends nothing");
}

#[test]
fn no_lead_riding_across_a_teleport_a_view_set_by_the_game_or_with_zero() {
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    let mut x = 1.0;
    // six ticks of walking; whether a face due in each would be taken ahead
    let walk = |b: &mut Bench, x: &mut f64, riding| -> Vec<bool> {
        (0..6)
            .map(|_| {
                (*x, b.now) = (*x + 0.2, b.now + 50);
                b.session.face_due([*x, 64.0, 1.0], riding, ms(b.now), |_, to| to).is_some_and(|(_, from)| from.is_some())
            })
            .collect()
    };
    b.session.lead = Some(0.5);
    b.session.turn([-90.0, 0.0]);
    assert_eq!(walk(&mut b, &mut x, false), [false, false, false, false, true, true], "a view set by the game");
    assert_eq!(walk(&mut b, &mut x, true), [false; 6], "riding");
    b.session.turn([-90.0, 0.0]);
    assert_eq!(walk(&mut b, &mut x, false)[..4], [false; 4], "and again while walking");
    x += 30.0;
    assert_eq!(walk(&mut b, &mut x, false)[..3], [false; 3], "a teleport");
    b.session.lead = Some(0.0);
    assert_eq!(walk(&mut b, &mut x, false), [false; 6], "off");
    // one step of a block while standing is no walk
    let (mut b, mut w) = cubed();
    w.run(&mut b, 3000);
    b.session.lead = Some(0.5);
    for x in [1.0, 1.0, 1.0, 1.0, 1.0, 2.0, 2.0] {
        b.now += 50;
        assert!(b.session.face_due([x, 64.0, 1.0], false, ms(b.now), |_, to| to).is_none_or(|(_, from)| from.is_none()), "{x}");
    }
}

#[test]
fn automatic_the_lead_follows_the_delay_of_answered_faces_standing_ones_too_and_a_new_session_starts_anew() {
    let (mut b, mut w) = cubed();
    b.session.lead = None;
    assert_eq!(b.session.lead_now(), (None, 0.5), "before enough answers");
    // standing: the six of the start are answered in the tick they leave
    w.run(&mut b, 3000);
    let (delay, lead) = b.session.lead_now();
    assert!(delay.is_some_and(|d| d < ms(200)) && lead == 0.2, "{delay:?} {lead}");
    b.session.receive(&watch::hello(), ms(b.now));
    assert_eq!(b.session.lead_now(), (None, 0.5), "a new session");
}
