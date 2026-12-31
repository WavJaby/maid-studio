//! The mod side of the camera: pose, readback ring bookkeeping, JPEG encoder thread.
use crate::stats;
use std::any::Any;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Mutex, OnceLock};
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
    save: Option<String>,
}

pub fn arrived(shot: Shot, data: Vec<u8>, size: [u32; 2], stride: u32, kind: u8) {
    let (frames, save) = {
        let mut c = camera();
        (c.frame - shot.frame, c.save.take())
    };
    stats::arrived(shot.at.elapsed().as_secs_f64() * 1000.0, frames as f64);
    if let Err(e) = encoder().try_send(Picture { data, size, stride, kind, save }) {
        stats::encoder_busy();
        let std::sync::mpsc::TrySendError::Full(p) = e else { return };
        if p.save.is_some() {
            camera().save = p.save;
        }
    }
}

fn encoder() -> &'static SyncSender<Picture> {
    static ENCODER: OnceLock<SyncSender<Picture>> = OnceLock::new();
    ENCODER.get_or_init(|| {
        let (send, take) = sync_channel::<Picture>(1);
        std::thread::spawn(move || {
            let (mut rgb, mut jpeg) = (Vec::new(), Vec::new());
            for p in take {
                let start = Instant::now();
                to_rgb(&p, &mut rgb);
                jpeg.clear();
                let [w, h] = p.size;
                if let Err(e) = jpeg_encoder::Encoder::new(&mut jpeg, QUALITY).encode(&rgb, w as u16, h as u16, jpeg_encoder::ColorType::Rgb) {
                    say!("encode failed: {e}");
                    continue;
                }
                stats::encoded(start.elapsed().as_secs_f64() * 1000.0, jpeg.len() as f64);
                if let Some(path) = p.save {
                    match std::fs::write(&path, &jpeg) {
                        Ok(()) => say!("saved {path} {} bytes", jpeg.len()),
                        Err(e) => say!("save failed {path}: {e}"),
                    }
                }
            }
        });
        send
    })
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
