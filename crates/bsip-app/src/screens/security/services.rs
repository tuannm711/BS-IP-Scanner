//! What every open port said about itself.

use super::certificates::tls_text;
use super::View;
use crate::app::{App, Dialog, Then};
use crate::i18n::{date, now, tr};
use crate::icons;
use crate::screens::empty;
use crate::shield::Shield;
use crate::theme::{self, pal, Column, Kind as Look, MenuItem, Tone};
use crate::{issues, trf};
use bsip_core::security::judge::{is_managed, Danger, Issue, Level};
use bsip_core::security::known::Fit;
use bsip_core::security::{Group, Kind, Mark, Service};
use bsip_core::store::Told;
use eframe::egui::{vec2, Ui};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Of(Group),
    /// Those that could not be compared with the known weaknesses.
    Uncompared,
}

fn group_name(group: Group) -> &'static str {
    match group {
        Group::Remote => tr("Điều khiển từ xa", "Remote control"),
        Group::Files => tr("Chia sẻ tệp", "Files"),
        Group::Web => tr("Trang web", "Web pages"),
        Group::Other => tr("Khác", "Other"),
    }
}

/// How the way to a service is protected. True when it is not and should be.
pub fn encryption(service: &Service) -> (String, bool) {
    let none = || tr("Không", "None").to_string();
    let versions = service.tls.as_ref().map(|t| tls_text(&t.versions));
    let versions = versions.filter(|v| !v.is_empty());
    match service.kind {
        Kind::Ssh if service.has(Mark::Ssh1) => ("SSH 1".into(), true),
        Kind::Ssh => ("SSH 2.0".into(), false),
        Kind::Rdp if service.has(Mark::NoNla) => {
            (tr("Không xác thực trước", "No check before").into(), true)
        }
        Kind::Rdp if service.tls.is_some() => {
            (tr("TLS, có xác thực trước", "TLS, checked before").into(), false)
        }
        Kind::Smb if service.text.contains("3.") => {
            (tr("Có, từ SMB 3", "Yes, from SMB 3").into(), false)
        }
        Kind::Web if service.has(Mark::ToSecure) => {
            (tr("Chuyển sang HTTPS", "Leads to HTTPS").into(), false)
        }
        _ if versions.is_some() => (versions.unwrap_or_default(), false),
        Kind::Telnet | Kind::Ftp | Kind::Web | Kind::Smb => (none(), true),
        Kind::Vnc => (none(), service.has(Mark::NoPassword)),
        Kind::Rdp | Kind::Other => (tr("Không rõ", "Unknown").into(), false),
        _ => (none(), false),
    }
}

/// In one or two words, what the app thinks of a service.
pub fn rating(shield: &Shield, told: &Told, now: i64) -> (&'static str, Tone) {
    let all: Vec<&Danger> = shield.at(told.device, told.service.port).collect();
    let open = all.iter().filter(|d| shield.acceptance(d, now).is_none());
    // The dangers have the order of the list, the worst first.
    let Some(worst) = open.min_by_key(|d| Issue::ALL.iter().position(|i| *i == d.issue)) else {
        return match all.is_empty() {
            true => (tr("Ổn", "Good"), Tone::Good),
            false => (tr("Đã chấp nhận", "Accepted"), Tone::Neutral),
        };
    };
    let text = match worst.issue {
        Issue::Exploited => tr("Đang bị lợi dụng", "Being attacked"),
        Issue::NoPassword => tr("Không mật khẩu", "No password"),
        Issue::Smb1 => tr("SMB cũ", "Old SMB"),
        Issue::Flaw => {
            let mut fits = shield.weaknesses_at(told.device, told.service.port).map(|w| w.fit);
            match fits.all(|f| f == Fit::MaybeRepaired) {
                true => tr("Có thể đã vá", "Maybe repaired"),
                false => tr("Có lỗ hổng", "Weakness"),
            }
        }
        Issue::Certificate => match worst.until().is_some_and(|t| t < now) {
            true => tr("Đã hết hạn", "Has ended"),
            false => tr("Sắp hết hạn", "Ends soon"),
        },
        Issue::OldTls => tr("TLS cũ", "Old TLS"),
        Issue::WeakKey => tr("Khoá yếu", "Weak key"),
        Issue::Ssh1 => tr("SSH cũ", "Old SSH"),
        issue if issue.level() == Level::Advice => tr("Gợi ý", "Hint"),
        _ => tr("Cần xem", "Look at it"),
    };
    (text, issues::tone(worst.issue.level()))
}

impl App {
    /// `Trang quản lý`
    pub(in crate::screens) fn service_name(&self, told: &Told) -> &'static str {
        let kind = self.data.infra.known(told.device).and_then(|k| k.kind);
        issues::service_name(told.service.kind, is_managed(kind))
    }

    /// The services by address and port.
    pub(super) fn all_services<'a>(&self, shield: &'a Shield) -> Vec<&'a Told> {
        let mut all: Vec<&Told> = shield.told.iter().collect();
        all.sort_by_key(|t| (self.data.infra.ip(t.device), t.service.port));
        all
    }

    pub(super) fn security_services(&mut self, ui: &mut Ui, shield: &Shield) {
        let p = pal();
        let mut rest = ui.max_rect();
        let end = self.security_head(ui, shield, &mut rest);
        theme::at_right(ui, end, |ui| {
            let hint = tr("Tìm thiết bị, cổng, phần mềm", "Device, port or software");
            let width = ui.available_width().min(300.0);
            ui.add(theme::input(&mut self.security_ui.search, hint, width));
        });
        let all = self.all_services(shield);
        let is_uncompared =
            |t: &Told| shield.judged.uncompared.contains(&(t.device, t.service.port));
        let bar = super::line(&mut rest, theme::CONTROL_H, 14.0);
        let filter = self.security_ui.filter;
        let mut then = None;
        let mut left = bar.left();
        theme::at(ui, bar, |ui| {
            ui.horizontal(|ui| {
                let label = tr("Tất cả", "All");
                if theme::chip(ui, label, None, filter == Filter::All).clicked() {
                    then = Some(Filter::All);
                }
                for group in Group::ALL {
                    let count = all.iter().filter(|t| t.service.kind.group() == group).count();
                    let on = filter == Filter::Of(group);
                    if theme::chip(ui, group_name(group), Some(count), on).clicked() {
                        then = Some(Filter::Of(group));
                    }
                }
                if filter == Filter::Uncompared {
                    let count = all.iter().filter(|t| is_uncompared(t)).count();
                    let label = tr("Chưa đối chiếu", "Not compared");
                    theme::chip(ui, label, Some(count), true);
                }
                left = ui.min_rect().right();
            });
        });
        self.security_ui.filter = then.unwrap_or(filter);
        let hint = tr(
            "Bấm một dòng để xem câu trả lời của dịch vụ.",
            "Click a line to see what the service said.",
        );
        let width = theme::width_of(ui, hint, theme::regular(12.5)) + 2.0;
        if bar.right() - width > left + 16.0 {
            let at = bar.right_center() - vec2(width, 0.0);
            theme::text(ui.painter(), at, width, hint, theme::regular(12.5), p.text2);
        }

        let search = self.security_ui.search.trim().to_lowercase();
        let wanted = |t: &&&Told| {
            let fits = match self.security_ui.filter {
                Filter::All => true,
                Filter::Of(group) => t.service.kind.group() == group,
                Filter::Uncompared => is_uncompared(t),
            };
            let (name, ip) = self.name_and_ip(t.device);
            let program = issues::program(&t.service).unwrap_or_default();
            let text = format!(
                "{name}\n{ip}\n{}\n{}\n{program}\n{}",
                t.service.port,
                self.service_name(t),
                t.service.text
            );
            fits && (search.is_empty() || text.to_lowercase().contains(&search))
        };
        let rows: Vec<&Told> = all.iter().filter(wanted).copied().collect();
        let inner = theme::card_at(ui.painter(), rest);
        if rows.is_empty() {
            let title = tr("Không có dịch vụ nào khớp", "No service matches");
            let text = tr(
                "Thử một phần của tên, số cổng hoặc tên phần mềm, hay bỏ bộ lọc đang chọn.",
                "Try a part of the name, a port or a program, or remove the filter.",
            );
            let button = theme::button(Look::Secondary, tr("Bỏ bộ lọc", "Remove filter"));
            if empty(ui, inner, None, (title, text), Some(button)) {
                self.security_ui.search.clear();
                self.security_ui.filter = Filter::All;
            }
            return;
        }
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Thiết bị", "Device"), 180.0, 0.4),
            column(tr("Cổng", "Port"), 50.0, 0.0),
            column(tr("Dịch vụ", "Service"), 128.0, 0.2),
            column(tr("Phần mềm và phiên bản", "Software and version"), 150.0, 1.0),
            column(tr("Mã hoá", "Encryption"), 140.0, 0.2),
            column(tr("Đánh giá", "Rating"), 134.0, 0.0),
        ];
        let now = now();
        let red = Tone::Bad.colors().1;
        let paint = |row: &mut theme::RowUi, i: usize| {
            let t = rows[i];
            self.device_cell(row, 0, t.device, None);
            row.text(1, &t.service.port.to_string(), theme::mono(13.0), p.text);
            row.text(2, self.service_name(t), theme::regular(13.0), p.text);
            match issues::program(&t.service) {
                Some(program) => row.text(3, &program, theme::regular(13.0), p.text),
                None => {
                    let text = tr("Không cho biết", "It does not say");
                    row.text(3, text, theme::regular(13.0), p.text3);
                }
            }
            let (text, bad) = encryption(&t.service);
            let color = if bad { red } else { p.text2 };
            row.text(4, &text, theme::regular(13.0), color);
            let (label, tone) = rating(shield, t, now);
            row.badge(5, label, tone);
        };
        let mut show = None;
        let menu = |ui: &mut Ui, i: usize| {
            let label = tr("Xem thiết bị", "Show the device");
            if ui.add(MenuItem::new(icons::DEVICES, label, "")).clicked() {
                show = Some(rows[i].device);
                ui.close_menu();
            }
        };
        let body = inner.with_max_y(inner.bottom() - theme::TABLE_FOOT);
        let key = |i: usize| (rows[i].device, rows[i].service.port);
        let table = ("services", &columns[..], rows.len(), 52.0);
        let clicked = theme::table(ui, body, table, key, |_| false, paint, menu);
        if let Some(i) = clicked {
            let (device, port) = key(i);
            self.dialog = Some(Dialog::Service { device, port });
        }
        if let Some(device) = show {
            self.attempt(Then::Show(device));
        }
    }

    /// Icon, name and address of a device in a table. The line below can be another one.
    pub(super) fn device_cell(
        &self,
        row: &mut theme::RowUi,
        column: usize,
        device: i64,
        below: Option<&str>,
    ) {
        let p = pal();
        let (name, ip) = self.name_and_ip(device);
        let (at, width) = row.cell(column);
        let painter = row.ui.painter();
        theme::icon(painter, self.device_icon(device), at + vec2(8.0, 0.0), 16.0, p.text2);
        let (at, width) = (at + vec2(26.0, 0.0), width - 26.0);
        theme::text(painter, at - vec2(0.0, 9.0), width, &name, theme::semi(13.0), p.text);
        let below = below.unwrap_or(&ip);
        theme::text(painter, at + vec2(0.0, 9.0), width, below, theme::mono(11.5), p.text2);
    }
}

/// What to do from the card in the details of a device.
pub enum Wish {
    Issue(Issue),
    Again,
}

impl App {
    /// The security of one device, in its details.
    pub(in crate::screens) fn security_card(&self, ui: &mut Ui, device: i64) -> Option<Wish> {
        let shield = self.data.shield.clone();
        let checked = shield.checked.get(&device)?;
        let p = pal();
        let now = now();
        let mut wish = None;
        let frame = eframe::egui::Frame::new().fill(p.subtle);
        let frame = frame.corner_radius(eframe::egui::CornerRadius::same(10));
        frame.inner_margin(eframe::egui::Margin::symmetric(12, 8)).show(ui, |ui| {
            use eframe::egui::{pos2, Sense};
            ui.spacing_mut().item_spacing.y = 0.0;
            let width = ui.available_width();
            let (head, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
            let at = head.left_center();
            let title = tr("Bảo mật", "Security");
            theme::text(ui.painter(), at, width, title, theme::semi(12.5), p.text);
            let time = crate::i18n::when(checked.time, now);
            let x = head.right() - theme::width_of(ui, &time, theme::regular(12.0));
            let at = pos2(x, at.y);
            theme::text(ui.painter(), at, 160.0, &time, theme::regular(12.0), p.text2);
            let open = shield.judged.dangers.iter().filter(|d| d.device == device);
            let mut open: Vec<&Danger> =
                open.filter(|d| shield.acceptance(d, now).is_none()).collect();
            open.sort_by_key(|d| (Issue::ALL.iter().position(|i| *i == d.issue), d.port));
            // Several weaknesses at one port are one line.
            open.dedup_by_key(|d| (d.issue, d.port));
            if open.is_empty() {
                let text = tr("Không thấy vấn đề nào.", "Nothing was found.");
                let (rect, _) = ui.allocate_exact_size(vec2(width, 24.0), Sense::hover());
                let font = theme::regular(12.5);
                theme::text(ui.painter(), rect.left_center(), width, text, font, p.text2);
            }
            for (i, d) in open.iter().enumerate() {
                let size = vec2(width, 44.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let hit = ui.interact(rect, ui.id().with(("danger", i)), Sense::click());
                let hit = hit.on_hover_cursor(eframe::egui::CursorIcon::PointingHand);
                if hit.hovered() {
                    let round = eframe::egui::CornerRadius::same(6);
                    ui.painter().rect_filled(rect.expand2(vec2(6.0, 0.0)), round, p.hover);
                }
                let tone = issues::tone(d.issue.level());
                let color = match tone {
                    Tone::Neutral => p.text2,
                    tone => tone.colors().1,
                };
                let at = rect.left_center();
                theme::icon(ui.painter(), issues::icon(d.issue), at + vec2(8.0, 0.0), 16.0, color);
                let at = at + vec2(26.0, 0.0);
                let room = width - 50.0;
                let title = self.issue_title(&shield, d.issue, &[d]);
                theme::text(
                    ui.painter(),
                    at - vec2(0.0, 9.0),
                    room,
                    &title,
                    theme::semi(12.5),
                    p.text,
                );
                let port = match d.port {
                    0 => tr("Cả thiết bị", "The device as a whole").to_string(),
                    port => trf!("Cổng {}", "Port {}", port),
                };
                let text = match d.until() {
                    Some(until) => trf!("{}, đến {}", "{}, until {}", port, date(until)),
                    None => port,
                };
                let low = at + vec2(0.0, 9.0);
                theme::text(ui.painter(), low, room, &text, theme::regular(12.0), p.text2);
                let arrow = rect.right_center() - vec2(8.0, 0.0);
                theme::icon(ui.painter(), icons::ARROW, arrow, 14.0, p.text3);
                if hit.clicked() {
                    wish = Some(Wish::Issue(d.issue));
                }
            }
            ui.add_space(6.0);
            let label = tr("Kiểm tra lại thiết bị này", "Check this device again");
            let button = theme::button(Look::Secondary, label).icon(icons::REFRESH);
            let free = self.guarding.is_none();
            if ui.add_enabled(free, button.width(width)).clicked() {
                wish = Some(Wish::Again);
            }
            ui.add_space(4.0);
        });
        wish
    }

    pub(in crate::screens) fn security_wish(&mut self, device: i64, wish: Wish) {
        match wish {
            Wish::Issue(issue) => self.attempt(Then::Shield(View::Issue(issue))),
            Wish::Again => self.check_again(vec![device]),
        }
    }
}

