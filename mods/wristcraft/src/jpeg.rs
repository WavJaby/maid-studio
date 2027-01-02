//! A face of the far cube as the file the watch decodes: baseline JPEG, 4:2:0, no restart markers.
use crate::wire::FACE_MAX;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};

/// `rgb`: `side` squared, packed. Above the watch's largest file the quality is lowered until it fits.
pub fn encode(rgb: &[u8], side: u16, quality: u8) -> Vec<u8> {
    let mut quality = quality.clamp(1, 100);
    loop {
        let mut out = Vec::new();
        let mut encoder = Encoder::new(&mut out, quality);
        encoder.set_sampling_factor(SamplingFactor::R_4_2_0);
        // fails only for a buffer that is not side squared: an empty file, refused by the session
        if encoder.encode(rgb, side, side, ColorType::Rgb).is_err() {
            return Vec::new();
        }
        if out.len() <= FACE_MAX || quality == 1 {
            return out;
        }
        quality = quality.saturating_sub(10).max(1);
    }
}
