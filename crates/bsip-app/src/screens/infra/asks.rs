//! The questions of the Network screen: how switches are asked, what they answered, and what the
//! user writes down.

use super::{Asking, View};
use crate::app::{App, Dialog, Then};
use crate::i18n::{clock, count, decimal, tr};
use crate::icons;
use crate::infra::Infra;
use crate::reading::Fault;
use crate::screens::about::{kind_icon, kind_name};
use crate::screens::dialogs::{action, actions, field, modal, problem, violet};
use crate::screens::monitor::asks::{head, named};
use crate::screens::profiles::parts::secret_field;
use crate::screens::scan::hint_box;
use crate::theme::{self, pal, Kind, MenuItem, Tone};
use crate::trf;
use crate::worker::{NewAccess, NewRecord};
use bsip_core::infra::map::{passes, Node};
use bsip_core::profile::Secret;
use bsip_core::snmp::Trouble;
use bsip_core::store::Access;
use eframe::egui::{self, vec2, Sense, Stroke, Ui};
use zeroize::Zeroizing;

/// SNMP v3 allows no shorter passwords.
const SHORTEST: usize = 8;

/// An access as it is typed.
pub struct Form {
    id: i64,
    name: String,
    pub version: u8,
    user: String,
    hash: &'static str,
    /// The community, or the password for signatures. Empty when the saved one stays.
    secret: Secret,
    encrypted: bool,
    privacy: Secret,
    /// The saved access has these.
    had: (u8, bool, bool),
    pub devices: Vec<i64>,
    search: String,
}

const HASHES: [(&str, &str); 4] =
    [("sha256", "SHA-256"), ("sha512", "SHA-512"), ("sha1", "SHA-1"), ("md5", "MD5")];

impl Form {
    /// A new access, for the network devices that have none.
    pub fn new(app: &App) -> Self {
        let infra = &app.data.infra;
        let is_free = |id: &i64| infra.uses.iter().all(|u| u.device != *id);
        // Access points rarely answer SNMP, so the user has to choose them.
        let is_usual = |id: &i64| {
            use bsip_core::identify::Kind::AccessPoint;
            infra.known(*id).is_some_and(|k| k.kind != Some(AccessPoint))
        };
        let free = |id: &i64| is_free(id) && is_usual(id);
        Self {
            id: 0,
            name: tr("Switch và router", "Switches and routers").into(),
            version: 2,
            user: String::new(),
            hash: "sha256",
            secret: Secret::default(),
            encrypted: true,
            privacy: Secret::default(),
            had: (0, false, false),
            devices: app.gear_rows().into_iter().filter(free).collect(),
            search: String::new(),
        }
    }

    fn of(infra: &Infra, access: &Access) -> Self {
        let hash = HASHES.iter().find(|(code, _)| *code == access.hash);
        let uses = infra.uses.iter().filter(|u| u.access == access.id);
        Self {
            id: access.id,
            name: access.name.clone(),
            version: access.version,
            user: access.user.clone(),
            hash: hash.map_or("", |(code, _)| code),
            secret: Secret::default(),
            encrypted: !access.privacy_secret.is_empty(),
            privacy: Secret::default(),
            had: (access.version, !access.secret.is_empty(), !access.privacy_secret.is_empty()),
            devices: uses.map(|u| u.device).collect(),
            search: String::new(),
        }
    }

    /// A saved secret can stay only while it still means the same.
    fn keeps(&self) -> (bool, bool) {
        let same = self.had.0 == self.version;
        (same && self.had.1, same && self.had.2)
    }

    /// What is missing, in words; empty when nothing was typed wrongly but something is missing.
    fn wrong(&self) -> Option<&'static str> {
        let (keeps_first, keeps_second) = self.keeps();
        if self.name.trim().is_empty() || self.devices.is_empty() {
            return Some("");
        }
        if self.version == 2 {
            return (self.secret.is_empty() && !keeps_first).then_some("");
        }
        if self.user.trim().is_empty() {
            return Some("");
        }
        let short = |s: &Secret, keeps: bool| match s.chars().count() {
            0 if keeps => None,
            0 => Some(""),
            n if n < SHORTEST => Some(tr(
                "Mật khẩu SNMP v3 có ít nhất 8 ký tự.",
                "Passwords of SNMP v3 have at least 8 characters.",
            )),
            _ => None,
        };
        let first = (!self.hash.is_empty()).then(|| short(&self.secret, keeps_first)).flatten();
        let second = self.is_encrypted().then(|| short(&self.privacy, keeps_second)).flatten();
        first.or(second)
    }

    /// There is no encryption without a signature.
    fn is_encrypted(&self) -> bool {
        self.version == 3 && !self.hash.is_empty() && self.encrypted
    }

    fn read(&mut self) -> NewAccess {
        let is_new = self.version == 3;
        let (keeps_first, keeps_second) = self.keeps();
        let own = |s: &mut Secret, keeps: bool, used: bool| match () {
            () if !used => Some(Zeroizing::default()),
            () if s.is_empty() && keeps => None,
            () => Some(Zeroizing::new(std::mem::take(&mut **s))),
        };
        let access = Access {
            id: self.id,
            name: self.name.trim().into(),
            version: self.version,
            user: if is_new { self.user.trim().into() } else { String::new() },
            hash: if is_new { self.hash.into() } else { String::new() },
            ..Access::default()
        };
        let encrypted = self.is_encrypted();
        NewAccess {
            access,
            secret: own(&mut self.secret, keeps_first, !is_new || !self.hash.is_empty()),
            privacy: own(&mut self.privacy, keeps_second, encrypted),
        }
    }
}

fn icon_button(ui: &mut Ui, right: &mut f32, y: f32, icon: icons::Icon, hint: &str) -> bool {
    let at = egui::pos2(*right - 16.0, y);
    *right -= 34.0;
    let id = ui.id().with(("act", hint, y as i32));
    theme::icon_button(ui, at, id, icon, hint).clicked()
}

/// The list of accesses.
pub fn accesses(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let infra = app.data.infra.clone();
    let free = !app.is_asking();
    let (mut answer, mut change, mut delete, mut add) = (None, None, None, false);
    let closed = modal(ctx, "accesses", |ui| {
        let about = trf!(
            "Cho {}. Mỗi thiết bị chỉ được hỏi bằng cách bạn đã chọn cho nó.",
            "For {}. Every device is asked only with the access you chose for it.",
            infra.site.name
        );
        head(ui, icons::KEY, violet(), tr("Cách đọc SNMP", "SNMP access"), &about);
        let room = (ctx.screen_rect().height() - 380.0).clamp(130.0, 320.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for access in &infra.accesses {
                let size = vec2(ui.available_width(), 58.0);
                let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                let edge = Stroke::new(1.0_f32, p.border_soft);
                ui.painter().hline(row.x_range(), row.bottom(), edge);
                let mut right = row.right();
                let y = row.center().y;
                if icon_button(ui, &mut right, y, icons::TRASH, tr("Xoá", "Delete")) {
                    delete = Some(access.id);
                }
                if icon_button(ui, &mut right, y, icons::EDIT, tr("Sửa", "Edit")) {
                    change = Some(Form::of(&infra, access));
                }
                let uses: Vec<_> = infra.uses.iter().filter(|u| u.access == access.id).collect();
                let failed = uses.iter().filter(|u| !u.trouble.is_empty()).count();
                let asked = uses.iter().filter(|u| u.tried > 0).count();
                let (label, tone) = match (uses.len(), asked, failed) {
                    (0, ..) => (tr("Chưa dùng", "Not used").to_string(), Tone::Neutral),
                    (_, 0, _) => (tr("Chưa đọc", "Not read yet").into(), Tone::Neutral),
                    (_, _, 0) => (tr("Đọc được", "Works").into(), Tone::Good),
                    (n, _, f) if f == n => (tr("Không đọc được", "Fails").into(), Tone::Bad),
                    (_, _, f) => (trf!("{} không trả lời", "{} fail", f), Tone::Warning),
                };
                let width = theme::width_of(ui, &label, theme::semi(12.0)).ceil() + 32.0;
                let at = egui::pos2(right - width - 8.0, y);
                theme::badge_at(ui.painter(), at, width, &label, tone);
                let count = trf!("{} thiết bị", "{} devices", uses.len());
                let about = match (access.version, access.hash.as_str()) {
                    (3, "") => {
                        let user = &access.user;
                        trf!("SNMP v3 không mật khẩu, người dùng {}. {}",
                            "SNMP v3 without a password, user {}. {}", user, count)
                    }
                    (3, _) => {
                        let user = &access.user;
                        trf!("SNMP v3, người dùng {}. {}", "SNMP v3, user {}. {}", user, count)
                    }
                    _ => format!("SNMP v2c. {count}"),
                };
                let room = at.x - row.left() - 12.0;
                let at = row.left_center();
                let up = at - vec2(0.0, 9.5);
                theme::text(ui.painter(), up, room, &access.name, theme::semi(13.5), p.text);
                let down = at + vec2(0.0, 9.5);
                theme::text(ui.painter(), down, room, &about, theme::regular(12.5), p.text2);
            }
        });
        if infra.accesses.is_empty() {
            let text = tr("Chưa có cách đọc nào.", "There is no access yet.");
            theme::label(ui, text, theme::regular(13.0), p.text2);
        }
        let label = tr("Thêm cách đọc", "Add an access");
        add = ui.add(theme::button(Kind::Soft, label).icon(icons::ADD)).clicked();
        let text = tr(
            "Mật khẩu đọc được Windows mã hoá và chỉ dùng được trên máy này. Bản xuất Excel và \
             bản sao lưu không có chúng.",
            "Windows encrypts the passwords, and they work on this computer only. Excel files \
             and backups never contain them.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::SHIELD), text);
        let again = tr("Thử đọc lại", "Try them again");
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, again, true)
                    .icon(icons::REFRESH)
                    .enabled(free && !infra.uses.is_empty()),
                action(Kind::Primary, tr("Xong", "Done"), true),
            ],
        );
    });
    if let Some(id) = delete {
        app.worker.delete_access(app.settings.site, id);
    }
    if add {
        app.dialog = Some(Dialog::Access(Box::new(Form::new(app))));
        return false;
    }
    if let Some(form) = change {
        app.dialog = Some(Dialog::Access(Box::new(form)));
        return false;
    }
    if answer == Some(0) {
        app.ask_switches(None);
        app.dialog = Some(Dialog::Answers);
        return false;
    }
    answer.is_none() && !closed
}

/// Devices to choose from: network devices first, then all others.
fn sorted(infra: &Infra, search: &str) -> Vec<i64> {
    let search = search.trim().to_lowercase();
    let fits = |id: &i64, ip: &str| {
        search.is_empty()
            || ip.contains(&search)
            || infra.device_name(*id).to_lowercase().contains(&search)
    };
    let mut all: Vec<_> = infra.known.iter().collect();
    all.sort_by_key(|k| (!passes(k.kind), k.ip));
    all.into_iter().filter(|k| fits(&k.id, &k.ip.to_string())).map(|k| k.id).collect()
}

/// A field in a list that opens. The list stays open while the user types.
fn search_field(ui: &mut Ui, search: &mut String) {
    let hint = tr("Tìm IP hoặc tên", "IP address or name");
    ui.add(theme::input(search, hint, ui.available_width()));
    ui.add_space(6.0);
}

fn device_item<'a>(infra: &Infra, id: i64, name: &'a str, ip: &'a str) -> MenuItem<'a> {
    let kind = infra.known(id).and_then(|k| k.kind);
    let mut item = MenuItem::new(kind_icon(kind), name, ip);
    item.code = true;
    item
}

pub fn access(app: &mut App, ctx: &egui::Context, form: &mut Form) -> bool {
    let infra = app.data.infra.clone();
    let mut answer = None;
    // A device that was deleted cannot be seen, so it cannot stay either.
    form.devices.retain(|id| infra.known(*id).is_some());
    let closed = modal(ctx, "access", |ui| {
        let title = match form.id {
            0 => tr("Thêm cách đọc SNMP", "Add an SNMP access"),
            _ => tr("Sửa cách đọc SNMP", "Edit an SNMP access"),
        };
        let about = tr(
            "Lấy từ phần cấu hình SNMP của switch hoặc router.",
            "It is in the SNMP settings of the switch or router.",
        );
        head(ui, icons::KEY, violet(), title, about);
        ui.spacing_mut().item_spacing.y = 12.0;
        let width = ui.available_width();
        field(ui, tr("Tên để nhớ", "Name"), &mut form.name, "", width, false);
        named(ui, tr("Phiên bản", "Version"), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let items = [(2, "v2c"), (3, tr("v3, có mã hoá", "v3, encrypted"))];
                theme::choice(ui, &mut form.version, &items);
            });
        });
        let (keeps_first, keeps_second) = form.keeps();
        let label = |name: &str, keeps: bool| match keeps {
            true => format!("{name} {}", tr("(để trống nếu không đổi)", "(empty: no change)")),
            false => name.to_string(),
        };
        if form.version == 2 {
            let name = tr("Chuỗi đọc (community)", "Community for reading");
            secret_field(ui, &label(name, keeps_first), &mut form.secret, width);
            let text = tr(
                "v2c gửi chuỗi đọc dạng chữ thường trên mạng. Nếu thiết bị có v3 thì nên dùng \
                 v3. Chỉ nhập chuỗi đọc (read-only), đừng nhập chuỗi ghi.",
                "v2c sends the community as plain text. Use v3 when the device has it. Type the \
                 one for reading only, never the one for writing.",
            );
            hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        } else {
            field(ui, tr("Người dùng", "User"), &mut form.user, "", width, false);
            let left = 150.0;
            let right = width - left - 12.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                named(ui, tr("Xác thực", "Signature"), |ui| {
                    let mut items: Vec<_> =
                        HASHES.iter().map(|(code, name)| (*code, name.to_string())).collect();
                    items.push(("", tr("Không có", "None").into()));
                    if let Some(hash) = theme::select(ui, "snmp-hash", left, form.hash, &items) {
                        form.hash = hash;
                    }
                });
                if !form.hash.is_empty() {
                    let name = tr("Mật khẩu xác thực", "Password for signatures");
                    secret_field(ui, &label(name, keeps_first), &mut form.secret, right);
                }
            });
            if !form.hash.is_empty() {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    named(ui, tr("Mã hoá", "Encryption"), |ui| {
                        let items = [
                            (true, "AES-128".to_string()),
                            (false, tr("Không có", "None").to_string()),
                        ];
                        let now = form.encrypted;
                        if let Some(on) = theme::select(ui, "snmp-privacy", left, now, &items) {
                            form.encrypted = on;
                        }
                    });
                    if form.encrypted {
                        let name = tr("Mật khẩu mã hoá", "Password for encryption");
                        secret_field(ui, &label(name, keeps_second), &mut form.privacy, right);
                    }
                });
            }
        }
        named(ui, tr("Dùng cho", "Used for"), |ui| choose_devices(ui, &infra, form, width));
        let wrong = form.wrong();
        if let Some(text) = wrong.filter(|t| !t.is_empty()) {
            problem(ui, text);
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Thử và lưu", "Save and try"), true)
                    .enabled(wrong.is_none() && !app.is_asking()),
            ],
        );
    });
    if answer == Some(1) {
        let site = app.settings.site;
        let devices = std::mem::take(&mut form.devices);
        let stop = app.worker.save_access(site, form.read(), devices);
        app.asking = Some(Asking::new(site, stop));
        app.dialog = Some(Dialog::Answers);
        return false;
    }
    answer.is_none() && !closed
}

fn choose_devices(ui: &mut Ui, infra: &Infra, form: &mut Form, width: f32) {
    let shown = match &form.devices[..] {
        [] => tr("Chưa chọn thiết bị nào", "No device is chosen").to_string(),
        [one] => infra.device_name(*one),
        [one, two] => format!("{}, {}", infra.device_name(*one), infra.device_name(*two)),
        [one, two, rest @ ..] => trf!(
            "{}, {} và {} thiết bị nữa",
            "{}, {} and {} more",
            infra.device_name(*one),
            infra.device_name(*two),
            rest.len()
        ),
    };
    theme::stay_menu(ui, "snmp-devices", width, &shown, |ui| {
        search_field(ui, &mut form.search);
        for id in sorted(infra, &form.search) {
            let other = infra.uses.iter().find(|u| u.device == id && u.access != form.id);
            let other = other.and_then(|u| infra.accesses.iter().find(|a| a.id == u.access));
            let (name, ip) = (infra.device_name(id), infra.ip(id));
            let ip = ip.map(|ip| ip.to_string()).unwrap_or_default();
            let mut item = device_item(infra, id, &name, &ip);
            item.on = form.devices.contains(&id);
            // It moves here from there when it is chosen.
            let end = match (item.on, other) {
                (true, _) => tr("Đã chọn", "Chosen").to_string(),
                (false, Some(a)) => trf!("đang dùng {}", "uses {}", a.name),
                _ => String::new(),
            };
            item.end = &end;
            if ui.add(item).clicked() {
                match form.devices.iter().position(|d| *d == id) {
                    Some(i) => drop(form.devices.remove(i)),
                    None => form.devices.push(id),
                }
            }
        }
    });
}

/// What the devices answered.
pub fn answers(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let infra = app.data.infra.clone();
    let site = app.settings.site;
    let Some(asking) = app.asking.as_ref().filter(|a| a.site == site) else { return false };
    if asking.ended.is_none() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let mut answer = None;
    let good = asking.good();
    let failed = asking.told.iter().find(|(_, fault)| fault.is_some()).map(|(id, _)| *id);
    let closed = modal(ctx, "answers", |ui| {
        let title = match (asking.ended, asking.refused) {
            (_, Some(_)) => tr("Chưa hỏi thiết bị nào", "No device was asked").to_string(),
            (None, _) if asking.total == 0 => tr("Đang hỏi", "Asking").into(),
            (None, _) => trf!(
                "Đang đọc {} trên {} thiết bị",
                "Reading {} of {} devices",
                (asking.told.len() + 1).min(asking.total),
                asking.total
            ),
            (Some(_), _) => trf!(
                "Đọc được {} trên {} thiết bị",
                "{} of {} devices were read",
                good,
                asking.told.len()
            ),
        };
        let start = clock(asking.time);
        let about = match asking.ended {
            Some(_) if asking.refused.is_some() => String::new(),
            Some(seconds) => trf!(
                "Bắt đầu lúc {}, xong sau {} giây.",
                "Started at {}, done after {} s.",
                start,
                decimal(seconds)
            ),
            None => trf!("Bắt đầu lúc {}.", "Started at {}.", start),
        };
        let look = match asking.ended {
            Some(_) if good == 0 => Tone::Bad.colors(),
            Some(_) if failed.is_some() => Tone::Warning.colors(),
            Some(_) => Tone::Good.colors(),
            None => violet(),
        };
        let icon = if asking.ended.is_some() { icons::CHECK } else { icons::REFRESH };
        let icon = if failed.is_some() || asking.refused.is_some() { icons::WARNING } else { icon };
        head(ui, icon, look, &title, &about);
        if let Some(refusal) = asking.refused {
            hint_box(ui, Tone::Warning, Some(icons::PLACE), refusal.text());
        }
        let room = (ctx.screen_rect().height() - 330.0).clamp(130.0, 360.0);
        egui::ScrollArea::vertical().max_height(room).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for (id, fault) in &asking.told {
                answer_row(ui, &infra, *id, *fault);
            }
        });
        let silent = Some(Fault::Snmp(Trouble::Silent));
        let is_old = |id: &i64| {
            let used = infra.uses.iter().find(|u| u.device == *id).map(|u| u.access);
            infra.accesses.iter().any(|a| Some(a.id) == used && a.version != 3)
        };
        if asking.told.iter().any(|(id, fault)| *fault == silent && is_old(id)) {
            let text = tr(
                "Sai chuỗi đọc v2c thì thiết bị im lặng, nên phần mềm không phân biệt được hai \
                 lý do trên.",
                "A device stays silent when the community of v2c is wrong. So the app cannot \
                 tell both reasons apart.",
            );
            theme::label(ui, text, theme::regular(12.5), p.text2);
        }
        answer = match asking.ended {
            None => {
                let stop = action(Kind::Secondary, tr("Dừng", "Stop"), true).icon(icons::STOP);
                let hide = action(Kind::Primary, tr("Ẩn đi", "Hide"), true);
                actions(ui, &[stop, hide]).map(|i| [2, 3][i])
            }
            Some(_) => {
                let edit = action(Kind::Secondary, tr("Sửa cách đọc", "Edit the access"), true);
                let map = action(Kind::Primary, tr("Xem sơ đồ", "Show the map"), true);
                actions(ui, &[edit.icon(icons::EDIT), map.icon(icons::NETWORK)])
            }
        };
    });
    match answer {
        Some(0) => {
            // The access of the first that failed, or the list of them.
            let used = infra.uses.iter().find(|u| Some(u.device) == failed).map(|u| u.access);
            let access = infra.accesses.iter().find(|a| Some(a.id) == used);
            app.dialog = Some(match access {
                Some(access) => Dialog::Access(Box::new(Form::of(&infra, access))),
                None => Dialog::Accesses,
            });
            false
        }
        Some(1) => {
            app.attempt(Then::Infra(View::Map));
            false
        }
        Some(2) => {
            asking.stop.stop();
            true
        }
        Some(_) => false,
        None => !closed,
    }
}

fn answer_row(ui: &mut Ui, infra: &Infra, id: i64, fault: Option<Fault>) {
    let p = pal();
    let size = vec2(ui.available_width(), 54.0);
    let (row, response) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().hline(row.x_range(), row.bottom(), Stroke::new(1.0_f32, p.border_soft));
    let known = infra.known(id);
    let text = match (fault, infra.reading(id)) {
        (Some(fault), _) => fault.text().to_string(),
        (None, Some(reading)) => {
            let model = super::gears::model_text(infra, id);
            let ports = count(reading.ports.len(), "cổng", "port", "ports");
            let vlans = match reading.vlans.len() {
                0 => String::new(),
                n => format!("{n} VLAN"),
            };
            let parts = [model, ports, vlans].into_iter().filter(|t| !t.is_empty());
            parts.collect::<Vec<_>>().join(", ")
        }
        // It has answered, and what it said is being saved.
        (None, None) => tr("Đã trả lời", "It answered").into(),
    };
    let icon = kind_icon(known.and_then(|k| k.kind));
    theme::icon(ui.painter(), icon, row.left_center() + vec2(10.0, 0.0), 17.0, p.text2);
    let (mark, color) = match fault {
        None => (icons::CHECK, Tone::Good.colors().1),
        Some(_) => (icons::WARNING, Tone::Warning.colors().1),
    };
    theme::icon(ui.painter(), mark, row.right_center() - vec2(12.0, 0.0), 16.0, color);
    let at = row.left_center() + vec2(32.0, 0.0);
    let room = row.width() - 64.0;
    let name = infra.device_name(id);
    let up = at - vec2(0.0, 9.5);
    let done = theme::text(ui.painter(), up, room, &name, theme::semi(13.5), p.text);
    let ip = known.map(|k| k.ip.to_string()).filter(|ip| *ip != name).unwrap_or_default();
    let at_ip = egui::pos2(done.right() + 8.0, up.y);
    theme::text(ui.painter(), at_ip, row.right() - 32.0 - at_ip.x, &ip, theme::mono(12.0), p.text2);
    let down = at + vec2(0.0, 9.5);
    let painted = theme::text(ui.painter(), down, room, &text, theme::regular(12.5), p.text2);
    if painted.width() > room - 14.0 {
        response.on_hover_text(text);
    }
}

/// A connection as the user writes it down.
pub struct Joint {
    child: Option<Node>,
    /// The name of a new switch that has no address.
    name: Option<String>,
    parent: Option<Node>,
    port: String,
    searches: [String; 2],
}

impl Joint {
    pub fn new(child: Option<Node>) -> Self {
        Self { child, name: None, parent: None, port: String::new(), searches: Default::default() }
    }

    fn is_full(&self, infra: &Infra) -> bool {
        let named = self.name.as_ref().is_some_and(|n| !n.trim().is_empty());
        let has_child = if self.name.is_some() { named } else { self.child.is_some() };
        has_child && self.parent.is_some() && !self.is_ring(infra)
    }

    /// Would the device hang on itself?
    fn is_ring(&self, infra: &Infra) -> bool {
        let (Some(child), Some(mut at)) = (self.child.filter(|_| self.name.is_none()), self.parent)
        else {
            return false;
        };
        for _ in 0..=infra.records.len() {
            if at == child {
                return true;
            }
            match infra.records.iter().find(|r| r.child == at) {
                Some(record) => at = record.parent,
                None => return false,
            }
        }
        true
    }
}

/// A list of the devices and of the switches without an address.
fn node_menu(
    ui: &mut Ui,
    infra: &Infra,
    (id, width): (&str, f32),
    value: &mut Option<Node>,
    search: &mut String,
) {
    let shown = match value {
        Some(node) => infra.name(*node),
        None => tr("Chọn thiết bị", "Choose a device").into(),
    };
    let mut picked = None;
    theme::stay_menu(ui, id, width, &shown, |ui| {
        search_field(ui, search);
        let text = search.trim().to_lowercase();
        let boxes = infra.boxes.iter().filter(|b| b.name.to_lowercase().contains(&text));
        for b in boxes {
            let about = tr("Switch không có IP", "A switch without IP");
            let mut item = MenuItem::new(icons::SWITCH, &b.name, about);
            item.on = *value == Some(Node::Box(b.id));
            if ui.add(item).clicked() {
                picked = Some(Node::Box(b.id));
            }
        }
        for device in sorted(infra, search) {
            let (name, ip) = (infra.device_name(device), infra.ip(device));
            let ip = ip.map(|ip| ip.to_string()).unwrap_or_default();
            let mut item = device_item(infra, device, &name, &ip);
            item.on = *value == Some(Node::Device(device));
            let kind = infra.known(device).and_then(|k| k.kind).filter(|k| passes(Some(*k)));
            item.end = kind.map_or("", kind_name);
            if ui.add(item).clicked() {
                picked = Some(Node::Device(device));
            }
        }
        if picked.is_some() {
            ui.memory_mut(|m| m.close_popup());
        }
    });
    if picked.is_some() {
        *value = picked;
        search.clear();
    }
}

pub fn record(app: &mut App, ctx: &egui::Context, joint: &mut Joint) -> bool {
    let infra = app.data.infra.clone();
    let mut answer = None;
    let closed = modal(ctx, "record", |ui| {
        let title = tr("Ghi kết nối bằng tay", "Write a connection down");
        let about = tr(
            "Cho switch không quản lý được hoặc nơi không có SNMP.",
            "For switches that cannot be managed, or where there is no SNMP.",
        );
        head(ui, icons::EDIT, violet(), title, about);
        ui.spacing_mut().item_spacing.y = 12.0;
        let width = ui.available_width();
        let [first, second] = &mut joint.searches;
        match &mut joint.name {
            None => named(ui, tr("Thiết bị", "Device"), |ui| {
                node_menu(ui, &infra, ("joint-child", width), &mut joint.child, first);
            }),
            Some(name) => {
                let label = tr("Tên của switch", "Name of the switch");
                let hint = tr("Switch nhỏ phòng họp", "Small switch, meeting room");
                field(ui, label, name, hint, width, false);
            }
        }
        let (label, icon) = match joint.name {
            None => (tr("Thêm một switch không có IP", "Add a switch without IP"), icons::ADD),
            Some(_) => (tr("Chọn thiết bị có sẵn", "Choose a known device"), icons::DEVICES),
        };
        if ui.add(theme::button(Kind::Soft, label).icon(icon)).clicked() {
            joint.name = if joint.name.is_some() { None } else { Some(String::new()) };
        }
        let port_w = 110.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            named(ui, tr("Cắm vào", "Connected to"), |ui| {
                let place = ("joint-parent", width - port_w - 12.0);
                node_menu(ui, &infra, place, &mut joint.parent, second);
            });
            field(ui, tr("Cổng", "Port"), &mut joint.port, "5", port_w, false);
        });
        let text = tr(
            "Đường nối bạn ghi có nét chấm và chữ “bạn ghi”. Khi switch cho biết khác đi, phần \
             mềm báo chứ không tự sửa.",
            "Such a line is dotted and says “written by you”. When a switch says something else, \
             the app tells you and changes nothing by itself.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::LINK), text);
        if joint.is_ring(&infra) {
            let text = tr(
                "Hai thiết bị này đang nối ngược lại rồi, nên sẽ thành vòng.",
                "They are connected the other way round already, so this would be a ring.",
            );
            problem(ui, text);
        }
        let full = joint.is_full(&infra);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Lưu kết nối", "Save"), true).enabled(full),
            ],
        );
    });
    if let (Some(1), Some(parent)) = (answer, joint.parent) {
        let name = joint.name.as_deref().unwrap_or_default().trim().to_string();
        let child = joint.child.filter(|_| joint.name.is_none());
        let port = joint.port.trim().to_string();
        app.worker.save_record(app.settings.site, NewRecord { child, name, parent, port });
        app.toast(tr("Đã lưu kết nối.", "The connection is saved."), Tone::Good);
    }
    answer.is_none() && !closed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(version: u8) -> Form {
        Form {
            id: 0,
            name: "Switch".into(),
            version,
            user: "giamsat".into(),
            hash: "sha256",
            secret: Secret::default(),
            encrypted: true,
            privacy: Secret::default(),
            had: (0, false, false),
            devices: vec![1],
            search: String::new(),
        }
    }

    #[test]
    fn an_access_needs_its_secrets() {
        let mut two = form(2);
        assert_eq!(two.wrong(), Some(""));
        two.secret = "mau".into();
        assert_eq!(two.wrong(), None);
        let new = two.read();
        assert_eq!((new.access.user.as_str(), new.access.hash.as_str()), ("", ""));
        assert_eq!(new.secret.unwrap().as_str(), "mau");
        assert_eq!(new.privacy.unwrap().as_str(), "");

        let mut three = form(3);
        three.secret = "mau-1234".into();
        assert_eq!(three.wrong(), Some(""));
        three.privacy = "ngan".into();
        assert!(three.wrong().is_some_and(|t| t.contains('8')));
        three.encrypted = false;
        assert_eq!(three.wrong(), None);
        assert_eq!(three.read().privacy.unwrap().as_str(), "");
    }

    #[test]
    fn a_saved_secret_stays_until_the_version_changes() {
        let mut saved = form(3);
        saved.had = (3, true, true);
        assert_eq!(saved.wrong(), None);
        let new = saved.read();
        assert!(new.secret.is_none() && new.privacy.is_none());
        // The password of a user is no community.
        saved.version = 2;
        assert_eq!(saved.wrong(), Some(""));
    }

    #[test]
    fn nothing_hangs_on_itself() {
        use bsip_core::infra::map::Record;
        let one = |id, child, parent| Record { id, child, parent, port: String::new() };
        let (a, b, c) = (Node::Device(1), Node::Device(2), Node::Box(3));
        let infra = Infra { records: vec![one(1, b, a), one(2, c, b)], ..Infra::default() };
        let mut joint = Joint::new(Some(a));
        joint.parent = Some(c);
        assert!(joint.is_ring(&infra) && !joint.is_full(&infra));
        joint.child = Some(Node::Device(9));
        assert!(joint.is_full(&infra));
        joint.parent = Some(Node::Device(9));
        assert!(!joint.is_full(&infra));
    }
}
