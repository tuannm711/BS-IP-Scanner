//! Every check with what was measured and what is right.

use super::{remedy, Filter, View};
use crate::advice::{self, Teller};
use crate::app::{App, Dialog, Then};
use crate::i18n::tr;
use crate::icons;
use crate::screens::empty;
use crate::theme::{self, pal, Column, Kind, MenuItem, Tone};
use crate::trf;
use bsip_core::assess::{Check, Mark, Outcome};
use bsip_core::store::Assessment;
use eframe::egui::{vec2, Rect, Ui};

const ROW_H: f32 = 50.0;

/// The badge of a check.
pub fn result(o: &Outcome) -> (&'static str, Tone) {
    match (&o.mark, o.points()) {
        (Mark::Unknown(_), _) => (tr("Chưa đo", "Not measured"), Tone::Neutral),
        (Mark::LeftOut, _) => (tr("Không áp dụng", "Left out"), Tone::Neutral),
        _ if o.is_passed() => (tr("Đạt", "Passed"), Tone::Good),
        (_, Some(0)) => (tr("Chưa đạt", "Failed"), Tone::Bad),
        _ => (tr("Một phần", "Partly"), Tone::Warning),
    }
}

pub fn points_text(o: &Outcome) -> String {
    match o.points() {
        Some(n) => format!("{n} / {}", o.check.points()),
        None => "–".into(),
    }
}

enum Doing {
    Then(Then),
    LeaveOut(Check),
    TakeBack(Check),
}

impl App {
    pub(super) fn assess_checks(
        &mut self,
        ui: &mut Ui,
        (rest, end): (Rect, Rect),
        teller: &Teller,
        last: &Assessment,
    ) {
        let p = pal();
        let state = &mut self.assess_ui;
        let in_group = |o: &&Outcome| state.group.is_none_or(|g| o.check.group() == g);
        let mine: Vec<&Outcome> = last.outcomes.iter().filter(in_group).collect();
        let count = |filter: Filter| mine.iter().filter(|o| filter.fits(o)).count();
        let items = [
            (Filter::LeftOut, tr("Không áp dụng", "Left out")),
            (Filter::Unknown, tr("Chưa đo", "Not measured")),
            (Filter::Passed, tr("Đạt", "Passed")),
            (Filter::Failed, tr("Chưa đạt", "Failed")),
        ];
        let mut filter = state.filter;
        let mut all_groups = false;
        theme::at_right(ui, end, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (item, label) in items {
                let n = count(item);
                if item == Filter::LeftOut && n == 0 && filter != item {
                    continue;
                }
                if theme::chip(ui, label, Some(n), filter == item).clicked() {
                    filter = item;
                }
            }
            if theme::chip(ui, tr("Tất cả", "All"), None, filter == Filter::All).clicked() {
                filter = Filter::All;
            }
            if let Some(group) = state.group {
                let button = theme::button(Kind::Soft, advice::group_name(group));
                let button = ui.add(button.icon(icons::CLOSE));
                let text = tr("Xem mọi nhóm", "Show all groups");
                all_groups = button.on_hover_text(text).clicked();
            }
        });
        state.filter = filter;
        if all_groups {
            state.group = None;
        }
        let rows: Vec<&Outcome> = mine.into_iter().filter(|o| filter.fits(o)).collect();
        let card = theme::card_at(ui.painter(), rest);
        if rows.is_empty() {
            let texts = (
                tr("Không có điểm nào ở mục này", "There is nothing here"),
                tr("Chọn Tất cả để xem đủ 48 điểm.", "Choose All to see the 48 checks."),
            );
            empty(ui, card, None, texts, None);
            return;
        }
        let narrow = rest.width() < 1000.0;
        let col = |title, min, share| Column { title, min, share };
        let mut columns = vec![
            col(tr("Điểm kiểm tra", "Check"), 230.0, 1.0),
            col(tr("Đo được", "Measured"), 170.0, 0.9),
            col(tr("Mức nên đạt", "Should be"), 130.0, 0.4),
            col(tr("Điểm", "Points"), 48.0, 0.0),
            col(tr("Kết quả", "Result"), 118.0, 0.0),
        ];
        if narrow {
            columns.remove(2);
        }
        let site = self.settings.site;
        let mut doing = None;
        let clicked = theme::table(
            ui,
            card.with_max_y(card.bottom() - theme::TABLE_FOOT),
            ("checks", &columns, rows.len(), ROW_H),
            |i| rows[i].check,
            |_| false,
            |row, i| {
                let o = rows[i];
                let (at, room) = row.cell(0);
                let (label, tone) = result(o);
                let painter = row.ui.painter();
                let tile = Rect::from_center_size(at + vec2(15.0, 0.0), vec2(30.0, 30.0));
                theme::icon_tile(painter, tile, advice::icon(o.check), tone.colors());
                let up = at + vec2(42.0, -9.0);
                let name = advice::name(o.check);
                theme::text(painter, up, room - 42.0, name, theme::semi(13.0), p.text);
                let low = at + vec2(42.0, 9.0);
                let group = advice::group_name(o.check.group());
                theme::text(painter, low, room - 42.0, group, theme::regular(12.0), p.text2);
                let (at, room) = row.cell(1);
                let text = teller.measured(o);
                let font = theme::regular(13.0);
                let done = theme::text(row.ui.painter(), at, room, &text, font, p.text);
                if done.width() > room - 14.0 {
                    let id = row.ui.id().with(("measured", o.check));
                    row.ui.interact(done, id, eframe::egui::Sense::hover()).on_hover_text(&text);
                }
                let last = columns.len() - 1;
                if !narrow {
                    row.text(2, advice::goal(o.check), theme::regular(13.0), p.text2);
                }
                let color = if o.is_failed() { Tone::Bad.colors().1 } else { p.text };
                row.text(last - 1, &points_text(o), theme::mono(12.5), color);
                row.badge(last, label, tone);
            },
            |ui, i| {
                let check = rows[i].check;
                let (label, below, next) = match rows[i].mark == Mark::LeftOut {
                    true => (
                        tr("Tính lại điểm này", "Count it again"),
                        tr("Có hiệu lực từ lần đánh giá tới", "From the next assessment on"),
                        Doing::TakeBack(check),
                    ),
                    false => (
                        tr("Không áp dụng ở đây", "Does not apply here"),
                        tr("Không tính, và báo cáo ghi lý do", "Not counted, with a reason"),
                        Doing::LeaveOut(check),
                    ),
                };
                let is_out = rows[i].mark == Mark::LeftOut;
                let icon = if is_out { icons::REFRESH } else { icons::MINUS };
                if ui.add(MenuItem::new(icon, label, below)).clicked() {
                    doing = Some(next);
                    ui.close_menu();
                }
            },
        );
        if let Some(o) = clicked.map(|i| rows[i]) {
            match &o.mark {
                Mark::Unknown(why) => doing = remedy(*why, site).map(Doing::Then),
                Mark::LeftOut => doing = Some(Doing::TakeBack(o.check)),
                Mark::Points(_) if o.is_failed() => {
                    self.show_assessment(View::Tasks);
                    self.assess_ui.task = Some(o.check);
                }
                Mark::Points(_) => {}
            }
        }
        match doing {
            Some(Doing::Then(then)) => self.attempt(then),
            Some(Doing::LeaveOut(check)) => {
                self.dialog = Some(Dialog::LeaveOut { check, reason: String::new() });
            }
            Some(Doing::TakeBack(check)) => {
                self.worker.leave_out(site, check, None);
                let text = trf!(
                    "“{}” được tính lại từ lần đánh giá tới.",
                    "“{}” counts again from the next assessment on.",
                    advice::name(check)
                );
                self.toast(text, Tone::Good);
            }
            None => {}
        }
    }
}
