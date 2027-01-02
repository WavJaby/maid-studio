//! One measurement window at a time: frame intervals and what the camera delivered in it.
use std::sync::Mutex;
use std::time::Instant;

#[derive(Default)]
struct Window {
    label: String,
    started: Option<Instant>,
    seconds: f64,
    last_frame: Option<Instant>,
    frames: Vec<f64>,
    /// Those of them that drew a face of the far cube.
    face_frames: Vec<f64>,
    delay_ms: Vec<f64>,
    delay_frames: Vec<f64>,
    skipped: u32,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);

fn with(f: impl FnOnce(&mut Window)) {
    if let Some(w) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        f(w);
    }
}

pub fn start(label: &str, seconds: f64) {
    *WINDOW.lock().unwrap_or_else(|e| e.into_inner()) =
        Some(Window { label: label.into(), started: Some(Instant::now()), seconds, ..Window::default() });
}

pub fn arrived(ms: f64, frames: f64) {
    with(|w| {
        w.delay_ms.push(ms);
        w.delay_frames.push(frames);
    });
}

pub fn skipped() {
    with(|w| w.skipped += 1);
}

/// `median/p95/max`, `-` without a sample.
fn spread(v: &mut [f64]) -> String {
    if v.is_empty() {
        return "-".into();
    }
    v.sort_by(f64::total_cmp);
    let at = |q: f64| v[((v.len() - 1) as f64 * q) as usize];
    format!("{:.3}/{:.3}/{:.3}", at(0.5), at(0.95), at(1.0))
}

/// Once a frame; prints the window's line when it is over.
pub fn frame() {
    let drew = crate::camera::drew_face();
    let mut slot = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let Some(w) = slot.as_mut() else { return };
    let now = Instant::now();
    if let Some(last) = w.last_frame.replace(now) {
        let ms = (now - last).as_secs_f64() * 1000.0;
        w.frames.push(ms);
        if drew {
            w.face_frames.push(ms);
        }
    }
    let elapsed = w.started.map_or(0.0, |s| (now - s).as_secs_f64());
    if elapsed < w.seconds {
        return;
    }
    let Some(mut w) = slot.take() else { return };
    let mean = w.frames.iter().sum::<f64>() / w.frames.len().max(1) as f64;
    say!(
        "RESULT {} frames={} fps={:.1} frame_ms_mean={mean:.3} frame_ms={} pictures_per_s={:.1} delay_ms={} delay_frames={} skipped={} face_frames={} face_frame_ms={}",
        w.label,
        w.frames.len(),
        w.frames.len() as f64 / elapsed,
        spread(&mut w.frames),
        w.delay_ms.len() as f64 / elapsed,
        spread(&mut w.delay_ms),
        spread(&mut w.delay_frames),
        w.skipped,
        w.face_frames.len(),
        spread(&mut w.face_frames),
    );
}
