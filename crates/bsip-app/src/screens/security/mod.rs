//! The Security screen: what is a danger, what the services said, the certificates and the known
//! weaknesses.

pub mod asks;
mod certificates;
pub mod export;
pub mod file;
mod flaws;
mod issue;
mod list;
pub mod services;

use super::{banner_box, line, title_line};
use crate::app::{App, Dialog, Then};
use crate::checking::Order;
use crate::i18n::{clock, count, how_long, now, tr, when};
use crate::icons::{self, Icon};
use crate::network::presence;
use crate::reading::Refusal;
use crate::shield::{Shield, OLD};
use crate::theme::{self, pal, Kind, Tone};
use crate::worker::CheckNews;
use crate::{issues, trf};
use bsip_core::scan::StopFlag;
use bsip_core::security::judge::Issue;
use bsip_core::site::Presence;
use eframe::egui::{vec2, Rect, Stroke, Ui};
use std::time::Instant;

const DAY: i64 = 86_400;

/// The parts of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Issues,
    Issue(Issue),
    Services,
    Certificates,
    Flaws,
}

#[derive(Default)]
pub struct SecurityUi {
    pub view: View,
    /// Shows what the user accepted instead of what is open.
    pub accepted: bool,
    pub filter: services::Filter,
    pub search: String,
}

/// A check that runs now.
pub struct Running {
    pub site: i64,
    pub stop: StopFlag,
    pub started: Instant,
    pub order: Order,
    /// None until the app knows that this is the right network.
    pub total: Option<usize>,
    pub done: usize,
    pub services: usize,
    pub dangers: usize,
    pub certificates: usize,
}

impl Running {
    /// Seconds that are left, as far as one can say.
    fn left(&self) -> Option<i64> {
        let total = self.total.filter(|_| self.done > 0)?;
        let one = self.started.elapsed().as_secs_f32() / self.done as f32;
        Some((one * total.saturating_sub(self.done) as f32) as i64)
    }

    /// `61 trên 96 thiết bị, còn khoảng 1 phút.`
    pub fn progress(&self) -> String {
        let Some(total) = self.total else {
            return tr("Đang xem máy ở mạng nào.", "Finding out which network this is.").into();
        };
        let left = self.left().map(|s| match s {
            ..45 => tr("sắp xong", "nearly done").to_string(),
            _ => trf!("còn khoảng {}", "about {} left", how_long(s.max(60))),
        });
        let left = left.map(|l| format!(", {l}")).unwrap_or_default();
        trf!("{} trên {} thiết bị{}.", "{} of {} devices{}.", self.done, total, left)
    }

    pub fn share(&self) -> f32 {
        self.done as f32 / self.total.unwrap_or(0).max(1) as f32
    }
}

/// Why a check did not begin.
fn refusal_text(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NoNetwork => tr(
            "Máy này chưa kết nối mạng, nên chưa kiểm tra.",
            "This computer is not in a network, so nothing was checked.",
        ),
        Refusal::Elsewhere => tr(
            "Máy đang ở mạng khác, nên chưa kiểm tra. Gateway không khớp địa điểm này.",
            "This is another network, so nothing was checked. The gateway is not that of the site.",
        ),
        Refusal::Unclear => tr(
            "Chưa chắc đây là địa điểm này, nên chưa kiểm tra. Hãy ghi MAC của gateway ở màn Địa \
             điểm.",
            "It is not certain that this is the site, so nothing was checked. Write down the MAC \
             address of its gateway on the Sites screen.",
        ),
    }
}

impl App {
    pub fn show_security(&mut self, view: View) {
        self.security_ui.view = view;
        self.security_ui.accepted = false;
    }

    /// What a device is called, and its address behind it when it has a name.
    pub(in crate::screens) fn name_and_ip(&self, device: i64) -> (String, String) {
        let infra = &self.data.infra;
        let ip = infra.ip(device).map(|ip| ip.to_string()).unwrap_or_default();
        (infra.device_name(device), ip)
    }

    /// Icon of a device by its type.
    fn device_icon(&self, device: i64) -> Icon {
        let kind = self.data.infra.known(device).and_then(|k| k.kind);
        super::about::kind_icon(kind)
    }

    /// Asks all devices, or only these. The user has said that it is allowed.
    pub fn check_security(&mut self, only: Option<Vec<i64>>, order: Order) {
        let busy = self.running.is_some() || self.wanted.is_some() || self.identifying;
        if busy {
            let text = tr(
                "Đang quét mạng. Hãy kiểm tra khi quét xong.",
                "A scan is running. Check when it is done.",
            );
            return self.toast(text, Tone::Neutral);
        }
        if self.guarding.is_some() {
            return;
        }
        let site = self.settings.site;
        self.guarding = Some(Running {
            site,
            stop: self.worker.check(site, only, order),
            started: Instant::now(),
            order,
            total: None,
            done: 0,
            services: 0,
            dangers: 0,
            certificates: 0,
        });
    }

    /// Asks some devices again. The first check of a site always begins with the question
    /// whether it is allowed.
    pub(in crate::screens) fn check_again(&mut self, devices: Vec<i64>) {
        if !self.data.shield.is_checked() {
            self.dialog = Some(Dialog::Check(Box::new(asks::Wish::of(devices))));
            return;
        }
        let online = |d: &i64| self.data.infra.known(*d).is_some_and(|k| k.online);
        if !devices.iter().any(online) {
            let text = tr("Các thiết bị này đang tắt.", "These devices are offline.");
            return self.toast(text, Tone::Neutral);
        }
        self.check_security(Some(devices), Order::default());
    }

    pub fn check_news(&mut self, site: i64, news: CheckNews) {
        let Some(running) = self.guarding.as_mut().filter(|r| r.site == site) else { return };
        match news {
            CheckNews::Begun(total) => running.total = Some(total),
            CheckNews::Told { done, services, dangers, certificates } => {
                running.done = done;
                running.services += services;
                running.dangers += dangers;
                running.certificates += certificates;
            }
            CheckNews::Refused(refusal) => {
                self.end_check();
                self.toast(refusal_text(refusal), Tone::Bad);
            }
            CheckNews::Ended { new, stopped, lost } => {
                let (done, total) = (running.done, running.total.unwrap_or(0));
                self.end_check();
                let new = match new {
                    0 => String::new(),
                    n => trf!(" Có {} thay đổi mới.", " {} new changes.", n),
                };
                let (text, tone) = match (lost, stopped) {
                    (true, _) => (
                        tr(
                            "Mất kết nối mạng, nên đã dừng kiểm tra. Kết quả đã có vẫn giữ.",
                            "The network is gone, so the check has stopped. What it found stays.",
                        )
                        .to_string(),
                        Tone::Bad,
                    ),
                    (_, true) => (
                        trf!(
                            "Đã dừng sau {} trên {} thiết bị.{}",
                            "Stopped after {} of {} devices.{}",
                            done,
                            total,
                            new
                        ),
                        Tone::Neutral,
                    ),
                    _ if total == 0 => (
                        tr(
                            "Không có thiết bị nào đang bật để hỏi. Hãy quét mạng trước.",
                            "No device is online. Scan the network first.",
                        )
                        .to_string(),
                        Tone::Neutral,
                    ),
                    _ => (
                        trf!(
                            "Đã kiểm tra bảo mật {}.{}",
                            "Checked the security of {}.{}",
                            count(total, "thiết bị", "device", "devices"),
                            new
                        ),
                        Tone::Good,
                    ),
                };
                self.toast(text, tone);
            }
        }
    }

    pub fn end_check(&mut self) {
        self.guarding = None;
        if matches!(self.dialog, Some(Dialog::Checking)) {
            self.dialog = None;
        }
    }

    pub fn security_screen(&mut self, ui: &mut Ui) {
        // "today" becomes "yesterday", and the check goes on.
        let wait = if self.guarding.is_some() { 500 } else { 30_000 };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(wait));
        let shield = self.data.shield.clone();
        if self.data.site == self.settings.site && !shield.is_checked() {
            return self.security_first(ui);
        }
        match self.security_ui.view {
            View::Issues => self.security_list(ui, &shield),
            View::Issue(issue) => self.security_issue(ui, &shield, issue),
            View::Services => self.security_services(ui, &shield),
            View::Certificates => self.security_certificates(ui, &shield),
            View::Flaws => self.security_flaws(ui, &shield),
        }
    }

    /// The title, the banner and the tabs. Returns the end of the line of the tabs.
    fn security_head(&mut self, ui: &mut Ui, shield: &Shield, rest: &mut Rect) -> Rect {
        let head = line(rest, 34.0, 14.0);
        let now = now();
        let about = match shield.checks.first() {
            None => match shield.checked.values().map(|c| c.time).max() {
                Some(time) => trf!(
                    "Mới kiểm tra {}, {}",
                    "Only {} checked, {}",
                    count(shield.checked.len(), "thiết bị", "device", "devices"),
                    when(time, now)
                ),
                None => String::new(),
            },
            Some(last) => {
                let devices = count(last.devices, "thiết bị", "device", "devices");
                let day = when(last.started, now);
                let day = match day.strip_prefix(tr("Hôm nay ", "Today ")) {
                    Some(_) => trf!("lúc {} hôm nay", "at {} today", clock(last.started)),
                    None => trf!("ngày {}", "on {}", crate::i18n::date(last.started)),
                };
                trf!("Kiểm tra {} {}", "Checked {} {}", devices, day)
            }
        };
        let (mut export, mut again) = (false, false);
        let free = self.guarding.is_none();
        title_line(ui, head, tr("Bảo mật", "Security"), &about, |ui| {
            let label = tr("Kiểm tra lại", "Check again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            again = ui.add_enabled(free, button).clicked();
            let label = tr("Xuất báo cáo", "Export a report");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting, button).clicked();
        });
        if again {
            self.ask_check();
        }
        if export {
            self.dialog = Some(Dialog::ExportSecurity(Default::default()));
        }
        self.security_banner(ui, shield, rest);

        let tabs = line(rest, theme::CONTROL_H, 14.0);
        let view = self.security_ui.view;
        let certificates = certificates::count(shield);
        let items = [
            (View::Issues, tr("Cần xử lý", "To do"), shield.open(now).len()),
            (View::Services, tr("Dịch vụ", "Services"), shield.told.len()),
            (View::Certificates, tr("Chứng chỉ", "Certificates"), certificates),
            (View::Flaws, tr("Lỗ hổng", "Weaknesses"), flaws::lines(shield).len()),
        ];
        let mut then = None;
        let mut left = tabs.left();
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| {
                for (part, label, count) in items {
                    if theme::chip(ui, label, Some(count), view == part).clicked() {
                        then = Some(part);
                    }
                }
                left = ui.min_rect().right();
            });
        });
        if let Some(part) = then {
            self.show_security(part);
            self.security_ui.search.clear();
            self.security_ui.filter = Default::default();
        }
        tabs.with_min_x(left + 12.0)
    }

    /// Opens the question what to check.
    fn ask_check(&mut self) {
        self.dialog = Some(Dialog::Check(Default::default()));
    }

    /// The most important thing to know about the results, if there is one.
    fn security_banner(&mut self, ui: &mut Ui, shield: &Shield, rest: &mut Rect) {
        let p = pal();
        let violet = (p.accent_soft, p.accent_dark);
        let warning = Tone::Warning.colors();
        if let Some(running) = &self.guarding {
            let texts = (tr("Đang kiểm tra bảo mật", "Checking the security"), running.progress());
            let button = theme::button(Kind::Secondary, tr("Xem", "Show"));
            let look = (icons::SECURITY, violet);
            if banner_box(ui, rest, look, (texts.0, &texts.1), Some(button)) {
                self.dialog = Some(Dialog::Checking);
            }
            return;
        }
        let all = self.connections.as_deref().unwrap_or_default();
        let site = self.site();
        if !all.is_empty() && site.map(|s| presence(s, all)) == Some(Presence::Elsewhere) {
            let texts = (
                tr("Máy đang ở nơi khác", "This computer is elsewhere"),
                tr(
                    "Không kiểm tra khi gateway không khớp địa điểm. Đây là kết quả của lần trước.",
                    "Nothing is checked while the gateway is another one. These results are older.",
                ),
            );
            banner_box(ui, rest, (icons::PLACE, warning), texts, None);
            return;
        }
        if !shield.is_checked() {
            return;
        }
        let silent = shield.checked.iter().filter(|(_, c)| c.silent).map(|(id, _)| *id);
        if let Some(device) = silent.filter(|d| self.data.infra.known(*d).is_some()).min() {
            let title = trf!(
                "{} ngừng trả lời giữa chừng",
                "{} stopped answering",
                self.data.infra.device_name(device)
            );
            let text = tr(
                "Phần mềm đã dừng hỏi thiết bị này. Hãy xem nó có cần khởi động lại không.",
                "The app stopped asking it. Please look whether it has to be started again.",
            );
            let button = theme::button(Kind::Secondary, tr("Xem thiết bị", "Show the device"));
            let look = (icons::UNPLUG, Tone::Bad.colors());
            if banner_box(ui, rest, look, (&title, text), Some(button)) {
                self.attempt(Then::Show(device));
            }
            return;
        }
        let old = shield.time().map(|t| (now() - t) / DAY).filter(|days| *days > OLD);
        if let Some(days) = old {
            let title = trf!("Kết quả đã {} ngày", "The results are {} days old", days);
            let text = tr(
                "Mạng có thể đã khác. Nên kiểm tra lại mỗi tháng một lần.",
                "The network may have changed. Once a month is a good habit.",
            );
            let label = tr("Kiểm tra lại", "Check again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            if banner_box(ui, rest, (icons::CLOCK, violet), (&title, text), Some(button)) {
                self.ask_check();
            }
            return;
        }
        if self.file.is_missing() && self.settings.flaws_compare {
            let title = tr("Chưa có dữ liệu lỗ hổng", "The list of known weaknesses is missing");
            let text = tr(
                "Các mục khác vẫn kiểm tra được. Chỉ thiếu phần đối chiếu CVE.",
                "Everything else works. Only the comparison with CVE numbers is missing.",
            );
            let label = tr("Tải về", "Download");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            if banner_box(ui, rest, (icons::DATA, warning), (title, text), Some(button)) {
                self.open_file_dialog();
            }
        }
    }

    /// What this screen is for, at a site that nobody has checked.
    fn security_first(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let about = tr(
            "Chưa kiểm tra lần nào ở địa điểm này",
            "This site was never checked",
        );
        title_line(ui, head, tr("Bảo mật", "Security"), about, |_| {});
        let shield = self.data.shield.clone();
        self.security_banner(ui, &shield, &mut rest);
        theme::card_at(ui.painter(), rest);
        let online = self.online_devices().len();
        let size = vec2(rest.width().min(700.0), rest.height().min(470.0));
        let inner = Rect::from_center_size(rest.center(), size);
        let mut middle = inner.top();
        let mut say = |ui: &Ui, text: &str, font: eframe::egui::FontId, color, height: f32| {
            let galley = ui.painter().layout(text.into(), font, color, inner.width());
            let at = eframe::egui::pos2(inner.center().x - galley.size().x / 2.0, middle);
            ui.painter().galley(at, galley, color);
            middle += height;
        };
        let tile = Rect::from_center_size(
            eframe::egui::pos2(inner.center().x, inner.top() + 32.0),
            vec2(64.0, 64.0),
        );
        theme::icon_tile(ui.painter(), tile, icons::SECURITY, theme::Tile::Magenta.colors());
        say(ui, "", theme::regular(13.0), p.text, 84.0);
        let title = tr("Xem mạng này có chỗ nào hở", "See where this network is open");
        say(ui, title, theme::bold(19.0), p.text, 32.0);
        let text = tr(
            "Phần mềm đọc những gì các dịch vụ tự nói ra, rồi chỉ ra chỗ cần sửa và cách sửa.",
            "The app reads what the services say, and tells what to repair and how.",
        );
        say(ui, text, theme::regular(13.5), p.text2, 40.0);

        let columns = [
            (
                tr("Sẽ làm", "What it does"),
                (icons::CHECK, Tone::Good),
                [
                    tr("Đọc phiên bản của từng dịch vụ", "Read the version of every service"),
                    tr("Tìm Telnet, SMB 1, VNC và TLS cũ", "Find Telnet, SMB 1, VNC and old TLS"),
                    tr("Xem hạn của chứng chỉ", "See when certificates end"),
                    tr("Đối chiếu với lỗ hổng đã biết", "Compare with known weaknesses"),
                ],
            ),
            (
                tr("Không bao giờ làm", "What it never does"),
                (icons::CLOSE, Tone::Bad),
                [
                    tr("Đăng nhập hay thử mật khẩu", "Log in or try passwords"),
                    tr("Thử khai thác lỗ hổng", "Try out a weakness"),
                    tr("Thay đổi thiết bị", "Change a device"),
                    tr("Gửi thông tin mạng của bạn ra ngoài", "Send anything about your network"),
                ],
            ),
        ];
        let top = middle;
        let width = (inner.width() - 16.0) / 2.0;
        for (i, (title, (icon, tone), texts)) in columns.into_iter().enumerate() {
            let min = eframe::egui::pos2(inner.left() + i as f32 * (width + 16.0), top);
            let card = Rect::from_min_size(min, vec2(width, 186.0));
            let edge = Stroke::new(1.0_f32, p.border);
            let round = eframe::egui::CornerRadius::same(12);
            let inside = eframe::egui::StrokeKind::Inside;
            ui.painter().rect_stroke(card, round, edge, inside);
            let at = card.min + vec2(20.0, 28.0);
            theme::text(ui.painter(), at, width - 40.0, title, theme::semi(14.5), p.text);
            for (n, text) in texts.into_iter().enumerate() {
                let at = card.min + vec2(20.0, 62.0 + 32.0 * n as f32);
                let (bg, fg) = tone.colors();
                let center = at + vec2(11.0, 0.0);
                ui.painter().circle_filled(center, 11.0, bg);
                theme::icon(ui.painter(), icon, center, 12.0, fg);
                let at = at + vec2(32.0, 0.0);
                theme::text(ui.painter(), at, width - 66.0, text, theme::regular(13.0), p.text);
            }
        }
        let (mut start, mut load) = (false, false);
        let first = theme::button(Kind::Secondary, tr("Tải dữ liệu lỗ hổng", "Get the weaknesses"))
            .icon(icons::DATA);
        let second = theme::button(Kind::Primary, tr("Bắt đầu kiểm tra", "Start the check"))
            .icon(icons::SECURITY);
        let missing = self.file.is_missing();
        let first_w = if missing { first.natural_width(ui) + 10.0 } else { 0.0 };
        let all = first_w + second.natural_width(ui);
        let min = eframe::egui::pos2(inner.center().x - all / 2.0, top + 206.0);
        let ready = online > 0 && self.guarding.is_none();
        theme::at(ui, Rect::from_min_size(min, vec2(all + 4.0, theme::CONTROL_H)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                load = missing && ui.add(first).clicked();
                start = ui.add_enabled(ready, second).clicked();
            });
        });
        middle = min.y + theme::CONTROL_H + 14.0;
        let text = match online {
            0 => tr(
                "Hãy quét mạng trước, để biết thiết bị nào đang bật.",
                "Scan the network first, so that the app knows which devices are online.",
            )
            .to_string(),
            n => trf!(
                "{} đang bật, mất {}.",
                "{} online, takes {}.",
                count(n, "thiết bị", "device", "devices"),
                issues::about_time(shield.seconds)
            ),
        };
        let galley = ui.painter().layout_no_wrap(text, theme::regular(12.5), p.text2);
        let at = eframe::egui::pos2(inner.center().x - galley.size().x / 2.0, middle);
        ui.painter().galley(at, galley, p.text2);
        if start {
            self.ask_check();
        }
        if load {
            self.open_file_dialog();
        }
    }

    /// The devices that answered lately, which are the ones that can be asked.
    pub(in crate::screens) fn online_devices(&self) -> Vec<i64> {
        self.rows.iter().filter(|r| r.online).filter_map(|r| r.device).collect()
    }
}
