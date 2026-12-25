//! The questions about monitoring.

use super::history::day_name;
use super::setup::{clock_text, every_text, how_name, read_clock, LAST_MINUTE};
use crate::app::App;
use crate::i18n::{local_seconds, moment, now, tr};
use crate::icons::{self, Icon};
use crate::screens::about::kind_icon;
use crate::screens::dialogs::{action, actions, field, modal, problem, say, violet};
use crate::screens::profiles::parts::secret_field;
use crate::screens::scan::hint_box;
use crate::screens::sites::range_text;
use crate::service::control::Status;
use crate::service::telegram::{is_receiver, is_token};
use crate::service::watch::SendError;
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::trf;
use bsip_core::monitor::schedule::{How, Repeat, Schedule};
use bsip_core::monitor::{Hours, MAX_WATCHED};
use bsip_core::profile::Secret;
use eframe::egui::{
    self, vec2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, StrokeKind, Ui,
};
use zeroize::Zeroizing;

/// The devices that are chosen in the dialog.
#[derive(Default)]
pub struct Choice {
    chosen: Vec<(i64, Hours)>,
    search: String,
    /// Those that were chosen when the list was last put together, so that a line that is
    /// unticked does not jump away.
    only: Option<Vec<i64>>,
}

impl Choice {
    pub fn of(watched: &[(i64, Hours)]) -> Self {
        let only = (!watched.is_empty()).then(|| watched.iter().map(|(id, _)| *id).collect());
        Self { chosen: watched.to_vec(), search: String::new(), only }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Rhythm {
    Often,
    Daily,
    Weekly,
}

/// A schedule as it is typed.
pub struct Plan {
    id: i64,
    on: bool,
    how: How,
    range: String,
    rhythm: Rhythm,
    every: u16,
    from: String,
    to: String,
    days: u8,
    at: String,
    day: u8,
}

impl Default for Plan {
    fn default() -> Self {
        Self {
            id: 0,
            on: true,
            how: How::Find,
            range: String::new(),
            rhythm: Rhythm::Often,
            every: 30,
            from: "07:00".into(),
            to: "19:00".into(),
            days: 0b011_1111,
            at: "18:00".into(),
            day: 6,
        }
    }
}

impl Plan {
    pub fn of(s: &Schedule) -> Self {
        let (id, on, how, range) = (s.id, s.on, s.how, s.range.clone());
        let plan = Self { id, on, how, range, ..Self::default() };
        match s.repeat {
            Repeat::Often { every, from, to, days } => {
                let (from, to) = (clock_text(from), clock_text(to));
                Self { rhythm: Rhythm::Often, every, from, to, days, ..plan }
            }
            Repeat::Daily { at } => Self { rhythm: Rhythm::Daily, at: clock_text(at), ..plan },
            Repeat::Weekly { day, at } => {
                Self { rhythm: Rhythm::Weekly, day, at: clock_text(at), ..plan }
            }
        }
    }

    fn read(&self) -> Result<Schedule, &'static str> {
        let time = |text: &str| {
            read_clock(text).ok_or(tr("Giờ cần dạng 07:00.", "Times look like 07:00."))
        };
        let repeat = match self.rhythm {
            Rhythm::Often => {
                let (from, to) = (time(&self.from)?, time(&self.to)?.min(LAST_MINUTE));
                if from > to {
                    return Err(tr(
                        "Giờ bắt đầu phải trước giờ kết thúc.",
                        "The start has to be before the end.",
                    ));
                }
                if self.days == 0 {
                    return Err(tr("Chọn ít nhất một ngày.", "Choose at least one day."));
                }
                Repeat::Often { every: self.every, from, to, days: self.days }
            }
            Rhythm::Daily => Repeat::Daily { at: time(&self.at)? },
            Rhythm::Weekly => Repeat::Weekly { day: self.day, at: time(&self.at)? },
        };
        let (id, on, how, range) = (self.id, self.on, self.how, self.range.clone());
        Ok(Schedule { id, on, how, range, repeat })
    }
}

/// Messages with Telegram, as they are typed.
pub struct Bot {
    on: bool,
    /// Empty when the saved one stays.
    token: Secret,
    to: String,
    types: bool,
    /// The receiver of the message that is on its way.
    testing: Option<String>,
    answer: Option<Result<(), SendError>>,
    /// A receiver that is known to work, or was saved before.
    known: String,
}

impl Bot {
    pub fn of(s: &crate::settings::Settings) -> Self {
        Self {
            on: s.telegram,
            token: Secret::default(),
            to: s.telegram_to.clone(),
            types: s.telegram_types,
            testing: None,
            answer: None,
            known: s.telegram_to.clone(),
        }
    }

    /// The end of a test, with the receiver that works.
    pub fn told(&mut self, answer: Result<String, SendError>) {
        let asked = self.testing.take();
        self.answer = Some(answer.map(|to| {
            // The user may have typed another one meanwhile.
            if asked.as_deref() == Some(self.to.trim()) {
                self.to = to.clone();
            }
            self.known = to;
        }));
    }

    /// The name of a person has to become a number first, and only a test finds it.
    fn needs_test(&self) -> bool {
        let to = self.to.trim();
        self.on && to.starts_with('@') && is_receiver(to) && to != self.known
    }
}

/// What to do about a "no" of Telegram.
fn refusal(why: &str) -> String {
    let has = |text: &str| why.to_lowercase().contains(text);
    match () {
        _ if has("chat not found") || has("initiate conversation") => tr(
            "Telegram chưa cho bot nhắn tới người nhận này. Người đó cần mở bot trong Telegram, \
             bấm Start hoặc gửi một tin bất kỳ, rồi bạn bấm Gửi thử lại trong 24 giờ. Nếu là \
             nhóm, hãy thêm bot vào nhóm.",
            "Telegram does not let the bot write to this receiver yet. They have to open the bot \
             in Telegram and press Start or send it any message; then press Test again within \
             24 hours. For a group, add the bot to it.",
        )
        .into(),
        _ if has("blocked by the user") => {
            tr("Người nhận đã chặn bot.", "The receiver has blocked the bot.").into()
        }
        _ if has("unauthorized") => tr(
            "Mã của bot không đúng hoặc đã bị thu hồi. Hãy lấy lại từ @BotFather.",
            "The token is wrong or no longer valid. Get it again from @BotFather.",
        )
        .into(),
        _ => trf!("Telegram từ chối: {}", "Telegram refused: {}", why),
    }
}

/// An icon with a title and a line of explanation.
pub fn point(ui: &mut Ui, icon: Icon, title: &str, text: &str) {
    let p = pal();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (at, _) = ui.allocate_exact_size(vec2(28.0, 20.0), Sense::hover());
        let at = at.left_center() + vec2(8.0, 0.0);
        theme::icon(ui.painter(), icon, at, 16.0, p.accent);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            theme::label(ui, title, theme::semi(13.5), p.text);
            theme::label(ui, text, theme::regular(13.0), p.text2);
        });
    });
}

/// A title with a line below it.
pub(in crate::screens) fn head(
    ui: &mut Ui,
    icon: Icon,
    colors: (Color32, Color32),
    title: &str,
    about: &str,
) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        theme::icon_tile(ui.painter(), tile, icon, colors);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 3.0;
            theme::label(ui, title, theme::semi(16.5), pal().text);
            theme::label(ui, about, theme::regular(13.0), pal().text2);
        });
    });
}

pub(in crate::screens) fn named(ui: &mut Ui, label: &str, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, label);
        add(ui);
    });
}

pub fn turn_on(app: &mut App, ctx: &egui::Context, site: &mut i64, allowed: &mut bool) -> bool {
    let p = pal();
    let mut answer = None;
    // With the service already there nothing is installed.
    let installed = app.service.status != Status::NotInstalled;
    let closed = modal(ctx, "turn-on", |ui| {
        let about = match installed {
            true => tr(
                "Dịch vụ nền đã có trên máy này, chỉ cần thêm địa điểm.",
                "The service is already on this computer.",
            ),
            false => tr(
                "Cài một dịch vụ nền của Windows trên máy này.",
                "Puts a service of Windows on this computer.",
            ),
        };
        head(ui, icons::GAUGE, violet(), tr("Bật giám sát", "Turn on monitoring"), about);
        named(ui, tr("Địa điểm", "Site"), |ui| {
            let name = |s: &bsip_core::site::Site| {
                let ranges = range_text(s);
                (s.id, if ranges.is_empty() { s.name.clone() } else {
                    format!("{}, {ranges}", s.name)
                })
            };
            let items: Vec<(i64, String)> = app.sites.iter().map(name).collect();
            let width = ui.available_width();
            if let Some(id) = theme::select(ui, "watched-site", width, *site, &items) {
                *site = id;
                *allowed = false;
            }
        });
        if !installed {
            ui.spacing_mut().item_spacing.y = 12.0;
            point(
                ui,
                icons::POWER,
                tr("Tự chạy cùng Windows", "Starts with Windows"),
                tr(
                    "Chạy cả khi chưa ai đăng nhập. Máy ngủ hoặc tắt thì không đo được.",
                    "Also before anybody signs in. Nothing is measured while the computer sleeps.",
                ),
            );
            let home = r"C:\ProgramData\BS IP Scanner";
            point(
                ui,
                icons::FILE,
                tr("Dữ liệu quét chuyển vào thư mục chung của máy", "The data moves"),
                &trf!(
                    "{}. Chỉ bạn, dịch vụ và quản trị viên của máy mở được.",
                    "To {}. Only you, the service and administrators can open it.",
                    home
                ),
            );
            point(
                ui,
                icons::LOCK,
                tr("Hồ sơ khách hàng vẫn mã hoá", "Customer profiles stay encrypted"),
                tr(
                    "Dịch vụ không có mật khẩu chính nên không đọc được hồ sơ.",
                    "The service has no master password and cannot read them.",
                ),
            );
            ui.spacing_mut().item_spacing.y = 16.0;
        }
        let text = tr(
            "Tôi được phép quét và theo dõi mạng này",
            "I am allowed to scan and watch this network",
        );
        theme::check(ui, allowed, text);
        if !installed {
            let frame = Frame::new().fill(p.accent_soft).corner_radius(CornerRadius::same(10));
            frame.inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_top(|ui| {
                    let (at, _) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::hover());
                    let at = at.left_center() + vec2(8.0, 0.0);
                    theme::icon(ui.painter(), icons::SHIELD, at, 16.0, p.accent_dark);
                    let text = tr(
                        "Tiếp theo, Windows hỏi quyền quản trị. Chỉ cần một lần, để cài dịch vụ.",
                        "Next, Windows asks for administrator rights. Only once, for the service.",
                    );
                    ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), p.accent_dark));
                });
            });
        }
        if app.running.is_some() {
            hint_box(ui, Tone::Warning, Some(icons::WARNING), tr(
                "Đang quét. Hãy bật khi quét xong.",
                "A scan is running. Turn it on when it is done.",
            ));
        }
        let ready = *allowed && !app.switching && app.running.is_none();
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Bật giám sát", "Turn on"), true).enabled(ready),
            ],
        );
    });
    if answer == Some(1) {
        app.switching = true;
        // What the user just set has to be in the data before it moves.
        app.worker.turn_on(*site);
        if *site != app.settings.site {
            app.open_site(*site);
        }
        app.go(crate::app::Screen::Monitor);
    }
    answer.is_none() && !closed
}

/// `31 MB`, `0,4 MB`
fn size_text(bytes: u64) -> String {
    let mb = bytes as f32 / 1_048_576.0;
    match mb {
        ..0.1 => tr("dưới 0,1 MB", "below 0.1 MB").into(),
        ..10.0 => format!("{} MB", crate::i18n::decimal(mb)),
        _ => format!("{mb:.0} MB"),
    }
}

pub fn turn_off(
    app: &mut App,
    ctx: &egui::Context,
    only: &mut Option<i64>,
    delete: &mut bool,
) -> bool {
    let mut answer = None;
    let on: Vec<(i64, String)> = app
        .sites
        .iter()
        .filter(|s| app.service.on.contains(&s.id))
        .map(|s| (s.id, s.name.clone()))
        .collect();
    let closed = modal(ctx, "turn-off", |ui| {
        let title = tr("Tắt giám sát?", "Turn off monitoring?");
        let about = match only.and_then(|id| on.iter().find(|(s, _)| *s == id)) {
            Some((_, name)) => trf!(
                "{} không còn được theo dõi. Các địa điểm khác vẫn chạy.",
                "{} is not watched any more. The other sites stay as they are.",
                name
            ),
            None => tr(
                "Dịch vụ nền được gỡ khỏi Windows. Phần mềm trở lại chỉ quét khi bạn bấm Quét.",
                "The service is taken out of Windows. The app scans only when you press Scan.",
            )
            .into(),
        };
        head(ui, icons::POWER, Tone::Warning.colors(), title, &about);
        if on.len() > 1 {
            named(ui, tr("Địa điểm", "Site"), |ui| {
                let mut items = vec![(None, tr("Tất cả địa điểm", "All sites").to_string())];
                items.extend(on.iter().map(|(id, name)| (Some(*id), name.clone())));
                let width = ui.available_width();
                if let Some(site) = theme::select(ui, "off-site", width, *only, &items) {
                    *only = site;
                }
            });
        }
        say(
            ui,
            tr(
                "Thiết bị, lịch quét và lịch sử kết nối vẫn được giữ. Bật lại lúc nào cũng được.",
                "Devices, scans and the history are kept. You can turn it on again at any time.",
            ),
        );
        if only.is_none() {
            let size = app.monitor_ui.size.map(size_text);
            let label = match size {
                Some(size) => trf!(
                    "Xoá luôn lịch sử kết nối ({})",
                    "Delete the connection history as well ({})",
                    size
                ),
                None => tr("Xoá luôn lịch sử kết nối", "Delete the connection history as well")
                    .into(),
            };
            theme::check(ui, delete, &label);
            let text = tr(
                "Windows sẽ hỏi quyền quản trị. Chỉ muốn nghỉ một lúc thì dùng Tạm dừng, không \
                 cần quyền này.",
                "Windows asks for administrator rights. For a break use Pause, which needs none.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
        }
        let ready = !app.switching;
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Danger, tr("Tắt giám sát", "Turn off"), true).enabled(ready),
            ],
        );
    });
    if answer == Some(1) {
        app.switching = true;
        app.worker.turn_off(*only, *delete && only.is_none());
    }
    answer.is_none() && !closed
}

pub fn watched(app: &mut App, ctx: &egui::Context, choice: &mut Choice) -> bool {
    let p = pal();
    let mut answer = None;
    // A device that was deleted cannot be seen, so it cannot stay either.
    choice.chosen.retain(|(id, _)| app.data.devices.iter().any(|d| d.id == *id));
    let closed = modal(ctx, "watched", |ui| {
        let count = choice.chosen.len();
        let about = trf!(
            "Đã chọn {}, tối đa {}. Phần mềm chọn sẵn thiết bị mạng và máy chủ.",
            "{} chosen, {} at most. The app starts with network devices and servers.",
            count,
            MAX_WATCHED
        );
        let title = tr("Chọn thiết bị theo dõi", "Choose what to watch");
        head(ui, icons::DEVICES, violet(), title, &about);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let labels = [tr("Đã chọn", "Chosen"), tr("Tất cả", "All")];
            let counts = [count, app.data.devices.len()];
            let chip_w = |i: usize| {
                let number = counts[i].to_string();
                theme::width_of(ui, labels[i], theme::semi(13.0)).ceil()
                    + theme::width_of(ui, &number, theme::mono(12.0))
                    + 26.0
            };
            let width = ui.available_width() - chip_w(0) - chip_w(1) - 17.0;
            let hint = tr("Tìm IP, tên, hãng", "IP, name or maker");
            ui.add(theme::input(&mut choice.search, hint, width));
            if theme::chip(ui, labels[0], Some(counts[0]), choice.only.is_some()).clicked() {
                choice.only = Some(choice.chosen.iter().map(|(id, _)| *id).collect());
            }
            if theme::chip(ui, labels[1], Some(counts[1]), choice.only.is_none()).clicked() {
                choice.only = None;
            }
        });
        // What the user looks for may be among those that are not chosen.
        let search = choice.search.trim().to_lowercase();
        let rows: Vec<_> = app
            .rows
            .iter()
            .filter_map(|r| Some((r.device?, r)))
            .filter(|(id, r)| match &choice.only {
                _ if !search.is_empty() => r.matches(&search),
                Some(only) => only.contains(id),
                None => true,
            })
            .collect();
        let height = (ctx.screen_rect().height() - 420.0).clamp(130.0, 322.0);
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let edge = Stroke::new(1.0_f32, p.border);
        let column = |title, min, share| Column { title, min, share };
        let columns = [
            column(tr("Thiết bị", "Device"), 170.0, 1.0),
            column(tr("Địa chỉ", "Address"), 110.0, 0.0),
            column(tr("Khi nào", "When"), 144.0, 0.0),
        ];
        let mut change: Option<(i64, Option<Hours>)> = None;
        let paint = |row: &mut theme::RowUi, i: usize| {
            let (id, r) = rows[i];
            let hours = choice.chosen.iter().find(|(d, _)| *d == id).map(|(_, h)| *h);
            let (at, width) = row.cell(0);
            let square = Rect::from_center_size(at + vec2(8.0, 0.0), vec2(28.0, 40.0));
            let mut on = hours.is_some();
            let tick = egui::Id::new(("watch", id));
            if theme::check_at(row.ui, square, tick, &mut on).clicked() {
                change = Some((id, on.then_some(Hours::Always)));
            }
            let icon = kind_icon(r.kind());
            theme::icon(row.ui.painter(), icon, at + vec2(34.0, 0.0), 16.0, p.text2);
            let ip = r.ip.to_string();
            let name = r.name.as_deref().unwrap_or(tr("Chưa có tên", "No name"));
            let at = at + vec2(52.0, 0.0);
            theme::text(row.ui.painter(), at, width - 52.0, name, theme::semi(13.0), p.text);
            row.text(1, &ip, theme::mono(12.5), p.text);
            let (at, width) = row.cell(2);
            let Some(hours) = hours else {
                let text = tr("Không theo dõi", "Not watched");
                return row.text(2, text, theme::regular(12.5), p.text2);
            };
            let place = Rect::from_min_size(at - vec2(0.0, 16.0), vec2(width, 32.0));
            theme::at(row.ui, place, |ui| {
                let items = [
                    (Hours::Always, tr("Cả ngày", "Always").to_string()),
                    (Hours::Work, tr("Giờ làm việc", "Work hours").to_string()),
                ];
                let id_text = format!("hours {id}");
                if let Some(hours) = theme::select(ui, &id_text, width, hours, &items) {
                    change = Some((id, Some(hours)));
                }
            });
        };
        let table = ("choose", &columns[..], rows.len(), 44.0);
        let clicked =
            theme::table(ui, rect.shrink(1.0), table, |i| rows[i].0, |_| false, paint, |_, _| {});
        ui.painter().rect_stroke(rect, CornerRadius::same(10), edge, StrokeKind::Inside);
        if rows.is_empty() {
            let text = match search.is_empty() {
                true => tr("Chưa chọn thiết bị nào.", "Nothing is chosen yet."),
                false => tr("Không có thiết bị nào khớp.", "No device matches."),
            };
            let at = rect.left_top() + vec2(15.0, theme::HEAD_H + 24.0);
            theme::text(ui.painter(), at, 400.0, text, theme::regular(13.0), p.text2);
        }
        if let Some(i) = clicked {
            let id = rows[i].0;
            let on = choice.chosen.iter().any(|(d, _)| *d == id);
            change = Some((id, (!on).then_some(Hours::Always)));
        }
        if let Some((id, hours)) = change {
            let place = choice.chosen.iter().position(|(d, _)| *d == id);
            match (place, hours) {
                (Some(i), Some(hours)) => choice.chosen[i].1 = hours,
                (Some(i), None) => drop(choice.chosen.remove(i)),
                (None, Some(hours)) => choice.chosen.push((id, hours)),
                (None, None) => {}
            }
        }
        let text = tr(
            "“Giờ làm việc” là 07:00 đến 19:00, thứ 2 đến thứ 7. Ngoài giờ đó, tắt máy không bị \
             tính là mất kết nối.",
            "“Work hours” are 07:00 to 19:00, Monday to Saturday. A device that is off at other \
             times does not count as lost.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
        let count = choice.chosen.len();
        if count > MAX_WATCHED {
            let most = trf!("Tối đa {} thiết bị.", "{} devices at most.", MAX_WATCHED);
            problem(ui, &most);
        }
        let label = trf!("Theo dõi {} thiết bị", "Watch {} devices", count);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, &label, true).enabled(count <= MAX_WATCHED),
            ],
        );
    });
    if answer == Some(1) {
        let mut chosen = std::mem::take(&mut choice.chosen);
        // In the order in which the database gives them back, so that nothing seems changed.
        let saved: Vec<i64> = app.watching.devices().iter().map(|(id, _)| *id).collect();
        chosen.sort_by_key(|(id, _)| {
            (saved.iter().position(|s| s == id).unwrap_or(usize::MAX), *id)
        });
        app.edit_setup().watched = chosen;
    }
    answer.is_none() && !closed
}

fn how_about(how: How) -> &'static str {
    match how {
        How::Find => tr(
            "Chỉ tìm xem địa chỉ nào có thiết bị, không thử cổng. Khoảng 10 giây với một dải /24.",
            "Only looks which addresses are used, no ports. About 10 seconds for a /24 range.",
        ),
        How::Full => tr(
            "Tìm thiết bị, thử cổng rồi hỏi xem đó là máy gì, như khi bạn bấm Quét.",
            "Looks for devices, tries ports and asks what they are, as the Scan button does.",
        ),
        How::Gentle => tr(
            "Như quét đầy đủ nhưng chậm hơn, dành cho thiết bị cũ hoặc dễ treo.",
            "Like a full scan but slower, for old or fragile equipment.",
        ),
    }
}

pub fn schedule(
    app: &mut App,
    ctx: &egui::Context,
    index: Option<usize>,
    plan: &mut Plan,
) -> bool {
    let p = pal();
    let mut answer = None;
    let mut read = None;
    let site = app.site().cloned().unwrap_or_default();
    let closed = modal(ctx, "schedule", |ui| {
        let title = match index {
            Some(_) => tr("Sửa lịch quét", "Edit a scan"),
            None => tr("Thêm lịch quét", "Add a scan"),
        };
        let about = trf!("Cho {}", "For {}", site.name);
        head(ui, icons::CALENDAR, violet(), title, &about);
        ui.spacing_mut().item_spacing.y = 14.0;
        let chips = |ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                add(ui);
            });
        };
        named(ui, tr("Kiểu quét", "Kind of scan"), |ui| {
            let items = How::ALL.map(|how| (how, how_name(how)));
            chips(ui, &mut |ui| {
                theme::choice(ui, &mut plan.how, &items);
            });
        });
        theme::label(ui, how_about(plan.how), theme::regular(12.5), p.text2);
        named(ui, tr("Dải địa chỉ", "Range"), |ui| {
            let all = tr("Tất cả dải của địa điểm", "All ranges of the site").to_string();
            let mut items = vec![(None, all)];
            items.extend(site.ranges.iter().enumerate().map(|(i, r)| {
                (Some(i), r.include.clone())
            }));
            let now = site.ranges.iter().position(|r| r.include == plan.range);
            let width = ui.available_width();
            if let Some(range) = theme::select(ui, "plan-range", width, now, &items) {
                plan.range = range.map(|i| site.ranges[i].include.clone()).unwrap_or_default();
            }
        });
        named(ui, tr("Lặp lại", "Repeat"), |ui| {
            let items = [
                (Rhythm::Often, tr("Trong ngày", "During the day")),
                (Rhythm::Daily, tr("Mỗi ngày một lần", "Once a day")),
                (Rhythm::Weekly, tr("Mỗi tuần một lần", "Once a week")),
            ];
            chips(ui, &mut |ui| {
                theme::choice(ui, &mut plan.rhythm, &items);
            });
        });
        let third = (ui.available_width() - 24.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if plan.rhythm != Rhythm::Often {
                return field(ui, tr("Lúc", "At"), &mut plan.at, "18:00", third, true);
            }
            named(ui, tr("Cách nhau", "Every"), |ui| {
                let mut all = vec![10, 15, 30, 60, 120, 180, 240, 360];
                if !all.contains(&plan.every) {
                    all.push(plan.every);
                    all.sort_unstable();
                }
                let items: Vec<_> = all.into_iter().map(|n| (n, every_text(n))).collect();
                if let Some(every) = theme::select(ui, "plan-every", third, plan.every, &items) {
                    plan.every = every;
                }
            });
            field(ui, tr("Từ", "From"), &mut plan.from, "07:00", third, true);
            field(ui, tr("Đến", "Until"), &mut plan.to, "19:00", third, true);
        });
        if plan.rhythm != Rhythm::Daily {
            named(ui, tr("Ngày", "Days"), |ui| {
                chips(ui, &mut |ui| {
                    for day in 0..7 {
                        let on = match plan.rhythm {
                            Rhythm::Weekly => plan.day == day,
                            _ => plan.days >> day & 1 == 1,
                        };
                        if theme::chip(ui, day_name(day), None, on).clicked() {
                            match plan.rhythm {
                                Rhythm::Weekly => plan.day = day,
                                _ => plan.days ^= 1 << day,
                            }
                        }
                    }
                });
            });
        }
        let done = plan.read();
        match &done {
            Ok(s) => {
                let (now, local) = (now(), local_seconds(now()));
                let next = s.repeat.next(local).map(|time| moment(time - local + now, now));
                let next = next.unwrap_or_default();
                let text = match s.repeat {
                    Repeat::Often { .. } => trf!(
                        "Lần kế tiếp: {}. Khoảng {} lần mỗi ngày.",
                        "Next: {}. About {} times a day.",
                        next,
                        s.repeat.per_day()
                    ),
                    _ => trf!("Lần kế tiếp: {}.", "Next: {}.", next),
                };
                let size = vec2(ui.available_width(), 20.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let at = rect.left_center();
                theme::icon(ui.painter(), icons::CLOCK, at + vec2(8.0, 0.0), 16.0, p.text2);
                let (at, font) = (at + vec2(24.0, 0.0), theme::regular(13.0));
                theme::text(ui.painter(), at, size.x - 24.0, &text, font, p.text2);
            }
            Err(e) => problem(ui, e),
        }
        let label = match index {
            Some(_) => tr("Xong", "Done"),
            None => tr("Thêm lịch", "Add"),
        };
        let mut list = vec![
            action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
            action(Kind::Primary, label, true).enabled(done.is_ok()),
        ];
        if index.is_some() {
            list.insert(0, action(Kind::Danger, tr("Xoá lịch", "Remove"), false));
        }
        answer = actions(ui, &list).map(|i| i + 3 - list.len());
        read = done.ok();
    });
    if matches!(answer, Some(0 | 2)) {
        let schedules = &mut app.edit_setup().schedules;
        match (answer, index, read) {
            (Some(0), Some(i), _) if i < schedules.len() => drop(schedules.remove(i)),
            (Some(2), Some(i), Some(s)) if i < schedules.len() => schedules[i] = s,
            (Some(2), None, Some(s)) => schedules.push(s),
            _ => {}
        }
    }
    answer.is_none() && !closed
}

pub fn telegram(app: &mut App, ctx: &egui::Context, bot: &mut Bot) -> bool {
    let p = pal();
    let mut answer = None;
    let saved = !app.settings.telegram_token.is_empty();
    let closed = modal(ctx, "telegram", |ui| {
        let about = tr(
            "Để biết có chuyện khi bạn không ngồi ở máy đó. Tắt sẵn.",
            "To know when something happens while you are away. Off at first.",
        );
        let title = tr("Gửi cảnh báo qua Telegram", "Send notices with Telegram");
        head(ui, icons::SEND, violet(), title, about);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
        let name = tr("Gửi qua Telegram", "Send with Telegram");
        let at = rect.left_center();
        theme::text(ui.painter(), at, 300.0, name, theme::semi(13.5), p.text);
        theme::at_right(ui, rect, |ui| theme::toggle(ui, &mut bot.on));
        let width = ui.available_width();
        let label = match saved {
            true => tr(
                "Mã của bot (đã lưu, để trống nếu không đổi)",
                "Token of the bot (saved; leave it empty to keep it)",
            ),
            false => tr("Mã của bot", "Token of the bot"),
        };
        secret_field(ui, label, &mut bot.token, width);
        let hint = tr("@tên hoặc số ID", "@name or ID");
        field(ui, tr("Người nhận", "Receiver"), &mut bot.to, hint, width, true);
        let text = tr(
            "Tin nhắn đi qua máy chủ của Telegram. Chỉ gồm tên địa điểm, tên thiết bị và chuyện \
             gì xảy ra; không có IP, MAC hay mật khẩu.",
            "Messages go through the servers of Telegram. They hold the name of the site, the \
             name of the device and what happened; no IP or MAC address and no password.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let label = tr("Thay tên thiết bị bằng loại thiết bị", "Say the type instead of the name");
        theme::check(ui, &mut bot.types, label);
        let text = tr(
            "Mã của bot được Windows mã hoá, chỉ dịch vụ trên máy này đọc được.",
            "Windows encrypts the token, and only the service on this computer can read it.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
        let (token, to) = (bot.token.trim(), bot.to.trim());
        let has_token = is_token(token) || token.is_empty() && saved;
        let full = has_token && is_receiver(to);
        if !token.is_empty() && !is_token(token) {
            let text = "Mã của bot có dạng 123456789:AAH…, lấy từ @BotFather.";
            problem(ui, tr(text, "A token looks like 123456789:AAH…, and @BotFather gives it."));
        } else if !to.is_empty() && !is_receiver(to) {
            let text = "Người nhận là @tên hoặc số ID. Số của nhóm có dấu trừ ở đầu.";
            problem(ui, tr(text, "The receiver is an @name or an ID, with a minus for a group."));
        } else if bot.needs_test() && bot.answer.is_none() {
            let text = tr(
                "Với @tên, hãy bấm Gửi thử trước khi lưu. Nếu là một người, họ cần mở bot và bấm \
                 Start trước.",
                "With an @name, press Test before you save. A person has to open the bot and press \
                 Start first.",
            );
            hint_box(ui, Tone::Neutral, None, text);
        }
        match &bot.answer {
            Some(Ok(())) => {
                let text = tr("Đã gửi, hãy xem Telegram.", "It is sent. Look at Telegram.");
                hint_box(ui, Tone::Good, Some(icons::CHECK), text);
            }
            Some(Err(SendError::NotReached)) => {
                problem(ui, tr("Không tới được Telegram.", "Telegram could not be reached."));
            }
            Some(Err(SendError::Refused(why))) => {
                problem(ui, &refusal(why));
            }
            None => {}
        }
        let is_testing = bot.testing.is_some();
        let test = if is_testing { tr("Đang gửi", "Sending") } else { tr("Gửi thử", "Test") };
        let ready = full && !bot.needs_test() || !bot.on;
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, test, true)
                    .icon(icons::SEND)
                    .enabled(full && !is_testing),
                action(Kind::Primary, tr("Lưu", "Save"), true).enabled(ready),
            ],
        );
    });
    let token = Zeroizing::new(bot.token.trim().to_string());
    match answer {
        Some(0) => {
            (bot.testing, bot.answer) = (Some(bot.to.trim().into()), None);
            let old = app.settings.telegram_token.clone();
            let text = tr(
                "BS IP Scanner: tin thử. Cảnh báo sẽ tới đây.",
                "BS IP Scanner: a test. Notices will come here.",
            );
            app.worker.test_telegram(token, old, bot.to.trim().into(), text.into());
        }
        Some(1) => {
            app.settings.telegram = bot.on;
            app.settings.telegram_to = bot.to.trim().into();
            app.settings.telegram_types = bot.types;
            if !token.is_empty() {
                app.worker.seal(token);
            }
        }
        _ => {}
    }
    answer != Some(1) && !closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_person_becomes_a_number() {
        let mut bot = Bot::of(&crate::settings::Settings::default());
        bot.on = true;
        bot.to = " @lan_anh ".into();
        assert!(bot.needs_test());
        bot.testing = Some("@lan_anh".into());
        bot.told(Err(SendError::Refused("Bad Request: chat not found".into())));
        assert!(bot.needs_test() && bot.testing.is_none());
        bot.testing = Some("@lan_anh".into());
        bot.told(Ok("42".into()));
        assert_eq!((bot.to.as_str(), bot.needs_test()), ("42", false));
        // What was typed during the test stays.
        bot.to = "@hoa_le".into();
        bot.testing = Some("@minh".into());
        bot.told(Ok("43".into()));
        assert_eq!((bot.to.as_str(), bot.needs_test()), ("@hoa_le", true));
        assert!(refusal("Bad Request: chat not found").contains("Start"));
        assert!(refusal("Too Many Requests").contains("Too Many Requests"));
    }

    #[test]
    fn a_schedule_is_the_same_after_editing() {
        let all = [
            Repeat::Often { every: 45, from: 425, to: 1_439, days: 0b100_0001 },
            Repeat::Daily { at: 0 },
            Repeat::Weekly { day: 6, at: 120 },
        ];
        for repeat in all {
            let range = "10.0.0.0/24".to_string();
            let s = Schedule { id: 7, on: false, how: How::Gentle, range, repeat };
            assert_eq!(Plan::of(&s).read().unwrap(), s);
        }
        assert!(Plan::default().read().unwrap().repeat.is_valid());
        let wrong = [
            Plan { from: "20:00".into(), ..Plan::default() },
            Plan { days: 0, ..Plan::default() },
            Plan { rhythm: Rhythm::Daily, at: "x".into(), ..Plan::default() },
        ];
        assert!(wrong.iter().all(|plan| plan.read().is_err()));
    }

    #[test]
    fn sizes_are_short() {
        assert_eq!(size_text(31 << 20), "31 MB");
        assert_eq!((size_text(0), size_text(1_600_000)), ("dưới 0,1 MB".into(), "1,5 MB".into()));
    }
}
