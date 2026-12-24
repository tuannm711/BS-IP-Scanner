//! The Sites screen: ranges, VLANs and how the app recognises each place.

use super::line;
use crate::app::{App, Dialog, Screen, Then};
use crate::i18n::{now, tr, when};
use crate::network::presence;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::mac::Mac;
use bsip_core::site::{Presence, Site};
use bsip_core::target::parse_targets;
use eframe::egui::{self, vec2, CornerRadius, Rect, Sense, Stroke, StrokeKind, Ui};
use std::net::Ipv4Addr;

/// The ranges as one text, for the field on the Scan screen.
pub fn range_text(site: &Site) -> String {
    let ranges: Vec<_> = site.ranges.iter().map(|r| r.include.trim()).collect();
    ranges.join(", ")
}

/// Ranges and gateway in one line.
pub fn about(site: &Site) -> String {
    let mut text = range_text(site);
    if let Some(ip) = site.gateway_ip {
        text += &format!(" · gateway {ip}");
    }
    text
}

/// A site while it is edited.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub site: Site,
    pub gateway_ip: String,
    pub gateway_mac: String,
}

impl Draft {
    pub fn of(site: &Site) -> Self {
        Self {
            site: site.clone(),
            gateway_ip: site.gateway_ip.map(|ip| ip.to_string()).unwrap_or_default(),
            gateway_mac: site.gateway_mac.map(|m| m.to_string()).unwrap_or_default(),
        }
    }

    pub fn read(&self) -> Result<Site, &'static str> {
        let (ip, mac) = (self.gateway_ip.trim(), self.gateway_mac.trim());
        let gateway_ip = match ip {
            "" => None,
            _ => match ip.parse::<Ipv4Addr>() {
                Ok(ip) => Some(ip),
                Err(_) => return Err(tr("IP gateway chưa đúng.", "The gateway IP is wrong.")),
            },
        };
        let gateway_mac = match mac {
            "" => None,
            _ => match mac.parse::<Mac>() {
                Ok(mac) => Some(mac),
                Err(()) => return Err(tr("MAC gateway chưa đúng.", "The gateway MAC is wrong.")),
            },
        };
        let name = self.site.name.trim().to_string();
        if name.is_empty() {
            return Err(tr("Địa điểm cần có tên.", "The site needs a name."));
        }
        Ok(Site { name, gateway_ip, gateway_mac, ..self.site.clone() })
    }
}

#[derive(Default)]
pub struct SitesUi {
    pub draft: Option<Draft>,
}

impl App {
    pub fn sites_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let title = tr("Địa điểm", "Sites");
        theme::at(ui, head, |ui| theme::title(ui, title));
        let x = theme::width_of(ui, title, theme::bold(25.0)) + 14.0;
        let about = tr(
            "Mỗi nơi có danh sách thiết bị riêng, kể cả khi trùng dải IP",
            "Each place has its own devices, even when addresses are the same",
        );
        let at = head.left_center() + vec2(x, 2.0);
        theme::text(ui.painter(), at, 480.0, about, theme::regular(13.0), p.text2);
        theme::at_right(ui, head, |ui| {
            let add = theme::button(Kind::Primary, tr("Thêm địa điểm", "Add a site"));
            if ui.add(add.icon(icons::ADD)).clicked() {
                self.attempt(Then::Go(Screen::Start));
            }
        });
        let width = if rest.width() < 1000.0 { 260.0 } else { 320.0 };
        let (left, right) = rest.split_left_right_at_x(rest.left() + width);
        self.site_cards(ui, left);
        let mut right = right.with_min_x(right.left() + 16.0);
        let card = line(&mut right, 66.0, 12.0);
        self.site_profile(ui, card);
        self.site_form(ui, right);
    }

    fn site_cards(&mut self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        let mut chosen = None;
        theme::page(ui, rect, "sites", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            for site in &self.sites {
                let size = vec2(ui.available_width(), 90.0);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                let on = site.id == self.settings.site;
                let (fill, edge) = match on {
                    true => (p.accent_soft, p.accent),
                    false if response.hovered() => (p.subtle, p.accent),
                    false => (p.surface, p.border),
                };
                let painter = ui.painter();
                let round = CornerRadius::same(14);
                let edge = Stroke::new(1.0_f32, edge);
                painter.rect(rect, round, fill, edge, StrokeKind::Inside);
                let all = self.connections.as_deref().unwrap_or_default();
                let here = presence(site, all) == Presence::Here;
                let width = rect.width() - 32.0;
                let label = tr("Đang kết nối", "You are here");
                let badge = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
                let at = rect.min + vec2(16.0, 24.0);
                let room = if here { width - badge - 8.0 } else { width };
                let color = if on { p.accent_dark } else { p.text };
                theme::text(painter, at, room, &site.name, theme::semi(14.0), color);
                if here {
                    let at = at + vec2(width - badge, 0.0);
                    theme::badge_at(painter, at, badge, label, Tone::Good);
                }
                let at = at + vec2(0.0, 22.0);
                theme::text(painter, at, width, &range_text(site), theme::mono(11.5), p.text2);
                let n = self.numbers.get(&site.id).copied().unwrap_or_default();
                let text = match n.last_scan {
                    Some(time) => trf!(
                        "{} thiết bị, quét {}",
                        "{} devices, scanned {}",
                        n.devices,
                        when(time, now()).to_lowercase()
                    ),
                    None => tr("Chưa quét lần nào", "Not scanned yet").into(),
                };
                let at = at + vec2(0.0, 21.0);
                theme::text(painter, at, width, &text, theme::regular(12.5), p.text2);
                if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() && !on {
                    chosen = Some(site.id);
                }
            }
        });
        if let Some(id) = chosen {
            self.attempt(Then::Site(id));
        }
    }

    fn site_form(&mut self, ui: &mut Ui, rect: Rect) {
        theme::card_at(ui.painter(), rect);
        let Some(site) = self.site().cloned() else { return };
        let saved = Draft::of(&site);
        let mut draft = self.sites_ui.draft.take().unwrap_or_else(|| saved.clone());
        let mut inner = rect.shrink(18.0);
        let foot = inner.with_min_y(inner.bottom() - theme::CONTROL_H);
        inner.max.y = foot.top() - 12.0;
        let mut dialog = None;
        theme::page(ui, inner, "site", |ui| {
            let width = ui.available_width();
            let field = |ui: &mut Ui, label: &str, value: &mut String, width: f32, code| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    theme::field_label(ui, label);
                    let input = if code { theme::code_input } else { theme::input };
                    ui.add(input(value, "", width));
                });
            };
            ui.horizontal(|ui| {
                let w = (width - 8.0) / 3.0;
                let label = tr("Tên địa điểm", "Name");
                field(ui, label, &mut draft.site.name, w, false);
                field(ui, tr("Ghi chú", "Notes"), &mut draft.site.notes, w * 2.0, false);
            });
            ui.add_space(10.0);
            let title = tr("Dải địa chỉ cần quét", "Ranges");
            if heading(ui, title, icons::ADD, tr("Thêm dải", "Add a range"), true) {
                dialog = Some(Dialog::Range { index: None, range: Default::default() });
            }
            let head = [tr("Dải", "Range"), tr("Bỏ qua", "Skip"), tr("Số địa chỉ", "Size")];
            let ranges = &draft.site.ranges;
            let rows: Vec<_> = ranges
                .iter()
                .map(|r| {
                    let count = parse_targets(&r.include, &r.exclude).map_or(0, |t| t.len());
                    let skip = match r.exclude.trim() {
                        "" => tr("Không có", "Nothing"),
                        text => text,
                    };
                    vec![r.include.clone(), skip.to_string(), count.to_string()]
                })
                .collect();
            let shares = [(0.35, 'm'), (0.45, 'r'), (0.2, 'm')];
            if rows.is_empty() {
                theme::note(ui, tr("Chưa có dải nào để quét.", "There is no range to scan."));
            } else if let Some(i) = grid(ui, "ranges", &head, &shares, &rows) {
                let range = ranges[i].clone();
                dialog = Some(Dialog::Range { index: Some(i), range });
            }
            ui.add_space(10.0);
            if heading(ui, "VLAN", icons::ADD, tr("Thêm VLAN", "Add a VLAN"), true) {
                let number = String::new();
                dialog = Some(Dialog::Vlan { index: None, number, vlan: Default::default() });
            }
            let vlans = &draft.site.vlans;
            if vlans.is_empty() {
                let text = tr("Chưa khai báo VLAN nào.", "No VLAN is described yet.");
                theme::note(ui, text);
            } else {
                let (number, name) = (tr("Số", "No."), tr("Tên", "Name"));
                let head = [number, name, tr("Dải", "Range"), tr("Dùng cho", "Used for")];
                let rows: Vec<_> = vlans
                    .iter()
                    .map(|v| {
                        let number = v.number.to_string();
                        vec![number, v.name.clone(), v.subnet.clone(), v.purpose.clone()]
                    })
                    .collect();
                let shares = [(0.1, 'm'), (0.24, 's'), (0.3, 'm'), (0.36, 'r')];
                if let Some(i) = grid(ui, "vlans", &head, &shares, &rows) {
                    let vlan = vlans[i].clone();
                    let number = vlan.number.to_string();
                    dialog = Some(Dialog::Vlan { index: Some(i), number, vlan });
                }
            }
            ui.add_space(10.0);
            let all = self.connections.as_deref().unwrap_or_default();
            let now = all.first().and_then(|c| Some((c.adapter.gateway?, c.gateway_mac?)));
            let title = tr("Dấu nhận biết địa điểm", "How the app knows this place");
            let label = tr("Lấy từ mạng hiện tại", "Take from this network");
            let clicked = heading(ui, title, icons::REFRESH, label, now.is_some());
            if let (true, Some((ip, mac))) = (clicked, now) {
                draft.gateway_ip = ip.to_string();
                draft.gateway_mac = mac.to_string();
            }
            ui.horizontal(|ui| {
                field(ui, tr("IP gateway", "Gateway IP"), &mut draft.gateway_ip, 200.0, true);
                let label = tr("MAC gateway", "Gateway MAC");
                field(ui, label, &mut draft.gateway_mac, 200.0, true);
            });
            ui.add_space(2.0);
            let text = tr(
                "Phần mềm so gateway này trước khi quét, để thiết bị của hai nơi không lẫn \
                 vào nhau.",
                "The app compares this gateway before a scan, so that the devices of two \
                 places never mix.",
            );
            theme::note(ui, text);
        });
        let (changed, read) = (draft != saved, draft.read());
        let delete = theme::button(Kind::Danger, tr("Xoá địa điểm", "Delete site"));
        let delete_w = delete.natural_width(ui);
        theme::at(ui, foot.with_max_x(foot.left() + delete_w), |ui| {
            let busy = self.is_scanning_here();
            let r = ui.add_enabled(!busy, delete);
            if r.clicked() {
                dialog = Some(Dialog::DeleteSite { site: site.id, typed: String::new() });
            }
            r.on_disabled_hover_text(tr("Địa điểm này đang được quét.", "A scan is running here."));
        });
        if let Err(e) = &read {
            let color = Tone::Bad.colors().1;
            let at = foot.left_center() + vec2(delete_w + 14.0, 0.0);
            theme::text(ui.painter(), at, 300.0, e, theme::semi(13.0), color);
        }
        let mut discard = false;
        theme::at_right(ui, foot, |ui| {
            let save = theme::button(Kind::Primary, tr("Lưu", "Save"));
            if ui.add_enabled(changed && read.is_ok(), save).clicked() {
                if let Ok(site) = &read {
                    self.worker.save_site(site.clone());
                }
            }
            let button = theme::button(Kind::Secondary, tr("Bỏ thay đổi", "Discard"));
            discard = ui.add_enabled(changed, button).clicked();
        });
        self.sites_ui.draft = (changed && !discard).then_some(draft);
        if dialog.is_some() {
            self.dialog = dialog;
        }
    }
}

/// A small table with a frame. Every column has a share of the width and a font: `m` monospace,
/// `s` semibold, `r` regular.
/// Returns the row that is clicked.
fn grid(
    ui: &mut Ui,
    id: &str,
    head: &[&str],
    columns: &[(f32, char)],
    rows: &[Vec<String>],
) -> Option<usize> {
    let p = pal();
    let size = vec2(ui.available_width(), 36.0 + 38.0 * rows.len() as f32);
    let (mut rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut clicked = None;
    let painter = ui.painter();
    let round = CornerRadius::same(10);
    let edge = Stroke::new(1.0_f32, p.border);
    let top = Rect::from_min_size(rect.min, vec2(rect.width(), 36.0));
    painter.rect_filled(top, CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, p.subtle);
    painter.rect_stroke(rect, round, edge, StrokeKind::Inside);
    let paint = |row: Rect, i: usize, text: &str, font, color| {
        let before: f32 = columns[..i].iter().map(|c| c.0).sum();
        let x = before * (row.width() - 28.0) + 14.0;
        let width = columns[i].0 * (row.width() - 28.0) - 10.0;
        theme::text(painter, row.left_center() + vec2(x, 0.0), width, text, font, color);
    };
    let row = line(&mut rect, 36.0, 0.0);
    for (i, title) in head.iter().enumerate() {
        paint(row, i, &title.to_uppercase(), theme::semi(11.0), p.text3);
    }
    for (n, values) in rows.iter().enumerate() {
        let row = line(&mut rect, 38.0, 0.0);
        let response = ui.interact(row, ui.id().with((id, n)), Sense::click());
        if response.hovered() {
            painter.rect_filled(row.shrink(1.0), CornerRadius::same(8), p.subtle);
        }
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            clicked = Some(n);
        }
        painter.hline(row.x_range(), row.top(), Stroke::new(1.0_f32, p.border_soft));
        for (i, value) in values.iter().enumerate() {
            let (font, color) = match columns[i].1 {
                'm' => (theme::mono(12.5), p.text),
                's' => (theme::semi(13.0), p.text),
                _ => (theme::regular(13.0), p.text2),
            };
            paint(row, i, value, font, color);
        }
    }
    clicked
}

/// The name of a part of the form with a button at the right end. True when it is clicked.
fn heading(ui: &mut Ui, title: &str, icon: icons::Icon, label: &str, enabled: bool) -> bool {
    let size = vec2(ui.available_width(), theme::CONTROL_H);
    let (row, _) = ui.allocate_exact_size(size, Sense::hover());
    theme::text(ui.painter(), row.left_center(), 260.0, title, theme::semi(14.0), pal().text);
    let mut clicked = false;
    theme::at_right(ui, row, |ui| {
        let button = theme::button(Kind::Soft, label).icon(icon);
        clicked = ui.add_enabled(enabled, button).clicked();
    });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_draft_checks_name_and_gateway() {
        let site = Site {
            name: "Kho".into(),
            gateway_ip: Some([10, 10, 0, 1].into()),
            gateway_mac: Some(Mac([0, 0x1D, 0xAA, 1, 2, 3])),
            ..Site::default()
        };
        let draft = Draft::of(&site);
        assert_eq!(draft.read(), Ok(site.clone()));
        let mut typed = draft.clone();
        typed.gateway_mac = "00-1d-aa-01-02-03".into();
        assert_eq!(typed.read(), Ok(site));
        for broken in [
            Draft { gateway_ip: "10.10.0".into(), ..draft.clone() },
            Draft { gateway_mac: "00:1D".into(), ..draft.clone() },
            Draft { site: Site::default(), ..draft },
        ] {
            assert!(broken.read().is_err());
        }
    }
}
