//! Reading the blocks around the player, and whether the change hooks suffice to keep a copy current.
use mod_api::{BlockState, ClientHost, LevelRef};
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;
use std::time::Instant;

const RADIUS: i32 = 24;
/// The radii read times are taken for.
const TIMED: [i32; 2] = [16, 24];

#[derive(Default)]
struct Cache {
    center: [i32; 3],
    states: HashMap<[i32; 3], Option<BlockState>>,
    heard: HashSet<[i32; 3]>,
    changes: u32,
    predicted: u32,
    client_load: u32,
    client_unload: u32,
    server_load: u32,
    reloaded: HashSet<[i32; 2]>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

fn with(f: impl FnOnce(&mut Cache)) {
    if let Some(c) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(c);
    }
}

pub fn changed(pos: [i32; 3], predicted: bool) {
    with(|c| {
        c.heard.insert(pos);
        c.changes += 1;
        c.predicted += u32::from(predicted);
    });
}

pub fn client_load(chunk: [i32; 2]) {
    with(|c| {
        c.client_load += 1;
        c.reloaded.insert(chunk);
    });
}

pub fn client_unload() {
    with(|c| c.client_unload += 1);
}

pub fn server_load() {
    with(|c| c.server_load += 1);
}

fn around(center: [i32; 3], radius: i32, sphere: bool) -> impl Iterator<Item = [i32; 3]> {
    let r = -radius..=radius;
    r.clone().flat_map(move |x| {
        let r = r.clone();
        r.clone().flat_map(move |y| r.clone().map(move |z| [x, y, z]))
    })
    .filter(move |[x, y, z]| !sphere || x * x + y * y + z * z <= radius * radius)
    .map(move |[x, y, z]| [center[0] + x, center[1] + y, center[2] + z])
}

fn here(host: &dyn ClientHost) -> Option<(LevelRef, [i32; 3])> {
    let player = host.local_player()?.entity();
    let at = player.position(host)?;
    Some((host.level(host.dimension())?, at.map(|v| v.floor() as i32)))
}

/// Times a full read within each radius of `TIMED`, as a sphere and as the cube around it, seven times each.
pub fn time(host: &dyn ClientHost, label: &str) {
    let Some((level, center)) = here(host) else { return say!("blocks: no player") };
    for (radius, sphere) in TIMED.into_iter().flat_map(|r| [(r, true), (r, false)]) {
        let positions: Vec<_> = around(center, radius, sphere).collect();
        let mut ms = Vec::new();
        let (mut held, mut kinds) = (0, HashSet::new());
        for _ in 0..7 {
            held = 0;
            let mut read = Vec::with_capacity(positions.len());
            let start = Instant::now();
            for &p in &positions {
                read.push(level.block_state(host, p));
            }
            ms.push(start.elapsed().as_secs_f64() * 1000.0);
            for state in read.into_iter().flatten() {
                held += 1;
                kinds.insert(state);
            }
        }
        ms.sort_by(f64::total_cmp);
        say!(
            "BLOCKS {label} radius={radius} shape={} positions={} read={held} states={} ms_min={:.3} ms_median={:.3} ms_max={:.3}",
            if sphere { "sphere" } else { "cube" },
            positions.len(),
            kinds.len(),
            ms[0],
            ms[3],
            ms[6]
        );
    }
}

pub fn keep(host: &dyn ClientHost) {
    let Some((level, center)) = here(host) else { return say!("cache: no player") };
    let states = around(center, RADIUS, true).map(|p| (p, level.block_state(host, p))).collect();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cache { center, states, ..Cache::default() });
    say!("CACHE kept");
}

/// Reads the kept region again: every difference the change hook did not name is a miss.
pub fn check(host: &dyn ClientHost, label: &str) {
    let Some((level, _)) = here(host) else { return say!("cache: no player") };
    let Some(c) = CACHE.lock().unwrap_or_else(|e| e.into_inner()).take() else { return say!("cache: none kept") };
    let (mut differ, mut silent, mut missed) = (0, 0, 0);
    for p in around(c.center, RADIUS, true) {
        if c.states.get(&p).copied().flatten() != level.block_state(host, p) {
            differ += 1;
            missed += u32::from(!c.heard.contains(&p) && !c.reloaded.contains(&[p[0] >> 4, p[2] >> 4]));
            silent += u32::from(!c.heard.contains(&p));
        }
    }
    say!(
        "CACHE {label} differ={differ} not_in_block_hook={silent} missed_by_all={missed} changed_calls={} predicted={} client_chunk_load={} client_chunk_unload={} server_chunk_load={}",
        c.changes,
        c.predicted,
        c.client_load,
        c.client_unload,
        c.server_load
    );
}
