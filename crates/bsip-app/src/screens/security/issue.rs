//! One danger: why it matters, how to repair it, and on which devices it is.

use super::View;
use crate::app::{App, Dialog, Then};
use crate::i18n::{count, date, now, tr};
use crate::icons;
use crate::shield::{self, Shield};
use crate::theme::{self, pal, Kind};
use crate::{issues, trf};
use bsip_core::security::judge::{Danger, Issue};
use eframe::egui::{vec2, CornerRadius, Frame, Margin, Sense, Stroke, Ui};

/// What shows that a device has the danger: a name for it, and the words.
fn proof(shield: &Shield, all: &[&Danger]) -> Option<(&'static str, String)> {
    let first = all.first()?;
    let told = |d: &Danger| {
        let same = |t: &&bsip_core::store::Told| (t.device, t.service.port) == (d.device, d.port);
        shield.told.iter().find(same).map(|t| &t.service)
    };
    let lines = |one: &dyn Fn(&Danger) -> Option<String>| {
        let mut out: Vec<String> = vec![];
        for text in all.iter().filter_map(|d| one(d)) {
            if !out.contains(&text) {
                out.push(text);
            }
        }
        out.truncate(4);
        (!out.is_empty()).then(|| out.join("\n"))
    };
    match first.issue {
        Issue::Exploited | Issue::Flaw => {
            let one = |d: &Danger| {
                let same = |w: &&bsip_core::security::judge::Weakness| {
                    (w.device, w.port, &w.flaw.number) == (d.device, d.port, &d.mark)
                };
                let w = shield.judged.weaknesses.iter().find(same)?;
                Some(format!("{}: {}", w.product.text(), w.flaw.number))
            };
            Some((tr("Đang chạy", "It runs"), lines(&one)?))
        }
        Issue::Certificate | Issue::WeakKey => {
            let one = |d: &Danger| {
                let c = told(d)?.tls.as_ref()?.certificate.as_ref()?;
                Some(trf!(
                    "{}, {} {}, tới {}",
                    "{}, {} {}, until {}",
                    c.subject,
                    c.key,
                    c.bits,
                    date(c.until)
                ))
            };
            Some((tr("Chứng chỉ", "Certificate"), lines(&one)?))
        }
        Issue::OldTls => {
            let one = |d: &Danger| {
                Some(super::certificates::tls_text(&told(d)?.tls.as_ref()?.versions))
            };
            Some((tr("Thiết bị nhận", "It accepts"), lines(&one)?))
        }
        _ => {
            let one = |d: &Danger| {
                let text = told(d)?.text.lines().take(3).collect::<Vec<_>>().join("\n");
                (!text.is_empty()).then_some(text)
            };
            Some((tr("Thiết bị trả lời", "The device said"), lines(&one)?))
        }
    }
}

/// `192.168.1.3, cổng 23, 2323`
fn place_text(ip: &str, all: &[&Danger]) -> String {
    let mut ports: Vec<u16> = all.iter().map(|d| d.port).filter(|p| *p > 0).collect();
    ports.sort_unstable();
    ports.dedup();
    if ports.is_empty() {
        return ip.to_string();
    }
    let ports: Vec<_> = ports.iter().map(u16::to_string).collect();
    trf!("{}, cổng {}", "{}, port {}", ip, ports.join(", "))
}

impl App {
    pub(super) fn security_issue(&mut self, ui: &mut Ui, shield: &Shield, issue: Issue) {
        let p = pal();
        let open = shield.open(now());
        let all = open.get(&issue).cloned().unwrap_or_default();
        let devices = shield::devices(&all);
        let mut rest = ui.max_rect();
        let head = super::line(&mut rest, 34.0, 14.0);
        let level = issues::level_name(issue.level());
        let about = format!("{level}, {}", count(devices.len(), "thiết bị", "device", "devices"));
        let title = self.issue_title(shield, issue, &all);
        let (mut back, mut accept, mut again) = (false, false, false);
        let free = self.guarding.is_none() && !devices.is_empty();
        crate::screens::title_line(ui, head, &title, &about, |ui| {
            let label = tr("Kiểm tra lại", "Check again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            again = ui.add_enabled(free, button).clicked();
            let label = tr("Chấp nhận rủi ro", "Accept the risk");
            let button = theme::button(Kind::Secondary, label).icon(icons::PAUSE);
            accept = ui.add_enabled(!devices.is_empty(), button).clicked();
            let label = tr("Về danh sách", "Back to the list");
            back = ui.add(theme::button(Kind::Secondary, label)).clicked();
        });
        self.security_banner(ui, shield, &mut rest);
        let side = if rest.width() < 1000.0 { 340.0 } else { 428.0 };
        let (left, right) = rest.split_left_right_at_x(rest.right() - side);
        let left = left.with_max_x(left.right() - 16.0);
        theme::card_at(ui.painter(), left);
        theme::page(ui, left.shrink2(vec2(24.0, 22.0)), "issue", |ui| {
            explain(ui, issue, devices.len());
        });

        let (mut show, mut note) = (None, false);
        theme::page(ui, right, "issue-devices", |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let card = theme::card().inner_margin(Margin::ZERO);
            card.show(ui, |ui| {
                ui.set_width(ui.available_width());
                let size = vec2(ui.available_width(), 46.0);
                let (head, _) = ui.allocate_exact_size(size, Sense::hover());
                let at = head.left_center() + vec2(18.0, 0.0);
                let title = tr("Thiết bị", "Devices");
                theme::text(ui.painter(), at, 200.0, title, theme::semi(14.5), p.text);
                if devices.is_empty() {
                    let text = tr(
                        "Không còn thiết bị nào gặp vấn đề này.",
                        "No device has this danger any more.",
                    );
                    Frame::new().inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                        theme::label(ui, text, theme::regular(13.0), p.text2);
                    });
                }
                for device in &devices {
                    let own: Vec<_> = all.iter().filter(|d| d.device == *device).copied().collect();
                    let y = ui.cursor().top();
                    let line = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(ui.max_rect().x_range().shrink(1.0), y, line);
                    Frame::new().inner_margin(Margin::symmetric(18, 14)).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 10.0;
                        if self.issue_device(ui, shield, *device, &own) {
                            show = Some(*device);
                        }
                    });
                }
            });
            ui.add_space(16.0);
            theme::card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 10.0;
                let title = tr("Ghi chú của bạn", "Your notes");
                theme::label(ui, title, theme::semi(14.5), p.text);
                let own = shield.notes.get(&issue).map(String::as_str).unwrap_or_default();
                let (text, label) = match own {
                    "" => (
                        tr(
                            "Chưa có. Ghi lại hẹn với khách, người sẽ sửa hoặc lý do chưa sửa.",
                            "None yet. Write down who will repair it, when, or why not yet.",
                        ),
                        tr("Thêm ghi chú", "Add a note"),
                    ),
                    own => (own, tr("Sửa ghi chú", "Change the note")),
                };
                let color = if own.is_empty() { p.text2 } else { p.text };
                theme::label(ui, text, theme::regular(13.0), color);
                note = ui.add(theme::button(Kind::Soft, label).icon(icons::EDIT)).clicked();
            });
        });
        if back {
            self.attempt(Then::Shield(View::Issues));
        }
        if again {
            self.check_again(devices);
        }
        if accept {
            let form = super::asks::Risk::new(issue, title);
            self.dialog = Some(Dialog::AcceptRisk(form));
        }
        if note {
            let text = shield.notes.get(&issue).cloned().unwrap_or_default();
            self.dialog = Some(Dialog::DangerNote { issue, text });
        }
        if let Some(device) = show {
            self.attempt(Then::Show(device));
        }
    }

    /// One device that has the danger. True when the user wants to see it.
    fn issue_device(&self, ui: &mut Ui, shield: &Shield, device: i64, all: &[&Danger]) -> bool {
        let p = pal();
        let (name, ip) = self.name_and_ip(device);
        let size = vec2(ui.available_width(), 36.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let mut show = false;
        let mut end = rect.right();
        theme::at_right(ui, rect, |ui| {
            let label = tr("Xem thiết bị", "Show the device");
            show = ui.add(theme::button(Kind::Secondary, label)).clicked();
            end = ui.min_rect().left();
        });
        let at = rect.left_center();
        let icon = self.device_icon(device);
        theme::icon(ui.painter(), icon, at + vec2(8.0, 0.0), 16.0, p.text2);
        let room = end - at.x - 38.0;
        let up = at + vec2(26.0, -9.0);
        theme::text(ui.painter(), up, room, &name, theme::semi(13.5), p.text);
        let low = at + vec2(26.0, 9.0);
        let text = place_text(&ip, all);
        theme::text(ui.painter(), low, room, &text, theme::mono(12.0), p.text2);
        if let Some((label, words)) = proof(shield, all) {
            quote(ui, label, &words);
        }
        let first = all.iter().filter_map(|d| shield.spans.get(d)).map(|s| s.first).min();
        if let Some(first) = first {
            let text = trf!("Thấy lần đầu {}", "First seen {}", date(first));
            theme::label(ui, &text, theme::regular(12.5), p.text2);
        }
        show
    }
}

/// Words of a device, as it sent them.
pub(super) fn quote(ui: &mut Ui, label: &str, words: &str) {
    let p = pal();
    let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(8));
    frame.inner_margin(Margin::symmetric(12, 9)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 4.0;
        theme::label(ui, label, theme::semi(12.0), p.text2);
        theme::label(ui, words, theme::mono(12.5), p.text);
    });
}

fn explain(ui: &mut Ui, issue: Issue, devices: usize) {
    let p = pal();
    ui.spacing_mut().item_spacing.y = 8.0;
    let part = |ui: &mut Ui, title: &str| {
        theme::label(ui, title, theme::semi(14.5), p.text);
    };
    part(ui, tr("Vì sao cần xử lý", "Why it matters"));
    theme::label(ui, issues::why(issue), theme::regular(13.5), p.text);
    ui.add_space(14.0);
    part(ui, tr("Cách khắc phục", "How to repair it"));
    for (i, (title, text)) in issues::steps(issue, devices).into_iter().enumerate() {
        ui.add_space(4.0);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (dot, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 13.0, p.accent_soft);
            let number = (i + 1).to_string();
            let width = theme::width_of(ui, &number, theme::semi(13.0));
            let at = dot.center() - vec2(width / 2.0, 0.0);
            theme::text(ui.painter(), at, 26.0, &number, theme::semi(13.0), p.accent_dark);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(3.0);
                theme::label(ui, title.as_ref(), theme::semi(13.5), p.text);
                theme::label(ui, text.as_ref(), theme::regular(13.0), p.text2);
            });
        });
    }
    if issues::has_menus(issue) {
        let text = tr(
            "Tên mục có thể khác theo đời máy.",
            "The names of the menus may differ between models.",
        );
        ui.add_space(4.0);
        theme::label(ui, text, theme::regular(12.5), p.text2);
    }
    ui.add_space(14.0);
    part(ui, tr("Phần mềm biết bằng cách nào", "How the app knows"));
    theme::label(ui, issues::how(issue), theme::regular(13.5), p.text);
}

