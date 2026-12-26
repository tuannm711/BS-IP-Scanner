//! Removing the app. The window opens from the settings and from Windows itself.

use super::super::dialogs::{action, actions, modal, say};
use super::super::update::{head, list, tip};
use super::alone::{Card, Job};
use super::{path_field, small};
use crate::attach::size_text;
use crate::i18n::{count, date, grouped, tr};
use crate::service::tray::GO;
use crate::setup::{self, Found, Remover, Stop, HERE};
use crate::theme::{self, pal, Kind, Tone};
use crate::update::Version;
use crate::{icons, open, trf, DATA_FILE};
use bsip_core::store::{Counts, Owner, Store};
use eframe::egui::{self, Ui};
use std::path::PathBuf;

enum Stage {
    Ask,
    /// The second question, about the data.
    Sure,
    Working,
    /// Where data is left, and whether it should have gone.
    Done(Option<PathBuf>, bool),
    Failed(Stop),
}

pub struct Gone {
    remover: Remover,
    found: Option<Found>,
    with_data: bool,
    stage: Stage,
    look: Job<Found>,
    work: Job<Result<Option<PathBuf>, Stop>>,
    /// The installed app opens to make a copy of the profiles.
    backup: Job<()>,
}

fn thing(n: usize, vi: &str, one: &str, more: &str) -> Option<String> {
    let text = count(n, vi, one, more);
    let text = text.replacen(&n.to_string(), &grouped(n as i64), 1);
    (n > 0).then_some(text)
}

/// What would be lost, one line each.
fn losses(counts: &Counts) -> Vec<String> {
    let join = |all: Vec<Option<String>>, by: &str| {
        let all: Vec<String> = all.into_iter().flatten().collect();
        (!all.is_empty()).then(|| all.join(by))
    };
    let places = join(
        vec![
            thing(counts.sites, "địa điểm", "site", "sites"),
            thing(counts.devices, "thiết bị", "device", "devices"),
            thing(counts.scans, "lần quét", "scan", "scans"),
        ],
        ", ",
    );
    let customers = join(
        vec![
            thing(counts.customers, "hồ sơ khách hàng", "customer profile", "customer profiles"),
            thing(counts.files, "tệp đính kèm", "attached file", "attached files"),
        ],
        tr(" và ", " and "),
    );
    let since = counts.since.map(date);
    let history =
        since.map(|day| trf!("Lịch sử kết nối từ {}", "The connection history since {}", day));
    let copies = tr("Các bản dự phòng phần mềm tự chép", "The copies that the app has made");
    [places, customers, history, Some(copies.into())].into_iter().flatten().collect()
}

impl Gone {
    pub fn new(remover: Remover) -> Self {
        Self {
            remover,
            found: None,
            with_data: false,
            stage: Stage::Ask,
            look: Job::none(),
            work: Job::none(),
            backup: Job::none(),
        }
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if self.found.is_none() && !self.look.runs() {
            let remover = self.remover.clone();
            self.look = Job::start(ctx, move || remover.look());
        }
        if let Some(found) = self.look.done() {
            self.found = Some(found);
        }
        match self.work.done() {
            Some(Ok(left)) => self.stage = Stage::Done(left, self.with_data),
            Some(Err(stop)) => self.stage = Stage::Failed(stop),
            None => {}
        }
        if self.backup.done().is_some() {
            if let Some(exe) = setup::installed(self.remover.place.as_ref()) {
                setup::start_next(exe, Some(HERE));
            }
        }
    }

    fn remove(&mut self, ctx: &egui::Context) {
        self.stage = Stage::Working;
        let (remover, with_data) = (self.remover.clone(), self.with_data);
        self.work = Job::start(ctx, move || {
            let lock = crate::close_window(&remover.own).ok_or(Stop::Open)?;
            crate::attach::remove_all();
            remover.remove(with_data, lock)
        });
    }

    /// Lets the app open at the profiles, which only it can read.
    pub(super) fn make_backup(&mut self, ctx: &egui::Context) {
        let Some(data) = self.found.as_ref().and_then(|f| f.data.clone()) else { return };
        self.backup = Job::start(ctx, move || {
            if let Ok(store) = Store::open_as(&data.join(DATA_FILE), Owner::Tray) {
                let _ = store.set_setting(GO, "profiles");
            }
        });
    }

    /// False when the window can close.
    fn ask(&mut self, ctx: &egui::Context) -> bool {
        let found = self.found.clone();
        let mut answer = None;
        modal(ctx, "remove", |ui| {
            let title = tr("Gỡ BS IP Scanner khỏi máy này?", "Remove BS IP Scanner?");
            let below =
                trf!("Đang cài bản {}.", "Version {} is installed.", Version::own());
            head(ui, icons::TRASH, Tone::Bad.colors(), title, &below);
            let look = (icons::MINUS, pal().text2);
            let app = tr(
                "Phần mềm, biểu tượng ở Start Menu và Desktop",
                "The app and its shortcuts in the Start menu and on the desktop",
            );
            let service = tr(
                "Dịch vụ nền và biểu tượng ở góc màn hình",
                "The background service and the icon in the corner",
            );
            let has_service = found.as_ref().is_some_and(|f| f.service);
            let rows = [(look, app), (look, service)];
            let title = tr("Sẽ gỡ", "What goes");
            list(ui, title, &rows[..if has_service { 2 } else { 1 }]);
            if let Some(found) = found.as_ref().filter(|f| f.data.is_some()) {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let label = trf!(
                        "Xoá luôn dữ liệu trên máy này ({})",
                        "Delete the data on this computer as well ({})",
                        size_text(found.size)
                    );
                    theme::check(ui, &mut self.with_data, &label);
                    small(
                        ui,
                        tr(
                            "Không chọn thì thiết bị, hồ sơ khách hàng và lịch sử vẫn còn. Cài \
                             lại là dùng tiếp được.",
                            "Otherwise devices, customer profiles and the history stay, and an \
                             app that is installed later goes on with them.",
                        ),
                    );
                });
            }
            if has_service {
                let text = tr(
                    "Giám sát đang bật, nên Windows sẽ hỏi quyền quản trị để gỡ dịch vụ nền.",
                    "Monitoring is on, so Windows will ask for administrator rights to take the \
                     service out.",
                );
                tip(ui, icons::SHIELD, text);
            }
            let label = tr("Gỡ phần mềm", "Remove the app");
            answer = actions(
                ui,
                &[
                    action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                    action(Kind::Danger, label, true).enabled(found.is_some()),
                ],
            );
        });
        match answer {
            Some(1) if self.with_data => self.stage = Stage::Sure,
            Some(1) => self.remove(ctx),
            _ => {}
        }
        answer != Some(0)
    }

    fn sure(&mut self, ctx: &egui::Context) {
        let counts = self.found.as_ref().map(|f| f.counts.clone()).unwrap_or_default();
        let (mut answer, mut backup) = (None, false);
        modal(ctx, "sure", |ui| {
            let title = tr("Xoá hẳn dữ liệu?", "Delete the data for good?");
            let below = tr(
                "Không lấy lại được nếu chưa sao lưu.",
                "Without a backup it cannot be brought back.",
            );
            head(ui, icons::WARNING, Tone::Bad.colors(), title, below);
            let losses = losses(&counts);
            let look = (icons::TRASH, Tone::Bad.colors().1);
            let rows: Vec<_> = losses.iter().map(|text| (look, text.as_str())).collect();
            list(ui, tr("Sẽ mất", "What is lost"), &rows);
            if counts.customers > 0 {
                backup = backup_row(ui, !self.backup.runs());
            }
            let keep = tr("Giữ dữ liệu, chỉ gỡ", "Keep the data, only remove");
            let all = tr("Xoá dữ liệu và gỡ", "Delete the data and remove");
            answer = actions(
                ui,
                &[action(Kind::Secondary, keep, true), action(Kind::Danger, all, true)],
            );
        });
        if backup {
            self.make_backup(ctx);
        }
        if let Some(answer) = answer {
            self.with_data = answer == 1;
            self.remove(ctx);
        }
    }

    fn failed(&mut self, ctx: &egui::Context, stop: &Stop) -> bool {
        let (title, below, text, why) = match stop {
            Stop::Service(why) => {
                let is_no = *why == crate::service::install::no_rights();
                (
                    tr("Chưa gỡ phần mềm", "The app is still there"),
                    match is_no {
                        true => tr(
                            "Windows chưa được cho phép gỡ dịch vụ nền.",
                            "Windows was not allowed to take the service out.",
                        ),
                        false => tr(
                            "Windows không gỡ được dịch vụ nền.",
                            "Windows could not take the service out.",
                        ),
                    },
                    tr(
                        "Phần mềm, dịch vụ và dữ liệu vẫn như cũ. Bấm Có khi Windows hỏi quyền \
                         quản trị thì mới gỡ được.",
                        "The app, the service and the data are as they were. It only works when \
                         you answer Windows with Yes.",
                    ),
                    (!is_no).then_some(why),
                )
            }
            Stop::Open => (
                tr("Phần mềm đang mở", "The app is open"),
                tr(
                    "Cửa sổ BS IP Scanner chưa đóng được.",
                    "The window of BS IP Scanner did not close.",
                ),
                tr(
                    "Chưa có gì thay đổi. Hãy trả lời câu hỏi trong cửa sổ đó hoặc đóng nó, rồi \
                     thử lại.",
                    "Nothing has changed. Answer the question in that window or close it, then \
                     try again.",
                ),
                None,
            ),
            Stop::Files(why) => (
                tr("Chưa gỡ xong", "The app is not removed yet"),
                tr("Windows không cho xoá phần mềm.", "Windows does not let the app be deleted."),
                tr(
                    "Dữ liệu vẫn còn. Có thể phần mềm diệt virus đang giữ tệp. Hãy chờ một chút \
                     rồi thử lại.",
                    "The data is still there. A virus scanner may be holding the file. Wait a \
                     moment and try again.",
                ),
                Some(why),
            ),
        };
        let mut answer = None;
        modal(ctx, "remove-failed", |ui| {
            head(ui, icons::WARNING, Tone::Warning.colors(), title, below);
            say(ui, text);
            if let Some(why) = why {
                small(ui, &trf!("Chi tiết: {}", "Details: {}", why));
            }
            answer = actions(
                ui,
                &[
                    action(Kind::Secondary, tr("Để sau", "Later"), true),
                    action(Kind::Primary, tr("Thử lại", "Try again"), true).icon(icons::REFRESH),
                ],
            );
        });
        if answer == Some(1) {
            self.remove(ctx);
        }
        answer != Some(0)
    }
}

/// True when the button was clicked.
fn backup_row(ui: &mut Ui, enabled: bool) -> bool {
    let mut clicked = false;
    let about = tr(
        "Ra một tệp có mật khẩu, cất ở nơi khác",
        "Into a file with a password, to keep elsewhere",
    );
    let name = tr("Sao lưu hồ sơ khách hàng", "Back up the customer profiles");
    super::super::settings::setting(ui, name, about, |ui| {
        let button = theme::button(Kind::Secondary, tr("Sao lưu", "Back up"));
        clicked = ui.add_enabled(enabled, button.icon(icons::DOWNLOAD)).clicked();
    });
    clicked
}

/// False when the window can close.
fn done(ctx: &egui::Context, left: Option<&PathBuf>, wanted: bool) -> bool {
    let mut answer = None;
    modal(ctx, "removed", |ui| {
        let title = tr("Đã gỡ BS IP Scanner", "BS IP Scanner is removed");
        let below = match (left, wanted) {
            (None, _) => tr(
                "Không còn dữ liệu nào của phần mềm trên máy này.",
                "No data of the app is left on this computer.",
            ),
            (Some(_), false) => {
                tr("Dữ liệu vẫn ở trên máy này.", "The data is still on this computer.")
            }
            (Some(_), true) => tr(
                "Dữ liệu chưa xoá hết vì chương trình khác đang mở.",
                "Another program has the data open, so some of it is left.",
            ),
        };
        head(ui, icons::CHECK, Tone::Good.colors(), title, below);
        if let Some(folder) = left {
            path_field(ui, tr("Thư mục dữ liệu", "Folder of the data"), folder);
        }
        let mut list = vec![];
        if left.is_some() {
            let label = tr("Mở thư mục", "Open folder");
            list.push(action(Kind::Secondary, label, true).icon(icons::OPEN));
        }
        list.push(action(Kind::Primary, tr("Đóng", "Close"), true));
        answer = actions(ui, &list);
    });
    match (answer, left) {
        (Some(0), Some(folder)) => {
            open::folder(folder);
            true
        }
        (Some(_), _) => false,
        (None, _) => true,
    }
}

impl Card for Gone {
    fn show(&mut self, ctx: &egui::Context) -> bool {
        self.poll(ctx);
        if setup::waits() {
            return false;
        }
        let stage = std::mem::replace(&mut self.stage, Stage::Ask);
        // An answer puts the next one in its place.
        let mark = std::mem::discriminant(&Stage::Ask);
        let stays = match &stage {
            Stage::Ask => return self.ask(ctx),
            Stage::Sure => {
                self.sure(ctx);
                true
            }
            Stage::Working => {
                modal(ctx, "removing", |ui| {
                    let below = tr("Mất vài giây.", "This takes a few seconds.");
                    head(ui, icons::TRASH, Tone::Bad.colors(), tr("Đang gỡ", "Removing"), below);
                });
                true
            }
            Stage::Done(left, wanted) => done(ctx, left.as_ref(), *wanted),
            Stage::Failed(stop) => self.failed(ctx, stop),
        };
        if std::mem::discriminant(&self.stage) == mark {
            self.stage = stage;
        }
        stays
    }

    fn is_working(&self) -> bool {
        self.work.runs()
    }

    #[cfg(debug_assertions)]
    fn step(&mut self, step: &str) {
        if step == "turn" {
            return self.remove(&egui::Context::default());
        }
        let left = self.remover.own.clone();
        self.stage = match step {
            "sure" => Stage::Sure,
            "removing" => Stage::Working,
            "done" => Stage::Done(Some(left), false),
            "all" => Stage::Done(None, true),
            "refused" => Stage::Failed(Stop::Service(crate::service::install::no_rights())),
            "open" => Stage::Failed(Stop::Open),
            "files" => Stage::Failed(Stop::Files("Access is denied. (os error 5)".into())),
            _ => Stage::Ask,
        };
    }
}
