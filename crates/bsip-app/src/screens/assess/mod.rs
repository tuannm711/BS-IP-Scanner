//! The Assessment screen: how good the network is, what to do first, every check, and how it was
//! before.

pub mod asks;
mod checks;
pub mod export;
mod history;
mod overview;
pub mod run;
mod todo;

use super::{banner_box, line, title_line};
use crate::advice::Teller;
use crate::app::{App, Dialog, Then};
use crate::i18n::{now, tr};
use crate::icons;
use crate::theme::{self, pal, Kind, Tone};
use crate::trf;
use bsip_core::assess::{tasks, Check, Group, Level, Mark, Outcome, Why};
use bsip_core::store::Assessment;
use eframe::egui::{Rect, Ui};

const DAY: i64 = 86_400;
/// Days after which the site should be judged again.
const OLD: i64 = 35;

/// The parts of the screen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Overview,
    Tasks,
    Checks,
    History,
}

/// Which checks are listed.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Filter {
    #[default]
    All,
    Failed,
    Passed,
    Unknown,
    LeftOut,
}

impl Filter {
    fn fits(self, o: &Outcome) -> bool {
        match self {
            Filter::All => true,
            Filter::Failed => o.is_failed(),
            Filter::Passed => o.is_passed(),
            Filter::Unknown => matches!(o.mark, Mark::Unknown(_)),
            Filter::LeftOut => o.mark == Mark::LeftOut,
        }
    }
}

#[derive(Default)]
pub struct AssessUi {
    pub view: View,
    /// What is shown at the right of the things to do.
    pub task: Option<Check>,
    pub filter: Filter,
    /// Only the checks of this group.
    pub group: Option<Group>,
    /// The assessment that the newest one is compared with.
    pub compared: Option<i64>,
}

pub fn tone(level: Level) -> Tone {
    match level {
        Level::Good | Level::Fair => Tone::Good,
        Level::Medium => Tone::Warning,
        Level::Poor => Tone::Bad,
    }
}

/// How good a group is, for its colour.
fn group_tone(got: Option<u32>, group: Group) -> Tone {
    got.map_or(Tone::Neutral, |got| tone(Level::of(got * 100 / group.points())))
}

/// Where the user goes to have something measured.
fn remedy(why: Why, site: i64) -> Option<Then> {
    use crate::app::Screen;
    use crate::screens::{monitor, profiles, security, tools};
    Some(match why {
        Why::Scan => Then::Go(Screen::Scan),
        Why::Switches => Then::Infra(super::infra::View::Gears),
        Why::Security => Then::Shield(security::View::Issues),
        Why::Monitoring => Then::Watch(monitor::View::Overview),
        Why::Search | Why::Range => Then::Tool(tools::Tab::Servers),
        Why::Speed | Why::Partner => Then::Tool(tools::Tab::Speed),
        Why::Plan | Why::Locked => Then::Profile(profiles::Goal::Site(site)),
        Why::Nothing | Why::Again => return None,
    })
}

impl App {
    pub fn show_assessment(&mut self, view: View) {
        self.assess_ui.view = view;
        self.assess_ui.filter = Filter::All;
        self.assess_ui.group = None;
    }

    pub fn assess_screen(&mut self, ui: &mut Ui) {
        // "today" becomes "yesterday", and the assessment goes on.
        let wait = if self.assessing.is_some() { 300 } else { 30_000 };
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(wait));
        let (infra, shield) = (self.data.infra.clone(), self.data.shield.clone());
        let rating = self.data.rating.clone();
        if self.data.site != self.settings.site {
            return;
        }
        let Some(last) = rating.last() else { return self.assess_first(ui) };
        let teller = Teller { infra: &infra, shield: &shield, rating: &rating, addresses: true };
        let mut rest = ui.max_rect();
        let end = self.assess_head(ui, last, rating.assessments.len(), &mut rest);
        match self.assess_ui.view {
            View::Overview => self.assess_overview(ui, rest, &teller, last),
            View::Tasks => self.assess_tasks(ui, rest, &teller, last),
            View::Checks => self.assess_checks(ui, (rest, end), &teller, last),
            View::History => self.assess_history(ui, rest, &teller),
        }
    }

    /// The title, the banner and the tabs. Returns the end of the line of the tabs.
    fn assess_head(&mut self, ui: &mut Ui, last: &Assessment, all: usize, rest: &mut Rect) -> Rect {
        let head = line(rest, 34.0, 14.0);
        let counted = |filter: Filter| last.outcomes.iter().filter(|o| filter.fits(o)).count();
        let known = counted(Filter::Failed) + counted(Filter::Passed);
        let time = crate::screens::tools::servers::asked(last.time);
        let about = trf!(
            "Đánh giá {}, {} trên {} điểm đã đo",
            "Assessed {}, {} of {} checks were measured",
            time,
            known,
            last.outcomes.len() - counted(Filter::LeftOut)
        );
        let (mut export, mut again) = (false, false);
        title_line(ui, head, tr("Đánh giá", "Assessment"), &about, |ui| {
            let label = tr("Đánh giá lại", "Assess again");
            let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
            again = ui.add_enabled(self.assessing.is_none(), button).clicked();
            let label = tr("Xuất báo cáo", "Export a report");
            let button = theme::button(Kind::Secondary, label).icon(icons::DOWNLOAD);
            export = ui.add_enabled(!self.exporting, button).clicked();
        });
        if again {
            self.ask_assessment();
        }
        if export {
            self.dialog = Some(Dialog::ExportAssessment(Default::default()));
        }
        self.assess_banner(ui, last, rest);

        let tabs = line(rest, theme::CONTROL_H, 14.0);
        let items = [
            (View::Overview, tr("Tổng quan", "Overview"), None),
            (View::Tasks, tr("Khuyến nghị", "To do"), Some(tasks(&last.outcomes).len())),
            (View::Checks, tr("Điểm kiểm tra", "Checks"), Some(last.outcomes.len())),
            (View::History, tr("Các lần trước", "Earlier ones"), Some(all)),
        ];
        let mut then = None;
        let mut left = tabs.left();
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| {
                for (view, label, count) in items {
                    if theme::chip(ui, label, count, self.assess_ui.view == view).clicked() {
                        then = Some(view);
                    }
                }
                left = ui.min_rect().right();
            });
        });
        if let Some(view) = then {
            self.show_assessment(view);
        }
        tabs.with_min_x(left + 12.0)
    }

    fn assess_banner(&mut self, ui: &mut Ui, last: &Assessment, rest: &mut Rect) {
        let p = pal();
        if self.assessing.is_some() {
            let title = tr("Đang đánh giá mạng", "Assessing the network");
            let button = theme::button(Kind::Secondary, tr("Xem", "Show"));
            let look = (icons::CHART, (p.accent_soft, p.accent_dark));
            if banner_box(ui, rest, look, (title, &self.assessing_text()), Some(button)) {
                self.dialog = Some(Dialog::Assessing);
            }
            return;
        }
        let days = (now() - last.time) / DAY;
        if days <= OLD {
            return;
        }
        let title = trf!("Kết quả đánh giá đã cũ {} ngày", "The score is {} days old", days);
        let changes = self.data.open.iter().filter(|f| f.created > last.time).count();
        let text = match changes {
            0 => tr("Nên đánh giá lại mỗi tháng một lần.", "Once a month is a good habit.").into(),
            n => trf!("Mạng có {} thay đổi từ lần đó.", "The network has changed {} times.", n),
        };
        let label = tr("Đánh giá lại", "Assess again");
        let button = theme::button(Kind::Primary, label).icon(icons::REFRESH);
        let look = (icons::CLOCK, Tone::Warning.colors());
        if banner_box(ui, rest, look, (&title, &text), Some(button)) {
            self.ask_assessment();
        }
    }
}
