//! The mod side of the camera: pose, readback ring bookkeeping, saving a picture on request (the proof; nothing is encoded otherwise).
use crate::stats;
use std::any::Any;
use std::sync::Mutex;
use std::time::Instant;

pub const VIEW_ID: u64 = 0x77617463;
/// Readbacks under way at most; a frame finding none free is skipped, never waited for.
const RING: usize = 3;
const QUALITY: u8 = 80;

/// When a picture was drawn.
#[derive(Clone, Copy)]
pub struct Shot {
    at: Instant,
    frame: u64,
}

type Once = Box<dyn FnOnce() + Send>;

struct Camera {
    on: bool,
    pose: Option<([f64; 3], f32, f32)>,
    frame: u64,
    in_flight: usize,
    free: Vec<Box<dyn Any + Send>>,
    pending: Vec<Once>,
    poll: Option<Box<dyn Fn() + Send>>,
    format: String,
    save: Option<String>,
}

static CAMERA: Mutex<Camera> = Mutex::new(Camera {
    on: false,
    pose: None,
    frame: 0,
    in_flight: 0,
    free: Vec::new(),
    pending: Vec::new(),
    poll: None,
    format: String::new(),
    save: None,
});

fn camera() -> std::sync::MutexGuard<'static, Camera> {
    CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn switch(on: bool) {
    camera().on = on;
}

pub fn pose(pose: Option<([f64; 3], f32, f32)>) {
    camera().pose = pose;
}

pub fn save_next(path: String) {
    camera().save = Some(path);
}

pub fn view_request() -> Option<([f64; 3], f32, f32)> {
    let c = camera();
    c.pose.filter(|_| c.on)
}

pub fn begin_shot() -> Option<Shot> {
    let mut c = camera();
    if c.in_flight >= RING {
        stats::skipped();
        return None;
    }
    c.in_flight += 1;
    Some(Shot { at: Instant::now(), frame: c.frame })
}

pub fn end_shot(buffer: Box<dyn Any + Send>) {
    let mut c = camera();
    c.in_flight -= 1;
    c.free.push(buffer);
}

pub fn free_buffer() -> Option<Box<dyn Any + Send>> {
    camera().free.pop()
}

pub fn set_poll(poll: Box<dyn Fn() + Send>) {
    camera().poll = Some(poll);
}

pub fn after_submit(map: Once) {
    camera().pending.push(map);
}

pub fn format(name: String) {
    let mut c = camera();
    if c.format != name {
        say!("view format {name}");
        c.format = name;
    }
}

pub fn unreadable(name: String) {
    format(format!("unreadable {name}"));
}

/// After the frame was submitted: maps what it copied and collects what the GPU finished. Never waits.
pub fn frame_done() {
    let (pending, poll) = {
        let mut c = camera();
        c.frame += 1;
        (std::mem::take(&mut c.pending), c.poll.take())
    };
    for map in pending {
        map();
    }
    // the closures run here re-enter `camera()`, so none runs under the lock
    if let Some(poll) = poll {
        poll();
        camera().poll.get_or_insert(poll);
    }
}

struct Picture {
    data: Vec<u8>,
    size: [u32; 2],
    stride: u32,
    kind: u8,
}

pub fn arrived(shot: Shot, data: Vec<u8>, size: [u32; 2], stride: u32, kind: u8) {
    let (frames, save) = {
        let mut c = camera();
        (c.frame - shot.frame, c.save.take())
    };
    stats::arrived(shot.at.elapsed().as_secs_f64() * 1000.0, frames as f64);
    if let Some(path) = save {
        let picture = Picture { data, size, stride, kind };
        std::thread::spawn(move || write(&picture, &path));
    }
}

fn write(p: &Picture, path: &str) {
    let (mut rgb, mut jpeg) = (Vec::new(), Vec::new());
    to_rgb(p, &mut rgb);
    let [w, h] = p.size;
    let written = jpeg_encoder::Encoder::new(&mut jpeg, QUALITY)
        .encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)
        .map_err(|e| e.to_string())
        .and_then(|()| std::fs::write(path, &jpeg).map_err(|e| e.to_string()));
    match written {
        Ok(()) => say!("saved {path} {} bytes", jpeg.len()),
        Err(e) => say!("save failed {path}: {e}"),
    }
}

/// The row-padded readback as packed RGB. Float light is clamped and sRGB-encoded (no tone curve).
fn to_rgb(p: &Picture, out: &mut Vec<u8>) {
    out.clear();
    let [width, height] = p.size.map(|v| v as usize);
    let pixel = if p.kind == 3 { 8 } else { 4 };
    for row in p.data.chunks(p.stride as usize).take(height) {
        for px in row[..width * pixel].chunks_exact(pixel) {
            let rgb = match p.kind {
                0 => [px[0], px[1], px[2]],
                1 => [px[2], px[1], px[0]],
                2 => {
                    let v = u32::from_le_bytes([px[0], px[1], px[2], px[3]]);
                    [(v >> 2) as u8, (v >> 12) as u8, (v >> 22) as u8]
                }
                _ => std::array::from_fn(|i| srgb(half(u16::from_le_bytes([px[2 * i], px[2 * i + 1]])))),
            };
            out.extend_from_slice(&rgb);
        }
    }
}

fn half(v: u16) -> f32 {
    let (e, m) = (i32::from((v >> 10) & 31), f32::from(v & 1023));
    let magnitude = match e {
        0 => m * 2f32.powi(-24),
        31 => 1.0,
        _ => (1.0 + m / 1024.0) * 2f32.powi(e - 15),
    };
    if v & 0x8000 != 0 { 0.0 } else { magnitude }
}

fn srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let v = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (v * 255.0 + 0.5) as u8
}
