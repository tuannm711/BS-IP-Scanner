//! Installing the app and taking it out: the questions inside the app, its part of the settings,
//! and two small windows that open instead of the app.

mod alone;
mod gone;
mod met;
#[cfg(all(test, debug_assertions))]
mod tests;

pub use alone::open;
pub use gone::Gone;
pub use met::Met;

use super::dialogs::{action, actions, modal, violet};
use super::scan::hint_box;
use super::settings::{group, setting, setting_in};
use super::update::{head, list, tip};
use crate::app::{App, Dialog, Then};
use crate::i18n::tr;
use crate::setup::{self, Fault, State, HERE, UNINSTALL};
use crate::theme::{self, pal, Kind, Tone};
use crate::update::EXE;
use crate::{icons, open as show, trf};
use eframe::egui::{self, Ui};
use std::path::{Path, PathBuf};

/// What a thread found out or did.
#[derive(Debug)]
pub enum News {
    State(State),
    Installed(Result<PathBuf, Fault>),
}

#[derive(Default)]
enum Stage {
    #[default]
    Ask,
    Working,
    Failed(Fault),
}

#[derive(Default)]
pub struct Setup {
    /// None until Windows was asked.
    pub state: Option<State>,
    /// The app has never been here, so it asks once.
    pub first: bool,
    stage: Stage,
}

impl Setup {
    pub fn is_installing(&self) -> bool {
        matches!(self.stage, Stage::Working)
    }
}

/// A path under its name.
fn path_field(ui: &mut Ui, name: &str, path: &Path) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, name);
        theme::label(ui, &show::shown(path), theme::mono(12.5), pal().text);
    });
}

fn small(ui: &mut Ui, text: &str) {
    theme::label(ui, text, theme::regular(12.5), pal().text2);
}

impl App {
    /// What the start of the app means for this: is it new here, or just installed?
    pub(crate) fn begin_setup(&mut self, first: bool) {
        self.setup.first = first;
        if std::mem::take(&mut self.settings.just_installed) {
            self.dialog = Some(Dialog::Installed);
        }
        self.worker.look_at_setup(true);
    }

    pub(crate) fn setup_news(&mut self, news: News) {
        match news {
            News::State(state) => {
                let is_new = std::mem::take(&mut self.setup.first);
                if is_new && !state.here && state.folder.is_some() && self.dialog.is_none() {
                    self.ask_to_install();
                }
                self.setup.state = Some(state);
            }
            News::Installed(Ok(exe)) => {
                self.settings.just_installed = true;
                self.dialog = None;
                self.close_now = true;
                setup::start_next(exe, Some(HERE));
            }
            News::Installed(Err(fault)) => self.setup.stage = Stage::Failed(fault),
        }
    }

    pub(crate) fn ask_to_install(&mut self) {
        self.setup.stage = Stage::Ask;
        self.dialog = Some(Dialog::Install { desktop: true });
    }

    /// After the question about changes that are not saved.
    pub(crate) fn install(&mut self, desktop: bool) {
        self.setup.stage = Stage::Working;
        self.dialog = Some(Dialog::Install { desktop });
        self.worker.install(desktop);
    }

    /// Closes, and lets the window open that removes the app.
    pub(crate) fn uninstall(&mut self) {
        if let Some(folder) = self.setup.state.as_ref().and_then(|s| s.folder.as_ref()) {
            setup::start_next(folder.join(EXE), Some(UNINSTALL));
            self.close_now = true;
        }
    }

    pub(in crate::screens) fn setup_settings(&mut self, ui: &mut Ui) {
        let Some(state) = self.setup.state.clone() else { return };
        let Some(folder) = &state.folder else { return };
        let title = tr("Phần mềm trên máy này", "The app on this computer");
        group(ui, title, |ui| match state.here {
            true => self.installed_settings(ui, folder, state.desktop),
            false => {
                let name = tr("Đang chạy trực tiếp", "Runs without being installed");
                let path = show::shown(&state.running);
                setting_in(ui, name, &path, theme::mono(12.0), |ui| {
                    let label = tr("Cài vào máy này", "Install");
                    let button = theme::button(Kind::Primary, label).icon(icons::DOWNLOAD);
                    if ui.add(button).clicked() {
                        self.ask_to_install();
                    }
                });
                ui.add_space(4.0);
                theme::note(
                    ui,
                    tr(
                        "Cài để mở từ Start Menu và gỡ được trong Windows. Không cần quyền quản \
                         trị, dữ liệu giữ nguyên.",
                        "Installed, it opens from the Start menu and Windows can remove it. This \
                         needs no administrator rights and keeps your data.",
                    ),
                );
            }
        });
    }

    fn installed_settings(&mut self, ui: &mut Ui, folder: &Path, desktop: bool) {
        let (name, path) = (tr("Đã cài", "Installed"), show::shown(folder));
        setting_in(ui, name, &path, theme::mono(12.0), |ui| {
            let button = theme::button(Kind::Secondary, tr("Mở thư mục", "Open folder"));
            if ui.add(button.icon(icons::OPEN)).clicked() {
                show::folder(folder);
            }
        });
        let name = tr("Biểu tượng trên Desktop", "Shortcut on the desktop");
        let about = tr("Start Menu luôn có sẵn", "The Start menu always has one");
        setting(ui, name, about, |ui| {
            let mut on = desktop;
            if theme::toggle(ui, &mut on).changed() {
                if let Some(state) = &mut self.setup.state {
                    state.desktop = on;
                }
                self.worker.set_desktop(on);
            }
        });
        let about = tr(
            "Bạn chọn giữ hoặc xoá dữ liệu ở bước sau",
            "The next step asks whether the data stays",
        );
        setting(ui, tr("Gỡ phần mềm", "Remove the app"), about, |ui| {
            let button = theme::button(Kind::Danger, tr("Gỡ", "Remove"));
            if ui.add(button).clicked() {
                match self.running.is_some() {
                    true => self.dialog = Some(Dialog::RemoveBusy { stopping: false }),
                    false => self.attempt(Then::Remove),
                }
            }
        });
    }
}

/// Shall this exe be installed? However it is closed, the app goes on as it runs now.
pub fn ask(app: &mut App, ctx: &egui::Context, desktop: &mut bool) -> bool {
    let folder = app.setup.state.as_ref().and_then(|s| s.folder.clone()).unwrap_or_default();
    match &app.setup.stage {
        Stage::Ask => offer(app, ctx, desktop, &folder),
        Stage::Working => {
            modal(ctx, "installing", |ui| {
                let below = tr("Mất vài giây.", "This takes a few seconds.");
                head(ui, icons::DOWNLOAD, violet(), tr("Đang cài", "Installing"), below);
            });
            true
        }
        Stage::Failed(fault) => {
            let fault = fault.clone();
            let mut answer = None;
            let closed = modal(ctx, "install-failed", |ui| answer = failed(ui, &fault));
            if answer == Some(1) {
                app.install(*desktop);
                return true;
            }
            answer.is_none() && !closed
        }
    }
}

fn offer(app: &mut App, ctx: &egui::Context, desktop: &mut bool, folder: &Path) -> bool {
    let scans = app.running.is_some();
    let mut answer = None;
    let closed = modal(ctx, "install", |ui| {
        let title = tr("Cài BS IP Scanner vào máy này?", "Install BS IP Scanner?");
        let below = tr(
            "Phần mềm đang chạy thẳng từ tệp bạn tải về.",
            "The app runs straight from the file you loaded.",
        );
        head(ui, icons::DOWNLOAD, violet(), title, below);
        let good = (icons::CHECK, pal().accent);
        list(
            ui,
            tr("Khi cài vào máy này", "Once it is installed"),
            &[
                (
                    good,
                    tr(
                        "Mở từ Start Menu như các phần mềm khác",
                        "It opens from the Start menu like other apps",
                    ),
                ),
                (
                    good,
                    tr(
                        "Gỡ được trong mục Ứng dụng của Windows",
                        "Windows can remove it, under Apps",
                    ),
                ),
                (good, tr("Không cần quyền quản trị", "No administrator rights are needed")),
            ],
        );
        let label = tr("Tạo biểu tượng trên Desktop", "Put a shortcut on the desktop");
        theme::check(ui, desktop, label);
        path_field(ui, tr("Nơi cài", "Folder"), folder);
        let text = tr(
            "Chạy trực tiếp cũng đủ mọi chức năng. Dữ liệu luôn lưu trên máy này, không lưu \
             trên USB.",
            "Without installing, everything works as well. The data is always kept on this \
             computer, never on a USB stick.",
        );
        tip(ui, icons::DATA, text);
        if scans {
            let text = tr(
                "Đang quét mạng. Hãy chờ quét xong hoặc dừng quét rồi cài.",
                "A scan is running. Wait for its end or stop it, then install.",
            );
            hint_box(ui, Tone::Warning, Some(icons::SCAN), text);
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Chạy trực tiếp", "Just run it"), true),
                action(Kind::Primary, tr("Cài vào máy này", "Install"), true)
                    .icon(icons::DOWNLOAD)
                    .enabled(!scans),
            ],
        );
        small(
            ui,
            tr(
                "Đổi ý lúc nào cũng được, trong Cài đặt.",
                "You can change your mind at any time, in the settings.",
            ),
        );
    });
    if answer == Some(1) {
        app.attempt(Then::Install(*desktop));
    }
    answer.is_none() && !closed
}

fn failed(ui: &mut Ui, fault: &Fault) -> Option<usize> {
    let (below, why) = match fault {
        Fault::Folder(why) => (
            tr(
                "Windows không cho ghi vào thư mục cài đặt.",
                "Windows does not let the app write into the folder.",
            ),
            why,
        ),
        Fault::Entries(why) => (
            tr(
                "Windows không cho tạo lối tắt hoặc mục gỡ phần mềm.",
                "Windows does not let the app make the shortcuts or the entry to remove it.",
            ),
            why,
        ),
    };
    let title = tr("Không cài được", "It could not be installed");
    head(ui, icons::ERROR, Tone::Bad.colors(), title, below);
    super::dialogs::say(
        ui,
        tr(
            "Chưa có gì thay đổi. Có thể ổ đĩa đầy, hoặc phần mềm diệt virus đang chặn. Bạn vẫn \
             chạy trực tiếp được.",
            "Nothing has changed. The disk may be full, or a virus scanner may be in the way. \
             The app still works without being installed.",
        ),
    );
    small(ui, &trf!("Chi tiết: {}", "Details: {}", why));
    let list = [
        action(Kind::Secondary, tr("Chạy trực tiếp", "Just run it"), true),
        action(Kind::Primary, tr("Thử lại", "Try again"), true).icon(icons::REFRESH),
    ];
    actions(ui, &list)
}

/// The first start after installing says where the app is from now on.
pub fn installed(app: &mut App, ctx: &egui::Context) -> bool {
    let desktop = app.setup.state.as_ref().is_some_and(|s| s.desktop);
    let mut answer = None;
    let closed = modal(ctx, "installed", |ui| {
        let title = tr("Đã cài vào máy này", "The app is installed");
        let below = tr(
            "Bạn đang dùng bản vừa cài. Dữ liệu giữ nguyên.",
            "This is the installed one. Your data is as it was.",
        );
        head(ui, icons::CHECK, Tone::Good.colors(), title, below);
        let look = (icons::CHECK, pal().accent);
        let text = tr("Start Menu: gõ BS IP Scanner", "Start menu: type BS IP Scanner");
        let mut rows = vec![(look, text)];
        if desktop {
            let text = tr(
                "Biểu tượng BS IP Scanner trên Desktop",
                "The shortcut BS IP Scanner on the desktop",
            );
            rows.push((look, text));
        }
        let title = tr("Từ giờ mở phần mềm ở đâu", "Where to open it from now on");
        list(ui, title, &rows);
        super::dialogs::say(
            ui,
            tr(
                "Tệp đã tải về không còn cần nữa, bạn có thể xoá.",
                "The file you loaded is not needed any more. You can delete it.",
            ),
        );
        let label = tr("Bắt đầu dùng", "Start");
        answer = actions(ui, &[action(Kind::Primary, label, true)]);
    });
    answer.is_none() && !closed
}

/// The app is to be removed while it scans.
pub fn busy(app: &mut App, ctx: &egui::Context, stopping: &mut bool) -> bool {
    let Some(running) = &app.running else {
        if *stopping {
            app.attempt(Then::Remove);
        }
        return false;
    };
    let site = app.sites.iter().find(|s| s.id == running.site).map_or("", |s| &s.name);
    let mut answer = None;
    let closed = modal(ctx, "remove-busy", |ui| {
        let title = tr("Phần mềm đang quét", "A scan is running");
        let below = trf!(
            "Gỡ lúc này sẽ dừng lần quét ở {}.",
            "Removing the app now stops the scan at {}.",
            site
        );
        head(ui, icons::CLOCK, Tone::Warning.colors(), title, &below);
        super::dialogs::say(
            ui,
            match *stopping {
                true => tr(
                    "Đang dừng, chờ các máy trả lời nốt. Tối đa 4 giây.",
                    "Stopping, waiting for the last answers. Up to 4 seconds.",
                ),
                false => tr(
                    "Kết quả đã có đến lúc này vẫn được lưu.",
                    "What it has found until now is kept.",
                ),
            },
        );
        let free = !*stopping;
        let wait = tr("Chờ quét xong", "Wait for its end");
        let stop = tr("Dừng quét và gỡ", "Stop and remove");
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, wait, true).enabled(free),
                action(Kind::Danger, stop, true).enabled(free),
            ],
        );
    });
    if answer == Some(1) {
        running.stop.stop();
        *stopping = true;
    }
    *stopping || answer.is_none() && !closed
}

#[cfg(debug_assertions)]
impl App {
    /// For pictures.
    pub fn show_failed_setup(&mut self) {
        self.ask_to_install();
        self.setup.stage = Stage::Failed(Fault::Folder("Access is denied. (os error 5)".into()));
    }
}
