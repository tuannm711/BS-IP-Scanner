//! This file was opened, but another version is installed.

use super::super::dialogs::{action, actions, modal, say, violet};
use super::super::update::{does_not_start, head, tip};
use super::alone::{Card, Job};
use super::small;
use crate::i18n::tr;
use crate::service::control::{Control, Status};
use crate::setup::{self, Meeting, Place, HERE};
use crate::theme::{Kind, Tone};
use crate::update::{Fault, Shop, Version};
use crate::worker::Outside;
use crate::{icons, open, trf};
use eframe::egui;
use std::path::PathBuf;
use std::sync::Arc;

enum Stage {
    Ask,
    /// The window of the installed one is open, and it cannot be replaced while it works.
    Open,
    Working,
    Failed(Fault),
}

pub struct Met {
    pub exe: PathBuf,
    pub installed: Version,
    pub place: Arc<dyn Place>,
    pub shop: Arc<dyn Shop>,
    pub control: Arc<dyn Control>,
    /// Where the data is, and the folder of this user.
    pub folder: PathBuf,
    pub own: PathBuf,
    service: Option<bool>,
    asked: Job<bool>,
    work: Job<Option<Result<PathBuf, Fault>>>,
    stage: Stage,
}

impl Met {
    /// None when this exe has nothing to ask.
    pub fn new(meeting: Meeting, outside: &Outside, folder: PathBuf) -> Option<Self> {
        let (Meeting::Older(exe, installed) | Meeting::Newer(exe, installed)) = meeting else {
            return None;
        };
        Some(Self {
            exe,
            installed,
            place: outside.place.clone(),
            shop: outside.shop.clone(),
            control: outside.control.clone(),
            folder,
            own: outside.own.clone(),
            service: None,
            asked: Job::none(),
            work: Job::none(),
            stage: Stage::Ask,
        })
    }

    fn update(&mut self, ctx: &egui::Context) {
        self.stage = Stage::Working;
        let (place, shop, own) = (self.place.clone(), self.shop.clone(), self.own.clone());
        let (folder, old) = (self.folder.clone(), self.installed);
        self.work = Job::start(ctx, move || {
            let lock = crate::lock(&own)?;
            let done = setup::renew(place.as_ref(), shop.as_ref(), &folder, old);
            drop(lock);
            Some(done)
        });
    }

    fn poll(&mut self, ctx: &egui::Context) {
        if self.service.is_none() && !self.asked.runs() {
            let control = self.control.clone();
            self.asked = Job::start(ctx, move || {
                control.status() != Status::NotInstalled && !control.is_foreign()
            });
        }
        self.service = self.asked.done().or(self.service);
        match self.work.done() {
            Some(None) => self.stage = Stage::Open,
            Some(Some(Err(fault))) => self.stage = Stage::Failed(fault),
            Some(Some(Ok(_))) => self.start(),
            None => {}
        }
    }

    /// The installed one goes on after this window.
    fn start(&mut self) {
        setup::start_next(self.exe.clone(), Some(HERE));
        self.stage = Stage::Ask;
    }

    fn older(&mut self, ctx: &egui::Context) -> Option<usize> {
        let mut answer = None;
        modal(ctx, "older", |ui| {
            let title = trf!("Máy này đã cài bản {}", "Version {} is installed", self.installed);
            let below = trf!(
                "Tệp bạn vừa mở là bản {}, mới hơn.",
                "The file you opened is version {}, which is newer.",
                Version::own()
            );
            head(ui, icons::REFRESH, violet(), &title, &below);
            say(
                ui,
                tr(
                    "Cập nhật sẽ thay bản đã cài bằng bản này. Trước đó phần mềm chép dữ liệu ra \
                     một bản dự phòng.",
                    "Updating puts this version in the place of the installed one. Before that \
                     the app makes a copy of the data.",
                ),
            );
            if self.service == Some(true) {
                let text = tr(
                    "Giám sát đang bật, nên Windows sẽ hỏi quyền quản trị để thay dịch vụ nền.",
                    "Monitoring is on, so Windows will ask for administrator rights to replace \
                     the service.",
                );
                tip(ui, icons::SHIELD, text);
            }
            let update = trf!("Cập nhật lên {}", "Update to {}", Version::own());
            answer = actions(
                ui,
                &[
                    action(Kind::Secondary, tr("Mở bản đã cài", "Open the installed one"), true),
                    action(Kind::Primary, &update, true).icon(icons::REFRESH),
                ],
            );
        });
        answer
    }

    fn newer(&mut self, ctx: &egui::Context) -> Option<usize> {
        let mut answer = None;
        modal(ctx, "newer", |ui| {
            let title = tr("Tệp này là bản cũ", "This file is an old version");
            let below = trf!(
                "Tệp là bản {}, còn máy này đã cài bản {}.",
                "The file is version {}, and version {} is installed.",
                Version::own(),
                self.installed
            );
            head(ui, icons::WARNING, Tone::Warning.colors(), title, &below);
            say(
                ui,
                tr(
                    "Bản cũ có thể không đọc được dữ liệu của bản mới, nên phần mềm chỉ mở bản \
                     đã cài.",
                    "An old version may not be able to read the data of a new one, so only the \
                     installed one opens.",
                ),
            );
            let open = tr("Mở bản đã cài", "Open the installed one");
            answer = actions(
                ui,
                &[
                    action(Kind::Secondary, tr("Đóng", "Close"), true),
                    action(Kind::Primary, open, true),
                ],
            );
        });
        answer
    }

    fn is_open(&mut self, ctx: &egui::Context) -> Option<usize> {
        let mut answer = None;
        modal(ctx, "still-open", |ui| {
            let title = tr("Bản đã cài đang mở", "The installed app is open");
            let below = tr(
                "Hãy đóng cửa sổ BS IP Scanner rồi thử lại.",
                "Close the window of BS IP Scanner and try again.",
            );
            head(ui, icons::WARNING, Tone::Warning.colors(), title, below);
            answer = again(ui);
        });
        answer
    }

    fn failed(&mut self, ctx: &egui::Context, fault: &Fault) -> Option<usize> {
        let mut answer = None;
        modal(ctx, "renew-failed", |ui| {
            if let Fault::DoesNotStart(why) = fault {
                let (title, below) = does_not_start(Version::own(), self.installed);
                head(ui, icons::WARNING, Tone::Warning.colors(), &title, &below);
                let label = tr("Xem lý do", "Show why");
                let open_it = tr("Mở bản đã cài", "Open the installed one");
                let list = [
                    action(Kind::Secondary, label, true).icon(icons::FILE),
                    action(Kind::Primary, open_it, true),
                ];
                match actions(ui, &list) {
                    Some(0) => open::text(why),
                    Some(_) => answer = Some(0),
                    None => {}
                }
                return;
            }
            let title = tr("Chưa cập nhật được", "The update did not work");
            let below = tr(
                "Bản đã cài và dữ liệu không bị ảnh hưởng.",
                "The installed version and your data are not affected.",
            );
            head(ui, icons::WARNING, Tone::Warning.colors(), title, below);
            match fault {
                Fault::Other(why) => small(ui, &trf!("Chi tiết: {}", "Details: {}", why)),
                _ => say(
                    ui,
                    tr(
                        "Windows không cho ghi vào thư mục cài đặt.",
                        "Windows does not let the app write into the folder.",
                    ),
                ),
            }
            answer = again(ui);
        });
        answer
    }
}

fn again(ui: &mut egui::Ui) -> Option<usize> {
    let open = tr("Mở bản đã cài", "Open the installed one");
    let list = [
        action(Kind::Secondary, open, true),
        action(Kind::Primary, tr("Thử lại", "Try again"), true).icon(icons::REFRESH),
    ];
    actions(ui, &list)
}

impl Card for Met {
    fn show(&mut self, ctx: &egui::Context) -> bool {
        self.poll(ctx);
        if setup::waits() {
            return false;
        }
        let is_newer = self.installed > Version::own();
        let stage = std::mem::replace(&mut self.stage, Stage::Ask);
        let answer = match &stage {
            Stage::Ask if is_newer => self.newer(ctx),
            Stage::Ask => self.older(ctx),
            Stage::Open => self.is_open(ctx),
            Stage::Failed(fault) => self.failed(ctx, fault),
            Stage::Working => {
                modal(ctx, "renewing", |ui| {
                    let title = tr("Đang cập nhật", "Updating");
                    let below = tr(
                        "Chép dữ liệu ra bản dự phòng và thử bản mới. Mất vài giây.",
                        "Copying the data and trying the new version. A few seconds.",
                    );
                    head(ui, icons::REFRESH, violet(), title, below);
                });
                None
            }
        };
        self.stage = stage;
        match answer {
            None => true,
            Some(0) if is_newer => false,
            Some(1) if !is_newer => {
                self.update(ctx);
                true
            }
            Some(_) => {
                self.start();
                false
            }
        }
    }

    fn is_working(&self) -> bool {
        self.work.runs()
    }

    #[cfg(debug_assertions)]
    fn step(&mut self, step: &str) {
        if step == "turn" {
            return self.update(&egui::Context::default());
        }
        self.stage = match step {
            "open" => Stage::Open,
            "failed" => Stage::Failed(Fault::Other("Access is denied. (os error 5)".into())),
            "trial" => Stage::Failed(Fault::DoesNotStart("why.txt".into())),
            _ => Stage::Ask,
        };
    }
}
