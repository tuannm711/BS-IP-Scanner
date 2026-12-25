//! The violet square with the scan icon. It is painted, so no picture file is needed. The build
//! script uses this file too, for the icon of the exe.

use crate::icons;

/// `n` × `n` points, each with red, green, blue and how solid it is.
pub fn paint(n: usize) -> Vec<u8> {
    paint_with(n, icons::SCAN, [0x5B, 0x47, 0xF5], [0xFF; 3])
}

/// The same square with another icon and other colours.
pub fn paint_with(n: usize, icon: icons::Icon, back: [u8; 3], front: [u8; 3]) -> Vec<u8> {
    let mut rgba = vec![0u8; n * n * 4];
    // Everything is measured on a square of 64. Small pictures need thicker lines.
    let scale = 64.0 / n as f32;
    let half_line = if n <= 24 { 0.95 } else { 0.67 };
    let segments: Vec<_> = icon.iter().flat_map(|line| line.windows(2)).collect();
    for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let x = ((i % n) as f32 + 0.5) * scale;
        let y = ((i / n) as f32 + 0.5) * scale;
        let r = 15.0;
        let corner = (x - x.clamp(r, 64.0 - r)).hypot(y - y.clamp(r, 64.0 - r));
        let solid = ((r - corner) / scale + 0.5).clamp(0.0, 1.0);
        if solid == 0.0 {
            continue;
        }
        // The distance to the nearest line of the icon, which fills the middle 40 points.
        let (px, py) = ((x - 12.0) / 2.5, (y - 12.0) / 2.5);
        let distance = |s: &[[f32; 2]]| {
            let ([ax, ay], [bx, by]) = (s[0], s[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let t = ((px - ax) * dx + (py - ay) * dy) / (dx * dx + dy * dy).max(1e-6);
            let t = t.clamp(0.0, 1.0);
            (px - ax - t * dx).hypot(py - ay - t * dy)
        };
        let near = segments.iter().map(|s| distance(s)).fold(f32::MAX, f32::min);
        let line = ((half_line - near) * 2.5 / scale + 0.5).clamp(0.0, 1.0);
        let mix = |i: usize| {
            let (back, front) = (f32::from(back[i]), f32::from(front[i]));
            (back + (front - back) * line) as u8
        };
        pixel.copy_from_slice(&[mix(0), mix(1), mix(2), (solid * 255.0) as u8]);
    }
    rgba
}
