//! W2f proof: the newest face set of a VXR1 recording drawn the way face 0 of the cube looks (wire yaw 0, 90 degrees), as a PNG to lay over
//! that face. `face_over RECORDING OUT.png`. The eye is the last pose's; the set is the last whole one.
use watch_host::draw::{Flat, draw_view};
use watch_host::png;
use watch_host::scene::Pose;
use watch_host::wire::{FACE_SIDE, FACES, POSE, TEXTURE, TEXTURES, WORLD};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let data = std::fs::read(&args[1]).expect("recording");
    assert_eq!(&data[..4], b"VXR1");
    let (mut levels, mut textures) = ([[0u16; 256]; 8], vec![[0u8; 256]; 256]);
    let (mut set, mut eye) = (None, None);
    let mut at = 4;
    while at + 9 <= data.len() {
        let length = u32::from_le_bytes(data[at + 5..at + 9].try_into().unwrap()) as usize;
        let (kind, m) = (data[at + 4], &data[at + 9..(at + 9 + length).min(data.len())]);
        at += 9 + length;
        if kind != 0 {
            continue;
        }
        let i32_at = |at: usize| i32::from_le_bytes(m[at..at + 4].try_into().unwrap());
        match m[32] {
            WORLD => {
                for (i, c) in m[37..].chunks_exact(2).enumerate() {
                    levels[i / 256][i % 256] = u16::from_le_bytes([c[0], c[1]]);
                }
            }
            TEXTURES => {
                for t in m[33..].chunks_exact(TEXTURE) {
                    textures[usize::from(t[0])].copy_from_slice(&t[1..]);
                }
            }
            FACES => {
                let origin = [i32_at(37), i32_at(45), i32_at(41)];
                let records: Vec<Flat> = m[51..].chunks_exact(12).map(|r| Flat::read(r.try_into().unwrap())).collect();
                set = Some((origin, records));
            }
            POSE => {
                let part = |at: usize| f64::from(i32_at(at)) + f64::from(u16::from_le_bytes([m[at + 4], m[at + 5]])) / 65536.0;
                eye = Some([part(41), part(53), part(47)]);
            }
            _ => {}
        }
    }
    let (origin, records) = set.expect("no face set");
    let pose = Pose { eye: eye.expect("no pose"), yaw: -90.0, pitch: 0.0 };
    let picture = draw_view(&records, &textures, &levels, origin, &pose, (FACE_SIDE, 45.0));
    std::fs::write(&args[2], png::encode(&picture.rgb, FACE_SIDE as u32, FACE_SIDE as u32)).expect("write");
    println!("records={} eye={:?}", records.len(), pose.eye);
}
