//! Writes pictures as PNG files.

use std::path::Path;

fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 != 0 { 0xEDB8_8320 ^ (crc >> 1) } else { crc >> 1 };
        }
    }
    !crc
}

/// `rgba` has four bytes for each point.
pub fn write(path: &Path, width: usize, height: usize, rgba: &[u8]) -> std::io::Result<()> {
    // Each line as its difference from the one above: most of a drawing becomes zeros.
    let mut raw = Vec::with_capacity((width * 4 + 1) * height);
    let mut above = vec![0; width * 4];
    for line in rgba.chunks_exact(width * 4) {
        raw.push(2);
        raw.extend(line.iter().zip(&above).map(|(new, old)| new.wrapping_sub(*old)));
        above.copy_from_slice(line);
    }
    let data = miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend_from_slice(kind);
        out.extend_from_slice(body);
        let crc = crc32(&out[start..]);
        out.extend(crc.to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend((width as u32).to_be_bytes());
    head.extend((height as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &data);
    chunk(b"IEND", &[]);
    std::fs::write(path, out)
}
