//! QOI565, the watch project's byte stream for RGB565 pixels: 00-3F index, 40-7F small difference, 80-FE run of 1-127, FF + two bytes a pixel.
//! State starts at zero with each stream; only differences and whole pixels are remembered.

fn hash(v: u16) -> usize {
    usize::from((v >> 11) * 3 + (v >> 5 & 63) * 5 + (v & 31) * 7) & 63
}

/// Encodes whole rows of `width` until the next might pass `room` bytes; also returns how many rows it took.
pub fn encode(pixels: &[u16], width: usize, room: usize) -> (Vec<u8>, usize) {
    let mut out = Vec::with_capacity(room);
    let (mut known, mut last, mut run, mut rows) = ([0u16; 64], 0u16, 0u8, 0);
    for row in pixels.chunks_exact(width) {
        // the worst a row can add, with the run before and after it
        if out.len() + 3 * width + 1 > room {
            break;
        }
        for &v in row {
            if v == last {
                run += 1;
                if run == 127 {
                    out.push(0x80 + 126);
                    run = 0;
                }
                continue;
            }
            if run > 0 {
                out.push(0x7f + run);
                run = 0;
            }
            if known[hash(v)] == v {
                out.push(hash(v) as u8);
            } else {
                known[hash(v)] = v;
                let step = |shift: u16, mask: u16| (v >> shift & mask).wrapping_sub(last >> shift & mask).wrapping_add(2);
                let (r, g, b) = (step(11, 31), step(5, 63), step(0, 31));
                if (r | g | b) < 4 {
                    out.push(0x40 | (r << 4 | g << 2 | b) as u8);
                } else {
                    out.push(0xff);
                    out.extend_from_slice(&v.to_be_bytes());
                }
            }
            last = v;
        }
        rows += 1;
    }
    if run > 0 {
        out.push(0x7f + run);
    }
    (out, rows)
}
