//! The Monitoring screen: what the background service sees, also while the window was closed.

pub mod asks;
mod history;
mod setup;

pub use setup::Draft;

use super::about::kind_icon;
use super::{banner_box, empty, line, split, title_line};
use crate::app::{App, Dialog, Then};
use crate::i18n::{how_long, moment, now, share, tr};
use crate::icons::{self, Icon};
use crate::service::control::Status;
use crate::service::glance::{self, pauses, state_text};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::watching::{History, Watching, DAY, SLOT};
use crate::worker::Asked;
use crate::{trf, words};
use bsip_core::monitor::incident::{Incident, Kind as Lasting, Outage, What};
use bsip_core::monitor::picture::{worst, Slot};
use bsip_core::monitor::schedule::How;
use bsip_core::monitor::{Goal, Watch};
use bsip_core::store::State;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Margin, Painter, Rect, Sense, Stroke, Ui,
};
use std::time::Duration;

/// The parts of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Overview,
    /// One target over some days.
    History(Goal),
    Setup,
}

pub struct MonitorUi {
    pub view: View,
    /// How many days the history shows.
    pub days: u32,
    pub history: Option<History>,
    /// What was asked for last, and when.
    asked: Option<(Goal, u32, i64)>,
    /// The settings as they are being edited.
    pub draft: Option<Draft>,
    /// The draft is on its way to the database.
    saving: bool,
    /// About how many bytes the history has.
    pub size: Option<u64>,
}

impl Default for MonitorUi {
    fn default() -> Self {
        Self {
            view: View::Overview,
            days: 7,
            history: None,
            asked: None,
            draft: None,
            saving: false,
            size: None,
        }
    }
}

impl MonitorUi {
    /// New numbers have come, with the settings as they are saved.
    pub fn came(&mut self) {
        if std::mem::take(&mut self.saving) {
            self.draft = None;
        }
    }

    /// The draft, when it is not what is saved.
    pub fn changed(&self, saved: &Watching) -> Option<&Draft> {
        self.draft.as_ref().filter(|d| !self.saving && **d != Draft::of(saved))
    }
}

pub fn slot_color(slot: Slot) -> Color32 {
    let p = pal();
    match slot {
        Slot::NotMeasured => p.cell_free,
        Slot::Present => p.cell_approved,
        Slot::Slow => p.cell_unknown,
        Slot::Lost => p.cell_refused,
    }
}

fn slot_text(slot: Slot) -> &'static str {
    match slot {
        Slot::NotMeasured => tr("Không đo", "Not measured"),
        Slot::Present => tr("Có mặt", "Present"),
        Slot::Slow => tr("Chậm", "Slow"),
        Slot::Lost => tr("Mất", "Lost"),
    }
}

/// Bars next to each other. Where there is little room, each stands for more time.
fn bars(painter: &Painter, rect: Rect, slots: &[Slot]) {
    let mut each = 1;
    while each < slots.len() && rect.width() / (slots.len().div_ceil(each) as f32) < 4.0 {
        each += 1;
    }
    let count = slots.len().div_ceil(each).max(1) as f32;
    let step = rect.width() / count;
    let gap = (step * 0.25).clamp(1.0, 2.0);
    for (i, part) in slots.chunks(each).enumerate() {
        let slot = part.iter().max().copied().unwrap_or_default();
        let min = rect.min + vec2(i as f32 * step, 0.0);
        let bar = Rect::from_min_size(min, vec2(step - gap, rect.height()));
        let round = CornerRadius::same((bar.width() * 0.3).min(2.0) as u8);
        painter.rect_filled(bar, round, slot_color(slot));
    }
}

/// The last 24 hours of a target. The mouse shows what a bar means.
pub fn strip(ui: &Ui, id: egui::Id, rect: Rect, from: i64, slots: &[Slot]) {
    if slots.is_empty() {
        return bars(ui.painter(), rect, &[Slot::NotMeasured; crate::watching::SLOTS]);
    }
    bars(ui.painter(), rect, slots);
    let response = ui.interact(rect, id, Sense::hover());
    if let Some(at) = response.hover_pos() {
        let i = ((at.x - rect.left()) / rect.width() * slots.len() as f32) as usize;
        let i = i.min(slots.len() - 1);
        let start = from + i as i64 * SLOT;
        let time = crate::i18n::from_to(start, start + SLOT, now());
        response.on_hover_text_at_pointer(format!("{time}: {}", slot_text(slots[i])));
    }
}

/// Coloured squares with their meaning, from the right to the left.
fn legend(ui: &Ui, right: egui::Pos2, items: &[(Color32, &str)]) {
    let mut x = right.x;
    for (color, text) in items.iter().rev() {
        let width = theme::width_of(ui, text, theme::regular(12.5));
        x -= width;
        let at = pos2(x, right.y);
        theme::text(ui.painter(), at, width + 1.0, text, theme::regular(12.5), pal().text2);
        x -= 16.0;
        let square = Rect::from_center_size(pos2(x + 5.0, right.y), vec2(10.0, 10.0));
        ui.painter().rect_filled(square, CornerRadius::same(3), *color);
        x -= 14.0;
    }
}

fn slot_legend(ui: &Ui, right: egui::Pos2, slots: &[Slot]) {
    let items: Vec<_> = slots.iter().map(|s| (slot_color(*s), slot_text(*s))).collect();
    legend(ui, right, &items);
}

pub fn incident_look(i: &Incident) -> (Icon, Tone) {
    match i.what {
        What::Device | What::Many => (icons::UNPLUG, Tone::Bad),
        What::Gateway => (icons::ROUTER, Tone::Bad),
        What::Internet => (icons::GLOBE, Tone::Bad),
        What::Slow => (icons::CLOCK, Tone::Warning),
    }
}

fn how_text(how: How) -> &'static str {
    match how {
        How::Find => tr("tìm thiết bị", "looks for devices"),
        How::Full => tr("quét đầy đủ", "full scan"),
        How::Gentle => tr("quét nhẹ nhàng", "gentle scan"),
    }
}

/// `20 giây trước`, `3 phút trước`.
pub(in crate::screens) fn ago(seconds: i64) -> String {
    match seconds.max(0) {
        s @ ..60 => trf!("{} giây trước", "{} s ago", s),
        s => trf!("{} trước", "{} ago", how_long(s)),
    }
}

/// `12 phút`, `3 giờ`, `2 ngày`: only the largest unit, for a narrow column.
fn roughly(seconds: i64) -> String {
    match seconds.max(0) / 60 {
        minutes @ ..60 => trf!("{} phút", "{} min", minutes),
        minutes @ 60..1_440 => trf!("{} giờ", "{} h", minutes / 60),
        minutes => trf!("{} ngày", "{} d", minutes / 1_440),
    }
}

/// The part of the outages of one target that is in the last 24 hours: how many, how long
/// together, and the last of them.
fn lately(w: &Watching, watch: i64, now: i64) -> (usize, i64, Option<&Outage>) {
    let from = now - DAY;
    let of = |o: &&Outage| {
        o.watch == watch && o.kind == Lasting::Lost && o.end.is_none_or(|end| end > from)
    };
    let all: Vec<&Outage> = w.outages.iter().filter(of).collect();
    let long = all.iter().map(|o| o.end.unwrap_or(now) - o.start.max(from)).sum();
    (all.len(), long, all.into_iter().max_by_key(|o| o.start))
}

struct Tile {
    icon: Icon,
    title: String,
    badge: (String, Tone),
    value: String,
    note: String,
    slots: Vec<Slot>,
    goal: Option<Goal>,
}

/// How a target is doing, for its badge. `runs` is false while nothing is measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Now {
    Lost(i64),
    Slow,
    Here,
    /// Out of its hours.
    Off,
    NotMeasured,
}

fn how_is(w: &Watching, watch: &Watch, runs: bool, now: i64) -> Now {
    let fresh = 3 * i64::from(w.monitor.every) + 120;
    let last = w.latest.get(&watch.id).map(|l| l.time);
    if !runs {
        Now::NotMeasured
    } else if let Some(o) = w.lasting(watch.id, Lasting::Lost) {
        Now::Lost(o.start)
    } else if !watch.hours.contains(crate::i18n::local_seconds(now)) {
        Now::Off
    } else if last.is_none_or(|time| now - time > fresh) {
        Now::NotMeasured
    } else if w.lasting(watch.id, Lasting::Slow).is_some() {
        Now::Slow
    } else {
        Now::Here
    }
}

impl App {
    /// Is monitoring of the open site turned on?
    pub fn is_watched(&self) -> bool {
        self.service.on.contains(&self.settings.site)
    }

    /// What the service does about the open site.
    pub fn watch_state(&self) -> State {
        let state = glance::state(&self.service.service, now());
        match state {
            _ if self.service.status == Status::NotInstalled => State::Stopped,
            // It watches another site, where the computer is.
            State::Running if self.service.service.site != self.settings.site => State::Elsewhere,
            _ => state,
        }
    }

    /// Incidents that nobody has looked at.
    pub fn open_incidents(&self) -> impl Iterator<Item = &Incident> {
        self.watching.incidents.iter().filter(|i| i.handled().is_none())
    }

    pub fn goal_name(&self, goal: Goal) -> String {
        match goal {
            Goal::Internet => "Internet".into(),
            Goal::Gateway => "Gateway".into(),
            Goal::Device(id) => match self.data.devices.iter().find(|d| d.id == id) {
                Some(d) => d.name().map_or_else(|| d.ip.to_string(), str::to_string),
                None => tr("Thiết bị đã xoá", "A deleted device").into(),
            },
        }
    }

    pub fn told(&self, i: &Incident) -> words::Told {
        let usual = i.outages.first().and_then(|o| self.watching.slow.get(&o.id)).copied();
        words::incident(i, &|goal| self.goal_name(goal), usual, now())
    }

    pub fn monitor_screen(&mut self, ui: &mut Ui) {
        // Times such as "20 seconds ago" move on.
        ui.ctx().request_repaint_after(Duration::from_secs(1));
        if !self.is_watched() {
            return self.monitor_off(ui);
        }
        match self.monitor_ui.view {
            View::Overview => self.monitor_overview(ui),
            View::History(goal) => self.monitor_history(ui, goal),
            View::Setup => self.monitor_setup(ui),
        }
    }

    fn monitor_off(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let known = self.service.status != Status::NotInstalled && !self.service.on.is_empty();
        let about = match known {
            true => tr("Chưa bật cho địa điểm này", "Not turned on for this site"),
            false => tr("Chưa bật", "Turned off"),
        };
        title_line(ui, head, tr("Giám sát", "Monitoring"), about, |_| {});
        // As high as its texts were in the last frame.
        let id = egui::Id::new("monitor-off");
        let height = ui.data(|d| d.get_temp(id)).unwrap_or(410.0_f32);
        let size = vec2(rest.width().min(626.0), height.min(rest.height()));
        let card = Rect::from_center_size(rest.center(), size);
        theme::card_at(ui.painter(), card);
        let mut turn_on = false;
        theme::at(ui, card.shrink(30.0), |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let width = ui.available_width();
            let (top, _) = ui.allocate_exact_size(vec2(width, 72.0), Sense::hover());
            let tile = Rect::from_min_size(top.min, vec2(44.0, 44.0));
            let violet = (p.accent_soft, p.accent);
            theme::icon_tile(ui.painter(), tile, icons::GAUGE, violet);
            theme::at(ui, top.with_min_x(tile.right() + 16.0), |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                let title =
                    tr("Theo dõi mạng cả khi đóng phần mềm", "Watch the network at all times");
                theme::label(ui, title, theme::semi(16.5), p.text);
                let text = tr(
                    "Một dịch vụ nền của Windows quét theo lịch, để ý thiết bị quan trọng và báo \
                     cho bạn khi có chuyện.",
                    "A service of Windows scans by schedule, keeps an eye on important devices \
                     and tells you when something happens, also while this window is closed.",
                );
                theme::label(ui, text, theme::regular(13.0), p.text2);
            });
            ui.add_space(14.0);
            let points = [
                (
                    icons::CALENDAR,
                    tr("Quét theo lịch", "Scans by schedule"),
                    tr(
                        "Thiết bị lạ được phát hiện cả khi bạn không ngồi ở máy.",
                        "New devices are found while you are away.",
                    ),
                ),
                (
                    icons::UNPLUG,
                    tr(
                        "Biết thiết bị nào mất kết nối, lúc nào, bao lâu",
                        "Knows what was gone, when and for how long",
                    ),
                    tr(
                        "Gateway, internet, máy chủ, điểm Wi-Fi và các thiết bị bạn chọn.",
                        "The gateway, the internet, servers, access points and what you choose.",
                    ),
                ),
                (
                    icons::BELL,
                    tr("Báo bằng thông báo của Windows", "Tells you with notices of Windows"),
                    tr(
                        "Chỉ những loại bạn chọn, có giờ yên lặng.",
                        "Only what you choose, and never in your quiet hours.",
                    ),
                ),
            ];
            for (icon, title, text) in points {
                asks::point(ui, icon, title, text);
                ui.add_space(14.0);
            }
            let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
            frame.inner_margin(Margin::symmetric(14, 11)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (at, _) = ui.allocate_exact_size(vec2(24.0, 18.0), Sense::hover());
                    let (at, green) = (at.left_center() + vec2(8.0, 0.0), Tone::Good.colors().1);
                    theme::icon(ui.painter(), icons::SHIELD, at, 16.0, green);
                    let text = tr(
                        "Vẫn chỉ đọc thông tin: không đăng nhập, không thay đổi thiết bị nào. \
                         Không bật thì bạn vẫn quét tay như trước.",
                        "It only reads as well: no logins, and no device is changed. Without it \
                         you scan by hand as before.",
                    );
                    ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), p.text2));
                });
            });
            ui.add_space(20.0);
            let size = vec2(width, theme::CONTROL_H);
            let (foot, _) = ui.allocate_exact_size(size, Sense::hover());
            theme::at_right(ui, foot, |ui| {
                let label = tr("Bật giám sát", "Turn on");
                let button = theme::button(Kind::Primary, label).icon(icons::GAUGE);
                turn_on = ui.add_enabled(!self.switching, button).clicked();
            });
            let text = match self.switching {
                true => tr("Đang chờ Windows", "Waiting for Windows"),
                false if known => tr("Dịch vụ nền đã có sẵn", "The service is already there"),
                false => tr(
                    "Windows hỏi quyền quản trị một lần khi bật",
                    "Windows asks once for administrator rights",
                ),
            };
            let at = foot.left_center();
            theme::text(ui.painter(), at, width - 150.0, text, theme::regular(12.5), p.text2);
            ui.data_mut(|d| d.insert_temp(id, foot.bottom() - card.top() + 30.0));
        });
        if turn_on {
            self.dialog = Some(Dialog::TurnOn { site: self.settings.site, allowed: false });
        }
    }

    /// Says why nothing is measured, or that something else needs the user.
    fn monitor_banner(&mut self, ui: &mut Ui, rest: &mut Rect, state: State) {
        let service = &self.service.service;
        let name = self.site().map(|s| s.name.clone()).unwrap_or_default();
        let (warning, bad) = (Tone::Warning.colors(), Tone::Bad.colors());
        let violet = (pal().accent_soft, pal().accent_dark);
        if self.switching {
            let texts = (
                tr("Đang chờ Windows", "Waiting for Windows"),
                tr("Hãy trả lời câu hỏi của Windows nếu có.", "Answer its question, if any."),
            );
            banner_box(ui, rest, (icons::CLOCK, violet), texts, None);
            return;
        }
        let gone = tr(
            "Dữ liệu cũ vẫn xem được, nhưng không có gì được đo từ lúc đó.",
            "What was measured is still here, but nothing is measured since then.",
        );
        match state {
            State::Running => {
                if service.version != env!("CARGO_PKG_VERSION") {
                    let texts = (
                        tr("Dịch vụ nền là bản cũ hơn", "The service is older than this app"),
                        tr(
                            "Cập nhật để hai bên hiểu nhau. Windows hỏi quyền quản trị.",
                            "Update it, so that both understand each other. Windows asks for \
                             administrator rights.",
                        ),
                    );
                    let label = tr("Cập nhật dịch vụ", "Update the service");
                    let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
                    if banner_box(ui, rest, (icons::ERROR, bad), texts, Some(button)) {
                        self.switching = true;
                        self.worker.ask_windows(Asked::Update);
                    }
                } else if let Some(done) = self.service_scans() {
                    let title =
                        trf!("Dịch vụ đang quét, {}%", "The service is scanning, {}%", done);
                    let text = tr(
                        "Nút Quét tạm chờ để hai lượt quét không chạy cùng lúc.",
                        "The Scan button waits, so that two scans do not run at once.",
                    );
                    banner_box(ui, rest, (icons::SCAN, violet), (&title, text), None);
                }
            }
            State::Paused => {
                let until = service.paused_until;
                let title = match until == bsip_core::store::FOREVER {
                    true => tr("Đang tạm dừng", "Paused").to_string(),
                    false => {
                        trf!("Đang tạm dừng đến {}", "Paused until {}", moment(until, now()))
                    }
                };
                let text = tr(
                    "Không quét, không theo dõi, không báo.",
                    "No scans, no watching, no notices.",
                );
                let button =
                    theme::button(Kind::Primary, tr("Chạy lại", "Resume")).icon(icons::PLAY);
                if banner_box(ui, rest, (icons::PAUSE, violet), (&title, text), Some(button)) {
                    self.worker.pause(0);
                }
            }
            State::Elsewhere => {
                let title = tr(
                    "Đã tự tạm dừng: máy đang ở nơi khác",
                    "Paused by itself: this computer is at another place",
                );
                let text = trf!(
                    "Gateway ở đây có MAC khác với {}. Giám sát chạy lại khi máy về đúng địa \
                     điểm.",
                    "The gateway here is not the one of {}. It goes on when the computer is back.",
                    name
                );
                banner_box(ui, rest, (icons::PLACE, warning), (title, &text), None);
            }
            State::NoNetwork => {
                let texts = (
                    tr("Máy này không có mạng", "This computer has no network"),
                    tr(
                        "Giám sát chạy lại khi có mạng. Khoảng này không bị tính là mất kết nối.",
                        "It goes on when the network is back. This time is not counted as an \
                         outage.",
                    ),
                );
                banner_box(ui, rest, (icons::UNPLUG, warning), texts, None);
            }
            State::Unclear | State::Idle => {
                // It takes a few seconds to find out where the computer is.
                if now() - service.started > 30 {
                    let texts = (
                        tr("Chưa rõ máy đang ở đâu", "The place is not certain"),
                        tr(
                            "Gateway không trả lời, nên dịch vụ chưa đo gì để tránh nhầm mạng.",
                            "The gateway is silent. Nothing is measured, as this may be another \
                             network.",
                        ),
                    );
                    banner_box(ui, rest, (icons::WARNING, warning), texts, None);
                }
            }
            State::Stopped => {
                let missing = self.service.status == Status::NotInstalled;
                let title = match self.service.status {
                    Status::NotInstalled => {
                        tr("Dịch vụ nền không còn trên máy", "The service is gone")
                    }
                    // For example after "Exit" in the menu of the icon.
                    Status::Stopped => tr("Dịch vụ nền đang dừng", "The service is stopped"),
                    Status::Running => {
                        tr("Dịch vụ nền không trả lời", "The service does not answer")
                    }
                };
                let text = match service.alive {
                    0 => gone.to_string(),
                    alive => trf!("Lần cuối lúc {}. {}", "Last seen {}. {}",
                        moment(alive, now()), gone),
                };
                let label = match missing {
                    true => tr("Cài lại", "Install again"),
                    false => tr("Khởi động lại", "Restart"),
                };
                let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
                if banner_box(ui, rest, (icons::ERROR, bad), (title, &text), Some(button)) {
                    if missing {
                        let site = self.settings.site;
                        self.dialog = Some(Dialog::TurnOn { site, allowed: false });
                    } else {
                        self.switching = true;
                        self.worker.ask_windows(Asked::Restart);
                    }
                }
            }
        }
    }

    fn monitor_overview(&mut self, ui: &mut Ui) {
        let state = self.watch_state();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let about = tr(
            "Chạy cả khi đóng phần mềm, chừng nào máy này còn ở đúng địa điểm",
            "Runs while this window is closed, as long as the computer is at the site",
        );
        let mut then = None;
        title_line(ui, head, tr("Giám sát", "Monitoring"), about, |ui| {
            let button = theme::button(Kind::Soft, tr("Thiết lập", "Settings"));
            if ui.add(button.icon(icons::SETTINGS)).clicked() {
                then = Some(Then::Watch(View::Setup));
            }
            if !matches!(state, State::Paused | State::Stopped) {
                self.pause_menu(ui);
            }
        });
        self.monitor_banner(ui, &mut rest, state);
        let bar = line(&mut rest, 44.0, 14.0);
        self.monitor_status(ui, bar, state);

        let runs = state == State::Running;
        let tiles = line(&mut rest, 110.0, 14.0);
        let width = (tiles.width() - 32.0) / 3.0;
        for (i, tile) in self.monitor_tiles(runs).into_iter().enumerate() {
            let min = tiles.min + vec2(i as f32 * (width + 16.0), 0.0);
            let rect = Rect::from_min_size(min, vec2(width, tiles.height()));
            if paint_tile(ui, rect, &tile, self.watching.from) {
                then = tile.goal.map(|goal| Then::Watch(View::History(goal)));
            }
        }
        let (left, right) = split(rest);
        let goal = self.watched_table(ui, left, runs).or(self.incident_card(ui, right));
        if let Some(goal) = goal {
            then = Some(Then::Watch(View::History(goal)));
        }
        if let Some(then) = then {
            self.attempt(then);
        }
    }

    fn pause_menu(&mut self, ui: &mut Ui) {
        use egui::popup::{popup_below_widget, PopupCloseBehavior};
        let button = theme::button(Kind::Secondary, tr("Tạm dừng", "Pause")).icon(icons::PAUSE);
        let response = ui.add(button);
        let id = ui.make_persistent_id("pause");
        if response.clicked() {
            ui.memory_mut(|m| m.toggle_popup(id));
        }
        let mut until = None;
        popup_below_widget(ui, id, &response, PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_width(220.0);
            // The title line is laid out from the right; a menu is not.
            ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (label, time) in pauses(now()) {
                    if ui.add(theme::MenuItem::new(icons::CLOCK, label, "")).clicked() {
                        until = Some(time);
                    }
                }
            });
        });
        if let Some(until) = until {
            self.worker.pause(until);
        }
    }

    fn monitor_status(&self, ui: &mut Ui, rect: Rect, state: State) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let (service, now) = (&self.service.service, now());
        let tone = match state {
            State::Running => Tone::Good,
            State::Stopped => Tone::Bad,
            State::Paused => Tone::Neutral,
            _ => Tone::Warning,
        };
        let mut at = rect.left_center() + vec2(18.0, 0.0);
        at.x += theme::badge_at(ui.painter(), at, 200.0, state_text(state), tone) + 24.0;
        let last = Some(service.checked).filter(|time| *time > 0);
        let runs = service.started > 0 && state != State::Stopped;
        let next = service.next_scan.filter(|_| state == State::Running);
        let items = [
            (
                icons::POWER,
                tr("Dịch vụ nền", "Service"),
                runs.then(|| trf!("chạy từ {}", "since {}", moment(service.started, now))),
            ),
            (icons::CLOCK, tr("Kiểm tra cuối", "Last check"), last.map(|t| ago(now - t))),
            (
                icons::CALENDAR,
                tr("Quét kế tiếp", "Next scan"),
                next.map(|(time, how)| match service.total > 0 {
                    true => trf!("đang chạy, {}", "running, {}", how_text(how)),
                    false => format!("{}, {}", moment(time, now), how_text(how)),
                }),
            ),
        ];
        for (icon, name, value) in items {
            let Some(value) = value else { continue };
            let room = rect.right() - 14.0 - at.x;
            let name_w = theme::width_of(ui, name, theme::regular(13.0)) + 30.0;
            if room < name_w + 40.0 {
                break;
            }
            theme::icon(ui.painter(), icon, at + vec2(8.0, 0.0), 16.0, p.text2);
            let begin = at + vec2(24.0, 0.0);
            theme::text(ui.painter(), begin, name_w, name, theme::regular(13.0), p.text2);
            at.x += name_w;
            let font = theme::semi(13.0);
            let painted = theme::text(ui.painter(), at, room - name_w, &value, font, p.text);
            at.x = painted.right() + 24.0;
        }
    }

    fn monitor_tiles(&self, runs: bool) -> [Tile; 3] {
        let (w, now) = (&self.watching, now());
        let none = || (state_text_of(false).to_string(), Tone::Neutral);
        let one = |goal: Goal, icon: Icon, title: String| {
            let watch = w.watch(goal);
            let how = watch.map_or(Now::NotMeasured, |x| how_is(w, x, runs, now));
            let (count, long, last) = watch.map_or((0, 0, None), |x| lately(w, x.id, now));
            let measured = watch.and_then(|x| w.numbers.get(&x.id)?.present).is_some();
            let note = match (how, last) {
                (Now::Lost(since), _) => {
                    trf!("Không trả lời từ {}", "Not answering since {}", moment(since, now))
                }
                (_, Some(o)) if count == 1 => {
                    trf!("Mất {}, từ {}", "Lost for {}, from {}", how_long(long),
                        moment(o.start, now))
                }
                (_, Some(_)) => {
                    trf!("Mất {} lần, tổng {}", "Lost {} times, {} in all", count, how_long(long))
                }
                _ if measured => {
                    tr("Không mất lần nào trong 24 giờ", "Never lost in 24 hours").into()
                }
                _ => String::new(),
            };
            let ms = watch.and_then(|x| w.latest.get(&x.id)?.ms);
            let (badge, value) = match how {
                Now::Lost(since) => {
                    let long = how_long(now - since);
                    let badge = trf!("Mất {}", "Lost for {}", long);
                    ((badge, Tone::Bad), tr("Không có", "Nothing").to_string())
                }
                Now::NotMeasured | Now::Off => (none(), "–".into()),
                Now::Slow => ((tr("Chậm", "Slow").into(), Tone::Warning), ms_text(ms)),
                Now::Here => ((tr("Đang có", "Present").into(), Tone::Good), ms_text(ms)),
            };
            let slots = watch.and_then(|x| w.strips.get(&x.id)).cloned().unwrap_or_default();
            Tile { icon, title, badge, value, note, slots, goal: watch.map(|_| goal) }
        };
        let gateway = self.site().and_then(|s| s.gateway_ip);
        let gateway = gateway.map_or("Gateway".into(), |ip| format!("Gateway {ip}"));

        let watched: Vec<&Watch> =
            w.watches.iter().filter(|x| matches!(x.goal, Goal::Device(_))).collect();
        let lost: Vec<(Goal, i64)> = watched
            .iter()
            .filter_map(|x| match how_is(w, x, runs, now) {
                Now::Lost(since) => Some((x.goal, since)),
                _ => None,
            })
            .collect();
        let past: usize = watched.iter().map(|x| lately(w, x.id, now).0).sum();
        let strips: Vec<_> =
            watched.iter().filter_map(|x| w.strips.get(&x.id)).cloned().collect();
        let names: Vec<String> = lost.iter().map(|(goal, _)| self.goal_name(*goal)).collect();
        let devices = Tile {
            icon: icons::DEVICES,
            title: tr("Thiết bị theo dõi", "Watched devices").into(),
            badge: match lost.len() {
                _ if !runs || watched.is_empty() => none(),
                0 => (tr("Đủ cả", "All here").into(), Tone::Good),
                n => (trf!("{} mất kết nối", "{} lost", n), Tone::Bad),
            },
            value: match runs {
                true => {
                    let here = watched.len() - lost.len();
                    trf!("{} trên {}", "{} of {}", here, watched.len())
                }
                false => trf!("{} thiết bị", "{} devices", watched.len()),
            },
            note: match lost.as_slice() {
                _ if watched.is_empty() => {
                    tr("Chọn trong phần Thiết lập", "Choose them in the settings").into()
                }
                [(_, since)] => trf!(
                    "{} không trả lời từ {}",
                    "{} is silent since {}",
                    names[0],
                    moment(*since, now)
                ),
                [_, ..] => words::list(&names),
                [] if past > 0 => trf!("Mất {} lần trong 24 giờ", "Lost {} times in 24 hours",
                    past),
                [] if strips.is_empty() => String::new(),
                [] => tr("Không mất lần nào trong 24 giờ", "Never lost in 24 hours").into(),
            },
            slots: worst(&strips),
            goal: None,
        };
        let internet = one(Goal::Internet, icons::GLOBE, "Internet".into());
        [internet, one(Goal::Gateway, icons::ROUTER, gateway), devices]
    }

    /// Watched devices, those in trouble first. Returns the one that is clicked.
    fn watched_table(&self, ui: &mut Ui, rect: Rect, runs: bool) -> Option<Goal> {
        let (w, now, p) = (&self.watching, now(), pal());
        let mut rows: Vec<(&Watch, &bsip_core::device::Device, Now)> = w
            .watches
            .iter()
            .filter_map(|x| {
                let Goal::Device(id) = x.goal else { return None };
                let device = self.data.devices.iter().find(|d| d.id == id)?;
                Some((x, device, how_is(w, x, runs, now)))
            })
            .collect();
        let place = |how: &Now| match how {
            Now::Lost(_) => 0,
            Now::Slow => 1,
            _ => 2,
        };
        rows.sort_by_key(|(_, device, how)| (place(how), device.ip));

        let mut inner = theme::card_at(ui.painter(), rect);
        let head = line(&mut inner, 44.0, 0.0);
        let at = head.left_center() + vec2(17.0, 0.0);
        let title = tr("Đang theo dõi", "Watched now");
        let painted = theme::text(ui.painter(), at, 300.0, title, theme::semi(14.5), p.text);
        let at = pos2(painted.right() + 8.0, at.y);
        theme::text(ui.painter(), at, 60.0, &rows.len().to_string(), theme::mono(12.0), p.text3);
        let all = [Slot::Present, Slot::Lost, Slot::Slow, Slot::NotMeasured];
        slot_legend(ui, head.right_center() - vec2(17.0, 0.0), &all);
        if rows.is_empty() {
            let texts = (
                tr("Chưa theo dõi thiết bị nào", "No device is watched yet"),
                tr(
                    "Chọn những thiết bị quan trọng trong phần Thiết lập. Internet và gateway \
                     luôn được theo dõi.",
                    "Choose the important ones in the settings. The internet and the gateway \
                     are always watched.",
                ),
            );
            empty(ui, inner, None, texts, None);
            return None;
        }
        let narrow = rect.width() < 640.0;
        let strip_w = if narrow { 100.0 } else { 190.0 };
        let last = if narrow { 92.0 } else { 116.0 };
        let column = |title, min, share| Column { title, min, share };
        inner.max.y -= theme::TABLE_FOOT;
        let columns = [
            column(tr("Thiết bị", "Device"), 118.0, 1.0),
            column(tr("24 giờ qua", "24 hours"), strip_w, 1.7),
            column(tr("Có mặt", "Present"), 54.0, 0.0),
            column(tr("Phản hồi", "Answers"), 64.0, 0.0),
            column(tr("Trạng thái", "State"), last, 0.0),
        ];
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (watch, device, how) = &rows[i];
            let found = self.rows.iter().find(|r| r.device == Some(device.id));
            let (at, width) = row.cell(0);
            let icon = kind_icon(found.and_then(|r| r.kind()));
            theme::icon(row.ui.painter(), icon, at + vec2(8.0, 0.0), 16.0, p.text2);
            let (name, ip) = (self.goal_name(watch.goal), device.ip.to_string());
            let at = at + vec2(26.0, 0.0);
            let painter = row.ui.painter();
            let up = if name == ip { 0.0 } else { 9.0 };
            let font = theme::semi(13.0);
            theme::text(painter, at - vec2(0.0, up), width - 26.0, &name, font, p.text);
            if name != ip {
                let font = theme::mono(11.5);
                theme::text(painter, at + vec2(0.0, 9.0), width - 26.0, &ip, font, p.text2);
            }
            let (at, width) = row.cell(1);
            let rect = Rect::from_min_size(at - vec2(0.0, 8.0), vec2(width, 16.0));
            let slots = w.strips.get(&watch.id).map_or(&[][..], |s| s);
            strip(row.ui, egui::Id::new(("strip", watch.id)), rect, w.from, slots);
            let present = w.numbers.get(&watch.id).and_then(|n| n.present);
            let present = present.map_or("–".into(), share);
            row.text(2, &present, theme::regular(13.0), p.text);
            let ms = w.latest.get(&watch.id).and_then(|l| l.ms);
            let (text, color) = match how {
                Now::Lost(_) => (tr("Không có", "None").to_string(), p.text2),
                Now::Here | Now::Slow => (ms_text(ms), p.text),
                _ => ("–".into(), p.text2),
            };
            row.text(3, &text, theme::regular(13.0), color);
            let (label, tone) = match how {
                Now::Lost(since) => {
                    (trf!("Mất {}", "Lost {}", roughly(now - since)), Tone::Bad)
                }
                Now::Slow => (tr("Chậm", "Slow").to_string(), Tone::Warning),
                Now::Here => (tr("Đang bật", "Online").to_string(), Tone::Good),
                Now::Off => (tr("Ngoài giờ", "Off hours").to_string(), Tone::Neutral),
                Now::NotMeasured => (state_text_of(false).to_string(), Tone::Neutral),
            };
            row.badge(4, &label, tone);
        };
        let table = ("watched", &columns[..], rows.len(), 48.0);
        let clicked = theme::table(ui, inner, table, |i| rows[i].0.id, |_| false, paint, |ui, i| {
            let goal = rows[i].0.goal;
            let label = tr("Xem lịch sử kết nối", "Show the history");
            if ui.add(theme::MenuItem::new(icons::HISTORY, label, "")).clicked() {
                ui.data_mut(|d| d.insert_temp(menu_id(), Some(goal)));
                ui.close_menu();
            }
        });
        let chosen = ui.data_mut(|d| d.remove_temp::<Option<Goal>>(menu_id()).flatten());
        clicked.map(|i| rows[i].0.goal).or(chosen)
    }

    /// The last day in words. Returns the target of the incident that is clicked.
    fn incident_card(&self, ui: &mut Ui, rect: Rect) -> Option<Goal> {
        let (p, now) = (pal(), now());
        let mut inner = theme::card_at(ui.painter(), rect);
        let head = line(&mut inner, 44.0, 0.0);
        let at = head.left_center() + vec2(17.0, 0.0);
        let title = tr("Sự cố gần đây", "Lately");
        theme::text(ui.painter(), at, 200.0, title, theme::semi(14.5), p.text);
        let text = tr("24 giờ qua", "24 hours");
        let width = theme::width_of(ui, text, theme::regular(12.5));
        let at = head.right_center() - vec2(17.0 + width, 0.0);
        theme::text(ui.painter(), at, width + 1.0, text, theme::regular(12.5), p.text2);
        ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, p.border));
        let recent = |i: &&Incident| i.end.is_none_or(|end| end > now - DAY);
        let recent: Vec<&Incident> = self.watching.incidents.iter().filter(recent).collect();
        if recent.is_empty() {
            let texts = (
                tr("Không có sự cố nào", "Nothing happened"),
                tr(
                    "Khi có thiết bị mất kết nối hoặc phản hồi chậm, bạn sẽ thấy ở đây.",
                    "Devices that are lost or answer slowly appear here.",
                ),
            );
            let icon = Some((icons::CHECK, Tone::Good.colors()));
            empty(ui, inner.translate(vec2(-10.0, 0.0)), icon, texts, None);
            return None;
        }
        let mut clicked = None;
        inner.max.y -= theme::TABLE_FOOT;
        theme::at(ui, inner.with_min_y(inner.top() + 1.0), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let area = egui::ScrollArea::vertical().id_salt("incidents");
            area.auto_shrink([false, false]).show(ui, |ui| {
                for i in recent {
                    if self.incident_line(ui, i) {
                        clicked = i.outages.first().map(|o| o.goal);
                    }
                }
            });
        });
        clicked
    }

    fn incident_line(&self, ui: &mut Ui, i: &Incident) -> bool {
        let p = pal();
        let told = self.told(i);
        let width = ui.available_width() - 34.0;
        let room = width - 44.0;
        let font = theme::regular(12.5);
        let about = ui.painter().layout(told.about, font, p.text2, room);
        let above = 62.0;
        let height = above + if about.is_empty() { 0.0 } else { about.size().y + 2.0 };
        let (rect, _) = ui.allocate_exact_size(vec2(width + 34.0, height), Sense::hover());
        let id = egui::Id::new(("incident", i.outages.first().map(|o| o.id)));
        let response = ui.interact(rect, id, Sense::click());
        let painter = ui.painter();
        if response.hovered() {
            painter.rect_filled(rect, CornerRadius::ZERO, p.subtle);
        }
        painter.hline(rect.x_range(), rect.bottom() - 0.5, Stroke::new(1.0_f32, p.border_soft));
        let (icon, tone) = incident_look(i);
        let tile = Rect::from_min_size(rect.min + vec2(17.0, 13.0), vec2(32.0, 32.0));
        theme::icon_tile(painter, tile, icon, tone.colors());
        let left = tile.right() + 12.0;
        let at = pos2(left, rect.top() + 22.0);
        theme::text(painter, at, room, &told.title, theme::semi(13.0), p.text);
        let at = at + vec2(0.0, 20.0);
        theme::text(painter, at, room, &told.when, theme::regular(12.5), p.text);
        painter.galley(pos2(left, rect.top() + 54.0), about, p.text2);
        response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
    }
}

/// The key under which a menu leaves what was chosen; it is painted before the table returns.
fn menu_id() -> egui::Id {
    egui::Id::new("history of")
}

fn state_text_of(runs: bool) -> &'static str {
    if runs { "" } else { tr("Không đo", "Not measured") }
}

/// A device can be there without answering a ping.
fn ms_text(ms: Option<u32>) -> String {
    ms.map_or("–".into(), |ms| format!("{ms} ms"))
}

/// True when it is clicked.
fn paint_tile(ui: &mut Ui, rect: Rect, tile: &Tile, from: i64) -> bool {
    let p = pal();
    theme::card_at(ui.painter(), rect);
    let inner = rect.shrink2(vec2(17.0, 0.0));
    let response = tile.goal.map(|goal| {
        let response = ui.interact(rect, egui::Id::new(("tile", goal)), Sense::click());
        if response.hovered() {
            let line = Stroke::new(1.0_f32, p.accent);
            let inside = egui::StrokeKind::Inside;
            ui.painter().rect_stroke(rect, CornerRadius::same(14), line, inside);
        }
        response.on_hover_cursor(egui::CursorIcon::PointingHand)
    });
    let painter = ui.painter();
    let top = pos2(inner.left(), rect.top() + 25.0);
    theme::icon(painter, tile.icon, top + vec2(8.0, 0.0), 16.0, p.text2);
    let (label, tone) = &tile.badge;
    let badge_w = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
    let at = pos2(inner.right() - badge_w, top.y);
    theme::badge_at(painter, at, badge_w, label, *tone);
    let at = top + vec2(24.0, 0.0);
    let room = inner.width() - badge_w - 32.0;
    theme::text(painter, at, room, &tile.title, theme::semi(13.5), p.text);
    let at = pos2(inner.left(), rect.top() + 56.0);
    let painted = theme::text(painter, at, 140.0, &tile.value, theme::semi(15.5), p.text);
    let at = pos2(painted.right() + 10.0, at.y + 1.0);
    let room = inner.right() - at.x;
    let note = theme::text(painter, at, room, &tile.note, theme::regular(12.5), p.text2);
    if note.width() > room - 14.0 {
        let id = ui.id().with(("note", &tile.title));
        ui.interact(note, id, Sense::hover()).on_hover_text(&tile.note);
    }
    let min = pos2(inner.left(), rect.top() + 78.0);
    let bars = Rect::from_min_size(min, vec2(inner.width(), 15.0));
    strip(ui, ui.id().with(("strip", &tile.title)), bars, from, &tile.slots);
    response.is_some_and(|r| r.clicked())
}
