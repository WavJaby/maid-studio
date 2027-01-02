//! The watch link in the game: permission, access file, the sign on the screen, and the session's needs met from the world, the camera and the input.
use crate::aim::{self, Aim};
use crate::input::{self, Move};
use crate::lead;
use crate::local::LocalSocket;
use crate::route::{Access, Dial, Event, News, Relay, Route, Sent, Socket};
use crate::session::{Act, FACES_A_SECOND, Session};
use crate::set::Set;
use crate::textures::Palette;
use crate::wire::{Look, Phase, Pose};
use mod_api::{ClientHost, CrosshairTarget, WebSocketError, WebSocketEvent, WebSocketMessage, WebSocketTicket};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime};

pub const MOD: &str = "wristcraft";
/// Settings: the permission, and the faces above which far leaves turn solid.
pub const REMOTE: &str = "remote";
pub const SOLID: &str = "solid_leaves";
/// The faces a set has at most, and the quality of the cube's JPEG files.
pub const FACES: &str = "faces";
pub const QUALITY: &str = "jpeg_quality";
pub const QUALITY_DEFAULT: u8 = 85;
/// Faces of the cube a second at most.
pub const CUBE_RATE: &str = "cube_faces_per_second";
/// The sky picture's eye ahead of a walking player: by the delay measured, or else this many seconds.
pub const LEAD_AUTO: &str = "picture_lead_auto";
pub const LEAD: &str = "picture_lead_seconds";
pub const KEY: &str = "end_remote";

/// `config/wristcraft/`: `link.txt` with address and key, `refused` = the stamp of the access file whose key was refused.
static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static EVENTS: Mutex<Vec<(u64, Event)>> = Mutex::new(Vec::new());
static LINK: Mutex<Option<Link>> = Mutex::new(None);
static RUNNING: AtomicBool = AtomicBool::new(false);
static LEAVES: AtomicUsize = AtomicUsize::new(crate::faces::LIMIT);
static ALL: AtomicUsize = AtomicUsize::new(crate::faces::LIMIT);
static JPEG: AtomicUsize = AtomicUsize::new(QUALITY_DEFAULT as usize);

/// Changes with the file. Not made of its content: the key stays in one place.
type Stamp = String;

struct Link {
    begin: Instant,
    session: Session,
    route: Option<(Stamp, Relay)>,
    /// The socket to a relay on this PC; the game's own serves every other.
    local: LocalSocket,
    /// The access file another game or a wrong key stopped: no new try with it until the permission was off.
    stopped: Option<Stamp>,
    /// The world was left since the last tick: the game dropped the socket with it, without a word.
    left: bool,
    looked: Option<Instant>,
    /// The look as this mod or the game last left it.
    look: Option<Look>,
    /// A hold began on a creature: nothing until the next touch.
    idle_hold: bool,
    tick: u32,
    status: &'static str,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

fn with<R>(f: impl FnOnce(&mut Link) -> R) -> R {
    let mut slot = lock(&LINK);
    f(slot.get_or_insert_with(|| Link {
        begin: Instant::now(),
        session: Session::new(SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(1, |d| d.as_secs() as u32)),
        route: None,
        local: LocalSocket::default(),
        stopped: None,
        left: false,
        looked: None,
        look: None,
        idle_hold: false,
        tick: 0,
        status: "",
    }))
}

pub fn folder(game: PathBuf) {
    let _ = FOLDER.set(game.join("config").join(MOD));
}

struct GameSocket<'a>(&'a mut dyn ClientHost);

impl GameSocket<'_> {
    fn say(&mut self, ticket: u64, message: WebSocketMessage) -> Sent {
        match self.0.websocket_send(WebSocketTicket(ticket), &message) {
            Ok(()) => Sent::Yes,
            Err(WebSocketError::Busy) => Sent::Busy,
            Err(_) => {
                lock(&EVENTS).push((ticket, Event::Closed(Some(1006))));
                Sent::Gone
            }
        }
    }
}
impl Socket for GameSocket<'_> {
    fn open(&mut self, to: &Dial) -> Option<u64> {
        let Dial::Game(url) = to else { return None };
        self.0.websocket_open(url, 0).map(|t| t.0).ok()
    }
    fn text(&mut self, ticket: u64, text: &str) -> Sent {
        self.say(ticket, WebSocketMessage::Text(text.into()))
    }
    fn binary(&mut self, ticket: u64, data: &[u8]) -> Sent {
        self.say(ticket, WebSocketMessage::Binary(data.into()))
    }
    fn close(&mut self, ticket: u64) {
        let _ = self.0.websocket_close(WebSocketTicket(ticket));
    }
    fn events(&mut self) -> Vec<(u64, Event)> {
        std::mem::take(&mut *lock(&EVENTS))
    }
}

pub fn event(ticket: u64, event: &WebSocketEvent) {
    let event = match event {
        WebSocketEvent::Open => Event::Open,
        WebSocketEvent::Text { text } => Event::Text(text.clone()),
        WebSocketEvent::Binary { data } => Event::Binary(data.clone()),
        WebSocketEvent::Closed { code, .. } => Event::Closed(Some(*code)),
        WebSocketEvent::Failed => Event::Closed(None),
        _ => return,
    };
    lock(&EVENTS).push((ticket, event));
}

/// The route's socket: ours to this PC (`own`), else the game's; or the gate's stand-in.
fn on_socket<R>(host: &mut dyn ClientHost, own: bool, local: &mut LocalSocket, f: impl FnOnce(&mut dyn Socket) -> R) -> R {
    #[cfg(watch_probe)]
    if let Some(other) = lock(&crate::standin::STANDIN).as_mut() {
        return f(other);
    }
    if own { f(local) } else { f(&mut GameSocket(host)) }
}

pub fn running() -> bool {
    RUNNING.load(Relaxed)
}
/// The world dropped: another dimension or other textures. The watch gets a new `world`.
pub fn restart() {
    with(|l| l.session.restart(l.begin.elapsed()));
}
pub fn left() {
    with(|l| l.left = true);
}
/// The session waiting for a face set.
pub fn wants_set() -> Option<u32> {
    if !running() { None } else { with(|l| l.session.id().filter(|_| l.session.wants_set())) }
}
pub fn session() -> Option<u32> {
    if !running() { None } else { with(|l| l.session.id()) }
}
pub fn put_set(session: u32, palette: &Palette, set: &Set) {
    with(|l| l.session.put_set(session, palette, set));
}
pub fn put_face(session: u32, eye: [f64; 3], at: Duration, face: u8, jpeg: Vec<u8>) {
    with(|l| l.session.put_face(session, eye, face, jpeg, at));
}
#[cfg(watch_probe)]
pub fn break_rule(rule: &str) {
    let rule = ["order", "refresh", "standing", "cap", "giveup", "step", "need"].into_iter().find(|r| *r == rule).unwrap_or("");
    with(|l| l.session.broken = rule);
}
/// Faces above which far leaves turn solid, and the faces of a set at most.
pub fn limit() -> crate::faces::Limit {
    crate::faces::Limit { solid: LEAVES.load(Relaxed), all: ALL.load(Relaxed).min(crate::faces::LIMIT) }
}
pub fn quality() -> u8 {
    JPEG.load(Relaxed) as u8
}

/// The access file as it is now, if there is one.
fn stamp() -> Option<Stamp> {
    let meta = std::fs::metadata(FOLDER.get()?.join("link.txt")).ok()?;
    let at = meta.modified().ok()?.duration_since(SystemTime::UNIX_EPOCH).ok()?;
    Some(format!("{} {}", at.as_nanos(), meta.len()))
}
fn refused() -> Option<Stamp> {
    std::fs::read_to_string(FOLDER.get()?.join("refused")).ok()
}

/// Before the game's own tick: what the watch said, done at once.
pub fn before(host: &mut dyn ClientHost) {
    let ended = std::iter::repeat_with(|| host.consume_click(MOD, KEY)).take(8).filter(|c| *c).count() > 0;
    let mut on = host.setting_bool(REMOTE).unwrap_or(false);
    if on && ended && running() {
        host.set_setting(MOD, REMOTE, "false");
        on = false;
    }
    for (id, to) in [(SOLID, &LEAVES), (FACES, &ALL), (QUALITY, &JPEG)] {
        if let Some(value) = host.setting_f64(id) {
            to.store(value as usize, Relaxed);
        }
    }
    let rate = host.setting_f64(CUBE_RATE).map_or(FACES_A_SECOND, |v| v.clamp(1.0, 10.0) as u8);
    let fixed = host.setting_f64(LEAD).map_or(lead::LEAD, |v| v.clamp(0.0, 1.0));
    let ahead = (!host.setting_bool(LEAD_AUTO).unwrap_or(true)).then_some(fixed);
    let playing = host.local_player().is_some();
    with(|l| {
        (l.session.faces_a_second, l.session.lead) = (rate, ahead);
        let now = l.begin.elapsed();
        let left = std::mem::take(&mut l.left);
        l.access(host, on, now);
        let news = match &mut l.route {
            Some((_, route)) => on_socket(host, route.local(), &mut l.local, |socket| route.step(socket, on && playing && !left, now)),
            None => Vec::new(),
        };
        for news in news {
            match news {
                News::Watch(true) => l.status = "waiting for the watch",
                News::Watch(false) => {
                    l.status = "watch not connected";
                    l.session.disconnected();
                }
                News::Message(m) => l.session.receive(&m, now),
                News::Replaced => {
                    l.status = "stopped: another game took the watch";
                    l.stopped = l.route.take().map(|(stamp, _)| stamp);
                }
                News::Refused => {
                    l.status = "stopped: the key was refused";
                    l.stopped = l.route.take().map(|(stamp, _)| stamp);
                    if let (Some(stamp), Some(folder)) = (&l.stopped, FOLDER.get())
                        && let Err(e) = std::fs::write(folder.join("refused"), stamp)
                    {
                        say!("cannot remember the refused key: {e}");
                    }
                }
            }
        }
        if !on || !playing || left {
            l.session.disconnected();
        }
        l.session.tick(now);
        for act in l.session.acts() {
            l.act(host, act);
        }
        for line in l.session.reports.drain(..) {
            say!("{line}");
        }
        RUNNING.store(l.session.id().is_some(), Relaxed);
        // a screen takes the keys: nothing may still be held when it closes
        if l.session.id().is_some() && host.current_screen().is_some() {
            input::release(host);
            l.idle_hold = true;
        }
    });
}

impl Link {
    /// Keeps the route in step with the permission and the access file, looked at once a second.
    fn access(&mut self, host: &mut dyn ClientHost, on: bool, now: Duration) {
        if !on {
            // forgets a refusal: turning it on again is the player's word to try once more
            if self.looked.take().is_some()
                && let Some(folder) = FOLDER.get()
            {
                let _ = std::fs::remove_file(folder.join("refused"));
            }
            (self.stopped, self.status) = (None, "");
            return;
        }
        if self.looked.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.looked = Some(Instant::now());
        let file = stamp();
        // a changed file waits for the running connection to end by itself
        if self.route.as_ref().is_some_and(|(of, _)| Some(of) == file.as_ref()) || self.session.id().is_some() {
            return;
        }
        // signed in without a `hello` yet, or still joining: the old connection does not outlive its file
        if let Some((_, mut route)) = self.route.take() {
            on_socket(host, route.local(), &mut self.local, |socket| route.step(socket, false, now));
        }
        let Some(file) = file else {
            self.status = "no config/wristcraft/link.txt";
            return;
        };
        if self.stopped.as_ref() == Some(&file) {
            return;
        }
        if refused().as_ref() == Some(&file) {
            self.status = "stopped: the key was refused";
            return;
        }
        let text = FOLDER.get().and_then(|f| std::fs::read_to_string(f.join("link.txt")).ok()).unwrap_or_default();
        match Access::parse(&text) {
            Ok(access) => {
                self.status = "connecting";
                self.route = Some((file, Relay::new(access)));
            }
            Err(why) => self.status = why,
        }
    }

    fn act(&mut self, host: &mut dyn ClientHost, act: Act) {
        if act == Act::Release {
            #[cfg(watch_probe)]
            if crate::probe::keeps() {
                return;
            }
            input::release(host);
            return;
        }
        if act == Act::Start {
            // the game paused itself while nobody was at the PC
            if paused(host) && !host.window_focused() {
                host.close_screen();
            }
            self.look = host.local_rotation();
            self.session.turn(self.look.unwrap_or_default());
            return;
        }
        if host.current_screen().is_some() {
            return;
        }
        match act {
            Act::Control { input: i, look } => {
                input::steer(Some(Move { walk: i.walk, jump: i.jump, sneak: i.sneak, sprint: i.sprint }));
                if let Some([yaw, pitch]) = look {
                    if let Err(e) = host.set_local_rotation(yaw, pitch) {
                        say!("look: {e:?}");
                    }
                    self.look = host.local_rotation();
                }
            }
            Act::Touch { phase, ray } => {
                let aim = Aim::Look(ray);
                match phase {
                    Phase::Tap => input::tap(host, aim),
                    Phase::HoldStart => {
                        // breaking needs a touch that began on a block: a missed hit never digs
                        self.idle_hold = matches!(aim::pick(host, aim), Some(CrosshairTarget::Entity { .. }));
                        input::buttons(host, !self.idle_hold, false, Some(aim));
                    }
                    Phase::HoldMove if !self.idle_hold => input::buttons(host, true, false, Some(aim)),
                    Phase::HoldEnd => input::buttons(host, false, false, None),
                    #[cfg(watch_probe)]
                    Phase::Interact if crate::probe::list_off() => input::tap(host, aim),
                    // using a creature opens screens the watch cannot close yet
                    Phase::HoldMove | Phase::Interact => {}
                }
            }
            Act::Start | Act::Release => {}
        }
    }
}

/// After the game's tick: where the player is now, and whatever is due on the wire.
pub fn after(host: &mut dyn ClientHost) {
    if !running() {
        return;
    }
    let Some(entity) = host.local_player().map(|p| p.entity()) else { return };
    let (Some(eye), Some(look)) = (entity.eye_position(host), host.local_rotation()) else { return };
    let riding = entity.is_passenger(host).unwrap_or(false);
    // taken before the link's lock: the world's is never taken under it
    let blocks = crate::world::blocks();
    let cube = with(|l| {
        let now = l.begin.elapsed();
        l.tick += 1;
        // a teleport, a mount, a respawn, the mouse at the PC: the watch follows
        if l.look.is_some_and(|was| (was[0] - look[0]).abs() > 0.01 || (was[1] - look[1]).abs() > 0.01) {
            l.session.turn(look);
        }
        l.look = Some(look);
        l.session.put_pose(Pose {
            tick: l.tick,
            seq: 0,
            eye,
            flying: host.local_is_flying(),
            sneaking: entity.is_crouching(host).unwrap_or(false),
            in_water: entity.is_in_water(host).unwrap_or(false),
            look: None,
        });
        if let Some((_, route)) = &mut l.route {
            let session = &mut l.session;
            on_socket(host, route.local(), &mut l.local, |socket| session.send(now, |message| route.send(socket, message)));
        }
        let stop = |from, to| blocks.as_ref().map_or(from, |(region, shapes)| lead::stop(region, shapes, from, to));
        l.session.face_due(eye, riding, now, stop).and_then(|(face, from)| Some((l.session.id()?, face, from, l.session.near(), now)))
    });
    if let Some((session, face, from, near, at)) = cube {
        crate::camera::capture_face(session, face, from, near, at);
    }
}

fn paused(host: &dyn ClientHost) -> bool {
    host.current_screen().is_some_and(|s| s.id == "paused")
}

/// Single player pauses by opening the pause menu when its window is not in front; not while the watch plays.
pub fn keeps_playing(host: &dyn ClientHost, opening: &str) -> bool {
    running() && opening == "paused" && !host.window_focused()
}

/// The line on the screen: who is in control and how to end it, or why there is no connection.
pub fn sign(host: &dyn ClientHost) -> Option<String> {
    if running() {
        let key = host.mod_key(MOD, KEY).map(|(key, _)| key.rsplit('.').next().unwrap_or_default().to_uppercase()).unwrap_or_default();
        return Some(format!("The watch is in control - {key} ends it"));
    }
    let status = with(|l| l.status);
    (!status.is_empty()).then(|| format!("Watch: {status}"))
}
