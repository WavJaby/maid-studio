//! The mod side of the face sets: keeps the cells around the player current, answers what a set asks, runs the thread that makes them.
use crate::faces::{self, Leaves, Limit, REACH};
use crate::link;
#[cfg(watch_probe)]
use crate::scene::Scene;
use crate::scene::{Pose, Quad, Region, Sprite, State, UNKNOWN, WATER_TINT};
use crate::set::{self, Found, Paints, Set, View};
use crate::shapes::Shapes;
use crate::textures::{Palette, Slots};
use mod_api::{BlockState, ClientHost, Identifier, LevelRef, LightLayer, PackType, SpriteRef};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

/// Sets a second at most (wire format S6).
const PER_SECOND: f64 = 4.0;

type Quads = Vec<(Quad, SpriteRef)>;
static WANTS: AtomicBool = AtomicBool::new(false);
static QUADS: Mutex<Vec<Quads>> = Mutex::new(Vec::new());

/// Called by the shapes mixin inside `block_sprites`.
pub fn wants_quads() -> bool {
    WANTS.load(Relaxed)
}
pub fn quads(quads: Vec<(Quad, SpriteRef)>) {
    QUADS.lock().unwrap_or_else(|e| e.into_inner()).push(quads);
}

enum Work {
    Find(View),
    /// For a session (0: none), cut at these limits.
    Finish(Box<View>, Found, Paints, u32, Limit),
}
enum Answer {
    Found(Box<View>, Found),
    Done(Set, u32, Arc<Palette>),
}

struct World {
    level: LevelRef,
    /// `block_sprites_version` the sprites and shapes are of.
    version: u64,
    center: [i32; 3],
    region: Arc<Region>,
    ids: HashMap<BlockState, u16>,
    blocks: Vec<BlockState>,
    states: Vec<State>,
    shapes: Arc<Shapes>,
    sprites: Arc<Vec<Sprite>>,
    layers: HashMap<(u32, u32), u32>,
    fluids: [u32; 2],
    water: Option<BlockState>,
    changed: HashSet<[i32; 3]>,
    columns: HashSet<[i32; 2]>,
    /// Running sets: the thread's ends, whether it is at work, when the last set began and from where.
    thread: Option<(Sender<Work>, Receiver<Answer>)>,
    busy: bool,
    began: Option<Instant>,
    from: Pose,
    dirty: bool,
    /// The session the set under way is for.
    session: u32,
    count: Count,
}

/// What a run of sets cost, since `live on`.
#[derive(Default)]
struct Count {
    since: Option<Instant>,
    sets: Vec<Set>,
    whole: Vec<f64>,
    /// Milliseconds on the game's thread per tick or frame that read something, and cells read.
    reads: Vec<f64>,
    answers: Vec<f64>,
    cells: usize,
}

static WORLD: Mutex<Option<World>> = Mutex::new(None);
static LIVE: AtomicBool = AtomicBool::new(false);

fn world() -> MutexGuard<'static, Option<World>> {
    WORLD.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn changed(pos: [i32; 3]) {
    if let Some(w) = world().as_mut() {
        w.changed.insert(pos);
    }
}
pub fn loaded(chunk: [i32; 2]) {
    if let Some(w) = world().as_mut() {
        w.columns.insert(chunk);
    }
}

/// The blocks around the player as last read, and their shapes.
pub fn blocks() -> Option<(Arc<Region>, Arc<Shapes>)> {
    world().as_ref().map(|w| (Arc::clone(&w.region), Arc::clone(&w.shapes)))
}

fn pose(host: &dyn ClientHost) -> Option<Pose> {
    let eye = host.local_player()?.entity().eye_position(host)?;
    let [yaw, pitch] = host.local_rotation()?;
    Some(Pose { eye, yaw, pitch })
}

fn ms(since: Instant) -> f64 {
    since.elapsed().as_secs_f64() * 1000.0
}

impl World {
    fn new(host: &dyn ClientHost, center: [i32; 3]) -> Option<Self> {
        let start = Instant::now();
        let mut w = Self {
            level: host.level(host.dimension())?,
            version: host.block_sprites_version(),
            center,
            region: Arc::new(Region::around(center, REACH)),
            ids: HashMap::new(),
            blocks: Vec::new(),
            states: Vec::new(),
            shapes: Arc::default(),
            sprites: Arc::default(),
            layers: HashMap::new(),
            fluids: [0; 2],
            water: host.block_state_id("minecraft:water"),
            changed: HashSet::new(),
            columns: HashSet::new(),
            thread: None,
            busy: false,
            began: None,
            from: Pose::default(),
            dirty: true,
            session: 0,
            count: Count::default(),
        };
        // every block texture in one call: each call uncompresses the game's whole store
        let names: Vec<String> = host.list_resources(PackType::ClientResources, "textures/block", ".png").iter().map(texture).collect();
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        let refs: Vec<SpriteRef> = host.texture_sprites(&names).into_iter().flatten().collect();
        w.sprites(host, &refs);
        for (slot, name) in w.fluids.iter_mut().zip(["block/water_still", "block/lava_still"]) {
            let sprite = host.texture_sprites(&[name]).pop().flatten()?;
            *slot = *w.layers.get(&(sprite.array, sprite.layer))?;
        }
        w.shapes = Arc::new(Shapes::new(w.fluids));
        say!("WORLD sprites={} setup_ms={:.1}", w.sprites.len(), ms(start));
        let start = Instant::now();
        w.fill(host, |_| UNKNOWN);
        say!("WORLD cells={} states={} fill_ms={:.1}", w.region.cells.len(), w.states.len(), ms(start));
        Some(w)
    }

    fn sprites(&mut self, host: &dyn ClientHost, refs: &[SpriteRef]) {
        let mut new: Vec<SpriteRef> = refs.iter().copied().filter(|r| !self.layers.contains_key(&(r.array, r.layer))).collect();
        new.sort_unstable_by_key(|r| (r.array, r.layer));
        new.dedup();
        if new.is_empty() {
            return;
        }
        let pixels = host.sprite_pixels(&new).unwrap_or_else(|e| {
            say!("sprite pixels: {e}");
            Vec::new()
        });
        let sprites = Arc::make_mut(&mut self.sprites);
        for (i, r) in new.iter().enumerate() {
            let rgba = pixels.get(i).cloned().flatten().unwrap_or_default();
            self.layers.insert((r.array, r.layer), sprites.len() as u32);
            sprites.push(Sprite { edge: (rgba.len() / 4).isqrt() as u32, rgba });
        }
    }

    /// The cell's state, a new number for one not met before; its shape follows in `learn`.
    fn read(&mut self, host: &dyn ClientHost, p: [i32; 3]) -> u16 {
        let Some(state) = self.level.block_state(host, p) else { return UNKNOWN };
        *self.ids.entry(state).or_insert_with(|| {
            self.blocks.push(state);
            (self.blocks.len() - 1) as u16
        })
    }

    /// Shapes of the states met since the last call.
    fn learn(&mut self, host: &dyn ClientHost) {
        let new = self.blocks[self.states.len()..].to_vec();
        if new.is_empty() {
            return;
        }
        QUADS.lock().unwrap_or_else(|e| e.into_inner()).clear();
        WANTS.store(true, Relaxed);
        let _ = host.block_sprites(&new);
        WANTS.store(false, Relaxed);
        let mut found = std::mem::take(&mut *QUADS.lock().unwrap_or_else(|e| e.into_inner()));
        if found.len() != new.len() {
            say!("shapes: {} answers for {} states", found.len(), new.len());
        }
        found.resize_with(new.len(), Vec::new);
        let refs: Vec<SpriteRef> = found.iter().flatten().map(|(_, r)| *r).collect();
        self.sprites(host, &refs);
        for (state, quads) in new.into_iter().zip(found) {
            let name = host.block_state_string(state).unwrap_or_default();
            // a fluid's own model is empty; its faces are made from its height
            let quads = quads.into_iter().map(|(q, r)| Quad { sprite: self.layers.get(&(r.array, r.layer)).copied().unwrap_or(0), ..q }).collect();
            let state = State { name, quads };
            Arc::make_mut(&mut self.shapes).add(&state, &self.sprites);
            self.states.push(state);
        }
    }

    /// Reads each cell of the region that `known` does not have.
    fn fill(&mut self, host: &dyn ClientHost, known: impl Fn([i32; 3]) -> u16) {
        let mut region = Region::around(self.center, REACH);
        let mut read = 0;
        for i in 0..region.cells.len() {
            let p = region.position(i);
            region.cells[i] = match known(p) {
                UNKNOWN => {
                    read += 1;
                    self.read(host, p)
                }
                state => state,
            };
        }
        self.count.cells += read;
        self.region = Arc::new(region);
        self.learn(host);
    }

    /// Follows the player and what the hooks named. Only new and changed cells are read.
    fn follow(&mut self, host: &dyn ClientHost, center: [i32; 3]) {
        let start = Instant::now();
        let (changed, columns) = (std::mem::take(&mut self.changed), std::mem::take(&mut self.columns));
        let touched: Vec<[i32; 3]> = changed.into_iter().filter(|p| self.region.index(*p).is_some()).collect();
        if center == self.center && touched.is_empty() && columns.is_empty() {
            return;
        }
        if !touched.is_empty() || !columns.is_empty() {
            let mut region = (*self.region).clone();
            for i in touched.iter().filter_map(|p| self.region.index(*p)) {
                region.cells[i] = UNKNOWN;
            }
            for i in 0..region.cells.len() * usize::from(!columns.is_empty()) {
                let p = region.position(i);
                if columns.contains(&[p[0] >> 4, p[2] >> 4]) {
                    region.cells[i] = UNKNOWN;
                }
            }
            self.region = Arc::new(region);
            self.dirty = true;
        }
        self.center = center;
        let old = Arc::clone(&self.region);
        self.fill(host, |p| old.get(p));
        if LIVE.load(Relaxed) {
            self.count.reads.push(ms(start));
        }
    }

    fn view(&self, host: &dyn ClientHost, pose: Pose) -> View {
        View {
            region: Arc::clone(&self.region),
            shapes: Arc::clone(&self.shapes),
            sprites: Arc::clone(&self.sprites),
            pose,
            dark: self.level.get_sky_darken(host).unwrap_or(0).clamp(0, 15) as u8,
        }
    }

    fn light(&self, host: &dyn ClientHost, p: [i32; 3]) -> u8 {
        let one = |layer| self.level.brightness(host, layer, p).unwrap_or(0).clamp(0, 15) as u8;
        one(LightLayer::Sky) << 4 | one(LightLayer::Block)
    }

    fn tint(&self, host: &dyn ClientHost, region: &Region, cell: u32, index: i32) -> u32 {
        let state = if index == WATER_TINT { self.water } else { self.blocks.get(region.cells[cell as usize] as usize).copied() };
        state.and_then(|s| host.block_tint_color(s, index.max(0), region.position(cell as usize))).unwrap_or(0xff_ffff)
    }

    fn paints(&self, host: &dyn ClientHost, region: &Region, found: &Found) -> Paints {
        let (lit, tinted) = found.wants();
        Paints {
            light: lit.into_iter().map(|c| (c, self.light(host, region.position(c as usize)))).collect(),
            tints: tinted.into_iter().map(|(c, i)| ((c, i), self.tint(host, region, c, i))).collect(),
        }
    }

    #[cfg(watch_probe)]
    fn scene(&self, host: &dyn ClientHost, pose: Pose, region: Region) -> Scene {
        let mut tints = HashMap::new();
        for (cell, &state) in region.cells.iter().enumerate() {
            let Some(model) = self.shapes.models.get(state as usize) else { continue };
            for index in model.faces.iter().filter_map(|f| f.tint).chain(model.fluid.map(|_| WATER_TINT)) {
                tints.entry((cell as u32, index)).or_insert_with(|| self.tint(host, &region, cell as u32, index));
            }
        }
        Scene {
            pose,
            dark: self.view(host, pose).dark,
            light: (0..region.cells.len()).map(|i| self.light(host, region.position(i))).collect(),
            region,
            states: self.states.clone(),
            sprites: (*self.sprites).clone(),
            fluids: self.fluids,
            tints,
        }
    }
}

/// `minecraft:textures/block/stone.png` as the sprite's name `minecraft:block/stone`.
fn texture(id: &Identifier) -> String {
    let id = id.to_string();
    id.trim_end_matches(".png").replacen("textures/", "", 1)
}

/// The world of the player's place, made anew after a change of dimension or resource packs.
fn current<'a>(host: &dyn ClientHost, slot: &'a mut Option<World>, center: [i32; 3]) -> Option<&'a mut World> {
    let level = host.level(host.dimension())?;
    if slot.as_ref().is_none_or(|w| w.level != level || w.version != host.block_sprites_version()) {
        // the watch holds textures and faces of the old one
        if slot.is_some() {
            crate::link::restart();
        }
        *slot = World::new(host, center);
    }
    slot.as_mut()
}

#[cfg(watch_probe)]
/// Writes the place around the player as a scene for the host tests.
pub fn dump(host: &dyn ClientHost, path: &str) {
    let Some(pose) = pose(host) else { return say!("dump: no player") };
    let center = pose.eye.map(|v| v.floor() as i32);
    let mut slot = world();
    let Some(w) = current(host, &mut slot, center) else { return say!("dump: no world") };
    w.follow(host, center);
    let scene = w.scene(host, pose, (*w.region).clone());
    write(path, &scene);
}

#[cfg(watch_probe)]
fn write(path: &str, scene: &Scene) {
    let written = std::fs::File::create(path).and_then(|f| scene.write(&mut std::io::BufWriter::new(f)));
    say!("DUMP {path} {written:?} states={} sprites={} tints={}", scene.states.len(), scene.sprites.len(), scene.tints.len());
}

/// `PATH X0 Y0 Z0 X1 Y1 Z1`: the blocks of a box (both corners in) as a scene, so that places and walks are swept offline from one dump.
#[cfg(watch_probe)]
pub fn dump_box(host: &dyn ClientHost, args: &str) {
    let mut words = args.split(' ');
    let path = words.next().unwrap_or_default();
    let at: Vec<i32> = words.filter_map(|w| w.parse().ok()).collect();
    let (Some(pose), &[x0, y0, z0, x1, y1, z1]) = (pose(host), at.as_slice()) else { return say!("box: PATH X0 Y0 Z0 X1 Y1 Z1") };
    let center = pose.eye.map(|v| v.floor() as i32);
    let mut slot = world();
    let Some(w) = current(host, &mut slot, center) else { return say!("box: no world") };
    let mut region = Region { min: [x0, y0, z0], size: [x1 - x0 + 1, y1 - y0 + 1, z1 - z0 + 1], cells: Vec::new() };
    let start = Instant::now();
    region.cells = (0..(region.size[0] * region.size[1] * region.size[2]) as usize).map(|i| w.read(host, region.position(i))).collect();
    let read = ms(start);
    w.learn(host);
    say!("BOX unknown={} cells={} read_ms={read:.1}", region.cells.iter().filter(|&&c| c == UNKNOWN).count(), region.cells.len());
    write(path, &w.scene(host, pose, region));
}

#[cfg(watch_probe)]
pub fn live(on: bool) {
    LIVE.store(on, Relaxed);
    let mut slot = world();
    let Some(w) = slot.as_mut() else { return };
    // a set still on its way counts from now
    w.began = w.began.and(Some(Instant::now()));
    let count = std::mem::replace(&mut w.count, Count { since: on.then(Instant::now), ..Count::default() });
    if !on {
        count.say();
    }
}

#[cfg(watch_probe)]
impl Count {
    fn say(mut self) {
        fn spread(v: &mut [f64]) -> String {
            v.sort_by(f64::total_cmp);
            let at = |q: f64| v.get(((v.len().max(1) - 1) as f64 * q) as usize).copied().unwrap_or(f64::NAN);
            format!("{:.2}/{:.2}/{:.2}", at(0.5), at(0.95), at(1.0))
        }
        let seconds = self.since.map_or(0.0, |s| s.elapsed().as_secs_f64());
        let of = |f: fn(&Set) -> f64| spread(&mut self.sets.iter().map(f).collect::<Vec<_>>());
        let parts = [of(|s| s.times.find), of(|s| s.times.again), of(|s| s.times.merge), of(|s| s.times.textures), of(|s| s.times.total())];
        let counts = [of(|s| s.seen as f64), of(|s| s.records.len() as f64), of(|s| s.holed() as f64), of(|s| s.textures.slots.len() as f64), of(|s| s.textures.new.len() as f64), of(|s| s.cut.records as f64), of(|s| s.cut.plants as f64)];
        say!(
            "LIVE seconds={seconds:.1} sets={} whole_ms={} find_ms={} again_ms={} merge_ms={} textures_ms={} thread_ms={} seen={} records={} holed={} slots={} new_textures={} cut_records={} short={} solid_sets={} leaf_radius={} plants_cut={} radius={} read_ms={} reads={} cells_read={} answer_ms={}",
            self.sets.len(),
            spread(&mut self.whole),
            parts[0],
            parts[1],
            parts[2],
            parts[3],
            parts[4],
            counts[0],
            counts[1],
            counts[2],
            counts[3],
            counts[4],
            counts[5],
            self.sets.iter().map(|s| s.textures.short).sum::<usize>(),
            self.sets.iter().filter(|s| s.cut.leaves < faces::RADIUS).count(),
            self.sets.iter().map(|s| s.cut.leaves).fold(faces::RADIUS, f32::min),
            counts[6],
            self.sets.iter().map(|s| s.cut.radius).fold(faces::RADIUS, f32::min),
            spread(&mut self.reads),
            self.reads.len(),
            self.cells,
            spread(&mut self.answers),
        );
    }
}

/// A few of a border's many shades stand for all.
fn some(tints: impl Iterator<Item = u32>) -> Vec<u32> {
    let mut all: Vec<u32> = tints.collect();
    all.sort_unstable();
    all.dedup();
    let every = all.len().div_ceil(8).max(1);
    all.into_iter().step_by(every).collect()
}

fn work(work: &Receiver<Work>, answers: &Sender<Answer>) {
    let mut slots = Slots::default();
    // the place's, whoever watches
    let mut leaves = Leaves::default();
    // the session's, from the first set's surroundings; a new world starts a new thread
    let mut palette: Option<Arc<Palette>> = None;
    let mut last = 0;
    while let Ok(job) = work.recv() {
        let answer = match job {
            Work::Find(view) => {
                let found = set::find(&view, &leaves);
                Answer::Found(Box::new(view), found)
            }
            Work::Finish(view, found, paints, session, limit) => {
                // a new session's watch holds no texture
                if session != last {
                    (slots, last) = (Slots::default(), session);
                }
                let palette = palette.get_or_insert_with(|| Arc::new(set::palette(&view.shapes, &view.sprites, &some(paints.tints.values().copied()))));
                let set = set::finish(&view, found, &paints, palette, &mut slots, limit, &mut leaves);
                Answer::Done(set, session, Arc::clone(palette))
            }
        };
        if answers.send(answer).is_err() {
            return;
        }
    }
}

/// The world was left: its thread ends with it.
pub fn leave() {
    *world() = None;
}

/// Once a frame while a session runs or `live on`: answers the thread and starts the next set when the player moved, turned or a block changed.
pub fn frame(host: &dyn ClientHost) {
    let session = link::session();
    if !LIVE.load(Relaxed) && session.is_none() {
        return;
    }
    let Some(pose) = pose(host) else { return };
    let center = pose.eye.map(|v| v.floor() as i32);
    let mut slot = world();
    let Some(w) = current(host, &mut slot, center) else { return };
    w.count.since.get_or_insert_with(Instant::now);
    w.follow(host, center);
    let answer = w.thread.get_or_insert_with(|| {
        let ((jobs, inbox), (outbox, answers)) = (channel(), channel());
        std::thread::spawn(move || work(&inbox, &outbox));
        (jobs, answers)
    });
    match answer.1.try_recv() {
        Ok(Answer::Found(view, found)) => {
            let start = Instant::now();
            let paints = w.paints(host, &view.region, &found);
            if LIVE.load(Relaxed) {
                w.count.answers.push(ms(start));
            }
            if let Some((jobs, _)) = &w.thread {
                let _ = jobs.send(Work::Finish(view, found, paints, w.session, link::limit()));
            }
        }
        Ok(Answer::Done(set, of, palette)) => {
            w.busy = false;
            if of != 0 {
                link::put_set(of, &palette, &set);
            }
            if LIVE.load(Relaxed) {
                w.count.whole.extend(w.began.map(ms));
                w.count.sets.push(set);
            }
        }
        Err(_) => {}
    }
    let due = w.began.is_none_or(|b| b.elapsed().as_secs_f64() >= 1.0 / PER_SECOND);
    // only once the set before is shown; the first of a session at once
    let (session, first) = (session.unwrap_or(0), session.is_some_and(|s| s != w.session));
    let free = session == 0 || link::wants_set() == Some(session);
    if !w.busy && free && (first || due && (w.dirty || w.from != pose)) {
        w.session = session;
        (w.busy, w.dirty, w.from, w.began) = (true, false, pose, Some(Instant::now()));
        let view = w.view(host, pose);
        if let Some((jobs, _)) = &w.thread {
            let _ = jobs.send(Work::Find(view));
        }
    }
}
