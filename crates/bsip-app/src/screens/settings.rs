//! The Settings screen. Everything is saved as soon as it is changed.

use super::line;
use super::monitor::asks::Bot;
use crate::app::{App, Dialog};
use crate::i18n::tr;
use crate::settings::{Ports, Theme};
use crate::theme::{self, pal, Kind};
use crate::{icons, trf};
use bsip_core::target::{parse_ports, COMMON_PORTS};
use eframe::egui::{vec2, CornerRadius, Frame, Margin, Sense, Ui};

/// One setting: name and explanation at the left, its control at the right.
pub fn setting(ui: &mut Ui, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
    setting_in(ui, name, about, theme::regular(12.5), add);
}

/// The same with a font of its own below the name.
pub fn setting_in(
    ui: &mut Ui,
    name: &str,
    about: &str,
    font: eframe::egui::FontId,
    add: impl FnOnce(&mut Ui),
) {
    let p = pal();
    let height = if about.is_empty() { 40.0 } else { 50.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let shift = if about.is_empty() { 0.0 } else { 9.0 };
    let mut start = rect.right();
    theme::at_right(ui, rect, |ui| {
        add(ui);
        start = ui.min_rect().left();
    });
    let room = start - rect.left() - 16.0;
    let at = rect.left_center() - vec2(0.0, shift);
    theme::text(ui.painter(), at, room, name, theme::semi(13.0), p.text);
    let at = rect.left_center() + vec2(0.0, shift);
    let painted = theme::text(ui.painter(), at, room, about, font, p.text2);
    // In a small window the end may be cut.
    if painted.width() > room - 14.0 {
        ui.interact(painted, ui.id().with(name), Sense::hover()).on_hover_text(about);
    }
}

pub fn group(ui: &mut Ui, title: &str, add: impl FnOnce(&mut Ui)) {
    theme::card().show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.x = 8.0;
        theme::h2(ui, title);
        ui.add_space(4.0);
        add(ui);
    });
    ui.add_space(12.0);
}

impl App {
    pub fn settings_screen(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        theme::at(ui, head, |ui| theme::title(ui, tr("Cài đặt", "Settings")));
        theme::page(ui, rest, "settings", |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            ui.columns(2, |columns| {
                self.settings_left(&mut columns[0]);
                self.service_settings(&mut columns[0]);
                self.settings_right(&mut columns[1]);
                self.profile_settings(&mut columns[1]);
                self.setup_settings(&mut columns[1]);
                self.update_settings(&mut columns[1]);
            });
        });
    }

    fn settings_left(&mut self, ui: &mut Ui) {
        let p = pal();
        let s = &mut self.settings;
        group(ui, tr("Giao diện", "Appearance"), |ui| {
            // From the right to the left, so the last one comes first.
            setting(ui, tr("Ngôn ngữ", "Language"), "", |ui| {
                theme::choice(ui, &mut s.english, &[(true, "English"), (false, "Tiếng Việt")]);
            });
            setting(ui, tr("Nền", "Theme"), "", |ui| {
                let items = [
                    (Theme::System, tr("Theo Windows", "As Windows")),
                    (Theme::Dark, tr("Tối", "Dark")),
                    (Theme::Light, tr("Sáng", "Light")),
                ];
                theme::choice(ui, &mut s.theme, &items);
            });
        });
        group(ui, tr("Khi quét", "Scanning"), |ui| {
            let about = tr(
                "Hỏi loại, hãng, model và hệ điều hành sau khi tìm thấy thiết bị.",
                "Asks for type, maker, model and system once a device is found.",
            );
            setting(ui, tr("Tự nhận diện thiết bị", "Identify devices"), about, |ui| {
                theme::toggle(ui, &mut s.identify);
            });
            let about = tr(
                "Chậm hơn, dành cho thiết bị cũ hoặc dễ treo.",
                "Slower, for old or fragile equipment.",
            );
            setting(ui, tr("Quét nhẹ nhàng", "Gentle scan"), about, |ui| {
                theme::toggle(ui, &mut s.gentle);
            });
            let about = tr(
                "Thử vài cổng phổ biến ở các dải mạng khác.",
                "Tries a few common ports in other subnets.",
            );
            let name = tr("Dò thêm thiết bị không trả lời ping", "Find devices that ignore ping");
            setting(ui, name, about, |ui| {
                theme::toggle(ui, &mut s.tcp_fallback);
            });
        });
        group(ui, tr("Nhóm cổng mặc định", "Ports to check"), |ui| {
            setting(ui, tr("Kiểm tra", "Check"), "", |ui| {
                let items = [
                    (Ports::Custom, tr("Tự chọn", "My own")),
                    (Ports::Common, tr("Phổ biến", "Common")),
                    (Ports::None, tr("Không quét cổng", "None")),
                ];
                theme::choice(ui, &mut s.ports, &items);
            });
            match s.ports {
                Ports::None => theme::note(
                    ui,
                    tr("Chỉ tìm thiết bị, không thử cổng nào.", "Only looks for devices."),
                ),
                Ports::Common => {
                    let list: Vec<_> = COMMON_PORTS.iter().map(u16::to_string).collect();
                    let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
                    frame.inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        // Columns stretch their lines; this list must not be stretched.
                        ui.vertical(|ui| {
                            theme::label(ui, &list.join(", "), theme::mono(12.0), p.text2);
                        });
                    });
                }
                Ports::Custom => {
                    let width = ui.available_width();
                    let hint = "22, 80, 443, 8000-8100";
                    ui.add(theme::code_input(&mut s.custom_ports, hint, width));
                    match parse_ports(&s.custom_ports) {
                        Ok(list) => {
                            theme::note(ui, &crate::trf!("{} cổng", "{} ports", list.len()));
                        }
                        Err(e) => {
                            let color = theme::Tone::Bad.colors().1;
                            let text = super::scan::explain_ports(&e);
                            theme::label(ui, &text, theme::regular(13.0), color);
                        }
                    }
                }
            }
        });
    }

    fn service_settings(&mut self, ui: &mut Ui) {
        let mut dialog = None;
        let site = self.settings.site;
        let on: Vec<&str> = self
            .sites
            .iter()
            .filter(|s| self.service.on.contains(&s.id))
            .map(|s| s.name.as_str())
            .collect();
        group(ui, tr("Dịch vụ nền", "Background service"), |ui| {
            let about = match on.as_slice() {
                _ if self.switching => tr("Đang chờ Windows", "Waiting for Windows").into(),
                [] => tr("Đang tắt", "Turned off").into(),
                [one] => trf!("Đang bật cho {}", "On for {}", one),
                many => trf!("Đang bật cho {} địa điểm", "On for {} sites", many.len()),
            };
            let name = tr("Giám sát khi đóng phần mềm", "Watch while the app is closed");
            setting(ui, name, &about, |ui| {
                let mut now = !on.is_empty();
                ui.add_enabled_ui(!self.switching, |ui| theme::toggle(ui, &mut now));
                if now && on.is_empty() {
                    dialog = Some(Dialog::TurnOn { site, allowed: false });
                } else if !now && !on.is_empty() {
                    let only = self.service.on.contains(&site).then_some(site);
                    let only = only.filter(|_| on.len() > 1);
                    dialog = Some(Dialog::TurnOff { only, delete: false });
                }
            });
            let s = &mut self.settings;
            let about =
                tr("Hiện tình trạng và các nút hay dùng", "Shows the state and a few buttons");
            let name = tr("Biểu tượng ở góc màn hình", "Icon in the corner of the screen");
            setting(ui, name, about, |ui| {
                theme::toggle(ui, &mut s.tray);
            });
            let about = tr(
                "Chi tiết từng phút 7 ngày, sau đó gộp theo giờ",
                "Every minute for 7 days, then by the hour",
            );
            setting(ui, tr("Giữ lịch sử kết nối", "Keep the history"), about, |ui| {
                let mut items = vec![
                    (30, tr("30 ngày", "30 days").to_string()),
                    (90, tr("90 ngày", "90 days").into()),
                    (180, tr("6 tháng", "6 months").into()),
                    (365, tr("1 năm", "1 year").into()),
                    (730, tr("2 năm", "2 years").into()),
                ];
                if !items.iter().any(|(days, _)| *days == s.history_days) {
                    let text = trf!("{} ngày", "{} days", s.history_days);
                    items.push((s.history_days, text));
                }
                if let Some(days) = theme::select(ui, "history-days", 120.0, s.history_days, &items)
                {
                    s.history_days = days;
                }
            });
            let about = match s.telegram {
                true => tr("Đang gửi cảnh báo", "Notices are sent"),
                false => tr("Tắt. Gửi cảnh báo tới điện thoại của bạn", "Off. Notices on a phone"),
            };
            setting(ui, "Telegram", about, |ui| {
                let button = theme::button(Kind::Secondary, tr("Thiết lập", "Set up"));
                if ui.add(button).clicked() {
                    dialog = Some(Dialog::Telegram(Bot::of(s)));
                }
            });
            let shown = crate::open::shown(&self.folder);
            setting(ui, tr("Thư mục dữ liệu", "Data folder"), &shown, |ui| {
                let open = theme::button(Kind::Secondary, tr("Mở thư mục", "Open folder"));
                if ui.add(open.icon(icons::OPEN)).clicked() {
                    crate::open::folder(&self.folder);
                }
            });
            let log = self.folder.join(crate::service::log::FILE);
            let about =
                tr("Khi nào chạy, dừng và gặp lỗi gì", "When it ran, stopped and what failed");
            setting(ui, tr("Nhật ký của dịch vụ", "Log of the service"), about, |ui| {
                let button = theme::button(Kind::Secondary, tr("Xem", "Show"));
                if ui.add_enabled(!on.is_empty() || log.exists(), button).clicked() {
                    crate::open::text(&log);
                }
            });
        });
        if matches!(dialog, Some(Dialog::TurnOff { .. })) {
            self.monitor_ui.size = None;
            self.worker.read_history_size();
        }
        if dialog.is_some() {
            self.dialog = dialog;
        }
    }

    fn settings_right(&mut self, ui: &mut Ui) {
        let s = &mut self.settings;
        group(ui, tr("Tốc độ và giới hạn", "Speed and limits"), |ui| {
            ui.add_enabled_ui(!s.gentle, |ui| {
                let name = tr("Số địa chỉ dò cùng lúc", "Addresses at the same time");
                setting(ui, name, tr("Từ 1 đến 256", "1 to 256"), |ui| {
                    theme::number(ui, &mut s.discovery_workers, 1..=256, 84.0);
                });
                let name = tr("Số cổng thử cùng lúc", "Ports at the same time");
                setting(ui, name, tr("Từ 1 đến 512", "1 to 512"), |ui| {
                    theme::number(ui, &mut s.port_workers, 1..=512, 84.0);
                });
                let name = tr("Kết nối tối đa tới một thiết bị", "Connections to one device");
                setting(ui, name, tr("Từ 1 đến 32", "1 to 32"), |ui| {
                    theme::number(ui, &mut s.per_host, 1..=32, 84.0);
                });
            });
            let name = tr("Thời gian chờ một cổng (ms)", "Wait for a port (ms)");
            setting(ui, name, tr("Từ 100 đến 5.000", "100 to 5,000"), |ui| {
                theme::number(ui, &mut s.tcp_timeout_ms, 100..=5_000, 84.0);
            });
        });
        group(ui, tr("Dữ liệu", "Data"), |ui| {
            let about = tr(
                "Thiết bị và cảnh báo chưa xử lý luôn được giữ lại.",
                "Devices and open findings are always kept.",
            );
            setting(ui, tr("Xoá các lần quét cũ", "Delete old scans"), about, |ui| {
                theme::toggle(ui, &mut s.delete_old_scans);
            });
            ui.add_enabled_ui(s.delete_old_scans, |ui| {
                setting(ui, tr("Giữ lần quét trong (ngày)", "Keep scans for (days)"), "", |ui| {
                    theme::number(ui, &mut s.keep_days, 1..=9_999, 84.0);
                });
            });
        });
    }
}
