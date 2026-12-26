//! Newer versions of this app: the card in the sidebar, the part of the settings and the
//! questions.

use super::dialogs::{action, actions, modal, say, violet};
use super::scan::hint_box;
use super::settings::{group, setting};
use crate::app::{App, Dialog, Then};
use crate::attach::size_text;
use crate::i18n::{decimal, now, tr, when};
use crate::theme::{self, pal, Kind, Tone};
use crate::update::{self, Fault, Latest, News, Release, Version};
use crate::{icons, open, trf};
use bsip_core::scan::StopFlag;
use eframe::egui::{
    self, vec2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Ui,
};

const DAY: i64 = 86_400;

/// How far it is.
#[derive(Default)]
pub enum Stage {
    #[default]
    Idle,
    Loading { have: u64, stop: StopFlag },
    /// It waits for a word of the user.
    Ready,
    Installing,
    Failed(Fault),
}

#[derive(Default)]
pub struct Update {
    checking: bool,
    /// The user clicked, and wants to see the answer.
    asked: bool,
    /// The last question had no answer.
    failed: bool,
    /// Asked once since the start, with an answer or without.
    tried: Option<i64>,
    latest: Option<Latest>,
    pub stage: Stage,
    /// The file that says why the new version did not start.
    reason: Option<std::path::PathBuf>,
    /// The service is still the one from before.
    pub renew: bool,
}

impl Update {
    fn newer(&self) -> Option<&Release> {
        match &self.latest {
            Some(Latest::Newer(release)) => Some(release),
            _ => None,
        }
    }

    pub fn is_installing(&self) -> bool {
        matches!(self.stage, Stage::Installing)
    }

    /// The version that all this is about.
    fn version(&self) -> String {
        self.newer().map(|r| r.version.to_string()).unwrap_or_default()
    }
}

/// `7,4 trên 12 MB`.
fn progress(have: u64, size: u64) -> String {
    let have = decimal(have as f32 / 1e6);
    trf!("{} trên {}", "{} of {}", have, size_text(size))
}

/// The top of a question: a tile, the title, and a line below it that may wrap.
pub(in crate::screens) fn head(
    ui: &mut Ui,
    icon: icons::Icon,
    colors: (Color32, Color32),
    title: &str,
    below: &str,
) {
    ui.horizontal_top(|ui| {
        let (tile, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        theme::icon_tile(ui.painter(), tile, icon, colors);
        ui.add_space(6.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            theme::label(ui, title, theme::semi(16.0), pal().text);
            theme::label(ui, below, theme::regular(13.0), pal().text2);
        });
    });
}

fn whats_new<'a>(ui: &mut Ui, notes: impl Iterator<Item = &'a str>) {
    let look = (icons::CHECK, pal().accent);
    let notes: Vec<_> = notes.filter(|n| !n.is_empty()).map(|note| (look, note)).collect();
    if !notes.is_empty() {
        list(ui, tr("Có gì mới", "What is new"), &notes);
    }
}

/// A quiet box with a title and lines, each with an icon.
pub(in crate::screens) fn list(
    ui: &mut Ui,
    title: &str,
    lines: &[((icons::Icon, Color32), &str)],
) {
    let p = pal();
    let frame = Frame::new().fill(p.subtle).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 8.0;
        theme::label(ui, title, theme::semi(12.5), p.text2);
        for ((icon, color), line) in lines {
            ui.horizontal_top(|ui| {
                let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                theme::icon(ui.painter(), icon, at.center(), 14.0, *color);
                ui.vertical(|ui| theme::label(ui, line, theme::regular(13.0), p.text));
            });
        }
    });
}

/// What the app does for the safety of the user.
fn promise(ui: &mut Ui, text: &str) {
    tip(ui, icons::SHIELD, text);
}

/// Something to know, in a violet box.
pub(in crate::screens) fn tip(ui: &mut Ui, icon: icons::Icon, text: &str) {
    let (bg, fg) = (pal().accent_soft, pal().accent_dark);
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    frame.inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            let (at, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            theme::icon(ui.painter(), icon, at.center(), 15.0, fg);
            ui.vertical(|ui| theme::label(ui, text, theme::regular(13.0), fg));
        });
    });
}

/// A quiet or a warning box with a title. True when its button was clicked.
fn notice(
    ui: &mut Ui,
    (icon, (bg, fg)): (icons::Icon, (Color32, Color32)),
    (title, about): (&str, &str),
    button: Option<&str>,
) -> bool {
    let frame = Frame::new().fill(bg).corner_radius(CornerRadius::same(10));
    let inner = frame.inner_margin(Margin::symmetric(14, 10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut clicked = false;
        ui.horizontal(|ui| {
            let (at, _) = ui.allocate_exact_size(vec2(20.0, 36.0), Sense::hover());
            theme::icon(ui.painter(), icon, at.center(), 17.0, fg);
            let button = button.map(|label| theme::button(Kind::Secondary, label));
            let end = button.as_ref().map_or(0.0, |b| b.natural_width(ui) + 12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width() - end);
                ui.spacing_mut().item_spacing.y = 2.0;
                theme::label(ui, title, theme::semi(13.0), fg);
                theme::label(ui, about, theme::regular(12.5), fg);
            });
            clicked = button.is_some_and(|b| ui.add(b).clicked());
        });
        clicked
    });
    inner.inner
}

/// The card in the sidebar, or only its first line as a button. True when it was clicked.
pub fn card(ui: &mut Ui, (title, about): &(String, String), whole: bool) -> bool {
    let p = pal();
    if !whole {
        let button = theme::button(Kind::Primary, title).icon(icons::DOWNLOAD);
        return ui.add(button.width(ui.available_width())).clicked();
    }
    let frame = Frame::new().fill(p.accent_soft).corner_radius(CornerRadius::same(10));
    let inner = frame.inner_margin(Margin::same(12)).show(ui, |ui| {
        let width = ui.available_width();
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 6.0;
        let (line, _) = ui.allocate_exact_size(vec2(width, 18.0), Sense::hover());
        let at = line.left_center();
        theme::icon(ui.painter(), icons::DOWNLOAD, at + vec2(7.0, 0.0), 15.0, p.accent);
        let at = at + vec2(22.0, 0.0);
        theme::text(ui.painter(), at, width - 22.0, title, theme::semi(13.0), p.accent_dark);
        theme::label(ui, about, theme::regular(12.0), p.text2);
        ui.add(theme::button(Kind::Primary, tr("Xem", "Show")).width(width)).clicked()
    });
    inner.inner
}

impl App {
    /// What the start of the app means for updates: is this a new version, does one wait?
    pub(crate) fn begin_updates(&mut self) {
        let own = Version::own();
        let before = Version::read(&self.settings.version);
        self.settings.version = own.to_string();
        let later = std::mem::take(&mut self.settings.update_later);
        if before.is_some_and(|v| v < own) {
            // This version may have come as a file, and the notes are those of another one.
            if Version::read(&self.settings.update_known) != Some(own) {
                self.settings.update_notes.clear();
            }
            self.update.renew = true;
            self.dialog = Some(Dialog::Updated);
        } else if later && update::waiting(&self.folder).exists() {
            self.update.stage = Stage::Installing;
            self.dialog = Some(Dialog::Update);
            self.worker.install_update(self.folder.clone());
        }
        self.worker.clean_up(self.folder.clone());
        self.begin_setup(before.is_none());
    }

    /// Asks once a day, and at the start when a newer version was seen before.
    pub(crate) fn keep_updated(&mut self) {
        if !self.settings.update_check || self.update.checking || !self.worker.shop().asks_alone() {
            return;
        }
        let known = Version::read(&self.settings.update_known).is_some_and(|v| v > Version::own());
        let due = match self.update.tried {
            Some(time) => now() - time >= DAY,
            None => known || now() - self.settings.update_checked >= DAY,
        };
        if due {
            self.check_update(false);
        }
    }

    pub(crate) fn check_update(&mut self, asked: bool) {
        if !self.update.checking {
            self.update.checking = true;
            self.update.asked = asked;
            self.update.tried = Some(now());
            self.worker.check_update();
        }
    }

    pub(crate) fn update_news(&mut self, news: News) {
        match news {
            News::Checked(answer) => {
                self.update.checking = false;
                self.update.failed = answer.is_err();
                let asked = std::mem::take(&mut self.update.asked);
                let Ok(latest) = answer else { return };
                self.settings.update_checked = now();
                // A version that is being fetched stays the one that this is about.
                if !matches!(self.update.stage, Stage::Idle | Stage::Failed(_)) {
                    return;
                }
                self.update.latest = Some(latest);
                self.settings.update_known = self.update.version();
                if asked && self.update.newer().is_some() {
                    self.settings.update_skip.clear();
                    self.update.stage = Stage::Idle;
                    if self.dialog.is_none() {
                        self.dialog = Some(Dialog::Update);
                    }
                }
            }
            News::Loaded(bytes) => {
                if let Stage::Loading { have, .. } = &mut self.update.stage {
                    *have = bytes;
                }
            }
            News::Fetched(Ok(())) => {
                self.update.stage = Stage::Ready;
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Update);
                }
            }
            News::Installed(Ok(())) => {
                let notes = self.update.newer().map(|r| r.notes.join("\n"));
                if let Some(notes) = notes {
                    self.settings.update_notes = notes;
                }
                self.dialog = None;
                self.close_now = true;
                update::RESTART.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            News::Fetched(Err(Fault::Stopped)) => self.update.stage = Stage::Idle,
            News::Fetched(Err(fault)) | News::Installed(Err(fault)) => {
                if let Fault::DoesNotStart(why) = &fault {
                    self.update.reason = Some(why.clone());
                }
                self.update.stage = Stage::Failed(fault);
                if self.dialog.is_none() {
                    self.dialog = Some(Dialog::Update);
                }
            }
        }
    }

    fn fetch_update(&mut self) {
        let Some(version) = self.update.newer().map(|r| r.version) else { return };
        self.update.reason = None;
        let stop = self.worker.fetch_update(self.folder.clone(), version);
        self.update.stage = Stage::Loading { have: 0, stop };
    }

    /// After the question about changes that are not saved.
    pub(crate) fn install_update(&mut self) {
        if matches!(self.update.stage, Stage::Ready) {
            self.update.stage = Stage::Installing;
            self.dialog = Some(Dialog::Update);
            self.worker.install_update(self.folder.clone());
        }
    }

    /// What the sidebar says: a title, a line and the label of the button.
    pub(crate) fn update_card(&self) -> Option<(String, String)> {
        let release = self.update.newer()?;
        let version = release.version.to_string();
        Some(match &self.update.stage {
            Stage::Loading { have, .. } => (
                trf!("Đang tải bản {}", "Loading {}", version),
                progress(*have, release.size),
            ),
            Stage::Ready => (
                trf!("Bản {} đã sẵn sàng", "Version {} is ready", version),
                tr("Phần mềm đóng rồi tự mở lại.", "The app closes and opens again.").into(),
            ),
            _ if self.settings.update_skip == version => return None,
            _ => (
                trf!("Có bản {}", "Version {} is here", version),
                trf!(
                    "Bạn đang dùng {}. Dữ liệu được giữ nguyên.",
                    "You use {}. Your data stays as it is.",
                    Version::own()
                ),
            ),
        })
    }

    pub(in crate::screens) fn update_settings(&mut self, ui: &mut Ui) {
        let (mut check, mut look, mut why) = (false, false, false);
        group(ui, tr("Cập nhật", "Updates"), |ui| {
            let newer = self.update.newer().map(|r| r.version.to_string());
            let checked = self.settings.update_checked;
            let about = match &newer {
                _ if self.update.checking => tr("Đang kiểm tra", "Checking").to_string(),
                Some(version) => trf!("Có bản {}", "Version {} is here", version),
                None if checked == 0 => tr("Chưa kiểm tra lần nào", "Never checked").into(),
                None => {
                    let time = when(checked, now());
                    trf!("Mới nhất, kiểm tra: {}", "The newest. Checked: {}", time)
                }
            };
            let name = trf!("Phiên bản {}", "Version {}", Version::own());
            setting(ui, &name, &about, |ui| {
                let button = match newer {
                    Some(_) => theme::button(Kind::Primary, tr("Xem", "Show")),
                    None => {
                        let label = tr("Kiểm tra ngay", "Check now");
                        theme::button(Kind::Secondary, label).icon(icons::REFRESH)
                    }
                };
                if ui.add_enabled(!self.update.checking, button).clicked() {
                    (check, look) = (newer.is_none(), newer.is_some());
                }
            });
            let about = tr(
                "Mỗi ngày một lần khi mở phần mềm. Không tự cài",
                "Once a day while the app is open. Installs nothing",
            );
            setting(ui, tr("Tự kiểm tra bản mới", "Look for new versions"), about, |ui| {
                theme::toggle(ui, &mut self.settings.update_check);
            });
            let about = tr("Trang phát hành trên GitHub", "The releases on GitHub");
            setting(ui, tr("Các phiên bản trước", "Earlier versions"), about, |ui| {
                let button = theme::button(Kind::Secondary, tr("Mở trang", "Open the page"));
                if ui.add(button.icon(icons::OPEN)).clicked() {
                    open::page(&update::page());
                }
            });
            ui.add_space(4.0);
            theme::note(
                ui,
                tr(
                    "Khi kiểm tra, phần mềm chỉ hỏi GitHub số phiên bản mới nhất. Không gửi thông \
                     tin về mạng, thiết bị hay khách hàng.",
                    "The app only asks GitHub for the number of the newest version. It sends \
                     nothing about networks, devices or customers.",
                ),
            );
            if self.update.failed {
                ui.add_space(8.0);
                let texts = (
                    tr("Không kiểm tra được bản mới", "Could not look for a new version"),
                    tr(
                        "Không có internet hoặc GitHub không trả lời. Phần mềm vẫn dùng bình \
                         thường.",
                        "No internet, or GitHub does not answer. The app works as always.",
                    ),
                );
                let colors = (pal().accent_soft, pal().accent_dark);
                notice(ui, (icons::UNPLUG, colors), texts, None);
            }
            if self.update.reason.is_some() {
                ui.add_space(8.0);
                let newer = self.update.newer().map(|r| r.version);
                let (title, text) = does_not_start(newer, Version::own());
                let colors = (icons::WARNING, Tone::Warning.colors());
                why = notice(ui, colors, (&title, &text), Some(tr("Xem lý do", "Show why")));
            }
        });
        if check {
            self.check_update(true);
        }
        if look {
            self.dialog = Some(Dialog::Update);
        }
        if let Some(file) = self.update.reason.as_ref().filter(|_| why) {
            open::text(file);
        }
    }
}

/// `version` is None when it is not known any more.
pub(in crate::screens) fn does_not_start(
    version: impl Into<Option<Version>>,
    stays: Version,
) -> (String, String) {
    let version = version.into().map(|v| v.to_string()).unwrap_or_default();
    let title = trf!("Bản {} không mở được", "Version {} does not start", version);
    let text = trf!(
        "Vẫn đang dùng {} với dữ liệu như trước khi cập nhật.",
        "You still use {}, and your data is as it was.",
        stays
    );
    (title.replace("  ", " "), text)
}

/// The question that fits how far the update is.
pub fn show(app: &mut App, ctx: &egui::Context) -> bool {
    match &app.update.stage {
        Stage::Idle => offer(app, ctx),
        Stage::Loading { have, .. } => {
            let have = *have;
            loading(app, ctx, have)
        }
        Stage::Ready => ready(app, ctx),
        Stage::Installing => {
            modal(ctx, "update-now", |ui| {
                let title = tr("Đang cập nhật", "Updating");
                let below = tr(
                    "Chép dữ liệu ra bản dự phòng và thử bản mới. Mất vài giây.",
                    "Copying the data and trying the new version. A few seconds.",
                );
                head(ui, icons::REFRESH, violet(), title, below);
            });
            true
        }
        Stage::Failed(fault) => {
            let fault = fault.clone();
            failed(app, ctx, &fault)
        }
    }
}

fn offer(app: &mut App, ctx: &egui::Context) -> bool {
    let Some(release) = app.update.newer().cloned() else { return false };
    // Without a key or without all files there is nothing that could be checked.
    let can = release.size > 0 && app.worker.shop().key().is_some();
    let mut answer = None;
    let closed = modal(ctx, "update-offer", |ui| {
        let title = trf!("Có bản {}", "Version {} is here", release.version);
        let mut below = vec![];
        if !release.date.is_empty() {
            below.push(trf!("Phát hành ngày {}.", "Released on {}.", release.date));
        }
        below.push(trf!("Bạn đang dùng {}.", "You use {}.", Version::own()));
        if can {
            below.push(trf!("Tải về {}.", "{} to load.", size_text(release.size)));
        }
        head(ui, icons::DOWNLOAD, violet(), &title, &below.join(" "));
        whats_new(ui, release.notes.iter().map(String::as_str));
        let (text, last) = match can {
            true => (
                tr(
                    "Trước khi mở bản mới, phần mềm chép dữ liệu ra một bản dự phòng.",
                    "Before the new version opens, the app makes a copy of the data.",
                ),
                action(Kind::Primary, tr("Tải và cập nhật", "Load and update"), true)
                    .icon(icons::DOWNLOAD),
            ),
            false => (
                tr(
                    "Bản này phải tải tay từ trang phát hành.",
                    "This version has to be loaded by hand from its page.",
                ),
                action(Kind::Primary, tr("Mở trang phát hành", "Open the page"), true)
                    .icon(icons::OPEN),
            ),
        };
        promise(ui, text);
        let skip = action(Kind::Secondary, tr("Bỏ qua bản này", "Skip this version"), true);
        answer = actions(ui, &[skip, last]);
    });
    match answer {
        Some(0) => app.settings.update_skip = release.version.to_string(),
        Some(_) if can => {
            app.fetch_update();
            return true;
        }
        Some(_) => open::page(&update::page()),
        None => {}
    }
    answer.is_none() && !closed
}

fn loading(app: &mut App, ctx: &egui::Context, have: u64) -> bool {
    let size = app.update.newer().map_or(0, |r| r.size);
    let mut answer = None;
    let closed = modal(ctx, "update-loading", |ui| {
        let title = trf!("Đang tải bản {}", "Loading version {}", app.update.version());
        let below = tr("Bạn vẫn làm việc bình thường được.", "You can go on working.");
        let below = format!("{}. {below}", progress(have, size));
        head(ui, icons::DOWNLOAD, violet(), &title, &below);
        let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
        let round = CornerRadius::same(4);
        ui.painter().rect_filled(bar, round, pal().border);
        let share = (have as f32 / size.max(1) as f32).min(1.0);
        let done = Rect::from_min_size(bar.min, vec2(bar.width() * share, bar.height()));
        ui.painter().rect_filled(done, round, pal().accent_fill);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Dừng tải", "Stop"), true),
                action(Kind::Soft, tr("Ẩn đi", "Hide"), true),
            ],
        );
    });
    if let (Some(0), Stage::Loading { stop, .. }) = (answer, &app.update.stage) {
        stop.stop();
    }
    answer.is_none() && !closed
}

fn ready(app: &mut App, ctx: &egui::Context) -> bool {
    let scans = app.running.is_some();
    let service = !app.service.on.is_empty();
    let mut answer = None;
    let closed = modal(ctx, "update-ready", |ui| {
        let title = trf!("Bản {} đã sẵn sàng", "Version {} is ready", app.update.version());
        let below =
            tr("Chữ ký đúng là của BS IP Scanner.", "The signature is the one of BS IP Scanner.");
        head(ui, icons::CHECK, Tone::Good.colors(), &title, below);
        say(
            ui,
            tr(
                "Phần mềm đóng rồi tự mở lại, mất vài giây. Hồ sơ khách hàng sẽ khoá, bạn mở lại \
                 bằng mật khẩu chính.",
                "The app closes and opens again, which takes some seconds. The customer profiles \
                 lock; open them with the master password.",
            ),
        );
        if service {
            let text = tr(
                "Giám sát đang bật, nên Windows sẽ hỏi quyền quản trị để thay dịch vụ nền. Lịch \
                 sử kết nối được giữ.",
                "Monitoring is on, so Windows will ask for administrator rights to replace the \
                 service. The history is kept.",
            );
            promise(ui, text);
        }
        if scans {
            let text = tr(
                "Đang quét mạng. Hãy chờ quét xong hoặc dừng quét rồi cập nhật.",
                "A scan is running. Wait for its end or stop it, then update.",
            );
            hint_box(ui, Tone::Warning, Some(icons::SCAN), text);
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Để lần mở sau", "At the next start"), true),
                action(Kind::Primary, tr("Cập nhật ngay", "Update now"), true)
                    .icon(icons::REFRESH)
                    .enabled(!scans),
            ],
        );
    });
    match answer {
        Some(0) => app.settings.update_later = true,
        Some(_) => app.attempt(Then::Update),
        None => {}
    }
    answer.is_none() && !closed
}

fn failed(app: &mut App, ctx: &egui::Context, fault: &Fault) -> bool {
    let version = app.update.version();
    let again = Some((tr("Tải lại", "Load again"), icons::REFRESH));
    let page = Some((tr("Mở trang phát hành", "Open the page"), icons::OPEN));
    let (bad, warning) =
        ((icons::ERROR, Tone::Bad.colors()), (icons::WARNING, Tone::Warning.colors()));
    let (look, title, below, text, button) = match fault {
        Fault::Untrusted => (
            bad,
            tr("Tệp tải về không đáng tin", "The file cannot be trusted").to_string(),
            tr(
                "Chữ ký không khớp, nên phần mềm đã xoá tệp và không cài gì.",
                "The signature is wrong, so the file is deleted and nothing was installed.",
            )
            .to_string(),
            tr(
                "Có thể tải bị lỗi, hoặc có người thay tệp trên đường truyền. Bản đang dùng không \
                 bị ảnh hưởng.",
                "It may have been damaged on its way, or somebody replaced it. The version that \
                 you use is not affected.",
            ),
            again,
        ),
        Fault::ReadOnly => (
            warning,
            tr("Không thay được phần mềm", "The app cannot be replaced").into(),
            tr(
                "Thư mục chứa BSIPScanner.exe không cho ghi.",
                "The folder of BSIPScanner.exe cannot be written.",
            )
            .into(),
            match crate::service::install::exe().is_some_and(|e| app.worker.shop().exe() == Some(e))
            {
                true => tr(
                    "Cửa sổ này được mở từ biểu tượng ở góc màn hình. Hãy vào Cài đặt và cài \
                     phần mềm vào máy này, rồi cập nhật lại.",
                    "This window was opened from the icon in the corner. Go to the settings and \
                     install the app on this computer, then update again.",
                ),
                false => tr(
                    "Chép phần mềm sang thư mục của bạn rồi thử lại, hoặc tải tay từ trang phát \
                     hành.",
                    "Copy the app to a folder of yours and try again, or load it by hand from \
                     the page.",
                ),
            },
            page,
        ),
        Fault::DoesNotStart(_) => {
            let newer = app.update.newer().map(|r| r.version);
            let (title, below) = does_not_start(newer, Version::own());
            let text = tr(
                "Bản mới đã được thử với một bản sao của dữ liệu trước khi thay. Chưa có gì bị \
                 thay đổi.",
                "The new version was tried with a copy of the data before anything was replaced. \
                 Nothing has changed.",
            );
            (warning, title, below, text, Some((tr("Xem lý do", "Show why"), icons::FILE)))
        }
        Fault::NoAnswer | Fault::Stopped => (
            warning,
            trf!("Chưa tải được bản {}", "Version {} could not be loaded", version),
            tr("GitHub không trả lời.", "GitHub does not answer.").into(),
            tr(
                "Kiểm tra internet rồi thử lại. Bản đang dùng không bị ảnh hưởng.",
                "Look at the internet connection and try again. The version that you use is not \
                 affected.",
            ),
            again,
        ),
        Fault::Other(why) => (
            warning,
            tr("Chưa cập nhật được", "The update did not work").into(),
            why.clone(),
            tr(
                "Bản đang dùng và dữ liệu không bị ảnh hưởng.",
                "The version that you use and your data are not affected.",
            ),
            page,
        ),
    };
    // After a start that went wrong it is not known what could be loaded again.
    let button = button.filter(|b| b.1 != icons::REFRESH || app.update.newer().is_some());
    let mut answer = None;
    let closed = modal(ctx, "update-failed", |ui| {
        head(ui, look.0, look.1, &title, &below);
        say(ui, text);
        let mut list = vec![action(Kind::Secondary, tr("Đóng", "Close"), true)];
        list.extend(button.map(|(label, icon)| action(Kind::Primary, label, true).icon(icon)));
        answer = actions(ui, &list);
    });
    if answer == Some(1) && button.is_some_and(|b| b.1 == icons::REFRESH) {
        app.fetch_update();
        return true;
    }
    if answer == Some(1) {
        match fault {
            Fault::DoesNotStart(why) => open::text(why),
            _ => open::page(&update::page()),
        }
    }
    let stays = answer.is_none() && !closed;
    if !stays {
        app.update.stage = Stage::Idle;
    }
    stays
}

/// After the first start of a new version.
pub fn done(app: &mut App, ctx: &egui::Context) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "updated", |ui| {
        let title = trf!("Đã cập nhật lên {}", "Updated to {}", Version::own());
        let below = tr(
            "Dữ liệu giữ nguyên. Bản dự phòng được giữ 30 ngày.",
            "Your data is as it was. The copy of it is kept for 30 days.",
        );
        head(ui, icons::CHECK, Tone::Good.colors(), &title, below);
        whats_new(ui, app.settings.update_notes.lines());
        answer = actions(ui, &[action(Kind::Primary, tr("Đóng", "Close"), true)]);
    });
    answer.is_none() && !closed
}
