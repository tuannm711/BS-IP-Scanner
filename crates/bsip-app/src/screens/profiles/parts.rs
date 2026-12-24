//! What the tabs and the questions of the profiles are made of.

use super::Act;
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::screens::about::{kind_icon, kind_name};
use crate::theme::{self, pal, Kind, MenuItem};
use crate::trf;
use bsip_core::identify::Kind as IdKind;
use bsip_core::profile::Secret;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Id, Margin, Pos2, Rect, Response, Sense,
    Stroke, StrokeKind, Ui,
};
use std::time::{Duration, Instant};

/// A shown password hides itself again after this time.
const SHOW: Duration = Duration::from_secs(30);
/// Always as long, so that it does not tell the length.
const DOTS: &str = "••••••••••••";

#[derive(Clone)]
struct ShownUntil(Instant);

/// Forgets which passwords are shown, and what the text fields remember for "undo".
pub fn forget(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove_by_type::<ShownUntil>();
        d.remove_by_type::<egui::text_edit::TextEditState>();
    });
}

fn is_shown(ui: &Ui, id: Id) -> bool {
    let until = ui.data(|d| d.get_temp::<ShownUntil>(id));
    let left = until.map(|t| t.0.saturating_duration_since(Instant::now()));
    let left = left.filter(|t| !t.is_zero());
    if let Some(left) = left {
        ui.ctx().request_repaint_after(left);
    }
    left.is_some()
}

/// The eye that shows or hides a password.
fn eye(ui: &mut Ui, center: Pos2, id: Id) {
    let shown = is_shown(ui, id);
    let (icon, hint) = match shown {
        true => (icons::EYE_OFF, tr("Ẩn mật khẩu", "Hide the password")),
        false => (icons::EYE, tr("Hiện mật khẩu", "Show the password")),
    };
    if theme::icon_button(ui, center, id.with("eye"), icon, hint).clicked() {
        let until = Instant::now() + if shown { Duration::ZERO } else { SHOW };
        ui.data_mut(|d| d.insert_temp(id, ShownUntil(until)));
    }
}

pub fn missing() -> &'static str {
    tr("Chưa có", "None")
}

/// A saved password in a cell: dots, an eye and a button that copies it. `name` says what it is
/// for, such as `mật khẩu Wi-Fi MinhPhat`.
pub fn secret_at(
    ui: &mut Ui,
    (at, width): (Pos2, f32),
    id: Id,
    name: &str,
    secret: &Secret,
    acts: &mut Vec<Act>,
) {
    let p = pal();
    if secret.is_empty() {
        theme::text(ui.painter(), at, width, missing(), theme::regular(13.0), p.text3);
        return;
    }
    let shown = is_shown(ui, id);
    let (text, font) = match shown {
        true => (secret.as_str(), theme::mono(12.5)),
        false => (DOTS, theme::regular(13.0)),
    };
    let room = width - 54.0;
    let painted = theme::text(ui.painter(), at, room, text, font, p.text);
    if shown && painted.width() > room - 8.0 {
        let rect = Rect::from_center_size(painted.center(), vec2(room, 24.0));
        ui.interact(rect, id.with("long"), Sense::hover()).on_hover_text(secret.as_str());
    }
    eye(ui, at + vec2(width - 38.0, 0.0), id);
    let hint = tr("Chép mật khẩu", "Copy the password");
    let copy = at + vec2(width - 12.0, 0.0);
    if theme::icon_button(ui, copy, id.with("copy"), icons::COPY, hint).clicked() {
        acts.push(Act::CopySecret(secret.clone(), name.into()));
    }
}

/// A saved password in a box, with its name above.
pub fn secret_box(
    ui: &mut Ui,
    label: &str,
    (id, name): (Id, &str),
    secret: &Secret,
    width: f32,
    acts: &mut Vec<Act>,
) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let size = vec2(width, 16.0);
        let (above, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = above.left_center();
        theme::text(ui.painter(), at, width, label, theme::semi(12.0), pal().text2);
        let size = vec2(width, theme::CONTROL_H);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let edge = Stroke::new(1.0_f32, pal().border);
        let round = CornerRadius::same(6);
        ui.painter().rect(rect, round, pal().surface, edge, StrokeKind::Inside);
        let at = rect.left_center() + vec2(10.0, 0.0);
        secret_at(ui, (at, width - 14.0), id, name, secret, acts);
    });
}

/// A password that the user types.
pub fn secret_field(ui: &mut Ui, label: &str, value: &mut Secret, width: f32) -> Response {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if !label.is_empty() {
            theme::field_label(ui, label);
        }
        let id = ui.id().with(("secret", label));
        let shown = is_shown(ui, id);
        let response = ui.add(theme::secret_input(value, width, !shown).id(id.with("text")));
        let at = (response.rect + theme::SECRET_PAD).right_center() - vec2(18.0, 0.0);
        eye(ui, at, id);
        response
    })
    .inner
}

/// The master password, which gets the keyboard when nothing else has it.
pub fn master_field(ui: &mut Ui, label: &str, value: &mut Secret, wrong: bool) {
    let width = ui.available_width();
    let response = secret_field(ui, label, value, width);
    if wrong {
        let (edge, round) = (Stroke::new(1.0_f32, theme::Tone::Bad.colors().1), 6);
        let round = CornerRadius::same(round);
        let rect = response.rect + theme::SECRET_PAD;
        ui.painter().rect_stroke(rect, round, edge, StrokeKind::Inside);
    }
    if ui.memory(|m| m.focused().is_none()) {
        response.request_focus();
    }
}

pub fn field(ui: &mut Ui, label: &str, value: &mut String, width: f32, code: bool) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        if !label.is_empty() {
            theme::field_label(ui, label);
        }
        let input = if code { theme::code_input } else { theme::input };
        ui.add(input(value, "", width));
    });
}

/// Name, value, and whether it is something like an address.
pub type Field<'a> = (&'a str, &'a mut String, bool);

/// The width of each part when a line is divided.
pub fn share(ui: &Ui, count: usize) -> f32 {
    (ui.available_width() - 12.0 * (count as f32 - 1.0)) / count as f32
}

/// Fields beside each other, as many in a line as `columns`.
pub fn fields(ui: &mut Ui, columns: usize, list: &mut [Field]) {
    let width = share(ui, columns);
    for line in list.chunks_mut(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (label, value, code) in line {
                field(ui, label, value, width, *code);
            }
        });
        ui.add_space(4.0);
    }
}

/// The same places as [`fields`], to read and to copy from.
pub fn values(ui: &mut Ui, columns: usize, list: &[(&str, &str, bool)], acts: &mut Vec<Act>) {
    let p = pal();
    let width = share(ui, columns);
    for line in list.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            for (label, value, code) in line {
                let (rect, response) = ui.allocate_exact_size(vec2(width, 42.0), Sense::hover());
                let at = rect.left_top() + vec2(0.0, 9.0);
                theme::text(ui.painter(), at, width, label, theme::semi(12.0), p.text2);
                let at = rect.left_top() + vec2(0.0, 30.0);
                if value.trim().is_empty() {
                    let font = theme::regular(13.0);
                    theme::text(ui.painter(), at, width, missing(), font, p.text3);
                    continue;
                }
                let font = if *code { theme::mono(12.5) } else { theme::regular(13.5) };
                let room = width - 28.0;
                let painted = theme::text(ui.painter(), at, room, value, font, p.text);
                if painted.width() > room - 12.0 {
                    response.on_hover_text(*value);
                }
                copy_at(ui, pos2(painted.right() + 16.0, at.y), label, value, acts);
            }
        });
        ui.add_space(4.0);
    }
}

/// The button that copies a value that is no password.
pub fn copy_at(ui: &mut Ui, at: Pos2, salt: &str, value: &str, acts: &mut Vec<Act>) {
    let id = ui.id().with(("copy", salt, value));
    let hint = trf!("Chép {}", "Copy {}", value);
    if theme::icon_button(ui, at, id, icons::COPY, &hint).clicked() {
        acts.push(Act::Copy(value.into()));
    }
}

/// A line "name, value", with a button that copies the value.
pub fn fact(ui: &mut Ui, name: &str, value: &str, code: bool, acts: &mut Vec<Act>) {
    if value.trim().is_empty() {
        return;
    }
    let right = ui.max_rect().right();
    let at = theme::fact_with(ui, name, value, code, 28.0);
    copy_at(ui, pos2(right - 12.0, at.y), name, value, acts);
}

/// A quiet box around some lines.
pub fn subtle(ui: &mut Ui, width: f32, title: &str, add: impl FnOnce(&mut Ui)) {
    let frame = Frame::new().fill(pal().subtle).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(width - 28.0);
        ui.vertical(|ui| {
            if !title.is_empty() {
                theme::label(ui, title, theme::semi(13.5), pal().text);
            }
            add(ui);
        });
    });
}

/// A title above a part, with a button at the right. True when the button is clicked.
pub fn heading(ui: &mut Ui, title: &str, button: Option<&str>) -> bool {
    let size = vec2(ui.available_width(), theme::CONTROL_H);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center();
    theme::text(ui.painter(), at, size.x - 150.0, title, theme::semi(14.0), pal().text);
    let Some(label) = button else { return false };
    theme::at_right(ui, rect, |ui| {
        ui.add(theme::button(Kind::Soft, label).icon(icons::ADD)).clicked()
    })
}

/// A table that is as high as its rows. `columns` are titles and shares of the width; `paint`
/// gets the left middle and the width of every cell. Returns the row that was clicked.
pub fn list(
    ui: &mut Ui,
    id: &str,
    columns: &[(&str, f32)],
    (rows, height): (usize, f32),
    chosen: Option<usize>,
    mut paint: impl FnMut(&mut Ui, usize, &[(Pos2, f32)]),
) -> Option<usize> {
    const HEAD: f32 = 34.0;
    let p = pal();
    let size = vec2(ui.available_width(), HEAD + height * rows as f32);
    let (all, _) = ui.allocate_exact_size(size, Sense::hover());
    let sum: f32 = columns.iter().map(|c| c.1).sum();
    let room = all.width() - 28.0 - 12.0 * (columns.len() as f32 - 1.0);
    let cells = |y: f32| -> Vec<(Pos2, f32)> {
        let mut x = all.left() + 14.0;
        let cell = |c: &(&str, f32)| {
            let width = room * c.1 / sum;
            let at = pos2(x, y);
            x += width + 12.0;
            (at, width)
        };
        columns.iter().map(cell).collect()
    };
    let head = Rect::from_min_size(all.min, vec2(all.width(), HEAD));
    let round = CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 };
    ui.painter().rect_filled(head, round, p.subtle);
    for ((at, width), (title, _)) in cells(head.center().y).into_iter().zip(columns) {
        let title = title.to_uppercase();
        theme::text(ui.painter(), at, width, &title, theme::semi(11.0), p.text3);
    }
    let mut clicked = None;
    for i in 0..rows {
        let top = head.bottom() + height * i as f32;
        let row = Rect::from_min_size(pos2(all.left(), top), vec2(all.width(), height));
        if chosen.is_some() {
            let response = ui.interact(row, ui.id().with((id, i)), Sense::click());
            let fill = match (chosen == Some(i), response.hovered()) {
                (true, _) => p.accent_soft,
                (false, true) => p.subtle,
                _ => Color32::TRANSPARENT,
            };
            ui.painter().rect_filled(row.shrink2(vec2(1.0, 0.5)), CornerRadius::ZERO, fill);
            if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                clicked = Some(i);
            }
        }
        ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0_f32, p.border_soft));
        paint(ui, i, &cells(row.center().y));
    }
    let edge = Stroke::new(1.0_f32, p.border);
    ui.painter().rect_stroke(all, CornerRadius::same(10), edge, StrokeKind::Inside);
    clicked
}

/// Text in a cell, or "none" in grey.
pub fn cell(ui: &Ui, (at, width): (Pos2, f32), text: &str, font: egui::FontId, color: Color32) {
    let (text, font, color) = match text.trim() {
        "" => (missing(), theme::regular(13.0), pal().text3),
        _ => (text, font, color),
    };
    theme::text(ui.painter(), at, width, text, font, color);
}

/// The head of a question: icon, title and one sentence.
pub fn head(ui: &mut Ui, icon: Icon, colors: (Color32, Color32), title: &str, about: &str) {
    ui.horizontal_top(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        theme::icon_tile(ui.painter(), tile, icon, colors);
        ui.add_space(8.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.add_space(1.0);
            theme::label(ui, title, theme::semi(16.5), pal().text);
            theme::label(ui, about, theme::regular(13.5), pal().text2);
        });
    });
}

/// The type of a device. The profile keeps its code.
pub fn kind_field(ui: &mut Ui, id: Id, width: f32, code: &mut String) {
    let now = IdKind::from_code(code);
    let none = tr("Chưa chọn", "Not chosen");
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, tr("Loại", "Type"));
        let id = format!("kind{id:?}");
        theme::select_menu(ui, &id, width, now.map_or(none, kind_name), |ui| {
            let all = std::iter::once(None).chain(IdKind::all().map(Some));
            for kind in all {
                let label = kind.map_or(none, kind_name);
                let item = MenuItem::new(kind_icon(kind), label, "");
                if ui.add(MenuItem { on: kind == now, ..item }).clicked() {
                    *code = kind.map_or("", IdKind::code).into();
                }
            }
        });
    });
}

/// A choice from a list, with its name above.
pub fn select<T: PartialEq + Copy>(
    ui: &mut Ui,
    (label, id): (&str, &str),
    width: f32,
    value: &mut T,
    items: &[(T, String)],
) -> bool {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, label);
        let picked = theme::select(ui, id, width, *value, items).filter(|v| v != value);
        picked.map(|v| *value = v).is_some()
    })
    .inner
}

/// Two parts beside each other, or below each other in a narrow window.
pub fn pair(
    ui: &mut Ui,
    first: impl FnOnce(&mut Ui, f32),
    second: impl FnOnce(&mut Ui, f32),
) {
    let full = ui.available_width();
    if full < 600.0 {
        first(ui, full);
        second(ui, full);
        return;
    }
    let half = share(ui, 2);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        ui.vertical(|ui| {
            ui.set_width(half);
            first(ui, half);
        });
        ui.vertical(|ui| {
            ui.set_width(half);
            second(ui, half);
        });
    });
}

/// The bin at the end of a line of fields.
pub fn remove(ui: &mut Ui, salt: u64, below_label: bool) -> bool {
    let (rect, _) = ui.allocate_exact_size(vec2(26.0, theme::CONTROL_H), Sense::hover());
    let down = if below_label { 21.0 } else { 0.0 };
    let id = ui.id().with(("remove", salt));
    let hint = tr("Bỏ mục này", "Remove");
    theme::icon_button(ui, rect.center() + vec2(0.0, down), id, icons::TRASH, hint).clicked()
}
