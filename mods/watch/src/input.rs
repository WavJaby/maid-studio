//! What the watch may do with the local player, and nothing else: walk, jump, sneak, sprint, look, use once, attack once, hold attack.
//! Movement is answered to the game each tick, so it ends with the source; the two buttons are held keys and let go explicitly.
use crate::aim::{self, Aim};
use mod_api::{ClientHost, CrosshairTarget};
use std::sync::Mutex;
use std::time::{Duration, Instant};

const ATTACK: &str = "key.attack";
const USE: &str = "key.use";
/// The game takes a click a tick or two after it was made; the aim outlives it.
const CLICK: Duration = Duration::from_millis(150);

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Move {
    /// Forward and left, -1 to 1.
    pub walk: [f32; 2],
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

struct Input {
    movement: Option<Move>,
    /// Where attack and use act, and until when; None = as long as it is held.
    aim: Option<(Aim, Option<Instant>)>,
    attack: bool,
    using: bool,
}

static INPUT: Mutex<Input> = Mutex::new(Input { movement: None, aim: None, attack: false, using: false });

fn input() -> std::sync::MutexGuard<'static, Input> {
    INPUT.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn movement() -> Option<Move> {
    input().movement
}
pub fn aim() -> Option<Aim> {
    input().aim.filter(|(_, until)| until.is_none_or(|t| Instant::now() < t)).map(|(aim, _)| aim)
}

/// The mapping down or up. With the player's toggle option on, letting go does nothing and one more press does.
fn hold(host: &mut dyn ClientHost, key: &str, down: bool) {
    let is = |host: &dyn ClientHost| host.mapping(key).ok().flatten().is_some_and(|m| m.down);
    if is(host) != down {
        let mut result = host.set_mapping_down(key, down);
        if !down && is(host) {
            result = host.set_mapping_down(key, true);
        }
        if let Err(e) = result {
            say!("{key}: {e:?}");
        }
    }
}
fn click(host: &mut dyn ClientHost, key: &str) {
    if let Err(e) = host.click_mapping(key) {
        say!("{key}: {e:?}");
    }
}

pub fn steer(movement: Option<Move>) {
    input().movement = movement;
}

/// The two buttons, held at `aim` until told otherwise; a press also clicks, as the physical key does.
pub fn buttons(host: &mut dyn ClientHost, attack: bool, using: bool, aim: Option<Aim>) {
    let before = {
        let mut i = input();
        // the point first: the pick before the click must already see it
        if let Some(aim) = aim {
            i.aim = Some((aim, None));
        } else if let Some((_, until @ None)) = &mut i.aim {
            *until = Some(Instant::now() + CLICK);
        }
        (std::mem::replace(&mut i.attack, attack), std::mem::replace(&mut i.using, using))
    };
    for (key, was, is) in [(ATTACK, before.0, attack), (USE, before.1, using)] {
        if was != is {
            hold(host, key, is);
            if is {
                click(host, key);
            }
        }
    }
}

/// One attack on a creature, else one use, of a block in reach or of the item in hand.
pub fn tap(host: &mut dyn ClientHost, aim: Aim) {
    let creature = matches!(aim::pick(host, aim), Some(CrosshairTarget::Entity { .. }));
    input().aim = Some((aim, Some(Instant::now() + CLICK)));
    click(host, if creature { ATTACK } else { USE });
}

pub fn release(host: &mut dyn ClientHost) {
    steer(None);
    buttons(host, false, false, None);
    input().aim = None;
}

/// How much is held just now: movement and buttons.
#[cfg(feature = "probe")]
pub fn held() -> usize {
    let i = input();
    let m = i.movement.unwrap_or_default();
    [m.walk != [0.0; 2], m.jump, m.sneak, m.sprint, i.attack, i.using].into_iter().filter(|h| *h).count()
}
