//! Lossless PNG of packed RGB, stored (not compressed): only the pixels matter.
pub fn encode(rgb: &[u8], width: u32, height: u32) -> Vec<u8> {
    fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(data);
        let crc = !out[start..].iter().fold(!0u32, |c, &b| (0..8).fold(c ^ u32::from(b), |c, _| (c >> 1) ^ (0xedb8_8320 & (c & 1).wrapping_neg())));
        out.extend_from_slice(&crc.to_be_bytes());
    }
    let mut lines = Vec::new();
    for row in rgb.chunks(width as usize * 3) {
        lines.push(0);
        lines.extend_from_slice(row);
    }
    // zlib: stored deflate blocks and the Adler sum
    let mut data = vec![0x78, 0x01];
    let blocks = lines.chunks(0xffff).count();
    for (i, block) in lines.chunks(0xffff).enumerate() {
        data.push(u8::from(i + 1 == blocks));
        data.extend_from_slice(&(block.len() as u16).to_le_bytes());
        data.extend_from_slice(&(!(block.len() as u16)).to_le_bytes());
        data.extend_from_slice(block);
    }
    let (a, b) = lines.iter().fold((1u32, 0u32), |(a, b), &v| ((a + u32::from(v)) % 65521, (b + a + u32::from(v)) % 65521));
    data.extend_from_slice(&(b << 16 | a).to_be_bytes());
    let mut header = [width.to_be_bytes(), height.to_be_bytes()].concat();
    header.extend_from_slice(&[8, 2, 0, 0, 0]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    chunk(&mut out, b"IHDR", &header);
    chunk(&mut out, b"IDAT", &data);
    chunk(&mut out, b"IEND", &[]);
    out
}
