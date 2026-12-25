//! What has to be done, and what the user lives with.

use super::{View, DAY};
use crate::app::{App, Then};
use crate::i18n::{count, date, now, tr};
use crate::icons;
use crate::shield::{self, Shield};
use crate::theme::{self, pal, Kind, Tone};
use crate::{issues, trf, words};
use bsip_core::security::judge::{Danger, Issue, Level};
use eframe::egui::{self, pos2, vec2, CornerRadius, Rect, ScrollArea, Sense, Stroke, Ui};

const ROW: f32 = 57.0;

/// The kind that all have in common.
fn common<T: PartialEq>(mut all: impl Iterator<Item = Option<T>>) -> Option<T> {
    let first = all.next()??;
    all.all(|k| k.as_ref() == Some(&first)).then_some(first)
}

impl App {
    /// A title that says as much as is true for all of these.
    pub(super) fn issue_title(&self, shield: &Shield, issue: Issue, all: &[&Danger]) -> String {
        let service = |d: &&Danger| {
            let mut told = shield.told.iter();
            let told = told.find(|t| (t.device, t.service.port) == (d.device, d.port));
            told.map(|t| t.service.kind)
        };
        let device = |d: &&Danger| self.data.infra.known(d.device).and_then(|k| k.kind);
        let (service, device) = (common(all.iter().map(service)), common(all.iter().map(device)));
        issues::title_for(issue, service, device)
    }

    /// Which devices, and what about them.
    pub(super) fn issue_line(&self, issue: Issue, all: &[&Danger]) -> String {
        let infra = &self.data.infra;
        let devices = shield::devices(all);
        if issue == Issue::Certificate && devices.len() <= 3 {
            let one = |device: &i64| {
                let ends = all.iter().filter(|d| d.device == *device).filter_map(|d| d.until());
                let end = ends.min().map(|t| issues::end_text(t, now())).unwrap_or_default();
                format!("{} {end}.", infra.device_name(*device))
            };
            return devices.iter().map(one).collect::<Vec<_>>().join(" ");
        }
        let names: Vec<_> = devices.iter().map(|d| infra.device_name(*d)).collect();
        format!("{}. {}", words::list(&names), issues::sentence(issue))
    }

    pub(super) fn security_list(&mut self, ui: &mut Ui, shield: &Shield) {
        let p = pal();
        let mut rest = ui.max_rect();
        self.security_head(ui, shield, &mut rest);
        let now = now();
        let open = shield.open(now);
        let accepted = shield.in_force(now);

        let sums = super::line(&mut rest, 76.0, 14.0);
        theme::card_at(ui.painter(), sums);
        let of = |level| shield::count(&open, level);
        let cells = [
            (
                of(Level::High),
                issues::level_name(Level::High),
                tr("nên xử lý ngay", "to repair at once"),
                Tone::Bad.colors().1,
            ),
            (
                of(Level::Warning),
                issues::level_name(Level::Warning),
                tr("nên có kế hoạch sửa", "to plan a repair"),
                Tone::Warning.colors().1,
            ),
            (
                of(Level::Advice),
                issues::level_name(Level::Advice),
                tr("làm khi thuận tiện", "when it suits"),
                p.text,
            ),
            (
                accepted.len(),
                tr("Đã chấp nhận", "Accepted"),
                tr("xem lại sau ngày đã hẹn", "to look at again later"),
                p.text2,
            ),
        ];
        let width = sums.width() / 4.0;
        for (i, (number, name, about, color)) in cells.into_iter().enumerate() {
            let cell = Rect::from_min_size(
                sums.min + vec2(i as f32 * width, 0.0),
                vec2(width, sums.height()),
            );
            if i > 0 {
                let line = Stroke::new(1.0_f32, p.border_soft);
                ui.painter().vline(cell.left(), cell.y_range().shrink(1.0), line);
            }
            // The last one can be opened, because nothing else on the screen shows it.
            if i == 3 && number > 0 {
                let hit = ui.interact(cell, ui.id().with("accepted"), Sense::click());
                let hit = hit.on_hover_cursor(egui::CursorIcon::PointingHand);
                if hit.hovered() || self.security_ui.accepted {
                    let round = CornerRadius { nw: 0, ne: 12, sw: 0, se: 12 };
                    ui.painter().rect_filled(cell.shrink(1.0), round, p.hover);
                }
                if hit.clicked() {
                    self.security_ui.accepted = !self.security_ui.accepted;
                }
            }
            let number = number.to_string();
            // A nought is no reason for a colour.
            let color = if number == "0" { p.text3 } else { color };
            let at = cell.left_center() + vec2(20.0, 0.0);
            let done = theme::text(ui.painter(), at, 80.0, &number, theme::bold(25.0), color);
            let at = pos2(done.right() + 12.0, cell.center().y);
            let room = cell.right() - at.x - 8.0;
            let up = at - vec2(0.0, 10.0);
            theme::text(ui.painter(), up, room, name, theme::semi(13.5), p.text);
            let low = at + vec2(0.0, 10.0);
            theme::text(ui.painter(), low, room, about, theme::regular(12.5), p.text2);
        }
        if self.security_ui.accepted && !accepted.is_empty() {
            return self.accepted_list(ui, shield, rest);
        }

        let inner = theme::card_at(ui.painter(), rest);
        let (head, body) = inner.split_top_bottom_at_y(inner.top() + 46.0);
        let at = head.left_center() + vec2(18.0, 0.0);
        let title = tr("Cần xử lý", "To do");
        let done = theme::text(ui.painter(), at, 200.0, title, theme::semi(14.5), p.text);
        let own = tr(
            "Phần mềm chỉ báo. Việc sửa trên thiết bị do bạn làm.",
            "The app only tells. The repair is up to you.",
        );
        let own_w = theme::width_of(ui, own, theme::regular(12.5)) + 2.0;
        let x = head.right() - 18.0 - own_w;
        let since = since(shield, now);
        let room = x - done.right() - 24.0;
        let at = pos2(done.right() + 10.0, at.y);
        theme::text(ui.painter(), at, room, &since, theme::regular(12.5), p.text2);
        if room > 60.0 {
            let at = pos2(x, at.y);
            theme::text(ui.painter(), at, own_w, own, theme::regular(12.5), p.text2);
        }
        ui.painter().hline(body.x_range(), body.top(), Stroke::new(1.0_f32, p.border_soft));
        if open.is_empty() {
            let look = (icons::CHECK, Tone::Good.colors());
            let texts = (
                tr("Không thấy vấn đề nào", "Nothing was found"),
                tr(
                    "Trong những gì phần mềm đọc được, không có gì cần sửa. Phần mềm không thử mật \
                     khẩu, nên hãy tự chắc rằng không còn mật khẩu mặc định.",
                    "There is nothing to repair in what the app could read. It never tries \
                     passwords, so make sure yourself that no default password is left.",
                ),
            );
            crate::screens::empty(ui, body, Some(look), texts, None);
            return;
        }
        let mut chosen = None;
        rows(ui, body, open.iter().collect::<Vec<_>>().as_slice(), |ui, rect, (issue, all)| {
            let level = issue.level();
            let title = self.issue_title(shield, **issue, all);
            let new = all.iter().any(|d| shield.is_new(d));
            let text = self.issue_line(**issue, all);
            let devices = shield::devices(all).len();
            let look = (issues::icon(**issue), issues::tone(level));
            let badge = (issues::level_name(level), issues::tone(level));
            let right = count(devices, "thiết bị", "device", "devices");
            let button = tr("Xem", "Show");
            if row(ui, rect, look, (&title, new, &text), (&right, Some(badge)), button) {
                chosen = Some(**issue);
            }
        });
        if let Some(issue) = chosen {
            self.attempt(Then::Shield(View::Issue(issue)));
        }
    }

    fn accepted_list(&mut self, ui: &mut Ui, shield: &Shield, rect: Rect) {
        let p = pal();
        let now = now();
        let inner = theme::card_at(ui.painter(), rect);
        let (head, body) = inner.split_top_bottom_at_y(inner.top() + 46.0);
        let at = head.left_center() + vec2(18.0, 0.0);
        let title = tr("Đã chấp nhận", "Accepted");
        theme::text(ui.painter(), at, 300.0, title, theme::semi(14.5), p.text);
        let mut back = false;
        theme::at_right(ui, head.shrink2(vec2(18.0, 0.0)), |ui| {
            let label = tr("Về danh sách cần xử lý", "Back to what is to do");
            back = ui.add(theme::button(Kind::Soft, label)).clicked();
        });
        ui.painter().hline(body.x_range(), body.top(), Stroke::new(1.0_f32, p.border_soft));
        let mut end = None;
        rows(ui, body, &shield.in_force(now), |ui, rect, a| {
            let name = self.data.infra.device_name(a.device);
            let title = format!("{}, {name}", issues::title(a.issue));
            let reason = match a.reason.as_str() {
                "" => tr("Không ghi lý do", "No reason was written"),
                reason => reason,
            };
            let text = trf!(
                "{}. Chấp nhận ngày {}.",
                "{}. Accepted on {}.",
                reason.trim_end_matches('.'),
                date(a.created)
            );
            let days = (a.until - now).div_euclid(DAY).max(0);
            let right = trf!("tới {}", "until {}", date(a.until));
            let look = (icons::PAUSE, Tone::Neutral);
            let soon = (days < 14).then_some((tr("Sắp tới hẹn", "Soon"), Tone::Warning));
            if row(ui, rect, look, (&title, false, &text), (&right, soon), tr("Bỏ", "Undo")) {
                end = Some(a.id);
            }
        });
        if back {
            self.security_ui.accepted = false;
        }
        if let Some(id) = end {
            self.worker.unaccept(self.settings.site, id);
            let text = tr(
                "Đã bỏ chấp nhận. Vấn đề hiện lại trong danh sách.",
                "It is back in the list of what is to do.",
            );
            self.toast(text, Tone::Neutral);
        }
    }
}

/// `2 mới và 1 đã hết so với lần kiểm tra 18/12/2026`
fn since(shield: &Shield, now: i64) -> String {
    let [_, before, ..] = shield.checks.as_slice() else { return String::new() };
    let open = shield.open(now);
    let new = |all: &Vec<&Danger>| {
        let new: Vec<_> = all.iter().filter(|d| shield.is_new(d)).copied().collect();
        shield::devices(&new).len()
    };
    let (new, gone) = (open.values().map(new).sum::<usize>(), shield.gone());
    let day = date(before.started);
    match (new, gone) {
        (0, 0) => trf!("Không đổi so với lần kiểm tra {}", "As in the check on {}", day),
        (n, 0) => trf!("{} mới so với lần kiểm tra {}", "{} new since the check on {}", n, day),
        (0, g) => trf!("{} đã hết so với lần kiểm tra {}", "{} gone since the check on {}", g, day),
        (n, g) => trf!(
            "{} mới và {} đã hết so với lần kiểm tra {}",
            "{} new and {} gone since the check on {}",
            n,
            g,
            day
        ),
    }
}

/// Paints the rows of a list that can be seen.
fn rows<T>(ui: &mut Ui, body: Rect, all: &[T], mut one: impl FnMut(&mut Ui, Rect, &T)) {
    let body = body.with_max_y(body.bottom() - theme::TABLE_FOOT);
    theme::at(ui, body, |ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
        let area = ScrollArea::vertical().id_salt("dangers").auto_shrink([false, false]);
        area.show_rows(ui, ROW, all.len(), |ui, range| {
            for i in range {
                let size = vec2(ui.available_width(), ROW);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                ui.push_id(i, |ui| one(ui, rect, &all[i]));
                let line = Stroke::new(1.0_f32, pal().border_soft);
                ui.painter().hline(rect.x_range(), rect.bottom() - 0.5, line);
            }
        });
    });
}

/// One line of the list. True when it is clicked, or its button.
fn row(
    ui: &mut Ui,
    rect: Rect,
    (icon, tone): (icons::Icon, Tone),
    (title, new, text): (&str, bool, &str),
    (right, badge): (&str, Option<(&str, Tone)>),
    button: &str,
) -> bool {
    let p = pal();
    let hit = ui.interact(rect, ui.id().with("row"), Sense::click());
    if hit.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.subtle);
    }
    let tile = Rect::from_center_size(rect.left_center() + vec2(35.0, 0.0), vec2(34.0, 34.0));
    let colors = match tone {
        Tone::Neutral => (p.accent_soft, p.accent_dark),
        tone => tone.colors(),
    };
    theme::icon_tile(ui.painter(), tile, icon, colors);
    let mut clicked = hit.clicked();
    let place = Rect::from_min_max(
        pos2(rect.right() - 90.0, rect.top()),
        pos2(rect.right() - 18.0, rect.bottom()),
    );
    theme::at_right(ui, place, |ui| {
        clicked |= ui.add(theme::button(Kind::Secondary, button).width(72.0)).clicked();
    });
    let badge_x = place.left() - 14.0 - 116.0;
    if let Some((label, tone)) = badge {
        theme::badge_at(ui.painter(), pos2(badge_x, rect.center().y), 116.0, label, tone);
    }
    let right_w = theme::width_of(ui, right, theme::regular(13.0)).max(78.0) + 2.0;
    let x = badge_x - 14.0 - right_w;
    let at = pos2(x, rect.center().y);
    theme::text(ui.painter(), at, right_w, right, theme::regular(13.0), p.text2);
    let at = tile.right_center() + vec2(14.0, -10.0);
    let room = x - at.x - 14.0;
    let fresh = tr("Mới", "New");
    let fresh_w = if new { theme::width_of(ui, fresh, theme::semi(12.5)) + 10.0 } else { 0.0 };
    let done =
        theme::text(ui.painter(), at, room - fresh_w, title, theme::semi(13.5), p.text);
    if new {
        let at = pos2(done.right() + 8.0, at.y);
        theme::text(ui.painter(), at, fresh_w, fresh, theme::semi(12.5), p.accent_dark);
    }
    let at = tile.right_center() + vec2(14.0, 10.0);
    let done = theme::text(ui.painter(), at, room, text, theme::regular(12.5), p.text2);
    if done.width() > room - 14.0 {
        hit.on_hover_text(text);
    }
    clicked
}
