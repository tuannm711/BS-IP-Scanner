//! The Settings screen. Everything is saved as soon as it is changed.

use super::line;
use crate::app::App;
use crate::i18n::tr;
use crate::settings::{Ports, Theme};
use crate::theme::{self, pal, Kind};
use crate::{icons, NAME};
use bsip_core::target::{parse_ports, COMMON_PORTS};
use eframe::egui::{vec2, CornerRadius, Frame, Margin, Sense, Ui};

/// One setting: name and explanation at the left, its control at the right.
pub fn setting(ui: &mut Ui, name: &str, about: &str, add: impl FnOnce(&mut Ui)) {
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
    theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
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
                self.profile_settings(&mut columns[0]);
                self.settings_right(&mut columns[1]);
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
            let shown = match std::env::var_os("BSIP_DATA_DIR") {
                Some(_) => self.folder.display().to_string(),
                None => format!("%LOCALAPPDATA%\\{NAME}"),
            };
            setting(ui, tr("Thư mục dữ liệu", "Data folder"), &shown, |ui| {
                let open = theme::button(Kind::Secondary, tr("Mở thư mục", "Open folder"));
                if ui.add(open.icon(icons::OPEN)).clicked() {
                    crate::open::folder(&self.folder);
                }
            });
        });
    }
}
