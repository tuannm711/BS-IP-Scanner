//! The Devices screen: everything ever seen at the site, and what the user knows about it.

use super::about::{self, confidence_name, kind_icon, kind_name, kind_text, vendor_text};
use super::infra::asks::Joint;
use super::infra::chart::{place_card, Wish};
use super::monitor::View;
use super::{line, menu, name_of, no_match, split};
use crate::app::{App, Dialog, Then};
use crate::i18n::{date, now, tr, when_short};
use crate::model::Row;
use crate::theme::{self, pal, Basis, Column, Kind, MenuItem, Tone};
use crate::{icons, trf};
use bsip_core::device::{Details, State};
use bsip_core::identify::{Confidence, Kind as IdKind};
use bsip_core::infra::map::Node;
use bsip_core::monitor::incident::Kind as Lasting;
use bsip_core::monitor::{Goal, Hours, MAX_WATCHED};
use eframe::egui::{self, pos2, vec2, CornerRadius, Frame, Margin, Rect, Sense, Ui};
use std::collections::HashSet;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Online,
    Offline,
    Unknown,
}

impl Filter {
    fn takes(self, row: &Row) -> bool {
        match self {
            Filter::All => true,
            Filter::Online => row.online,
            Filter::Offline => !row.online,
            Filter::Unknown => row.state == State::Unknown,
        }
    }
}

/// The details as text, while they are typed.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Form {
    pub name: String,
    pub kind: Option<IdKind>,
    pub location: String,
    pub owner: String,
    pub vlans: String,
    pub fixed_ip: String,
    pub notes: String,
}

impl Form {
    pub fn of(d: &Details) -> Self {
        let vlans: Vec<_> = d.allowed_vlans.iter().map(u16::to_string).collect();
        Self {
            name: d.name.clone(),
            kind: d.kind,
            location: d.location.clone(),
            owner: d.owner.clone(),
            vlans: vlans.join(", "),
            fixed_ip: d.fixed_ip.map(|ip| ip.to_string()).unwrap_or_default(),
            notes: d.notes.clone(),
        }
    }

    /// The details, or what is wrong with the VLANs and the address.
    pub fn read(&self) -> Result<Details, &'static str> {
        let mut allowed_vlans = vec![];
        for part in self.vlans.split([',', ';', ' ']).filter(|t| !t.is_empty()) {
            match part.parse::<u16>() {
                Ok(n @ 1..=4094) => allowed_vlans.push(n),
                _ => return Err(tr("VLAN là số từ 1 đến 4094.", "A VLAN is a number to 4094.")),
            }
        }
        allowed_vlans.sort_unstable();
        allowed_vlans.dedup();
        let fixed_ip = match self.fixed_ip.trim() {
            "" => None,
            text => Some(text.parse().map_err(|_| {
                tr("IP cố định chưa đúng.", "The fixed IP is not an address.")
            })?),
        };
        Ok(Details {
            name: self.name.trim().into(),
            kind: self.kind,
            owner: self.owner.trim().into(),
            location: self.location.trim().into(),
            notes: self.notes.trim().into(),
            allowed_vlans,
            fixed_ip,
        })
    }
}

#[derive(Default)]
pub struct DevicesUi {
    pub filter: Filter,
    pub search: String,
    pub checked: HashSet<i64>,
    pub selected: Option<i64>,
    /// What was typed for a device and is not saved yet.
    pub form: Option<(i64, Form)>,
}

impl App {
    pub fn devices_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let title = tr("Thiết bị", "Devices");
        theme::at(ui, head, |ui| theme::title(ui, title));
        let x = theme::width_of(ui, title, theme::bold(25.0)) + 14.0;
        let about = tr("Mọi thiết bị từng thấy ở địa điểm này", "Every device seen at this site");
        let at = head.left_center() + vec2(x, 2.0);
        theme::text(ui.painter(), at, 500.0, about, theme::regular(13.0), p.text2);
        let label = tr("Xuất Excel", "Export");
        let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
        let free = !self.exporting && !self.data.devices.is_empty();
        let export = theme::at_right(ui, head, |ui| ui.add_enabled(free, button));
        let export = export.on_hover_text(tr(
            "Lưu danh sách đang hiện thành tệp Excel hoặc CSV",
            "Save this list as an Excel or CSV file",
        ));
        let (left, right) = split(rest);
        self.device_list(ui, left, export.clicked());
        self.device_form(ui, right);
    }

    fn device_list(&mut self, ui: &mut Ui, mut rect: Rect, export: bool) {
        let p = pal();
        let known = || self.rows.iter().filter(|r| r.device.is_some());
        let count = |f: Filter| known().filter(|r| f.takes(r)).count();
        let chips = [
            (Filter::All, tr("Tất cả", "All"), count(Filter::All)),
            (Filter::Online, tr("Đang bật", "Online"), count(Filter::Online)),
            (Filter::Offline, tr("Đang tắt", "Offline"), count(Filter::Offline)),
            (Filter::Unknown, tr("Chưa xác định", "Unknown"), count(Filter::Unknown)),
        ];
        let tools = line(&mut rect, theme::CONTROL_H, 12.0);
        let mut chosen = self.devices_ui.filter;
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(tools), |ui| {
            ui.horizontal(|ui| {
                for (f, label, n) in chips {
                    if theme::chip(ui, label, Some(n), chosen == f).clicked() {
                        chosen = f;
                    }
                }
                let hint = tr("Tìm IP, tên, MAC, hãng", "Find IP, name, MAC, maker");
                let width = ui.available_width();
                ui.add(theme::input(&mut self.devices_ui.search, hint, width));
            });
        });
        self.devices_ui.filter = chosen;
        let mut shown: Vec<&Row> =
            known().filter(|r| chosen.takes(r) && r.matches(&self.devices_ui.search)).collect();
        // What waits for a decision comes first.
        shown.sort_by_key(|r| (r.state == State::Approved, r.state == State::NotAllowed, r.ip));
        let table = export.then(|| self.device_table(tr("Thiết bị", "Devices"), &shown));

        let inner = theme::card_at(ui.painter(), rect);
        let mut body = inner;
        let checked = self.devices_ui.checked.len();
        body.max.y -= if checked > 0 { 56.0 } else { theme::TABLE_FOOT };
        let wide = rect.width() > 700.0;
        let column = |title, min, share| Column { title, min, share };
        let mut columns = vec![
            column("", 18.0, 0.0),
            column(tr("Địa chỉ IP", "Address"), 112.0, 0.0),
            column(tr("Tên", "Name"), 100.0, 1.2),
        ];
        if wide {
            columns.push(column(tr("Loại", "Type"), 146.0, 0.4));
        }
        columns.push(column(tr("Lần cuối", "Last seen"), 74.0, 0.1));
        columns.push(column(tr("Trạng thái", "State"), 138.0, 0.0));
        let last = columns.len() - 1;
        let now = now();
        let selected = self.devices_ui.selected;
        let is_selected = |i: usize| shown[i].device == selected;
        let key = |i: usize| (shown[i].device, shown[i].ip);
        let tested = self.settings.port_list();
        let mut action = None;
        let menu = |ui: &mut Ui, i: usize| {
            if let Some(what) = menu::show(ui, shown[i], &tested) {
                action = Some((what, shown[i].clone()));
            }
        };
        let list = ("devices", &columns[..], shown.len(), theme::ROW_H);
        let ticks = &mut self.devices_ui.checked;
        let paint = |ui: &mut theme::RowUi, i: usize| {
            let row = shown[i];
            let id = row.device.unwrap_or_default();
            let (at, _) = ui.cell(0);
            let square = Rect::from_center_size(at + vec2(9.0, 0.0), vec2(26.0, 32.0));
            let mut on = ticks.contains(&id);
            let salt = ui.ui.id().with(("tick", id, row.ip));
            if theme::check_at(ui.ui, square, salt, &mut on).changed() {
                if on {
                    ticks.insert(id);
                } else {
                    ticks.remove(&id);
                }
            }
            ui.text(1, &row.ip.to_string(), theme::mono(12.5), p.text);
            let (name, color) = name_of(row);
            ui.text(2, name, theme::semi(13.0), color);
            if wide {
                ui.kind(3, kind_icon(row.kind()), &row.kind_text(), row.basis());
            }
            let seen = match row.online {
                true => tr("Đang bật", "Online").to_string(),
                false => when_short(row.last_seen, now),
            };
            ui.text(last - 1, &seen, theme::regular(13.0), p.text2);
            let (label, tone) = theme::state_badge(row.state);
            ui.badge(last, label, tone);
        };
        let clicked = theme::table(ui, body, list, key, is_selected, paint, menu);
        // The box in the head ticks what the filter and the search leave.
        let ids: Vec<i64> = shown.iter().filter_map(|r| r.device).collect();
        let mut all = !ids.is_empty() && ids.iter().all(|id| ticks.contains(id));
        let square = theme::head_tick(body);
        let r = theme::check_at(ui, square, ui.id().with("tick-all"), &mut all);
        if r.changed() {
            match all {
                true => ticks.extend(&ids),
                false => ids.iter().for_each(|id| {
                    ticks.remove(id);
                }),
            }
        }
        r.on_hover_text(tr("Chọn tất cả trong danh sách", "Choose all in the list"));
        let below = body.with_min_y(body.top() + theme::HEAD_H);
        let loaded = self.data.site == self.settings.site;
        let clear = shown.is_empty() && loaded && no_match(ui, below, &self.devices_ui.search);
        let clicked = clicked.map(|i| shown[i].device).filter(|id| *id != selected);
        if clear {
            self.devices_ui.filter = Filter::All;
            self.devices_ui.search.clear();
        }
        if checked > 0 {
            let bar = Rect::from_min_max(pos2(inner.left(), body.bottom()), inner.max);
            self.bulk_bar(ui, bar, checked);
        }
        if let Some(id) = clicked {
            self.attempt(Then::Device(id));
        }
        if let Some((what, row)) = action {
            self.device_action(ui, what, &row);
        }
        if let Some(table) = table {
            self.export(table);
        }
    }

    fn bulk_bar(&mut self, ui: &mut Ui, bar: Rect, checked: usize) {
        let p = pal();
        let round = CornerRadius { nw: 0, ne: 0, sw: 13, se: 13 };
        ui.painter().rect_filled(bar, round, p.accent_soft);
        let text = trf!("Đã chọn {} thiết bị", "{} devices chosen", checked);
        let at = bar.left_center() + vec2(14.0, 0.0);
        theme::text(ui.painter(), at, 200.0, &text, theme::semi(13.0), p.accent_dark);
        let (mut target, mut again) = (None, false);
        theme::at_right(ui, bar.shrink2(vec2(14.0, 0.0)), |ui| {
            let label = trf!("Duyệt {} thiết bị", "Approve {}", checked);
            if ui.add(theme::button(Kind::Primary, &label).icon(icons::CHECK)).clicked() {
                target = Some(State::Approved);
            }
            let label = tr("Không cho phép", "Refuse");
            if ui.add(theme::button(Kind::Danger, label).icon(icons::BLOCK)).clicked() {
                target = Some(State::NotAllowed);
            }
            let label = tr("Nhận diện lại", "Identify again");
            let button = theme::button(Kind::Secondary, label).icon(icons::REFRESH);
            let free = !self.identifying && self.running.is_none();
            again = ui.add_enabled(free, button).clicked();
        });
        if again {
            let devices = self.devices_ui.checked.clone();
            self.identify_again(&devices);
        }
        if let Some(state) = target {
            let devices = self.devices_ui.checked.drain().collect();
            self.worker.set_state(self.settings.site, devices, state);
        }
    }

    fn device_form(&mut self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let mut inner = rect.shrink(18.0);
        let selected = self.devices_ui.selected;
        let row = self.rows.iter().find(|r| r.device.is_some() && r.device == selected).cloned();
        let device = self.data.devices.iter().find(|d| Some(d.id) == selected).cloned();
        let (Some(row), Some(device)) = (row, device) else {
            let text = tr(
                "Chọn một thiết bị để xem và ghi thông tin.",
                "Choose a device to see it and to add what you know.",
            );
            let font = theme::regular(13.0);
            let galley = ui.painter().layout(text.into(), font, p.text2, inner.width() - 20.0);
            ui.painter().galley(inner.center() - galley.size() / 2.0, galley, p.text2);
            return;
        };
        let foot = Rect::from_min_max(pos2(inner.left(), inner.bottom() - 82.0), inner.max);
        inner.max.y = foot.top() - 8.0;
        let vendor = vendor_text(&row, self.site());
        let saved = Form::of(&device.details);
        let typed = self.devices_ui.form.take().filter(|(id, _)| *id == device.id);
        let mut form = typed.map_or_else(|| saved.clone(), |(_, form)| form);

        let mut watch = None;
        let mut wish = None;
        let mut danger = None;
        theme::page(ui, inner, "form", |ui| {
            let width = ui.available_width();
            let (label, tone) = theme::state_badge(row.state);
            let (head, _) = ui.allocate_exact_size(vec2(width, 44.0), Sense::hover());
            let tile = Rect::from_min_size(head.min, vec2(44.0, 44.0));
            let kind = row.identity.kind.as_ref();
            theme::icon_tile(ui.painter(), tile, kind_icon(row.kind()), tone.colors());
            let at = tile.right_center() + vec2(12.0, -10.0);
            let name = name_of(&row).0;
            theme::text(ui.painter(), at, width - 58.0, name, theme::semi(16.0), p.text);
            let at = at + vec2(0.0, 21.0);
            let ip = row.ip.to_string();
            theme::text(ui.painter(), at, 120.0, &ip, theme::mono(12.5), p.text2);
            let badge_w = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
            let at = pos2(head.right() - badge_w, at.y);
            theme::badge_at(ui.painter(), at, badge_w, label, tone);
            ui.add_space(4.0);
            let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
            frame.inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let size = vec2(ui.available_width(), 24.0);
                let (head, _) = ui.allocate_exact_size(size, Sense::hover());
                let title = tr("Phần mềm nhận ra", "What the app found");
                let at = head.left_center();
                theme::text(ui.painter(), at, size.x, title, theme::semi(12.5), p.text);
                if let Some(kind) = kind {
                    let words = confidence_name(kind.confidence);
                    let x = head.right() - theme::sureness_width(ui, words);
                    let basis = Basis::Found(kind.confidence);
                    theme::sureness(ui, pos2(x, at.y), basis, words);
                }
                theme::fact(ui, tr("Loại", "Type"), &kind_text(&row.identity), false);
                theme::fact(ui, tr("Hãng", "Maker"), &vendor, false);
                if let Some(model) = &row.identity.model {
                    theme::fact(ui, "Model", &about::found_text(model), false);
                }
                if let Some(system) = &row.identity.system {
                    let text = about::system_text(system);
                    theme::fact(ui, tr("Hệ điều hành", "System"), &text, false);
                }
                if let Some(clue) = row.identity.reasons().first() {
                    let source = about::source_name(clue.field);
                    theme::fact(ui, tr("Nguồn", "Source"), source, false);
                }
                if let Some(mac) = row.mac {
                    theme::fact(ui, "MAC", &mac.to_string(), true);
                }
                if let Some(name) = &device.network_name {
                    theme::fact(ui, tr("Tên trên mạng", "Network name"), name, false);
                }
            });
            ui.add_space(4.0);
            if self.is_watched() {
                watch = self.watch_card(ui, device.id);
                ui.add_space(4.0);
            }
            wish = place_card(ui, &self.data.infra, device.id);
            if !self.data.infra.is_empty() {
                ui.add_space(4.0);
            }
            danger = self.security_card(ui, device.id);
            if self.data.shield.checked.contains_key(&device.id) {
                ui.add_space(4.0);
            }
            let title = tr("Thông tin bạn ghi", "What you know");
            theme::label(ui, title, theme::semi(14.0), p.text);
            let field = |ui: &mut Ui, label: &str, value: &mut String, width: f32| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    theme::field_label(ui, label);
                    ui.add(theme::input(value, "", width));
                });
            };
            field(ui, tr("Tên hiển thị", "Name to show"), &mut form.name, width);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                theme::field_label(ui, tr("Loại", "Type"));
                kind_field(ui, width, &mut form.kind, &row);
            });
            field(ui, tr("Vị trí", "Place"), &mut form.location, width);
            field(ui, tr("Người phụ trách", "Who looks after it"), &mut form.owner, width);
            ui.horizontal(|ui| {
                let half = (width - 8.0) / 2.0;
                field(ui, tr("VLAN được phép", "Allowed VLANs"), &mut form.vlans, half);
                field(ui, tr("IP cố định", "Fixed IP"), &mut form.fixed_ip, half);
            });
            field(ui, tr("Ghi chú", "Notes"), &mut form.notes, width);
        });

        let (changed, details) = (form != saved, form.read());
        let (mut save, mut discard) = (false, false);
        theme::at(ui, foot, |ui| {
            let seen = date(device.first_seen);
            let (text, color) = match &details {
                Err(e) => (e.to_string(), Tone::Bad.colors().1),
                Ok(_) => (
                    trf!(
                        "Thấy lần đầu {}. Lần quét sau không ghi đè thông tin bạn nhập.",
                        "First seen {}. A scan never changes what you type.",
                        seen
                    ),
                    p.text2,
                ),
            };
            theme::label(ui, &text, theme::regular(12.0), color);
        });
        let buttons = foot.with_min_y(foot.bottom() - theme::CONTROL_H);
        theme::at(ui, buttons, |ui| {
            ui.horizontal(|ui| {
                let half = (buttons.width() - 8.0) / 2.0;
                let button = theme::button(Kind::Secondary, tr("Bỏ thay đổi", "Discard"));
                discard = ui.add_enabled(changed, button.width(half)).clicked();
                let button = theme::button(Kind::Primary, tr("Lưu", "Save")).width(half);
                save = ui.add_enabled(changed && details.is_ok(), button).clicked();
            });
        });
        self.devices_ui.form = (changed && !discard).then_some((device.id, form));
        match wish {
            Some(Wish::Port(at)) => self.show_port(at),
            Some(Wish::Write) => {
                let joint = Joint::new(Some(Node::Device(device.id)));
                self.dialog = Some(Dialog::Record(joint));
            }
            Some(Wish::Forget(record)) => {
                self.worker.delete_record(self.settings.site, record);
            }
            None => {}
        }
        if let Some(wish) = danger {
            self.security_wish(device.id, wish);
        }
        match watch {
            Some(Watching::History) => {
                let goal = Goal::Device(device.id);
                self.attempt(Then::Watch(View::History(goal)));
            }
            Some(Watching::Set(on)) => {
                let mut all = self.watching.devices();
                all.retain(|(id, _)| *id != device.id);
                if on {
                    all.push((device.id, Hours::Always));
                }
                self.worker.set_watched(self.settings.site, all);
            }
            None => {}
        }
        if save {
            self.save_edits();
        }
    }
}

/// What the user wants to do about watching the device.
enum Watching {
    History,
    Set(bool),
}

impl App {
    /// How the device was connected in the last 24 hours.
    fn watch_card(&self, ui: &mut Ui, id: i64) -> Option<Watching> {
        let (p, w) = (pal(), &self.watching);
        let watch = w.watch(Goal::Device(id));
        let mut wish = None;
        let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
        frame.inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let width = ui.available_width();
            let (head, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
            let title = tr("Theo dõi liên tục", "Watch all the time");
            let at = head.left_center();
            theme::text(ui.painter(), at, width - 50.0, title, theme::semi(12.5), p.text);
            let mut on = watch.is_some();
            let room = on || w.devices().len() < MAX_WATCHED;
            theme::at_right(ui, head, |ui| {
                ui.add_enabled_ui(room, |ui| theme::toggle(ui, &mut on));
            });
            if on != watch.is_some() {
                wish = Some(Watching::Set(on));
            }
            let Some(watch) = watch else { return };
            let (line, _) = ui.allocate_exact_size(vec2(width, 20.0), Sense::hover());
            let text = tr("24 giờ qua", "24 hours");
            let at = line.left_center();
            theme::text(ui.painter(), at, 120.0, text, theme::regular(12.5), p.text2);
            let text = match w.numbers.get(&watch.id).and_then(|n| n.present) {
                Some(part) => trf!("Có mặt {}", "Present {}", crate::i18n::share(part)),
                None => tr("Chưa đo", "Not measured").into(),
            };
            let x = line.right() - theme::width_of(ui, &text, theme::semi(12.5));
            theme::text(ui.painter(), pos2(x, at.y), 200.0, &text, theme::semi(12.5), p.text);
            let (bars, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
            let slots = w.strips.get(&watch.id).map_or(&[][..], |s| s);
            super::monitor::strip(ui, ui.id().with("strip"), bars, w.from, slots);
            if let Some(o) = w.lasting(watch.id, Lasting::Lost) {
                let now = crate::i18n::now();
                let text = trf!(
                    "Mất kết nối từ {}, đã {}",
                    "Lost since {}, for {}",
                    crate::i18n::moment(o.start, now),
                    crate::i18n::how_long(now - o.start)
                );
                theme::label(ui, &text, theme::regular(12.5), Tone::Bad.colors().1);
            }
            ui.add_space(4.0);
            let label = tr("Xem lịch sử kết nối", "Show the history");
            let button = theme::button(Kind::Soft, label).icon(icons::HISTORY).width(width);
            if ui.add(button).clicked() {
                wish = Some(Watching::History);
            }
        });
        wish
    }
}

/// The type: found by the app, or one that the user chooses.
fn kind_field(ui: &mut Ui, width: f32, chosen: &mut Option<IdKind>, row: &Row) {
    let by_app = tr("Để phần mềm tự nhận ra", "Let the app find out");
    let found = kind_text(&row.identity);
    let below = match &row.identity.kind {
        None => tr("Hiện chưa nhận ra loại", "Not known yet").into(),
        Some(k) if k.confidence == Confidence::Confirmed => {
            trf!("Hiện nhận ra là {}", "It found: {}", found)
        }
        Some(_) => trf!("Hiện đoán là {}", "Its guess: {}", found),
    };
    let now = *chosen;
    theme::select_menu(ui, "kind", width, now.map_or(by_app, kind_name), |ui| {
        let mut item = |ui: &mut Ui, icon, label, below, value| {
            let item = MenuItem { on: now == value, ..MenuItem::new(icon, label, below) };
            if ui.add(item).clicked() {
                *chosen = value;
            }
        };
        item(ui, icons::SCAN, by_app, &below, None);
        theme::menu_line(ui);
        for kind in IdKind::all() {
            item(ui, kind_icon(Some(kind)), kind_name(kind), "", Some(kind));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_form_reads_back_what_it_shows() {
        let details = Details {
            name: "CAM-CONG".into(),
            kind: Some(IdKind::Camera),
            owner: "Tổ bảo vệ".into(),
            location: "Cổng chính".into(),
            notes: "PoE".into(),
            allowed_vlans: vec![1, 30],
            fixed_ip: Some([192, 168, 1, 34].into()),
        };
        assert_eq!(Form::of(&details).read(), Ok(details));
        assert_eq!(Form::default().read(), Ok(Details::default()));
    }

    #[test]
    fn wrong_vlans_and_addresses_are_not_saved() {
        let vlans = |text: &str| Form { vlans: text.into(), ..Form::default() }.read();
        assert_eq!(vlans("30;1, 30").unwrap().allowed_vlans, [1, 30]);
        for text in ["0", "4095", "camera", "1,-2"] {
            assert!(vlans(text).is_err(), "{text}");
        }
        assert!(Form { fixed_ip: "192.168.1".into(), ..Form::default() }.read().is_err());
    }
}
