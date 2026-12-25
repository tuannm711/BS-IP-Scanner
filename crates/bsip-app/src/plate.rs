//! Drawings on paper: lines, boxes and texts in points, 72 to an inch. Written as PDF by the
//! printer of Windows, or as a picture.

use crate::print::{document, pdf_printer, Paper};
use crate::screens::infra::drawing::{Canvas, Dash, Face};
use crate::{png, wide};
use crate::icons::Icon;
use eframe::egui::{pos2, vec2, Color32, Pos2, Rect};
use std::io;
use std::path::Path;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateSolidBrush, DeleteDC,
    DeleteObject, Ellipse, GdiFlush, GetDeviceCaps, GetStockObject, Polyline, RoundRect,
    SelectObject, SetBkMode, SetTextColor, TextOutW, ANTIALIASED_QUALITY, BITMAPINFO,
    BITMAPINFOHEADER, DEFAULT_CHARSET, DIB_RGB_COLORS, HDC, HGDIOBJ, NULL_PEN, PHYSICALHEIGHT,
    PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, PS_SOLID, TRANSPARENT,
};

/// A3, the long side at the bottom.
pub const A3: (f32, f32) = (1191.0, 842.0);

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Line { points: Vec<Pos2>, width: f32, color: Color32 },
    Area { rect: Rect, round: f32, fill: Color32, edge: Option<(f32, Color32)> },
    Dot { at: Pos2, radius: f32, color: Color32 },
    /// Left end and middle of the line.
    Text { at: Pos2, text: String, face: Face, size: f32, color: Color32 },
}

#[derive(Debug, Clone, Default)]
pub struct Plate {
    pub name: String,
    pub pages: Vec<Vec<Mark>>,
}

/// The width of a text at a size.
pub type Measure<'a> = dyn Fn(&str, Face, f32) -> f32 + 'a;

/// Draws on a page, moved and scaled.
pub struct Pen<'a> {
    pub marks: Vec<Mark>,
    pub measure: &'a Measure<'a>,
    pub origin: Pos2,
    pub scale: f32,
}

impl<'a> Pen<'a> {
    pub fn new(measure: &'a Measure<'a>) -> Self {
        Self { marks: vec![], measure, origin: Pos2::ZERO, scale: 1.0 }
    }

    fn at(&self, p: Pos2) -> Pos2 {
        self.origin + p.to_vec2() * self.scale
    }

    fn add_line(&mut self, points: &[Pos2], width: f32, color: Color32, dash: Dash) {
        let parts = match dash.parts() {
            None => vec![points.to_vec()],
            Some((part, gap)) => dashes(points, part * self.scale, gap * self.scale),
        };
        let line = |points| Mark::Line { points, width, color };
        self.marks.extend(parts.into_iter().map(line));
    }
}

/// Cuts a line into parts with gaps.
fn dashes(points: &[Pos2], part: f32, gap: f32) -> Vec<Vec<Pos2>> {
    let mut out: Vec<Vec<Pos2>> = vec![];
    let (mut drawn, mut left) = (true, part);
    let mut now: Vec<Pos2> = points.first().copied().into_iter().collect();
    for ends in points.windows(2) {
        let (mut at, to) = (ends[0], ends[1]);
        loop {
            let rest = at.distance(to);
            if rest <= left {
                left -= rest;
                now.push(to);
                break;
            }
            at += (to - at) * (left / rest);
            now.push(at);
            if drawn {
                out.push(std::mem::take(&mut now));
            }
            drawn = !drawn;
            now = vec![at];
            left = if drawn { part } else { gap };
        }
    }
    if drawn && now.len() > 1 {
        out.push(now);
    }
    out
}

impl Canvas for Pen<'_> {
    fn line(&mut self, points: &[Pos2], width: f32, color: Color32, dash: Dash) {
        let points: Vec<Pos2> = points.iter().map(|p| self.at(*p)).collect();
        self.add_line(&points, width * self.scale, color, dash);
    }

    fn area(&mut self, rect: Rect, round: f32, fill: Color32, e: (f32, Color32), dash: Dash) {
        let rect = Rect::from_min_max(self.at(rect.min), self.at(rect.max));
        let round = round * self.scale;
        let edge = (e.0 * self.scale, e.1);
        let own = (dash == Dash::None).then_some(edge);
        self.marks.push(Mark::Area { rect, round, fill, edge: own });
        if dash != Dash::None {
            let points = crate::screens::infra::drawing::outline(rect, round);
            self.add_line(&points, edge.0, edge.1, dash);
        }
    }

    fn dot(&mut self, at: Pos2, radius: f32, color: Color32) {
        self.marks.push(Mark::Dot { at: self.at(at), radius: radius * self.scale, color });
    }

    fn text(&mut self, at: Pos2, room: f32, text: &str, face: Face, size: f32, color: Color32) {
        let mut text = text.to_string();
        if self.width(&text, face, size) > room {
            while !text.is_empty() && self.width(&format!("{text}…"), face, size) > room {
                text.pop();
            }
            text = format!("{}…", text.trim_end());
        }
        if !text.is_empty() {
            let (at, size) = (self.at(at), size * self.scale);
            self.marks.push(Mark::Text { at, text, face, size, color });
        }
    }

    fn width(&self, text: &str, face: Face, size: f32) -> f32 {
        (self.measure)(text, face, size)
    }

    fn icon(&mut self, icon: Icon, at: Pos2, size: f32, color: Color32) {
        let scale = size / 16.0;
        let origin = at - vec2(size, size) / 2.0;
        for line in icon {
            let to = |p: &[f32; 2]| self.at(origin + vec2(p[0], p[1]) * scale);
            let points: Vec<Pos2> = line.iter().map(to).collect();
            let width = 1.33 * scale * self.scale;
            match points[..] {
                [a, b] if a.distance(b) < 0.1 => {
                    self.marks.push(Mark::Dot { at: a, radius: width * 0.64, color });
                }
                _ => self.marks.push(Mark::Line { points, width, color }),
            }
        }
    }
}

/// The colour as Windows wants it.
fn windows_color(c: Color32) -> u32 {
    u32::from(c.r()) | u32::from(c.g()) << 8 | u32::from(c.b()) << 16
}

/// Selects something to draw with, and removes it at the end.
struct Tool {
    device: HDC,
    own: HGDIOBJ,
    before: HGDIOBJ,
}

impl Tool {
    /// # Safety
    /// The device is open, and `own` belongs to the caller.
    unsafe fn new(device: HDC, own: HGDIOBJ) -> Self {
        Self { device, own, before: SelectObject(device, own) }
    }
}

impl Drop for Tool {
    fn drop(&mut self) {
        // SAFETY: both were made for this device, and nothing else uses them.
        unsafe {
            SelectObject(self.device, self.before);
            DeleteObject(self.own);
        }
    }
}

/// # Safety
/// The device is open.
unsafe fn paint(device: HDC, marks: &[Mark], scale: f32, offset: (f32, f32)) {
    let x = |v: f32| (v * scale - offset.0).round() as i32;
    let y = |v: f32| (v * scale - offset.1).round() as i32;
    let pen = |width: f32, color| {
        CreatePen(PS_SOLID, (width * scale).round().max(1.0) as i32, windows_color(color))
    };
    SetBkMode(device, TRANSPARENT as i32);
    for mark in marks {
        match mark {
            Mark::Line { points, width, color } => {
                let _pen = Tool::new(device, pen(*width, *color));
                let all: Vec<POINT> =
                    points.iter().map(|p| POINT { x: x(p.x), y: y(p.y) }).collect();
                Polyline(device, all.as_ptr(), all.len() as i32);
            }
            Mark::Area { rect, round, fill, edge } => {
                let _brush = Tool::new(device, CreateSolidBrush(windows_color(*fill)));
                // An edge of the same colour looks like none.
                let (width, color) = edge.unwrap_or((0.0, *fill));
                let _pen = Tool::new(device, pen(width, color));
                let r = (round * 2.0 * scale) as i32;
                let (a, b) = (rect.min, rect.max);
                RoundRect(device, x(a.x), y(a.y), x(b.x), y(b.y), r, r);
            }
            Mark::Dot { at, radius, color } => {
                let _brush = Tool::new(device, CreateSolidBrush(windows_color(*color)));
                let before = SelectObject(device, GetStockObject(NULL_PEN));
                let (r, one) = (radius, 1);
                Ellipse(device, x(at.x - r), y(at.y - r), x(at.x + r) + one, y(at.y + r) + one);
                SelectObject(device, before);
            }
            Mark::Text { at, text, face, size, color } => {
                let (name, weight) = match face {
                    Face::Plain => ("Segoe UI", 400),
                    Face::Semi => ("Segoe UI Semibold", 600),
                    Face::Code => ("Consolas", 400),
                };
                let name = wide(name);
                let font = CreateFontW(
                    -(size * scale).round() as i32, 0, 0, 0, weight, 0, 0, 0,
                    DEFAULT_CHARSET as u32, 0, 0, ANTIALIASED_QUALITY as u32, 0, name.as_ptr(),
                );
                let _font = Tool::new(device, font);
                SetTextColor(device, windows_color(*color));
                let letters = wide(text);
                // The line of Segoe UI is about 1.33 times as high as its size.
                let top = y(at.y - size * 0.665);
                TextOutW(device, x(at.x), top, letters.as_ptr(), letters.len() as i32 - 1);
            }
        }
    }
}

pub fn save_pdf(plate: &Plate, path: &Path) -> io::Result<()> {
    let printer = pdf_printer(Paper::A3Wide)?;
    document(&printer, &plate.name, Some(path), plate.pages.len(), |device, page| {
        // SAFETY: the device is open, and a page has begun.
        unsafe {
            let caps = |what: u32| GetDeviceCaps(device, what as i32) as f32;
            let scale = (caps(PHYSICALWIDTH) / A3.0).min(caps(PHYSICALHEIGHT) / A3.1);
            let offset = (caps(PHYSICALOFFSETX), caps(PHYSICALOFFSETY));
            paint(device, &plate.pages[page], scale, offset);
        }
    })
}

/// Points of the picture for one point of the paper.
const SHARP: usize = 2;
/// Windows draws lines without smoothing, so they are drawn larger first.
const SMOOTH: usize = 2;

/// Paints a page on white. Four bytes for each point.
fn picture(marks: &[Mark], (width, height): (f32, f32)) -> io::Result<(usize, usize, Vec<u8>)> {
    let (w, h) = (width as usize * SHARP, height as usize * SHARP);
    let (large_w, large_h) = (w * SMOOTH, h * SMOOTH);
    // SAFETY: all fields may be 0.
    let mut info: BITMAPINFO = unsafe { std::mem::zeroed() };
    info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = large_w as i32;
    // Negative: the first line is the upper one.
    info.bmiHeader.biHeight = -(large_h as i32);
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    let mut out = vec![255u8; w * h * 4];
    // SAFETY: Windows makes `bits` as large as the header says, and it lives until the bitmap is
    // deleted, after it was read.
    unsafe {
        let device = CreateCompatibleDC(null_mut());
        if device.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut bits = null_mut();
        let bitmap = CreateDIBSection(device, &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
        if bitmap.is_null() || bits.is_null() {
            let e = io::Error::last_os_error();
            DeleteDC(device);
            return Err(e);
        }
        std::ptr::write_bytes(bits.cast::<u8>(), 255, large_w * large_h * 4);
        {
            let _bitmap = Tool::new(device, bitmap);
            paint(device, marks, (SHARP * SMOOTH) as f32, (0.0, 0.0));
            GdiFlush();
            let large = std::slice::from_raw_parts(bits.cast::<u8>(), large_w * large_h * 4);
            for (i, point) in out.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (i % w * SMOOTH, i / w * SMOOTH);
                for color in 0..3 {
                    let one = |n: usize| {
                        let (dx, dy) = (n % SMOOTH, n / SMOOTH);
                        // Windows keeps blue first.
                        u32::from(large[((y + dy) * large_w + x + dx) * 4 + 2 - color])
                    };
                    let count = SMOOTH * SMOOTH;
                    point[color] = ((0..count).map(one).sum::<u32>() / count as u32) as u8;
                }
            }
        }
        DeleteDC(device);
    }
    Ok((w, h, out))
}

pub fn save_png(marks: &[Mark], size: (f32, f32), path: &Path) -> io::Result<()> {
    let (w, h, rgba) = picture(marks, size)?;
    png::write(path, w, h, &rgba)
}

/// The edge of the text from the edge of the paper.
const EDGE: f32 = 42.0;
const ROW: f32 = 18.0;

/// Pages with tables, one below the other.
pub struct Pages<'a> {
    measure: &'a Measure<'a>,
    done: Vec<Vec<Mark>>,
    y: f32,
}

impl<'a> Pages<'a> {
    pub fn new(measure: &'a Measure<'a>, first: Vec<Vec<Mark>>) -> Self {
        // The first text begins a page.
        Self { measure, done: first, y: f32::MAX }
    }

    fn room_for(&mut self, height: f32) {
        if self.y + height > A3.1 - EDGE - 14.0 {
            self.done.push(vec![]);
            self.y = EDGE;
        }
    }

    fn put(&mut self, x: f32, room: f32, text: &str, (face, size): (Face, f32), color: Color32) {
        let mut pen = Pen::new(self.measure);
        pen.text(pos2(x, self.y + ROW / 2.0), room, text, face, size, color);
        self.done.last_mut().expect("a page").extend(pen.marks);
    }

    pub fn title(&mut self, text: &str) {
        // Not alone at the bottom of a page.
        self.room_for(34.0 + 4.0 * ROW);
        if self.y > EDGE {
            self.y += 14.0;
        }
        self.put(EDGE, A3.0 - 2.0 * EDGE, text, (Face::Semi, 13.0), crate::theme::paper().text);
        self.y += 24.0;
    }

    pub fn note(&mut self, text: &str) {
        self.room_for(ROW);
        self.put(EDGE, A3.0 - 2.0 * EDGE, text, (Face::Plain, 10.0), crate::theme::paper().text2);
        self.y += ROW;
    }

    /// A table whose columns are as wide as what is in them, as far as there is room.
    pub fn table(&mut self, table: &bsip_core::export::Table) {
        let p = crate::theme::paper();
        let width = A3.0 - 2.0 * EDGE;
        let wants = |i: usize| {
            let cell = |r: &Vec<String>| (self.measure)(&r[i], Face::Plain, 9.5);
            let head = (self.measure)(&table.head[i], Face::Semi, 9.5);
            table.rows.iter().map(cell).fold(head, f32::max) + 14.0
        };
        let wants: Vec<f32> = (0..table.head.len()).map(wants).collect();
        let widths = shares(&wants, width);
        let line = |pages: &mut Self, cells: &[String], face, color| {
            let mut x = EDGE;
            for (cell, w) in cells.iter().zip(&widths) {
                pages.put(x, w - 10.0, cell, (face, 9.5), color);
                x += w;
            }
            let y = pages.y + ROW;
            let points = vec![pos2(EDGE, y), pos2(A3.0 - EDGE, y)];
            let mark = Mark::Line { points, width: 0.5, color: p.border };
            pages.done.last_mut().expect("a page").push(mark);
            pages.y += ROW;
        };
        self.room_for(3.0 * ROW);
        line(self, &table.head, Face::Semi, p.text2);
        for row in &table.rows {
            let page = self.done.len();
            self.room_for(ROW);
            if self.done.len() != page {
                line(self, &table.head, Face::Semi, p.text2);
            }
            line(self, row, Face::Plain, p.text);
        }
    }

    /// Numbers the pages.
    pub fn finish(mut self, name: &str) -> Plate {
        let count = self.done.len();
        for i in 0..count {
            let text = crate::trf!("{}, trang {} trên {}", "{}, page {} of {}", name, i + 1, count);
            let mut pen = Pen::new(self.measure);
            let at = pos2(EDGE, A3.1 - EDGE + 6.0);
            let color = crate::theme::paper().text2;
            pen.text(at, A3.0 - 2.0 * EDGE, &text, Face::Plain, 9.0, color);
            self.done[i].extend(pen.marks);
        }
        Plate { name: name.into(), pages: self.done }
    }
}

/// Everybody gets what it wants, or, when that is too much, the wide ones give.
fn shares(wants: &[f32], room: f32) -> Vec<f32> {
    let total: f32 = wants.iter().sum();
    if total <= room {
        return wants.to_vec();
    }
    // The largest width with which all fit.
    let (mut low, mut high) = (0.0, room);
    for _ in 0..30 {
        let most = (low + high) / 2.0;
        match wants.iter().map(|w| w.min(most)).sum::<f32>() <= room {
            true => low = most,
            false => high = most,
        }
    }
    wants.iter().map(|w| w.min(low)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn measure(text: &str, _: Face, size: f32) -> f32 {
        text.chars().count() as f32 * size * 0.5
    }

    #[test]
    fn lines_with_gaps() {
        let line = [pos2(0.0, 0.0), pos2(10.0, 0.0), pos2(10.0, 10.0)];
        let parts = dashes(&line, 6.0, 5.0);
        // From 0 to 6 and, behind the corner, from 11 to 17.
        assert_eq!(parts.len(), 2);
        assert_eq!(parts[0], [pos2(0.0, 0.0), pos2(6.0, 0.0)]);
        assert_eq!(parts[1].first(), Some(&pos2(10.0, 1.0)));
        assert_eq!(parts[1].last(), Some(&pos2(10.0, 7.0)));
        assert_eq!(dashes(&[], 6.0, 5.0), Vec::<Vec<Pos2>>::new());
    }

    #[test]
    fn wide_columns_give_room() {
        assert_eq!(shares(&[10.0, 20.0], 100.0), [10.0, 20.0]);
        let got = shares(&[10.0, 200.0, 300.0], 110.0);
        assert!((got[0] - 10.0).abs() < 0.1 && (got[1] - 50.0).abs() < 0.1, "{got:?}");
    }

    #[test]
    fn long_tables_go_on_with_their_head() {
        let row = |n: usize| vec![format!("Cổng {n}"), "x".repeat(400)];
        let table = bsip_core::export::Table {
            name: "Cổng".into(),
            head: vec!["Cổng".into(), "Đang cắm".into()],
            rows: (0..90).map(row).collect(),
        };
        let mut pages = Pages::new(&measure, vec![]);
        pages.title("SW-MAU");
        pages.table(&table);
        let plate = pages.finish("Mẫu");
        assert_eq!(plate.pages.len(), 3);
        for page in &plate.pages {
            let heads = page.iter().filter(|m| {
                matches!(m, Mark::Text { text, .. } if text == "Đang cắm")
            });
            assert_eq!(heads.count(), 1);
            for mark in page {
                let Mark::Text { at, text, size, face, .. } = mark else { continue };
                assert!(at.x + measure(text, *face, *size) <= A3.0 - EDGE + 1.0);
                assert!(at.y < A3.1 - EDGE + 10.0);
            }
        }
    }

    #[test]
    fn a_picture_has_what_was_drawn() {
        let red = Color32::from_rgb(200, 30, 40);
        let rect = Rect::from_min_max(pos2(4.0, 4.0), pos2(12.0, 12.0));
        let marks = [Mark::Area { rect, round: 0.0, fill: red, edge: None }];
        let (w, h, rgba) = picture(&marks, (20.0, 16.0)).unwrap();
        assert_eq!((w, h, rgba.len()), (40, 32, 40 * 32 * 4));
        let at = |x: usize, y: usize| &rgba[(y * w + x) * 4..][..4];
        assert_eq!(at(16, 16), [200, 30, 40, 255]);
        assert_eq!(at(1, 1), [255; 4]);
        assert_eq!(at(38, 30), [255; 4]);
    }
}
