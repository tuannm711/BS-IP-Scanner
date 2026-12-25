//! The score with its groups, what to do first, and what is needed for the first assessment.

use super::run::{day_text, SOON};
use super::{asks::tick, group_tone, tone, View};
use crate::advice::{self, first_large, Teller};
use crate::app::{App, Dialog, Then};
use crate::i18n::{count, date, tr};
use crate::icons::{self, Icon};
use crate::rating::ENOUGH_DAYS;
use crate::screens::{line, profiles, title_line, tools};
use crate::theme::{self, pal, Kind, Tile, Tone};
use crate::trf;
use bsip_core::assess::{is_critical, score_with, tasks, Group, Level, Mark};
use bsip_core::store::Assessment;
use eframe::egui::{
    pos2, vec2, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, StrokeKind, Ui,
};
use std::f32::consts::{PI, TAU};

/// So many things to do are on the overview.
const FIRST: usize = 5;

/// A thick ring that is filled clockwise from the top.
fn ring(ui: &Ui, center: Pos2, radius: f32, share: f32, color: Color32) {
    let painter = ui.painter();
    let arc = |share: f32| -> Vec<Pos2> {
        let steps = (share * 96.0).ceil().max(1.0) as usize;
        let at = |i: usize| {
            let angle = TAU * share * i as f32 / steps as f32 - PI / 2.0;
            center + vec2(angle.cos(), angle.sin()) * radius
        };
        (0..=steps).map(at).collect()
    };
    painter.circle_stroke(center, radius, Stroke::new(12.0_f32, pal().hover));
    if share > 0.0 {
        let points = arc(share.min(1.0));
        let (first, last) = (points[0], points[points.len() - 1]);
        painter.add(Shape::line(points, Stroke::new(12.0_f32, color)));
        if share < 1.0 {
            painter.circle_filled(first, 6.0, color);
            painter.circle_filled(last, 6.0, color);
        }
    }
}

fn tile_at(center: Pos2, size: f32) -> Rect {
    Rect::from_center_size(center, vec2(size, size))
}

/// `Tăng 8 điểm so với 25/11/2026`
pub fn since_text(all: &[Assessment]) -> Option<String> {
    let now = all.first()?.score?;
    let (time, before) = all.iter().skip(1).find_map(|a| Some((a.time, a.score?)))?;
    let day = date(time);
    Some(match now.cmp(&before) {
        std::cmp::Ordering::Greater => {
            trf!("Tăng {} điểm so với {}", "{} more than on {}", now - before, day)
        }
        std::cmp::Ordering::Less => {
            trf!("Giảm {} điểm so với {}", "{} less than on {}", before - now, day)
        }
        std::cmp::Ordering::Equal => trf!("Bằng lần {}", "The same as on {}", day),
    })
}

/// `Còn 2 vấn đề nghiêm trọng`
pub fn critical_text(a: &Assessment) -> Option<String> {
    let n: usize = a.outcomes.iter().filter(|o| is_critical(o)).count();
    (n > 0).then(|| match n {
        1 => tr("Còn 1 vấn đề nghiêm trọng", "1 severe problem").into(),
        n => trf!("Còn {} vấn đề nghiêm trọng", "{} severe problems", n),
    })
}

/// `Làm 3 việc đầu thì điểm lên khoảng 77`
pub fn first_three(a: &Assessment) -> Option<String> {
    let all = tasks(&a.outcomes);
    let three: Vec<_> = all.iter().take(3).map(|t| t.check).collect();
    let then = score_with(&a.outcomes, &three)?;
    (!three.is_empty()).then(|| {
        trf!(
            "Làm {} việc đầu thì điểm lên khoảng {}",
            "The first {} bring the score to about {}",
            three.len(),
            then
        )
    })
}

impl App {
    pub(super) fn assess_overview(
        &mut self,
        ui: &mut Ui,
        rest: Rect,
        teller: &Teller,
        last: &Assessment,
    ) {
        let narrow = rest.width() < 1000.0;
        let todo = tasks(&last.outcomes);
        theme::page(ui, rest, "assessment", |ui| {
            let size = vec2(ui.available_width(), 338.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let left = if narrow { 236.0 } else { 296.0 };
            self.score_card(ui, rect.with_max_x(rect.left() + left), teller, last);
            self.groups_card(ui, rect.with_min_x(rect.left() + left + 16.0), teller, last);
            ui.add_space(16.0);
            let rows = todo.len().clamp(1, FIRST) as f32;
            let height = (66.0 + rows * 56.0).max(330.0);
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let right = if narrow { 260.0 } else { 320.0 };
            let (left, right) = rect.split_left_right_at_x(rect.right() - right);
            self.first_card(ui, left.with_max_x(left.right() - 16.0), teller, last);
            self.good_cards(ui, right, teller, last);
        });
    }

    fn score_card(&mut self, ui: &mut Ui, rect: Rect, teller: &Teller, last: &Assessment) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let score = last.score.unwrap_or(0);
        let level = Level::of(score);
        let color = if last.score.is_some() { tone(level).colors().1 } else { p.text3 };
        let center = pos2(card.center().x, card.top() + 90.0);
        ring(ui, center, 62.0, score as f32 / 100.0, color);
        let middle = |y: f32, text: &str, font: eframe::egui::FontId, color: Color32| {
            let width = theme::width_of(ui, text, font.clone()).min(card.width() - 24.0);
            let at = pos2(card.center().x - width / 2.0, y);
            theme::text(ui.painter(), at, width + 1.0, text, font, color);
        };
        let number = last.score.map_or("–".into(), |s| s.to_string());
        middle(center.y - 6.0, &number, theme::bold(38.0), p.text);
        middle(center.y + 24.0, tr("trên 100", "of 100"), theme::regular(12.5), p.text2);
        middle(card.top() + 184.0, advice::level_name(level), theme::semi(16.0), p.text);
        if let Some(text) = since_text(&teller.rating.assessments) {
            middle(card.top() + 207.0, &text, theme::regular(12.5), p.text2);
        }
        if let Some(text) = critical_text(last) {
            let width = theme::width_of(ui, &text, theme::semi(12.0)) + 26.0;
            let room = width.min(card.width() - 24.0);
            let at = pos2(card.center().x - room / 2.0, card.top() + 234.0);
            theme::badge_at(ui.painter(), at, room, &text, Tone::Bad);
        }
        let button = theme::button(Kind::Soft, tr("Cách tính điểm", "How it is counted"));
        let width = button.natural_width(ui);
        let at = pos2(card.center().x - width / 2.0, card.bottom() - 50.0);
        let place = Rect::from_min_size(at, vec2(width, theme::CONTROL_H));
        if theme::at(ui, place, |ui| ui.add(button).clicked()) {
            self.dialog = Some(Dialog::Points);
        }
    }

    fn groups_card(&mut self, ui: &mut Ui, rect: Rect, teller: &Teller, last: &Assessment) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let mut inner = card.shrink2(vec2(18.0, 0.0)).with_min_y(card.top() + 14.0);
        let head = line(&mut inner, 24.0, 8.0);
        let about = tr(
            "Nhóm quan trọng hơn có nhiều điểm hơn",
            "Important groups have more points",
        );
        tools::card_title(ui, head, tr("Điểm theo nhóm", "Points of the groups"), about);
        let height = (inner.bottom() - 8.0 - inner.top()) / 6.0;
        let bar_w = (inner.width() * 0.28).clamp(90.0, 240.0);
        for group in Group::ALL {
            let row = line(&mut inner, height, 0.0);
            let hit = ui.interact(row, ui.id().with(("group", group)), Sense::click());
            if hit.hovered() {
                let wide = row.expand2(vec2(8.0, 0.0));
                ui.painter().rect_filled(wide, CornerRadius::same(8), p.subtle);
            }
            let got = last.group(group);
            let tone = group_tone(got, group);
            let tile = tile_at(row.left_center() + vec2(16.0, 0.0), 32.0);
            theme::icon_tile(ui.painter(), tile, advice::group_icon(group), tone.colors());
            let arrow = row.right_center() - vec2(8.0, 0.0);
            theme::icon(ui.painter(), icons::ARROW, arrow, 14.0, p.text3);
            let points = match got {
                Some(got) => format!("{got} / {}", group.points()),
                None => format!("– / {}", group.points()),
            };
            let at = arrow - vec2(14.0, 0.0);
            tools::right_text(ui, at, &points, theme::mono(13.0), p.text);
            let end = at.x - 62.0;
            let at_bar = pos2(end - bar_w, row.center().y - 4.0);
            let bar = Rect::from_min_size(at_bar, vec2(bar_w, 8.0));
            let share = got.unwrap_or(0) as f32 / group.points() as f32;
            tools::bar(ui, bar, share, tone.colors().1);
            let at = row.left_center() + vec2(46.0, -9.0);
            let room = bar.left() - at.x - 16.0;
            let name = advice::group_name(group);
            theme::text(ui.painter(), at, room, name, theme::semi(13.5), p.text);
            let at = at + vec2(0.0, 18.0);
            let text = first_large(&teller.group_text(&last.outcomes, group));
            let done = theme::text(ui.painter(), at, room, &text, theme::regular(12.5), p.text2);
            let hit = match done.width() > room - 14.0 {
                true => hit.on_hover_text(&text),
                false => hit,
            };
            if hit.on_hover_cursor(eframe::egui::CursorIcon::PointingHand).clicked() {
                self.show_assessment(View::Checks);
                self.assess_ui.group = Some(group);
            }
        }
    }

    fn first_card(&mut self, ui: &mut Ui, rect: Rect, teller: &Teller, last: &Assessment) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let mut inner = card.shrink2(vec2(18.0, 0.0)).with_min_y(card.top() + 12.0);
        let head = line(&mut inner, 32.0, 8.0);
        let todo = tasks(&last.outcomes);
        let mut end = head.right();
        if todo.len() > FIRST {
            let label = trf!("Xem cả {}", "Show all {}", todo.len());
            let all = theme::at_right(ui, head, |ui| {
                let r = ui.add(theme::button(Kind::Soft, &label));
                end = r.rect.left() - 10.0;
                r.clicked()
            });
            if all {
                self.show_assessment(View::Tasks);
            }
        }
        let about = first_three(last).unwrap_or_default();
        let title = tr("Nên làm trước", "Do this first");
        tools::card_title(ui, head.with_max_x(end), title, &about);
        if todo.is_empty() {
            let text = tr("Không còn việc nào. Mạng này rất tốt.", "Nothing is left. Well done.");
            let at = inner.left_top() + vec2(0.0, 20.0);
            theme::text(ui.painter(), at, inner.width(), text, theme::regular(13.0), p.text2);
        }
        for task in todo.iter().take(FIRST) {
            let Some(o) = last.outcome(task.check) else { continue };
            let row = line(&mut inner, 56.0, 0.0);
            let edge = Stroke::new(1.0_f32, p.border_soft);
            ui.painter().hline(row.x_range(), row.top(), edge);
            let tile = tile_at(row.left_center() + vec2(16.0, 0.0), 32.0);
            let look = super::todo::tone(task.urgency).colors();
            theme::icon_tile(ui.painter(), tile, advice::icon(task.check), look);
            let mut end = row.right();
            let show = theme::at_right(ui, row, |ui| {
                let r = ui.add(theme::button(Kind::Secondary, tr("Xem", "Show")));
                end = r.rect.left();
                r.clicked()
            });
            let gain = trf!("+{} điểm", "+{} points", task.gain);
            let at = pos2(end - 14.0, row.center().y);
            tools::right_text(ui, at, &gain, theme::semi(13.0), Tone::Good.colors().1);
            let at = pos2(end - 84.0, row.center().y);
            let time = advice::effort_text(o);
            tools::right_text(ui, at, &time, theme::regular(12.5), p.text2);
            let at = row.left_center() + vec2(46.0, -9.0);
            let room = end - 160.0 - at.x;
            let title = teller.title(o);
            theme::text(ui.painter(), at, room, &title, theme::semi(13.5), p.text);
            let at = at + vec2(0.0, 18.0);
            let text = teller.reason(o);
            theme::text(ui.painter(), at, room, &text, theme::regular(12.5), p.text2);
            if show {
                self.show_assessment(View::Tasks);
                self.assess_ui.task = Some(task.check);
            }
        }
    }

    fn good_cards(&mut self, ui: &mut Ui, rect: Rect, teller: &Teller, last: &Assessment) {
        let p = pal();
        let is_unknown = |o: &&bsip_core::assess::Outcome| matches!(o.mark, Mark::Unknown(_));
        let unknown = last.outcomes.iter().filter(is_unknown).count();
        let low = if unknown > 0 { 136.0 } else { 0.0 };
        let top = rect.with_max_y(rect.bottom() - if low > 0.0 { low + 16.0 } else { 0.0 });
        let card = theme::card_at(ui.painter(), top);
        theme::at(ui, card.shrink2(vec2(18.0, 14.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 7.0;
            let title = tr("Đang làm tốt", "What is good");
            theme::label(ui, title, theme::semi(14.5), p.text);
            // On narrow cards some need two lines.
            let most = if rect.width() < 300.0 { 4 } else { 5 };
            let good = teller.praise(&last.outcomes, most);
            if good.is_empty() {
                theme::note(ui, tr("Chưa có điểm nào đạt.", "Nothing yet."));
            }
            good.iter().for_each(|text| tick(ui, text));
        });
        if unknown == 0 {
            return;
        }
        let card = theme::card_at(ui.painter(), rect.with_min_y(rect.bottom() - low));
        theme::at(ui, card.shrink2(vec2(18.0, 14.0)), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            let title = trf!("{} điểm chưa đo được", "{} were not measured", unknown);
            theme::label(ui, &title, theme::semi(14.5), p.text);
            let text = tr(
                "Chưa đo thì không bị trừ điểm, nhưng báo cáo có ghi rõ.",
                "They cost no points, but the report names them.",
            );
            theme::label(ui, text, theme::regular(12.5), p.text2);
            let label = trf!("Xem {} điểm", "Show {}", unknown);
            if ui.add(theme::button(Kind::Secondary, &label)).clicked() {
                self.show_assessment(View::Checks);
                self.assess_ui.filter = super::Filter::Unknown;
            }
        });
    }

    /// What this screen is for, at a site that was never judged.
    pub(super) fn assess_first(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let about = tr(
            "Chưa đánh giá lần nào ở địa điểm này",
            "This site was never assessed",
        );
        title_line(ui, head, tr("Đánh giá", "Assessment"), about, |_| {});
        let runs = self.assessing.is_some();
        if runs {
            ui.ctx().request_repaint_after(SOON);
        }
        let parts = self.known_parts();
        let mut then = None;
        let mut start = false;
        theme::page(ui, rest, "first-assessment", |ui| {
            let width = ui.available_width().min(720.0);
            let gap = (ui.available_width() - width) / 2.0;
            let size = vec2(ui.available_width(), 128.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let tile = tile_at(rect.center_top() + vec2(0.0, 28.0), 52.0);
            theme::icon_tile(ui.painter(), tile, icons::CHART, Tile::Cyan.colors());
            let middle = |y: f32, text: &str, font: eframe::egui::FontId, color| {
                let width = theme::width_of(ui, text, font.clone()).min(rect.width());
                let at = pos2(rect.center().x - width / 2.0, rect.top() + y);
                theme::text(ui.painter(), at, width + 1.0, text, font, color);
            };
            let title = tr("Mạng này được bao nhiêu điểm?", "How good is this network?");
            middle(76.0, title, theme::bold(20.0), p.text);
            let text = tr(
                "Phần mềm gom mọi thứ đã đo, chấm trên 100 và chỉ ra việc nên làm trước.",
                "The app takes everything that was measured, counts up to 100 points and tells \
                 what to do first.",
            );
            middle(104.0, text, theme::regular(13.5), p.text2);
            let height = parts.len() as f32 * 54.0;
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let mut card = rect.shrink2(vec2(gap, 0.0));
            let line_color = Stroke::new(1.0_f32, p.border);
            let round = CornerRadius::same(14);
            ui.painter().rect(card, round, p.surface, line_color, StrokeKind::Inside);
            for (i, part) in parts.into_iter().enumerate() {
                let row = line(&mut card, 54.0, 0.0);
                if i > 0 {
                    let edge = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(row.x_range(), row.top(), edge);
                }
                let at = row.left_center() + vec2(26.0, 0.0);
                theme::icon(ui.painter(), part.icon, at, 18.0, p.text2);
                let mut end = row.right() - 16.0;
                let place = row.shrink2(vec2(16.0, 0.0));
                match part.state {
                    Ready::Known => {
                        let label = tr("Đã có", "Known");
                        end = right_badge(ui, place, label, Tone::Good);
                    }
                    Ready::Later => {
                        let label = tr("Tự làm khi đánh giá", "Done with the assessment");
                        end = right_badge(ui, place, label, Tone::Neutral);
                    }
                    Ready::Missing => {
                        let label = tr("Chưa có", "Missing");
                        end = right_badge(ui, place, label, Tone::Neutral);
                    }
                    Ready::Go(label, goal) => theme::at_right(ui, place, |ui| {
                        let r = ui.add(theme::button(Kind::Secondary, label));
                        end = r.rect.left();
                        if r.clicked() {
                            then = Some(goal);
                        }
                    }),
                }
                let at = row.left_center() + vec2(50.0, -9.0);
                let room = end - at.x - 12.0;
                theme::text(ui.painter(), at, room, part.name, theme::semi(13.5), p.text);
                let at = at + vec2(0.0, 18.0);
                let font = theme::regular(12.5);
                theme::text(ui.painter(), at, room, &part.about, font, p.text2);
            }
            ui.add_space(18.0);
            let button = match runs {
                true => theme::button(Kind::Secondary, tr("Xem tiến độ", "Show the progress")),
                false => {
                    let label = tr("Đánh giá ngay", "Assess now");
                    theme::button(Kind::Primary, label).icon(icons::CHART)
                }
            };
            let width = button.natural_width(ui);
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - width) / 2.0);
                start = ui.add(button).clicked();
            });
            ui.add_space(10.0);
            ui.vertical_centered(|ui| {
                let text = tr(
                    "Thiếu mục nào thì các điểm của mục đó được ghi là chưa đo, không bị trừ \
                     điểm.",
                    "What is missing is written down as not measured and costs no points.",
                );
                theme::label(ui, text, theme::regular(12.5), p.text2);
            });
        });
        if start {
            self.ask_assessment();
        }
        if let Some(then) = then {
            self.attempt(then);
        }
    }

    /// What is known already, and what is missing.
    fn known_parts(&self) -> Vec<PartNow> {
        let (rating, shield) = (&self.data.rating, &self.data.shield);
        let infra = &self.data.infra;
        let site = self.settings.site;
        let never = || tr("Chưa làm", "Never done").to_string();
        let part = |icon, name, state, about| PartNow { icon, name, state, about };
        let known = |yes: bool, other: Ready| if yes { Ready::Known } else { other };
        let scan = self.last_scan();
        let devices = self.online_devices().len();
        let devices = count(devices, "thiết bị", "device", "devices");
        let about = scan.map(|t| format!("{}, {devices}", day_text(t)));
        let mut out = vec![part(
            icons::SCAN,
            tr("Quét mạng", "Scan the network"),
            known(scan.is_some(), Ready::Later),
            about.unwrap_or_else(never),
        )];
        let read = infra.times().map(|(_, newest)| newest);
        let gears = count(infra.saved.len(), "thiết bị mạng", "network device", "network devices");
        let setup = Then::Infra(crate::screens::infra::View::Map);
        out.push(part(
            icons::NETWORK,
            tr("Đọc switch và VLAN", "Read the switches and VLANs"),
            known(read.is_some(), Ready::Go(tr("Khai báo", "Set up"), setup)),
            read.map_or_else(
                || tr("Chưa đọc được switch nào", "No switch was read").into(),
                |t| format!("{gears}, {}", day_text(t)),
            ),
        ));
        out.push(part(
            icons::SECURITY,
            tr("Kiểm tra bảo mật", "Check the security"),
            known(shield.time().is_some(), Ready::Later),
            shield.time().map_or_else(never, day_text),
        ));
        let days = rating.days;
        let about = match days {
            0 => tr("Chưa bật", "Not turned on").to_string(),
            n => trf!(
                "Có dữ liệu {} ngày, đủ {} ngày là dùng được",
                "{} days are known, {} are enough",
                n,
                ENOUGH_DAYS
            ),
        };
        let state = match days {
            0 => {
                let goal = Then::Watch(crate::screens::monitor::View::Overview);
                Ready::Go(tr("Bật", "Turn on"), goal)
            }
            n => known(n >= ENOUGH_DAYS, Ready::Missing),
        };
        out.push(part(
            icons::PULSE,
            tr("Giám sát kết nối", "Watch the connections"),
            state,
            about,
        ));
        out.push(part(
            icons::TAG,
            tr("Tìm máy cấp địa chỉ IP", "Search for address servers"),
            known(rating.line.searched.is_some(), Ready::Later),
            rating.line.searched.map_or_else(
                || tr("Chưa làm, mất khoảng 10 giây", "Never done, takes 10 seconds").into(),
                day_text,
            ),
        ));
        let speed = Ready::Go(tr("Đo", "Measure"), Then::Tool(tools::Tab::Speed));
        out.push(part(
            icons::SPEED,
            tr("Đo tốc độ internet", "Measure the internet"),
            known(rating.internet().is_some(), speed),
            rating.internet().map_or_else(
                || {
                    tr("Chưa đo, có thể tốn vài trăm MB", "Never done, loads some hundred MB")
                        .into()
                },
                |m| day_text(m.time),
            ),
        ));
        let (exists, open) = self.profiles_now();
        let goal = Then::Profile(profiles::Goal::Site(site));
        let (state, about) = match (exists, open) {
            (_, true) => (Ready::Known, tr("Đang mở", "Open")),
            (true, _) => {
                (Ready::Go(tr("Mở khoá", "Unlock"), goal), tr("Đang khoá", "Locked"))
            }
            _ => (Ready::Missing, tr("Chưa tạo hồ sơ nào", "There are no profiles")),
        };
        let name = tr("Hồ sơ khách hàng", "Customer profile");
        out.push(part(icons::PROFILE, name, state, about.into()));
        out
    }
}

/// Is something there that an assessment uses?
enum Ready {
    Known,
    Later,
    Missing,
    /// A button that leads to it.
    Go(&'static str, Then),
}

struct PartNow {
    icon: Icon,
    name: &'static str,
    state: Ready,
    about: String,
}

/// A badge at the right end. Returns where it begins.
fn right_badge(ui: &Ui, rect: Rect, label: &str, tone: Tone) -> f32 {
    let width = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
    let at = rect.right_center() - vec2(width, 0.0);
    theme::badge_at(ui.painter(), at, width, label, tone);
    at.x
}
