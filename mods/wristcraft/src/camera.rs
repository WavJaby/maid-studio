//! The mod side of the camera: pose, readback ring bookkeeping, saving a picture on request (the proof; nothing is encoded otherwise).
#[cfg(watch_probe)]
use crate::stats;
use crate::wire::{CUBE, FACE_SIDE};
use std::any::Any;
use std::sync::Mutex;
use std::time::Duration;
#[cfg(watch_probe)]
use std::time::Instant;

pub const VIEW_ID: u64 = 0x77617463;
/// Readbacks under way at most; a frame finding none free is skipped, never waited for.
const RING: usize = 6;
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
    /// A face was asked of this frame: the frame's time counts as one that drew a face.
    #[cfg(watch_probe)]
    drew: bool,
    cube: Option<Capture>,
    /// Number of the last face asked for: a picture of an abandoned one finds no capture of its number.
    cubes: u32,
    /// W2m: faces to capture again into files, next one last.
    #[cfg(watch_probe)]
    again: Vec<Again>,
    #[cfg(watch_probe)]
    again_left: usize,
}

/// W2m: a face from a recorded eye with the near plane `near` blocks ahead of it (0: the game's own), its JPEG into `out`.
#[cfg(watch_probe)]
struct Again {
    eye: [f64; 3],
    face: usize,
    near: f32,
    out: String,
}

/// The view of one face of the cube from one eye point, then encoded away from the game.
struct Capture {
    number: u32,
    session: u32,
    eye: [f64; 3],
    /// When the eye was fixed, on the link's clock.
    at: Duration,
    face: usize,
    /// Near plane this far ahead of the eye, blocks; 0: the game's own.
    near: f32,
    /// Its view was asked of this frame; drawn; its picture came.
    asked: bool,
    drawn: bool,
    read: bool,
    /// W2m: the file a face captured again goes to.
    #[cfg(watch_probe)]
    again: Option<String>,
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
    #[cfg(watch_probe)]
    again: Vec::new(),
    #[cfg(watch_probe)]
    again_left: 0,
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

/// The face for the session from `from`, else from where the last frame's eye was, unless a capture is under way for it.
pub fn capture_face(session: u32, face: u8, from: Option<[f64; 3]>, near: f32, at: Duration) {
    let mut c = camera();
    let Some((eye, ..)) = c.pose else { return };
    if c.cube.as_ref().is_none_or(|cube| cube.session != session) {
        c.cubes += 1;
        let eye = from.unwrap_or(eye);
        c.cube = Some(Capture {
            number: c.cubes,
            session,
            eye,
            at,
            face: usize::from(face),
            near,
            asked: false,
            drawn: false,
            read: false,
            #[cfg(watch_probe)]
            again: None,
        });
    }
}

pub fn view_request() -> Option<([f64; 3], f32, f32, f32, u32)> {
    let mut c = camera();
    #[cfg(watch_probe)]
    next_again(&mut c);
    if let Some(cube) = c.cube.as_mut().filter(|cube| !cube.drawn) {
        cube.asked = true;
        let (eye, [yaw, pitch]) = (cube.eye, FACES[cube.face]);
        #[cfg(watch_probe)]
        {
            c.drew = true;
        }
        return Some((eye, yaw, pitch, 90.0, FACE_SIDE as u32));
    }
    c.pose.filter(|_| c.on).map(|(eye, yaw, pitch)| (eye, yaw, pitch, 70.0, 240))
}

#[cfg(watch_probe)]
fn next_again(c: &mut Camera) {
    if c.cube.is_some() {
        return;
    }
    if let Some(a) = c.again.pop() {
        c.cubes += 1;
        c.cube = Some(Capture { number: c.cubes, session: 0, eye: a.eye, at: Duration::ZERO, face: a.face, near: a.near, asked: false, drawn: false, read: false, again: Some(a.out) });
    }
}

/// W2m: `LIST`, a line `x y z face near out` for each face to capture again.
#[cfg(watch_probe)]
pub fn recapture(list: &str) {
    let Ok(text) = std::fs::read_to_string(list) else {
        say!("RECAPTURE no list {list}");
        return;
    };
    let mut again: Vec<Again> = text
        .lines()
        .filter_map(|l| {
            let mut w = l.splitn(6, ' ');
            let mut number = || w.next()?.parse::<f64>().ok();
            let eye = [number()?, number()?, number()?];
            let face = w.next()?.parse().ok().filter(|f| *f < CUBE)?;
            let near = w.next()?.parse().ok()?;
            Some(Again { eye, face, near, out: w.next()?.to_owned() })
        })
        .collect();
    again.reverse();
    let mut c = camera();
    c.again_left = again.len();
    c.again = again;
    say!("RECAPTURE faces={}", c.again_left);
}

/// The near plane of the face asked of this frame, where it is not the game's own: points `near` blocks or more ahead of the eye are drawn.
/// Of the six faces together this leaves out the cube of half side `near` about the eye: what the face sets show already (`session::near_cut`).
pub fn view_clip() -> Option<[f64; 4]> {
    let c = camera();
    let cube = c.cube.as_ref().filter(|cube| cube.asked)?;
    let near = f64::from(cube.near);
    let [yaw, pitch] = FACES[cube.face].map(|v| f64::from(v).to_radians());
    // the game's look, whole steps at the six faces
    let ahead = [-yaw.sin() * pitch.cos(), -pitch.sin(), yaw.cos() * pitch.cos()].map(f64::round);
    let d = -(0..3).map(|i| ahead[i] * cube.eye[i]).sum::<f64>() - near;
    (near > 0.0).then_some([ahead[0], ahead[1], ahead[2], d])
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
        cube.drawn = true;
        (cube.number, cube.face)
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
    // drawn, nothing on its way and no picture: the readback failed, start over at the next request
    if c.in_flight == 0 && c.cube.as_ref().is_some_and(|cube| cube.drawn && !cube.read) {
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
        Some(cube) => cube.read = true,
        None => return,
    }
    std::thread::spawn(move || encode(number, face, &picture, quality));
}

/// Hands the file on; a picture that gave none drops the capture, for a new one to follow.
fn encode(number: u32, face: usize, picture: &Picture, quality: u8) {
    #[cfg(watch_probe)]
    let start = Instant::now();
    let mut rgb = Vec::new();
    to_rgb(picture, &mut rgb);
    let jpeg = crate::jpeg::encode(&rgb, picture.size[0] as u16, quality);
    #[cfg(watch_probe)]
    say!("CUBE face={face} bytes={} encode_ms={:.2}", jpeg.len(), start.elapsed().as_secs_f64() * 1000.0);
    let cube = camera().cube.take_if(|cube| cube.number == number);
    #[cfg(watch_probe)]
    let cube = cube.and_then(|cube| written(cube, &jpeg));
    if let Some(cube) = cube.filter(|_| !jpeg.is_empty()) {
        crate::link::put_face(cube.session, cube.eye, cube.at, face as u8, jpeg);
    }
}

/// W2m: a face captured again goes to its file; any other is handed back.
#[cfg(watch_probe)]
fn written(cube: Capture, jpeg: &[u8]) -> Option<Capture> {
    let Some(out) = &cube.again else { return Some(cube) };
    if let Err(e) = std::fs::write(out, jpeg) {
        say!("RECAPTURE write failed {out}: {e}");
    }
    let mut c = camera();
    c.again_left -= 1;
    if c.again_left == 0 {
        say!("RECAPTURE done");
    }
    None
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
