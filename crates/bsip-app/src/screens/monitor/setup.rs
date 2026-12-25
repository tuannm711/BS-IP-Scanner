//! What the service does for one site: when it scans, whom it watches and what it tells.

use super::history::day_name;
use super::{App, View};
use crate::app::{Dialog, Then};
use crate::i18n::tr;
use crate::icons;
use crate::screens::settings::{group, setting};
use crate::screens::{line, title_line};
use crate::settings::{Ports, Settings};
use crate::theme::{self, pal, Kind};
use crate::watching::{Setup, Watching};
use crate::{trf, words};
use bsip_core::monitor::notice::Kind as Notice;
use bsip_core::monitor::schedule::{How, Repeat, Schedule, DAY_MINUTES};
use bsip_core::monitor::{Goal, MAX_WATCHED};
use eframe::egui::{vec2, Sense, Ui};

/// `07:30`
pub fn clock_text(minute: u16) -> String {
    format!("{:02}:{:02}", minute / 60, minute % 60)
}

/// A time as the user types it: `7:30`, `07:30` or `7`.
pub fn read_clock(text: &str) -> Option<u16> {
    let (hour, minute) = text.trim().split_once([':', 'h', '.']).unwrap_or((text.trim(), "0"));
    let number = |t: &str| t.parse::<u16>().ok().filter(|_| t.len() <= 2);
    let (hour, minute) = (number(hour)?, if minute.is_empty() { 0 } else { number(minute)? });
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

/// The settings as they are typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub setup: Setup,
    quiet_from: String,
    quiet_to: String,
    internet: String,
    safety_at: String,
    speed_at: String,
}

impl Draft {
    pub fn of(w: &Watching) -> Self {
        Self {
            setup: Setup::of(w),
            quiet_from: clock_text(w.monitor.quiet_from),
            quiet_to: clock_text(w.monitor.quiet_to),
            internet: w.monitor.internet.to_string(),
            safety_at: clock_text(w.monitor.safety_at),
            speed_at: clock_text(w.monitor.speed_at),
        }
    }

    pub fn read(&self) -> Result<Setup, &'static str> {
        let mut setup = self.setup.clone();
        let wrong = tr("Giờ yên lặng cần dạng 22:00.", "Quiet hours look like 22:00.");
        setup.monitor.quiet_from = read_clock(&self.quiet_from).ok_or(wrong)?;
        setup.monitor.quiet_to = read_clock(&self.quiet_to).ok_or(wrong)?;
        setup.monitor.safety_at = read_clock(&self.safety_at).ok_or(tr(
            "Giờ kiểm tra bảo mật cần dạng 12:00.",
            "The time of the security check looks like 12:00.",
        ))?;
        setup.monitor.speed_at = read_clock(&self.speed_at).ok_or(tr(
            "Giờ đo tốc độ internet cần dạng 02:00.",
            "The time to measure the internet looks like 02:00.",
        ))?;
        let internet = self.internet.trim().parse::<std::net::Ipv4Addr>().ok();
        let one = |ip: &std::net::Ipv4Addr| {
            !(ip.is_multicast() || ip.is_broadcast() || ip.is_unspecified() || ip.is_loopback())
        };
        setup.monitor.internet = internet.filter(one).ok_or(tr(
            "Địa chỉ để thử internet cần là một IP, ví dụ 1.1.1.1.",
            "The address for the internet has to be an IP such as 1.1.1.1.",
        ))?;
        Ok(setup)
    }
}

pub fn how_name(how: How) -> &'static str {
    match how {
        How::Find => tr("Tìm thiết bị", "Look for devices"),
        How::Full => tr("Quét đầy đủ", "Full scan"),
        How::Gentle => tr("Quét nhẹ nhàng", "Gentle scan"),
    }
}

/// `30 phút`, `2 giờ`
pub fn every_text(minutes: u16) -> String {
    crate::i18n::how_long(i64::from(minutes) * 60)
}

fn day_words(day: u8) -> String {
    match day {
        _ if crate::i18n::is_english() => day_name(day).into(),
        6 => "chủ nhật".into(),
        n => format!("thứ {}", n + 2),
    }
}

/// `mỗi ngày`, `thứ 2 đến thứ 7`, `T2, T4, CN`. One bit per day, Monday first.
fn days_text(days: u8) -> String {
    let on: Vec<u8> = (0..7).filter(|d| days >> d & 1 == 1).collect();
    match on.as_slice() {
        [_, _, _, _, _, _, _] => tr("mỗi ngày", "every day").into(),
        [one] => day_words(*one),
        [first, .., last] if on.len() > 2 && usize::from(last - first) == on.len() - 1 => {
            trf!("{} đến {}", "{} to {}", day_words(*first), day_words(*last))
        }
        _ => on.iter().map(|d| day_name(*d)).collect::<Vec<_>>().join(", "),
    }
}

/// The name of a schedule and what it does.
pub fn schedule_texts(s: &Schedule, settings: &Settings) -> (String, String) {
    let how = how_name(s.how);
    let (title, when) = match s.repeat {
        Repeat::Often { every, from, to, days } => {
            let every = every_text(every);
            let title = trf!("{}, mỗi {}", "{}, every {}", how, every);
            let (from, to) = (clock_text(from), clock_text(to));
            (title, trf!("{} đến {}, {}. ", "{} to {}, {}. ", from, to, days_text(days)))
        }
        Repeat::Daily { at } => {
            let title = trf!("{}, mỗi ngày lúc {}", "{}, every day at {}", how, clock_text(at));
            (title, String::new())
        }
        Repeat::Weekly { day, at } => {
            let (day, at) = (day_words(day), clock_text(at));
            (trf!("{}, {} lúc {}", "{}, {} at {}", how, day, at), String::new())
        }
    };
    let does = match (s.how, settings.ports) {
        (How::Find, _) => tr("Không thử cổng.", "No ports."),
        (How::Gentle, _) => tr("Chậm, cho thiết bị dễ treo.", "Slow, for fragile devices."),
        (How::Full, Ports::None) => tr("Tự nhận diện thiết bị.", "Identifies devices."),
        (How::Full, Ports::Common) => {
            tr("Cổng phổ biến và tự nhận diện thiết bị.", "Common ports, identifies devices.")
        }
        (How::Full, Ports::Custom) => {
            tr("Cổng tự chọn và tự nhận diện thiết bị.", "Your ports, identifies devices.")
        }
    };
    let range = match s.range.as_str() {
        "" => String::new(),
        range => trf!(" Chỉ dải {}.", " Only {}.", range),
    };
    (title, format!("{when}{does}{range}"))
}

fn notice_texts(kind: Notice) -> (&'static str, &'static str) {
    match kind {
        Notice::NewDevice => (tr("Có thiết bị lạ", "A new device"), ""),
        Notice::NotAllowed => {
            (tr("Thiết bị không được phép đang bật", "A device you refused is on"), "")
        }
        Notice::Lost => (
            tr("Thiết bị đang theo dõi mất kết nối", "A watched device is lost"),
            tr("Báo thêm một lần khi có lại", "And once more when it is back"),
        ),
        Notice::Internet => {
            (tr("Mất internet hoặc gateway", "The internet or the gateway is lost"), "")
        }
        Notice::GatewayMac => (
            tr("Gateway trả lời bằng MAC khác", "The gateway has another MAC address"),
            tr(
                "Có thể là router mới hoặc thiết bị giả mạo",
                "A new router, or a device that pretends to be it",
            ),
        ),
        Notice::FixedIpTaken => {
            (tr("IP cố định bị thiết bị khác dùng", "A fixed IP is used by another device"), "")
        }
        Notice::WrongVlan => (tr("Thiết bị ở sai VLAN", "A device is in the wrong VLAN"), ""),
        Notice::Slow => (tr("Phản hồi chậm", "Slow answers"), ""),
        Notice::LineDown => (
            tr("Cổng nối switch bị đứt", "A line between switches is down"),
            tr("Cổng nối giữa hai thiết bị mạng", "Between two devices of the network"),
        ),
        Notice::NewSwitch => (
            tr("Có switch lạ", "An unknown switch"),
            tr(
                "Nhiều máy cùng xuất hiện sau một cổng",
                "Several devices appear behind one port",
            ),
        ),
        Notice::VlanChanged => {
            (tr("VLAN trên switch thay đổi", "The VLANs of a switch changed"), "")
        }
        Notice::Moved => (tr("Thiết bị đổi chỗ cắm", "A device is at another port"), ""),
        Notice::PortErrors => (
            tr("Cổng có nhiều gói hỏng", "A port with many damaged packets"),
            tr("Hơn 1.000 gói trong 24 giờ", "More than 1,000 packets in 24 hours"),
        ),
        Notice::Danger => (tr("Có vấn đề nghiêm trọng mới", "A new critical problem"), ""),
        Notice::Certificate => (
            tr("Chứng chỉ sắp hết hạn", "A certificate ends soon"),
            tr("Trước 30 ngày và trước 7 ngày", "30 days and 7 days before"),
        ),
        Notice::RiskyPort => (
            tr("Có cổng rủi ro mới mở", "A new risky port is open"),
            "Telnet, FTP, VNC, Remote Desktop",
        ),
        Notice::DhcpServer => (
            tr("Có máy lạ cấp địa chỉ IP", "Somebody else hands out addresses"),
            tr("Báo ngay, như khi mất gateway", "At once, as when the gateway is lost"),
        ),
        Notice::DhcpRoom => (
            tr("Dải cấp địa chỉ sắp hết", "The range of addresses is nearly used up"),
            tr("Đã dùng hơn 80%", "More than 80% are used"),
        ),
        Notice::SlowInternet => (
            tr("Internet chậm hơn gói cước", "The internet is slower than what you pay for"),
            tr("Dưới 80% gói cước", "Less than 80% of it"),
        ),
        Notice::Score => (tr("Điểm đánh giá thay đổi", "The score changed"), ""),
        Notice::AcceptedDue => {
            (tr("Đến hẹn xem lại rủi ro", "An accepted risk is to be looked at again"), "")
        }
    }
}

/// A smaller line than in the settings, as there are eight of them.
fn notice_line(ui: &mut Ui, kind: Notice, kinds: &mut Vec<Notice>) {
    let p = pal();
    let (name, about) = notice_texts(kind);
    let height = if about.is_empty() { 34.0 } else { 46.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let (room, shift) = (rect.width() - 54.0, if about.is_empty() { 0.0 } else { 9.0 });
    let at = rect.left_center() - vec2(0.0, shift);
    theme::text(ui.painter(), at, room, name, theme::semi(13.0), p.text);
    let at = rect.left_center() + vec2(0.0, shift);
    theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
    let mut on = kinds.contains(&kind);
    theme::at_right(ui, rect, |ui| theme::toggle(ui, &mut on));
    if on != kinds.contains(&kind) {
        // In the order of the list, so that the same choice is always the same value.
        *kinds = Notice::ALL
            .into_iter()
            .filter(|k| if *k == kind { on } else { kinds.contains(k) })
            .collect();
    }
}

impl App {
    pub(crate) fn save_setup(&mut self) {
        let ui = &mut self.monitor_ui;
        if ui.changed(&self.watching).is_none() {
            return;
        }
        if let Some(Ok(setup)) = ui.draft.as_ref().map(Draft::read) {
            ui.saving = true;
            self.worker.save_setup(self.settings.site, setup);
            self.toast(tr("Đã lưu thiết lập.", "The settings are saved."), theme::Tone::Good);
        }
    }

    /// The settings that are being edited, for the dialogs.
    pub fn edit_setup(&mut self) -> &mut Setup {
        let saved = &self.watching;
        &mut self.monitor_ui.draft.get_or_insert_with(|| Draft::of(saved)).setup
    }

    pub(super) fn monitor_setup(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let name = self.site().map(|s| s.name.clone()).unwrap_or_default();
        let about = trf!("Riêng cho {}", "Only for {}", name);
        let mut back = false;
        title_line(ui, head, tr("Thiết lập giám sát", "Monitoring settings"), &about, |ui| {
            let label = tr("Về màn giám sát", "Back to monitoring");
            back = ui.add(theme::button(Kind::Secondary, label)).clicked();
        });
        if self.watching.site != self.settings.site {
            return;
        }
        let saved = Draft::of(&self.watching);
        let mut draft = self.monitor_ui.draft.take().unwrap_or_else(|| saved.clone());
        let (mut save, mut discard) = (false, false);
        theme::page(ui, rest, "setup", |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.columns(2, |columns| {
                self.setup_left(&mut columns[0], &mut draft);
                setup_right(&mut columns[1], &mut draft);
                setup_switches(&mut columns[1], &mut draft, self.data.infra.uses.len());
                setup_security(&mut columns[1], &mut draft);
                setup_assessment(&mut columns[1], &mut draft);
                let ui = &mut columns[1];
                let changed = draft != saved && !self.monitor_ui.saving;
                let read = draft.read();
                if let Err(e) = &read {
                    theme::label(ui, e, theme::regular(13.0), theme::Tone::Bad.colors().1);
                    ui.add_space(8.0);
                }
                let size = vec2(ui.available_width(), theme::CONTROL_H);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                theme::at_right(ui, rect, |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let button = theme::button(Kind::Primary, tr("Lưu", "Save"));
                    save = ui.add_enabled(changed && read.is_ok(), button).clicked();
                    let button = theme::button(Kind::Secondary, tr("Bỏ thay đổi", "Discard"));
                    discard = ui.add_enabled(changed, button).clicked();
                });
            });
        });
        let keep = self.monitor_ui.saving || draft != saved;
        self.monitor_ui.draft = (keep && !discard).then_some(draft);
        if save {
            self.save_setup();
        }
        if back {
            self.attempt(Then::Watch(View::Overview));
        }
    }

    fn setup_left(&mut self, ui: &mut Ui, draft: &mut Draft) {
        let mut dialog = None;
        let card = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui);
            });
            ui.add_space(12.0);
        };
        card(ui, &mut |ui| {
            let size = vec2(ui.available_width(), theme::CONTROL_H);
            let (head, _) = ui.allocate_exact_size(size, Sense::hover());
            theme::at(ui, head, |ui| theme::h2(ui, tr("Lịch quét", "Scans")));
            theme::at_right(ui, head, |ui| {
                let label = tr("Thêm lịch", "Add a scan");
                let button = theme::button(Kind::Soft, label).icon(icons::ADD);
                if ui.add(button).clicked() {
                    let form = super::asks::Plan::default();
                    dialog = Some(Dialog::Schedule { index: None, form });
                }
            });
            ui.add_space(4.0);
            for (i, s) in draft.setup.schedules.iter_mut().enumerate() {
                let (title, about) = schedule_texts(s, &self.settings);
                let before = s.clone();
                setting(ui, &title, &about, |ui| {
                    theme::toggle(ui, &mut s.on);
                    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
                    let hint = tr("Sửa lịch này", "Edit this scan");
                    let id = ui.id().with(("edit", i));
                    let edit = theme::icon_button(ui, rect.center(), id, icons::EDIT, hint);
                    if edit.clicked() {
                        let form = super::asks::Plan::of(&before);
                        dialog = Some(Dialog::Schedule { index: Some(i), form });
                    }
                });
            }
            if draft.setup.schedules.is_empty() {
                let text = tr(
                    "Chưa có lịch nào. Dịch vụ chỉ theo dõi, không tự quét.",
                    "None yet. The service only watches and does not scan.",
                );
                theme::note(ui, text);
            }
        });
        group(ui, tr("Theo dõi liên tục", "Watching"), |ui| {
            let setup = &mut draft.setup;
            let goals = setup.watched.iter().map(|(id, _)| Goal::Device(*id));
            let names: Vec<String> = goals.map(|goal| self.goal_name(goal)).collect();
            let about = match names.is_empty() {
                true => trf!("Tối đa {} thiết bị", "Up to {} devices", MAX_WATCHED),
                false => words::list(&names),
            };
            let name = trf!("{} thiết bị", "{} devices", names.len());
            setting(ui, &name, &about, |ui| {
                let label = tr("Chọn thiết bị", "Choose devices");
                if ui.add(theme::button(Kind::Secondary, label)).clicked() {
                    let chosen = super::asks::Choice::of(&setup.watched);
                    dialog = Some(Dialog::Watched(chosen));
                }
            });
            let m = &mut setup.monitor;
            let name = tr("Hỏi mỗi (giây)", "Ask every (seconds)");
            setting(ui, name, tr("Từ 10 đến 3.600", "10 to 3,600"), |ui| {
                theme::number(ui, &mut m.every, 10..=3_600, 84.0);
            });
            let name = tr("Coi là mất sau (lần không trả lời)", "Lost after (silent rounds)");
            let long = crate::i18n::how_long(i64::from(m.fails * m.every));
            let about = trf!(
                "Từ 2 đến 10. Hiện là khoảng {}.",
                "2 to 10. That is about {} now.",
                long
            );
            setting(ui, name, &about, |ui| {
                theme::number(ui, &mut m.fails, 2..=10, 84.0);
            });
            let name = tr("Coi là chậm khi trên (ms)", "Slow when above (ms)");
            let about = tr("Kéo dài ít nhất 5 phút", "For at least 5 minutes");
            setting(ui, name, about, |ui| {
                theme::number(ui, &mut m.slow_ms, 1..=5_000, 84.0);
            });
            let name = tr("Địa chỉ để thử internet", "Address to test the internet");
            let about = tr(
                "Chỉ gửi ping, không gửi thông tin nào",
                "Only a ping is sent, no information",
            );
            setting(ui, name, about, |ui| {
                ui.add(theme::code_input(&mut draft.internet, "1.1.1.1", 150.0));
            });
        });
        card(ui, &mut |ui| {
            let p = pal();
            let width = ui.available_width() - 40.0;
            let title = tr(
                "Tự tạm dừng khi máy ở nơi khác",
                "Pauses by itself when the computer is elsewhere",
            );
            let text = tr(
                "Nhận ra địa điểm bằng địa chỉ MAC của gateway, nên máy xách tay không quét nhầm \
                 mạng khác. Luôn bật.",
                "It knows the site by the MAC address of the gateway, so a laptop never scans \
                 another network. Always on.",
            );
            let font = theme::regular(12.5);
            let text = ui.painter().layout(text.into(), font, p.text2, width);
            let size = vec2(ui.available_width(), 26.0 + text.size().y);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let at = rect.left_top() + vec2(0.0, 10.0);
            theme::text(ui.painter(), at, width, title, theme::semi(13.0), p.text);
            ui.painter().galley(rect.left_top() + vec2(0.0, 24.0), text, p.text2);
            let at = rect.right_center() - vec2(10.0, 0.0);
            theme::icon(ui.painter(), icons::LOCK, at, 16.0, p.text2);
        });
        if dialog.is_some() {
            self.dialog = dialog;
        }
    }
}

fn setup_right(ui: &mut Ui, draft: &mut Draft) {
    let m = &mut draft.setup.monitor;
    group(ui, tr("Báo cho tôi khi", "Tell me about"), |ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        let is_other =
            |k: &Notice| k.is_of_switches() || k.is_of_security() || k.is_of_assessment();
        for kind in Notice::ALL.into_iter().filter(|k| !is_other(k)) {
            notice_line(ui, kind, &mut m.kinds);
        }
        ui.add_space(4.0);
        theme::note(
            ui,
            tr(
                "Mọi điều phát hiện vẫn nằm trong mục Thay đổi, kể cả khi không báo.",
                "Everything that is found is under Changes, told or not.",
            ),
        );
    });
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let about = tr(
            "Không hiện thông báo, sáng hôm sau báo gộp một lần",
            "No notices; one summary when they are over",
        );
        setting(ui, tr("Giờ yên lặng", "Quiet hours"), about, |ui| {
            theme::toggle(ui, &mut m.quiet);
        });
        ui.add_enabled_ui(m.quiet, |ui| {
            let half = (ui.available_width() - 12.0) / 2.0;
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let fields = [
                    (tr("Từ", "From"), &mut draft.quiet_from, "22:00"),
                    (tr("Đến", "Until"), &mut draft.quiet_to, "06:00"),
                ];
                for (label, value, hint) in fields {
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        theme::field_label(ui, label);
                        ui.add(theme::code_input(value, hint, half));
                    });
                }
            });
        });
    });
    ui.add_space(12.0);
}

/// How often the switches are read, and what is told about them.
fn setup_switches(ui: &mut Ui, draft: &mut Draft, count: usize) {
    let m = &mut draft.setup.monitor;
    group(ui, tr("Switch và VLAN", "Switches and VLANs"), |ui| {
        let name = tr("Đọc thiết bị mạng theo lịch", "Read the switches regularly");
        let about = match count {
            0 => tr(
                "Chưa có thiết bị nào có cách đọc SNMP",
                "No device has a way to be read over SNMP yet",
            )
            .to_string(),
            n => trf!(
                "Dịch vụ nền đọc {} thiết bị bằng các cách SNMP đã ghi",
                "The service reads {} devices with the SNMP access you saved",
                n
            ),
        };
        setting(ui, name, &about, |ui| {
            theme::toggle(ui, &mut m.gear);
        });
        ui.add_enabled_ui(m.gear, |ui| {
            setting(ui, tr("Cách nhau", "Every"), "", |ui| {
                let choices = [15, 30, 60, 120, 360, 720, 1_440];
                let known = choices.contains(&m.gear_every);
                let own = (!known).then_some(m.gear_every);
                let items = choices.into_iter().chain(own);
                let name = |n: u32| crate::i18n::how_long(i64::from(n) * 60);
                let items: Vec<_> = items.map(|n| (n, name(n))).collect();
                if let Some(n) = theme::select(ui, "gear-every", 110.0, m.gear_every, &items) {
                    m.gear_every = n;
                }
            });
        });
        theme::field_label(ui, tr("Báo cho tôi khi", "Tell me about"));
        ui.spacing_mut().item_spacing.y = 2.0;
        for kind in Notice::ALL.into_iter().filter(|k| k.is_of_switches()) {
            notice_line(ui, kind, &mut m.kinds);
        }
    });
}

/// The check of the security by the service, and what is told about it.
fn setup_security(ui: &mut Ui, draft: &mut Draft) {
    let m = &mut draft.setup.monitor;
    group(ui, tr("Bảo mật", "Security"), |ui| {
        let name = tr("Kiểm tra bảo mật theo lịch", "Check the security regularly");
        let about = tr(
            "Tắt sẵn. Chỉ chạy khi máy đang ở đúng địa điểm",
            "Off at first. Only while the computer is at the site",
        );
        setting(ui, name, about, |ui| {
            theme::toggle(ui, &mut m.safety);
        });
        ui.add_enabled_ui(m.safety, |ui| {
            let about = tr(
                "Chọn giờ thiết bị đang bật nhưng ít người dùng",
                "A time when devices are on but hardly used",
            );
            setting(ui, tr("Lịch", "When"), about, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(theme::code_input(&mut draft.safety_at, "12:00", 68.0));
                let days: Vec<(u8, String)> = (0..7).map(|d| (d, day_long(d))).collect();
                if let Some(day) = theme::select(ui, "safety-day", 112.0, m.safety_day, &days) {
                    m.safety_day = day;
                }
            });
            let text = tr(
                "Chỉ bật khi chủ mạng đã cho phép kiểm tra bảo mật ở đây.",
                "Only with the permission of the owner of the network.",
            );
            theme::note(ui, text);
        });
        ui.add_space(4.0);
        theme::field_label(ui, tr("Báo cho tôi khi", "Tell me about"));
        ui.spacing_mut().item_spacing.y = 2.0;
        for kind in Notice::ALL.into_iter().filter(|k| k.is_of_security()) {
            notice_line(ui, kind, &mut m.kinds);
        }
    });
}

/// What the service measures and assesses by itself.
fn setup_assessment(ui: &mut Ui, draft: &mut Draft) {
    let m = &mut draft.setup.monitor;
    group(ui, tr("Tự kiểm tra thêm", "More checks"), |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        let name = tr("Tìm máy lạ cấp địa chỉ IP", "Look for strange DHCP servers");
        let about = tr(
            "Hỏi cả mạng một lần, không nhận địa chỉ nào",
            "Asks the network once and takes no address",
        );
        setting(ui, name, about, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            theme::toggle(ui, &mut m.dhcp);
            ui.add_enabled_ui(m.dhcp, |ui| {
                let choices = [60, 180, 360, 720, 1_440];
                let own = (!choices.contains(&m.dhcp_every)).then_some(m.dhcp_every);
                let name = |n: u32| match n {
                    60 => tr("Mỗi giờ", "Every hour").to_string(),
                    n => trf!("Mỗi {}", "Every {}", crate::i18n::how_long(i64::from(n) * 60)),
                };
                let items: Vec<_> = choices.into_iter().chain(own).map(|n| (n, name(n))).collect();
                if let Some(n) = theme::select(ui, "dhcp-every", 128.0, m.dhcp_every, &items) {
                    m.dhcp_every = n;
                }
            });
        });
        let about = tr(
            "Dùng số liệu đã có, không đo tốc độ internet",
            "With what is known, without measuring the internet",
        );
        setting(ui, tr("Đánh giá mạng", "Assess the network"), about, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            theme::toggle(ui, &mut m.assess);
            ui.add_enabled_ui(m.assess, |ui| {
                let day = |d: u8| trf!("Ngày {} hằng tháng", "Day {} of the month", d);
                let days: Vec<(u8, String)> = (1..=28).map(|d| (d, day(d))).collect();
                if let Some(day) = theme::select(ui, "assess-day", 164.0, m.assess_day, &days) {
                    m.assess_day = day;
                }
            });
        });
        let name = tr("Đo tốc độ internet mỗi tuần", "Measure the internet every week");
        let about = tr(
            "Qua máy chủ của Cloudflare, tốn khoảng 700 MB mỗi lần đo",
            "Over a server of Cloudflare, takes about 700 MB each time",
        );
        setting(ui, name, about, |ui| {
            theme::toggle(ui, &mut m.speed);
        });
        ui.add_enabled_ui(m.speed, |ui| {
            let about = tr("Nên chọn lúc ít người dùng", "Best while hardly anybody works");
            setting(ui, tr("Lịch", "When"), about, |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                ui.add(theme::code_input(&mut draft.speed_at, "02:00", 68.0));
                let days: Vec<(u8, String)> = (0..7).map(|d| (d, day_long(d))).collect();
                if let Some(day) = theme::select(ui, "speed-day", 112.0, m.speed_day, &days) {
                    m.speed_day = day;
                }
            });
        });
        ui.add_space(4.0);
        theme::field_label(ui, tr("Báo cho tôi khi", "Tell me about"));
        ui.spacing_mut().item_spacing.y = 2.0;
        for kind in Notice::ALL.into_iter().filter(|k| k.is_of_assessment()) {
            notice_line(ui, kind, &mut m.kinds);
        }
    });
}

/// `Thứ 2`, `Chủ nhật`
fn day_long(day: u8) -> String {
    let words = day_words(day);
    let mut letters = words.chars();
    let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    first + letters.as_str()
}

/// Minutes of a day that can be typed.
pub const LAST_MINUTE: u16 = DAY_MINUTES - 1;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_as_people_type_them() {
        let all = ["7", "07:30", "7:05", " 22:00 ", "7h30", "0:00", "23:59"];
        let read: Vec<_> = all.iter().map(|t| read_clock(t)).collect();
        let right = [420, 450, 425, 1320, 450, 0, LAST_MINUTE].map(Some);
        assert_eq!(read, right);
        let wrong = ["", "24:00", "7:60", "a", "7:5:1", "-1", "007"];
        assert!(wrong.iter().all(|t| read_clock(t).is_none()));
        assert_eq!(clock_text(425), "07:05");
    }

    #[test]
    fn schedules_are_told_in_words() {
        let s = |how, range: &str, repeat| {
            schedule_texts(
                &Schedule { id: 0, on: true, how, range: range.into(), repeat },
                &Settings::default(),
            )
        };
        let often = Repeat::Often { every: 30, from: 420, to: 1140, days: 0b11_1111 };
        assert_eq!(
            s(How::Find, "", often),
            (
                "Tìm thiết bị, mỗi 30 phút".into(),
                "07:00 đến 19:00, thứ 2 đến thứ 7. Không thử cổng.".into()
            )
        );
        let weekly = Repeat::Weekly { day: 6, at: 120 };
        assert_eq!(
            s(How::Gentle, "192.168.30.0/24", weekly),
            (
                "Quét nhẹ nhàng, chủ nhật lúc 02:00".into(),
                "Chậm, cho thiết bị dễ treo. Chỉ dải 192.168.30.0/24.".into()
            )
        );
        assert_eq!(days_text(0b100_0101), "T2, T4, CN");
        assert_eq!((days_text(0x7f), days_text(1)), ("mỗi ngày".into(), "thứ 2".into()));
    }
}
