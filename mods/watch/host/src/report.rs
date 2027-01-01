//! What the sweeps of `w2h` share: a dump read in, and the numbers of a run of sets.
use crate::candidates::{Kinds, unknown};
use crate::scene::Scene;
use crate::shapes::Shapes;
use std::time::Instant;

pub struct World {
    pub scene: Scene,
    pub kinds: Kinds,
}

impl World {
    pub fn read(path: &str) -> Self {
        let scene = Scene::read(&mut std::io::BufReader::new(std::fs::File::open(path).expect("dump"))).expect("scene dump");
        let mut shapes = Shapes::new(scene.fluids);
        scene.states.iter().for_each(|s| shapes.add(s, &scene.sprites));
        let names: Vec<&str> = scene.states.iter().map(|s| s.name.as_str()).collect();
        let kinds = Kinds::new(shapes, &names);
        println!("note {path}: cells={} unknown={} states={}", scene.region.cells.len(), unknown(&scene.region), scene.states.len());
        Self { scene, kinds }
    }
}

pub fn timed<T>(ms: &mut f64, f: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let out = f();
    *ms += start.elapsed().as_secs_f64() * 1000.0;
    out
}

/// median / p95 / worst of the numbers, `low`: the worst is the smallest (p95 then the 5th).
pub fn spread(v: &[f64], low: bool) -> String {
    if v.is_empty() {
        return "-".into();
    }
    let mut v = v.to_vec();
    v.sort_by(|a, b| if low { b.total_cmp(a) } else { a.total_cmp(b) });
    let at = |q: f64| v[((v.len() - 1) as f64 * q).round() as usize];
    format!("{:.1}/{:.1}/{:.1}", at(0.5), at(0.95), at(1.0))
}

#[derive(Default)]
pub struct Tally {
    columns: Vec<(&'static str, bool, Vec<f64>)>,
    counts: Vec<(&'static str, usize)>,
    pub sets: usize,
}

impl Tally {
    pub fn put(&mut self, name: &'static str, low: bool, v: f64) {
        match self.columns.iter_mut().find(|c| c.0 == name) {
            Some(c) => c.2.push(v),
            None => self.columns.push((name, low, vec![v])),
        }
    }
    pub fn add(&mut self, name: &'static str, n: usize) {
        match self.counts.iter_mut().find(|c| c.0 == name) {
            Some(c) => c.1 += n,
            None => self.counts.push((name, n)),
        }
    }
    pub fn say(&self, set: &str, candidate: &str) {
        let columns = self.columns.iter().map(|(n, low, v)| format!("{n}={}", spread(v, *low)));
        let counts = self.counts.iter().map(|(n, c)| format!("{n}={c}"));
        println!("SUM {set} {candidate} sets={} {}", self.sets, columns.chain(counts).collect::<Vec<_>>().join(" "));
    }
}
