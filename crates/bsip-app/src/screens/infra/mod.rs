//! The Network screen: the map, the switches with their ports, and the VLANs.

pub mod asks;
pub mod chart;
pub mod drawing;
pub mod export;
pub mod find;
mod gears;
mod switch;
mod vlans;

use super::{banner_box, line, title_line};
use crate::app::{App, Dialog, Then};
use crate::i18n::{date, how_long, moment, now, tr};
use crate::icons;
use crate::network::presence;
use crate::reading::{Fault, Refusal};
use crate::theme::{self, pal, Kind, Tone};
use crate::worker::ReadNews;
use crate::{trf, words};
use bsip_core::infra::map::Node;
use bsip_core::infra::review::At;
use bsip_core::scan::StopFlag;
use bsip_core::site::Presence;
use eframe::egui::{vec2, Rect, Ui};
use std::time::Instant;

/// A reading that is older than this many days says so.
const OLD_DAYS: i64 = 7;

/// The parts of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Map,
    /// The map with the line at this port chosen.
    Line(At),
    Gears,
    /// One switch, perhaps with a port chosen.
    Switch(i64, Option<u32>),
    Vlans,
    Vlan(u16),
}

/// What is chosen in the map.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chosen {
    Node(Node),
    /// The upper and the lower end.
    Line(Node, Node),
    /// The devices that hang directly on a point.
    Direct(Node),
}

/// What the lines of the map show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Shade {
    #[default]
    State,
    Speed,
    Vlan(u16),
}

#[derive(Default)]
pub struct InfraUi {
    pub view: View,
    pub chosen: Option<Chosen>,
    pub shade: Shade,
    /// Where the user moved the map; None shows all of it.
    pub camera: Option<chart::Camera>,
    /// The device chosen in the list.
    pub gear: Option<i64>,
    pub ports: switch::Filter,
    pub search: String,
}

/// Questions to switches that run now, or how they ended.
pub struct Asking {
    pub site: i64,
    pub stop: StopFlag,
    started: Instant,
    pub time: i64,
    pub total: usize,
    pub told: Vec<(i64, Option<Fault>)>,
    /// After so many seconds.
    pub ended: Option<f32>,
    pub refused: Option<Refusal>,
}

impl Asking {
    pub fn new(site: i64, stop: StopFlag) -> Self {
        Self {
            site,
            stop,
            started: Instant::now(),
            time: now(),
            total: 0,
            told: vec![],
            ended: None,
            refused: None,
        }
    }

    pub fn good(&self) -> usize {
        self.told.iter().filter(|(_, fault)| fault.is_none()).count()
    }
}

/// `1 Gbps`, `100 Mbps`
pub fn speed_text(mbps: u32) -> String {
    match mbps {
        0 => tr("Chưa biết", "Unknown").into(),
        n if n >= 1_000 && n % 1_000 == 0 => format!("{} Gbps", n / 1_000),
        n if n >= 1_000 => format!("{} Gbps", crate::i18n::decimal(n as f32 / 1_000.0)),
        n => format!("{n} Mbps"),
    }
}

/// `20, 30, 40`, and ranges for many: `1-4094`.
pub fn vlan_list(numbers: &[u16]) -> String {
    let mut parts: Vec<(u16, u16)> = vec![];
    for n in numbers {
        match parts.last_mut() {
            Some((_, last)) if *last + 1 == *n => *last = *n,
            _ => parts.push((*n, *n)),
        }
    }
    let text = |(a, b): &(u16, u16)| match b - a {
        0 => a.to_string(),
        1 => format!("{a}, {b}"),
        _ => format!("{a}-{b}"),
    };
    parts.iter().map(text).collect::<Vec<_>>().join(", ")
}

impl App {
    /// Shows a part of the screen.
    pub fn show_infra(&mut self, view: View) {
        let ui = &mut self.infra_ui;
        ui.view = view;
        match view {
            View::Line((gear, port)) => {
                ui.view = View::Map;
                let map = &self.data.infra.map;
                let link = map.link_at(gear, port).map(|l| (l.upper.node, l.lower.node));
                ui.chosen = link.map(|(a, b)| Chosen::Line(a, b));
            }
            View::Switch(gear, port) => {
                ui.gear = Some(gear);
                (ui.ports, ui.search) = Default::default();
                // The view keeps the chosen port.
                ui.view = View::Switch(gear, port);
            }
            _ => {}
        }
    }

    pub fn is_asking(&self) -> bool {
        self.asking.as_ref().is_some_and(|a| a.ended.is_none())
    }

    /// Asks all switches that have an access, or only these.
    pub fn ask_switches(&mut self, only: Option<Vec<i64>>) {
        if self.is_asking() {
            return;
        }
        let site = self.settings.site;
        let stop = self.worker.read_switches(site, only);
        self.asking = Some(Asking::new(site, stop));
    }

    pub fn reading_news(&mut self, site: i64, news: ReadNews) {
        let Some(asking) = self.asking.as_mut().filter(|a| a.site == site) else { return };
        let is_shown = matches!(self.dialog, Some(Dialog::Answers));
        match news {
            ReadNews::Begun(total) => asking.total = total,
            ReadNews::Told(device, fault) => asking.told.push((device, fault)),
            ReadNews::Refused(refusal) => {
                asking.ended = Some(0.0);
                asking.refused = Some(refusal);
                if !is_shown {
                    self.toast(refusal.text(), Tone::Bad);
                }
            }
            ReadNews::Ended(new) => {
                asking.ended = Some(asking.started.elapsed().as_secs_f32());
                let (good, total) = (asking.good(), asking.told.len());
                if is_shown || total == 0 {
                    return;
                }
                let mut text = trf!(
                    "Đọc được {} trên {} thiết bị.",
                    "{} of {} devices were read.",
                    good,
                    total
                );
                if new > 0 {
                    text += &trf!(" Có {} thay đổi mới.", " {} new changes.", new);
                }
                self.toast(text, if good > 0 { Tone::Good } else { Tone::Bad });
            }
        }
    }

    pub fn infra_screen(&mut self, ui: &mut Ui) {
        // "8 minutes ago" moves on.
        ui.ctx().request_repaint_after(std::time::Duration::from_secs(30));
        let infra = self.data.infra.clone();
        // A part whose device or VLAN is gone.
        let view = match self.infra_ui.view {
            View::Switch(gear, _) if infra.saved(gear).is_none() => View::Gears,
            view => view,
        };
        self.infra_ui.view = view;
        if infra.is_empty() && self.data.site == self.settings.site {
            let has_gears = !infra.uses.is_empty();
            if !has_gears {
                return self.infra_nothing(ui);
            }
        }
        match view {
            View::Map | View::Line(_) => self.infra_map(ui),
            View::Gears => self.infra_gears(ui),
            View::Switch(gear, port) => self.infra_switch(ui, gear, port),
            View::Vlans => self.infra_vlans(ui),
            View::Vlan(number) => self.infra_vlan(ui, number),
        }
    }

    /// The title, the banners and the tabs. Returns the end of the line of the tabs, for buttons.
    fn infra_head(&mut self, ui: &mut Ui, rest: &mut Rect) -> Rect {
        let infra = self.data.infra.clone();
        let head = line(rest, 34.0, 14.0);
        let now = now();
        let about = match infra.times() {
            Some((_, last)) => {
                let count = infra.saved.iter().filter(|s| s.time >= last - 600).count();
                trf!(
                    "Đọc từ {} thiết bị lúc {}, {}",
                    "Read from {} devices at {}, {}",
                    count,
                    moment(last, now),
                    super::monitor::ago(now - last)
                )
            }
            None if self.data.site != self.settings.site => String::new(),
            None => tr("Chưa đọc được thiết bị nào", "No device was read yet").into(),
        };
        let (mut read, mut list) = (false, false);
        let free = !self.is_asking() && !infra.uses.is_empty();
        title_line(ui, head, tr("Hạ tầng", "Network"), &about, |ui| {
            let label = tr("Đọc lại", "Read again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            read = ui.add_enabled(free, button).clicked();
            let label = tr("Cách đọc SNMP", "SNMP access");
            list = ui.add(theme::button(Kind::Soft, label).icon(icons::KEY)).clicked();
        });
        if read {
            self.ask_switches(None);
        }
        if list {
            self.dialog = Some(Dialog::Accesses);
        }
        self.infra_banner(ui, rest);

        let tabs = line(rest, theme::CONTROL_H, 14.0);
        let view = self.infra_ui.view;
        let gears = self.gear_rows().len();
        let vlans = infra.view(bsip_core::infra::review::numbers).len();
        let mut then = None;
        let mut left = tabs.left();
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| {
                let items = [
                    (View::Map, tr("Sơ đồ", "Map"), None),
                    (View::Gears, tr("Thiết bị mạng", "Network devices"), Some(gears)),
                    (View::Vlans, "VLAN", Some(vlans)),
                ];
                for (part, label, count) in items {
                    if theme::chip(ui, label, count, view == part).clicked() {
                        then = Some(part);
                    }
                }
                left = ui.min_rect().right();
            });
        });
        if let Some(part) = then {
            self.show_infra(part);
        }
        tabs.with_min_x(left + 12.0)
    }

    fn infra_banner(&mut self, ui: &mut Ui, rest: &mut Rect) {
        let p = pal();
        let infra = self.data.infra.clone();
        let violet = (p.accent_soft, p.accent_dark);
        let warning = Tone::Warning.colors();
        let again = || theme::button(Kind::Secondary, tr("Thử lại", "Try again"));
        if let Some(asking) = self.asking.as_ref().filter(|a| a.ended.is_none()) {
            let (done, total) = (asking.told.len(), asking.total);
            let title = match total {
                0 => tr("Đang xem máy ở mạng nào", "Finding out which network this is").into(),
                _ => trf!(
                    "Đang đọc {} trên {} thiết bị",
                    "Reading {} of {} devices",
                    (done + 1).min(total),
                    total
                ),
            };
            let waits = infra.uses.iter().map(|u| u.device);
            let waits = waits.filter(|d| asking.told.iter().all(|(told, _)| told != d));
            let names: Vec<String> = waits.map(|d| infra.device_name(d)).collect();
            let polite = tr(
                "Mỗi thiết bị chỉ được hỏi một câu một lúc.",
                "Every device gets one question at a time.",
            );
            let text = match names.is_empty() {
                true => polite.to_string(),
                false => format!("{}. {polite}", words::list(&names)),
            };
            let button =
                theme::button(Kind::Secondary, tr("Dừng", "Stop")).icon(icons::STOP);
            let look = (icons::REFRESH, violet);
            if banner_box(ui, rest, look, (&title, &text), Some(button)) {
                asking.stop.stop();
            }
            return;
        }
        let all = self.connections.as_deref().unwrap_or_default();
        let elsewhere = !all.is_empty() && presence(&infra.site, all) == Presence::Elsewhere;
        if elsewhere && !infra.uses.is_empty() {
            let texts = (
                tr("Máy đang ở nơi khác", "This computer is elsewhere"),
                tr(
                    "Không đọc SNMP khi gateway không khớp địa điểm, để mật khẩu không bị gửi \
                     vào mạng lạ. Sơ đồ là của lần đọc trước.",
                    "SNMP is not used while the gateway is another one, so that no password gets \
                     into a foreign network. The map is of the last reading.",
                ),
            );
            banner_box(ui, rest, (icons::PLACE, warning), texts, None);
            return;
        }
        let now = now();
        // Only when what is shown is older because of it; the list tells about the others.
        let failed: Vec<_> = infra
            .uses
            .iter()
            .filter(|u| !u.trouble.is_empty())
            .filter_map(|u| Some((u, infra.saved(u.device)?)))
            .collect();
        if let Some((first, saved)) = failed.first() {
            let title = match failed.len() {
                1 => trf!(
                    "{} không đọc được lúc {}",
                    "{} could not be read at {}",
                    infra.device_name(first.device),
                    moment(first.tried, now)
                ),
                n => trf!("{} thiết bị không đọc được", "{} devices could not be read", n),
            };
            let why = Fault::of(&first.trouble).map_or("", Fault::text);
            let text = trf!(
                "{} Đang hiện thông tin đọc lúc {}.",
                "{} Shown is what was read at {}.",
                why,
                moment(saved.time, now)
            );
            let devices = failed.iter().map(|(u, _)| u.device).collect();
            let button = again().icon(icons::REFRESH);
            if banner_box(ui, rest, (icons::WARNING, warning), (&title, &text), Some(button)) {
                self.ask_switches(Some(devices));
            }
            return;
        }
        if let Some((_, last)) = infra.times().filter(|t| now - t.1 >= OLD_DAYS * 86_400) {
            let title = trf!(
                "Thông tin đã {}",
                "This is {} old",
                how_long((now - last) / 86_400 * 86_400)
            );
            let text = trf!(
                "Đọc ngày {}. Bấm Đọc lại, hoặc bật đọc theo lịch trong Thiết lập giám sát.",
                "Read on {}. Read again, or let the service read regularly.",
                date(last)
            );
            let label = tr("Đọc lại", "Read again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            if banner_box(ui, rest, (icons::CLOCK, violet), (&title, &text), Some(button)) {
                self.ask_switches(None);
            }
        }
    }

    /// What this screen is for, when nothing was read or written down.
    fn infra_nothing(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let about = tr(
            "Chưa đọc thiết bị mạng nào ở địa điểm này",
            "No network device of this site was read yet",
        );
        title_line(ui, head, tr("Hạ tầng", "Network"), about, |_| {});
        let size = vec2(rest.width().min(556.0), rest.height().min(420.0));
        let card = Rect::from_center_size(rest.center(), size);
        theme::card_at(ui.painter(), card);
        let (mut by_hand, mut add) = (false, false);
        let empty = self.data.devices.is_empty();
        theme::at(ui, card.shrink(28.0), |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            let title = tr("Xem switch, cổng và VLAN thật", "See the switches as they are");
            let about = tr(
                "Phần mềm hỏi switch và router bằng SNMP, một cách chỉ đọc có sẵn trên hầu hết \
                 thiết bị quản lý được.",
                "The app asks switches and routers over SNMP, which nearly all managed devices \
                 have, and only reads.",
            );
            let look = (p.accent_soft, p.accent);
            super::monitor::asks::head(ui, icons::NETWORK, look, title, about);
            let points = [
                (
                    icons::SOCKET,
                    tr("Biết máy nào cắm cổng nào", "Which device is at which port"),
                    tr(
                        "Kèm tốc độ, nguồn PoE và cổng đang có lỗi.",
                        "With its speed, its power and ports with errors.",
                    ),
                ),
                (
                    icons::NETWORK,
                    tr("Sơ đồ mạng tự vẽ", "A map that draws itself"),
                    tr(
                        "Từ thông tin switch tự khai, không phải đoán.",
                        "From what the switches say, not from guesses.",
                    ),
                ),
                (
                    icons::VLAN,
                    tr("Rà soát từng VLAN", "A review of every VLAN"),
                    tr(
                        "Dây nối thiếu VLAN, máy cắm sai chỗ, VLAN chưa khai báo.",
                        "Lines that lack a VLAN, devices in the wrong one, unknown VLANs.",
                    ),
                ),
            ];
            for (icon, title, text) in points {
                super::monitor::asks::point(ui, icon, title, text);
            }
            let text = match empty {
                true => tr(
                    "Hãy quét mạng trước, để có danh sách thiết bị mà chọn.",
                    "Scan the network first, so that there are devices to choose from.",
                ),
                false => tr(
                    "Bạn cần bật SNMP trên thiết bị và cho phần mềm biết mật khẩu đọc. Phần mềm \
                     không thử mật khẩu nào khác và không bao giờ ghi vào thiết bị.",
                    "Turn SNMP on at the device and tell the app the password for reading. It \
                     tries no other one and never writes to a device.",
                ),
            };
            super::scan::hint_box(ui, Tone::Neutral, Some(icons::SHIELD), text);
            ui.add_enabled_ui(!empty, |ui| {
                let size = vec2(ui.available_width(), theme::CONTROL_H);
                let (rect, _) = ui.allocate_exact_size(size, eframe::egui::Sense::hover());
                let mut start = rect.right();
                theme::at_right(ui, rect, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let label = tr("Thêm cách đọc SNMP", "Add an SNMP access");
                    let button = theme::button(Kind::Primary, label).icon(icons::KEY);
                    add = ui.add(button).clicked();
                    let label = tr("Ghi bằng tay", "Write it down");
                    let button = theme::button(Kind::Secondary, label).icon(icons::EDIT);
                    by_hand = ui.add(button).clicked();
                    start = ui.min_rect().left();
                });
                let text = tr("Mạng không có SNMP vẫn tự ghi được.", "No SNMP? Write it down.");
                let room = start - rect.left() - 8.0;
                let font = theme::regular(12.5);
                theme::text(ui.painter(), rect.left_center(), room, text, font, p.text2);
            });
        });
        if add {
            self.dialog = Some(Dialog::Access(Box::new(asks::Form::new(self))));
        }
        if by_hand {
            self.dialog = Some(Dialog::Record(asks::Joint::new(None)));
        }
    }

    /// Goes to the port of a device, in the picture of its switch.
    pub(in crate::screens) fn show_port(&mut self, (gear, port): At) {
        self.attempt(Then::Infra(View::Switch(gear, Some(port))));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speeds_and_vlans_are_short() {
        let texts = [100, 1_000, 2_500, 10_000].map(speed_text);
        assert_eq!(texts, ["100 Mbps", "1 Gbps", "2,5 Gbps", "10 Gbps"]);
        assert_eq!(vlan_list(&[20, 30, 40]), "20, 30, 40");
        assert_eq!(vlan_list(&[1, 2, 10, 11, 12, 13]), "1, 2, 10-13");
        assert_eq!(vlan_list(&(1..=4094).collect::<Vec<_>>()), "1-4094");
        assert_eq!(vlan_list(&[]), "");
    }
}
