//! Input of the local player, and the watchdog: no message for `TIMEOUT` releases everything.
//! The stand-in source sends one message each client tick while driven.
use mod_api::ClientHost;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Below the 300 ms promised by one frame and more: checked every frame and tick.
const TIMEOUT: Duration = Duration::from_millis(250);
const KEYS: [&str; 4] = ["key.forward", "key.jump", "key.attack", "key.use"];

#[derive(Clone, Copy, Default, PartialEq)]
pub struct Message {
    pub held: [bool; 4],
    /// Analog walk, `[forward, sideways]` in -1..1.
    pub walk: Option<[f32; 2]>,
    /// The point of the picture attack and use act on; `None` is the crosshair.
    pub aim: Option<[f32; 2]>,
}

#[derive(Default)]
struct Input {
    source: Option<Message>,
    last: Option<Instant>,
    held: [bool; 4],
    keep: bool,
    walk: Option<[f32; 2]>,
    aim: Option<[f32; 2]>,
    /// The aim outlives its keys until the game took their clicks.
    aim_until: Option<Instant>,
}

static INPUT: Mutex<Input> = Mutex::new(Input { source: None, last: None, held: [false; 4], keep: false, walk: None, aim: None, aim_until: None });

fn input() -> std::sync::MutexGuard<'static, Input> {
    INPUT.lock().unwrap_or_else(|e| e.into_inner())
}

/// The stand-in source: `None` is silence.
pub fn drive(source: Option<Message>) {
    input().source = source;
}

/// Off switches the watchdog off, to show that the gate's check can fail.
pub fn release(on: bool) {
    input().keep = !on;
    say!("release {}", if on { "on" } else { "off" });
}

/// The look turned by degrees, at once.
pub fn turn(host: &mut dyn ClientHost, [yaw, pitch]: [f32; 2]) {
    let turned = host.local_rotation().map(|[y, p]| host.set_local_rotation(y + yaw, p + pitch));
    if !matches!(turned, Some(Ok(()))) {
        say!("turn: {turned:?}");
    }
}

pub fn walk() -> Option<[f32; 2]> {
    input().walk
}

pub fn aim() -> Option<[f32; 2]> {
    let i = input();
    i.aim.filter(|_| i.aim_until.is_none_or(|t| Instant::now() < t))
}

fn apply(host: &mut dyn ClientHost, i: &mut Input, message: Message) {
    i.walk = message.walk;
    // the point first: the pick before the click must already see it
    match message.aim {
        Some(point) => (i.aim, i.aim_until) = (Some(point), None),
        None => i.aim_until = i.aim_until.or(Some(Instant::now() + Duration::from_millis(100))),
    }
    let held = &mut i.held;
    for (i, key) in KEYS.iter().enumerate() {
        if held[i] == message.held[i] {
            continue;
        }
        held[i] = message.held[i];
        let mut result = host.set_mapping_down(key, held[i]);
        // a press is held and clicked, as the physical key does both
        if result.is_ok() && held[i] {
            result = host.click_mapping(key);
        }
        if let Err(e) = result {
            say!("{key}: {e:?}");
        }
    }
}

pub fn tick(host: &mut dyn ClientHost) {
    let mut i = input();
    if let Some(message) = i.source {
        i.last = Some(Instant::now());
        apply(host, &mut i, message);
    }
}

pub fn watchdog(host: &mut dyn ClientHost) {
    let mut i = input();
    let Some(last) = i.last else { return };
    let quiet = last.elapsed();
    if quiet < TIMEOUT || i.keep {
        return;
    }
    i.last = None;
    let held = i.held;
    apply(host, &mut i, Message::default());
    say!("released after_ms={:.1} keys={}", quiet.as_secs_f64() * 1000.0, held.iter().filter(|&&h| h).count());
}
