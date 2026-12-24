//! Creates a site from the network the computer is in. Shown first when there is no site.

use crate::app::{App, Screen};
use crate::i18n::tr;
use crate::network::Connection;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::site::{Range, Site};
use bsip_core::target::{is_internal, parse_targets, MAX_ADDRESSES};
use eframe::egui::{pos2, vec2, CornerRadius, Frame, Margin, Rect, Sense, Ui};

#[derive(Default)]
pub struct StartUi {
    pub name: String,
    pub range: String,
    /// The range is typed instead of taken from the network.
    pub by_hand: bool,
    filled: bool,
}

impl StartUi {
    /// Takes the range from the network, once.
    pub fn fill(&mut self, connections: &[Connection]) {
        if let (false, Some(c)) = (self.filled || self.by_hand, connections.first()) {
            self.filled = true;
            // A very large subnet would be too much for one scan.
            self.range = match 32 - u32::from(c.adapter.prefix) {
                bits if 1usize << bits.min(31) <= MAX_ADDRESSES => c.subnet(),
                _ => {
                    let [a, b, c, _] = c.adapter.ip.octets();
                    format!("{a}.{b}.{c}.0/24")
                }
            };
        }
    }
}

impl App {
    pub fn start_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let all = ui.max_rect();
        let height: f32 = if self.start_ui.by_hand { 548.0 } else { 508.0 };
        let size = vec2(560.0, height.min(all.height()));
        let card = Rect::from_center_size(all.center(), size);
        theme::card_at(ui.painter(), card);
        let inner = card.shrink(32.0);
        let connection = self.connections.as_ref().and_then(|c| c.first()).cloned();
        let reading = self.connections.is_none();
        let targets = parse_targets(&self.start_ui.range, "");
        theme::at(ui, inner, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let (tile, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
            theme::icon_tile(ui.painter(), tile, icons::SCAN, (p.accent_soft, p.accent));
            ui.add_space(8.0);
            let (title, about) = match &connection {
                Some(_) => (
                    tr("Quét mạng bạn đang kết nối", "Scan the network you are in"),
                    tr(
                        "Phần mềm đã tìm thấy mạng này. Đặt tên cho địa điểm rồi quét, thiết bị \
                         sẽ hiện ra trong lúc quét.",
                        "The app found this network. Give the place a name and scan; devices \
                         appear while the scan runs.",
                    ),
                ),
                None if reading => (tr("Đang xem mạng của máy này", "Reading your network"), ""),
                None => (
                    tr("Máy này chưa kết nối mạng", "This computer is not in a network"),
                    tr(
                        "Bạn vẫn có thể tạo địa điểm và quét sau khi cắm mạng.",
                        "You can create the site now and scan when you are connected.",
                    ),
                ),
            };
            theme::label(ui, title, theme::bold(24.0), p.text);
            theme::label(ui, about, theme::regular(13.5), p.text2);
            ui.add_space(4.0);
            if let Some(c) = &connection {
                let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
                frame.inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let a = &c.adapter;
                    theme::fact(ui, tr("Card mạng", "Adapter"), &a.name, false);
                    theme::fact(ui, tr("Máy này", "This computer"), &a.ip.to_string(), true);
                    let gateway = match a.gateway {
                        Some(ip) => ip.to_string(),
                        None => tr("Không có", "None").into(),
                    };
                    theme::fact(ui, "Gateway", &gateway, true);
                    if !self.start_ui.by_hand {
                        let count = targets.as_ref().map_or(0, Vec::len);
                        let range = &self.start_ui.range;
                        let text = trf!("{}, {} địa chỉ", "{}, {} addresses", range, count);
                        theme::fact(ui, tr("Dải sẽ quét", "To scan"), &text, true);
                    }
                });
                ui.add_space(4.0);
            }
            let width = ui.available_width();
            if self.start_ui.by_hand || connection.is_none() && !reading {
                theme::field_label(ui, tr("Dải cần quét", "Range to scan"));
                let hint = "192.168.1.0/24";
                ui.add(theme::code_input(&mut self.start_ui.range, hint, width));
            }
            theme::field_label(ui, tr("Tên địa điểm", "Name of the site"));
            let hint = tr("Ví dụ: Văn phòng chính", "For example: Head office");
            ui.add(theme::input(&mut self.start_ui.name, hint, width));
        });

        let row = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 62.0), inner.max);
        let problem = match &targets {
            Err(_) if self.start_ui.range.trim().is_empty() => None,
            Err(e) => Some(super::scan::explain(e)),
            Ok(list) => list.iter().find(|ip| !is_internal(**ip)).map(|ip| {
                trf!(
                    "{} là địa chỉ ngoài internet. Phần mềm chỉ quét mạng nội bộ.",
                    "{} is on the internet. Only internal networks are scanned.",
                    ip
                )
            }),
        };
        let name = self.start_ui.name.trim().to_string();
        let ready = !name.is_empty() && targets.is_ok() && problem.is_none();
        theme::at(ui, row, |ui| {
            ui.horizontal(|ui| {
                if !self.sites.is_empty() {
                    let cancel = theme::button(Kind::Secondary, tr("Huỷ", "Cancel"));
                    if ui.add(cancel).clicked() {
                        self.go(Screen::Sites);
                    }
                }
                if connection.is_some() {
                    let label = match self.start_ui.by_hand {
                        true => tr("Dùng dải của mạng này", "Use this network"),
                        false => tr("Nhập dải khác", "Type another range"),
                    };
                    if ui.add(theme::button(Kind::Secondary, label)).clicked() {
                        self.start_ui.by_hand ^= true;
                        self.start_ui.filled = false;
                        self.start_ui.fill(self.connections.as_deref().unwrap_or_default());
                    }
                }
                let label = tr("Tạo địa điểm và quét", "Create the site and scan");
                let button = theme::button(Kind::Primary, label).icon(icons::SCAN);
                let create = ui.add_enabled(ready, button.width(ui.available_width()));
                if create.clicked() {
                    let include = self.start_ui.range.trim().to_string();
                    let gateway = connection.as_ref().and_then(|c| c.adapter.gateway);
                    self.worker.save_site(Site {
                        name,
                        gateway_ip: gateway,
                        gateway_mac: connection.as_ref().and_then(|c| c.gateway_mac),
                        ranges: vec![Range { include, exclude: String::new() }],
                        ..Site::default()
                    });
                }
            });
            ui.add_space(4.0);
            let quiet = tr(
                "Chỉ quét những mạng bạn được phép quản lý.",
                "Scan only networks you are allowed to manage.",
            );
            let (text, color) = match &problem {
                Some(text) => (text.as_str(), Tone::Bad.colors().1),
                None => (quiet, p.text2),
            };
            theme::label(ui, text, theme::regular(12.5), color);
        });
    }
}
