//! The mod side of the camera: pose, readback ring bookkeeping, saving a picture on request (the proof; nothing is encoded otherwise).
#[cfg(watch_probe)]
use crate::stats;
use crate::wire::{CUBE, FACE_SIDE};
use std::any::Any;
use std::sync::Mutex;
#[cfg(watch_probe)]
use std::time::Instant;

pub const VIEW_ID: u64 = 0x77617463;
/// Readbacks under way at most; a frame finding none free is skipped, never waited for. One a face of the cube.
const RING: usize = CUBE;
/// Game yaw and pitch of the cube's faces, in the wire's order; the wire's yaw is the game's + 90.
const FACES: [[f32; 2]; CUBE] = [[-90.0, 0.0], [0.0, 0.0], [90.0, 0.0], [180.0, 0.0], [-90.0, -90.0], [-90.0, 90.0]];

/// When a picture was drawn.
#[derive(Clone, Copy)]
pub struct Shot {
    #[cfg(watch_probe)]
    at: Instant,
    #[cfg(watch_probe)]
    frame: u64,
    /// A face of the cube of this number.
    face: Option<(u32, usize)>,
}

type Once = Box<dyn FnOnce() + Send>;

struct Camera {
    on: bool,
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
    /// A face was asked of this frame: the frame's time counts as one of a round.
    #[cfg(watch_probe)]
    drew: bool,
    cube: Option<Capture>,
    /// Number of the last cube asked for: a picture of an abandoned one finds no other to join.
    cubes: u32,
}

/// Views of some faces from one eye point, one a frame, then encoded away from the game.
struct Capture {
    number: u32,
    session: u32,
    eye: [f64; 3],
    faces: Vec<usize>,
    /// Which faces, and how many of them had their view drawn; whether one was asked of this frame.
    begun: usize,
    asked: bool,
    /// Faces whose picture came.
    read: usize,
    jpeg: [Vec<u8>; CUBE],
}

static CAMERA: Mutex<Camera> = Mutex::new(Camera {
    on: false,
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
    #[cfg(watch_probe)]
    drew: false,
    cube: None,
    cubes: 0,
});

fn camera() -> std::sync::MutexGuard<'static, Camera> {
    CAMERA.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(watch_probe)]
pub fn switch(on: bool) {
    camera().on = on;
}

pub fn pose(pose: Option<([f64; 3], f32, f32)>) {
    camera().pose = pose;
}

#[cfg(watch_probe)]
pub fn save_next(path: String) {
    camera().save = Some(path);
}

/// The faces of `mask` for the session from where the eye is at the next frame, unless a capture is under way for it.
pub fn cube_next(session: u32, mask: u8) {
    let mut c = camera();
    let Some((eye, ..)) = c.pose else { return };
    if c.cube.as_ref().is_none_or(|cube| cube.session != session) {
        c.cubes += 1;
        let faces = (0..CUBE).filter(|f| mask & 1 << f != 0).collect();
        c.cube = Some(Capture { number: c.cubes, session, eye, faces, begun: 0, asked: false, read: 0, jpeg: Default::default() });
    }
}

pub fn view_request() -> Option<([f64; 3], f32, f32, f32, u32)> {
    let mut c = camera();
    if let Some(cube) = c.cube.as_mut().filter(|cube| cube.begun < cube.faces.len()) {
        cube.asked = true;
        let (eye, [yaw, pitch]) = (cube.eye, FACES[cube.faces[cube.begun]]);
        #[cfg(watch_probe)]
        {
            c.drew = true;
        }
        return Some((eye, yaw, pitch, 90.0, FACE_SIDE as u32));
    }
    c.pose.filter(|_| c.on).map(|(eye, yaw, pitch)| (eye, yaw, pitch, 70.0, 240))
}

/// Whether the frame now ending drew a face of a cube.
#[cfg(watch_probe)]
pub fn drew_face() -> bool {
    std::mem::take(&mut camera().drew)
}

pub fn begin_shot() -> Option<Shot> {
    let mut c = camera();
    if c.in_flight >= RING {
        #[cfg(watch_probe)]
        stats::skipped();
        return None;
    }
    c.in_flight += 1;
    let face = c.cube.as_mut().filter(|cube| cube.asked).map(|cube| {
        cube.asked = false;
        cube.begun += 1;
        (cube.number, cube.faces[cube.begun - 1])
    });
    Some(Shot {
        #[cfg(watch_probe)]
        at: Instant::now(),
        #[cfg(watch_probe)]
        frame: c.frame,
        face,
    })
}

pub fn end_shot(buffer: Box<dyn Any + Send>) {
    let mut c = camera();
    c.in_flight -= 1;
    // every view drawn, nothing on its way and a face missing: a readback failed, start over at the next request
    if c.in_flight == 0 && c.cube.as_ref().is_some_and(|cube| cube.begun == cube.faces.len() && cube.read < cube.faces.len()) {
        c.cube = None;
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
    let picture = Picture { data, size, stride, kind };
    let Some((number, face)) = shot.face else {
        #[cfg(watch_probe)]
        proof(shot, picture);
        return;
    };
    let quality = crate::link::quality();
    match camera().cube.as_mut().filter(|cube| cube.number == number) {
        Some(cube) => cube.read += 1,
        None => return,
    }
    std::thread::spawn(move || encode(number, face, &picture, quality));
}

/// The last face of a capture to be encoded hands them all on; one that gave no file drops the capture, for a new one to follow.
fn encode(number: u32, face: usize, picture: &Picture, quality: u8) {
    #[cfg(watch_probe)]
    let start = Instant::now();
    let mut rgb = Vec::new();
    to_rgb(picture, &mut rgb);
    let jpeg = crate::jpeg::encode(&rgb, picture.size[0] as u16, quality);
    #[cfg(watch_probe)]
    say!("CUBE face={face} bytes={} encode_ms={:.2}", jpeg.len(), start.elapsed().as_secs_f64() * 1000.0);
    let whole = {
        let mut c = camera();
        let Some(cube) = c.cube.as_mut().filter(|cube| cube.number == number) else { return };
        if jpeg.is_empty() {
            c.cube = None;
            return;
        }
        cube.jpeg[face] = jpeg;
        if cube.faces.iter().all(|&f| !cube.jpeg[f].is_empty()) { c.cube.take() } else { None }
    };
    if let Some(mut cube) = whole {
        let faces = cube.faces.iter().map(|&f| (f as u8, std::mem::take(&mut cube.jpeg[f]))).collect();
        crate::link::put_cube(cube.session, cube.eye, faces);
    }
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
