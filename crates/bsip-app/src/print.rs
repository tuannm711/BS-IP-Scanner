//! Prints a [`Sheet`] through Windows. The app itself never talks to a printer.

use crate::sheet::{Piece, Sheet, Style, HEIGHT, WIDTH};
use crate::wide;
use std::io;
use std::path::Path;
use std::ptr::{null, null_mut};
use windows_sys::Win32::Foundation::{GlobalFree, HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateDCW, CreateFontW, CreateSolidBrush, DeleteDC, DeleteObject, FillRect, GetDeviceCaps,
    LineTo, MoveToEx, SelectObject,
    SetBkMode, SetTextColor, TextOutW, DEFAULT_CHARSET, DEVMODEW, DMORIENT_LANDSCAPE,
    DMORIENT_PORTRAIT, DMPAPER_A3, DMPAPER_A4, DM_ORIENTATION, DM_PAPERSIZE, HDC,
    HORZRES, LOGPIXELSX, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH,
    TRANSPARENT,
};
use windows_sys::Win32::Storage::Xps::{
    AbortDoc, EndDoc, EndPage, StartDocW, StartPage, DOCINFOW,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    PrintDlgW, PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE,
    PRINTDLGW,
};

const PDF_PRINTER: &str = "Microsoft Print to PDF";

/// A printer that is closed again.
pub struct Printer(HDC);

impl Drop for Printer {
    fn drop(&mut self) {
        // SAFETY: the handle belongs to this value.
        unsafe { DeleteDC(self.0) };
    }
}

/// Lets the user choose a printer and prints. False when the user left the dialog.
pub fn print(sheet: &Sheet, window: HWND) -> io::Result<bool> {
    // SAFETY: all fields may be 0; the size tells Windows which version it is.
    let mut ask: PRINTDLGW = unsafe { std::mem::zeroed() };
    ask.lStructSize = size_of::<PRINTDLGW>() as u32;
    ask.hwndOwner = window;
    ask.Flags = PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE;
    // SAFETY: the structure lives until the call returns; both blocks are freed once.
    let chosen = unsafe {
        let chosen = PrintDlgW(&mut ask) != 0;
        for block in [ask.hDevMode, ask.hDevNames] {
            if !block.is_null() {
                GlobalFree(block);
            }
        }
        chosen
    };
    if !chosen || ask.hDC.is_null() {
        return Ok(false);
    }
    paint(sheet, &Printer(ask.hDC), None)?;
    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paper {
    A4,
    /// The long side at the bottom.
    A3Wide,
}

/// The printer of Windows that writes PDF files.
pub fn pdf_printer(size: Paper) -> io::Result<Printer> {
    let (driver, name) = (wide("WINSPOOL"), wide(PDF_PRINTER));
    // SAFETY: all fields may be 0; `dmFields` says which of them count.
    let mut paper: DEVMODEW = unsafe { std::mem::zeroed() };
    paper.dmSize = size_of::<DEVMODEW>() as u16;
    paper.dmFields = DM_PAPERSIZE | DM_ORIENTATION;
    let (kind, turned) = match size {
        Paper::A4 => (DMPAPER_A4, DMORIENT_PORTRAIT),
        Paper::A3Wide => (DMPAPER_A3, DMORIENT_LANDSCAPE),
    };
    paper.Anonymous1.Anonymous1.dmPaperSize = kind as i16;
    paper.Anonymous1.Anonymous1.dmOrientation = turned as i16;
    // SAFETY: the strings end with 0, and everything lives until the call returns.
    let device = unsafe { CreateDCW(driver.as_ptr(), name.as_ptr(), null(), &paper) };
    if device.is_null() {
        let text = format!("Windows has no printer “{PDF_PRINTER}”");
        return Err(io::Error::new(io::ErrorKind::NotFound, text));
    }
    Ok(Printer(device))
}

pub fn save_pdf(sheet: &Sheet, path: &Path) -> io::Result<()> {
    paint(sheet, &pdf_printer(Paper::A4)?, Some(path))
}

fn paint(sheet: &Sheet, printer: &Printer, file: Option<&Path>) -> io::Result<()> {
    document(printer, &sheet.name, file, sheet.pages.len(), |device, page| {
        // SAFETY: the device is open, and a page has begun.
        unsafe { paint_page(device, &sheet.pages[page]) }
    })
}

/// Prints pages, each painted by `paint`.
pub fn document(
    printer: &Printer,
    name: &str,
    file: Option<&Path>,
    pages: usize,
    paint: impl Fn(HDC, usize),
) -> io::Result<()> {
    let device = printer.0;
    let name = wide(name);
    let file = file.map(|p| wide(&p.to_string_lossy()));
    let info = DOCINFOW {
        cbSize: size_of::<DOCINFOW>() as i32,
        lpszDocName: name.as_ptr(),
        lpszOutput: file.as_ref().map_or(null(), |f| f.as_ptr()),
        lpszDatatype: null(),
        fwType: 0,
    };
    // SAFETY: the device is open, and all pointers live until the document has ended.
    unsafe {
        if StartDocW(device, &info) <= 0 {
            return Err(io::Error::last_os_error());
        }
        for page in 0..pages {
            let done = StartPage(device) > 0 && {
                paint(device, page);
                EndPage(device) > 0
            };
            if !done {
                let e = io::Error::last_os_error();
                AbortDoc(device);
                return Err(e);
            }
        }
        if EndDoc(device) <= 0 {
            return Err(io::Error::last_os_error());
        }
    }
    Ok(())
}

/// # Safety
/// The device is open and a page has begun.
unsafe fn paint_page(device: HDC, page: &[Piece]) {
    let caps = |what: u32| GetDeviceCaps(device, what as i32) as f32;
    let inch = caps(LOGPIXELSX);
    // Smaller paper than A4 gets a smaller sheet, never a cut one.
    let fit = (caps(PHYSICALWIDTH) / WIDTH).min(caps(PHYSICALHEIGHT) / HEIGHT);
    let scale = if fit > 0.0 { fit.min(inch / 72.0) } else { caps(HORZRES) / WIDTH };
    let (left, top) = (caps(PHYSICALOFFSETX), caps(PHYSICALOFFSETY));
    let at = |x: f32, y: f32| ((x * scale - left) as i32, (y * scale - top) as i32);
    SetBkMode(device, TRANSPARENT as i32);
    for piece in page {
        match piece {
            Piece::Line { y } => {
                let (x1, y1) = at(48.0, *y);
                let (x2, _) = at(WIDTH - 48.0, *y);
                MoveToEx(device, x1, y1, null_mut());
                LineTo(device, x2, y1);
            }
            Piece::Area { x, y, width, height, ink } => {
                let ((left, top), (right, bottom)) = (at(*x, *y), at(x + width, y + height));
                let (r, g, b) = ink.rgb();
                let color = u32::from(r) | u32::from(g) << 8 | u32::from(b) << 16;
                let brush = CreateSolidBrush(color);
                FillRect(device, &RECT { left, top, right, bottom }, brush);
                DeleteObject(brush);
            }
            Piece::Text { x, y, text, style, grey } => {
                let (face, weight) = match style {
                    Style::Title | Style::Head | Style::Score => ("Segoe UI Semibold", 600),
                    Style::Body | Style::Small => ("Segoe UI", 400),
                    Style::Code | Style::Key => ("Consolas", 400),
                };
                let size = style.size() * scale;
                let face = wide(face);
                let font = CreateFontW(
                    -size.round() as i32, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32,
                    0, 0, 0, 0, face.as_ptr(),
                );
                let before = SelectObject(device, font);
                SetTextColor(device, if *grey { 0x0055_5555 } else { 0 });
                let letters = zeroize::Zeroizing::new(wide(text));
                // The line of Segoe UI is about 1.33 times as high as its size.
                let (x, y) = at(*x, y - style.size() * 0.665);
                TextOutW(device, x, y, letters.as_ptr(), letters.len() as i32 - 1);
                SelectObject(device, before);
                DeleteObject(font);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// By hand, because not every Windows has this printer: `cargo test pdf -- --ignored`.
    #[test]
    #[ignore = "needs the PDF printer of Windows"]
    fn a_pdf_is_written() {
        let text = |y: f32, text: &str, style| Piece::Text {
            x: 48.0,
            y,
            text: text.into(),
            style,
            grey: false,
        };
        let page = vec![
            text(56.0, "Phiếu bàn giao hệ thống mạng", Style::Title),
            Piece::Line { y: 80.0 },
            text(100.0, "Khách hàng: Công ty Mẫu, đường Số Mẫu", Style::Body),
            text(120.0, "192.168.1.1  mau-Wifi-0O1l", Style::Code),
            text(800.0, "Trang 1 trên 2", Style::Small),
        ];
        let sheet = Sheet { name: "Phiếu mẫu".into(), pages: vec![page.clone(), page] };
        let printer = pdf_printer(Paper::A4).unwrap();
        // SAFETY: the printer is open.
        let caps = |what: u32| unsafe { GetDeviceCaps(printer.0, what as i32) as f32 };
        let shape = caps(PHYSICALHEIGHT) / caps(PHYSICALWIDTH);
        assert!((shape - HEIGHT / WIDTH).abs() < 0.01, "it is A4");
        let path = std::env::temp_dir().join("bsip-sheet.pdf");
        let _ = std::fs::remove_file(&path);
        save_pdf(&sheet, &path).unwrap();
        // The printer writes the file a moment later.
        for _ in 0..100 {
            let file = std::fs::read(&path).unwrap_or_default();
            if file.ends_with(b"%%EOF\n") || file.ends_with(b"%%EOF\r\n") {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        panic!("there is no file");
    }
}
