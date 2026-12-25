//! How the score changed.

use crate::advice::{self, Teller};
use crate::app::App;
use crate::i18n::{date, tr};
use crate::screens::{line, tools};
use crate::theme::{self, pal, Column, Tone};
use crate::trf;
use bsip_core::assess::Group;
use bsip_core::store::Assessment;
use eframe::egui::{pos2, vec2, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Ui};

/// The scores as a line, the oldest at the left.
fn chart(ui: &Ui, plot: Rect, all: &[Assessment]) {
    let p = pal();
    let painter = ui.painter();
    for step in 0..=4 {
        let y = plot.bottom() - plot.height() * step as f32 / 4.0;
        let color = if step == 0 { p.border_strong } else { p.border_soft };
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, color));
        let label = (step * 25).to_string();
        tools::right_text(ui, pos2(plot.left() - 10.0, y), &label, theme::mono(11.0), p.text3);
    }
    let room = plot.shrink2(vec2(34.0, 0.0));
    let most = (room.width() / 64.0) as usize;
    let known: Vec<_> = all.iter().filter_map(|a| Some((a.time, a.score?))).collect();
    let shown: Vec<_> = known.iter().take(most.max(2)).rev().collect();
    let gap = room.width() / (shown.len().max(2) - 1) as f32;
    let left = if shown.len() == 1 { room.center().x } else { room.left() };
    let at = |i: usize, score: u32| -> Pos2 {
        pos2(left + gap * i as f32, plot.bottom() - plot.height() * score as f32 / 100.0)
    };
    let points: Vec<Pos2> = shown.iter().enumerate().map(|(i, (_, s))| at(i, *s)).collect();
    let color = theme::line_color(0);
    if points.len() > 1 {
        painter.add(Shape::line(points.clone(), Stroke::new(2.0_f32, color)));
    }
    for (point, (time, score)) in points.iter().zip(&shown) {
        painter.circle_filled(*point, 4.5, color);
        painter.circle_filled(*point, 2.0, p.surface);
        let middle = |y: f32, text: &str, font: eframe::egui::FontId, color| {
            let width = theme::width_of(ui, text, font.clone());
            let at = pos2(point.x - width / 2.0, y);
            theme::text(painter, at, width + 1.0, text, font, color);
        };
        middle(point.y - 16.0, &score.to_string(), theme::semi(13.0), p.text);
        let day = date(*time);
        middle(plot.bottom() + 16.0, day.get(..5).unwrap_or(&day), theme::mono(11.0), p.text3);
    }
}

impl App {
    pub(super) fn assess_history(&mut self, ui: &mut Ui, mut rest: Rect, teller: &Teller) {
        let p = pal();
        let all = &teller.rating.assessments;
        let Some(last) = all.first() else { return };
        let high = (rest.height() * 0.42).clamp(190.0, 290.0);
        let card = theme::card_at(ui.painter(), line(&mut rest, high, 16.0));
        let mut inner = card.shrink2(vec2(18.0, 0.0)).with_min_y(card.top() + 14.0);
        let head = line(&mut inner, 24.0, 28.0);
        let about = trf!("{} lần gần nhất", "The last {}", all.len());
        tools::card_title(ui, head, tr("Điểm theo thời gian", "The score over time"), &about);
        let from = pos2(inner.left() + 36.0, inner.top());
        chart(ui, Rect::from_min_max(from, pos2(inner.right(), card.bottom() - 36.0)), all);

        let compared = self.assess_ui.compared.and_then(|id| all.iter().find(|a| a.id == id));
        let compared = compared.or(all.get(1));
        let x = rest.left() + (rest.width() * 0.6).round();
        let (left, right) = rest.split_left_right_at_x(x);
        let card = theme::card_at(ui.painter(), left.with_max_x(x - 16.0));
        let title = tr("Các lần đánh giá", "All assessments");
        let about = tr("Chọn một lần để so", "Choose one to compare");
        let (_, body) = tools::card_head(ui, card, title, about);
        let col = |title, min, share| Column { title, min, share };
        let short = |group| match group {
            Group::Addresses => tr("Địa chỉ", "Addresses"),
            Group::Wiring => tr("Hạ tầng", "Network"),
            Group::Stability => tr("Ổn định", "Stable"),
            group => advice::group_name(group),
        };
        let mut columns =
            vec![col(tr("Ngày", "Day"), 80.0, 1.0), col(tr("Điểm", "Score"), 44.0, 0.3)];
        columns.extend(Group::ALL.map(|g| col(short(g), 54.0, 0.3)));
        if card.width() < 620.0 {
            columns.truncate(2);
        }
        let clicked = theme::table(
            ui,
            body.with_max_y(body.bottom() - theme::TABLE_FOOT),
            ("assessments", &columns, all.len(), theme::ROW_H),
            |i| all[i].id,
            |i| compared.is_some_and(|c| c.id == all[i].id),
            |row, i| {
                let a = &all[i];
                row.text(0, &date(a.time), theme::semi(13.0), p.text);
                let score = a.score.map_or("–".into(), |s| s.to_string());
                row.text(1, &score, theme::mono(13.0), p.text);
                for (c, group) in Group::ALL.into_iter().enumerate().take(columns.len() - 2) {
                    let got = a.group(group).map_or("–".into(), |g| g.to_string());
                    row.text(c + 2, &got, theme::mono(12.5), p.text2);
                }
            },
            |_, _| {},
        );
        if let Some(i) = clicked.filter(|i| *i > 0) {
            self.assess_ui.compared = Some(all[i].id);
        }

        let card = theme::card_at(ui.painter(), right);
        let Some(before) = compared else {
            let title = tr("So sánh", "Compare");
            let (_, body) = tools::card_head(ui, card, title, "");
            theme::at(ui, body.shrink2(vec2(18.0, 14.0)), |ui| {
                let text = tr(
                    "Lần đánh giá tới sẽ được so với lần này.",
                    "The next assessment will be compared with this one.",
                );
                theme::note(ui, text);
            });
            return;
        };
        let title = trf!("So với {}", "Compared with {}", date(before.time));
        let (_, body) = tools::card_head(ui, card, &title, "");
        theme::page(ui, body.shrink2(vec2(18.0, 10.0)), "compare", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let mut same = true;
            for group in Group::ALL {
                let (Some(now), Some(then)) = (last.group(group), before.group(group)) else {
                    continue;
                };
                let step = i64::from(now) - i64::from(then);
                if step == 0 {
                    continue;
                }
                same = false;
                let size = vec2(ui.available_width(), 46.0);
                let (row, hit) = ui.allocate_exact_size(size, Sense::hover());
                let (text, tone) = match step > 0 {
                    true => (format!("+{step}"), Tone::Good),
                    false => (format!("−{}", -step), Tone::Bad),
                };
                let tile = Rect::from_min_size(row.min + vec2(0.0, 6.0), vec2(38.0, 34.0));
                ui.painter().rect_filled(tile, CornerRadius::same(9), tone.colors().0);
                let width = theme::width_of(ui, &text, theme::semi(14.0));
                let at = tile.center() - vec2(width / 2.0, 0.0);
                theme::text(ui.painter(), at, 38.0, &text, theme::semi(14.0), tone.colors().1);
                let at = row.left_center() + vec2(50.0, -9.0);
                let room = row.right() - at.x;
                let name = advice::group_name(group);
                theme::text(ui.painter(), at, room, name, theme::semi(13.0), p.text);
                let why = teller.change_text(group, last, before);
                let at = at + vec2(0.0, 18.0);
                let done =
                    theme::text(ui.painter(), at, room, &why, theme::regular(12.5), p.text2);
                if done.width() > room - 14.0 {
                    hit.on_hover_text(&why);
                }
            }
            if same {
                let text = tr("Điểm của mọi nhóm như nhau.", "All groups are the same.");
                theme::note(ui, text);
            }
        });
    }
}
