//! The Tools screen: continuous ping of several targets, and the way to one of them.

use super::{empty, foot, line};
use super::infra::find::Search;
use crate::app::App;
use crate::i18n::{decimal, tr};
use crate::measure::News;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::diag::{Hop, Reached, Stats, MAX_HOPS};
use bsip_core::scan::StopFlag;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Ui,
};
use std::collections::VecDeque;
use std::net::Ipv4Addr;
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};

/// So long a ping counts for the chart and the numbers.
const SPAN: Duration = Duration::from_secs(60);
const MAX_TARGETS: usize = 6;

/// One target of the continuous ping.
pub struct Target {
    id: u64,
    /// The place of its colour, which it keeps when others are removed.
    color: usize,
    text: String,
    ip: Option<Ipv4Addr>,
    name: Option<String>,
    pub samples: VecDeque<(Instant, Option<f32>)>,
    /// Dropping it ends the thread. None while the ping stands still.
    running: Option<Sender<()>>,
}

impl Target {
    fn title(&self) -> &str {
        self.name.as_deref().unwrap_or(&self.text)
    }

    fn add(&mut self, at: Instant, ms: Option<f32>) {
        self.samples.push_back((at, ms));
        while self.samples.front().is_some_and(|(t, _)| at.duration_since(*t) >= SPAN) {
            self.samples.pop_front();
        }
    }
}

struct Trace {
    id: u64,
    text: String,
    hops: Vec<Hop>,
    end: Option<Reached>,
    stop: StopFlag,
}

impl Drop for Trace {
    fn drop(&mut self) {
        self.stop.stop();
    }
}

#[derive(Default)]
pub struct ToolsUi {
    ping_text: String,
    trace_text: String,
    pub targets: Vec<Target>,
    trace: Option<Trace>,
    /// The other tool is shown: where a device is connected.
    pub finds: bool,
    pub search: Search,
    last_id: u64,
}

impl ToolsUi {
    #[cfg(test)]
    pub fn is_traced(&self) -> bool {
        self.trace.as_ref().is_some_and(|t| t.end.is_some())
    }

    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

/// The distance between the lines of the chart, of which there are four.
fn step_for(max: f32) -> f32 {
    let steps = [1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0];
    steps.into_iter().find(|s| s * 4.0 >= max).unwrap_or(250.0)
}

fn percent(share: f32) -> String {
    let value = share * 100.0;
    match value.fract() == 0.0 {
        true => format!("{value:.0}%"),
        false => format!("{}%", decimal(value)),
    }
}

fn right_text(ui: &Ui, right: Pos2, text: &str, font: egui::FontId, color: Color32) {
    let width = theme::width_of(ui, text, font.clone());
    theme::text(ui.painter(), right - vec2(width, 0.0), width + 1.0, text, font, color);
}

impl App {
    /// The name of the device at this address of the open site, or of the one that had it last.
    fn name_at(&self, ip: Ipv4Addr) -> Option<String> {
        let here = self.rows.iter().filter(|r| r.ip == ip);
        here.max_by_key(|r| (r.online, r.last_seen)).and_then(|r| r.name.clone())
    }

    /// Pings one more target, and the others too when they stand still.
    pub fn add_ping(&mut self, text: &str) {
        let text = text.trim().to_string();
        let targets = &self.tools_ui.targets;
        if text.is_empty() {
            return;
        }
        if targets.iter().any(|t| t.text == text || t.ip.is_some_and(|ip| ip.to_string() == text)) {
            self.tools_ui.ping_text.clear();
            self.start_pings();
            return;
        }
        let Some(color) = (0..MAX_TARGETS).find(|c| targets.iter().all(|t| t.color != *c)) else {
            let text = trf!("Đo được tối đa {} đích.", "Up to {} targets.", MAX_TARGETS);
            return self.toast(text, Tone::Warning);
        };
        let id = self.tools_ui.next_id();
        self.tools_ui.targets.push(Target {
            id,
            color,
            text,
            ip: None,
            name: None,
            samples: VecDeque::new(),
            running: None,
        });
        self.tools_ui.ping_text.clear();
        self.start_pings();
    }

    fn start_pings(&mut self) {
        for target in self.tools_ui.targets.iter_mut().filter(|t| t.running.is_none()) {
            // The address stays the same when a name has two.
            let to = target.ip.map_or(target.text.clone(), |ip| ip.to_string());
            target.running = Some(self.worker.ping(target.id, to));
        }
    }

    pub fn start_trace(&mut self, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() {
            return;
        }
        let id = self.tools_ui.next_id();
        let stop = self.worker.trace(id, text.clone());
        self.tools_ui.trace_text = text.clone();
        self.tools_ui.trace = Some(Trace { id, text, hops: vec![], end: None, stop });
    }

    /// Takes what a measurement tells. It may have been removed in the meantime.
    pub fn measured(&mut self, news: News) {
        let tools = &mut self.tools_ui;
        match news {
            News::Ping { id, at, ms } => {
                if let Some(t) = tools.targets.iter_mut().find(|t| t.id == id) {
                    t.add(at, ms);
                }
            }
            News::Found { id, ip: None, .. } => {
                let text = match tools.targets.iter().position(|t| t.id == id) {
                    Some(i) => tools.targets.remove(i).text,
                    None => match tools.trace.take_if(|t| t.id == id) {
                        Some(trace) => trace.text.clone(),
                        None => return,
                    },
                };
                let text = trf!(
                    "Không tìm thấy “{}”. Hãy nhập một địa chỉ IPv4 hoặc tên máy.",
                    "“{}” was not found. Type an IPv4 address or the name of a device.",
                    text
                );
                self.toast(text, Tone::Bad);
            }
            News::Found { id, ip: Some(ip), name } => {
                let is_ping = tools.targets.iter().any(|t| t.id == id);
                if is_ping && tools.targets.iter().any(|t| t.id != id && t.ip == Some(ip)) {
                    tools.targets.retain(|t| t.id != id);
                    self.toast(trf!("Đang đo {} rồi.", "{} is there already.", ip), Tone::Neutral);
                    return;
                }
                let name = self.name_at(ip).or(name);
                if let Some(t) = self.tools_ui.targets.iter_mut().find(|t| t.id == id) {
                    t.ip = Some(ip);
                    t.name = t.name.take().or(name);
                }
            }
            News::Hop { id, mut hop } => {
                hop.name = hop.ip.and_then(|ip| self.name_at(ip)).or(hop.name);
                if let Some(trace) = self.tools_ui.trace.as_mut().filter(|t| t.id == id) {
                    trace.hops.push(hop);
                }
            }
            News::Traced { id, reached } => {
                if let Some(trace) = tools.trace.as_mut().filter(|t| t.id == id) {
                    trace.end = Some(reached);
                }
            }
        }
    }

    pub fn tools_screen(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let title = tr("Công cụ", "Tools");
        theme::at(ui, head, |ui| theme::title(ui, title));
        let x = theme::width_of(ui, title, theme::bold(25.0)) + 14.0;
        let about = tr(
            "Đo đường truyền tới một thiết bị hoặc một địa chỉ bên ngoài",
            "Measure the connection to a device or to an address outside",
        );
        let views = [
            (false, tr("Đo đường truyền", "Measure")),
            (true, tr("Tìm nơi cắm", "Find the port")),
        ];
        theme::views(ui, head, &mut self.tools_ui.finds, &views);
        let at = head.left_center() + vec2(x, 2.0);
        let room = head.width() - x - 270.0;
        theme::text(ui.painter(), at, room, about, theme::regular(13.0), pal().text2);
        if self.tools_ui.finds {
            return self.find_place(ui, rest);
        }
        let share = if rest.width() < 1000.0 { 0.6 } else { 0.633 };
        let (left, right) =
            rest.split_left_right_at_x(rest.left() + (rest.width() - 16.0) * share);
        self.ping_card(ui, left);
        self.trace_card(ui, right.with_min_x(right.left() + 16.0));
    }

    fn ping_card(&mut self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let mut inner = card.shrink2(vec2(17.0, 0.0)).with_min_y(rect.top() + 18.0);
        let head = line(&mut inner, theme::CONTROL_H, 14.0);
        let runs = self.tools_ui.targets.iter().any(|t| t.running.is_some());
        let mut room = head;
        if !self.tools_ui.targets.is_empty() {
            let button = match runs {
                true => theme::button(Kind::Danger, tr("Dừng", "Stop")).icon(icons::STOP),
                false => theme::button(Kind::Primary, tr("Chạy", "Run")).icon(icons::PLAY),
            };
            room.max.x -= button.natural_width(ui) + 12.0;
            if theme::at_right(ui, head, |ui| ui.add(button).clicked()) {
                match runs {
                    true => self.tools_ui.targets.iter_mut().for_each(|t| t.running = None),
                    false => self.start_pings(),
                }
            }
        }
        let about = tr("Mỗi giây một lần, 60 giây gần nhất", "Once a second, the last 60 seconds");
        card_title(ui, room, tr("Ping liên tục", "Continuous ping"), about);

        let field = line(&mut inner, theme::CONTROL_H, 22.0);
        let hint = tr("Nhập IP hoặc tên máy cần đo", "IP address or name to measure");
        let button = theme::button(Kind::Secondary, tr("Thêm", "Add")).icon(icons::ADD);
        let text = &mut self.tools_ui.ping_text;
        if input_line(ui, field, theme::input(text, hint, 0.0), button) {
            let text = self.tools_ui.ping_text.clone();
            self.add_ping(&text);
        }
        if self.tools_ui.targets.is_empty() {
            let text = tr(
                "Thêm một địa chỉ ở trên, hoặc chọn Ping ở một thiết bị. Có thể đo nhiều đích \
                 cùng lúc để so sánh.",
                "Add an address above, or choose Ping at a device. Several targets can be \
                 measured side by side.",
            );
            let icon = (icons::PULSE, (p.accent_soft, p.accent));
            let title = tr("Chưa đo đích nào", "Nothing is measured");
            empty(ui, card.with_min_y(inner.top() - 22.0), Some(icon), (title, text), None);
            return;
        }
        let height = (rect.height() * 0.3).clamp(120.0, 220.0);
        let plot = line(&mut inner, height, 44.0);
        self.chart(ui, Rect::from_min_max(plot.min + vec2(40.0, 0.0), plot.max - vec2(46.0, 0.0)));

        let body = card.with_min_y(inner.top());
        let loses = |all: bool| -> Vec<&str> {
            let lost = |t: &&Target| {
                let missed = t.samples.iter().filter(|(_, ms)| ms.is_none()).count();
                missed > 0 && (missed == t.samples.len()) == all
            };
            self.tools_ui.targets.iter().filter(lost).map(Target::title).collect()
        };
        let (silent, lossy) = (loses(true).join(", "), loses(false).join(", "));
        let mut notes = vec![];
        if !lossy.is_empty() {
            notes.push(trf!(
                "{} mất gói. Chỗ đường bị đứt trên biểu đồ là lúc không có trả lời.",
                "{} loses packets. A gap in the line is a time without an answer.",
                lossy
            ));
        }
        if !silent.is_empty() {
            notes.push(trf!("{} không trả lời ping.", "{} does not answer ping.", silent));
        }
        let body = match notes.is_empty() {
            true => body.with_max_y(body.bottom() - theme::TABLE_FOOT),
            false => foot(ui, body, &notes.join(" "), Tone::Warning),
        };
        self.ping_table(ui, body);
    }

    fn chart(&self, ui: &Ui, plot: Rect) {
        let p = pal();
        let painter = ui.painter();
        let targets = &self.tools_ui.targets;
        let all = targets.iter().flat_map(|t| &t.samples);
        let max = all.clone().filter_map(|(_, ms)| *ms).fold(0.0, f32::max);
        let step = step_for(max);
        for i in 0..=4 {
            let y = plot.bottom() - plot.height() * i as f32 / 4.0;
            let color = if i == 0 { p.border_strong } else { p.border_soft };
            painter.hline(plot.x_range(), y, Stroke::new(1.0_f32, color));
            let label = format!("{:.0}", step * i as f32);
            right_text(ui, pos2(plot.left() - 10.0, y), &label, theme::mono(11.0), p.text3);
        }
        let at = plot.left_top() + vec2(4.0, 12.0);
        theme::text(painter, at, 30.0, "ms", theme::mono(11.0), p.text3);
        let times = [
            (0.0, tr("60 giây trước", "60 s ago")),
            (0.5, tr("30 giây trước", "30 s ago")),
            (1.0, tr("bây giờ", "now")),
        ];
        for (share, text) in times {
            let width = theme::width_of(ui, text, theme::mono(11.0));
            let x = plot.left() + plot.width() * share - width * share;
            let at = pos2(x, plot.bottom() + 16.0);
            theme::text(painter, at, width + 1.0, text, theme::mono(11.0), p.text3);
        }
        let Some(newest) = all.map(|(at, _)| *at).max() else { return };
        for target in targets {
            let color = theme::line_color(target.color);
            let mut part: Vec<Pos2> = vec![];
            let mut last: Option<Instant> = None;
            let draw = |part: &mut Vec<Pos2>| match std::mem::take(part) {
                one if one.len() == 1 => drop(painter.circle_filled(one[0], 1.5, color)),
                more => drop(painter.add(Shape::line(more, Stroke::new(2.0_f32, color)))),
            };
            for (at, ms) in &target.samples {
                let age = newest.duration_since(*at).as_secs_f32() / SPAN.as_secs_f32();
                // The ping stood still for a while.
                let paused = last.is_some_and(|l| at.duration_since(l).as_secs_f32() > 2.5);
                last = Some(*at);
                if paused || ms.is_none() {
                    draw(&mut part);
                }
                if let Some(ms) = ms.filter(|_| age <= 1.0) {
                    let y = plot.bottom() - plot.height() * (ms / (step * 4.0)).min(1.0);
                    part.push(pos2(plot.right() - plot.width() * age, y));
                }
            }
            draw(&mut part);
        }
    }

    fn ping_table(&mut self, ui: &mut Ui, rect: Rect) {
        const ROW_H: f32 = 48.0;
        let p = pal();
        let narrow = rect.width() < 620.0;
        let head = Rect::from_min_size(rect.min, vec2(rect.width(), theme::HEAD_H));
        ui.painter().rect_filled(head, CornerRadius::ZERO, p.subtle);
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, p.border));
        let titles = match narrow {
            true => [
                tr("Thấp", "Min"), tr("TB", "Avg"), tr("Cao", "Max"),
                tr("Dao động", "Jitter"), tr("Mất", "Loss"),
            ],
            false => [
                tr("Thấp nhất", "Min"), tr("Trung bình", "Average"), tr("Cao nhất", "Max"),
                tr("Dao động", "Jitter"), tr("Mất gói", "Loss"),
            ],
        };
        // From the right edge of the table to that of the column.
        let edges = match narrow {
            true => [250.0, 186.0, 122.0, 54.0, 0.0],
            false => [328.0, 238.0, 158.0, 74.0, 0.0],
        };
        let right = |rect: Rect, i: usize| rect.right_center() - vec2(17.0 + edges[i], 0.0);
        let at = head.left_center() + vec2(17.0, 0.0);
        let title = tr("Đích", "Target").to_uppercase();
        theme::text(ui.painter(), at, 100.0, &title, theme::semi(11.0), p.text3);
        for (i, title) in titles.iter().enumerate() {
            right_text(ui, right(head, i), &title.to_uppercase(), theme::semi(11.0), p.text3);
        }
        let mut removed = None;
        theme::at(ui, rect.with_min_y(head.bottom() + 1.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let area = egui::ScrollArea::vertical().id_salt("pings").auto_shrink([false, false]);
            area.show(ui, |ui| {
                for target in &self.tools_ui.targets {
                    let size = vec2(ui.available_width(), ROW_H);
                    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                    let line = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, line);
                    let left = rect.left_center() + vec2(17.0, 0.0);
                    let dash = Rect::from_center_size(left + vec2(6.0, 0.0), vec2(12.0, 4.0));
                    let color = theme::line_color(target.color);
                    ui.painter().rect_filled(dash, CornerRadius::same(2), color);
                    let end = right(rect, 0).x - if narrow { 58.0 } else { 74.0 };
                    let mut at = left + vec2(22.0, 0.0);
                    let below = match target.ip {
                        Some(ip) if ip.to_string() != target.title() => ip.to_string(),
                        Some(_) => String::new(),
                        None => tr("Đang tìm địa chỉ", "Looking it up").into(),
                    };
                    if narrow && !below.is_empty() {
                        at.y -= 9.0;
                    }
                    let (room, font) = (end - at.x, theme::semi(13.5));
                    let painted =
                        theme::text(ui.painter(), at, room, target.title(), font, p.text);
                    let at = match narrow {
                        true => at + vec2(0.0, 18.0),
                        false => pos2(painted.right() + 12.0, at.y),
                    };
                    let font = theme::mono(12.0);
                    theme::text(ui.painter(), at, end - at.x, &below, font, p.text2);

                    let stats = Stats::of(target.samples.iter().map(|(_, ms)| *ms));
                    let values = [stats.min, stats.average, stats.max, stats.jitter];
                    for (i, value) in values.into_iter().enumerate() {
                        let text = value.map_or("–".into(), |v| format!("{} ms", decimal(v)));
                        right_text(ui, right(rect, i), &text, theme::mono(12.5), p.text);
                    }
                    let color = if stats.loss > 0.0 { Tone::Bad.colors().1 } else { p.text };
                    let loss = match target.samples.is_empty() {
                        true => "–".into(),
                        false => percent(stats.loss),
                    };
                    right_text(ui, right(rect, 4), &loss, theme::mono(12.5), color);

                    // The cross appears where the mouse is, over the end of the name.
                    if response.contains_pointer() {
                        let at = pos2(end - 14.0, rect.center().y);
                        let square = Rect::from_center_size(at, vec2(26.0, 26.0));
                        let r = ui.interact(square, response.id.with("remove"), Sense::click());
                        let fill = if r.hovered() { p.hover } else { p.surface };
                        ui.painter().rect_filled(square, CornerRadius::same(6), fill);
                        theme::icon(ui.painter(), icons::CLOSE, at, 14.0, p.text2);
                        if r.on_hover_text(tr("Bỏ đích này", "Remove")).clicked() {
                            removed = Some(target.id);
                        }
                    }
                }
            });
        });
        if let Some(id) = removed {
            self.tools_ui.targets.retain(|t| t.id != id);
        }
    }

    fn trace_card(&mut self, ui: &mut Ui, rect: Rect) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let mut inner = card.shrink2(vec2(17.0, 0.0)).with_min_y(rect.top() + 18.0);
        let head = line(&mut inner, theme::CONTROL_H, 14.0);
        card_title(ui, head, "Traceroute", tr("Đường đi qua từng chặng", "Every hop on the way"));
        let field = line(&mut inner, theme::CONTROL_H, 18.0);
        let runs = self.tools_ui.trace.as_ref().is_some_and(|t| t.end.is_none());
        let button = match runs {
            true => theme::button(Kind::Danger, tr("Dừng", "Stop")).icon(icons::STOP),
            false => theme::button(Kind::Primary, tr("Chạy", "Run")).icon(icons::PLAY),
        };
        let text = &mut self.tools_ui.trace_text;
        if input_line(ui, field, theme::code_input(text, "8.8.8.8", 0.0), button) {
            match &mut self.tools_ui.trace {
                Some(trace) if runs => {
                    trace.stop.stop();
                    trace.end = Some(Reached::Stopped);
                }
                _ => {
                    let text = self.tools_ui.trace_text.clone();
                    self.start_trace(&text);
                }
            }
        }
        let body = card.with_min_y(inner.top());
        let Some(trace) = &self.tools_ui.trace else {
            let text = tr(
                "Nhập một địa chỉ rồi bấm Chạy để xem đường đi và chỗ bị chậm.",
                "Type an address and press Run to see the way and where it is slow.",
            );
            let icon = (icons::PULSE, (p.accent_soft, p.accent));
            let title = tr("Chưa dò đường đi", "No way was looked for");
            empty(ui, body.with_min_y(body.top() - 18.0), Some(icon), (title, text), None);
            return;
        };
        let count = trace.hops.len();
        let (note, tone) = match trace.end {
            None => (trf!("Đang dò chặng {}", "Asking hop {}", count + 1), Tone::Neutral),
            Some(Reached::Target) => {
                let text = trf!("Tới đích sau {} chặng.", "Reached after {} hops.", count);
                (text, Tone::Neutral)
            }
            Some(Reached::Refused) => {
                let from = trace.hops.last().and_then(|h| h.ip);
                let from = from.map(|ip| ip.to_string()).unwrap_or_default();
                let text = trf!("{} báo không tới được đích.", "{} knows no way there.", from);
                (text, Tone::Warning)
            }
            Some(Reached::No) => (
                trf!(
                    "Không tới đích sau {} chặng. Đích có thể chặn ping.",
                    "Not reached after {} hops. The target may block ping.",
                    MAX_HOPS
                ),
                Tone::Warning,
            ),
            Some(Reached::Stopped) => (tr("Đã dừng.", "Stopped.").into(), Tone::Neutral),
        };
        let body = foot(ui, body, &note, tone);
        hop_table(ui, body, &trace.hops, runs);
    }
}

/// The title of a card, and what it does as far as there is room.
pub(in crate::screens) fn card_title(ui: &Ui, rect: Rect, title: &str, about: &str) {
    let p = pal();
    let at = rect.left_center();
    let painted = theme::text(ui.painter(), at, rect.width(), title, theme::semi(16.0), p.text);
    let at = pos2(painted.right() + 12.0, at.y);
    let room = rect.right() - at.x;
    if room > 80.0 {
        theme::text(ui.painter(), at, room, about, theme::regular(13.0), p.text2);
    }
}

/// A field with a button behind it. True when the button or Enter is pressed.
pub(in crate::screens) fn input_line(
    ui: &mut Ui,
    rect: Rect,
    field: egui::TextEdit,
    button: theme::Button,
) -> bool {
    let width = rect.width() - button.natural_width(ui) - 8.0;
    let field = field.desired_width(width - 20.0);
    let clicked = theme::at_right(ui, rect, |ui| ui.add(button).clicked());
    let place = Rect::from_min_size(rect.min, vec2(width, rect.height()));
    let r = theme::at(ui, place, |ui| ui.add(field));
    clicked || r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

fn hop_table(ui: &mut Ui, rect: Rect, hops: &[Hop], runs: bool) {
    const ROW_H: f32 = 52.0;
    let p = pal();
    let narrow = rect.width() < 380.0;
    let (left, step) = if narrow { (46.0, 42.0) } else { (56.0, 45.0) };
    let head = Rect::from_min_size(rect.min, vec2(rect.width(), theme::HEAD_H));
    ui.painter().rect_filled(head, CornerRadius::ZERO, p.subtle);
    ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, p.border));
    let font = theme::semi(11.0);
    let at = head.left_center() + vec2(17.0, 0.0);
    let title = tr("CHẶNG", "HOP");
    theme::text(ui.painter(), at, left - 2.0, title, font.clone(), p.text3);
    let title = tr("ĐỊA CHỈ", "ADDRESS");
    theme::text(ui.painter(), at + vec2(left, 0.0), 90.0, title, font.clone(), p.text3);
    let title = tr("3 LẦN ĐO (MS)", "3 TIMES (MS)");
    right_text(ui, head.right_center() - vec2(17.0, 0.0), title, font, p.text3);
    theme::at(ui, rect.with_min_y(head.bottom() + 1.0), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let area = egui::ScrollArea::vertical().id_salt("hops").auto_shrink([false, false]);
        area.stick_to_bottom(runs).show(ui, |ui| {
            for hop in hops {
                let size = vec2(ui.available_width(), ROW_H);
                let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
                let line = Stroke::new(1.0_f32, p.border_soft);
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, line);
                let at = rect.left_center() + vec2(17.0, 0.0);
                let number = hop.number.to_string();
                theme::text(ui.painter(), at, left, &number, theme::regular(13.0), p.text2);
                let end = rect.right_center() - vec2(17.0, 0.0);
                let silent = hop.times.iter().all(Option::is_none);
                let step = if silent { 22.0 } else { step };
                for (i, time) in hop.times.iter().rev().enumerate() {
                    let text = time.map_or("*".into(), decimal);
                    let color = if time.is_some() { p.text } else { p.text2 };
                    let at = end - vec2(i as f32 * step, 0.0);
                    right_text(ui, at, &text, theme::mono(12.5), color);
                }
                let at = at + vec2(left, 0.0);
                let room = end.x - at.x - 2.0 * step - if silent { 14.0 } else { 40.0 };
                let no_name = tr("Không có tên", "No name");
                let (first, second) = match hop.ip {
                    Some(ip) => (ip.to_string(), hop.name.as_deref().unwrap_or(no_name)),
                    None => (
                        tr("Không trả lời", "No answer").to_string(),
                        tr("Chặng này không phản hồi ICMP", "This hop does not answer ICMP"),
                    ),
                };
                let (font, color) = match hop.ip {
                    Some(_) => (theme::mono(12.5), p.text),
                    None => (theme::regular(13.0), p.text2),
                };
                theme::text(ui.painter(), at - vec2(0.0, 9.0), room, &first, font, color);
                let font = theme::regular(12.5);
                let painted =
                    theme::text(ui.painter(), at + vec2(0.0, 9.0), room, second, font, p.text2);
                if painted.width() > room - 14.0 {
                    response.on_hover_text(second);
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chart_has_round_numbers() {
        assert_eq!(step_for(0.3), 1.0);
        assert_eq!(step_for(32.2), 10.0);
        assert_eq!(step_for(40.0), 10.0);
        assert_eq!(step_for(999.0), 250.0);
        assert_eq!((percent(0.0), percent(1.0)), ("0%".into(), "100%".into()));
    }

    #[test]
    fn a_minute_is_kept() {
        let mut target = Target {
            id: 1,
            color: 0,
            text: "a".into(),
            ip: None,
            name: None,
            samples: VecDeque::new(),
            running: None,
        };
        let start = Instant::now();
        (0..100).for_each(|n| target.add(start + Duration::from_secs(n), Some(1.0)));
        assert_eq!(target.samples.len(), 60);
        // After a break only the new ones count.
        target.add(start + Duration::from_secs(500), None);
        assert_eq!(target.samples.len(), 1);
    }
}
