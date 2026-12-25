//! Known weaknesses of the versions that run.

use super::services::Filter;
use super::View;
use crate::app::{App, Then};
use crate::i18n::tr;
use crate::shield::Shield;
use crate::theme::{self, pal, Column, Kind, MenuItem, Tone};
use crate::{flaws, icons, issues, trf};
use bsip_core::security::judge::{Issue, Weakness};
use eframe::egui::{pos2, vec2, Rect, Ui};

const ROW: f32 = 62.0;

/// One weakness of one version, with all devices that run it. The worst first.
pub fn lines(shield: &Shield) -> Vec<(&Weakness, Vec<i64>)> {
    let mut out: Vec<(&Weakness, Vec<i64>)> = vec![];
    for w in &shield.judged.weaknesses {
        let same = |o: &&mut (&Weakness, Vec<i64>)| {
            (&o.0.flaw.number, &o.0.product, o.0.fit) == (&w.flaw.number, &w.product, w.fit)
        };
        match out.iter_mut().find(same) {
            Some((_, devices)) if devices.contains(&w.device) => {}
            Some((_, devices)) => devices.push(w.device),
            None => out.push((w, vec![w.device])),
        }
    }
    out
}

/// `đã vá từ 9.8p1`
pub fn repaired_text(w: &Weakness) -> String {
    match w.flaw.repaired.as_str() {
        "" => tr("chưa rõ bản đã vá", "no repaired version is known").into(),
        version => trf!("đã vá từ {}", "repaired in {}", version),
    }
}

pub fn level_text(w: &Weakness) -> (&'static str, Tone) {
    match w.is_high() {
        true => (tr("Đang bị lợi dụng", "Being attacked"), Tone::Bad),
        false => (tr("Cảnh báo", "Warning"), Tone::Warning),
    }
}

impl App {
    pub(super) fn security_flaws(&mut self, ui: &mut Ui, shield: &Shield) {
        let p = pal();
        let mut rest = ui.max_rect();
        let end = self.security_head(ui, shield, &mut rest);
        let mut open = false;
        theme::at_right(ui, end, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let label = tr("Cập nhật dữ liệu", "Update the data");
            let button = theme::button(Kind::Secondary, label).icon(icons::DATA);
            open = ui.add(button).clicked();
            let text = match &shield.data {
                Some(day) => trf!("Dữ liệu ngày {}", "Data of {}", flaws::day(day)),
                None if !self.settings.flaws_compare => {
                    tr("Đang tắt đối chiếu", "The comparison is off").into()
                }
                None => tr("Chưa có dữ liệu", "No data yet").into(),
            };
            theme::label(ui, &text, theme::regular(12.5), p.text2);
        });
        if open {
            self.open_file_dialog();
        }

        let rows = lines(shield);
        // The explanation gives way before the table does.
        let below = 190.0;
        let wanted = theme::HEAD_H + 1.0 + rows.len().max(2) as f32 * ROW + theme::TABLE_FOOT;
        let height = wanted.min(rest.height() - below - 16.0).max(180.0);
        let top = super::line(&mut rest, height, 16.0);
        let inner = theme::card_at(ui.painter(), top);
        let mut then = None;
        if rows.is_empty() {
            let look = match shield.data.is_some() {
                true => (icons::CHECK, Tone::Good.colors()),
                false => (icons::DATA, (p.accent_soft, p.accent)),
            };
            let texts = match shield.data.is_some() {
                true => (
                    tr("Không thấy lỗ hổng đã biết", "No known weakness was found"),
                    tr(
                        "Trong những dịch vụ có cho biết phiên bản. Các dịch vụ khác nằm ở khung \
                         bên dưới.",
                        "In those services that tell their version. The box below is about the \
                         others.",
                    ),
                ),
                false => (
                    tr("Chưa đối chiếu", "Nothing was compared yet"),
                    tr(
                        "Bấm Cập nhật dữ liệu để tải danh sách lỗ hổng về máy này.",
                        "Click Update the data to get the list of weaknesses.",
                    ),
                ),
            };
            crate::screens::empty(ui, inner, Some(look), texts, None);
        } else {
            then = self.flaw_table(ui, inner, &rows);
        }

        if rest.height() > 120.0 {
            let side = if rest.width() < 1000.0 { 320.0 } else { 388.0 };
            let (left, right) = rest.split_left_right_at_x(rest.right() - side);
            explain(ui, left.with_max_x(left.right() - 16.0));
            let count = shield.judged.uncompared.len();
            if shield.data.is_some() && uncompared(ui, right, count) {
                self.show_security(View::Services);
                self.security_ui.filter = Filter::Uncompared;
                self.security_ui.search.clear();
            }
        }
        if let Some(then) = then {
            self.attempt(then);
        }
    }

    fn flaw_table(
        &mut self,
        ui: &mut Ui,
        inner: Rect,
        rows: &[(&Weakness, Vec<i64>)],
    ) -> Option<Then> {
        let p = pal();
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Lỗ hổng", "Weakness"), 170.0, 1.0),
            column(tr("Thiết bị", "Device"), 144.0, 0.1),
            column(tr("Đang chạy", "It runs"), 124.0, 0.1),
            column(tr("Điểm", "Score"), 40.0, 0.0),
            column(tr("Độ khớp", "How it fits"), 126.0, 0.0),
            column(tr("Mức", "Level"), 122.0, 0.0),
        ];
        let two = |row: &theme::RowUi, column: usize, up: (&str, bool), low: &str| {
            let (at, width) = row.cell(column);
            let painter = row.ui.painter();
            let font = if up.1 { theme::mono(12.5) } else { theme::regular(13.0) };
            theme::text(painter, at - vec2(0.0, 10.0), width, up.0, font, p.text);
            let font = theme::regular(12.5);
            theme::text(painter, at + vec2(0.0, 10.0), width, low, font, p.text2);
        };
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (w, devices) = &rows[i];
            two(row, 0, (&w.flaw.number, true), &issues::flaw_text(&w.flaw));
            let below = match devices.len() {
                1 => None,
                n => Some(trf!("và {} thiết bị khác", "and {} more", n - 1)),
            };
            self.device_cell(row, 1, devices[0], below.as_deref());
            two(row, 2, (&w.product.text(), false), &repaired_text(w));
            let color = match w.flaw.points {
                90.. => Tone::Bad.colors().1,
                70..90 => Tone::Warning.colors().1,
                _ => p.text,
            };
            row.text(3, &issues::points(w.flaw.points), theme::semi(13.0), color);
            let fit = issues::fit_text(w.fit, &w.system);
            row.text(4, &fit, theme::regular(13.0), p.text);
            let (label, tone) = level_text(w);
            row.badge(5, label, tone);
        };
        let mut then = None;
        let menu = |ui: &mut Ui, i: usize| {
            let (w, devices) = &rows[i];
            let label = trf!("Chép {}", "Copy {}", w.flaw.number);
            if ui.add(MenuItem::new(icons::COPY, &label, "")).clicked() {
                ui.ctx().copy_text(w.flaw.number.clone());
                ui.close_menu();
            }
            let label = tr("Xem thiết bị", "Show the device");
            if ui.add(MenuItem::new(icons::DEVICES, label, "")).clicked() {
                then = Some(Then::Show(devices[0]));
                ui.close_menu();
            }
        };
        let body = inner.with_max_y(inner.bottom() - theme::TABLE_FOOT);
        let key = |i: usize| (rows[i].0.flaw.number.clone(), rows[i].0.product.text());
        let table = ("flaws", &columns[..], rows.len(), ROW);
        let clicked = theme::table(ui, body, table, key, |_| false, paint, menu);
        // The way to repair it is the same for all of them.
        let shown = clicked.map(|i| match rows[i].0.is_high() {
            true => Then::Shield(View::Issue(Issue::Exploited)),
            false => Then::Shield(View::Issue(Issue::Flaw)),
        });
        then.or(shown)
    }
}

fn explain(ui: &mut Ui, rect: Rect) {
    let p = pal();
    theme::card_at(ui.painter(), rect);
    theme::page(ui, rect.shrink2(vec2(20.0, 18.0)), "how-to-read", |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let title = tr("Đọc kết quả này thế nào", "How to read this");
        theme::label(ui, title, theme::semi(14.5), p.text);
        let lines = [
            (
                tr("Khớp phiên bản", "The version fits"),
                tr(
                    "Thiết bị tự nói phiên bản, và phiên bản đó nằm trong khoảng có lỗi.",
                    "The device told its version, which is among those with the fault.",
                ),
            ),
            (
                tr("Có thể đã vá", "Maybe repaired"),
                tr(
                    "Ubuntu, Debian và Red Hat vá lỗi mà giữ nguyên số phiên bản. Hãy xem trên máy \
                     đó.",
                    "Ubuntu, Debian and Red Hat repair it and keep the number. Look at the device.",
                ),
            ),
            (
                tr("Đang bị lợi dụng", "Being attacked"),
                tr(
                    "Có trong danh sách của CISA về lỗ hổng đang bị tấn công thật.",
                    "CISA lists it among those that are used in real attacks.",
                ),
            ),
            (
                tr("Điểm", "Score"),
                tr(
                    "Thang CVSS từ 0 đến 10. Điểm cao chưa chắc nguy hiểm trong mạng của bạn.",
                    "CVSS from 0 to 10. A high score need not be a danger in your network.",
                ),
            ),
        ];
        for (name, text) in lines {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 14.0;
                let size = vec2(126.0, 18.0);
                let (rect, _) = ui.allocate_exact_size(size, eframe::egui::Sense::hover());
                let at = pos2(rect.left(), rect.center().y);
                theme::text(ui.painter(), at, size.x, name, theme::semi(13.0), p.text);
                ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), p.text2));
            });
        }
    });
}

/// What could not be compared. True when the user wants to see it.
fn uncompared(ui: &mut Ui, rect: Rect, count: usize) -> bool {
    let p = pal();
    let mut clicked = false;
    theme::card_at(ui.painter(), rect);
    theme::page(ui, rect.shrink2(vec2(20.0, 18.0)), "uncompared", |ui| {
        ui.spacing_mut().item_spacing.y = 12.0;
        let services = crate::i18n::count(count, "dịch vụ", "service", "services");
        let title = trf!("Chưa đối chiếu được {}", "{} could not be compared", services);
        theme::label(ui, &title, theme::semi(14.5), p.text);
        let text = tr(
            "Chúng không cho biết phiên bản, hoặc dữ liệu chưa có sản phẩm đó. Không có trong bảng \
             này không có nghĩa là an toàn.",
            "They do not tell their version, or the data does not have the product. Not being in \
             this table does not mean that something is safe.",
        );
        theme::label(ui, text, theme::regular(13.0), p.text2);
        let label = trf!("Xem {}", "Show {}", services);
        if count > 0 {
            clicked = ui.add(theme::button(Kind::Secondary, &label)).clicked();
        }
    });
    clicked
}
