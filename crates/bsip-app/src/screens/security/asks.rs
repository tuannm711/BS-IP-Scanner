//! The questions of the Security screen.

use super::issue::quote;
use super::Running;
use crate::app::{App, Dialog, Then};
use crate::checking::Order;
use crate::i18n::{count, date, now, tr};
use crate::icons::{self, Icon};
use crate::screens::about::kind_icon;
use crate::screens::dialogs::{action, actions, field, modal, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::scan::hint_box;
use crate::shield;
use crate::theme::{self, pal, Kind, Tone};
use crate::{flaws, issues, trf};
use bsip_core::device::State;
use bsip_core::security::judge::{Danger, Issue};
use bsip_core::security::known::Fit;
use bsip_core::security::{Group, Service};
use chrono::{Local, Months, TimeZone};
use eframe::egui::{
    self, pos2, vec2, CornerRadius, Frame, Margin, Rect, ScrollArea, Sense, Stroke, Ui,
};

/// Lines of a name and a value in a box.
pub(in crate::screens) fn facts(ui: &mut Ui, lines: &[(&str, String)]) {
    let p = pal();
    boxed(ui, |ui| {
        for (i, (name, value)) in lines.iter().enumerate() {
            let size = vec2(ui.available_width(), 40.0);
            let (rect, hit) = ui.allocate_exact_size(size, Sense::hover());
            if i > 0 {
                let line = Stroke::new(1.0_f32, p.border_soft);
                ui.painter().hline(rect.x_range(), rect.top(), line);
            }
            let at = rect.left_center() + vec2(14.0, 0.0);
            theme::text(ui.painter(), at, 128.0, name, theme::regular(13.0), p.text2);
            let at = at + vec2(142.0, 0.0);
            let room = rect.right() - at.x - 12.0;
            let done = theme::text(ui.painter(), at, room, value, theme::semi(13.0), p.text);
            if done.width() > room - 14.0 {
                hit.on_hover_text(value);
            }
        }
    });
}

pub(in crate::screens) fn boxed(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let edge = Stroke::new(1.0_f32, pal().border);
    Frame::new().stroke(edge).corner_radius(CornerRadius::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Whom {
    #[default]
    Online,
    Strange,
    Own,
}

/// What the user wants to have checked.
#[derive(Debug, Clone, Default)]
pub struct Wish {
    pub whom: Whom,
    pub own: Vec<i64>,
    pub order: Order,
    /// The owner of the network agrees. Asked every time.
    pub allowed: bool,
}

impl Wish {
    pub fn of(devices: Vec<i64>) -> Self {
        Self { whom: Whom::Own, own: devices, ..Self::default() }
    }
}

/// A box to tick, with a line that explains it.
pub(in crate::screens) fn topic(
    ui: &mut Ui,
    on: &mut bool,
    enabled: bool,
    title: &str,
    about: &str,
) {
    let p = pal();
    let size = vec2(ui.available_width(), 38.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.add_enabled_ui(enabled, |ui| {
        let square = Rect::from_center_size(rect.left_top() + vec2(8.0, 10.0), vec2(24.0, 24.0));
        let id = ui.id().with(title);
        let mut shown = *on && enabled;
        if theme::check_at(ui, square, id, &mut shown).clicked() {
            *on = shown;
        }
        let words = rect.with_min_x(square.right());
        if ui.interact(words, id.with("words"), Sense::click()).clicked() {
            *on = !*on;
        }
        let at = rect.left_top() + vec2(26.0, 10.0);
        let room = rect.width() - 26.0;
        theme::text(ui.painter(), at, room, title, theme::semi(13.0), p.text);
        let at = at + vec2(0.0, 18.0);
        theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
    });
}

pub fn check(app: &mut App, ctx: &egui::Context, wish: &mut Wish) -> bool {
    let p = pal();
    let mut answer = None;
    let online = app.online_devices();
    let is_strange = |r: &&crate::model::Row| r.online && r.state != State::Approved;
    let strange: Vec<i64> = app.rows.iter().filter(is_strange).filter_map(|r| r.device).collect();
    wish.own.retain(|d| online.contains(d));
    let chosen = match wish.whom {
        Whom::Online => online.len(),
        Whom::Strange => strange.len(),
        Whom::Own => wish.own.len(),
    };
    let closed = modal(ctx, "check", |ui| {
        ui.spacing_mut().item_spacing.y = 14.0;
        let title = tr("Kiểm tra bảo mật", "Check the security");
        let about = trf!(
            "{}. Chỉ đọc những gì dịch vụ tự nói ra, không đăng nhập.",
            "{}. It only reads what the services say, and never logs in.",
            app.site().map_or("", |s| &s.name)
        );
        head(ui, icons::SECURITY, violet(), title, &about);
        named(ui, tr("Thiết bị", "Devices"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let own = (wish.whom == Whom::Own).then_some(wish.own.len());
                let items = [
                    (Whom::Online, tr("Đang bật", "Online"), Some(online.len())),
                    (Whom::Strange, tr("Thiết bị lạ", "Not approved"), Some(strange.len())),
                    (Whom::Own, tr("Tự chọn", "My choice"), own),
                ];
                for (whom, label, count) in items {
                    if theme::chip(ui, label, count, wish.whom == whom).clicked() {
                        wish.whom = whom;
                    }
                }
            });
        });
        if wish.whom == Whom::Own {
            choose(ui, app, &mut wish.own);
        }
        named(ui, tr("Kiểm tra những gì", "What to check"), |ui| {
            // The switched part of a topic counts as a line of its own.
            ui.spacing_mut().item_spacing.y = 4.0;
            let topics = &mut wish.order.topics;
            topic(
                ui,
                &mut topics.versions,
                true,
                tr("Phiên bản của dịch vụ", "Versions of the services"),
                tr(
                    "Đọc lời chào của SSH, web, chia sẻ tệp, camera, cơ sở dữ liệu",
                    "The greetings of SSH, web, files, cameras and databases",
                ),
            );
            topic(
                ui,
                &mut topics.protocols,
                true,
                tr("Giao thức cũ và cổng rủi ro", "Old protocols and risky ports"),
                "Telnet, FTP, SMB 1, VNC, Remote Desktop",
            );
            topic(
                ui,
                &mut topics.encryption,
                true,
                tr("Mã hoá và chứng chỉ", "Encryption and certificates"),
                tr(
                    "Phiên bản TLS, độ dài khoá, ngày hết hạn",
                    "Versions of TLS, length of the key, when it ends",
                ),
            );
            let day = app.file.day().map(flaws::day);
            let about = match &day {
                Some(day) => trf!(
                    "Dữ liệu ngày {}, có sẵn trên máy này",
                    "Data of {}, on this computer",
                    day
                ),
                None => tr("Chưa có dữ liệu trên máy này", "There is no data yet").into(),
            };
            let title = tr("Đối chiếu lỗ hổng đã biết", "Compare with known weaknesses");
            topic(ui, &mut app.settings.flaws_compare, day.is_some(), title, &about);
        });
        let name = tr("Nhẹ nhàng với thiết bị dễ treo", "Gentle with fragile devices");
        let about = tr(
            "Máy in, camera và thiết bị cũ: mỗi lần một kết nối. Không bao giờ gửi gì tới cổng \
             9100.",
            "Printers, cameras and old devices: one connection at a time. Never anything to port \
             9100.",
        );
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.set_width(ui.available_width() - 56.0);
                theme::label(ui, name, theme::semi(13.0), p.text);
                theme::label(ui, about, theme::regular(12.5), p.text2);
            });
            let rest = ui.available_rect_before_wrap();
            theme::at_right(ui, rest.with_max_y(rest.top() + 50.0), |ui| {
                theme::toggle(ui, &mut wish.order.gentle);
            });
        });
        let text = tr(
            "Tường lửa hoặc phần mềm diệt virus ở nơi này có thể báo động khi thấy kiểm tra. Nên \
             báo trước cho người phụ trách.",
            "A firewall or a virus scanner may raise an alarm when it sees this. Tell the person \
             in charge before.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let label = tr(
            "Chủ mạng đã cho phép kiểm tra bảo mật ở đây",
            "The owner of the network allows this check",
        );
        theme::check(ui, &mut wish.allowed, label);
        let t = wish.order.topics;
        let any = t.versions || t.protocols || t.encryption;
        let seconds = app.data.shield.seconds * chosen as u64 / online.len().max(1) as u64;
        let label = trf!("Bắt đầu, {}", "Start, {}", issues::about_time(seconds));
        let ready = wish.allowed && any && chosen > 0 && app.guarding.is_none();
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, &label, true).enabled(ready),
            ],
        );
        if online.is_empty() {
            let text = tr("Hãy quét mạng trước.", "Scan the network first.");
            theme::label(ui, text, theme::regular(12.5), p.text2);
        }
    });
    if answer == Some(1) {
        let only = match wish.whom {
            Whom::Online => None,
            Whom::Strange => Some(strange),
            Whom::Own => Some(std::mem::take(&mut wish.own)),
        };
        app.check_security(only, wish.order);
        if app.guarding.is_some() {
            app.dialog = Some(Dialog::Checking);
        }
    }
    answer.is_none() && !closed
}

/// The devices that are online, each with a box to tick.
fn choose(ui: &mut Ui, app: &App, chosen: &mut Vec<i64>) {
    let p = pal();
    let rows: Vec<_> =
        app.rows.iter().filter(|r| r.online).filter_map(|r| Some((r.device?, r))).collect();
    let height = (ui.ctx().screen_rect().height() - 720.0).clamp(96.0, 224.0);
    boxed(ui, |ui| {
        let area = ScrollArea::vertical().id_salt("own").max_height(height);
        area.show_rows(ui, 32.0, rows.len(), |ui, range| {
            for i in range {
                let (id, row) = rows[i];
                let size = vec2(ui.available_width(), 32.0);
                let (rect, hit) = ui.allocate_exact_size(size, Sense::click());
                let mut on = chosen.contains(&id);
                let center = rect.left_center() + vec2(22.0, 0.0);
                let square = Rect::from_center_size(center, vec2(24.0, 24.0));
                let ticked = theme::check_at(ui, square, ui.id().with(("own", id)), &mut on);
                if ticked.clicked() || hit.clicked() {
                    match chosen.iter().position(|d| *d == id) {
                        Some(place) => drop(chosen.remove(place)),
                        None => chosen.push(id),
                    }
                }
                let at = rect.left_center() + vec2(50.0, 0.0);
                theme::icon(ui.painter(), kind_icon(row.kind()), at, 15.0, p.text2);
                let ip = row.ip.to_string();
                let end = rect.right() - 130.0;
                let at = at + vec2(16.0, 0.0);
                let name = crate::screens::name_of(row).0;
                theme::text(ui.painter(), at, end - at.x, name, theme::semi(13.0), p.text);
                let at = pos2(end + 10.0, at.y);
                theme::text(ui.painter(), at, 116.0, &ip, theme::mono(12.0), p.text2);
            }
        });
    });
}

/// How far the check is.
pub fn checking(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let mut answer = None;
    let Some(running) = &app.guarding else { return false };
    let compares = app.settings.flaws_compare && app.file.day().is_some();
    let closed = modal(ctx, "checking", |ui| {
        let title = tr("Đang kiểm tra bảo mật", "Checking the security");
        head(ui, icons::SECURITY, violet(), title, &running.progress());
        super::file::progress_bar(ui, running.share());
        boxed(ui, |ui| {
            for (i, (title, about, state)) in parts(running, compares).iter().enumerate() {
                let size = vec2(ui.available_width(), 52.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if i > 0 {
                    let line = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(rect.x_range(), rect.top(), line);
                }
                let width = theme::width_of(ui, state, theme::semi(12.0)) + 26.0;
                let at = rect.right_center() - vec2(width + 14.0, 0.0);
                theme::badge_at(ui.painter(), at, width, state, Tone::Neutral);
                let room = at.x - rect.left() - 28.0;
                let at = rect.left_center() + vec2(14.0, 0.0);
                let up = at - vec2(0.0, 9.0);
                theme::text(ui.painter(), up, room, title, theme::semi(13.0), p.text);
                let low = at + vec2(0.0, 9.0);
                theme::text(ui.painter(), low, room, about, theme::regular(12.5), p.text2);
            }
        });
        let text = tr(
            "Bạn vẫn dùng các màn khác được. Dừng lại thì kết quả đã có vẫn giữ.",
            "You can go on with the other screens. If you stop it, what was found stays.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
        let stopping = running.stop.is_set();
        let label = match stopping {
            true => tr("Đang dừng", "Stopping"),
            false => tr("Dừng", "Stop"),
        };
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, label, true).icon(icons::STOP).enabled(!stopping),
                action(Kind::Soft, tr("Ẩn đi", "Hide"), true),
            ],
        );
    });
    if answer == Some(0) {
        running.stop.stop();
        return true;
    }
    answer.is_none() && !closed
}

fn parts(running: &Running, compares: bool) -> Vec<(&'static str, String, &'static str)> {
    let doing = tr("Đang làm", "Under way");
    let skipped = tr("Bỏ qua", "Left out");
    let state = |on: bool| if on { doing } else { skipped };
    let topics = running.order.topics;
    vec![
        (
            tr("Phiên bản của dịch vụ", "Versions of the services"),
            count(running.services, "dịch vụ", "service", "services"),
            state(topics.versions),
        ),
        (
            tr("Giao thức cũ và cổng rủi ro", "Old protocols and risky ports"),
            count(running.dangers, "vấn đề", "danger", "dangers"),
            state(topics.protocols),
        ),
        (
            tr("Mã hoá và chứng chỉ", "Encryption and certificates"),
            count(running.certificates, "chứng chỉ", "certificate", "certificates"),
            state(topics.encryption),
        ),
        (
            tr("Đối chiếu lỗ hổng đã biết", "Compare with known weaknesses"),
            match compares {
                true => tr("Sau khi có đủ phiên bản", "When all versions are known").into(),
                false => tr("Chưa có dữ liệu, hoặc đang tắt", "No data, or turned off").into(),
            },
            if compares { tr("Chưa tới", "Later") } else { skipped },
        ),
    ]
}

/// A danger that the user wants to live with for some time.
pub struct Risk {
    issue: Issue,
    title: String,
    /// The device, or 0 for all.
    device: Option<i64>,
    reason: String,
    months: u32,
}

impl Risk {
    pub fn new(issue: Issue, title: String) -> Self {
        Self { issue, title, device: None, reason: String::new(), months: 3 }
    }
}

/// The same day of a later month.
fn later(now: i64, months: u32) -> i64 {
    let day = Local.timestamp_opt(now, 0).single();
    let then = day.and_then(|d| d.checked_add_months(Months::new(months)));
    then.map_or(now + i64::from(months) * 30 * 86_400, |d| d.timestamp())
}

pub fn accept(app: &mut App, ctx: &egui::Context, risk: &mut Risk) -> bool {
    let shield = app.data.shield.clone();
    let now = now();
    let open = shield.open(now);
    let all: Vec<&Danger> = open.get(&risk.issue).cloned().unwrap_or_default();
    let devices = shield::devices(&all);
    let Some(first) = devices.first() else { return false };
    // One device at a time, unless the user says otherwise.
    let device = *risk.device.get_or_insert(*first);
    let until = later(now, risk.months);
    let mut answer = None;
    let closed = modal(ctx, "accept", |ui| {
        let title = tr("Chấp nhận rủi ro này", "Live with this risk");
        let about = trf!(
            "{}. Vấn đề ra khỏi danh sách cho tới ngày xem lại.",
            "{}. It leaves the list until the day you choose.",
            risk.title
        );
        head(ui, icons::PAUSE, Tone::Warning.colors(), title, &about);
        named(ui, tr("Áp dụng cho", "For"), |ui| {
            let one = |d: &i64| {
                let (name, ip) = app.name_and_ip(*d);
                let text = if name == ip { ip } else { format!("{name}, {ip}") };
                (*d, text)
            };
            let mut items: Vec<_> = devices.iter().map(one).collect();
            if items.len() > 1 {
                let text = trf!("Cả {} thiết bị", "All {} devices", items.len());
                items.push((0, text));
            }
            let width = ui.available_width();
            if let Some(picked) = theme::select(ui, "accept-for", width, device, &items) {
                risk.device = Some(picked);
            }
        });
        let width = ui.available_width();
        let hint = tr("Ví dụ: máy cũ, sẽ thay trong quý sau", "For example: replaced next quarter");
        field(ui, tr("Lý do", "Reason"), &mut risk.reason, hint, width, false);
        named(ui, tr("Xem lại sau", "Look at it again after"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let items = [
                    (1, tr("1 tháng", "1 month")),
                    (3, tr("3 tháng", "3 months")),
                    (6, tr("6 tháng", "6 months")),
                    (12, tr("1 năm", "1 year")),
                ];
                theme::choice(ui, &mut risk.months, &items);
            });
        });
        let text = trf!(
            "Tới {}, vấn đề hiện lại nếu vẫn còn. Báo cáo luôn ghi rõ những rủi ro đã chấp nhận và \
             lý do.",
            "On {} it comes back if it is still there. Reports always name the accepted risks and \
             the reasons.",
            date(until)
        );
        hint_box(ui, Tone::Neutral, Some(icons::CALENDAR), &text);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Chấp nhận", "Accept"), true)
                    .enabled(!risk.reason.trim().is_empty()),
            ],
        );
    });
    if answer == Some(1) {
        let device = risk.device.unwrap_or(device);
        let mine = |d: &&&Danger| device == 0 || d.device == device;
        let dangers: Vec<Danger> = all.iter().filter(mine).map(|d| (*d).clone()).collect();
        let reason = risk.reason.trim().to_string();
        app.worker.accept(app.settings.site, dangers, reason, until);
        let text = trf!("Đã chấp nhận tới {}.", "Accepted until {}.", date(until));
        app.toast(text, Tone::Neutral);
        // Nothing is left to see on the page of this danger.
        if device == 0 || devices.len() == 1 {
            app.attempt(Then::Shield(super::View::Issues));
        }
    }
    answer.is_none() && !closed
}

pub fn note(app: &mut App, ctx: &egui::Context, issue: Issue, text: &mut String) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "danger-note", |ui| {
        let title = tr("Ghi chú của bạn", "Your notes");
        head(ui, icons::EDIT, violet(), title, issues::title(issue));
        let hint = tr(
            "Hẹn với khách, người sẽ sửa hoặc lý do chưa sửa",
            "Who will repair it, when, or why not yet",
        );
        let width = ui.available_width();
        let edit = egui::TextEdit::multiline(text).desired_rows(5).desired_width(width - 20.0);
        let hint = egui::RichText::new(hint).color(pal().text2);
        let edit = edit.hint_text(hint).margin(Margin::symmetric(10, 8));
        let response = ui.add(edit);
        if ui.memory(|m| m.focused().is_none()) {
            response.request_focus();
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                // Enter begins a line, so it cannot save.
                action(Kind::Primary, tr("Lưu", "Save"), true),
            ],
        );
        if answer == Some(1) && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            answer = None;
        }
    });
    if answer == Some(1) {
        app.worker.save_danger_note(app.settings.site, issue, text.trim().to_string());
    }
    answer.is_none() && !closed
}

fn service_icon(service: &Service) -> Icon {
    use bsip_core::security::Kind as K;
    match service.kind {
        K::Camera => icons::CAMERA,
        K::Database => icons::DATA,
        kind => match kind.group() {
            Group::Remote => icons::TERMINAL,
            Group::Files => icons::NAS,
            Group::Web => icons::GLOBE,
            Group::Other => icons::SOCKET,
        },
    }
}

/// What one service said, word by word.
pub fn service(app: &mut App, ctx: &egui::Context, device: i64, port: u16) -> bool {
    let shield = app.data.shield.clone();
    let mut told = shield.told.iter().filter(|t| (t.device, t.service.port) == (device, port));
    let Some(told) = told.next() else { return false };
    let one = &told.service;
    let mut answer = None;
    let closed = modal(ctx, "service", |ui| {
        let (name, ip) = app.name_and_ip(device);
        let kind = app.service_name(told);
        let title = trf!("{} trên {}", "{} on {}", kind, name);
        let about = trf!("{}, cổng {}", "{}, port {}", ip, port);
        head(ui, service_icon(one), violet(), &title, &about);
        let products: Vec<_> = one.products.iter().map(|p| p.text()).collect();
        let program = match products.is_empty() {
            true => issues::program(one),
            false => Some(products.join(", ")),
        };
        let none = || tr("Không cho biết", "It does not say").to_string();
        let mut lines = vec![(tr("Phần mềm", "Software"), program.unwrap_or_else(none))];
        if !one.system.is_empty() {
            let text = trf!("{}, theo lời chào", "{}, as it says", one.system);
            lines.push((tr("Hệ điều hành", "System"), text));
        }
        let (way, _) = super::services::encryption(one);
        lines.push((tr("Mã hoá", "Encryption"), way));
        if let Some(c) = one.tls.as_ref().and_then(|t| t.certificate.as_ref()) {
            let text = trf!("{}, tới {}", "{}, until {}", c.subject, date(c.until));
            lines.push((tr("Chứng chỉ", "Certificate"), text));
        }
        let fits: Vec<_> = shield.weaknesses_at(device, port).map(|w| w.fit).collect();
        let text = match fits.len() {
            _ if shield.judged.uncompared.contains(&(device, port)) => {
                tr("Chưa đối chiếu được", "It could not be compared").to_string()
            }
            _ if shield.data.is_none() => tr("Chưa có dữ liệu", "No data yet").into(),
            0 => tr("Không thấy", "None found").into(),
            n if fits.iter().all(|f| *f == Fit::MaybeRepaired) => {
                trf!("{}, có thể đã vá", "{}, maybe repaired", n)
            }
            n => n.to_string(),
        };
        lines.push((tr("Lỗ hổng", "Weaknesses"), text));
        lines.push((tr("Thấy lần đầu", "First seen"), date(told.first)));
        facts(ui, &lines);
        let height = (ctx.screen_rect().height() - 520.0).clamp(80.0, 260.0);
        let words = match one.text.is_empty() {
            true => tr("(Không trả lời gì)", "(It said nothing)"),
            false => one.text.as_str(),
        };
        ScrollArea::vertical().id_salt("words").max_height(height).show(ui, |ui| {
            quote(ui, tr("Nguyên văn", "In its own words"), words);
        });
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Chép", "Copy"), true).icon(icons::COPY),
                action(Kind::Soft, tr("Xem thiết bị", "Show the device"), true)
                    .icon(icons::DEVICES),
                action(Kind::Primary, tr("Đóng", "Close"), true),
            ],
        );
    });
    match answer {
        Some(0) => {
            ctx.copy_text(one.text.clone());
            app.toast(tr("Đã chép.", "Copied."), Tone::Good);
            return true;
        }
        Some(1) => app.attempt(Then::Show(device)),
        _ => {}
    }
    answer.is_none() && !closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_have_different_lengths() {
        let at = |m, d| Local.with_ymd_and_hms(2027, m, d, 9, 0, 0).unwrap().timestamp();
        assert_eq!(later(at(1, 31), 1), at(2, 28));
        assert_eq!(later(at(1, 25), 3), at(4, 25));
    }
}
