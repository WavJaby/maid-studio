//! The gates' hands inside the game (cfg `watch_probe`, never in a build for play): lines appended to `<game>/watch-probe.txt`, answers as `say!`.
use crate::aim::{self, Aim};
use crate::input::{self, Move};
use crate::{blocks, camera, link, standin, stats, world};
use mod_api::{BlockBreakingState, ClientHost, ClientOption, ClientOptionValue, CrosshairTarget};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Below the 300 ms promised in W1 by one frame and more: checked every frame and tick.
const TIMEOUT: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Default)]
struct Message {
    movement: Option<Move>,
    attack: bool,
    using: bool,
    aim: Option<Aim>,
}

struct Probe {
    read: usize,
    picked: String,
    breaking: String,
    /// Sent once a tick while driven; None is silence.
    source: Option<Message>,
    last: Option<Instant>,
    keep: bool,
}

pub static CONTROL: OnceLock<PathBuf> = OnceLock::new();
/// The gate breaks the list of actions once, to see its check fail.
static LIST_OFF: AtomicBool = AtomicBool::new(false);
static PROBE: Mutex<Probe> = Mutex::new(Probe { read: 0, picked: String::new(), breaking: String::new(), source: None, last: None, keep: false });

fn probe() -> std::sync::MutexGuard<'static, Probe> {
    PROBE.lock().unwrap_or_else(|e| e.into_inner())
}

/// `release off`: nothing lets go by itself.
pub fn keeps() -> bool {
    probe().keep
}
/// `list off`: `interact` acts, which the list does not allow yet.
pub fn list_off() -> bool {
    LIST_OFF.load(Relaxed)
}

fn changed(last: &mut String, what: &str, now: String) {
    if *last != now {
        say!("{what} {now}");
        *last = now;
    }
}

fn apply(host: &mut dyn ClientHost, m: Message) {
    input::steer(m.movement);
    input::buttons(host, m.attack, m.using, m.aim);
}

pub fn tick(host: &mut dyn ClientHost) {
    commands(host);
    let source = probe().source;
    if let Some(m) = source {
        probe().last = Some(Instant::now());
        apply(host, m);
    }
    watchdog(host);
    let state = match host.local_player().and_then(|p| p.block_breaking(host)) {
        Some(BlockBreakingState::Breaking { position, progress, .. }) => format!("{} {} {} progress={progress:.1}", position.x, position.y, position.z),
        _ => "idle".into(),
    };
    changed(&mut probe().breaking, "breaking", state);
}

pub fn watchdog(host: &mut dyn ClientHost) {
    let (quiet, held) = {
        let mut p = probe();
        let Some(quiet) = p.last.map(|l| l.elapsed()).filter(|q| *q >= TIMEOUT && !p.keep) else { return };
        p.last = None;
        (quiet, input::held())
    };
    apply(host, Message::default());
    say!("released after_ms={:.1} keys={held}", quiet.as_secs_f64() * 1000.0);
}

pub fn picked(target: Option<&CrosshairTarget>) {
    changed(&mut probe().picked, "aim", aim::name(target));
}

/// The new whole lines of the control file.
fn commands(host: &mut dyn ClientHost) {
    let Some(text) = CONTROL.get().and_then(|p| std::fs::read_to_string(p).ok()) else { return };
    let done = probe().read.min(text.len());
    let Some(end) = text[done..].rfind('\n') else { return };
    probe().read = done + end + 1;
    for line in text[done..done + end].lines() {
        command(host, line.trim_end());
    }
}

fn pair(text: &str) -> Option<[f32; 2]> {
    let (a, b) = text.split_once(',')?;
    Some([a.parse().ok()?, b.parse().ok()?])
}

/// `[forward] [jump] [attack] [use] [walk=FORWARD,SIDEWAYS] [aim=U,V]`
fn driven(words: &str) -> Message {
    let (mut m, mut movement) = (Message::default(), Move::default());
    for word in words.split_whitespace() {
        match word {
            "forward" => movement.walk = [1.0, 0.0],
            "jump" => movement.jump = true,
            "attack" => m.attack = true,
            "use" => m.using = true,
            _ if word.starts_with("walk=") => movement.walk = pair(&word[5..]).unwrap_or_default(),
            _ => m.aim = word.strip_prefix("aim=").and_then(pair).map(Aim::Point),
        }
    }
    m.movement = (movement != Move::default()).then_some(movement);
    m
}

fn command(host: &mut dyn ClientHost, line: &str) {
    say!("command {line}");
    let (name, rest) = line.split_once(' ').unwrap_or((line, ""));
    match name {
        "view" => camera::switch(rest != "off"),
        "save" => camera::save_next(rest.into()),
        "recapture" => camera::recapture(rest),
        // the rule of the cube switched off, to show that the gate's check can fail; `break none` for none
        "break" => link::break_rule(rest),
        // off switches the watchdog off, to show that the gate's check can fail
        "release" => probe().keep = rest != "on",
        "list" => LIST_OFF.store(rest != "on", Relaxed),
        // YAW,PITCH in degrees from where the view is
        "turn" => {
            let to = pair(rest).zip(host.local_rotation());
            let turned = to.map(|([yaw, pitch], [y, p])| host.set_local_rotation(y + yaw, p + pitch));
            if !matches!(turned, Some(Ok(()))) {
                say!("turn: {turned:?}");
            }
        }
        // the game's own option
        "autojump" => {
            let set = host.set_client_option(ClientOption::AutoJump, ClientOptionValue::Bool(rest == "on"));
            say!("AUTOJUMP {rest} {set:?}");
        }
        "cap" => {
            let set = rest.parse().map(|fps| host.set_client_option(ClientOption::MaxFps, ClientOptionValue::Int(fps)));
            say!("cap {set:?}");
        }
        "blocks" => blocks::time(host, rest),
        "keep" => blocks::keep(host),
        "check" => blocks::check(host, rest),
        "dump" => world::dump(host, rest),
        "box" => world::dump_box(host, rest),
        "live" => world::live(rest != "off"),
        "measure" => {
            let (label, seconds) = rest.split_once(' ').unwrap_or((rest, "8"));
            stats::start(label, seconds.parse().unwrap_or(8.0));
        }
        "drive" => probe().source = (rest != "stop").then(|| driven(rest)),
        // as the player on the mod's page
        "remote" => {
            host.set_setting(link::MOD, link::REMOTE, if rest == "on" { "true" } else { "false" });
            say!("REMOTE {:?}", host.setting_bool(link::REMOTE));
        }
        // `auto`, or the seconds
        "lead" => {
            let auto = rest == "auto";
            host.set_setting(link::MOD, link::LEAD_AUTO, if auto { "true" } else { "false" });
            if !auto {
                host.set_setting(link::MOD, link::LEAD, rest);
            }
            say!("SETLEAD auto={:?} seconds={:?}", host.setting_bool(link::LEAD_AUTO), host.setting_f64(link::LEAD));
        }
        // PATH [CLOSE CODE]: before the permission is on
        "standin" => {
            let (path, code) = rest.split_once(' ').unwrap_or((rest, ""));
            let new = standin::Standin::new(path, code.parse().ok(), "gate", Some(input::held));
            say!("STANDIN ready {}", new.is_ok());
            *standin::STANDIN.lock().unwrap_or_else(|e| e.into_inner()) = new.ok();
        }
        "watch" => match standin::STANDIN.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            Some(s) => s.command(rest),
            None => say!("no stand-in"),
        },
        "pause" => say!("PAUSE opened={} focused={} screen={:?}", host.open_pause_screen(), host.window_focused(), host.current_screen().map(|s| s.id)),
        "state" => say!("STATE {rest} running={} held={} sign={:?} screen={:?}", link::running(), input::held(), link::sign(host), host.current_screen().map(|s| s.id)),
        _ => say!("unknown command {name}"),
    }
}
