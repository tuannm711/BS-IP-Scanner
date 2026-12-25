//! The Tools screen: the connection to a device or to the internet, who hands out addresses, how
//! fast the line is, and where a device is plugged in.

pub mod asks;
mod ping;
pub mod servers;
pub mod speed;
pub mod way;

pub use ping::Target;

use super::infra::find::Search;
use super::{line, title_line};
use crate::app::{App, Then};
use crate::i18n::{decimal, tr};
use crate::searching::Found;
use crate::reading::Refusal;
use crate::theme::{self, pal, Kind};
use crate::icons;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Stroke, Ui,
};
use std::net::Ipv4Addr;

/// The parts of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    Ping,
    Way,
    Servers,
    Speed,
    Place,
}

#[derive(Default)]
pub struct ToolsUi {
    pub tab: Tab,
    ping_text: String,
    trace_text: String,
    pub targets: Vec<Target>,
    trace: Option<ping::Trace>,
    way_text: String,
    pub way: Option<way::Way>,
    /// What the last search for servers said, until the next one.
    pub found: Option<Result<Found, Refusal>>,
    /// Why the last measurement of the speed gave nothing.
    pub trouble: Option<speed::Failed>,
    pub search: Search,
    last_id: u64,
}

impl ToolsUi {
    fn next_id(&mut self) -> u64 {
        self.last_id += 1;
        self.last_id
    }
}

fn percent(share: f32) -> String {
    let value = share * 100.0;
    match value.fract() == 0.0 {
        true => format!("{value:.0}%"),
        false => format!("{}%", decimal(value)),
    }
}

pub(in crate::screens) fn right_text(
    ui: &Ui,
    right: Pos2,
    text: &str,
    font: egui::FontId,
    color: Color32,
) {
    let width = theme::width_of(ui, text, font.clone());
    theme::text(ui.painter(), right - vec2(width, 0.0), width + 1.0, text, font, color);
}

impl App {
    /// The name of the device at this address of the open site, or of the one that had it last.
    fn name_at(&self, ip: Ipv4Addr) -> Option<String> {
        let here = self.rows.iter().filter(|r| r.ip == ip);
        here.max_by_key(|r| (r.online, r.last_seen)).and_then(|r| r.name.clone())
    }

    pub fn tools_screen(&mut self, ui: &mut Ui) {
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let tab = self.tools_ui.tab;
        let about = match tab {
            Tab::Ping | Tab::Way => tr(
                "Đo đường truyền tới một thiết bị hoặc một địa chỉ bên ngoài",
                "Measure the connection to a device or to an address outside",
            ),
            Tab::Servers => tr(
                "Tìm mọi máy đang cấp địa chỉ IP trong mạng này",
                "Find everybody who hands out addresses in this network",
            ),
            Tab::Speed => {
                tr("Đo tốc độ thật của đường truyền", "Measure how fast the line really is")
            }
            Tab::Place => tr("Xem thiết bị cắm ở đâu", "See where a device is plugged in"),
        };
        let mut again = false;
        let free = self.searching.is_none();
        let was_searched = self.data.rating.line.searched.is_some();
        title_line(ui, head, tr("Công cụ", "Tools"), about, |ui| {
            if tab == Tab::Servers && was_searched {
                let label = tr("Tìm lại", "Search again");
                let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
                again = ui.add_enabled(free, button).clicked();
            }
        });
        if again {
            self.search_servers();
        }
        let tabs = line(&mut rest, theme::CONTROL_H, 14.0);
        let items = [
            (Tab::Ping, tr("Ping và traceroute", "Ping and traceroute")),
            (Tab::Way, tr("Theo dõi đường đi", "Watch the way")),
            (Tab::Servers, tr("Máy cấp địa chỉ IP", "Address servers")),
            (Tab::Speed, tr("Tốc độ", "Speed")),
            (Tab::Place, tr("Tìm nơi cắm", "Find the port")),
        ];
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| theme::choice(ui, &mut self.tools_ui.tab, &items));
        });
        match self.tools_ui.tab {
            Tab::Ping => {
                let share = if rest.width() < 1000.0 { 0.6 } else { 0.633 };
                let x = rest.left() + (rest.width() - 16.0) * share;
                let (left, right) = rest.split_left_right_at_x(x);
                self.ping_card(ui, left);
                self.trace_card(ui, right.with_min_x(right.left() + 16.0));
            }
            Tab::Way => self.way_page(ui, rest),
            Tab::Servers => self.servers_page(ui, rest),
            Tab::Speed => self.speed_page(ui, rest),
            Tab::Place => self.find_place(ui, rest),
        }
    }

    pub fn show_tool(&mut self, tab: Tab) {
        self.attempt(Then::Tool(tab));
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

/// What is known, line by line: a name and its value.
pub(in crate::screens) fn known_line(ui: &mut Ui, name: &str, value: &str) {
    let p = pal();
    let size = vec2(ui.available_width(), 28.0);
    let (rect, hit) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center();
    theme::text(ui.painter(), at, 146.0, name, theme::regular(13.0), p.text2);
    let room = rect.width() - 152.0;
    let at = at + vec2(152.0, 0.0);
    let done = theme::text(ui.painter(), at, room, value, theme::semi(13.0), p.text);
    if done.width() > room - 14.0 {
        hit.on_hover_text(value);
    }
}

/// Things to do, one after the other: a number, a title and a sentence each.
pub(in crate::screens) fn numbered(ui: &mut Ui, steps: &[(String, String)]) {
    let p = pal();
    for (i, (title, text)) in steps.iter().enumerate() {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let (dot, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 12.0, p.accent_soft);
            let number = (i + 1).to_string();
            let width = theme::width_of(ui, &number, theme::semi(12.5));
            let at = dot.center() - vec2(width / 2.0, 0.0);
            theme::text(ui.painter(), at, 24.0, &number, theme::semi(12.5), p.accent_dark);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.add_space(3.0);
                theme::label(ui, title, theme::semi(13.5), p.text);
                if !text.is_empty() {
                    theme::label(ui, text, theme::regular(13.0), p.text2);
                }
            });
        });
        ui.add_space(4.0);
    }
}

/// A bar that is filled to a share.
pub(in crate::screens) fn bar(ui: &Ui, rect: Rect, share: f32, color: Color32) {
    let round = CornerRadius::same((rect.height() / 2.0) as u8);
    ui.painter().rect_filled(rect, round, pal().hover);
    let width = rect.width() * share.clamp(0.0, 1.0);
    if width >= 1.0 {
        let done = Rect::from_min_size(rect.min, vec2(width.max(rect.height()), rect.height()));
        ui.painter().rect_filled(done, round, color);
    }
}

/// The heading of a card, with a line below it. Returns the head, for buttons, and the rest.
pub(in crate::screens) fn card_head(
    ui: &Ui,
    inner: Rect,
    title: &str,
    about: &str,
) -> (Rect, Rect) {
    let p = pal();
    let (head, body) = inner.split_top_bottom_at_y(inner.top() + 46.0);
    let at = head.left_center() + vec2(18.0, 0.0);
    let done = theme::text(ui.painter(), at, 400.0, title, theme::semi(14.5), p.text);
    let at = pos2(done.right() + 10.0, at.y);
    let room = head.right() - 18.0 - at.x;
    theme::text(ui.painter(), at, room, about, theme::regular(12.5), p.text2);
    ui.painter().hline(body.x_range(), body.top(), Stroke::new(1.0_f32, p.border_soft));
    (head.shrink2(vec2(18.0, 0.0)), body)
}
