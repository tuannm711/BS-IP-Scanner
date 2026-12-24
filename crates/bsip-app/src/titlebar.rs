//! The window has no Windows frame, so moving, resizing and the three buttons are done here.
//! Windows still treats it as a normal window: snapping, Win+arrows and Alt+Space work.

use crate::i18n::tr;
use crate::theme::pal;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, Id, Order, Painter, Pos2, Rect,
    ResizeDirection, Sense, Stroke, StrokeKind, ViewportCommand,
};
use std::sync::atomic::{AtomicBool, Ordering};

/// The bar at the top, which also holds the site.
pub const HEIGHT: f32 = 64.0;
/// Room for the three buttons at its right end.
pub const BUTTONS_W: f32 = 132.0;
const BUTTON: egui::Vec2 = vec2(36.0, 32.0);
/// How far from the edge of the window the pointer resizes it, and the same near a corner.
const EDGE: f32 = 5.0;
const CORNER: f32 = 14.0;

/// Windows 11 draws the border, the shadow and the round corners.
static SYSTEM_BORDER: AtomicBool = AtomicBool::new(false);

fn maximized(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.viewport().maximized.unwrap_or(false))
}

/// Makes an area move the window, like a title bar.
pub fn drag_area(ctx: &egui::Context, r: &egui::Response) {
    if r.double_clicked() {
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized(ctx)));
    } else if r.drag_started_by(egui::PointerButton::Primary) {
        // A press on the edge is already resizing the window.
        let origin = ctx.input(|i| i.pointer.press_origin());
        let edge = origin.is_some_and(|p| resize_direction(ctx.screen_rect(), p).is_some());
        if maximized(ctx) || !edge {
            ctx.send_viewport_cmd(ViewportCommand::StartDrag);
        }
    }
}

/// The window buttons. They live above everything, dialogs included. While a dialog is open the
/// bar below it is dead, so then this layer also moves the window.
pub fn controls(ctx: &egui::Context, dialog_open: bool) {
    let p = pal();
    let screen = ctx.screen_rect();
    let layer = egui::Area::new(Id::new("window-controls")).order(Order::Tooltip);
    let layer = layer.fixed_pos(Pos2::ZERO).constrain(false).fade_in(false);
    layer.show(ctx, |ui| {
        if dialog_open {
            let bar = Rect::from_min_size(Pos2::ZERO, vec2(screen.width(), HEIGHT));
            let bar = ui.interact(bar, Id::new("window-bar"), Sense::click_and_drag());
            drag_area(ctx, &bar);
        }
        let max = maximized(ctx);
        let resize = if max { tr("Khôi phục", "Restore") } else { tr("Phóng to", "Maximize") };
        let buttons = [
            (tr("Đóng", "Close"), ViewportCommand::Close),
            (resize, ViewportCommand::Maximized(!max)),
            (tr("Thu nhỏ", "Minimize"), ViewportCommand::Minimized(true)),
        ];
        for (i, (name, command)) in buttons.into_iter().enumerate() {
            let rect = button_rect(screen, i);
            let r = ui.interact(rect, Id::new(("window-button", i)), Sense::click());
            r.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, name));
            let (bg, fg) = match (r.hovered(), i) {
                (true, 0) => (Color32::from_rgb(0xE8, 0x11, 0x23), Color32::WHITE),
                (true, _) => (p.hover, p.text),
                _ => (Color32::TRANSPARENT, p.text2),
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
            glyph(ui.painter(), i, max, rect.center(), fg);
            if r.clicked() {
                ctx.send_viewport_cmd(command);
            }
        }
        if !max && !SYSTEM_BORDER.load(Ordering::Relaxed) {
            let line = Stroke::new(1.0_f32, p.border_strong);
            let painter = ui.painter().with_clip_rect(screen);
            painter.rect_stroke(screen, CornerRadius::ZERO, line, StrokeKind::Inside);
        }
    });
}

fn button_rect(screen: Rect, i: usize) -> Rect {
    let x = screen.right() - 12.0 - BUTTON.x * (i + 1) as f32;
    Rect::from_min_size(pos2(x, (HEIGHT - BUTTON.y) / 2.0), BUTTON)
}

fn glyph(painter: &Painter, i: usize, max: bool, c: Pos2, color: Color32) {
    let line = Stroke::new(1.2_f32, color);
    let square = |c: Pos2, size| Rect::from_center_size(c, vec2(size, size));
    match i {
        0 => {
            painter.line_segment([c + vec2(-4.5, -4.5), c + vec2(4.5, 4.5)], line);
            painter.line_segment([c + vec2(-4.5, 4.5), c + vec2(4.5, -4.5)], line);
        }
        1 if max => {
            painter.rect_stroke(square(c + vec2(-1.5, 1.5), 8.0), 1.0, line, StrokeKind::Middle);
            let corner = [vec2(-2.5, -4.5), vec2(4.5, -4.5), vec2(4.5, 2.5)].map(|v| c + v);
            painter.line(corner.to_vec(), line);
        }
        1 => {
            painter.rect_stroke(square(c, 9.0), 1.0, line, StrokeKind::Middle);
        }
        _ => {
            painter.line_segment([c - vec2(5.0, 0.0), c + vec2(5.0, 0.0)], line);
        }
    }
}

fn resize_direction(window: Rect, at: Pos2) -> Option<ResizeDirection> {
    if !window.contains(at) {
        return None;
    }
    let (l, r) = (at.x - window.left(), window.right() - at.x);
    let (t, b) = (at.y - window.top(), window.bottom() - at.y);
    if l.min(r).min(t).min(b) > EDGE {
        return None;
    }
    use ResizeDirection as D;
    Some(match (t <= CORNER, b <= CORNER, l <= CORNER, r <= CORNER) {
        (true, _, true, _) => D::NorthWest,
        (true, _, _, true) => D::NorthEast,
        (_, true, true, _) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        _ if t <= EDGE => D::North,
        _ if b <= EDGE => D::South,
        _ if l <= EDGE => D::West,
        _ => D::East,
    })
}

/// Lets the user resize the window by its edges. Call it last in the frame, so that its cursor
/// wins.
pub fn resize_edges(ctx: &egui::Context) {
    if maximized(ctx) {
        return;
    }
    let pointer = ctx.input(|i| i.pointer.latest_pos());
    let Some(d) = pointer.and_then(|p| resize_direction(ctx.screen_rect(), p)) else { return };
    // Not while something else is being dragged past the edge.
    if ctx.input(|i| i.pointer.any_down() && !i.pointer.any_pressed()) {
        return;
    }
    use ResizeDirection as D;
    ctx.set_cursor_icon(match d {
        D::North | D::South => CursorIcon::ResizeVertical,
        D::East | D::West => CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
    });
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(d));
    }
}

/// Asks Windows 11 for the round corners and the shadow it gives to framed windows.
#[cfg(windows)]
pub fn round_corners(cc: &eframe::CreationContext<'_>) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::{
        DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
    };
    let handle = cc.window_handle().map(|h| h.as_raw());
    let Ok(RawWindowHandle::Win32(h)) = handle else { return };
    let round = DWMWCP_ROUND;
    // SAFETY: the handle belongs to the window being created, and the value is a
    // DWM_WINDOW_CORNER_PREFERENCE of the size passed. Windows 10 returns an error.
    let result = unsafe {
        DwmSetWindowAttribute(
            h.hwnd.get() as _,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&raw const round).cast(),
            size_of_val(&round) as u32,
        )
    };
    SYSTEM_BORDER.store(result >= 0, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme;
    use eframe::egui::{Event, Modifiers, PointerButton, RawInput};

    const SCREEN: Rect = Rect { min: Pos2::ZERO, max: pos2(1100.0, 680.0) };

    fn click(at: Pos2, dialog: bool) -> Vec<ViewportCommand> {
        let ctx = egui::Context::default();
        theme::install_fonts(&ctx);
        let modifiers = Modifiers::default();
        let button = PointerButton::Primary;
        let press = |pressed| Event::PointerButton { pos: at, button, pressed, modifiers };
        let moved = Event::PointerMoved(at);
        let frames = [vec![], vec![], vec![moved], vec![press(true)], vec![press(false)], vec![]];
        let mut out = vec![];
        for events in frames {
            let raw = RawInput { screen_rect: Some(SCREEN), events, ..Default::default() };
            let output = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |_| {});
                if dialog {
                    egui::Modal::new(Id::new("dialog")).show(ctx, |ui| ui.label("?"));
                }
                controls(ctx, dialog);
                resize_edges(ctx);
            });
            out.extend(output.viewport_output.into_values().flat_map(|v| v.commands));
        }
        out
    }

    #[test]
    fn the_buttons_work_even_behind_a_dialog() {
        for dialog in [false, true] {
            let at = |i| button_rect(SCREEN, i).center();
            assert_eq!(click(at(0), dialog), [ViewportCommand::Close]);
            assert_eq!(click(at(1), dialog), [ViewportCommand::Maximized(true)]);
            assert_eq!(click(at(2), dialog), [ViewportCommand::Minimized(true)]);
        }
    }

    #[test]
    fn edges_resize_and_the_inside_does_not() {
        use ResizeDirection as D;
        let d = |x, y| resize_direction(SCREEN, pos2(x, y));
        assert_eq!(d(2.0, 300.0), Some(D::West));
        assert_eq!(d(1098.0, 300.0), Some(D::East));
        assert_eq!(d(500.0, 1.0), Some(D::North));
        assert_eq!(d(1090.0, 678.0), Some(D::SouthEast));
        assert_eq!(d(500.0, 16.0), None);
        assert_eq!(click(pos2(2.0, 300.0), false), [ViewportCommand::BeginResize(D::West)]);
    }
}
