//! Questions about open profiles. They live in the [`crate::book::Open`], so that locking takes
//! them away together with everything typed into them.

use super::door::{new_password, wrong_line, State};
use super::parts::{self, fields, head, share};
use super::ways::{has_row, item_from};
use super::{at_site, items, place, wrong, Act, Goal};
use crate::app::App;
use crate::book::{Ask, News, Open};
use crate::i18n::{date, now, tr};
use crate::icons;
use crate::model::Row;
use crate::screens::dialogs::{action, actions, modal, problem, violet};
use crate::screens::scan::hint_box;
use crate::sheet::{self, Parts, Piece, Sheet, Style};
use crate::theme::{self, pal, Kind, Tone};
use crate::{attach, trf};
use bsip_core::profile::backup::{Choice, Content, Package};
use bsip_core::profile::code::Code;
use bsip_core::profile::vault::RecoveryKey;
use bsip_core::profile::{new_id, Account, Contact, Customer, Item, Profile, Secret};
use bsip_core::site::Site;
use bsip_core::store::Files;
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, Frame, Id, Margin, Rect, Sense, Stroke, StrokeKind,
    Ui,
};
use std::path::PathBuf;

pub enum Question {
    /// A recovery key, shown once.
    Key { key: RecoveryKey, kept: bool },
    /// Change the master password.
    Password,
    /// Make a new recovery key.
    NewKey,
    Customer(Box<NewCustomer>),
    Item(Box<NewItem>),
    Delete { customer: u64, profile: u64 },
    DeleteFile { profile: u64, file: u64, name: String },
    /// Changes that were not saved when the profiles locked.
    Draft(Box<Customer>),
    Sheet { parts: Parts, allowed: bool },
    Preview { parts: Parts, sheet: Sheet, page: usize },
    Backup { only: bool, files: bool, path: String, exists: bool },
    Restore(Box<Restore>),
}

pub struct NewCustomer {
    /// Add the profile to this customer instead of a new one.
    existing: u64,
    customer: Customer,
    contact: Contact,
    profile: Profile,
}

pub struct NewItem {
    from_scan: bool,
    device: i64,
    item: Item,
}

pub struct Restore {
    name: String,
    /// Away while the thread of the database tries the password.
    package: Option<Box<Package>>,
    created: i64,
    content: Option<Box<Content>>,
    choice: Choice,
}

impl Question {
    /// The master password was right.
    pub fn checked(&mut self) {
        if let Question::Sheet { allowed, .. } = self {
            *allowed = true;
        }
    }

    /// Takes an answer that belongs to it. True when a password was wrong.
    pub fn news(&mut self, news: News) -> bool {
        match (self, news) {
            (Question::Backup { path, exists, .. }, News::Picked(picked)) => {
                // The dialog of Windows has asked already.
                (*path, *exists) = (picked.display().to_string(), true);
            }
            (Question::Backup { exists, .. }, News::FileExists) => *exists = true,
            (Question::Restore(r), News::BackupWrong(package)) => {
                r.package = Some(package);
                return true;
            }
            (Question::Restore(r), News::BackupOpened(content)) => r.content = Some(content),
            _ => {}
        }
        false
    }

    pub fn wipe(&mut self) {
        match self {
            Question::Customer(c) => {
                c.customer.wipe();
                c.contact.wipe();
                c.profile.wipe();
            }
            Question::Item(i) => i.item.wipe(),
            Question::Draft(c) => c.wipe(),
            Question::Restore(r) => {
                r.content.iter_mut().for_each(|c| c.customers.wipe());
            }
            _ => {}
        }
    }
}

pub fn new_customer(sites: &[Site], customers: &[Customer], site: Option<i64>) -> Question {
    let free = |s: &&Site| at_site(customers, s.key).is_none();
    let wanted = site.and_then(|id| sites.iter().find(|s| s.id == id)).filter(free);
    let site = wanted.or_else(|| sites.iter().find(free)).map_or(0, |s| s.key);
    let profile = Profile { installed: date(now()), ..Profile::new(site, "") };
    Question::Customer(Box::new(NewCustomer {
        existing: 0,
        customer: Customer::new(""),
        contact: Contact { id: new_id(), ..Contact::default() },
        profile,
    }))
}

pub fn new_item(row: Option<&Row>) -> Question {
    let account = Account { id: new_id(), ..Account::default() };
    let empty = Item { id: new_id(), accounts: vec![account], ..Item::default() };
    let item = row.map_or(empty, |r| item_from(r, ""));
    let device = row.and_then(|r| r.device).unwrap_or(0);
    Question::Item(Box::new(NewItem { from_scan: true, device, item }))
}

pub fn backup() -> Question {
    let day = crate::i18n::iso_date(now());
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
    let name = trf!("ho-so-{}.bsip", "profiles-{}.bsip", day);
    let path = home.join("Documents").join(name).display().to_string();
    Question::Backup { only: false, files: true, path, exists: false }
}

pub fn pick_backup() -> Act {
    Act::Aside(Box::new(|help| {
        let files = help.files.add_filter("BS IP Scanner", &["bsip"]);
        if let Some(path) = files.pick_file() {
            (help.ask)(Ask::ReadBackup(path));
        }
    }))
}

pub fn restore(name: String, package: Box<Package>) -> Question {
    let created = package.created;
    let choice = Choice::Keep;
    let package = Some(package);
    Question::Restore(Box::new(Restore { name, package, created, content: None, choice }))
}

/// Prints or saves a sheet on its own thread.
fn paper(sheet: Sheet, pdf: bool) -> Act {
    Act::Aside(Box::new(move |help| {
        let result = if pdf {
            let name = attach::safe_name(&format!("{}.pdf", sheet.name));
            let files = help.files.add_filter("PDF", &["pdf"]).set_file_name(name);
            let Some(path) = files.save_file() else { return };
            let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            crate::print::save_pdf(&sheet, &path).map(|()| Some(News::FileSaved(name)))
        } else {
            let window = help.window as *mut std::ffi::c_void;
            crate::print::print(&sheet, window).map(|done| done.then_some(News::Printed))
        };
        match result {
            Ok(news) => news.into_iter().for_each(help.tell),
            Err(e) => (help.tell)(News::Failed(e.to_string())),
        }
    }))
}

fn font(style: Style, scale: f32) -> egui::FontId {
    let size = style.size() * scale;
    match style {
        Style::Title | Style::Head | Style::Score => theme::semi(size),
        Style::Body | Style::Small => theme::regular(size),
        Style::Code | Style::Key => theme::mono(size),
    }
}

pub fn measure(ctx: &egui::Context) -> impl Fn(&str, Style) -> f32 + '_ {
    |text, style| {
        // Larger than on the screen, so that rounding matters less.
        let galley = |f: &egui::text::Fonts| {
            f.layout_no_wrap(text.into(), font(style, 2.0), Color32::BLACK).size().x
        };
        ctx.fonts(galley) / 2.0
    }
}

fn cancel<'a>() -> crate::screens::dialogs::Action<'a> {
    action(Kind::Secondary, tr("Huỷ", "Cancel"), true)
}

impl App {
    /// Paints the question. False when it is answered or left.
    pub fn question(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        ask: &mut Question,
        state: State,
        acts: &mut Vec<Act>,
    ) -> bool {
        match ask {
            Question::Key { key, kept } => show_key(ctx, key, kept, acts),
            Question::Password => password(ctx, open, state, acts),
            Question::NewKey => new_key(ctx, open, state, acts),
            Question::Customer(new) => self.ask_customer(ctx, open, new, acts),
            Question::Item(new) => self.ask_item(ctx, open, new, acts),
            Question::Delete { customer, profile } => {
                self.ask_delete(ctx, open, (*customer, *profile), state, acts)
            }
            Question::DeleteFile { profile, file, name } => {
                delete_file(ctx, *profile, *file, name, acts)
            }
            Question::Draft(draft) => draft_found(ctx, open, draft, acts),
            Question::Sheet { parts, allowed } => {
                self.ask_sheet(ctx, open, (parts, allowed), state, acts)
            }
            Question::Preview { parts, sheet, page } => {
                preview(ctx, open, *parts, sheet, page, acts)
            }
            Question::Backup { only, files, path, exists } => {
                self.ask_backup(ctx, open, (only, files, path, exists), state, acts)
            }
            Question::Restore(r) => ask_restore(ctx, open, r, state, acts),
        }
    }

    fn ask_customer(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        new: &mut NewCustomer,
        acts: &mut Vec<Act>,
    ) -> bool {
        let mut answer = None;
        let customers = &open.customers;
        let mut ready = None;
        let closed = modal(ctx, "new-customer", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let is_new = new.existing == 0;
            let title = match is_new {
                true => tr("Thêm khách hàng", "Add a customer"),
                false => tr("Thêm địa điểm cho khách hàng", "Add a site to a customer"),
            };
            let about =
                tr("Các phần còn lại điền dần sau cũng được.", "The rest can follow later.");
            head(ui, icons::USER, violet(), title, about);
            let width = ui.available_width();
            if !customers.is_empty() {
                let first = (0, tr("Khách hàng mới", "A new customer").to_string());
                let all = customers.iter().map(|c| (c.id, c.name.clone()));
                let all: Vec<_> = std::iter::once(first).chain(all).collect();
                let label = (tr("Khách hàng", "Customer"), "customer");
                parts::select(ui, label, width, &mut new.existing, &all);
            }
            if is_new {
                let mut list = [
                    (tr("Tên khách hàng", "Name of the customer"), &mut new.customer.name, false),
                    (tr("Địa chỉ", "Address"), &mut new.customer.address, false),
                ];
                fields(ui, 2, &mut list);
            }
            let free = self.sites.iter().filter(|s| at_site(customers, s.key).is_none());
            let mut sites: Vec<_> = free.map(|s| (s.key, s.name.clone())).collect();
            sites.push((0, tr("Không gắn với địa điểm nào", "No site").into()));
            let label = (tr("Địa điểm trong phần mềm", "Site in this app"), "new-site");
            parts::select(ui, label, width, &mut new.profile.site, &sites);
            if new.profile.site == 0 {
                let label = tr("Tên nơi lắp đặt", "Name of the place");
                parts::field(ui, label, &mut new.profile.name, width, false);
            }
            if is_new {
                let title = tr("Người liên hệ đầu tiên", "First contact");
                theme::label(ui, title, theme::semi(14.0), pal().text);
                let c = &mut new.contact;
                let mut list = [
                    (tr("Tên", "Name"), &mut c.name, false),
                    (tr("Điện thoại", "Phone"), &mut c.phone, true),
                    (tr("Vai trò", "Role"), &mut c.role, false),
                    ("Email", &mut c.email, true),
                ];
                fields(ui, 2, &mut list);
            }
            let mut list = [
                (tr("Ngày lắp", "Installed"), &mut new.profile.installed, true),
                (tr("Hết bảo hành", "Warranty until"), &mut new.profile.warranty, true),
            ];
            fields(ui, 2, &mut list);
            let mut all = match customers.iter().find(|c| c.id == new.existing) {
                Some(c) => c.clone(),
                None => new.customer.clone(),
            };
            let c = &new.contact;
            if is_new && [&c.name, &c.phone, &c.role, &c.email].iter().any(|t| !t.is_empty()) {
                all.contacts.push(c.clone());
            }
            all.profiles.push(new.profile.clone());
            let nameless = new.profile.site == 0 && new.profile.name.trim().is_empty();
            let bad = wrong(&all);
            if let Some(text) = bad.filter(|_| !all.name.trim().is_empty()) {
                problem(ui, text);
            }
            let go = action(Kind::Primary, tr("Tạo hồ sơ", "Create the profile"), true);
            let usable = bad.is_none() && !nameless && !open.ui.saving;
            answer = actions(ui, &[cancel(), go.enabled(usable)]);
            ready = Some(all);
        });
        if let (Some(1), Some(customer)) = (answer, ready) {
            open.ui.after = Some(Goal::Profile { customer: customer.id, profile: new.profile.id });
            open.ui.search.clear();
            acts.push(Act::Save(Box::new(customer), Files::default()));
        }
        answer.is_none() && !closed
    }

    fn ask_item(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        new: &mut NewItem,
        acts: &mut Vec<Act>,
    ) -> bool {
        let Some((customer, profile)) = open.ui.chosen else { return false };
        let version = open.edit.as_ref().filter(|e| e.id == customer);
        let Some(saved) = version.or(open.customer(customer)).cloned() else { return false };
        let Some(one) = saved.profile(profile) else { return false };
        let mut answer = None;
        let here = self.site().is_some_and(|s| s.key == one.site);
        let closed = modal(ctx, "new-item", |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let about = format!("{}, {}", place(&self.sites, one), saved.name);
            head(ui, icons::ADD, violet(), tr("Thêm thiết bị", "Add a device"), &about);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let choices = [
                    (true, tr("Từ kết quả quét", "From the scan")),
                    (false, tr("Nhập tay", "Type it")),
                ];
                if theme::choice(ui, &mut new.from_scan, &choices) {
                    let Question::Item(empty) = new_item(None) else { return };
                    (new.item, new.device) = (empty.item, 0);
                }
            });
            let width = ui.available_width();
            if new.from_scan {
                let rows = self.rows.iter().filter(|r| here && !has_row(one, r));
                let name = |r: &Row| {
                    let kind = r.kind().map(crate::screens::about::kind_name).unwrap_or_default();
                    let name = r.name.clone().unwrap_or_default();
                    let parts = [r.ip.to_string(), name, kind.into()];
                    parts.into_iter().filter(|t| !t.is_empty()).collect::<Vec<_>>().join(", ")
                };
                let mut all: Vec<_> =
                    rows.filter_map(|r| Some((r.device?, name(r)))).collect();
                let first = match all.is_empty() {
                    true => tr("Chưa có thiết bị nào để chọn", "There is no device to choose"),
                    false => tr("Chọn một thiết bị", "Choose a device"),
                };
                all.insert(0, (0, first.into()));
                let label = (tr("Thiết bị đã quét", "Scanned device"), "scanned");
                if parts::select(ui, label, width, &mut new.device, &all) {
                    let row = self.rows.iter().find(|r| r.device == Some(new.device));
                    let details = self.data.devices.iter().find(|d| d.id == new.device);
                    let place = details.map_or("", |d| &d.details.location);
                    if let Some(row) = row {
                        new.item = item_from(row, place);
                    }
                }
            }
            let item = &mut new.item;
            let half = share(ui, 2);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                parts::field(ui, tr("Tên gọi", "Name"), &mut item.name, half, false);
                parts::kind_field(ui, Id::new("new-kind"), half, &mut item.kind);
            });
            let mut list = [
                ("Model", &mut item.model, false),
                ("Serial", &mut item.serial, true),
                (tr("Vị trí", "Place"), &mut item.place, false),
                (tr("Trang quản lý", "Web page"), &mut item.web, true),
            ];
            fields(ui, 2, &mut list);
            if !new.from_scan {
                let label = tr("Địa chỉ", "Address");
                parts::field(ui, label, &mut item.address, width, true);
            }
            items::accounts(ui, &mut item.accounts, false);
            let text = tr(
                "Phần mềm chỉ cất tài khoản để bạn xem lại, không tự đăng nhập vào thiết bị.",
                "The app only keeps the account for you. It never logs in to the device.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
            let go = action(Kind::Primary, tr("Thêm vào hồ sơ", "Add to the profile"), true);
            let chosen = !new.from_scan || new.device != 0;
            let usable = chosen && !item.name.trim().is_empty() && !open.ui.saving;
            answer = actions(ui, &[cancel(), go.enabled(usable)]);
        });
        if answer == Some(1) {
            let mut item = new.item.clone();
            item.accounts.retain(|a| !a.user.trim().is_empty() || !a.password.is_empty());
            (open.ui.item, open.ui.tab) = (item.id, super::Tab::Items);
            if let Some(one) = open.edit.as_mut().and_then(|e| e.profile_mut(profile)) {
                one.items.push(item);
            } else {
                let mut saved = saved.clone();
                saved.profile_mut(profile).into_iter().for_each(|p| p.items.push(item.clone()));
                acts.push(Act::Save(Box::new(saved), Files::default()));
            }
        }
        answer.is_none() && !closed
    }

    fn ask_delete(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        (customer, profile): (u64, u64),
        state: State,
        acts: &mut Vec<Act>,
    ) -> bool {
        let found = open.customer(customer).and_then(|c| Some((c, c.profile(profile)?)));
        let Some((_, one)) = found else { return false };
        let name = place(&self.sites, one);
        let text = trf!(
            "{} thiết bị, {} mạng Wi-Fi, {} tệp và toàn bộ lịch sử mật khẩu sẽ mất. Không lấy \
             lại được nếu chưa sao lưu.",
            "{} devices, {} Wi-Fi networks, {} files and all earlier passwords will be gone. \
             Without a backup they cannot come back.",
            one.items.len(),
            one.network.wifi.len(),
            one.files.len()
        );
        let last = open.customer(customer).is_some_and(|c| c.profiles.len() == 1);
        let ui_state = &mut open.ui;
        let mut answer = None;
        let closed = modal(ctx, "delete-profile", |ui| {
            let title = trf!("Xoá hồ sơ {}?", "Delete the profile {}?", name);
            head(ui, icons::TRASH, Tone::Bad.colors(), &title, &text);
            let text = match last {
                true => tr(
                    "Đây là hồ sơ duy nhất nên khách hàng cũng bị xoá. Địa điểm, dải IP và các \
                     lần quét vẫn được giữ.",
                    "It is the only profile, so the customer is deleted too. The site, its \
                     ranges and scans stay.",
                ),
                false => tr(
                    "Địa điểm, dải IP và các lần quét vẫn được giữ.",
                    "The site, its ranges and scans stay.",
                ),
            };
            theme::label(ui, text, theme::regular(13.5), pal().text2);
            let label = tr("Nhập mật khẩu chính để xoá", "Master password, to delete it");
            parts::master_field(ui, label, &mut ui_state.typed[0], ui_state.wrong);
            wrong_line(ui, ui_state.wrong, state.wait);
            let usable = !ui_state.typed[0].is_empty() && !state.busy && state.wait.is_none();
            let list = [
                action(Kind::Secondary, tr("Giữ lại", "Keep it"), true),
                action(Kind::Danger, tr("Xoá hồ sơ", "Delete"), true).enabled(usable),
            ];
            answer = actions(ui, &list);
        });
        if answer == Some(1) {
            let password = std::mem::take(&mut ui_state.typed[0]);
            acts.push(Act::Slow(Ask::Delete { password, customer, profile }));
        }
        // It stays until the password is found to be right.
        answer != Some(0) && !closed
    }

    fn ask_sheet(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        (parts, allowed): (&mut Parts, &mut bool),
        state: State,
        acts: &mut Vec<Act>,
    ) -> bool {
        let Some((customer, profile)) = open.ui.chosen else { return false };
        let found = open.customer(customer).and_then(|c| Some((c, c.profile(profile)?)));
        let Some((customer, one)) = found else { return false };
        if *allowed || state.busy && !parts.need_password() {
            let site = self.site().filter(|s| s.key == one.site);
            let rows = if site.is_some() { self.rows.as_slice() } else { &[] };
            let data = (self.sites.as_slice(), rows);
            let sheet = sheet::handover(customer, one, data, *parts, &measure(ctx));
            open.ui.ask(Question::Preview { parts: *parts, sheet, page: 0 });
            return true;
        }
        let about = format!("{}, {}", place(&self.sites, one), customer.name);
        let ui_state = &mut open.ui;
        let mut answer = None;
        let closed = modal(ctx, "sheet", |ui| {
            ui.spacing_mut().item_spacing.y = 14.0;
            let title = tr("Phiếu bàn giao", "Handover sheet");
            head(ui, icons::PRINTER, violet(), title, &about);
            let title = tr("Đưa vào phiếu", "What it shows");
            theme::label(ui, title, theme::semi(14.0), pal().text);
            let half = share(ui, 2);
            let pairs = [
                [
                    (&mut parts.customer, tr("Khách hàng và liên hệ", "Customer and contacts")),
                    (&mut parts.wifi, "Wi-Fi"),
                ],
                [
                    (&mut parts.internet, "Internet"),
                    (&mut parts.ranges, tr("VLAN và dải DHCP", "VLANs and DHCP ranges")),
                ],
                [
                    (&mut parts.items, tr("Thiết bị", "Devices")),
                    (&mut parts.access, tr("Mở cổng, truy cập từ xa", "Ports, remote access")),
                ],
            ];
            for pair in pairs {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    for (value, label) in pair {
                        ui.allocate_ui(vec2(half, 24.0), |ui| {
                            ui.set_width(half);
                            theme::check(ui, value, label);
                        });
                    }
                });
            }
            theme::label(ui, tr("Mật khẩu", "Passwords"), theme::semi(14.0), pal().text);
            let label = tr("In mật khẩu Wi-Fi", "Print Wi-Fi passwords");
            theme::check(ui, &mut parts.wifi_passwords, label);
            let label =
                tr("In mật khẩu thiết bị và PPPoE", "Print device and internet passwords");
            theme::check(ui, &mut parts.passwords, label);
            if parts.need_password() {
                let text = tr(
                    "Phiếu có mật khẩu là giấy cần cất kỹ. Tệp PDF lưu từ phiếu này không được \
                     mã hoá.",
                    "Keep a sheet with passwords safe. A PDF file made from it is not encrypted.",
                );
                hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
                let label = tr("Nhập lại mật khẩu chính", "The master password again");
                parts::master_field(ui, label, &mut ui_state.typed[0], ui_state.wrong);
                wrong_line(ui, ui_state.wrong, state.wait);
            }
            let free = !state.busy && state.wait.is_none() && !ui_state.typed[0].is_empty();
            let go = action(Kind::Primary, tr("Xem trước", "Preview"), true);
            let usable = !parts.need_password() || free;
            answer = actions(ui, &[cancel(), go.enabled(usable)]);
        });
        if answer == Some(1) {
            if parts.need_password() {
                let password = std::mem::take(&mut ui_state.typed[0]);
                acts.push(Act::Slow(Ask::Check(password)));
            } else {
                *allowed = true;
            }
        }
        answer != Some(0) && !closed
    }

    fn ask_backup(
        &self,
        ctx: &egui::Context,
        open: &mut Open,
        (only, files, path, exists): (&mut bool, &mut bool, &mut String, &mut bool),
        state: State,
        acts: &mut Vec<Act>,
    ) -> bool {
        let chosen = open.ui.chosen.and_then(|(c, _)| open.customer(c));
        let id = chosen.map(|c| c.id).filter(|_| *only);
        let included = open.customers.iter().filter(|c| id.is_none_or(|id| c.id == id));
        let all = included.flat_map(|c| &c.profiles).flat_map(|p| &p.files);
        let size: u64 = all.map(|f| f.size).sum();
        let mut answer = None;
        let closed = modal(ctx, "backup", |ui| {
            let title = tr("Sao lưu hồ sơ", "Back up the profiles");
            let about = tr(
                "Một tệp đã mã hoá, để mở trên máy khác hoặc cất đi.",
                "One encrypted file, to open on another computer or to keep.",
            );
            head(ui, icons::DOWNLOAD, violet(), title, about);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                theme::field_label(ui, tr("Nội dung", "Content"));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let one = chosen.map(|c| trf!("Chỉ {}", "Only {}", c.name));
                    let mut list = vec![(false, tr("Tất cả khách hàng", "All customers"))];
                    list.extend(one.as_ref().map(|name| (true, name.as_str())));
                    theme::choice(ui, only, &list);
                });
            });
            let label = trf!(
                "Gồm cả tệp đính kèm ({})",
                "With attached files ({})",
                attach::size_text(size)
            );
            theme::check(ui, files, &label);
            let width = ui.available_width();
            let before = path.clone();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                parts::field(ui, tr("Lưu vào", "Save as"), path, width - 88.0, true);
                ui.vertical(|ui| {
                    ui.add_space(22.0);
                    let button = theme::button(Kind::Secondary, tr("Chọn", "Choose")).width(80.0);
                    if ui.add(button).clicked() {
                        let name = PathBuf::from(path.as_str());
                        let name = name.file_name().unwrap_or_default().to_string_lossy();
                        let name = name.into_owned();
                        acts.push(Act::Aside(Box::new(move |help| {
                            let files = help.files.add_filter("BS IP Scanner", &["bsip"]);
                            if let Some(path) = files.set_file_name(name).save_file() {
                                (help.tell)(News::Picked(path));
                            }
                        })));
                    }
                });
            });
            if before != *path {
                *exists = false;
            }
            let text = tr(
                "Mở tệp này cần mật khẩu chính đang dùng hôm nay, hoặc khoá khôi phục. Đổi mật \
                 khẩu chính sau này không đổi mật khẩu của tệp.",
                "The file opens with the master password of today or with the recovery key. \
                 Changing the master password later does not change the file.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
            if *exists {
                let text = tr(
                    "Nếu tệp này đã có, bản cũ sẽ được thay.",
                    "When this file exists already, it will be replaced.",
                );
                hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
            }
            let absolute = PathBuf::from(path.trim()).is_absolute();
            let label = match *exists {
                true => tr("Sao lưu và thay", "Back up and replace"),
                false => tr("Sao lưu", "Back up"),
            };
            let go = action(Kind::Primary, label, true).enabled(absolute && !state.busy);
            answer = actions(ui, &[cancel(), go]);
        });
        if answer == Some(1) {
            let (files, replace) = (*files, *exists);
            let path = PathBuf::from(path.trim());
            acts.push(Act::Slow(Ask::Backup { customer: id, files, path, replace }));
        }
        answer != Some(0) && !closed
    }
}

fn show_key(
    ctx: &egui::Context,
    key: &RecoveryKey,
    kept: &mut bool,
    acts: &mut Vec<Act>,
) -> bool {
    let mut answer = None;
    // Only the button closes it: the key is shown once.
    modal(ctx, "recovery-key", |ui| {
        let title = tr("Cất khoá khôi phục", "Keep the recovery key");
        let about = tr(
            "Khoá này mở được hồ sơ khi bạn quên mật khẩu chính. Phần mềm chỉ hiện một lần.",
            "This key opens the profiles when you forget the master password. It is shown once.",
        );
        head(ui, icons::KEY, violet(), title, about);
        let frame = Frame::new()
            .fill(pal().subtle)
            .stroke(Stroke::new(1.0_f32, pal().border))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::symmetric(16, 14));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 6.0;
            ui.vertical_centered(|ui| {
                for half in key.groups().chunks(4) {
                    let text = Secret(half.join("-"));
                    theme::label(ui, &text, theme::mono(16.0), pal().text);
                }
            });
        });
        let list = [
            action(Kind::Secondary, tr("In ra giấy", "Print"), true).icon(icons::PRINTER),
            action(Kind::Secondary, tr("Lưu thành tệp", "Save"), true).icon(icons::DOWNLOAD),
            action(Kind::Secondary, tr("Chép", "Copy"), true).icon(icons::COPY),
        ];
        match actions(ui, &list) {
            Some(0) => acts.push(paper(sheet::recovery(key, &measure(ctx)), false)),
            Some(1) => {
                let text = key.text();
                acts.push(Act::Aside(Box::new(move |help| {
                    let name = tr("khoa-khoi-phuc.txt", "recovery-key.txt");
                    let files = help.files.add_filter("Text", &["txt"]).set_file_name(name);
                    let Some(path) = files.save_file() else { return };
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    let name = name.into_owned();
                    (help.tell)(match std::fs::write(&path, text.as_bytes()) {
                        Ok(()) => News::FileSaved(name),
                        Err(e) => News::Failed(e.to_string()),
                    });
                })));
            }
            Some(_) => {
                let name = tr("khoá khôi phục", "the recovery key");
                acts.push(Act::CopySecret(Secret(key.text().to_string()), name.into()));
            }
            None => {}
        }
        let text = tr(
            "Đừng để khoá này trên cùng máy với hồ sơ. Ai có khoá và tệp hồ sơ đều mở được.",
            "Do not keep this key on the same computer as the profiles. Whoever has the key and \
             the file can open them.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        theme::check(ui, kept, tr("Tôi đã cất khoá ở nơi an toàn", "The key is in a safe place"));
        let label = tr("Bắt đầu dùng hồ sơ", "Start using the profiles");
        answer = actions(ui, &[action(Kind::Primary, label, true).enabled(*kept)]);
    });
    if answer.is_some() {
        acts.push(Act::Ask(Ask::KeyIsKept));
    }
    answer.is_none()
}

fn password(ctx: &egui::Context, open: &mut Open, state: State, acts: &mut Vec<Act>) -> bool {
    let ui_state = &mut open.ui;
    let mut answer = None;
    let closed = modal(ctx, "password", |ui| {
        let title = tr("Đổi mật khẩu chính", "Change the master password");
        let about = tr("Dữ liệu trong hồ sơ giữ nguyên.", "The profiles stay as they are.");
        head(ui, icons::LOCK, violet(), title, about);
        let [old, new, again] = &mut ui_state.typed;
        let label = tr("Mật khẩu chính hiện tại", "Current master password");
        parts::master_field(ui, label, old, ui_state.wrong);
        wrong_line(ui, ui_state.wrong, state.wait);
        let ready = new_password(ui, new, again, false);
        let text = tr(
            "Các tệp sao lưu đã tạo trước đây vẫn mở bằng mật khẩu cũ.",
            "Backups that you made before still open with the old password.",
        );
        theme::label(ui, text, theme::regular(12.5), pal().text2);
        let usable = ready && !old.is_empty() && !state.busy && state.wait.is_none();
        let go = action(Kind::Primary, tr("Đổi mật khẩu", "Change it"), true);
        answer = actions(ui, &[cancel(), go.enabled(usable)]);
    });
    if answer == Some(1) {
        let [old, new, _] = &ui_state.typed;
        acts.push(Act::Slow(Ask::ChangePassword(old.clone(), new.clone())));
    }
    answer != Some(0) && !closed
}

fn new_key(ctx: &egui::Context, open: &mut Open, state: State, acts: &mut Vec<Act>) -> bool {
    let ui_state = &mut open.ui;
    let mut answer = None;
    let closed = modal(ctx, "new-key", |ui| {
        let title = tr("Tạo khoá khôi phục mới", "Make a new recovery key");
        let about = tr(
            "Khoá cũ hết hiệu lực ngay khi khoá mới được tạo.",
            "The old key stops working as soon as there is a new one.",
        );
        head(ui, icons::KEY, violet(), title, about);
        parts::master_field(ui, super::door::master(), &mut ui_state.typed[0], ui_state.wrong);
        wrong_line(ui, ui_state.wrong, state.wait);
        let usable = !ui_state.typed[0].is_empty() && !state.busy && state.wait.is_none();
        let go = action(Kind::Primary, tr("Tạo khoá mới", "Make a new key"), true);
        answer = actions(ui, &[cancel(), go.enabled(usable)]);
    });
    if answer == Some(1) {
        acts.push(Act::Slow(Ask::NewKey(std::mem::take(&mut ui_state.typed[0]))));
    }
    answer != Some(0) && !closed
}

fn delete_file(
    ctx: &egui::Context,
    profile: u64,
    file: u64,
    name: &str,
    acts: &mut Vec<Act>,
) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "delete-file", |ui| {
        let title = trf!("Xoá {}?", "Delete {}?", name);
        let about = tr(
            "Bản trong hồ sơ sẽ mất hẳn. Tệp gốc bên ngoài không bị đụng tới.",
            "The copy in the profile will be gone for good. The original is not touched.",
        );
        head(ui, icons::TRASH, Tone::Bad.colors(), &title, about);
        let delete = action(Kind::Danger, tr("Xoá tệp", "Delete"), true);
        let keep = action(Kind::Secondary, tr("Giữ lại", "Keep it"), true);
        answer = actions(ui, &[keep, delete]);
    });
    if answer == Some(1) {
        acts.push(Act::RemoveFile { profile, file });
    }
    answer.is_none() && !closed
}

fn draft_found(
    ctx: &egui::Context,
    open: &Open,
    draft: &Customer,
    acts: &mut Vec<Act>,
) -> bool {
    let mut answer = None;
    modal(ctx, "draft", |ui| {
        let title = tr("Còn thay đổi chưa lưu", "Changes are not saved yet");
        let about = trf!(
            "Hồ sơ đã khoá khi bạn đang sửa {}.",
            "The profiles locked while you were editing {}.",
            draft.name
        );
        head(ui, icons::EDIT, violet(), title, &about);
        let text = tr(
            "Phần đang sửa đã được mã hoá và giữ lại, không mất.",
            "Your changes were encrypted and kept.",
        );
        theme::label(ui, text, theme::regular(13.5), pal().text2);
        let discard = action(Kind::Secondary, tr("Bỏ thay đổi", "Discard"), true);
        let go = action(Kind::Primary, tr("Sửa tiếp", "Go on editing"), true);
        answer = actions(ui, &[discard, go]);
    });
    match answer {
        Some(0) => acts.push(Act::Ask(Ask::DropDraft)),
        Some(_) => {
            // The profile that was being edited is the one that differs.
            let saved = open.customer(draft.id);
            let differs = |p: &&Profile| saved.and_then(|s| s.profile(p.id)) != Some(*p);
            let one = draft.profiles.iter().find(differs).or(draft.profiles.first());
            let goal = Goal::Profile { customer: draft.id, profile: one.map_or(0, |p| p.id) };
            acts.push(Act::Resume(Box::new(draft.clone()), goal));
        }
        None => {}
    }
    answer.is_none()
}

fn preview(
    ctx: &egui::Context,
    open: &mut Open,
    parts: Parts,
    sheet: &Sheet,
    page: &mut usize,
    acts: &mut Vec<Act>,
) -> bool {
    const PAGE_W: f32 = 620.0;
    let scale = PAGE_W / sheet::WIDTH;
    let room = ctx.screen_rect().height() - 150.0;
    let mut back = false;
    let closed = modal(ctx, "preview", |ui| {
        ui.set_width(PAGE_W + 14.0);
        ui.spacing_mut().item_spacing.y = 14.0;
        let area = egui::ScrollArea::vertical().id_salt(("page", *page)).max_height(room);
        area.show(ui, |ui| {
            let size = vec2(PAGE_W, sheet::HEIGHT * scale);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_page(ui, rect, scale, &sheet.pages[*page]);
        });
        let size = vec2(ui.available_width(), theme::CONTROL_H);
        let (foot, _) = ui.allocate_exact_size(size, Sense::hover());
        let count = sheet.pages.len();
        theme::at(ui, foot, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                if count > 1 {
                    let button = theme::button(Kind::Secondary, tr("Trang trước", "Previous"));
                    if ui.add_enabled(*page > 0, button).clicked() {
                        *page -= 1;
                    }
                    let button = theme::button(Kind::Secondary, tr("Trang sau", "Next"));
                    if ui.add_enabled(*page + 1 < count, button).clicked() {
                        *page += 1;
                    }
                }
                let text = trf!("Trang {} trên {}", "Page {} of {}", *page + 1, count);
                theme::label(ui, &text, theme::regular(13.0), pal().text2);
            });
        });
        theme::at_right(ui, foot, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let button = theme::button(Kind::Primary, tr("In", "Print")).icon(icons::PRINTER);
            if ui.add(button).clicked() {
                acts.push(paper(sheet.clone(), false));
            }
            let button = theme::button(Kind::Secondary, tr("Lưu PDF", "Save PDF"));
            if ui.add(button.icon(icons::DOWNLOAD)).clicked() {
                acts.push(paper(sheet.clone(), true));
            }
            back = ui.add(theme::button(Kind::Secondary, tr("Quay lại", "Back"))).clicked();
        });
    });
    if back {
        open.ui.ask(Question::Sheet { parts, allowed: false });
    }
    !closed
}

/// Paper is white, also when the app is dark.
fn paint_page(ui: &Ui, rect: Rect, scale: f32, page: &[Piece]) {
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let edge = Stroke::new(1.0_f32, pal().border);
    painter.rect(rect, CornerRadius::same(4), Color32::WHITE, edge, StrokeKind::Inside);
    let (ink, grey) = (Color32::from_rgb(0x1A, 0x1C, 0x3B), Color32::from_rgb(0x55, 0x57, 0x70));
    for piece in page {
        match piece {
            Piece::Line { y } => {
                let x = (rect.left() + 48.0 * scale)..=(rect.right() - 48.0 * scale);
                let line = Stroke::new(1.0_f32, Color32::from_rgb(0xDD, 0xDF, 0xEC));
                painter.hline(x, rect.top() + y * scale, line);
            }
            Piece::Area { x, y, width, height, ink } => {
                let (r, g, b) = ink.rgb();
                let area = vec2(*width, *height) * scale;
                let place = Rect::from_min_size(rect.min + vec2(*x, *y) * scale, area);
                painter.rect_filled(place, CornerRadius::ZERO, Color32::from_rgb(r, g, b));
            }
            Piece::Text { x, y, text, style, grey: is_grey } => {
                let at = rect.min + vec2(*x, *y) * scale;
                let color = if *is_grey { grey } else { ink };
                let font = font(*style, scale);
                let galley = painter.layout_no_wrap(text.to_string(), font, color);
                let up = galley.size().y / 2.0;
                painter.galley(pos2(at.x, at.y - up), galley, color);
            }
        }
    }
}

fn ask_restore(
    ctx: &egui::Context,
    open: &mut Open,
    r: &mut Restore,
    state: State,
    acts: &mut Vec<Act>,
) -> bool {
    let mut answer = None;
    let here = &open.customers;
    let ui_state = &mut open.ui;
    let closed = modal(ctx, "restore", |ui| {
        let title = tr("Lấy hồ sơ từ tệp sao lưu", "Restore profiles from a backup");
        let about = trf!("{}, tạo ngày {}", "{}, made on {}", r.name, date(r.created));
        head(ui, icons::SWAP, violet(), title, &about);
        let Some(content) = &r.content else {
            let label = tr("Mật khẩu chính của tệp", "Master password of the file");
            parts::master_field(ui, label, &mut ui_state.typed[0], ui_state.wrong);
            if ui_state.wrong {
                let text = tr("Mật khẩu này không mở được tệp.", "It does not open the file.");
                problem(ui, text);
            }
            let text = tr(
                "Dùng mật khẩu chính của ngày tạo tệp, hoặc khoá khôi phục của ngày đó.",
                "Use the master password of the day the file was made, or its recovery key.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
            let ready = !ui_state.typed[0].is_empty() && !state.busy && r.package.is_some();
            let go = action(Kind::Primary, tr("Mở tệp", "Open the file"), true);
            answer = actions(ui, &[cancel(), go.enabled(ready)]);
            return;
        };
        let count = content.customers.len();
        let title = trf!("Trong tệp có {} khách hàng", "{} customers in the file", count);
        theme::label(ui, &title, theme::semi(14.0), pal().text);
        let mut known = 0;
        let area = egui::ScrollArea::vertical().id_salt("restore").max_height(260.0);
        area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            for c in &content.customers {
                let was = here.iter().find(|x| x.id == c.id);
                known += usize::from(was.is_some());
                let count = trf!("{} địa điểm", "{} sites", c.profiles.len());
                let (about, label, tone) = match was {
                    None => (
                        trf!("{}, chưa có trên máy này", "{}, not on this computer", count),
                        tr("Thêm mới", "New"),
                        Tone::Good,
                    ),
                    Some(was) => (
                        trf!(
                            "{}, máy này có bản sửa ngày {}",
                            "{}, the one here is from {}",
                            count,
                            date(was.changed)
                        ),
                        tr("Đã có", "Exists"),
                        Tone::Warning,
                    ),
                };
                let size = vec2(ui.available_width(), 58.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let painter = ui.painter();
                painter.rect_filled(rect, CornerRadius::same(10), pal().subtle);
                let badge_w = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
                let room = size.x - badge_w - 40.0;
                let at = rect.left_center() + vec2(14.0, -10.0);
                theme::text(painter, at, room, &c.name, theme::semi(13.5), pal().text);
                let at = at + vec2(0.0, 20.0);
                theme::text(painter, at, room, &about, theme::regular(12.5), pal().text2);
                let at = rect.right_center() - vec2(badge_w + 14.0, 0.0);
                theme::badge_at(painter, at, badge_w, label, tone);
            }
        });
        if known > 0 {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let label = tr(
                    "Với khách hàng đã có trên máy này",
                    "Customers that are on this computer already",
                );
                theme::field_label(ui, label);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let list = [
                        (Choice::Keep, tr("Giữ bản trên máy", "Keep the one here")),
                        (Choice::Replace, tr("Thay bằng bản trong tệp", "Replace it")),
                        (Choice::Both, tr("Giữ cả hai", "Keep both")),
                    ];
                    theme::choice(ui, &mut r.choice, &list);
                });
            });
            let text = tr(
                "Nếu thay, bản cũ vẫn xem được trong Lịch sử.",
                "When it is replaced, the old values stay in History.",
            );
            theme::label(ui, text, theme::regular(12.5), pal().text2);
        }
        let nothing = known == content.customers.len() && r.choice == Choice::Keep;
        let go = action(Kind::Primary, tr("Lấy vào máy", "Take them in"), true);
        answer = actions(ui, &[cancel(), go.enabled(!nothing && !state.busy)]);
    });
    if answer == Some(1) {
        if let Some(content) = r.content.take() {
            acts.push(Act::Slow(Ask::Import(content, r.choice)));
            return false;
        }
        if let Some(package) = r.package.take() {
            ui_state.wrong = false;
            acts.push(Act::Slow(Ask::OpenBackup(package, ui_state.typed[0].clone())));
        }
    }
    answer != Some(0) && !closed
}
