//! The questions of the Assessment screen.

use super::run::{day_text, Now, Part, SOON};
use crate::advice;
use crate::app::{App, Dialog, Then};
use crate::i18n::{now, tr};
use crate::network::presence;
use crate::screens::dialogs::{action, actions, field, modal, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::profiles::Goal;
use crate::screens::scan::hint_box;
use crate::screens::security::asks::{boxed, topic};
use crate::screens::security::file::progress_bar;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::assess::{Check, Group, Level};
use bsip_core::site::Presence;
use eframe::egui::{self, vec2, Sense, Stroke, Ui};

const DAY: i64 = 86_400;

/// What the user wants to have measured again before the site is judged.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wish {
    pub scan: bool,
    pub security: bool,
    pub servers: bool,
    pub speed: bool,
    /// The owner of the network agrees. Asked every time.
    pub allowed: bool,
}

impl Wish {
    pub fn is_empty(&self) -> bool {
        !(self.scan || self.security || self.servers || self.speed)
    }
}

impl App {
    /// Nothing can be measured while this computer is in another network.
    pub(super) fn is_elsewhere(&self) -> bool {
        let Some(all) = &self.connections else { return false };
        let here = self.site().map(|s| presence(s, all));
        all.is_empty() || here == Some(Presence::Elsewhere)
    }

    /// Opens the question what to measure again. What is old is ticked.
    pub fn ask_assessment(&mut self) {
        if self.assessing.is_some() {
            self.dialog = Some(Dialog::Assessing);
            return;
        }
        let now = now();
        let old = |time: Option<i64>, days: i64| time.is_none_or(|t| now - t > days * DAY);
        let rating = &self.data.rating;
        let wish = match self.is_elsewhere() {
            true => Wish::default(),
            false => Wish {
                scan: old(self.last_scan(), 1),
                security: old(self.data.shield.time(), 7),
                servers: old(rating.line.searched, 1),
                speed: old(rating.internet().map(|m| m.time), 7),
                allowed: false,
            },
        };
        self.dialog = Some(Dialog::Assess(wish));
    }

    /// Whether there are profiles, and whether they are open.
    pub(super) fn profiles_now(&self) -> (bool, bool) {
        let book = self.book.lock();
        (book.exists, book.open.is_some())
    }
}

/// `Lần cuối 14:05 hôm nay, còn mới`
fn last_text(time: Option<i64>, days: i64, never: &str) -> String {
    match time {
        None => never.into(),
        Some(time) if now() - time > days * DAY => {
            trf!("Lần cuối {}", "Last {}", day_text(time))
        }
        Some(time) => trf!("Lần cuối {}, còn mới", "Last {}, still new", day_text(time)),
    }
}

pub fn begin(app: &mut App, ctx: &egui::Context, wish: &mut Wish) -> bool {
    let mut answer = None;
    let away = app.is_elsewhere();
    let (exists, open) = app.profiles_now();
    let locked = exists && !open;
    let rating = app.data.rating.clone();
    let busy = app.running.is_some() || app.identifying || app.guarding.is_some();
    if away {
        *wish = Wish { allowed: wish.allowed, ..Wish::default() };
    }
    let closed = modal(ctx, "assess", |ui| {
        let about = trf!(
            "{}. Dùng số liệu đã có, mục nào cũ hoặc thiếu thì đo lại.",
            "{}. It uses what is known, and measures again what is old or missing.",
            app.site().map_or("", |s| &s.name)
        );
        head(ui, icons::CHART, violet(), tr("Đánh giá mạng", "Assess the network"), &about);
        named(ui, tr("Đo lại trước khi chấm", "Measure before counting"), |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            let never = tr("Chưa làm lần nào", "Never done");
            let about = last_text(app.last_scan(), 1, never);
            topic(ui, &mut wish.scan, !away, Part::Scan.name(), &about);
            let about = last_text(app.data.shield.time(), 7, never);
            topic(ui, &mut wish.security, !away, Part::Security.name(), &about);
            let never =
                tr("Chưa làm lần nào, khoảng 10 giây", "Never done, about 10 seconds");
            let about = last_text(rating.line.searched, 1, never);
            topic(ui, &mut wish.servers, !away, Part::Servers.name(), &about);
            let never = tr("Chưa đo lần nào", "Never measured");
            let about = trf!(
                "{}. Đường truyền sẽ bận khoảng 30 giây",
                "{}. The line is busy for about 30 seconds",
                last_text(rating.internet().map(|m| m.time), 7, never)
            );
            topic(ui, &mut wish.speed, !away, Part::Speed.name(), &about);
        });
        if away {
            let text = tr(
                "Máy đang ở mạng khác, nên không đo lại được. Phần mềm chấm bằng số liệu đã có.",
                "This computer is in another network, so nothing can be measured. The points are \
                 counted with what is known.",
            );
            hint_box(ui, Tone::Warning, Some(icons::PLACE), text);
        }
        if locked {
            let text = tr(
                "Hồ sơ đang khoá, nên 4 điểm về hồ sơ sẽ dùng kết quả trước hoặc ghi là chưa đo. \
                 Mở khoá nếu bạn muốn chấm cả phần này.",
                "The profiles are locked, so 4 checks use older results or count as not measured. \
                 Unlock them to have these counted as well.",
            );
            hint_box(ui, Tone::Neutral, Some(icons::LOCK), text);
        }
        let asks = !wish.is_empty();
        if asks {
            let label = tr(
                "Chủ mạng đã cho phép đo và kiểm tra ở đây",
                "The owner of the network allows this",
            );
            theme::check(ui, &mut wish.allowed, label);
        }
        let ready = (!asks || wish.allowed) && !(busy && asks);
        let start = action(Kind::Primary, tr("Bắt đầu", "Start"), true).enabled(ready);
        let cancel = action(Kind::Secondary, tr("Huỷ", "Cancel"), !locked);
        let unlock = tr("Mở khoá hồ sơ", "Unlock the profiles");
        let unlock = action(Kind::Secondary, unlock, false).icon(icons::UNLOCK);
        answer = match locked {
            true => actions(ui, &[cancel, unlock, start]),
            false => actions(ui, &[cancel, start]).map(|i| i * 2),
        };
    });
    match answer {
        Some(1) => app.attempt(Then::Profile(Goal::Site(app.settings.site))),
        Some(2) if wish.speed && !rating.agreed => {
            app.dialog =
                Some(Dialog::Internet { remember: true, then: Some(Box::new(wish.clone())) });
        }
        Some(2) => app.begin_assessing(wish),
        _ => {}
    }
    answer.is_none() && !closed
}

pub fn running(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let Some(run) = &app.assessing else { return false };
    ctx.request_repaint_after(SOON);
    let mut answer = None;
    let closed = modal(ctx, "assessing", |ui| {
        let title = tr("Đang đánh giá mạng", "Assessing the network");
        head(ui, icons::CHART, violet(), title, &app.assessing_text());
        progress_bar(ui, app.assessing_share().0);
        boxed(ui, |ui| {
            for (i, part) in Part::ALL.into_iter().enumerate() {
                let size = vec2(ui.available_width(), 52.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if i > 0 {
                    let line = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(rect.x_range(), rect.top(), line);
                }
                let (state, tone) = match run.now(part) {
                    Now::Kept => (tr("Đã có", "Known"), Tone::Neutral),
                    Now::Waits => (tr("Chưa tới", "Later"), Tone::Neutral),
                    Now::Runs => (tr("Đang làm", "Now"), Tone::Warning),
                    Now::Done => (tr("Xong", "Done"), Tone::Good),
                };
                let width = theme::width_of(ui, state, theme::semi(12.0)) + 26.0;
                let at = rect.right_center() - vec2(width + 14.0, 0.0);
                theme::badge_at(ui.painter(), at, width, state, tone);
                let room = at.x - rect.left() - 28.0;
                let at = rect.left_center() + vec2(14.0, 0.0);
                let up = at - vec2(0.0, 9.0);
                theme::text(ui.painter(), up, room, part.name(), theme::semi(13.0), p.text);
                let low = at + vec2(0.0, 9.0);
                let about = app.part_text(part);
                theme::text(ui.painter(), low, room, &about, theme::regular(12.5), p.text2);
            }
        });
        let text = tr(
            "Dừng lại thì chưa có điểm, nhưng các số đã đo vẫn được giữ.",
            "If you stop it there is no score, but what was measured stays.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Dừng", "Stop"), true).icon(icons::STOP),
                action(Kind::Soft, tr("Ẩn đi", "Hide"), true),
            ],
        );
    });
    if answer == Some(0) {
        app.stop_assessing();
    }
    answer.is_none() && !closed
}

/// How the points are counted.
pub fn points(ctx: &egui::Context) -> bool {
    let p = pal();
    let mut answer = None;
    let closed = modal(ctx, "points", |ui| {
        ui.spacing_mut().item_spacing.y = 14.0;
        let title = tr("Cách tính điểm", "How the points are counted");
        let about = tr(
            "48 điểm kiểm tra trong 6 nhóm, cộng lại thành 100.",
            "48 checks in 6 groups, 100 points together.",
        );
        head(ui, icons::CHART, violet(), title, about);
        boxed(ui, |ui| {
            for (i, group) in Group::ALL.into_iter().enumerate() {
                let size = vec2(ui.available_width(), 36.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                if i > 0 {
                    let line = Stroke::new(1.0_f32, p.border_soft);
                    ui.painter().hline(rect.x_range(), rect.top(), line);
                }
                let at = rect.left_center() + vec2(14.0, 0.0);
                let name = format!("{}, {}", advice::group_name(group), group.points());
                theme::text(ui.painter(), at, 128.0, &name, theme::semi(13.0), p.text);
                let at = at + vec2(136.0, 0.0);
                let room = rect.right() - at.x - 12.0;
                let text = advice::group_about(group);
                theme::text(ui.painter(), at, room, text, theme::regular(12.5), p.text2);
            }
        });
        let rules = [
            tr(
                "Điểm chưa đo thì bỏ ra ngoài, nhóm đó chia theo phần đã đo.",
                "What was not measured is left out, and its group counts the rest.",
            ),
            tr(
                "Rủi ro đã chấp nhận vẫn bị trừ điểm, vì chỗ hở vẫn còn.",
                "Accepted risks still cost points, because they are still open.",
            ),
            tr(
                "Điểm không áp dụng ở đây thì không tính, và báo cáo ghi lý do.",
                "What does not apply here is not counted, and the report tells the reason.",
            ),
        ];
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            rules.into_iter().for_each(|rule| tick(ui, rule));
        });
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            for (level, text) in [
                (Level::Good, tr("Từ 90: ", "From 90: ")),
                (Level::Fair, tr("75 đến 89: ", "75 to 89: ")),
                (Level::Medium, tr("60 đến 74: ", "60 to 74: ")),
                (Level::Poor, tr("Dưới 60: ", "Below 60: ")),
            ] {
                let label = format!("{text}{}", advice::level_name(level));
                theme::badge(ui, &label, super::tone(level));
            }
        });
        let text = tr(
            "Đây là thang của riêng phần mềm này, để so mạng với chính nó theo thời gian. Không \
             phải chứng nhận theo tiêu chuẩn nào.",
            "This scale belongs to this app and compares a network with itself over time. It is no \
             certificate of any standard.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
        answer = actions(ui, &[action(Kind::Secondary, tr("Đóng", "Close"), true)]);
    });
    answer.is_none() && !closed
}

/// A sentence with a green tick.
pub fn tick(ui: &mut Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
        theme::icon(ui.painter(), icons::CHECK, at.center(), 14.0, Tone::Good.colors().1);
        ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), pal().text));
    });
}

pub fn leave_out(
    app: &mut App,
    ctx: &egui::Context,
    check: Check,
    reason: &mut String,
) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "leave-out", |ui| {
        let title = tr("Không áp dụng ở đây", "This does not apply here");
        let about = trf!(
            "{}. Điểm này sẽ không được tính ở {}.",
            "{}. It will not be counted at {}.",
            advice::name(check),
            app.site().map_or("", |s| &s.name)
        );
        head(ui, icons::MINUS, violet(), title, &about);
        let width = ui.available_width();
        let hint = tr(
            "Chỉ có 1 camera, không nối ra internet",
            "There is one camera without the internet",
        );
        field(ui, tr("Lý do", "Reason"), reason, hint, width, false);
        let text = tr(
            "Báo cáo ghi điểm này là không áp dụng, kèm lý do của bạn. Bạn bật lại được trong mục \
             Điểm kiểm tra.",
            "The report says that it does not apply, with your reason. You can take it back in the \
             list of the checks.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::FILE), text);
        let ready = !reason.trim().is_empty();
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Bỏ điểm này", "Leave it out"), true).enabled(ready),
            ],
        );
    });
    if answer == Some(1) {
        app.worker.leave_out(app.settings.site, check, Some(reason.trim().to_string()));
        app.assess_ui.task = None;
        let text = tr("Đã bỏ điểm này và tính lại.", "Left out and counted again.");
        app.toast(text, Tone::Good);
    }
    answer.is_none() && !closed
}

