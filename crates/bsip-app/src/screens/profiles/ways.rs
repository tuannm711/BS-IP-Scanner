//! How other screens lead to the profiles, and their part of the settings.

use super::asks::{self, Question};
use super::{at_site, kind_of, row_of, Goal};
use crate::app::{App, Then};
use crate::i18n::{date, tr};
use crate::model::Row;
use crate::open;
use crate::screens::about::found_text;
use crate::screens::settings::{group, setting};
use crate::theme::{self, pal, Kind};
use crate::{icons, trf};
use bsip_core::profile::{new_id, Account, Item, Profile};
use eframe::egui::{vec2, Rect, Sense, Ui};

/// The entry of a profile that stands for a scanned device.
pub fn item_of<'a>(one: &'a Profile, row: &Row) -> Option<&'a Item> {
    let same = |i: &&Item| row_of(i, std::slice::from_ref(row)).is_some();
    one.items.iter().find(same)
}

/// A new entry with everything that the scan knows.
pub fn item_from(row: &Row, place: &str) -> Item {
    let text = |found: &Option<_>| found.as_ref().map(found_text).unwrap_or_default();
    let ip = row.ip.to_string();
    let mut item = Item {
        id: new_id(),
        linked: true,
        mac: row.mac.map(|m| m.to_string()).unwrap_or_default(),
        name: row.name.clone().unwrap_or_else(|| ip.clone()),
        model: text(&row.identity.model),
        serial: row.identity.serial.as_ref().map(|s| s.value.clone()).unwrap_or_default(),
        place: place.into(),
        web: match open::web_port(row.ports()) {
            Some(443) => format!("https://{ip}"),
            Some(8443) => format!("https://{ip}:8443"),
            Some(80) => format!("http://{ip}"),
            Some(port) => format!("http://{ip}:{port}"),
            None => String::new(),
        },
        address: ip,
        accounts: vec![Account { id: new_id(), ..Account::default() }],
        ..Item::default()
    };
    item.kind = kind_of(&item, Some(row)).map_or("", |k| k.code()).into();
    item
}

/// What another screen may say about a profile.
enum Known {
    Locked,
    None,
    /// First line, and the second one unless it is empty.
    Is(String, String),
}

impl App {
    /// A line with an icon, two texts and the button that leads to the profile.
    fn way_in(&mut self, ui: &mut Ui, rect: Rect, known: Known, goal: Goal, new: Goal) {
        let p = pal();
        // Below a heading that says it already.
        let short = matches!(goal, Goal::Device(_));
        let state = |text: &str| match short {
            true => (text.to_string(), String::new()),
            false => (tr("Hồ sơ khách hàng", "Customer profile").into(), text.into()),
        };
        let (title, text, kind, label, goal) = match known {
            Known::Locked => {
                let label = tr("Mở khoá để xem", "Unlock to see");
                let (title, text) = state(tr("Đang khoá", "Locked"));
                (title, text, Kind::Secondary, label, goal)
            }
            Known::None => {
                let text = tr("Địa điểm này chưa có hồ sơ", "This site has no profile");
                let (title, text) = state(text);
                (title, text, Kind::Soft, tr("Tạo hồ sơ", "Create"), new)
            }
            Known::Is(title, text) => {
                (title, text, Kind::Soft, tr("Mở hồ sơ", "Open the profile"), goal)
            }
        };
        let button = theme::button(kind, label);
        let room = rect.width() - button.natural_width(ui) - 38.0;
        let at = rect.left_center() + vec2(8.0, 0.0);
        theme::icon(ui.painter(), icons::PROFILE, at, 16.0, p.text2);
        let up = if text.is_empty() { 0.0 } else { 9.0 };
        let at = at + vec2(18.0, -up);
        theme::text(ui.painter(), at, room, &title, theme::semi(13.0), p.text);
        let at = at + vec2(0.0, 18.0);
        theme::text(ui.painter(), at, room, &text, theme::regular(12.5), p.text2);
        if theme::at_right(ui, rect, |ui| ui.add(button)).clicked() {
            self.attempt(Then::Profile(goal));
        }
    }

    /// The card above the form of a site.
    pub fn site_profile(&mut self, ui: &mut Ui, rect: Rect) {
        let Some((id, key)) = self.site().map(|s| (s.id, s.key)) else { return };
        let known = {
            let book = self.book.lock();
            match &book.open {
                // Before the first password there are no profiles that could be locked.
                None if !book.exists => Known::None,
                None => Known::Locked,
                Some(open) => {
                    let found = at_site(&open.customers, key);
                    let customer = found.and_then(|(c, p)| {
                        let customer = open.customer(c)?;
                        Some((customer, customer.profile(p)?))
                    });
                    customer.map_or(Known::None, |(customer, one)| {
                        let count = trf!("{} thiết bị", "{} devices", one.items.len());
                        let mut text = format!("{}, {count}", customer.name);
                        if !one.warranty.trim().is_empty() {
                            let until = one.warranty.trim();
                            text += &trf!(", bảo hành đến {}", ", warranty until {}", until);
                        }
                        Known::Is(tr("Hồ sơ khách hàng", "Customer profile").into(), text)
                    })
                }
            }
        };
        theme::card_at(ui.painter(), rect);
        let inner = rect.shrink2(vec2(18.0, 0.0));
        self.way_in(ui, inner, known, Goal::Site(id), Goal::New(Some(id)));
    }

    /// The part of the details of a scanned device.
    pub fn device_profile(&mut self, ui: &mut Ui, row: &Row) {
        let Some(device) = row.device else { return };
        let site = self.settings.site;
        let key = self.site().map_or(0, |s| s.key);
        let known = {
            let book = self.book.lock();
            match &book.open {
                None if !book.exists => return,
                None => Known::Locked,
                Some(open) => {
                    let found = at_site(&open.customers, key);
                    let customer = found.and_then(|(c, p)| {
                        let customer = open.customer(c)?;
                        Some((customer, customer.profile(p)?))
                    });
                    customer.map_or(Known::None, |(customer, one)| {
                        let text = match item_of(one, row).map(|i| i.accounts.len()) {
                            None => {
                                tr("Thiết bị chưa có trong hồ sơ", "Not in the profile yet").into()
                            }
                            Some(0) => tr("Chưa cất tài khoản nào", "No account is kept").into(),
                            Some(n) => trf!("Có {} tài khoản đã cất", "{} accounts are kept", n),
                        };
                        Known::Is(customer.name.clone(), text)
                    })
                }
            }
        };
        ui.add_space(12.0);
        theme::label(
            ui, tr("Hồ sơ khách hàng", "Customer profile"), theme::semi(13.5), pal().text,
        );
        let size = vec2(ui.available_width(), 46.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        self.way_in(ui, rect, known, Goal::Device(device), Goal::New(Some(site)));
    }

    pub fn profile_settings(&mut self, ui: &mut Ui) {
        let shared = self.book.clone();
        let mut book = shared.lock();
        let (password_time, backup_time) = (book.password_time, book.backup_time);
        let is_open = book.open.is_some();
        let locked = tr("Mở khoá hồ sơ trước.", "Unlock the profiles first.");
        let mut question = None;
        let mut acts = vec![];
        let s = &mut self.settings;
        group(ui, tr("Hồ sơ khách hàng", "Customer profiles"), |ui| {
            let name = tr("Tự khoá sau khi không dùng", "Lock when not used for");
            let about = tr(
                "Tính từ lần bấm chuột hoặc gõ phím cuối trong phần mềm",
                "Counted from the last mouse or key action in the app",
            );
            let minutes = |n: u32| trf!("{} phút", "{} min", n);
            let mut times: Vec<_> = [1, 5, 10, 15, 30, 60].map(|n| (n, minutes(n))).into();
            if !times.iter().any(|t| t.0 == s.lock_minutes) {
                times.push((s.lock_minutes, minutes(s.lock_minutes)));
            }
            setting(ui, name, about, |ui| {
                let picked = theme::select(ui, "lock", 120.0, s.lock_minutes, &times);
                s.lock_minutes = picked.unwrap_or(s.lock_minutes);
            });
            let name = tr("Khoá khi khoá màn hình Windows", "Lock together with Windows");
            setting(ui, name, "", |ui| {
                theme::toggle(ui, &mut s.lock_with_windows);
            });
            let seconds = |n: u32| trf!("{} giây", "{} seconds", n);
            let mut times: Vec<_> = [10, 30, 60, 120].map(|n| (n, seconds(n))).into();
            if !times.iter().any(|t| t.0 == s.clip_seconds) {
                times.push((s.clip_seconds, seconds(s.clip_seconds)));
            }
            let name = tr("Xoá mật khẩu đã chép sau", "Remove a copied password after");
            let about = tr(
                "Và không cho lịch sử bộ nhớ tạm giữ lại",
                "The clipboard history does not keep it either",
            );
            setting(ui, name, about, |ui| {
                let picked = theme::select(ui, "clip", 120.0, s.clip_seconds, &times);
                s.clip_seconds = picked.unwrap_or(s.clip_seconds);
            });
            let last = |time: i64| match time {
                0 => tr("Chưa có", "Never").to_string(),
                time => date(time),
            };
            let about = trf!("Đổi lần cuối {}", "Last changed {}", last(password_time));
            setting(ui, tr("Mật khẩu chính", "Master password"), &about, |ui| {
                let button = theme::button(Kind::Secondary, tr("Đổi", "Change"));
                let r = ui.add_enabled(is_open, button);
                if r.clicked() {
                    question = Some(Question::Password);
                }
                r.on_disabled_hover_text(locked);
            });
            let about =
                tr("Tạo khoá mới thì khoá cũ hết hiệu lực", "A new key replaces the old one");
            setting(ui, tr("Khoá khôi phục", "Recovery key"), about, |ui| {
                let button = theme::button(Kind::Secondary, tr("Tạo khoá mới", "New key"));
                let r = ui.add_enabled(is_open, button);
                if r.clicked() {
                    question = Some(Question::NewKey);
                }
                r.on_disabled_hover_text(locked);
            });
            let about = trf!("Lần cuối {}", "Last {}", last(backup_time));
            setting(ui, tr("Sao lưu", "Backup"), &about, |ui| {
                let button = theme::button(Kind::Soft, tr("Sao lưu", "Back up"));
                let r = ui.add_enabled(is_open, button);
                if r.clicked() {
                    question = Some(asks::backup());
                }
                r.on_disabled_hover_text(locked);
                let button = theme::button(Kind::Secondary, tr("Lấy lại từ tệp", "Restore"));
                let r = ui.add_enabled(is_open, button);
                if r.clicked() {
                    acts.push(asks::pick_backup());
                }
                r.on_disabled_hover_text(locked);
            });
        });
        if let (Some(question), Some(open)) = (question, &mut book.open) {
            open.ui.ask(question);
        }
        drop(book);
        self.perform(ui.ctx(), acts);
    }
}

/// For lists that must not hold the same device twice.
pub fn has_row(one: &Profile, row: &Row) -> bool {
    item_of(one, row).is_some()
}
