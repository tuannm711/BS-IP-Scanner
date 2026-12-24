//! One file per screen. Each adds its part to [`crate::app::App`].

pub mod changes;
pub mod devices;
pub mod dialogs;
pub mod menu;
pub mod scan;
pub mod settings;
pub mod sites;
pub mod start;

use crate::i18n::tr;
use crate::model::Row;
use crate::icons::Icon;
use crate::theme::{self, pal};
use bsip_core::oui;
use bsip_core::site::Site;
use eframe::egui::{vec2, Color32, Rect, Sense, Ui};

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

/// The maker of the network card. The gateway may use such an address without being a phone.
fn vendor_of(row: &Row, site: Option<&Site>) -> String {
    let is_gateway = site.is_some_and(|s| s.gateway_ip == Some(row.ip));
    let Some(mac) = row.mac else { return tr("Không có MAC", "No MAC address").into() };
    match oui::vendor(mac) {
        Some(vendor) => vendor.into(),
        None if mac.is_randomised() && !is_gateway => tr("MAC ngẫu nhiên", "Random MAC").into(),
        None => tr("Chưa rõ hãng", "Maker not known").into(),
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
