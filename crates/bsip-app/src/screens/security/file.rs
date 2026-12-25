//! The file of known weaknesses: what is on this computer, what is newer, and getting it.

use super::asks::facts;
use crate::app::{App, Dialog};
use crate::attach::size_text;
use crate::flaws::{self, About, Fault, News};
use crate::i18n::{decimal, now, tr};
use crate::screens::dialogs::{action, actions, modal, problem, violet};
use crate::screens::monitor::asks::head;
use crate::screens::scan::hint_box;
use crate::screens::settings::setting;
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::scan::StopFlag;
use eframe::egui::{self, vec2, CornerRadius, Rect, Sense, Ui};

#[derive(Default)]
enum Stage {
    #[default]
    Idle,
    Loading { have: u64, stop: StopFlag },
    Failed(Fault),
}

/// What the window knows about the file.
#[derive(Default)]
pub struct File {
    /// Its day. None until somebody has looked.
    here: Option<Option<String>>,
    latest: Option<About>,
    checking: bool,
    /// Looked for a newer one since the start of the app.
    tried: Option<i64>,
    /// The user wants to see the answer.
    asked: bool,
    stage: Stage,
}

impl File {
    pub fn is_missing(&self) -> bool {
        self.here == Some(None)
    }

    pub fn day(&self) -> Option<&str> {
        self.here.as_ref()?.as_deref()
    }

    fn is_newest(&self) -> bool {
        match (&self.latest, self.day()) {
            (Some(latest), Some(day)) => latest.date.as_str() <= day,
            _ => false,
        }
    }

    #[cfg(test)]
    pub fn can_load(&self) -> bool {
        self.latest.is_some() && !self.checking
    }

    fn is_loading(&self) -> bool {
        matches!(self.stage, Stage::Loading { .. })
    }
}

fn fault_text(fault: &Fault) -> String {
    match fault {
        Fault::NoAnswer => tr(
            "Trang phát hành không trả lời. Hãy xem lại kết nối internet, hoặc lấy từ tệp.",
            "The page of releases did not answer. Look at the internet connection, or take the \
             data from a file.",
        )
        .into(),
        Fault::Nothing => tr(
            "Trang phát hành chưa có tệp dữ liệu nào.",
            "The page of releases has no such data yet.",
        )
        .into(),
        Fault::Stopped => String::new(),
        Fault::Untrusted => tr(
            "Chữ ký của tệp không khớp, nên phần mềm đã bỏ tệp đó. Dữ liệu cũ vẫn giữ.",
            "The signature of the file is wrong, so it was thrown away. The old data stays.",
        )
        .into(),
        Fault::Older => tr(
            "Tệp này cũ hơn dữ liệu đang có, nên phần mềm giữ dữ liệu đang có.",
            "This file is older than the data on this computer, which stays.",
        )
        .into(),
        Fault::Other(e) => trf!("Không lưu được dữ liệu: {}", "The data was not saved: {}", e),
    }
}

impl App {
    pub fn open_file_dialog(&mut self) {
        self.dialog = Some(Dialog::FlawFile);
        if matches!(self.file.stage, Stage::Failed(_)) {
            self.file.stage = Stage::Idle;
        }
        self.look_for_file(true);
    }

    fn look_for_file(&mut self, asked: bool) {
        self.file.asked |= asked;
        if !self.file.checking && !self.file.is_loading() {
            self.file.checking = true;
            self.file.tried = Some(now());
            self.worker.check_flaws();
        }
    }

    fn load_file(&mut self) {
        let stop = self.worker.fetch_flaws(self.folder.clone());
        self.file.stage = Stage::Loading { have: 0, stop };
    }

    /// Looks for newer data once a week. Never before the user has fetched it once: then the app
    /// has no reason to ask anybody.
    pub(crate) fn keep_file(&mut self) {
        let wanted = self.settings.flaws_auto && self.settings.flaws_compare;
        if !wanted || self.file.day().is_none() || !self.worker.shop().asks_alone() {
            return;
        }
        let last = self.file.tried.unwrap_or(0).max(self.settings.flaws_checked);
        if now() - last >= flaws::EVERY {
            self.look_for_file(false);
        }
    }

    pub(crate) fn file_news(&mut self, news: News) {
        let is_shown = matches!(self.dialog, Some(Dialog::FlawFile));
        match news {
            News::Here(day) => self.file.here = Some(day),
            News::Checked(answer) => {
                self.file.checking = false;
                let asked = std::mem::take(&mut self.file.asked);
                match answer {
                    Ok(about) => {
                        self.settings.flaws_checked = now();
                        self.settings.flaws_known = about.date.clone();
                        self.file.latest = Some(about);
                        if !asked && !self.file.is_newest() && !self.file.is_loading() {
                            self.load_file();
                        }
                    }
                    // Nobody waits for an answer that the app wanted for itself.
                    Err(fault) if asked => self.file.stage = Stage::Failed(fault),
                    Err(_) => {}
                }
            }
            News::Loaded(bytes) => {
                if let Stage::Loading { have, .. } = &mut self.file.stage {
                    *have = bytes;
                }
            }
            News::Fetched(Ok(())) => {
                self.file.stage = Stage::Idle;
                let text = tr("Đã cập nhật dữ liệu lỗ hổng.", "The list of weaknesses is new.");
                self.toast(text, Tone::Good);
            }
            News::Fetched(Err(Fault::Stopped)) => self.file.stage = Stage::Idle,
            News::Fetched(Err(fault)) => {
                if !is_shown {
                    self.toast(fault_text(&fault), Tone::Bad);
                }
                self.file.stage = Stage::Failed(fault);
            }
        }
    }
}

pub(in crate::screens) fn progress_bar(ui: &mut Ui, share: f32) {
    let p = pal();
    let size = vec2(ui.available_width(), 8.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), p.hover);
    let done = Rect::from_min_size(rect.min, vec2(rect.width() * share.clamp(0.0, 1.0), 8.0));
    ui.painter().rect_filled(done, CornerRadius::same(4), p.accent_fill);
}

pub fn show(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let mut answer = None;
    let (mut stop, mut import) = (false, false);
    let closed = modal(ctx, "flaw-file", |ui| {
        let title = tr("Dữ liệu lỗ hổng", "Known weaknesses");
        let about = tr(
            "Đối chiếu ngay trên máy này. Tên và phiên bản phần mềm của khách không được gửi đi \
             đâu.",
            "They are compared on this computer. No names or versions of anybody's software are \
             sent.",
        );
        head(ui, icons::DATA, violet(), title, about);
        let day = |date: &str| trf!("Ngày {}", "{}", flaws::day(date));
        let here = match app.file.day() {
            Some(date) => day(date),
            None => tr("Chưa có", "Nothing yet").into(),
        };
        let latest = match &app.file.latest {
            _ if app.file.checking => tr("Đang hỏi trang phát hành", "Asking").to_string(),
            Some(a) => trf!("{}, tải về {}", "{}, {} to fetch", day(&a.date), size_text(a.size)),
            None => tr("Chưa rõ", "Unknown").into(),
        };
        facts(
            ui,
            &[
                (tr("Trên máy này", "On this computer"), here),
                (tr("Mới nhất", "The newest"), latest),
                (
                    tr("Nguồn", "Source"),
                    tr("NVD của Mỹ và danh sách của CISA", "The NVD and the list of CISA").into(),
                ),
                (
                    tr("Tải từ", "Fetched from"),
                    tr("Trang phát hành của BS IP Scanner", "The releases of BS IP Scanner").into(),
                ),
            ],
        );
        match &app.file.stage {
            Stage::Loading { have, .. } => {
                let size = app.file.latest.as_ref().map_or(0, |a| a.size);
                let megabytes = decimal(*have as f32 / 1e6);
                let text = match size {
                    0 => trf!("Đang tải, đã có {} MB", "Loading, {} MB so far", megabytes),
                    size => trf!(
                        "Đang tải, {} trên {}",
                        "Loading, {} of {}",
                        megabytes,
                        size_text(size)
                    ),
                };
                theme::label(ui, &text, theme::regular(13.0), p.text2);
                progress_bar(ui, *have as f32 / size.max(1) as f32);
            }
            Stage::Failed(fault) => problem(ui, &fault_text(fault)),
            Stage::Idle => {}
        }
        let name = tr("Tự tải khi có bản mới", "Fetch new data by itself");
        let about = tr("Mỗi tuần một lần, khi mở phần mềm", "Once a week, when the app is open");
        setting(ui, name, about, |ui| {
            theme::toggle(ui, &mut app.settings.flaws_auto);
        });
        let text = tr(
            "Tệp có chữ ký. Chữ ký không khớp thì phần mềm bỏ tệp đó và giữ dữ liệu cũ.",
            "The file is signed. If the signature is wrong, the app keeps the old data.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::SHIELD), text);
        if app.file.is_loading() {
            let list = [
                action(Kind::Secondary, tr("Dừng", "Stop"), true).icon(icons::STOP),
                action(Kind::Soft, tr("Ẩn đi", "Hide"), true),
            ];
            answer = actions(ui, &list);
            stop = answer == Some(0);
        } else {
            let label = match app.file.is_newest() {
                true => tr("Đã là bản mới nhất", "This is the newest"),
                false => tr("Tải về", "Download"),
            };
            let ready = !app.file.is_newest() && !app.file.checking;
            let list = [
                action(Kind::Secondary, tr("Lấy từ tệp", "From a file"), true).icon(icons::FILE),
                action(Kind::Primary, label, true).icon(icons::DOWNLOAD).enabled(ready),
            ];
            match actions(ui, &list) {
                Some(0) => import = true,
                Some(_) => app.load_file(),
                None => {}
            }
        }
        let text = tr(
            "Phần mềm này không do NVD hay CISA xác nhận.",
            "This app is not endorsed or certified by the NVD or CISA.",
        );
        theme::label(ui, text, theme::regular(12.5), p.text2);
    });
    if stop {
        if let Stage::Loading { stop, .. } = &app.file.stage {
            stop.stop();
        }
        return true;
    }
    if import {
        let name = tr("Dữ liệu lỗ hổng", "Known weaknesses");
        let files = app.files.clone().add_filter(name, &["dat"]);
        app.worker.import_flaws(files, app.folder.clone());
    }
    answer.is_none() && !closed
}
