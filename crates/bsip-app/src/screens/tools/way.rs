//! The way to a target, watched for minutes or hours: which hop loses packets, and since when.

use super::ping::step_for;
use super::{card_head, card_title, percent, right_text};
use crate::app::App;
use crate::i18n::{date_time, decimal, now, tr};
use crate::icons::{self, Icon};
use crate::screens::{banner_box, empty, line};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::trf;
use bsip_core::export::Table;
use bsip_core::route::{Answer, Cell, Point, Route, Side, Verdict};
use bsip_core::scan::StopFlag;
use eframe::egui::{
    pos2, vec2, Color32, CornerRadius, Key, Pos2, Rect, Sense, Shape, Stroke, Ui,
};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

/// The chart and the small bars show so many seconds.
const SHOWN: u32 = 900;
const ROW_H: f32 = 40.0;
/// So many hops have room before the table scrolls.
const ROWS: usize = 12;

pub struct Way {
    pub(super) id: u64,
    pub(super) text: String,
    pub(super) ip: Option<Ipv4Addr>,
    route: Route,
    stop: StopFlag,
    started: Instant,
    began: i64,
    runs: bool,
}

impl Drop for Way {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

impl Way {
    /// One that stands still after `route` was watched.
    #[cfg(any(test, debug_assertions))]
    pub fn made(text: &str, ip: Ipv4Addr, route: Route) -> Self {
        let began = now() - i64::from(route.now);
        Self {
            id: 0,
            text: text.into(),
            ip: Some(ip),
            route,
            stop: StopFlag::default(),
            started: Instant::now(),
            began,
            runs: false,
        }
    }

    pub fn rounds(&self) -> usize {
        self.route.rounds
    }

    fn target(&self) -> String {
        self.ip.map_or(self.text.clone(), |ip| ip.to_string())
    }

    /// The name of a hop, or what is known instead of it.
    fn name<'a>(&'a self, point: &'a Point) -> &'a str {
        let first_outside = || {
            let mut outside =
                self.route.points.iter().filter(|p| self.route.side(p.number) == Side::Outside);
            outside.next().is_some_and(|p| p.number == point.number)
        };
        match &point.name {
            Some(name) => name,
            None if point.ip == self.ip => tr("Đích", "The target"),
            None if point.number == 1 => "Gateway",
            None if first_outside() => {
                tr("Nhà mạng, chặng đầu", "The provider, first hop")
            }
            None => tr("Không có tên", "No name"),
        }
    }

    /// What is wrong, and where.
    fn verdict(&self) -> Option<((Icon, Tone), (String, String))> {
        let good = (icons::CHECK, Tone::Good);
        let warning = (icons::WARNING, Tone::Warning);
        let end = self.route.points.last().map_or(0.0, |p| p.stats().loss);
        Some(match self.route.verdict() {
            Verdict::TooEarly => return None,
            Verdict::Good => (
                good,
                (
                    tr("Đường đi tốt", "The way is good").into(),
                    trf!(
                        "Mọi chặng đều trả lời. Đích mất {} gói.",
                        "All hops answer. The target loses {} of the packets.",
                        percent(end)
                    ),
                ),
            ),
            Verdict::Harmless { hop } => (
                good,
                (
                    trf!(
                        "Chặng {} đôi khi không trả lời, nhưng không sao",
                        "Hop {} does not always answer, which is harmless",
                        hop
                    ),
                    tr(
                        "Các chặng sau và đích vẫn trả lời đủ, nên đường đi không mất gói.",
                        "The hops behind it and the target answer, so nothing is lost on the way.",
                    )
                    .into(),
                ),
            ),
            Verdict::Loss { hop, side: Side::First } => (
                (icons::WARNING, Tone::Bad),
                (
                    trf!(
                        "Mất gói ngay ở chặng {}, trong mạng của bạn",
                        "Packets are lost at hop {}, in your own network",
                        hop
                    ),
                    tr(
                        "Xem dây, cổng switch hoặc Wi-Fi giữa máy này và gateway. Nhà mạng không \
                         có lỗi ở đây.",
                        "Look at the cable, the port or the Wi-Fi between this computer and the \
                         gateway. This is not the fault of the provider.",
                    )
                    .into(),
                ),
            ),
            Verdict::Loss { hop, side: Side::Inside } => (
                (icons::WARNING, Tone::Bad),
                (
                    trf!(
                        "Mất gói bắt đầu ở chặng {}, bên trong mạng của bạn",
                        "Packets are lost from hop {} on, inside your network",
                        hop
                    ),
                    tr(
                        "Gateway trả lời tốt. Lỗi nằm giữa gateway và router ở chặng đó.",
                        "The gateway answers well. The fault is between it and the router there.",
                    )
                    .into(),
                ),
            ),
            Verdict::Loss { hop, side: Side::Outside } => (
                warning,
                (
                    trf!(
                        "Mất gói bắt đầu ở chặng {}, bên ngoài mạng của bạn",
                        "Packets are lost from hop {} on, outside your network",
                        hop
                    ),
                    trf!(
                        "Các chặng trước đều tốt. Từ chặng {} tới đích đều mất gói, nên lỗi nằm \
                         ở đó.",
                        "The hops before it are good. From hop {} to the target all lose packets, \
                         so the fault is there.",
                        hop
                    ),
                ),
            ),
            Verdict::SilentTarget => (
                warning,
                (
                    tr("Đích không trả lời ping", "The target does not answer ping").into(),
                    tr(
                        "Các chặng trước vẫn trả lời. Đích có thể đang tắt hoặc chặn ping.",
                        "The hops before it do. The target may be off, or it refuses ping.",
                    )
                    .into(),
                ),
            ),
            Verdict::NoAnswer => (
                (icons::UNPLUG, Tone::Bad),
                (
                    tr("Không chặng nào trả lời", "No hop answers").into(),
                    tr(
                        "Xem máy này còn nối mạng không, và tường lửa có chặn ping không.",
                        "Look whether this computer is connected, and whether a firewall refuses \
                         ping.",
                    )
                    .into(),
                ),
            ),
        })
    }

    fn minutes(&self) -> String {
        let seconds = self.route.now;
        let times = crate::i18n::grouped(self.route.rounds as i64);
        match seconds {
            0..60 => {
                trf!("Đã đo {} giây, mỗi chặng {} lần", "{} s, {} times each hop", seconds, times)
            }
            _ => trf!(
                "Đã đo {} phút, mỗi chặng {} lần",
                "{} min, {} times each hop",
                seconds / 60,
                times
            ),
        }
    }

    fn table(&self) -> Table {
        let ms = |v: Option<f32>| v.map(decimal).unwrap_or_default();
        let row = |p: &Point| {
            let s = p.stats();
            vec![
                p.number.to_string(),
                p.ip.map(|ip| ip.to_string()).unwrap_or_default(),
                if p.is_silent() { String::new() } else { self.name(p).to_string() },
                percent(s.loss),
                p.count().to_string(),
                ms(p.last()),
                ms(s.average),
                ms(s.min),
                ms(s.max),
                ms(s.jitter),
            ]
        };
        let head = [
            tr("Số", "Hop"),
            tr("Địa chỉ", "Address"),
            tr("Tên", "Name"),
            tr("Mất gói", "Loss"),
            tr("Số lần đo", "Times"),
            tr("Gần nhất (ms)", "Last (ms)"),
            tr("Trung bình (ms)", "Average (ms)"),
            tr("Tốt nhất (ms)", "Best (ms)"),
            tr("Xấu nhất (ms)", "Worst (ms)"),
            tr("Dao động (ms)", "Jitter (ms)"),
        ];
        Table {
            name: trf!("Đường đi tới {}", "Way to {}", self.target()),
            head: head.iter().map(|h| h.to_string()).collect(),
            rows: self.route.points.iter().map(row).collect(),
        }
    }

    /// The table as text, for a message to the provider. The names of the own devices stay out.
    pub fn message(&self) -> String {
        let mut out = vec![
            trf!("Đường đi tới {}", "The way to {}", self.target()),
            trf!(
                "Đo từ {}, {} lần mỗi chặng, mỗi giây một lần",
                "Measured since {}, {} times each hop, once a second",
                date_time(self.began),
                self.route.rounds
            ),
        ];
        if let Some((_, (title, _))) = self.verdict() {
            out.push(title);
        }
        out.push(String::new());
        for p in &self.route.points {
            let s = p.stats();
            let ip = match (p.ip, self.route.side(p.number)) {
                (None, _) => tr("không trả lời", "no answer").to_string(),
                (Some(_), Side::First | Side::Inside) => {
                    tr("trong mạng của khách", "inside the network").to_string()
                }
                (Some(ip), Side::Outside) => ip.to_string(),
            };
            let average = s.average.map_or("–".into(), decimal);
            let worst = s.max.map_or("–".into(), decimal);
            out.push(trf!(
                "{}. {}, mất {}, trung bình {} ms, xấu nhất {} ms",
                "{}. {}, loss {}, average {} ms, worst {} ms",
                p.number,
                ip,
                percent(s.loss),
                average,
                worst
            ));
        }
        out.join("\n")
    }
}

/// The columns of the table; a narrow one has fewer.
#[derive(Clone, Copy, PartialEq)]
enum Col {
    Number,
    Address,
    Loss,
    Last,
    Average,
    Best,
    Worst,
    Jitter,
    Lately,
}

impl Col {
    fn look(self, narrow: bool) -> Column<'static> {
        let col = |title, min, share| Column { title, min, share };
        match self {
            Col::Number => col(tr("Số", "Hop"), 30.0, 0.0),
            Col::Address => {
                col(tr("Địa chỉ", "Address"), if narrow { 170.0 } else { 250.0 }, 1.0)
            }
            Col::Loss => col(tr("Mất gói", "Loss"), 60.0, 0.0),
            Col::Last => col(tr("Gần nhất", "Last"), 66.0, 0.0),
            Col::Average => col(tr("Trung bình", "Average"), 76.0, 0.0),
            Col::Best => col(tr("Tốt nhất", "Best"), 62.0, 0.0),
            Col::Worst => col(tr("Xấu nhất", "Worst"), 66.0, 0.0),
            Col::Jitter => col(tr("Dao động", "Jitter"), 66.0, 0.0),
            Col::Lately => col(tr("15 phút qua", "Last 15 min"), 180.0, 0.0),
        }
    }
}

fn paint_cells(ui: &Ui, at: Pos2, cells: &[Cell]) {
    let p = pal();
    for (i, cell) in cells.iter().enumerate() {
        let color = match cell {
            Cell::Empty => p.cell_free,
            Cell::Good => p.cell_approved,
            Cell::Weak => p.cell_unknown,
            Cell::Bad => p.cell_refused,
        };
        let bar = Rect::from_center_size(
            pos2(at.x + 1.5 + i as f32 * 4.0, at.y),
            vec2(3.0, 16.0),
        );
        ui.painter().rect_filled(bar, CornerRadius::same(1), color);
    }
}

/// The times of one hop as a line that breaks where answers are missing.
fn chart(ui: &Ui, plot: Rect, point: &Point, now: u32) {
    let p = pal();
    let painter = ui.painter();
    let from = now.saturating_sub(SHOWN);
    let max = point.samples().filter(|(s, _)| *s >= from).filter_map(|(_, ms)| ms);
    let step = step_for(max.fold(0.0, f32::max));
    for i in 0..=4 {
        let y = plot.bottom() - plot.height() * i as f32 / 4.0;
        let color = if i == 0 { p.border_strong } else { p.border_soft };
        painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, color));
        let label = format!("{:.0}", step * i as f32);
        right_text(ui, pos2(plot.left() - 10.0, y), &label, theme::mono(11.0), p.text3);
    }
    let times = [
        (0.0, tr("15 phút trước", "15 min ago")),
        (0.5, tr("7 phút trước", "7 min ago")),
        (1.0, tr("bây giờ", "now")),
    ];
    for (share, text) in times {
        let width = theme::width_of(ui, text, theme::mono(11.0));
        let x = plot.left() + plot.width() * share - width * share;
        let at = pos2(x, plot.bottom() + 16.0);
        theme::text(painter, at, width + 1.0, text, theme::mono(11.0), p.text3);
    }
    let color = theme::line_color(0);
    let mut part: Vec<Pos2> = vec![];
    let mut last = None;
    let draw = |part: &mut Vec<Pos2>| match std::mem::take(part) {
        one if one.len() == 1 => drop(painter.circle_filled(one[0], 1.5, color)),
        more => drop(painter.add(Shape::line(more, Stroke::new(1.5_f32, color)))),
    };
    for (second, ms) in point.samples().filter(|(s, _)| *s >= from) {
        if ms.is_none() || last.is_some_and(|l| second > l + 3) {
            draw(&mut part);
        }
        last = Some(second);
        if let Some(ms) = ms {
            let x = plot.right() - plot.width() * (now - second) as f32 / SHOWN as f32;
            let y = plot.bottom() - plot.height() * (ms / (step * 4.0)).min(1.0);
            part.push(pos2(x, y));
        }
    }
    draw(&mut part);
}

/// How the table is read.
fn explained(ui: &mut Ui) {
    let p = pal();
    let lines = [
        (
            Tone::Bad,
            tr("Mất gói từ một chặng tới tận đích", "Loss from one hop to the target"),
            tr("Lỗi thật, bắt đầu ở chặng đó.", "A real fault, which begins at that hop."),
        ),
        (
            Tone::Good,
            tr("Chỉ một chặng giữa mất gói", "Only one hop in between loses packets"),
            tr(
                "Thường không sao. Thiết bị đó ít ưu tiên trả lời ping.",
                "Usually harmless. That device has more important things to do.",
            ),
        ),
        (
            Tone::Warning,
            tr("Mất ngay ở chặng 1", "Loss at hop 1 already"),
            tr(
                "Lỗi trong mạng của bạn: dây, Wi-Fi hoặc gateway.",
                "A fault in your own network: a cable, the Wi-Fi or the gateway.",
            ),
        ),
    ];
    for (tone, title, text) in lines {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 18.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, tone.colors().1);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                theme::label(ui, title, theme::semi(13.0), p.text);
                theme::label(ui, text, theme::regular(12.5), p.text2);
            });
        });
        ui.add_space(6.0);
    }
}

impl App {
    /// Watches the way to this address or name from now on.
    pub fn start_way(&mut self, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let id = self.tools_ui.next_id();
        let stop = self.worker.watch_way(id, text.clone());
        self.tools_ui.way_text = text.clone();
        self.tools_ui.way = Some(Way {
            id,
            text,
            ip: None,
            route: Route::default(),
            stop,
            started: Instant::now(),
            began: now(),
            runs: true,
        });
    }

    pub(super) fn way_round(&mut self, id: u64, mut answers: Vec<Answer>) {
        for a in &mut answers {
            a.name = a.ip.and_then(|ip| self.name_at(ip)).or(a.name.take());
        }
        if let Some(way) = self.tools_ui.way.as_mut().filter(|w| w.id == id && w.runs) {
            way.route.add(way.started.elapsed().as_secs() as u32, &answers);
        }
    }

    pub(super) fn way_page(&mut self, ui: &mut Ui, rest: Rect) {
        let verdict = self.tools_ui.way.as_ref().and_then(Way::verdict);
        let hops = self.tools_ui.way.as_ref().map_or(0, |w| w.route.points.len());
        if hops == 0 {
            let card = theme::card_at(ui.painter(), rest);
            let body = self.way_line(ui, card);
            let waits = self.tools_ui.way.as_ref().is_some_and(|w| w.runs);
            let texts = match waits {
                true => (
                    tr("Đang dò đường đi", "Looking for the way"),
                    tr(
                        "Các chặng hiện ra sau vài giây.",
                        "The hops appear within some seconds.",
                    ),
                ),
                false => (
                    tr("Chưa theo dõi đường đi nào", "No way is watched"),
                    tr(
                        "Nhập một địa chỉ rồi bấm Đo. Phần mềm hỏi mọi chặng mỗi giây một lần, để \
                         thấy mất gói bắt đầu từ đâu. Hợp với lỗi lúc có lúc không.",
                        "Type an address and press Measure. The app asks every hop once a second, \
                         which shows where packets get lost. Good for faults that come and go.",
                    ),
                ),
            };
            let look = (icons::ROUTE, theme::Tile::Teal.colors());
            empty(ui, body.with_min_y(body.top() - 14.0), Some(look), texts, None);
            return;
        }
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        theme::page(ui, rest, "way", |ui| {
            let table = 64.0 + theme::HEAD_H + 1.0 + ROW_H * hops.min(ROWS) as f32;
            let table = table + theme::TABLE_FOOT + 2.0;
            let banner = if verdict.is_some() { 72.0 } else { 0.0 };
            let low = 258.0;
            let size = vec2(ui.available_width(), table + 14.0 + banner + low);
            let (mut rest, _) = ui.allocate_exact_size(size, Sense::hover());
            let card = theme::card_at(ui.painter(), line(&mut rest, table, 14.0));
            let body = self.way_line(ui, card);
            self.way_table(ui, body.with_max_y(body.bottom() - theme::TABLE_FOOT));

            if let Some(((icon, tone), (title, text))) = &verdict {
                let label = tr("Chép để gửi nhà mạng", "Copy for the provider");
                let is_theirs = *tone == Tone::Warning && *icon == icons::WARNING;
                let button =
                    is_theirs.then(|| theme::button(Kind::Secondary, label).icon(icons::COPY));
                if banner_box(ui, &mut rest, (icon, tone.colors()), (title, text), button) {
                    let message = self.tools_ui.way.as_ref().map(Way::message);
                    ui.ctx().copy_text(message.unwrap_or_default());
                    let text = tr("Đã chép kết quả đo.", "The measurement is copied.");
                    self.toast(text, Tone::Good);
                }
            }
            let share = if rest.width() < 1000.0 { 0.58 } else { 0.66 };
            let x = rest.left() + rest.width() * share;
            let (left, right) = rest.split_left_right_at_x(x);
            let left = theme::card_at(ui.painter(), left.with_max_x(x - 16.0));
            let Some(way) = &self.tools_ui.way else { return };
            let mut inner = left.shrink2(vec2(18.0, 0.0)).with_min_y(left.top() + 14.0);
            let head = line(&mut inner, 24.0, 18.0);
            let title = trf!("Độ trễ tới {}", "Delay to {}", way.target());
            let about = tr("ms, chỗ đứt là mất gói", "ms, a gap is a lost packet");
            card_title(ui, head, &title, about);
            if let Some(point) = way.route.points.last() {
                let plot = Rect::from_min_max(
                    inner.min + vec2(38.0, 0.0),
                    pos2(inner.right(), left.bottom() - 36.0),
                );
                chart(ui, plot, point, way.route.now);
            }
            let right = theme::card_at(ui.painter(), right);
            let title = tr("Đọc bảng này thế nào", "How to read the table");
            let (_, body) = card_head(ui, right, title, "");
            theme::at(ui, body.shrink2(vec2(18.0, 14.0)), explained);
        });
    }

    /// The field for the address with what runs now. Returns the room below.
    fn way_line(&mut self, ui: &mut Ui, card: Rect) -> Rect {
        let p = pal();
        let (top, body) = card.split_top_bottom_at_y(card.top() + 64.0);
        let bar = top.shrink2(vec2(18.0, 16.0));
        let way = self.tools_ui.way.as_ref();
        let runs = way.is_some_and(|w| w.runs);
        let has_rounds = way.is_some_and(|w| w.rounds() > 0);
        let about = way.filter(|_| has_rounds).map(Way::minutes).unwrap_or_default();
        let (mut toggle, mut export) = (false, false);
        let mut end = bar.right();
        theme::at_right(ui, bar, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let button = match runs {
                true => theme::button(Kind::Danger, tr("Dừng", "Stop")).icon(icons::STOP),
                false => theme::button(Kind::Primary, tr("Đo", "Measure")).icon(icons::PLAY),
            };
            toggle = ui.add(button).clicked();
            if has_rounds {
                let label = tr("Xuất kết quả", "Export");
                let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
                export = ui.add_enabled(!self.exporting, button).clicked();
            }
            end = ui.min_rect().left();
        });
        let width = ((end - bar.left()) * 0.5).clamp(180.0, 320.0);
        let place = Rect::from_min_size(bar.min, vec2(width, bar.height()));
        let text = &mut self.tools_ui.way_text;
        let field = theme::code_input(text, "1.1.1.1", width);
        let r = theme::at(ui, place, |ui| ui.add(field));
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
        let at = pos2(place.right() + 16.0, bar.center().y);
        let room = end - at.x - 16.0;
        theme::text(ui.painter(), at, room, &about, theme::regular(13.0), p.text2);
        if export {
            if let Some(table) = self.tools_ui.way.as_ref().map(Way::table) {
                self.export(table);
            }
        }
        match &mut self.tools_ui.way {
            Some(way) if runs && toggle => {
                way.stop.stop();
                way.runs = false;
            }
            _ if toggle || enter => {
                let text = self.tools_ui.way_text.clone();
                self.start_way(&text);
            }
            _ => {}
        }
        body
    }

    fn way_table(&self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        let Some(way) = &self.tools_ui.way else { return };
        let narrow = rect.width() < 1000.0;
        let columns: &[Col] = match narrow {
            true => {
                &[Col::Number, Col::Address, Col::Loss, Col::Average, Col::Jitter, Col::Lately]
            }
            false => &[
                Col::Number, Col::Address, Col::Loss, Col::Last, Col::Average, Col::Best,
                Col::Worst, Col::Jitter, Col::Lately,
            ],
        };
        let looks: Vec<Column> = columns.iter().map(|c| c.look(narrow)).collect();
        let points = &way.route.points;
        let ms = |v: Option<f32>| v.map_or("–".into(), decimal);
        let bad = Tone::Bad.colors().1;
        let _ = theme::table(
            ui,
            rect,
            ("way-table", &looks, points.len(), ROW_H),
            |i| points[i].number,
            |_| false,
            |row, i| {
                let point = &points[i];
                let stats = point.stats();
                let silent = point.is_silent();
                for (c, col) in columns.iter().enumerate() {
                    let code = |text: &str, color: Color32| {
                        row.text(c, text, theme::mono(12.5), color);
                    };
                    match col {
                        Col::Number => code(&point.number.to_string(), p.text2),
                        Col::Address => {
                            let (at, room) = row.cell(c);
                            let painter = row.ui.painter();
                            let (first, font, second) = match point.ip.filter(|_| !silent) {
                                Some(ip) => (ip.to_string(), theme::mono(12.5), way.name(point)),
                                None => {
                                    let later = points[i + 1..].iter().any(|p| !p.is_silent());
                                    let text = match later {
                                        true => tr(
                                            "Không sao, chặng sau vẫn trả lời",
                                            "Harmless, the next ones do",
                                        ),
                                        false => "",
                                    };
                                    let first = tr("Không trả lời", "No answer").to_string();
                                    (first, theme::regular(13.0), text)
                                }
                            };
                            let color = if silent { p.text2 } else { p.text };
                            let done = theme::text(painter, at, room, &first, font, color);
                            let x = (at.x + 128.0).max(done.right() + 12.0);
                            let font = theme::regular(12.5);
                            let room = at.x + room - x;
                            if room > 30.0 {
                                theme::text(painter, pos2(x, at.y), room, second, font, p.text2);
                            }
                        }
                        _ if silent && *col != Col::Lately => code("–", p.text3),
                        Col::Loss => {
                            code(&percent(stats.loss), if stats.loss > 0.01 { bad } else { p.text })
                        }
                        Col::Last => code(&ms(point.last()), p.text),
                        Col::Average => code(&ms(stats.average), p.text),
                        Col::Best => code(&ms(stats.min), p.text),
                        Col::Worst => code(&ms(stats.max), p.text),
                        Col::Jitter => code(&ms(stats.jitter), p.text),
                        Col::Lately => {
                            paint_cells(row.ui, row.cell(c).0, &point.cells(way.route.now));
                        }
                    }
                }
            },
            |_, _| {},
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn route(rounds: u32, answers: impl Fn(u32) -> Vec<Answer>) -> Route {
        let mut route = Route::default();
        (0..rounds).for_each(|s| route.add(s, &answers(s)));
        route
    }

    fn answer(number: u8, ip: [u8; 4], ms: Option<f32>) -> Answer {
        Answer { number, ip: Some(ip.into()), ms, name: None }
    }

    #[test]
    fn a_message_for_the_provider_names_nothing_inside() {
        let answers = |s: u32| {
            let lost = |ms: f32| (!s.is_multiple_of(4)).then_some(ms);
            vec![
                Answer { name: Some("GW-VIGOR".into()), ..answer(1, [192, 168, 1, 1], Some(1.0)) },
                answer(2, [203, 0, 113, 1], Some(3.0)),
                answer(3, [203, 0, 113, 9], lost(9.0)),
                answer(4, [1, 1, 1, 1], lost(20.0)),
            ]
        };
        let way = Way::made("1.1.1.1", [1, 1, 1, 1].into(), route(120, answers));
        let (_, (title, _)) = way.verdict().unwrap();
        assert_eq!(title, "Mất gói bắt đầu ở chặng 3, bên ngoài mạng của bạn");
        let text = way.message();
        assert!(!text.contains("192.168") && !text.contains("GW-VIGOR"), "{text}");
        assert!(text.contains("3. 203.0.113.9, mất 25%"), "{text}");
        assert_eq!(way.name(&way.route.points[0]), "GW-VIGOR");
        assert_eq!(way.name(&way.route.points[1]), "Nhà mạng, chặng đầu");
        assert_eq!(way.name(&way.route.points[3]), "Đích");
        let table = way.table();
        assert!(table.rows.iter().all(|r| r.len() == table.head.len()));
    }
}
