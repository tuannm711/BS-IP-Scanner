//! One file per screen. Each adds its part to [`crate::app::App`].

pub mod about;
pub mod assess;
pub mod changes;
pub mod compare;
pub mod devices;
pub mod dialogs;
pub mod infra;
pub mod menu;
pub mod monitor;
pub mod profiles;
pub mod scan;
pub mod security;
pub mod settings;
pub mod setup;
pub mod sites;
pub mod start;
pub mod tools;
pub mod update;

use crate::i18n::tr;
use crate::model::Row;
use crate::icons::{self, Icon};
use crate::theme::{self, pal, Tone};
use bsip_core::site::Site;
use eframe::egui::{vec2, Color32, CornerRadius, Rect, Sense, Ui};

/// Splits off the panel with the details at the right. It is narrower in a small window.
fn split(rect: Rect) -> (Rect, Rect) {
    let side = if rect.width() < 1000.0 { 300.0 } else { 336.0 };
    let (left, right) = rect.split_left_right_at_x(rect.right() - side);
    (left.with_max_x(left.right() - 16.0), right)
}

/// Splits off a line at the top and leaves a gap below it.
fn line(rect: &mut Rect, height: f32, gap: f32) -> Rect {
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), height));
    rect.min.y += height + gap;
    top
}

/// One line at the bottom of a card. Returns the area above it.
fn foot(ui: &Ui, inner: Rect, text: &str, tone: Tone) -> Rect {
    let (above, bar) = inner.split_top_bottom_at_y(inner.bottom() - 42.0);
    let round = CornerRadius { nw: 0, ne: 0, sw: 13, se: 13 };
    let (bg, fg) = match tone {
        Tone::Neutral => (pal().subtle, pal().text2),
        tone => tone.colors(),
    };
    ui.painter().rect_filled(bar, round, bg);
    let mut at = bar.left_center() + vec2(17.0, 0.0);
    if tone != Tone::Neutral {
        theme::icon(ui.painter(), icons::WARNING, at + vec2(8.0, 0.0), 16.0, fg);
        at.x += 25.0;
    }
    let room = bar.right() - at.x - 14.0;
    let painted = theme::text(ui.painter(), at, room, text, theme::regular(12.5), fg);
    if painted.width() > room - 14.0 {
        ui.interact(bar, ui.id().with(("foot", text)), Sense::hover()).on_hover_text(text);
    }
    above
}

/// A coloured line of two texts at the top of a screen. True when its button is clicked.
fn banner_box(
    ui: &mut Ui,
    rest: &mut Rect,
    (icon, (bg, fg)): (Icon, (Color32, Color32)),
    (title, text): (&str, &str),
    button: Option<theme::Button>,
) -> bool {
    let rect = line(rest, 58.0, 14.0);
    ui.painter().rect_filled(rect, CornerRadius::same(12), bg);
    theme::icon(ui.painter(), icon, rect.left_center() + vec2(25.0, 0.0), 17.0, fg);
    let mut room = rect.width() - 62.0;
    let mut clicked = false;
    if let Some(button) = button {
        theme::at_right(ui, rect.shrink2(vec2(16.0, 0.0)), |ui| {
            clicked = ui.add(button).clicked();
            room = ui.min_rect().left() - rect.left() - 62.0;
        });
    }
    let at = rect.left_center() + vec2(46.0, 0.0);
    theme::text(ui.painter(), at - vec2(0.0, 10.0), room, title, theme::semi(13.5), fg);
    let font = theme::regular(12.5);
    let painted = theme::text(ui.painter(), at + vec2(0.0, 10.0), room, text, font, fg);
    if painted.width() > room - 14.0 {
        ui.interact(painted, ui.id().with(("banner", title)), Sense::hover()).on_hover_text(text);
    }
    clicked
}

/// The title of a screen with some words behind it, and its buttons at the right.
fn title_line(ui: &mut Ui, head: Rect, title: &str, about: &str, buttons: impl FnOnce(&mut Ui)) {
    let mut start = head.right();
    theme::at_right(ui, head, |ui| {
        buttons(ui);
        start = ui.min_rect().left();
    });
    let room = start - head.left() - 16.0;
    let font = theme::bold(25.0);
    let done = theme::text(ui.painter(), head.left_center(), room, title, font, pal().text);
    if done.width() > room - 20.0 {
        ui.interact(done, ui.id().with(title), Sense::hover()).on_hover_text(title);
    }
    let at = head.left_center() + vec2(done.width() + 14.0, 2.0);
    let room = start - at.x - 16.0;
    if room > 60.0 {
        theme::text(ui.painter(), at, room, about, theme::regular(13.0), pal().text2);
    }
}

/// What stands in a card that has nothing to list. True when its button is clicked.
fn empty(
    ui: &mut Ui,
    rect: Rect,
    icon: Option<(Icon, (Color32, Color32))>,
    (title, text): (&str, &str),
    button: Option<theme::Button>,
) -> bool {
    let mut clicked = false;
    let inner = rect.shrink(28.0);
    theme::at(ui, inner.with_max_x(inner.right().min(inner.left() + 520.0)), |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        if let Some((icon, colors)) = icon {
            let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
            theme::icon_tile(ui.painter(), tile, icon, colors);
        }
        theme::label(ui, title, theme::semi(16.0), pal().text);
        theme::label(ui, text, theme::regular(13.5), pal().text2);
        if let Some(button) = button {
            clicked = ui.add(button).clicked();
        }
    });
    clicked
}

/// Shown when a search or a filter leaves no device. True when the user wants all of them back.
fn no_match(ui: &mut Ui, rect: Rect, search: &str) -> bool {
    let title = match search.trim() {
        "" => tr("Không có thiết bị nào khớp bộ lọc", "No device matches the filter").into(),
        text => crate::trf!("Không có thiết bị nào khớp “{}”", "No device matches “{}”", text),
    };
    let text = tr(
        "Thử một phần của IP, tên hoặc MAC, hay bỏ bộ lọc đang chọn.",
        "Try a part of the IP, name or MAC address, or remove the filter.",
    );
    let button = theme::button(theme::Kind::Secondary, tr("Bỏ bộ lọc", "Remove filter"));
    empty(ui, rect, None, (&title, text), Some(button))
}

fn name_of(row: &Row) -> (&str, Color32) {
    match &row.name {
        Some(name) => (name, pal().text),
        None => (tr("Chưa có tên", "No name"), pal().text2),
    }
}

fn vlan_text(site: Option<&Site>, row: &Row) -> Option<String> {
    let vlan = site?.vlan_of(row.ip)?;
    let number = vlan.number;
    Some(trf_vlan(number, &vlan.name))
}

fn trf_vlan(number: u16, name: &str) -> String {
    let source = tr("suy từ dải IP", "from the address");
    match name {
        "" => format!("{number} ({source})"),
        _ => format!("{number} {name} ({source})"),
    }
}
