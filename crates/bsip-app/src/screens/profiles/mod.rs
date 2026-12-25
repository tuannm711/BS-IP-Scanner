//! The Profiles screen: customers, what was installed for them and how to get into it.
//!
//! Painting holds the lock of the [`crate::book::Book`]. What the user wants is collected as
//! [`Act`] and done afterwards, because most of it needs the lock again.

pub mod asks;
pub mod door;
mod files;
mod internet;
mod items;
mod network;
mod overview;
pub mod parts;
mod past;
mod ways;

use super::{empty, line};
use crate::app::{App, Then};
use crate::book::{Ask, Content8, News, Open, NOTICE};
use crate::i18n::{now, read_date, tr};
use crate::model::Row;
use crate::theme::{self, pal, Kind, Tone};
use crate::{clip, icons, open, trf};
use asks::Question;
use bsip_core::identify::Kind as IdKind;
use bsip_core::profile::code::Code;
use bsip_core::profile::history::Field;
use bsip_core::profile::search::{search, Hit};
use bsip_core::profile::{new_id, Customer, FileInfo, Item, Profile, Secret};
use bsip_core::site::Site;
use bsip_core::store::Files;
use door::{Door, State};
use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, Frame, Margin, Rect, Sense, Stroke, Ui,
};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Overview,
    Internet,
    Items,
    Network,
    Files,
    History,
}

/// What another screen wants to see here. It waits while the profiles are locked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Goal {
    /// The profile of this site, if there is one.
    Site(i64),
    /// Create a profile for this site, or without one.
    New(Option<i64>),
    /// The profile entry of this scanned device.
    Device(i64),
    Profile { customer: u64, profile: u64 },
    /// A search result.
    Part { customer: u64, profile: u64, tab: Tab, item: u64 },
}

/// What the screen keeps while the profiles are locked: nothing of their content.
#[derive(Default)]
pub struct ProfilesUi {
    pub door: Door,
    goal: Option<Goal>,
    /// The password was removed from the clipboard at this time.
    cleared: Option<Instant>,
    /// They were locked, so the window has to forget what it remembers of them.
    forget: bool,
}

/// What the screen shows of the open profiles.
#[derive(Default)]
pub struct OpenUi {
    /// The chosen customer and its profile.
    pub chosen: Option<(u64, u64)>,
    pub tab: Tab,
    pub search: String,
    /// The chosen device.
    pub item: u64,
    pub past: past::Filter,
    /// The site that was open when a profile was chosen.
    site: i64,
    pub ask: Option<Question>,
    /// Passwords typed into the question, and whether the last one was wrong.
    pub typed: [Secret; 3],
    pub wrong: bool,
    /// A save is on its way. The next one has to start from its result.
    pub saving: bool,
    /// The save that is on its way does not end the editing.
    keep_editing: bool,
    /// What to show once a new customer is saved.
    after: Option<Goal>,
    /// Files that were read meanwhile.
    waiting: Vec<(u64, Vec<(String, Content8)>)>,
}

impl OpenUi {
    pub fn wipe(&mut self) {
        self.search.wipe();
        if let Some(ask) = &mut self.ask {
            ask.wipe();
        }
    }

    pub fn ask(&mut self, question: Question) {
        self.ask = Some(question);
        self.typed = Default::default();
        self.wrong = false;
    }

    fn choose(&mut self, customer: u64, profile: u64, site: i64) {
        if self.chosen != Some((customer, profile)) {
            (self.tab, self.item) = (Tab::Overview, 0);
        }
        self.chosen = Some((customer, profile));
        self.site = site;
    }
}

/// What the user wants, done when the book is free again.
pub enum Act {
    Go(Then),
    /// Something for the thread of the database.
    Ask(Ask),
    /// The same, when it takes a moment because a key is made from a password.
    Slow(Ask),
    /// Something that shows a dialog of Windows or reads files.
    Aside(Box<dyn FnOnce(Help) + Send>),
    /// Saves this version of a customer.
    Save(Box<Customer>, Files),
    RemoveFile { profile: u64, file: u64 },
    /// Goes on with changes that were kept when the profiles locked.
    Resume(Box<Customer>, Goal),
    CopySecret(Secret, String),
    Copy(String),
    Web(String),
    ClearClip,
    Lock,
}

/// What work on another thread gets.
pub struct Help<'a> {
    /// A dialog for files that belongs to the window.
    pub files: rfd::FileDialog,
    /// The handle of the window, for other dialogs.
    pub window: isize,
    pub ask: &'a dyn Fn(Ask),
    pub tell: &'a dyn Fn(News),
}

/// What the tabs need to know about the rest of the app.
pub struct View<'a> {
    pub site: Option<&'a Site>,
    pub sites: &'a [Site],
    /// Devices of the open site, only when the profile belongs to it.
    pub rows: &'a [Row],
}

/// The name of the place: the site when it still exists.
pub fn place(sites: &[Site], profile: &Profile) -> String {
    let site = sites.iter().find(|s| profile.site != 0 && s.key == profile.site);
    site.map_or(&profile.name, |s| &s.name).clone()
}

/// The scanned device that a profile entry stands for.
pub fn row_of<'a>(item: &Item, rows: &'a [Row]) -> Option<&'a Row> {
    if !item.linked {
        return None;
    }
    let mac = item.mac.parse().ok();
    rows.iter().filter(|r| r.device.is_some()).find(|r| match mac {
        Some(mac) => r.mac == Some(mac),
        None => r.ip.to_string() == item.address.trim(),
    })
}

/// Why a customer cannot be saved as it is.
pub fn wrong(customer: &Customer) -> Option<&'static str> {
    if customer.name.trim().is_empty() {
        return Some(tr("Khách hàng cần có tên.", "The customer needs a name."));
    }
    let dates = customer.profiles.iter().flat_map(|p| [&p.installed, &p.warranty]);
    let bad = |text: &String| !text.trim().is_empty() && read_date(text).is_none();
    if dates.into_iter().any(bad) {
        return Some(tr("Ngày cần có dạng 24/12/2026.", "Dates look like 24/12/2026."));
    }
    None
}

/// The profile of a site: customer and profile.
fn at_site(customers: &[Customer], key: i64) -> Option<(u64, u64)> {
    let all = customers.iter().flat_map(|c| c.profiles.iter().map(move |p| (c, p)));
    all.filter(|_| key != 0).find(|(_, p)| p.site == key).map(|(c, p)| (c.id, p.id))
}

impl App {
    /// Whether everything below belongs to the open profiles. Called once in every frame; true
    /// while a question about them is open.
    pub fn keep_book(&mut self, ctx: &egui::Context) -> bool {
        use egui::Event as E;
        let acted = |e: &E| {
            matches!(
                e,
                E::PointerMoved(_)
                    | E::PointerButton { .. }
                    | E::Key { .. }
                    | E::Text(_)
                    | E::Paste(_)
                    | E::Ime(_)
                    | E::MouseWheel { .. }
                    | E::Touch { .. }
            )
        };
        let is_used = ctx.input(|i| i.raw.events.iter().any(acted));
        if std::mem::take(&mut self.profiles_ui.forget) {
            parts::forget(ctx);
        }
        let now = Instant::now();
        let mut book = self.book.lock();
        if is_used {
            book.used(now);
        }
        book.idle = Duration::from_secs(u64::from(self.settings.lock_minutes) * 60);
        book.with_windows = self.settings.lock_with_windows;
        if book.open.is_some() {
            let left = book.left(now);
            let quiet = left.saturating_sub(NOTICE);
            ctx.request_repaint_after(quiet.max(Duration::from_millis(250)));
        }
        if book.clip.is_some() || book.wait(now).is_some() {
            ctx.request_repaint_after(Duration::from_millis(250));
        }
        let ready = book.open.as_mut().filter(|o| !o.ui.saving);
        let files = ready.and_then(|o| o.ui.waiting.pop());
        let asks = book.open.as_ref().is_some_and(|o| o.ui.ask.is_some());
        drop(book);
        if let Some((profile, files)) = files {
            self.attach(profile, files);
        }
        asks
    }

    pub fn show_profile(&mut self, goal: Goal) {
        let shared = self.book.clone();
        let mut book = shared.lock();
        let Some(open) = &mut book.open else {
            self.profiles_ui.goal = Some(goal);
            return;
        };
        let Open { customers, ui, .. } = &mut **open;
        let key = |id: i64| self.sites.iter().find(|s| s.id == id).map_or(0, |s| s.key);
        let mut part = None;
        let found = match goal {
            Goal::Site(id) => at_site(customers, key(id)),
            Goal::New(site) => {
                let question = asks::new_customer(&self.sites, customers, site);
                ui.ask(question);
                return;
            }
            Goal::Device(id) => {
                let found = at_site(customers, key(self.settings.site));
                let row = self.rows.iter().find(|r| r.device == Some(id));
                if let (Some((c, p)), Some(row)) = (found, row) {
                    let customer = customers.iter().find(|x| x.id == c);
                    let profile = customer.and_then(|c| c.profile(p));
                    let item = profile.and_then(|p| ways::item_of(p, row));
                    match item {
                        Some(item) => part = Some((Tab::Items, item.id)),
                        None => {
                            part = Some((Tab::Items, 0));
                            ui.ask(asks::new_item(Some(row)));
                        }
                    }
                }
                found
            }
            Goal::Profile { customer, profile } => Some((customer, profile)),
            Goal::Part { customer, profile, tab, item } => {
                part = Some((tab, item));
                Some((customer, profile))
            }
        };
        let Some((customer, profile)) = found else {
            (ui.chosen, ui.site) = (None, self.settings.site);
            return;
        };
        let site = customers.iter().find(|c| c.id == customer).and_then(|c| c.profile(profile));
        let site = site.map_or(0, |p| p.site);
        let site = self.sites.iter().find(|s| site != 0 && s.key == site).map(|s| s.id);
        ui.choose(customer, profile, site.unwrap_or(self.settings.site));
        if let Some((tab, item)) = part {
            (ui.tab, ui.item) = (tab, item);
        }
        drop(book);
        // Its devices are those of its site.
        if let Some(site) = site.filter(|id| *id != self.settings.site) {
            self.open_site(site);
        }
    }

    pub fn book_news(&mut self, news: News) {
        let shared = self.book.clone();
        let mut book = shared.lock();
        let key_is_kept = book.key_is_kept;
        let open = book.open.as_mut().map(|o| &mut o.ui);
        let mut toast = None;
        match (news, open) {
            (News::Opened { damaged, draft }, Some(ui)) => {
                self.profiles_ui.door = Door::default();
                let has_draft = draft.is_some();
                if let Some(draft) = draft {
                    ui.ask(Question::Draft(draft));
                }
                drop(book);
                let site = Goal::Site(self.settings.site);
                let goal = self.profiles_ui.goal.take().filter(|_| !has_draft).unwrap_or(site);
                self.show_profile(goal);
                if damaged > 0 {
                    let text = trf!(
                        "{} khách hàng không đọc được vì dữ liệu hỏng. Hãy lấy lại từ tệp sao lưu.",
                        "{} customers are damaged and cannot be read. Restore them from a backup.",
                        damaged
                    );
                    self.toast(text, Tone::Bad);
                } else if !key_is_kept {
                    let text = tr(
                        "Bạn chưa cất khoá khôi phục. Hãy tạo khoá mới trong Cài đặt.",
                        "You have not kept a recovery key. Make a new one in Settings.",
                    );
                    self.toast(text, Tone::Warning);
                }
                return;
            }
            (News::Wrong | News::BackupWrong(_), None) => self.profiles_ui.door.wrong = true,
            (News::Wrong, Some(ui)) => ui.wrong = true,
            (News::KeyFits(fits), _) => self.profiles_ui.door.fits = Some(fits),
            (News::Key(key), Some(ui)) => {
                ui.ask(Question::Key { key, kept: false });
                self.toast = None;
            }
            (News::Checked, Some(ui)) => {
                if let Some(ask) = &mut ui.ask {
                    ask.checked();
                }
                ui.typed = Default::default();
            }
            (News::PasswordChanged, Some(ui)) => {
                ui.ask = None;
                let text = tr("Đã đổi mật khẩu chính.", "The master password is changed.");
                toast = Some((text.into(), Tone::Good));
            }
            (News::Saved, _) => {
                if let Some(open) = &mut book.open {
                    open.ui.saving = false;
                    let goes_on = std::mem::take(&mut open.ui.keep_editing);
                    if !goes_on && open.unsaved().is_none() {
                        open.edit = None;
                    }
                }
                let text = tr("Đã lưu hồ sơ.", "The profile is saved.");
                let after = book.open.as_mut().and_then(|o| o.ui.after.take());
                drop(book);
                self.toast(text, Tone::Good);
                if let Some(goal) = after {
                    self.show_profile(goal);
                }
                return;
            }
            (News::NotSaved(customer, e), Some(ui)) => {
                (ui.saving, ui.after) = (false, None);
                if let Some(open) = &mut book.open {
                    if open.customer(customer.id).is_some() {
                        open.edit.get_or_insert(*customer);
                    }
                    open.keep_saved_files();
                }
                toast = Some((trf!("Không lưu được hồ sơ: {}", "Not saved: {}", e), Tone::Bad));
            }
            (News::Deleted(name), Some(ui)) => {
                (ui.ask, ui.chosen) = (None, None);
                toast = Some((trf!("Đã xoá hồ sơ {}", "{} is deleted", name), Tone::Good));
            }
            (News::FileSaved(name), _) => {
                toast = Some((trf!("Đã lưu {}", "{} is saved", name), Tone::Good));
            }
            (News::Printed, _) => {
                let text = tr("Đã gửi tới máy in.", "Sent to the printer.");
                toast = Some((text.into(), Tone::Good));
            }
            (News::BackedUp(name), Some(ui)) => {
                ui.ask = None;
                toast = Some((trf!("Đã sao lưu vào {}", "Saved to {}", name), Tone::Good));
            }
            (News::Imported(count), Some(ui)) => {
                ui.ask = None;
                let text = trf!("Đã lấy vào {} khách hàng", "{} customers were taken in", count);
                toast = Some((text, Tone::Good));
            }
            (News::FilesRead(profile, files, large), Some(ui)) => {
                if !files.is_empty() {
                    ui.waiting.push((profile, files));
                }
                if let Some(name) = large.first() {
                    let text = trf!(
                        "Không thêm được {}: tệp lớn hơn 50 MB hoặc không đọc được.",
                        "{} was not added: it is larger than 50 MB or cannot be read.",
                        name
                    );
                    toast = Some((text, Tone::Bad));
                }
            }
            (News::Locked, _) => {
                self.profiles_ui.door = Door::default();
                self.profiles_ui.forget = true;
            }
            (News::ClipCleared, _) => self.profiles_ui.cleared = Some(Instant::now()),
            (News::Failed(e), ui) => {
                if let Some(ui) = ui {
                    ui.saving = false;
                }
                toast = Some((trf!("Không làm được: {}", "It did not work: {}", e), Tone::Bad));
            }
            (news, Some(ui)) => {
                if let Some(ask) = &mut ui.ask {
                    ui.wrong = ask.news(news);
                } else if let News::BackupRead(name, package) = news {
                    ui.ask(asks::restore(name, package));
                }
            }
            // It was locked in the meantime.
            (_, None) => {}
        }
        drop(book);
        if let Some((text, tone)) = toast {
            self.toast(text, tone);
        }
    }

    /// Saves the customer that is being edited.
    pub fn save_profile(&mut self) {
        let edit = {
            let book = self.book.lock();
            let open = book.open.as_ref();
            open.and_then(|o| o.unsaved()).filter(|c| wrong(c).is_none()).cloned()
        };
        if let Some(edit) = edit {
            self.save_customer(edit, Files::default());
        }
    }

    fn save_customer(&mut self, mut customer: Customer, files: Files) {
        let mut book = self.book.lock();
        let Some(open) = &mut book.open else { return };
        open.ui.saving = true;
        for profile in &mut customer.profiles {
            profile.name = place(&self.sites, profile);
        }
        let vault = open.vault.clone();
        drop(book);
        self.worker.ask(Ask::Save(vault, Box::new(customer), files));
    }

    /// Keeps files that were read, at once, also while something else is being edited.
    fn attach(&mut self, id: u64, files: Vec<(String, Content8)>) {
        let time = now();
        let mut add = vec![];
        let infos: Vec<_> = files
            .into_iter()
            .map(|(name, content)| {
                let (id, size) = (new_id(), content.len() as u64);
                add.push((id, content));
                FileInfo { id, name, size, added: time, item: 0 }
            })
            .collect();
        self.change_files(id, Files { add, remove: vec![] }, |all| all.extend(infos.clone()));
    }

    /// Changes the list of files of a profile, both as it is saved and as it is edited.
    fn change_files(&mut self, id: u64, files: Files, change: impl Fn(&mut Vec<FileInfo>)) {
        let customer = {
            let mut book = self.book.lock();
            let Some(open) = &mut book.open else { return };
            if let Some(profile) = open.edit.as_mut().and_then(|c| c.profile_mut(id)) {
                change(&mut profile.files);
                open.ui.keep_editing = true;
            }
            let found = open.customers.iter().find(|c| c.profile(id).is_some()).cloned();
            let Some(mut customer) = found else { return };
            customer.profile_mut(id).into_iter().for_each(|p| change(&mut p.files));
            customer
        };
        self.save_customer(customer, files);
    }

    pub fn perform(&mut self, ctx: &egui::Context, acts: Vec<Act>) {
        for act in acts {
            match act {
                Act::Go(then) => self.attempt(then),
                Act::Ask(ask) => self.worker.ask(ask),
                Act::Slow(ask) => {
                    self.book.lock().busy = true;
                    self.worker.ask(ask);
                }
                Act::Aside(work) => {
                    let (files, window) = (self.files.clone(), window() as isize);
                    self.worker.aside(move |ask, tell| work(Help { files, window, ask, tell }));
                }
                Act::RemoveFile { profile, file } => {
                    let files = Files { add: vec![], remove: vec![file] };
                    self.change_files(profile, files, |all| all.retain(|f| f.id != file));
                }
                Act::Resume(draft, goal) => {
                    self.show_profile(goal);
                    if let Some(open) = &mut self.book.lock().open {
                        open.edit = Some(*draft);
                        open.keep_saved_files();
                    }
                }
                Act::Save(customer, files) => self.save_customer(*customer, files),
                Act::CopySecret(secret, name) => self.copy_secret(&secret, &name),
                Act::Copy(text) => {
                    self.toast(trf!("Đã chép {}", "{} copied", text), Tone::Good);
                    ctx.copy_text(text);
                }
                Act::Web(text) => match open::typed_web(&text) {
                    Some(url) => open::page(&url),
                    None => {
                        let text = trf!(
                            "“{}” không phải địa chỉ trang web.",
                            "“{}” is not the address of a web page.",
                            text
                        );
                        self.toast(text, Tone::Bad);
                    }
                },
                Act::ClearClip => {
                    let clip = self.book.lock().clip.take();
                    if let Some(clip) = clip {
                        clip.clear();
                        self.profiles_ui.cleared = Some(Instant::now());
                    }
                }
                Act::Lock => {
                    self.profiles_ui.door = Door::default();
                    if let Some(draft) = self.book.close() {
                        self.worker.ask(draft);
                    }
                    self.profiles_ui.forget = true;
                }
            }
        }
    }

    fn copy_secret(&mut self, secret: &Secret, name: &str) {
        let until = Instant::now() + Duration::from_secs(self.settings.clip_seconds.into());
        match clip::copy_secret(window(), secret, name, until) {
            Some(clip) => {
                self.book.lock().clip = Some(clip);
                self.profiles_ui.cleared = None;
            }
            None => {
                let text = tr(
                    "Chưa chép được, chương trình khác đang giữ bộ nhớ tạm. Hãy thử lại.",
                    "Not copied, another program holds the clipboard. Please try again.",
                );
                self.toast(text, Tone::Bad);
            }
        }
    }

    pub fn profiles_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let shared = self.book.clone();
        let mut book = shared.lock();
        let mut acts = vec![];
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let title = tr("Hồ sơ", "Profiles");
        theme::at(ui, head, |ui| theme::title(ui, title));
        let x = theme::width_of(ui, title, theme::bold(25.0)) + 14.0;
        let now = Instant::now();
        let state = State { exists: book.exists, busy: book.busy, wait: book.wait(now) };
        let about = match (&book.open, state.exists) {
            (Some(_), _) => {
                tr("Chỉ mở được bằng mật khẩu chính", "Only the master password opens them")
            }
            (None, true) => tr("Đang khoá", "Locked"),
            (None, false) => tr("Chưa có hồ sơ nào", "No profile yet"),
        };
        let at = head.left_center() + vec2(x, 2.0);
        let room = if head.width() < 1000.0 { 240.0 } else { 480.0 };
        theme::text(ui.painter(), at, room, about, theme::regular(13.0), p.text2);
        let minutes = book.left(now).as_secs().div_ceil(60);
        let Some(open) = &mut book.open else {
            drop(book);
            let acts = self.door(ui, rest, state);
            self.perform(ui.ctx(), acts);
            return;
        };
        theme::at_right(ui, head, |ui| {
            let add = theme::button(Kind::Primary, tr("Thêm khách hàng", "Add a customer"));
            if ui.add(add.icon(icons::ADD)).clicked() {
                acts.push(Act::Go(Then::Profile(Goal::New(None))));
            }
            let lock = theme::button(Kind::Secondary, tr("Khoá ngay", "Lock now"));
            if ui.add(lock.icon(icons::LOCK)).clicked() {
                acts.push(Act::Lock);
            }
            let text = trf!("Tự khoá sau {} phút", "Locks in {} min", minutes);
            theme::label(ui, &text, theme::regular(13.0), p.text2);
        });
        self.follow_site(open);
        let width = if rest.width() < 1000.0 { 224.0 } else { 320.0 };
        let (left, right) = rest.split_left_right_at_x(rest.left() + width);
        self.customers(ui, left, open, &mut acts);
        self.profile(ui, right.with_min_x(right.left() + 16.0), open, &mut acts);
        drop(book);
        self.perform(ui.ctx(), acts);
    }

    /// Another site was opened in the bar above, so its profile is shown.
    fn follow_site(&self, open: &mut Open) {
        let exists = |(c, p)| open.customer(c).is_some_and(|c| c.profile(p).is_some());
        let gone = open.ui.chosen.is_some_and(|c| !exists(c));
        let busy = open.edit.is_some() || open.ui.saving;
        if open.ui.site == self.settings.site && !gone || busy {
            return;
        }
        let key = self.site().map_or(0, |s| s.key);
        let found = at_site(&open.customers, key);
        open.ui.chosen = found;
        open.ui.site = self.settings.site;
        (open.ui.tab, open.ui.item) = (Tab::Overview, 0);
    }

    /// The customers with their sites, or what the search has found.
    fn customers(&self, ui: &mut Ui, mut rect: Rect, open: &mut Open, acts: &mut Vec<Act>) {
        let p = pal();
        let Open { customers, ui: state, .. } = open;
        let top = line(&mut rect, theme::CONTROL_H, 12.0);
        let hint = match top.width() < 300.0 {
            true => tr("Tìm khách, IP, hợp đồng", "Customer, IP, contract"),
            false => tr(
                "Tìm khách, IP, tên Wi-Fi, số hợp đồng",
                "Customer, IP, Wi-Fi name, contract",
            ),
        };
        theme::at(ui, top, |ui| {
            ui.add(theme::input(&mut state.search, hint, top.width()));
        });
        theme::page(ui, rect, "customers", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            if !state.search.trim().is_empty() {
                let hits = search(customers, &state.search);
                if hits.is_empty() {
                    if nothing_found(ui, &state.search) {
                        state.search.clear();
                    }
                } else {
                    self.hits(ui, customers, &hits, acts);
                }
                return;
            }
            for c in customers.iter() {
                small_card(ui, icons::USER, &c.name, |ui| {
                    for one in &c.profiles {
                        let name = place(&self.sites, one);
                        let count =
                            trf!("{} thiết bị", "{} devices", one.items.len());
                        let about = match one.installed.trim() {
                            "" => count,
                            date => trf!("Lắp {}, {}", "Installed {}, {}", date, count),
                        };
                        let on = state.chosen == Some((c.id, one.id));
                        if entry(ui, one.id, &name, &about, on) && !on {
                            let goal = Goal::Profile { customer: c.id, profile: one.id };
                            acts.push(Act::Go(Then::Profile(goal)));
                        }
                    }
                });
            }
            let without: Vec<_> =
                self.sites.iter().filter(|s| at_site(customers, s.key).is_none()).collect();
            if !without.is_empty() {
                let title = tr("Địa điểm chưa có hồ sơ", "Sites without a profile");
                small_card(ui, icons::PLACE, title, |ui| {
                    for site in without {
                        let size = vec2(ui.available_width(), 40.0);
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        let button = theme::button(Kind::Soft, tr("Tạo hồ sơ", "Create"));
                        let button_w = button.natural_width(ui);
                        let at = rect.left_center() + vec2(8.0, 0.0);
                        let room = size.x - button_w - 20.0;
                        let font = theme::semi(13.0);
                        theme::text(ui.painter(), at, room, &site.name, font, p.text);
                        if theme::at_right(ui, rect, |ui| ui.add(button)).clicked() {
                            let goal = Goal::New(Some(site.id));
                            acts.push(Act::Go(Then::Profile(goal)));
                        }
                    }
                });
            }
        });
    }

    fn hits(&self, ui: &mut Ui, customers: &[Customer], hits: &[Hit], acts: &mut Vec<Act>) {
        let mut found: Vec<u64> = hits.iter().map(|h| h.customer).collect();
        found.dedup();
        let text = trf!(
            "{} kết quả ở {} khách hàng",
            "{} results at {} customers",
            hits.len(),
            found.len()
        );
        theme::label(ui, &text, theme::regular(12.5), pal().text2);
        for id in found {
            let Some(c) = customers.iter().find(|c| c.id == id) else { continue };
            small_card(ui, icons::USER, &c.name, |ui| {
                for (i, hit) in hits.iter().filter(|h| h.customer == id).take(50).enumerate() {
                    let first = c.profiles.first().map(|p| p.id);
                    let profile = hit.profile.or(first).and_then(|id| c.profile(id));
                    let names = [hit.name.as_str(), hit.value.as_str()];
                    let names: Vec<_> = names.into_iter().filter(|n| !n.is_empty()).collect();
                    let (tab, tab_name) = tab_of(hit.sort);
                    let place = profile.map(|p| place(&self.sites, p)).unwrap_or_default();
                    let about = format!("{place}, {tab_name}");
                    let salt = (hit.id, i as u64);
                    if entry(ui, salt, &names.join(", "), &about, false) {
                        if let Some(profile) = profile {
                            // An account belongs to a device.
                            let has = |i: &&Item| {
                                i.id == hit.id || i.accounts.iter().any(|a| a.id == hit.id)
                            };
                            let item = profile.items.iter().find(has).map_or(0, |i| i.id);
                            let (customer, profile) = (c.id, profile.id);
                            let goal = Goal::Part { customer, profile, tab, item };
                            acts.push(Act::Go(Then::Profile(goal)));
                        }
                    }
                }
            });
        }
    }

    /// The card at the right: one customer at one site.
    fn profile(&self, ui: &mut Ui, rect: Rect, open: &mut Open, acts: &mut Vec<Act>) {
        let p = pal();
        theme::card_at(ui.painter(), rect);
        let Open { customers, edit, ui: state, .. } = open;
        let chosen = state.chosen.and_then(|(c, p)| {
            let customer = customers.iter().find(|x| x.id == c)?;
            Some((customer, customer.profile(p)?))
        });
        let Some((saved, saved_profile)) = chosen else {
            let (title, text) = match self.site() {
                Some(site) => (
                    trf!("{} chưa có hồ sơ", "{} has no profile", site.name),
                    tr(
                        "Hồ sơ giữ thông tin khách hàng, tài khoản, mật khẩu và cấu hình của nơi \
                         bạn đã lắp đặt.",
                        "A profile keeps the customer, accounts, passwords and settings of a \
                         place that you installed.",
                    ),
                ),
                None => (
                    tr("Chưa chọn hồ sơ nào", "No profile is chosen").into(),
                    tr("Chọn một khách hàng ở bên trái.", "Choose a customer on the left."),
                ),
            };
            let label = tr("Tạo hồ sơ", "Create a profile");
            let button = theme::button(Kind::Primary, label).icon(icons::ADD);
            let tile = Some((icons::PROFILE, (p.accent_soft, p.accent)));
            if empty(ui, rect, tile, (&title, text), Some(button)) {
                let site = self.site().map(|s| s.id);
                acts.push(Act::Go(Then::Profile(Goal::New(site))));
            }
            return;
        };
        let mut inner = rect.shrink2(vec2(18.0, 16.0));
        let head = line(&mut inner, 42.0, 12.0);
        let mut buttons_left = head.right();
        let editing = edit.is_some();
        theme::at_right(ui, head, |ui| {
            if editing {
                theme::badge(ui, tr("Đang sửa", "Editing"), Tone::Warning);
            } else {
                let button = theme::button(Kind::Soft, tr("Sửa", "Edit")).icon(icons::EDIT);
                if ui.add_enabled(!state.saving, button).clicked() {
                    *edit = Some(saved.clone());
                }
            }
            let label = tr("Phiếu bàn giao", "Handover sheet");
            let button = theme::button(Kind::Secondary, label).icon(icons::PRINTER);
            if ui.add_enabled(!editing, button).clicked() {
                state.ask(Question::Sheet { parts: Default::default(), allowed: false });
            }
            buttons_left = ui.min_rect().left();
        });
        let room = buttons_left - head.left() - 16.0;
        let at = head.left_top() + vec2(0.0, 11.0);
        let name = place(&self.sites, saved_profile);
        theme::text(ui.painter(), at, room, &name, theme::semi(17.0), p.text);
        let at = at + vec2(0.0, 22.0);
        theme::text(ui.painter(), at, room, &saved.name, theme::regular(13.0), p.text2);

        let tabs = line(&mut inner, theme::CONTROL_H, 14.0);
        theme::at(ui, tabs, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = if tabs.width() < 600.0 { 3.0 } else { 6.0 };
                let (items, files) = (saved_profile.items.len(), saved_profile.files.len());
                let all = [
                    (Tab::Overview, tr("Tổng quan", "Overview"), 0),
                    (Tab::Internet, "Internet", 0),
                    (Tab::Items, tr("Thiết bị", "Devices"), items),
                    (Tab::Network, tr("Cấu hình mạng", "Network"), 0),
                    (Tab::Files, tr("Tệp", "Files"), files),
                    (Tab::History, tr("Lịch sử", "History"), 0),
                ];
                for (tab, label, count) in all {
                    let count = (count > 0).then_some(count);
                    if theme::chip(ui, label, count, state.tab == tab).clicked() {
                        state.tab = tab;
                    }
                }
            });
        });
        if editing {
            let foot = inner.with_min_y(inner.bottom() - theme::CONTROL_H);
            inner.max.y = foot.top() - 12.0;
            foot_buttons(ui, foot, edit, saved, state, acts);
        }
        let site = self.site().filter(|s| s.key == saved_profile.site);
        let rows = if site.is_some() { self.rows.as_slice() } else { &[] };
        let view = View { site, sites: &self.sites, rows };
        let id = saved_profile.id;
        let salt = format!("tab{:?}{id}", state.tab);
        theme::page(ui, inner, &salt, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            if let Some(edit) = edit.as_mut().filter(|c| c.profile(id).is_some()) {
                match state.tab {
                    Tab::Overview => return overview::edit(ui, &view, customers, edit, id),
                    Tab::Internet => return internet::edit(ui, edit, id),
                    Tab::Items => return items::edit(ui, &view, edit, id, state),
                    Tab::Network => return network::edit(ui, &view, edit, id),
                    // Files are saved at once, and history cannot be changed.
                    Tab::Files | Tab::History => {}
                }
            }
            let one = saved_profile;
            match state.tab {
                Tab::Overview => {
                    if overview::show(ui, &view, saved, one, acts) == overview::Wish::Delete {
                        state.ask(Question::Delete { customer: saved.id, profile: id });
                    }
                }
                Tab::Internet => {
                    if internet::show(ui, one, acts) {
                        let mut copy = saved.clone();
                        copy.profile_mut(id).into_iter().for_each(internet::add);
                        *edit = Some(copy);
                    }
                }
                Tab::Items => items::show(ui, &view, one, state, acts),
                Tab::Network => network::show(ui, &view, one, acts),
                Tab::Files => files::show(ui, one, state, acts),
                Tab::History => past::show(ui, saved, one, state, acts),
            }
        });
    }

    /// Small messages in the corner at the bottom right.
    pub fn show_notes(&mut self, ctx: &egui::Context) {
        let now = Instant::now();
        let mut acts = vec![];
        let (clip, left) = {
            let mut book = self.book.lock();
            // Something else was copied, so there is nothing left to remove.
            if book.clip.as_ref().is_some_and(|c| !c.is_ours()) {
                book.clip = None;
            }
            (book.clip.clone(), book.open.is_some().then(|| book.left(now)))
        };
        let cleared = self.profiles_ui.cleared.filter(|t| now - *t < Duration::from_secs(4));
        let locks = left.filter(|t| *t <= NOTICE);
        if clip.is_none() && cleared.is_none() && locks.is_none() {
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(250));
        let area = egui::Area::new("notes".into()).order(egui::Order::Foreground);
        area.anchor(Align2::RIGHT_BOTTOM, vec2(-24.0, -24.0)).show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            if let Some(clip) = clip {
                let title = trf!("Đã chép {}", "Copied: {}", clip.name);
                let left = clip.until.saturating_duration_since(now).as_secs() + 1;
                let text = trf!(
                    "Tự xoá khỏi bộ nhớ tạm sau {} giây",
                    "It leaves the clipboard in {} seconds",
                    left
                );
                if note(ui, icons::COPY, &title, &text, tr("Xoá ngay", "Remove now")) {
                    acts.push(Act::ClearClip);
                }
            } else if cleared.is_some() {
                let title = tr(
                    "Đã xoá mật khẩu khỏi bộ nhớ tạm",
                    "The password is gone from the clipboard",
                );
                let text = tr(
                    "Lịch sử bộ nhớ tạm của Windows không giữ lại",
                    "The clipboard history of Windows does not keep it",
                );
                note(ui, icons::CHECK, title, text, "");
            }
            if let Some(left) = locks {
                let left = left.as_secs() + 1;
                let title =
                    trf!("Hồ sơ sẽ khoá sau {} giây", "The profiles lock in {} seconds", left);
                let text = tr(
                    "Di chuột hoặc gõ phím để tiếp tục dùng",
                    "Move the mouse or press a key to go on",
                );
                if note(ui, icons::LOCK, &title, text, tr("Khoá ngay", "Lock now")) {
                    acts.push(Act::Lock);
                }
            }
        });
        self.perform(ctx, acts);
    }

    pub fn show_question(&mut self, ctx: &egui::Context) {
        let shared = self.book.clone();
        let mut book = shared.lock();
        let state = State { exists: true, busy: book.busy, wait: book.wait(Instant::now()) };
        let Some(open) = &mut book.open else { return };
        let Some(mut ask) = open.ui.ask.take() else { return };
        let mut acts = vec![];
        let keep = self.question(ctx, open, &mut ask, state, &mut acts);
        if keep && open.ui.ask.is_none() {
            open.ui.ask = Some(ask);
        } else {
            ask.wipe();
            ctx.request_repaint();
        }
        drop(book);
        self.perform(ctx, acts);
    }
}

/// The window of this thread, or null when it is not in front.
fn window() -> windows_sys::Win32::Foundation::HWND {
    // SAFETY: the call has no parameters.
    unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow() }
}

fn foot_buttons(
    ui: &mut Ui,
    foot: Rect,
    edit: &mut Option<Customer>,
    saved: &Customer,
    state: &mut OpenUi,
    acts: &mut Vec<Act>,
) {
    let Some(customer) = edit.as_ref() else { return };
    let bad = wrong(customer);
    if let Some(text) = bad {
        let color = Tone::Bad.colors().1;
        theme::text(ui.painter(), foot.left_center(), 300.0, text, theme::semi(13.0), color);
    }
    let changed = !saved.says_the_same(customer);
    let mut discard = false;
    theme::at_right(ui, foot, |ui| {
        let save = theme::button(Kind::Primary, tr("Lưu", "Save"));
        if ui.add_enabled(changed && bad.is_none() && !state.saving, save).clicked() {
            state.keep_editing = false;
            acts.push(Act::Save(Box::new(customer.clone()), Files::default()));
        }
        let label = match changed {
            true => tr("Bỏ thay đổi", "Discard"),
            false => tr("Thôi sửa", "Stop editing"),
        };
        discard = ui.add(theme::button(Kind::Secondary, label)).clicked();
    });
    if discard {
        *edit = None;
    }
}

/// A card of the left column. Returns nothing; its lines tell when they are clicked.
fn small_card(ui: &mut Ui, icon: icons::Icon, title: &str, add: impl FnOnce(&mut Ui)) {
    let p = pal();
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin { left: 8, right: 8, top: 10, bottom: 8 });
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 2.0;
        let size = vec2(ui.available_width(), 26.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = rect.left_center() + vec2(16.0, 0.0);
        theme::icon(ui.painter(), icon, at, 16.0, p.text2);
        let at = at + vec2(16.0, 0.0);
        theme::text(ui.painter(), at, size.x - 40.0, title, theme::semi(13.5), p.text);
        add(ui);
    });
}

/// A line of the left column with a second line below its name.
fn entry(ui: &mut Ui, salt: impl std::hash::Hash, name: &str, about: &str, on: bool) -> bool {
    let p = pal();
    let size = vec2(ui.available_width(), 46.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let response = ui.interact(rect, ui.id().with(("entry", salt)), Sense::click());
    let fill = match (on, response.hovered()) {
        (true, _) => p.accent_soft,
        (false, true) => p.hover,
        _ => Color32::TRANSPARENT,
    };
    ui.painter().rect_filled(rect, CornerRadius::same(8), fill);
    let at = rect.left_center() + vec2(32.0, -9.0);
    let color = if on { p.accent_dark } else { p.text };
    theme::text(ui.painter(), at, size.x - 40.0, name, theme::semi(13.0), color);
    let at = at + vec2(0.0, 18.0);
    theme::text(ui.painter(), at, size.x - 40.0, about, theme::regular(12.0), p.text2);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A small centred message with a button, in a card or a frame. True when it is clicked.
pub fn centred(
    ui: &mut Ui,
    icon: icons::Icon,
    (title, text): (&str, &str),
    button: Option<theme::Button>,
) -> bool {
    let p = pal();
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(14))
        .inner_margin(Margin::symmetric(16, 26));
    let shown = frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing.y = 10.0;
        let layout = egui::Layout::top_down(egui::Align::Center);
        ui.with_layout(layout, |ui| {
            let (at, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
            theme::icon(ui.painter(), icon, at.center(), 26.0, p.text2);
            theme::label(ui, title, theme::semi(14.0), p.text);
            theme::label(ui, text, theme::regular(13.0), p.text2);
            button.is_some_and(|b| ui.add(b).clicked())
        })
        .inner
    });
    shown.inner
}

fn nothing_found(ui: &mut Ui, text: &str) -> bool {
    let title = trf!("Không thấy “{}”", "“{}” was not found", text.trim());
    let about = tr("Mật khẩu không nằm trong phần tìm kiếm.", "Passwords are not searched.");
    let button = theme::button(Kind::Soft, tr("Xoá từ khoá", "Clear the search"));
    centred(ui, icons::SEARCH, (&title, about), Some(button))
}

/// A message in the corner. True when its button is clicked.
fn note(ui: &mut Ui, icon: icons::Icon, title: &str, text: &str, button: &str) -> bool {
    let p = pal();
    let shadow = ui.visuals().popup_shadow;
    let frame = Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0_f32, p.border))
        .corner_radius(CornerRadius::same(12))
        .shadow(shadow);
    let shown = frame.show(ui, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(418.0, 68.0), Sense::hover());
        let at = rect.left_center() + vec2(24.0, 0.0);
        theme::icon(ui.painter(), icon, at, 16.0, p.accent);
        let button = (!button.is_empty()).then(|| theme::button(Kind::Soft, button));
        let button_w = button.as_ref().map_or(0.0, |b| b.natural_width(ui) + 12.0);
        let room = rect.width() - 62.0 - button_w;
        let at = pos2(rect.left() + 45.0, rect.center().y - 10.0);
        theme::text(ui.painter(), at, room, title, theme::semi(13.5), p.text);
        let at = at + vec2(0.0, 20.0);
        theme::text(ui.painter(), at, room, text, theme::regular(12.5), p.text2);
        let right = rect.with_max_x(rect.right() - 16.0);
        button.is_some_and(|b| theme::at_right(ui, right, |ui| ui.add(b)).clicked())
    });
    shown.inner
}

/// Where a search result is shown.
fn tab_of(sort: Field) -> (Tab, &'static str) {
    match sort {
        Field::Line => (Tab::Internet, "Internet"),
        Field::Item | Field::Account => (Tab::Items, tr("Thiết bị", "Devices")),
        Field::Wifi | Field::Dhcp | Field::Forward => {
            (Tab::Network, tr("Cấu hình mạng", "Network"))
        }
        Field::File => (Tab::Files, tr("Tệp", "Files")),
        _ => (Tab::Overview, tr("Tổng quan", "Overview")),
    }
}

/// The type that a profile entry has, by its own choice or by the scan.
pub fn kind_of(item: &Item, row: Option<&Row>) -> Option<IdKind> {
    IdKind::from_code(&item.kind).or(row.and_then(|r| r.kind()))
}
