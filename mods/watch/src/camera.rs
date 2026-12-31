//! The mod side of the camera: pose, readback ring bookkeeping, saving a picture on request (the proof; nothing is encoded otherwise).
#[cfg(watch_probe)]
use crate::stats;
use std::any::Any;
use std::sync::Mutex;
#[cfg(watch_probe)]
use std::time::Instant;

pub const VIEW_ID: u64 = 0x77617463;
/// Readbacks under way at most; a frame finding none free is skipped, never waited for.
const RING: usize = 3;

/// When a picture was drawn.
#[derive(Clone, Copy)]
pub struct Shot {
    #[cfg(watch_probe)]
    at: Instant,
    #[cfg(watch_probe)]
    frame: u64,
    /// A far picture for this session, seen from here.
    far: Option<(u32, [f32; 2], [f64; 3])>,
}

type Once = Box<dyn FnOnce() + Send>;

struct Camera {
    on: bool,
    /// The far pictures (336 x 336, 88.9 degrees) instead of the watch's own (240 x 240, 70).
    wide: bool,
    pose: Option<([f64; 3], f32, f32)>,
    #[cfg(watch_probe)]
    frame: u64,
    in_flight: usize,
    free: Vec<Box<dyn Any + Send>>,
    pending: Vec<Once>,
    poll: Option<Box<dyn Fn() + Send>>,
    format: String,
    #[cfg(watch_probe)]
    save: Option<String>,
    /// A far picture asked for and not begun; and whether one is on its way.
    far: Option<u32>,
    far_out: bool,
}

static CAMERA: Mutex<Camera> = Mutex::new(Camera {
    on: false,
    wide: false,
    pose: None,
    #[cfg(watch_probe)]
    frame: 0,
    in_flight: 0,
    free: Vec::new(),
    pending: Vec::new(),
    poll: None,
    format: String::new(),
    #[cfg(watch_probe)]
    save: None,
    far: None,
    far_out: false,
});

fn camera() -> std::sync::MutexGuard<'static, Camera> {
    CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(watch_probe)]
pub fn switch(on: bool, wide: bool) {
    let mut c = camera();
    (c.on, c.wide) = (on, wide);
}

pub fn pose(pose: Option<([f64; 3], f32, f32)>) {
    camera().pose = pose;
}

#[cfg(watch_probe)]
pub fn save_next(path: String) {
    camera().save = Some(path);
}

/// One far picture for the session at the next frame, unless one is under way.
pub fn far_next(session: u32) {
    let mut c = camera();
    if !c.far_out {
        (c.far, c.far_out) = (Some(session), true);
    }
}

pub fn view_request() -> Option<([f64; 3], f32, f32, f32, u32)> {
    let c = camera();
    let (fov, side) = if c.wide || c.far.is_some() { (88.9, 336) } else { (70.0, 240) };
    c.pose.filter(|_| c.on || c.far.is_some()).map(|(eye, yaw, pitch)| (eye, yaw, pitch, fov, side))
}

pub fn begin_shot() -> Option<Shot> {
    let mut c = camera();
    if c.in_flight >= RING {
        #[cfg(watch_probe)]
        stats::skipped();
        return None;
    }
    c.in_flight += 1;
    let pose = c.pose;
    let far = c.far.take().zip(pose).map(|(session, (eye, yaw, pitch))| (session, [yaw, pitch], eye));
    Some(Shot {
        #[cfg(watch_probe)]
        at: Instant::now(),
        #[cfg(watch_probe)]
        frame: c.frame,
        far,
    })
}

pub fn end_shot(buffer: Box<dyn Any + Send>) {
    let mut c = camera();
    c.in_flight -= 1;
    if c.in_flight == 0 && c.far.is_none() {
        c.far_out = false;
    }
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
        #[cfg(watch_probe)]
        {
            c.frame += 1;
        }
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
    if let Some((session, look, eye)) = shot.far {
        let picture = Picture { data, size, stride, kind };
        std::thread::spawn(move || {
            let mut rgb = Vec::new();
            to_rgb(&picture, &mut rgb);
            let pixels: Vec<u16> = rgb.chunks_exact(3).map(|p| u16::from(p[0] >> 3) << 11 | u16::from(p[1] >> 2) << 5 | u16::from(p[2] >> 3)).collect();
            crate::link::put_far(session, look, eye, &pixels);
        });
        return;
    }
    #[cfg(watch_probe)]
    proof(shot, Picture { data, size, stride, kind });
}

#[cfg(watch_probe)]
fn proof(shot: Shot, picture: Picture) {
    let (frames, save) = {
        let mut c = camera();
        (c.frame - shot.frame, c.save.take())
    };
    stats::arrived(shot.at.elapsed().as_secs_f64() * 1000.0, frames as f64);
    if let Some(path) = save {
        std::thread::spawn(move || write(&picture, &path));
    }
}

#[cfg(watch_probe)]
fn write(p: &Picture, path: &str) {
    let mut rgb = Vec::new();
    to_rgb(p, &mut rgb);
    let file = crate::png::encode(&rgb, p.size[0], p.size[1]);
    match std::fs::write(path, &file) {
        Ok(()) => say!("saved {path} {} bytes", file.len()),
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
