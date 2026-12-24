//! The list of the network devices: which were read, and what they say about themselves.

use super::chart::block;
use super::{asks, vlan_list, View};
use crate::app::{App, Dialog, Then};
use crate::i18n::{count, how_long, now, tr, when};
use crate::icons;
use crate::infra::Infra;
use crate::reading::Fault;
use crate::screens::about::{kind_icon, kind_name};
use crate::screens::{empty, foot, split};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::trf;
use bsip_core::export::Table;
use bsip_core::infra::map::{passes, How, Node};
use eframe::egui::{self, vec2, CornerRadius, Rect, Ui};

/// Whether a device can be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Contact {
    Good,
    Failed(Option<Fault>),
    /// It has an access and was not asked yet.
    Waiting,
    /// Nobody said how to ask it.
    Unset,
}

pub fn state(infra: &Infra, device: i64) -> Contact {
    match infra.uses.iter().find(|u| u.device == device) {
        None => Contact::Unset,
        Some(u) if u.tried == 0 => Contact::Waiting,
        Some(u) if u.trouble.is_empty() => Contact::Good,
        Some(u) => Contact::Failed(Fault::of(&u.trouble)),
    }
}

fn state_text(state: Contact) -> (&'static str, Tone) {
    match state {
        Contact::Good => (tr("Đọc được", "Read"), Tone::Good),
        Contact::Failed(_) => (tr("Không trả lời", "Failed"), Tone::Bad),
        Contact::Waiting => (tr("Chưa đọc", "Not read yet"), Tone::Neutral),
        Contact::Unset => (tr("Chưa thiết lập", "Not set up"), Tone::Neutral),
    }
}

/// Maker and model in one line, without saying the maker twice.
pub fn model_text(infra: &Infra, device: i64) -> String {
    let Some(about) = infra.reading(device).map(|r| &r.about) else { return String::new() };
    match about.model.starts_with(&about.maker) {
        true => about.model.clone(),
        false => format!("{} {}", about.maker, about.model).trim().to_string(),
    }
}

/// What a device says about itself and how it is connected.
pub fn facts(ui: &mut Ui, infra: &Infra, device: i64) {
    if let Some(saved) = infra.saved(device) {
        let about = &saved.reading.about;
        block(ui, tr("Thiết bị tự khai", "It says about itself"), |ui| {
            let mut one = |name, value: &str, code| {
                if !value.is_empty() {
                    theme::fact(ui, name, value, code);
                }
            };
            one(tr("Hãng", "Maker"), &about.maker, false);
            one("Model", &about.model, false);
            one(tr("Số serial", "Serial number"), &about.serial, true);
            one(tr("Phần mềm", "Firmware"), &about.firmware, false);
            if about.uptime > 0 {
                // From the time of the reading until now it may have been turned off.
                one(tr("Chạy được", "Running for"), &how_long(about.uptime), false);
            }
            one(tr("Nơi đặt", "Location"), &about.place, false);
            one(tr("Liên hệ", "Contact"), &about.contact, false);
            if let Some((used, most)) = about.power {
                let text = trf!("{} W trên {} W", "{} W of {} W", used, most);
                one(tr("Cấp nguồn PoE", "Power (PoE)"), &text, false);
            }
            one(tr("Đọc lúc", "Read at"), &when(saved.time, now()), false);
        });
    }
    let node = Node::Device(device);
    let up = infra.map.links.iter().find(|l| l.lower.node == node);
    let down = infra.map.links.iter().filter(|l| l.upper.node == node).count();
    let reading = infra.reading(device);
    if up.is_none() && down == 0 && reading.is_none() {
        return;
    }
    block(ui, tr("Kết nối", "Connections"), |ui| {
        if let Some(link) = up {
            let name = infra.name(link.upper.node);
            let port = match (link.upper.node, link.upper.port) {
                (Node::Device(gear), Some(port)) => infra.port_short((gear, port)),
                _ => link.upper.label.clone(),
            };
            let mut text = match port.as_str() {
                "" => name,
                port => trf!("{}, cổng {}", "{}, port {}", name, port),
            };
            if link.how == How::Hand {
                text += tr(" (bạn ghi)", " (written by you)");
            }
            theme::fact(ui, tr("Lên trên", "Upwards"), &text, false);
        }
        if down > 0 {
            theme::fact(ui, tr("Xuống dưới", "Downwards"), &down.to_string(), false);
        }
        let Some(reading) = reading else { return };
        if let Some((used, all)) = infra.port_count(device) {
            let text = trf!("{} trên {}", "{} of {}", used, all);
            theme::fact(ui, tr("Cổng dùng", "Ports in use"), &text, false);
        }
        let vlans: Vec<u16> = reading.vlans.keys().copied().collect();
        if !vlans.is_empty() {
            theme::fact(ui, "VLAN", &vlan_list(&vlans), false);
        }
        let bad = infra.looks.iter().filter(|(at, (_, f))| at.0 == device && !f.is_empty());
        let text = match bad.count() {
            0 => tr("Không có", "None").to_string(),
            n => count(n, "cổng", "port", "ports"),
        };
        theme::fact(ui, tr("Cần xem", "Need a look"), &text, false);
    });
}

impl App {
    /// The devices that pass packets on, and all others that are asked.
    pub(super) fn gear_rows(&self) -> Vec<i64> {
        let infra = &self.data.infra;
        let is_one = |id: i64, kind| {
            passes(kind) || infra.saved(id).is_some() || infra.uses.iter().any(|u| u.device == id)
        };
        let mut all: Vec<_> = infra.known.iter().filter(|k| is_one(k.id, k.kind)).collect();
        all.sort_by_key(|k| k.ip);
        all.into_iter().map(|k| k.id).collect()
    }

    pub(super) fn infra_gears(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let end = self.infra_head(ui, &mut rest);
        let infra = self.data.infra.clone();
        let rows = self.gear_rows();
        let mut export = false;
        theme::at_right(ui, end, |ui| {
            let label = tr("Xuất Excel", "Export to Excel");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting && !rows.is_empty(), button).clicked();
        });
        if export {
            self.export(gear_table(&infra, &rows));
        }
        let (left, right) = split(rest);
        let inner = theme::card_at(ui.painter(), left);
        let note = tr(
            "Chỉ hỏi những thiết bị bạn đã chỉ cách đọc. Không thử mật khẩu, không ghi gì vào \
             thiết bị.",
            "Only devices with an access are asked. No passwords are tried, nothing is written.",
        );
        let body = foot(ui, inner, note, Tone::Neutral);
        if rows.is_empty() {
            let texts = (
                tr("Chưa có thiết bị mạng nào", "No network devices yet"),
                tr(
                    "Quét mạng trước. Router, switch và điểm Wi-Fi sẽ hiện ở đây.",
                    "Scan the network first. Routers, switches and access points appear here.",
                ),
            );
            empty(ui, body, None, texts, None);
            theme::card_at(ui.painter(), right);
            return;
        }
        let chosen = self.infra_ui.gear.filter(|id| rows.contains(id)).unwrap_or(rows[0]);
        let narrow = left.width() < 700.0;
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Thiết bị", "Device"), 130.0, 1.0),
            column(tr("Model, số serial", "Model, serial number"), 130.0, 1.2),
            column(tr("Phần mềm", "Firmware"), if narrow { 64.0 } else { 84.0 }, 0.3),
            column(tr("Cổng dùng", "Ports in use"), 84.0, 0.2),
            column(tr("Đọc SNMP", "SNMP"), 104.0, 0.0),
        ];
        let paint = |row: &mut theme::RowUi, i: usize| {
            let id = rows[i];
            let known = infra.known(id);
            let kind = known.and_then(|k| k.kind);
            let (at, width) = row.cell(0);
            let painter = row.ui.painter();
            theme::icon(painter, kind_icon(kind), at + vec2(8.0, 0.0), 16.0, p.text2);
            let two = |at: egui::Pos2, width: f32, above: &str, below: &str, code: bool| {
                let shift = if below.is_empty() { 0.0 } else { 9.0 };
                let font = theme::semi(13.0);
                theme::text(painter, at - vec2(0.0, shift), width, above, font, p.text);
                let font = if code { theme::mono(11.5) } else { theme::regular(12.0) };
                theme::text(painter, at + vec2(0.0, shift), width, below, font, p.text2);
            };
            let ip = known.map(|k| k.ip.to_string()).unwrap_or_default();
            two(at + vec2(26.0, 0.0), width - 26.0, &infra.device_name(id), &ip, true);
            let (at, width) = row.cell(1);
            let about = infra.reading(id).map(|r| r.about.clone()).unwrap_or_default();
            let model = model_text(&infra, id);
            let model = if model.is_empty() { kind.map_or("–", kind_name) } else { &model };
            two(at, width, model, &about.serial, true);
            let firmware = if about.firmware.is_empty() { "–" } else { &about.firmware };
            row.text(2, firmware, theme::regular(13.0), p.text);
            let (at, width) = row.cell(3);
            match infra.port_count(id) {
                Some((used, all)) if all > 0 => {
                    let text = trf!("{} trên {}", "{} of {}", used, all);
                    let painter = row.ui.painter();
                    let font = theme::regular(13.0);
                    theme::text(painter, at - vec2(0.0, 7.0), width, &text, font, p.text);
                    let size = vec2(width.min(84.0), 4.0);
                    let bar = Rect::from_min_size(at + vec2(0.0, 7.0), size);
                    let round = CornerRadius::same(2);
                    painter.rect_filled(bar, round, p.border);
                    let part = size.x * used as f32 / all as f32;
                    let full = Rect::from_min_size(bar.min, vec2(part, size.y));
                    painter.rect_filled(full, round, p.accent);
                }
                _ => row.text(3, "–", theme::regular(13.0), p.text2),
            }
            let (label, tone) = state_text(state(&infra, id));
            row.badge(4, label, tone);
        };
        let table = ("gears", &columns[..], rows.len(), 52.0);
        let clicked =
            theme::table(ui, body, table, |i| rows[i], |i| rows[i] == chosen, paint, |_, _| {});
        if let Some(i) = clicked {
            self.infra_ui.gear = Some(rows[i]);
        }
        self.gear_panel(ui, right, &infra, chosen);
    }

    fn gear_panel(&mut self, ui: &mut Ui, rect: Rect, infra: &Infra, id: i64) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink(18.0);
        let foot = inner.with_min_y(inner.bottom() - theme::CONTROL_H);
        inner.max.y = foot.top() - 10.0;
        let how = state(infra, id);
        let known = infra.known(id);
        theme::page(ui, inner, "gear-panel", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let ip = known.map(|k| k.ip.to_string()).unwrap_or_default();
            let icon = kind_icon(known.and_then(|k| k.kind));
            let violet = (p.accent_soft, p.accent);
            super::chart::title(ui, icon, violet, &infra.device_name(id), &ip);
            match how {
                Contact::Good => {}
                Contact::Failed(fault) => {
                    let title = tr("Lần cuối không đọc được", "It could not be read last time");
                    let why = fault.map_or("", Fault::text);
                    super::chart::warn(ui, title, why);
                }
                Contact::Waiting | Contact::Unset => {
                    let text = match how {
                        Contact::Waiting => tr(
                            "Đã có cách đọc nhưng chưa hỏi lần nào.",
                            "It has an access, and was never asked.",
                        ),
                        _ => tr(
                            "Chưa có cách đọc SNMP cho thiết bị này, nên phần mềm không hỏi nó.",
                            "It has no SNMP access, so the app does not ask it.",
                        ),
                    };
                    let look = Some(icons::KEY);
                    crate::screens::scan::hint_box(ui, Tone::Neutral, look, text);
                }
            }
            facts(ui, infra, id);
        });
        let can_see = infra.saved(id).is_some();
        let (label, icon) = match (can_see, how) {
            (true, _) => (tr("Xem các cổng", "Show its ports"), icons::SOCKET),
            (_, Contact::Unset) => (tr("Thêm cách đọc", "Add an access"), icons::KEY),
            _ => (tr("Thử đọc", "Try to read it"), icons::REFRESH),
        };
        let button = theme::button(Kind::Primary, label).icon(icon).width(foot.width());
        let free = can_see || !self.is_asking();
        let clicked = theme::at(ui, foot, |ui| ui.add_enabled(free, button).clicked());
        if !clicked {
            return;
        }
        match (can_see, how) {
            (true, _) => self.attempt(Then::Infra(View::Switch(id, None))),
            (_, Contact::Unset) => {
                let mut form = asks::Form::new(self);
                form.devices = vec![id];
                self.dialog = Some(Dialog::Access(Box::new(form)));
            }
            _ => self.ask_switches(Some(vec![id])),
        }
    }
}

pub fn gear_table(infra: &Infra, rows: &[i64]) -> Table {
    let head = [
        tr("Thiết bị", "Device"),
        tr("Địa chỉ IP", "IP address"),
        tr("Loại", "Type"),
        tr("Hãng", "Maker"),
        "Model",
        tr("Số serial", "Serial number"),
        tr("Phần mềm", "Firmware"),
        tr("Nơi đặt", "Location"),
        tr("Cổng dùng", "Ports in use"),
        tr("Tổng số cổng", "Ports"),
        tr("Nối lên", "Connected to"),
        tr("Đọc SNMP", "SNMP"),
        tr("Đọc lúc", "Read at"),
    ];
    let line = |id: &i64| {
        let known = infra.known(*id);
        let about = infra.reading(*id).map(|r| r.about.clone()).unwrap_or_default();
        let count = infra.port_count(*id);
        let up = infra.map.links.iter().find(|l| l.lower.node == Node::Device(*id));
        let time = infra.saved(*id).map(|s| crate::i18n::date_time(s.time));
        vec![
            infra.device_name(*id),
            known.map(|k| k.ip.to_string()).unwrap_or_default(),
            known.and_then(|k| k.kind).map(kind_name).unwrap_or_default().to_string(),
            about.maker,
            about.model,
            about.serial,
            about.firmware,
            about.place,
            count.map(|c| c.0.to_string()).unwrap_or_default(),
            count.map(|c| c.1.to_string()).unwrap_or_default(),
            up.map(|l| infra.name(l.upper.node)).unwrap_or_default(),
            state_text(state(infra, *id)).0.to_string(),
            time.unwrap_or_default(),
        ]
    };
    Table {
        name: tr("Thiết bị mạng", "Network devices").into(),
        head: head.map(String::from).to_vec(),
        rows: rows.iter().map(line).collect(),
    }
}
