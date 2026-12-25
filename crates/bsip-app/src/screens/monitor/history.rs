//! One target over some days: when it was there, how fast it answered, and when it was gone.

use super::{legend, slot_color, slot_legend, slot_text, App, View};
use crate::app::Then;
use crate::i18n::{clock, date, date_time, from_to, how_long, local_seconds, now, share, tr};
use crate::icons;
use crate::screens::{line, title_line};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::watching::{History, DAY, SLOT};
use crate::{trf, words};
use bsip_core::export::Table;
use bsip_core::monitor::picture::{line as averages, strip, Numbers, Slot};
use bsip_core::monitor::schedule::weekday;
use bsip_core::monitor::Goal;
use eframe::egui::{self, pos2, vec2, CornerRadius, Rect, Sense, Shape, Stroke, Ui};

/// While the screen is open the history is read again after so many seconds.
const AGAIN: i64 = 60;
const HOUR: i64 = 3_600;

pub(super) fn day_name(day: u8) -> &'static str {
    let vi = ["T2", "T3", "T4", "T5", "T6", "T7", "CN"];
    let en = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
    let i = usize::from(day % 7);
    tr(vi[i], en[i])
}

/// `18/12`
fn short_date(time: i64) -> String {
    date(time).chars().take(5).collect()
}

/// How the time is cut into rows of cells, and how long one point of the chart is.
struct Cut {
    row: i64,
    cell: i64,
    point: i64,
}

fn cut(days: u32) -> Cut {
    match days {
        1 => Cut { row: 3 * HOUR, cell: 300, point: 600 },
        7 => Cut { row: DAY, cell: SLOT, point: HOUR },
        30 => Cut { row: 7 * DAY, cell: 3 * HOUR, point: 4 * HOUR },
        _ => Cut { row: 7 * DAY, cell: 3 * HOUR, point: 12 * HOUR },
    }
}

/// The top of the chart: twice a round number, so that the line in the middle has one as well.
fn top_of(max: f32) -> f32 {
    let steps = [5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1_000.0, 2_000.0];
    2.0 * steps.into_iter().find(|s| s * 2.0 >= max).unwrap_or(5_000.0)
}

impl App {
    fn ask_history(&mut self, goal: Goal) {
        let (now, days) = (now(), self.monitor_ui.days);
        let fresh = self.monitor_ui.asked.is_some_and(|(g, d, time)| {
            (g, d) == (goal, days) && (now - time).abs() < AGAIN
        });
        if !fresh {
            self.monitor_ui.asked = Some((goal, days, now));
            self.worker.read_history(self.settings.site, goal, days);
        }
    }

    pub(super) fn monitor_history(&mut self, ui: &mut Ui, goal: Goal) {
        self.ask_history(goal);
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let mut about = vec![self.goal_name(goal)];
        match goal {
            Goal::Device(id) => {
                if let Some(row) = self.rows.iter().find(|r| r.device == Some(id)) {
                    let found = |f: &Option<_>| f.as_ref().map(super::super::about::found_text);
                    let made = [found(&row.identity.vendor), found(&row.identity.model)];
                    let made: Vec<String> = made.into_iter().flatten().collect();
                    let ip = row.ip.to_string();
                    let name = about[0].clone();
                    let more = [made.join(" "), ip].into_iter();
                    about.extend(more.filter(|t| !t.is_empty() && *t != name));
                }
            }
            Goal::Gateway => {
                about.extend(self.site().and_then(|s| s.gateway_ip).map(|ip| ip.to_string()));
            }
            Goal::Internet => about.push(self.watching.monitor.internet.to_string()),
        }
        let title = tr("Lịch sử kết nối", "Connection history");
        let mut then = None;
        title_line(ui, head, title, &about.join(", "), |ui| {
            if let Goal::Device(id) = goal {
                let button = theme::button(Kind::Soft, tr("Xem thiết bị", "Show device"));
                if ui.add(button.icon(icons::DEVICES)).clicked() {
                    then = Some(Then::Show(id));
                }
            }
            if ui.add(theme::button(Kind::Secondary, tr("Về danh sách", "Back"))).clicked() {
                then = Some(Then::Watch(View::Overview));
            }
        });
        let chips = line(&mut rest, theme::CONTROL_H, 14.0);
        theme::at(ui, chips, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let days = [
                    (1, tr("24 giờ", "24 hours")),
                    (7, tr("7 ngày", "7 days")),
                    (30, tr("30 ngày", "30 days")),
                    (90, tr("90 ngày", "90 days")),
                ];
                theme::choice(ui, &mut self.monitor_ui.days, &days);
            });
        });
        let days = self.monitor_ui.days;
        let history = self.monitor_ui.history.take();
        // The last answer may be about something else.
        let shown = history.as_ref().filter(|h| (h.goal, h.days) == (goal, days));
        let mut table = None;
        theme::at_right(ui, chips, |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let button = theme::button(Kind::Secondary, tr("Xuất Excel", "Export"));
            let ready = shown.is_some() && !self.exporting;
            if ui.add_enabled(ready, button.icon(icons::DOWNLOAD)).clicked() {
                table = shown.map(|h| self.outage_table(h));
            }
            if let Some(h) = shown {
                let text = match h.days {
                    1 => from_to(h.from, now(), now()),
                    _ => trf!("{} đến {}", "{} to {}", date(h.from), date(h.to - 1)),
                };
                let font = theme::regular(13.0);
                ui.label(egui::RichText::new(text).font(font).color(p.text2));
            }
        });
        if let Some(h) = shown {
            theme::page(ui, rest, "history", |ui| self.history_page(ui, h, rest.height()));
        }
        self.monitor_ui.history = history;
        if let Some(table) = table {
            self.export(table);
        }
        if let Some(then) = then {
            self.attempt(then);
        }
    }

    fn history_page(&self, ui: &mut Ui, h: &History, height: f32) {
        ui.spacing_mut().item_spacing.y = 16.0;
        let width = ui.available_width();
        let (cards, _) = ui.allocate_exact_size(vec2(width, 100.0), Sense::hover());
        history_numbers(ui, cards, h);
        let (charts, _) = ui.allocate_exact_size(vec2(width, 268.0), Sense::hover());
        let half = (width - 16.0) / 2.0;
        presence_card(ui, charts.with_max_x(charts.left() + half), h);
        answer_card(ui, charts.with_min_x(charts.right() - half), h);
        // The list has its own scroll bar when it is long.
        let rows = h.outages.len().clamp(1, 12) as f32;
        let list = 46.0 + theme::HEAD_H + rows * 42.0 + theme::TABLE_FOOT;
        let list = list.max(height - 100.0 - 268.0 - 34.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, list), Sense::hover());
        self.outage_list(ui, rect, h);
    }

    /// What else was gone, without the dot at the end of the sentence.
    fn others_text(&self, others: &bsip_core::monitor::incident::Others) -> String {
        let text = words::others(others, &|goal| self.goal_name(goal));
        text.trim_end_matches('.').to_string()
    }

    fn outage_list(&self, ui: &mut Ui, rect: Rect, h: &History) {
        let (p, now) = (pal(), now());
        let mut inner = theme::card_at(ui.painter(), rect);
        let head = line(&mut inner, 46.0, 0.0);
        let at = head.left_center() + vec2(17.0, 0.0);
        let title = tr("Các lần mất kết nối", "Lost connections");
        let painted = theme::text(ui.painter(), at, 300.0, title, theme::semi(14.5), p.text);
        let at = pos2(painted.right() + 8.0, at.y);
        let count = h.outages.len().to_string();
        theme::text(ui.painter(), at, 60.0, &count, theme::mono(12.0), p.text3);
        inner.max.y -= theme::TABLE_FOOT;
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Từ lúc", "From"), 140.0, 0.1),
            column(tr("Đến lúc", "Until"), 140.0, 0.1),
            column(tr("Kéo dài", "Lasted"), 120.0, 0.1),
            column(tr("Cùng lúc đó", "At that time"), 180.0, 1.0),
        ];
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (o, others) = &h.outages[i];
            row.text(0, &date_time(o.start), theme::semi(13.0), p.text);
            match o.end {
                Some(end) => row.text(1, &date_time(end), theme::regular(13.0), p.text),
                None => row.badge(1, tr("Đang mất", "Lost now"), Tone::Bad),
            }
            let long = how_long(o.end.unwrap_or(now) - o.start);
            row.text(2, &long, theme::regular(13.0), p.text);
            row.text(3, &self.others_text(others), theme::regular(13.0), p.text);
        };
        let table = ("outages", &columns[..], h.outages.len(), 42.0);
        theme::table(ui, inner, table, |i| h.outages[i].0.id, |_| false, paint, |_, _| {});
        if h.outages.is_empty() {
            let at = inner.left_top() + vec2(17.0, theme::HEAD_H + 25.0);
            let text = match Numbers::of(&h.spans).present {
                Some(_) => tr("Không mất lần nào trong khoảng này.", "Never lost in this time."),
                None => tr("Chưa đo trong khoảng này.", "Nothing was measured in this time."),
            };
            theme::text(ui.painter(), at, inner.width(), text, theme::regular(13.0), p.text2);
        }
    }

    fn outage_table(&self, h: &History) -> Table {
        let name = trf!("Mất kết nối {}", "Lost {}", self.goal_name(h.goal));
        let head = [
            tr("Từ lúc", "From"),
            tr("Đến lúc", "Until"),
            tr("Kéo dài (phút)", "Lasted (minutes)"),
            tr("Cùng lúc đó", "At that time"),
            tr("Ghi chú", "Notes"),
        ];
        let line = |(o, others): &(bsip_core::monitor::incident::Outage, _)| {
            let end = o.end.map_or(tr("Đang mất", "Lost now").into(), date_time);
            let minutes = (o.end.unwrap_or(now()) - o.start + 30) / 60;
            vec![
                date_time(o.start),
                end,
                minutes.to_string(),
                self.others_text(others),
                o.note.clone(),
            ]
        };
        Table {
            name,
            head: head.map(String::from).to_vec(),
            rows: h.outages.iter().map(line).collect(),
        }
    }
}

fn history_numbers(ui: &Ui, rect: Rect, h: &History) {
    let (p, now) = (pal(), now());
    let numbers = Numbers::of(&h.spans);
    let long = |o: &bsip_core::monitor::incident::Outage| {
        o.end.unwrap_or(now) - o.start.max(h.from)
    };
    let total: i64 = h.outages.iter().map(|(o, _)| long(o)).sum();
    let longest = h.outages.iter().map(|(o, _)| o).max_by_key(|o| long(o));
    let none = || "–".to_string();
    let cards = [
        (
            tr("Có mặt", "Present"),
            numbers.present.map_or_else(none, share),
            match numbers.present {
                Some(_) => tr("trong thời gian có đo", "of the measured time").to_string(),
                None => tr("chưa đo", "not measured").into(),
            },
        ),
        (
            tr("Mất kết nối", "Lost"),
            match h.outages.len() {
                1 if crate::i18n::is_english() => "Once".into(),
                n => trf!("{} lần", "{} times", n),
            },
            match total {
                0 => String::new(),
                _ => trf!("tổng cộng {}", "{} in all", how_long(total)),
            },
        ),
        (
            tr("Lần dài nhất", "Longest"),
            longest.map_or_else(none, |o| how_long(long(o))),
            longest.map_or_else(String::new, |o| {
                trf!("{} lúc {}", "{} at {}", date(o.start), clock(o.start))
            }),
        ),
        (
            tr("Phản hồi trung bình", "Average answer"),
            numbers.average_ms.map_or_else(none, |ms| format!("{:.0} ms", ms.max(1.0))),
            numbers.max_ms.map_or_else(String::new, |ms| {
                trf!("cao nhất {} ms", "{} ms at most", ms)
            }),
        ),
    ];
    let width = (rect.width() - 48.0) / 4.0;
    for (i, (name, value, note)) in cards.into_iter().enumerate() {
        let min = rect.min + vec2(i as f32 * (width + 16.0), 0.0);
        let card = Rect::from_min_size(min, vec2(width, rect.height()));
        theme::card_at(ui.painter(), card);
        let (at, room) = (card.left_top() + vec2(18.0, 25.0), width - 30.0);
        theme::text(ui.painter(), at, room, name, theme::regular(13.0), p.text2);
        let at = at + vec2(0.0, 26.0);
        theme::text(ui.painter(), at, room, &value, theme::semi(17.0), p.text);
        let at = at + vec2(0.0, 25.0);
        theme::text(ui.painter(), at, room, &note, theme::regular(12.5), p.text2);
    }
}

fn chart_head(ui: &Ui, inner: &mut Rect, title: &str) -> Rect {
    let head = line(inner, 46.0, 0.0);
    let at = head.left_center() + vec2(17.0, 0.0);
    theme::text(ui.painter(), at, 200.0, title, theme::semi(14.5), pal().text);
    head
}

/// One row per day, or per week when there are many days.
fn presence_card(ui: &mut Ui, rect: Rect, h: &History) {
    let p = pal();
    let mut inner = theme::card_at(ui.painter(), rect);
    let title = match h.days {
        1 => tr("Có mặt theo giờ", "Presence"),
        7 => tr("Có mặt theo ngày", "Presence by day"),
        _ => tr("Có mặt theo tuần", "Presence by week"),
    };
    let head = chart_head(ui, &mut inner, title);
    let kinds = [Slot::Present, Slot::Lost, Slot::NotMeasured];
    slot_legend(ui, head.right_center() - vec2(17.0, 0.0), &kinds);
    let cut = cut(h.days);
    let count = ((h.to - h.from) / cut.cell) as usize;
    let lost: Vec<_> = h.outages.iter().map(|(o, _)| o.clone()).collect();
    let slots = strip(h.from, cut.cell, count, &h.spans, &lost);
    let in_row = (cut.row / cut.cell) as usize;
    let rows = count.div_ceil(in_row).max(1);
    let label_w = 70.0;
    let plot = Rect::from_min_max(
        inner.left_top() + vec2(17.0 + label_w, 0.0),
        inner.right_bottom() - vec2(17.0, 32.0),
    );
    let row_h = (plot.height() / rows as f32).min(28.0);
    let cell_w = plot.width() / in_row as f32;
    let gap = (cell_w * 0.2).clamp(1.0, 2.0);
    let bar_h = (row_h - 3.0).clamp(4.0, 16.0);
    for (r, part) in slots.chunks(in_row).enumerate() {
        let y = plot.top() + (r as f32 + 0.5) * row_h;
        let start = h.from + r as i64 * cut.row;
        let day = short_date(start);
        let text = match h.days {
            1 => clock(start),
            7 => format!("{} {day}", day_name(weekday(local_seconds(start)))),
            _ => day,
        };
        let at = pos2(inner.left() + 17.0, y);
        theme::text(ui.painter(), at, label_w, &text, theme::regular(12.0), p.text2);
        for (i, slot) in part.iter().enumerate() {
            let min = pos2(plot.left() + i as f32 * cell_w, y - bar_h / 2.0);
            let bar = Rect::from_min_size(min, vec2(cell_w - gap, bar_h));
            ui.painter().rect_filled(bar, CornerRadius::same(2), slot_color(*slot));
        }
    }
    let axis = plot.top() + rows as f32 * row_h + 14.0;
    let marks: Vec<String> = match h.days {
        1 => (0..=3).map(|i| trf!("+{} giờ", "+{} h", i)).collect(),
        7 => (0..=4).map(|i| trf!("{} giờ", "{}:00", i * 6)).collect(),
        _ => (0..7)
            .map(|i| day_name(weekday(local_seconds(h.from + i * DAY))).to_string())
            .collect(),
    };
    for (i, text) in marks.iter().enumerate() {
        let width = theme::width_of(ui, text, theme::mono(11.0));
        let x = match h.days {
            // Below the middle of the day.
            30.. => plot.left() + (i as f32 + 0.5) / 7.0 * plot.width() - width / 2.0,
            _ => plot.left() + i as f32 / (marks.len() - 1) as f32 * (plot.width() - width),
        };
        theme::text(ui.painter(), pos2(x, axis), width + 1.0, text, theme::mono(11.0), p.text3);
    }
    let area = Rect::from_min_size(plot.min, vec2(plot.width(), rows as f32 * row_h));
    let response = ui.interact(area, ui.id().with("presence"), Sense::hover());
    if let Some(at) = response.hover_pos() {
        let row = ((at.y - area.top()) / row_h) as usize;
        let i = row * in_row + (((at.x - area.left()) / cell_w) as usize).min(in_row - 1);
        if let Some(slot) = slots.get(i) {
            let start = h.from + i as i64 * cut.cell;
            let time = format!("{} {}", short_date(start), clock(start));
            let end = clock(start + cut.cell);
            let text = trf!("{} đến {}: {}", "{} to {}: {}", time, end, slot_text(*slot));
            response.on_hover_text_at_pointer(text);
        }
    }
}

/// How fast the answers were, and when there were none.
fn answer_card(ui: &mut Ui, rect: Rect, h: &History) {
    let (p, now) = (pal(), now());
    let mut inner = theme::card_at(ui.painter(), rect);
    let head = chart_head(ui, &mut inner, tr("Phản hồi", "Answers"));
    let each = match h.days {
        1 => tr("Trung bình mỗi 10 phút", "Average of 10 minutes"),
        7 => tr("Trung bình mỗi giờ", "Average of an hour"),
        30 => tr("Trung bình mỗi 4 giờ", "Average of 4 hours"),
        _ => tr("Trung bình mỗi 12 giờ", "Average of 12 hours"),
    };
    let band = Tone::Bad.colors().0;
    let items = [(p.accent, each), (band, tr("Lúc mất kết nối", "Lost"))];
    legend(ui, head.right_center() - vec2(17.0, 0.0), &items);
    let plot = Rect::from_min_max(
        inner.left_top() + vec2(72.0, 8.0),
        inner.right_bottom() - vec2(17.0, 40.0),
    );
    let cut = cut(h.days);
    let count = ((h.to - h.from) / cut.point) as usize;
    let points = averages(h.from, cut.point, count, &h.spans);
    let top = top_of(points.iter().flatten().fold(0.0, |a, b| a.max(*b)));
    let x_of = |time: i64| {
        let part = (time - h.from) as f32 / (h.to - h.from) as f32;
        plot.left() + plot.width() * part.clamp(0.0, 1.0)
    };
    for (o, _) in &h.outages {
        let (from, to) = (x_of(o.start), x_of(o.end.unwrap_or(now)));
        let bar = Rect::from_x_y_ranges(from..=to.max(from + 3.0), plot.y_range());
        ui.painter().rect_filled(bar, CornerRadius::ZERO, band);
    }
    for i in 0..=2 {
        let y = plot.bottom() - plot.height() * i as f32 / 2.0;
        ui.painter().hline(plot.x_range(), y, Stroke::new(1.0_f32, p.border_soft));
        let text = format!("{:.0} ms", top * i as f32 / 2.0);
        let at = pos2(inner.left() + 17.0, y);
        theme::text(ui.painter(), at, 54.0, &text, theme::mono(11.0), p.text3);
    }
    let marks: Vec<(i64, String)> = match h.days {
        1 => (0..=4).map(|i| h.from + i * DAY / 4).map(|t| (t, clock(t))).collect(),
        7 => (0..7).map(|i| h.from + i * DAY).map(|t| (t, short_date(t))).collect(),
        _ => {
            let step = i64::from(h.days) * DAY / 6;
            (0..6).map(|i| h.from + i * step).map(|t| (t, short_date(t))).collect()
        }
    };
    for (time, text) in marks {
        let width = theme::width_of(ui, &text, theme::mono(11.0));
        let x = x_of(time).min(plot.right() - width);
        let at = pos2(x, plot.bottom() + 16.0);
        theme::text(ui.painter(), at, width + 1.0, &text, theme::mono(11.0), p.text3);
    }
    let at_point = |i: usize, ms: f32| {
        let x = plot.left() + plot.width() * (i as f32 + 0.5) / count as f32;
        pos2(x, plot.bottom() - plot.height() * (ms / top).min(1.0))
    };
    let mut part = vec![];
    for i in 0..=points.len() {
        match points.get(i).copied().flatten() {
            Some(ms) => part.push(at_point(i, ms)),
            // A gap: nothing was measured, or there was no answer.
            None => match std::mem::take(&mut part) {
                one if one.len() == 1 => {
                    ui.painter().circle_filled(one[0], 1.5, p.accent);
                }
                more => {
                    ui.painter().add(Shape::line(more, Stroke::new(1.5_f32, p.accent)));
                }
            },
        }
    }
    let response = ui.interact(plot, ui.id().with("answers"), Sense::hover());
    if let Some(at) = response.hover_pos() {
        let i = ((at.x - plot.left()) / plot.width() * count as f32) as usize;
        let start = h.from + i as i64 * cut.point;
        if let Some(ms) = points.get(i).copied().flatten() {
            ui.painter().circle_filled(at_point(i, ms), 3.0, p.accent);
            let time = format!("{} {}", short_date(start), clock(start));
            let ms = crate::i18n::decimal(ms);
            response.on_hover_text_at_pointer(format!("{time}: {ms} ms"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_is_cut_without_a_rest() {
        for days in [1, 7, 30, 90] {
            let (cut, all) = (cut(days), i64::from(days) * DAY);
            assert_eq!((all % cut.cell, cut.row % cut.cell, all % cut.point), (0, 0, 0));
            assert!(all / cut.row <= 13 && all / cut.point <= 200, "{days}");
        }
        assert_eq!((top_of(0.0), top_of(8.0), top_of(97.0), top_of(9_000.0)),
            (10.0, 10.0, 100.0, 10_000.0));
    }
}
