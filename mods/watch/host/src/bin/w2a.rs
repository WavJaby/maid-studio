//! `w2a <scene>.scene...`: makes the face set of each dump and checks it against everything a watch could see.
//! Prints `SET` (times in ms, median of 9; counts), `HOLES` (pixels of 57,600 missing: at the centre, and the worst and the mean of poses up to
//! 2 blocks and 30 degrees away), `COLOUR` (how far the palette's colours are from the textures', of 255: mean of the set's textures and the
//! worst one; with this place's palette and with the first place's, as after a walk) and writes <scene>-watch.png beside the dump. Env DROP=n leaves out every nth record: the check must see it; no picture then.
use watch_host::draw::{Flat, Picture, SIDE, draw, holes};
use watch_host::faces::{self, Holed, LIMIT, Leaves, Material, Record, TURN};
use watch_host::scene::{Pose, Scene};
use watch_host::set::{self, View};
use watch_host::shapes::Shapes;
use watch_host::textures::{HOLE, Palette, Slots, compose};
use std::collections::HashMap;
use std::sync::Arc;

/// Margin poses checked for each place.
const POSES: usize = 24;

struct Place {
    scene: Scene,
    view: View,
    palette: Palette,
}

impl Place {
    /// Records with a texture each, for more of them than there are slots.
    fn loose(&self, records: &[Record]) -> (Vec<Flat>, Vec<[u8; 256]>) {
        let (mut ids, mut textures) = (HashMap::<Material, usize>::new(), Vec::new());
        let flats = records.iter().map(|r| {
            let id = *ids.entry(r.material).or_insert_with(|| {
                let t = &self.view.shapes.templates[r.material.template as usize];
                textures.push(compose(t, &self.view.sprites, r.material.tint).map(|c| c.map_or(HOLE, |c| self.palette.index(c))));
                textures.len() - 1
            });
            Flat::read(&r.bytes(0)).with_texture(id)
        });
        (flats.collect(), textures)
    }
    /// All faces no neighbour hides, seen or not.
    fn whole(&self, holed: &Holed) -> (Vec<Flat>, Vec<[u8; 256]>) {
        let open = faces::exposed(&self.view.region, &self.view.shapes, &self.view.pose, holed);
        self.loose(&faces::merge(&self.view.region, &open, faces::origin(&self.view.pose), self.view.dark, &self.scene))
    }
}

fn main() {
    let mut first = None;
    let drop: usize = std::env::var("DROP").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    for path in std::env::args().skip(1) {
        let scene = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(&path).expect("scene"))).expect("scene dump");
        let mut shapes = Shapes::new(scene.fluids);
        scene.states.iter().for_each(|s| shapes.add(s, &scene.sprites));
        let mut tints: Vec<u32> = scene.tints.values().copied().collect();
        tints.sort_unstable();
        tints.dedup();
        let every = tints.len().div_ceil(8).max(1);
        let tints: Vec<u32> = tints.into_iter().step_by(every).collect();
        let start = std::time::Instant::now();
        let palette = set::palette(&shapes, &scene.sprites, &tints);
        println!("PALETTE ms={:.1}", start.elapsed().as_secs_f64() * 1000.0);
        let view = View { region: Arc::new(scene.region.clone()), shapes: Arc::new(shapes), sprites: Arc::new(scene.sprites.clone()), pose: scene.pose, dark: scene.dark };
        let place = Place { scene, view, palette };
        report(&path, &place, first.as_ref().unwrap_or(&place.palette), drop);
        first.get_or_insert(place.palette);
    }
}

fn report(path: &str, place: &Place, first: &Palette, drop: usize) {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path).trim_end_matches(".scene");
    let view = &place.view;
    let make = |limit| {
        let mut leaves = Leaves::default();
        set::finish(view, set::find(view, &leaves), &place.scene, &place.palette, &mut Slots::default(), limit, &mut leaves)
    };
    let mut runs: Vec<_> = (0..9).map(|_| make(LIMIT)).collect();
    runs.sort_by(|a, b| a.times.total().total_cmp(&b.times.total()));
    let worst = runs[8].times.total();
    let set = runs.swap_remove(4);
    let all = make(usize::MAX);
    println!(
        "SET {name} find={:.1} again={:.1} merge={:.1} textures={:.1} total={:.1} max={worst:.1} open={} seen={} merged={} records={} holed={} slots={} short={} leaf_radius={} plants_cut={} radius={} records_cut={} dropped_quads={}",
        set.times.find, set.times.again, set.times.merge, set.times.textures, set.times.total(),
        faces::exposed(&view.region, &view.shapes, &view.pose, &Holed::ALL).len(),
        set.seen, all.records.len(), set.records.len(), set.holed(), set.textures.new.len(), set.textures.short,
        set.cut.leaves, set.cut.plants, set.cut.radius, set.cut.records, view.shapes.dropped,
    );
    let error = |palette: &Palette| {
        let of = |m: &Material| {
            let texels = compose(&view.shapes.templates[m.template as usize], &view.sprites, m.tint);
            let far = texels.iter().flatten().map(|c| (0..3).map(|i| (f32::from(c[i]) - f32::from(palette.colours[usize::from(palette.index(*c))][i])).powi(2)).sum::<f32>().sqrt());
            far.sum::<f32>() / texels.iter().flatten().count().max(1) as f32
        };
        let all: Vec<f32> = set.textures.slots.keys().map(of).collect();
        format!("{:.1}/{:.1}", all.iter().sum::<f32>() / all.len() as f32, all.iter().copied().fold(0.0, f32::max))
    };
    println!("COLOUR {name} own={} first={}", error(&place.palette), error(first));
    let levels = place.palette.levels();
    let keep = |records: &[Record]| -> Vec<Record> { records.iter().enumerate().filter(|(i, _)| drop == 0 || i % drop != 0).map(|(_, r)| *r).collect() };
    let mut slots = vec![[HOLE; 256]; 256];
    for (slot, texels) in &set.textures.new {
        slots[*slot as usize] = *texels;
    }
    let sent: Vec<Flat> = keep(&set.records).iter().map(|r| Flat::read(&r.bytes(set.textures.slots[&r.material]))).collect();
    // all leaves solid, and near ones holed beside far solid ones: there a holed leaf must leave the solid one its face
    let under = |radius| {
        let holed = Holed { radius, kept: None };
        let seen = faces::visible(&view.region, &view.shapes, &view.pose, &holed);
        (faces::merge(&view.region, &seen, set.origin, view.dark, &place.scene), place.whole(&holed))
    };
    let (solid, closed) = under(0.0);
    let (near, mixed) = under(faces::LEAF_RADII[1]);
    let (open, sent_truth) = (place.whole(&Holed::ALL), place.whole(&Holed { radius: set.cut.leaves, kept: None }));
    let cases = [("uncut", place.loose(&keep(&all.records)), &open), ("uncut-solid", place.loose(&keep(&solid)), &closed), ("uncut-near", place.loose(&keep(&near)), &mixed), ("sent", (sent, slots), &sent_truth)];
    // spread over the eyes a step reaches, each with another turn
    let eyes = faces::reachable(&view.region, &view.shapes, &view.pose);
    let turns = [[0.0, 0.0], [TURN, 0.0], [-TURN, 0.0], [0.0, TURN], [0.0, -TURN], [TURN, TURN], [-TURN, TURN], [TURN, -TURN], [-TURN, -TURN]];
    let mut poses = vec![view.pose];
    poses.extend((1..=POSES).map(|i| {
        let [yaw, pitch] = turns[i % turns.len()];
        Pose { eye: eyes[i * (eyes.len() - 1) / POSES], yaw: view.pose.yaw + yaw, pitch: (view.pose.pitch + pitch).clamp(-90.0, 90.0) }
    }));
    let show = |(records, textures): &(Vec<Flat>, Vec<[u8; 256]>), pose: &Pose| draw(records, textures, &levels, set.origin, pose);
    for (label, records, truth) in &cases {
        let missing: Vec<usize> = std::thread::scope(|s| {
            let parts: Vec<_> = poses.chunks(poses.len().div_ceil(8)).map(|part| s.spawn(|| part.iter().map(|p| holes(&show(records, p), &show(truth, p))).collect::<Vec<_>>())).collect();
            parts.into_iter().flat_map(|part| part.join().expect("poses")).collect()
        });
        let edge = &missing[1..];
        println!("HOLES {name} {label} records={} centre={} worst={} mean={:.1} eyes={}", records.0.len(), missing[0], edge.iter().max().unwrap_or(&0), edge.iter().sum::<usize>() as f64 / edge.len() as f64, eyes.len());
    }
    if drop == 0 {
        save(&format!("{}-watch.png", path.trim_end_matches(".scene")), &show(&cases[3].1, &view.pose));
    }
}

fn save(path: &str, p: &Picture) {
    std::fs::write(path, watch_host::png::encode(&p.rgb, SIDE as u32, SIDE as u32)).expect("picture");
}
