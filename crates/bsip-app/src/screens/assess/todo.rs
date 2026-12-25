//! What to do, in the order that helps most, with an explanation.

use super::AssessUi;
use crate::advice::{self, Teller};
use crate::app::{App, Dialog, Then};
use crate::i18n::{count, tr};
use crate::icons;
use crate::screens::{empty, infra, monitor, profiles, security, tools};
use crate::theme::{self, pal, Kind, Tone};
use crate::trf;
use bsip_core::assess::{tasks, Check, Group, Outcome, Task, Urgency};
use bsip_core::security::judge::Issue;
use bsip_core::store::Assessment;
use eframe::egui::{vec2, CornerRadius, CursorIcon, Frame, Margin, Rect, ScrollArea, Sense, Stroke,
    Ui};

const ROW_H: f32 = 56.0;
const HEAD_H: f32 = 34.0;

pub fn tone(urgency: Urgency) -> Tone {
    match urgency {
        Urgency::Now => Tone::Bad,
        Urgency::Planned => Tone::Warning,
        Urgency::Someday => Tone::Neutral,
    }
}

pub fn urgency_name(urgency: Urgency) -> &'static str {
    match urgency {
        Urgency::Now => tr("Làm ngay", "Now"),
        Urgency::Planned => tr("Lên kế hoạch", "Plan it"),
        Urgency::Someday => tr("Khi thuận tiện", "When there is time"),
    }
}

/// Where the user can see it, with the words of the button.
fn place(teller: &Teller, o: &Outcome, site: i64) -> Option<(&'static str, icons::Icon, Then)> {
    use Check::*;
    if let Some(issue) = teller.issue(o.check) {
        let issue: Issue = issue;
        let label = tr("Xem ở Bảo mật", "Show the danger");
        return Some((label, icons::SECURITY, Then::Shield(security::View::Issue(issue))));
    }
    let device = o.seen.devices.first().copied();
    let at = o.seen.ports.first().copied();
    // The port of the switch says where to go.
    let at = at.or_else(|| tools::servers::port_of(teller.infra, device?));
    let is_wired = o.check.group() == Group::Wiring || o.check == OneServer;
    if let Some((gear, port)) = at.filter(|_| is_wired) {
        let then = Then::Infra(infra::View::Switch(gear, Some(port)));
        return Some((tr("Xem trên switch", "Show at the switch"), icons::SOCKET, then));
    }
    Some(match o.check {
        Gateway | Servers | Gear | Drops | LanDelay | Uptime | Watched => {
            let then = Then::Watch(monitor::View::Overview);
            (tr("Xem giám sát", "Show the outages"), icons::PULSE, then)
        }
        Plan | Busy | Loss | Floors => {
            let then = Then::Tool(tools::Tab::Speed);
            (tr("Xem kết quả đo", "Show the speed"), icons::SPEED, then)
        }
        OneServer | Room | Overlap => {
            let then = Then::Tool(tools::Tab::Servers);
            (tr("Xem máy cấp", "Show the servers"), icons::TAG, then)
        }
        Configs | Logins | Provider | Contacts | Backup => {
            let then = Then::Profile(profiles::Goal::Site(site));
            (tr("Mở hồ sơ", "Open the profile"), icons::PROFILE, then)
        }
        VlanNotes => {
            let then = Then::Infra(infra::View::Vlans);
            (tr("Xem VLAN", "Show the VLANs"), icons::VLAN, then)
        }
        _ => (tr("Xem thiết bị", "Show the device"), icons::DEVICES, Then::Show(device?)),
    })
}

impl App {
    pub(super) fn assess_tasks(
        &mut self,
        ui: &mut Ui,
        rest: Rect,
        teller: &Teller,
        last: &Assessment,
    ) {
        let all = tasks(&last.outcomes);
        if all.is_empty() {
            let card = theme::card_at(ui.painter(), rest);
            let texts = (
                tr("Không còn việc nào", "Nothing is left to do"),
                tr(
                    "Mọi điểm đã đo đều đạt. Hãy đánh giá lại mỗi tháng một lần.",
                    "Everything that was measured is fine. Assess the network once a month.",
                ),
            );
            empty(ui, card, Some((icons::CHECK, Tone::Good.colors())), texts, None);
            return;
        }
        let chosen = self.assess_ui.task.filter(|c| all.iter().any(|t| t.check == *c));
        let chosen = chosen.unwrap_or(all[0].check);
        let x = rest.left() + (rest.width() * 0.56).round();
        let (left, right) = rest.split_left_right_at_x(x);
        let card = theme::card_at(ui.painter(), left.with_max_x(x - 16.0));
        list(ui, &mut self.assess_ui, card, teller, (last, &all, chosen));
        let task = all.iter().find(|t| t.check == chosen);
        if let Some((task, o)) = task.zip(last.outcome(chosen)) {
            self.task_card(ui, right, teller, (task, o));
        }
    }

    fn task_card(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        teller: &Teller,
        (task, o): (&Task, &Outcome),
    ) {
        let p = pal();
        let card = theme::card_at(ui.painter(), rect);
        let (top, bar) = card.split_top_bottom_at_y(card.bottom() - 60.0);
        let edge = Stroke::new(1.0_f32, p.border_soft);
        ui.painter().hline(bar.x_range(), bar.top(), edge);
        let id = format!("task-{}", o.check.code());
        theme::page(ui, top.shrink2(vec2(20.0, 16.0)), &id, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            theme::label(ui, &teller.title(o), theme::semi(16.0), p.text);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let gain = trf!("+{} điểm", "+{} points", task.gain);
                theme::badge(ui, &gain, Tone::Good);
                let time = trf!("Khoảng {}", "About {}", advice::effort_text(o));
                theme::badge(ui, &time, Tone::Neutral);
                if advice::effort(o).1 {
                    let label = tr("Có gián đoạn ngắn", "Short interruption");
                    theme::badge(ui, label, Tone::Warning);
                }
            });
            ui.add_space(6.0);
            theme::label(ui, tr("Vì sao nên làm", "Why"), theme::semi(13.5), p.text);
            theme::label(ui, &teller.why(o), theme::regular(13.0), p.text2);
            ui.add_space(6.0);
            theme::label(ui, tr("Cách làm", "How"), theme::semi(13.5), p.text);
            tools::numbered(ui, &teller.steps(o));
            ui.add_space(4.0);
            let title = tr("Phần mềm dựa vào đâu", "What the app has seen");
            theme::label(ui, title, theme::semi(13.5), p.text);
            let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
            frame.inner_margin(Margin::symmetric(14, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 0.0;
                for (name, value) in teller.facts(o) {
                    tools::known_line(ui, name, &value);
                }
            });
        });
        let place = place(teller, o, self.settings.site);
        let mut then = None;
        theme::at(ui, bar.shrink2(vec2(16.0, 14.0)), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let label = tr("Không áp dụng ở đây", "Does not apply here");
                if ui.add(theme::button(Kind::Secondary, label)).clicked() {
                    self.dialog =
                        Some(Dialog::LeaveOut { check: o.check, reason: String::new() });
                }
                if let Some((label, icon, goal)) = place {
                    if ui.add(theme::button(Kind::Soft, label).icon(icon)).clicked() {
                        then = Some(goal);
                    }
                }
            });
        });
        if let Some(then) = then {
            self.attempt(then);
        }
    }
}

fn list(
    ui: &mut Ui,
    state: &mut AssessUi,
    card: Rect,
    teller: &Teller,
    (last, all, chosen): (&Assessment, &[Task], Check),
) {
    let p = pal();
    let card = card.shrink2(vec2(0.0, 1.0)).with_max_y(card.bottom() - theme::TABLE_FOOT);
    theme::at(ui, card, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let area = ScrollArea::vertical().id_salt("tasks").auto_shrink([false, false]);
        area.show(ui, |ui| {
            for urgency in [Urgency::Now, Urgency::Planned, Urgency::Someday] {
                let mine: Vec<&Task> = all.iter().filter(|t| t.urgency == urgency).collect();
                if mine.is_empty() {
                    continue;
                }
                let size = vec2(ui.available_width(), HEAD_H);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let is_first = urgency == all[0].urgency;
                let round = if is_first { 13 } else { 0 };
                let round = CornerRadius { nw: round, ne: round, sw: 0, se: 0 };
                ui.painter().rect_filled(rect, round, p.subtle);
                let at = rect.left_center() + vec2(18.0, 0.0);
                let name = urgency_name(urgency);
                let done =
                    theme::text(ui.painter(), at, 220.0, name, theme::semi(13.0), p.text);
                let points: u32 = mine.iter().map(|t| t.gain).sum();
                let text = trf!(
                    "{}, {} điểm",
                    "{}, {} points",
                    count(mine.len(), "việc", "task", "tasks"),
                    points
                );
                let at = at + vec2(done.width() + 10.0, 0.0);
                theme::text(ui.painter(), at, 200.0, &text, theme::regular(12.5), p.text2);
                for task in mine {
                    let Some(o) = last.outcome(task.check) else { continue };
                    if row(ui, teller, task, o, task.check == chosen) {
                        state.task = Some(task.check);
                    }
                }
            }
        });
    });
}

fn row(ui: &mut Ui, teller: &Teller, task: &Task, o: &Outcome, on: bool) -> bool {
    let p = pal();
    let size = vec2(ui.available_width(), ROW_H);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let hit = ui.interact(rect, ui.id().with(("task", task.check)), Sense::click());
    let fill = match on {
        true => p.accent_soft,
        false if hit.hovered() => p.subtle,
        false => p.surface,
    };
    ui.painter().rect_filled(rect, CornerRadius::ZERO, fill);
    let edge = Stroke::new(1.0_f32, p.border_soft);
    ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, edge);
    let tile = Rect::from_center_size(rect.left_center() + vec2(34.0, 0.0), vec2(32.0, 32.0));
    let look = match task.urgency {
        Urgency::Someday => (p.accent_soft, p.accent),
        urgency => tone(urgency).colors(),
    };
    theme::icon_tile(ui.painter(), tile, advice::icon(task.check), look);
    let right = rect.right_center() - vec2(18.0, 0.0);
    let gain = format!("+{}", task.gain);
    tools::right_text(ui, right, &gain, theme::mono(13.0), Tone::Good.colors().1);
    let at = right - vec2(42.0, 0.0);
    tools::right_text(ui, at, &advice::effort_text(o), theme::regular(12.5), p.text2);
    let at = rect.left_center() + vec2(62.0, -9.0);
    let room = right.x - 122.0 - at.x;
    let title = teller.title(o);
    let done = theme::text(ui.painter(), at, room, &title, theme::semi(13.5), p.text);
    let at = at + vec2(0.0, 18.0);
    let group = advice::group_name(task.check.group());
    theme::text(ui.painter(), at, room, group, theme::regular(12.5), p.text2);
    let hit = if done.width() > room - 14.0 { hit.on_hover_text(&title) } else { hit };
    hit.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
