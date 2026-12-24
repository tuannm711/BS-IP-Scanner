//! The installed devices and their accounts.

use super::asks;
use super::parts::{self, fact, fields, heading, share, subtle};
use super::{centred, internet, kind_of, overview, row_of, Act, OpenUi, View};
use crate::app::Then;
use crate::i18n::tr;
use crate::model::Row;
use crate::screens::about::{kind_icon, kind_name};
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::profile::{new_id, Account, Customer, Item, Profile};
use eframe::egui::{vec2, Id, Sense, Ui};

/// Below this width the details stand under the table.
const WIDE: f32 = 700.0;
const PANEL: f32 = 320.0;

fn state(item: &Item, row: Option<&Row>) -> (&'static str, Option<Tone>) {
    match row {
        _ if !item.linked => (tr("Không theo dõi", "Not followed"), None),
        Some(row) if row.online => (tr("Đang bật", "Online"), Some(Tone::Good)),
        Some(_) => (tr("Đang tắt", "Offline"), Some(Tone::Neutral)),
        None => (tr("Chưa thấy", "Not seen"), Some(Tone::Neutral)),
    }
}

/// The table. Returns the device that was clicked.
fn table(ui: &mut Ui, view: &View, items: &[Item], chosen: u64) -> Option<u64> {
    let p = pal();
    let columns = [
        (tr("Thiết bị", "Device"), 0.46),
        (tr("Địa chỉ", "Address"), 0.27),
        (tr("Lần quét cuối", "Last scan"), 0.27),
    ];
    let at = items.iter().position(|i| i.id == chosen).unwrap_or(usize::MAX);
    let size = (items.len(), 52.0);
    let clicked = parts::list(ui, "items", &columns, size, Some(at), |ui, i, cells| {
        let item = &items[i];
        let row = row_of(item, view.rows);
        let (at, width) = cells[0];
        let kind = kind_of(item, row);
        theme::icon(ui.painter(), kind_icon(kind), at + vec2(8.0, 0.0), 16.0, p.text2);
        let text = at + vec2(26.0, -9.0);
        let room = width - 26.0;
        theme::text(ui.painter(), text, room, &item.name, theme::semi(13.0), p.text);
        let below = match item.model.trim() {
            "" => kind.map_or("", kind_name),
            model => model,
        };
        let text = text + vec2(0.0, 18.0);
        theme::text(ui.painter(), text, room, below, theme::regular(12.0), p.text2);
        parts::cell(ui, cells[1], &item.address, theme::mono(12.5), p.text);
        let (at, width) = cells[2];
        match state(item, row) {
            (label, Some(tone)) => drop(theme::badge_at(ui.painter(), at, width, label, tone)),
            (label, None) => {
                theme::text(ui.painter(), at, width, label, theme::regular(12.5), p.text2);
            }
        }
    });
    clicked.map(|i| items[i].id)
}

fn count(items: &[Item]) -> String {
    trf!("{} thiết bị đã lắp", "{} devices installed", items.len())
}

/// Table and details beside each other, or below each other in a narrow window.
fn halves(ui: &mut Ui, table: impl FnOnce(&mut Ui), details: impl FnOnce(&mut Ui, f32)) {
    let full = ui.available_width();
    if full < WIDE {
        table(ui);
        ui.add_space(4.0);
        details(ui, full);
        return;
    }
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        ui.vertical(|ui| {
            ui.set_width(full - PANEL - 16.0);
            table(ui);
        });
        ui.vertical(|ui| {
            ui.set_width(PANEL);
            details(ui, PANEL);
        });
    });
}

pub fn show(
    ui: &mut Ui,
    view: &View,
    one: &Profile,
    ui_state: &mut OpenUi,
    acts: &mut Vec<Act>,
) {
    let add = tr("Thêm thiết bị", "Add a device");
    if one.items.is_empty() {
        let title = tr("Chưa có thiết bị nào", "No device yet");
        let text = tr(
            "Chọn từ lần quét gần nhất hoặc nhập tay.",
            "Choose one from the last scan or type it.",
        );
        let button = theme::button(Kind::Soft, add);
        if centred(ui, icons::DEVICES, (title, text), Some(button)) {
            ui_state.ask(asks::new_item(None));
        }
        return;
    }
    if heading(ui, &count(&one.items), Some(add)) {
        ui_state.ask(asks::new_item(None));
    }
    let first = one.items[0].id;
    let chosen = one.items.iter().find(|i| i.id == ui_state.item);
    let chosen = chosen.unwrap_or(&one.items[0]);
    let mut clicked = None;
    halves(
        ui,
        |ui| clicked = table(ui, view, &one.items, chosen.id),
        |ui, width| details(ui, width, view, chosen, acts),
    );
    ui_state.item = clicked.unwrap_or(if ui_state.item == 0 { first } else { ui_state.item });
}

fn details(ui: &mut Ui, width: f32, view: &View, item: &Item, acts: &mut Vec<Act>) {
    let p = pal();
    let row = row_of(item, view.rows);
    subtle(ui, width, "", |ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        let full = ui.available_width();
        let (head, _) = ui.allocate_exact_size(vec2(full, 40.0), Sense::hover());
        let (label, tone) = state(item, row);
        let badge_w = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
        let room = full - if tone.is_some() { badge_w + 8.0 } else { 0.0 };
        let at = head.left_top() + vec2(0.0, 10.0);
        theme::text(ui.painter(), at, room, &item.name, theme::semi(15.0), p.text);
        if let Some(tone) = tone {
            let at = at + vec2(full - badge_w, 0.0);
            theme::badge_at(ui.painter(), at, badge_w, label, tone);
        }
        let kind = kind_of(item, row).map_or("", kind_name);
        let about: Vec<_> = [kind, &item.place].into_iter().filter(|t| !t.is_empty()).collect();
        let at = at + vec2(0.0, 21.0);
        theme::text(ui.painter(), at, full, &about.join(", "), theme::regular(12.5), p.text2);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let mac = match row.and_then(|r| r.mac) {
                Some(mac) => mac.to_string(),
                None => item.mac.clone(),
            };
            fact(ui, "Model", &item.model, false, acts);
            fact(ui, "Serial", &item.serial, true, acts);
            fact(ui, "MAC", &mac, true, acts);
            fact(ui, tr("Địa chỉ", "Address"), &item.address, true, acts);
            fact(ui, tr("Trang quản lý", "Web page"), &item.web, true, acts);
        });
        if !item.accounts.is_empty() {
            ui.add_space(4.0);
            theme::label(ui, tr("Tài khoản", "Accounts"), theme::semi(13.5), p.text);
        }
        for a in &item.accounts {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                if !a.label.trim().is_empty() {
                    theme::label(ui, &a.label, theme::semi(12.5), p.text2);
                }
                fact(ui, tr("Tên đăng nhập", "User name"), &a.user, true, acts);
            });
            let id = Id::new(("account", a.id));
            let name = overview::account_name(&item.name);
            let label = tr("Mật khẩu", "Password");
            parts::secret_box(ui, label, (id, &name), &a.password, full, acts);
        }
        if !item.accounts.is_empty() {
            let text = tr(
                "Mật khẩu tự ẩn lại sau 30 giây. Khi chép, mật khẩu cũng tự bị xoá khỏi bộ nhớ \
                 tạm.",
                "Passwords hide again after 30 seconds. A copied one also leaves the clipboard \
                 by itself.",
            );
            theme::label(ui, text, theme::regular(12.0), p.text2);
        }
        if !item.notes.trim().is_empty() {
            theme::label(ui, tr("Ghi chú", "Notes"), theme::semi(13.5), p.text);
            theme::note(ui, &item.notes);
        }
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let half = (full - 8.0) / 2.0;
            let button = theme::button(Kind::Secondary, tr("Mở trang web", "Open web page"));
            let usable = !item.web.trim().is_empty();
            if ui.add_enabled(usable, button.width(half)).clicked() {
                acts.push(Act::Web(item.web.clone()));
            }
            let button = theme::button(Kind::Secondary, tr("Xem lần quét", "See the scan"));
            let device = row.and_then(|r| r.device);
            if ui.add_enabled(device.is_some(), button.width(half)).clicked() {
                acts.extend(device.map(|id| Act::Go(Then::Show(id))));
            }
        });
    });
}

pub fn edit(ui: &mut Ui, view: &View, customer: &mut Customer, id: u64, ui_state: &mut OpenUi) {
    let Some(one) = customer.profile_mut(id) else { return };
    if heading(ui, &count(&one.items), Some(tr("Thêm thiết bị", "Add a device"))) {
        ui_state.ask(asks::new_item(None));
    }
    let Some(first) = one.items.first().map(|i| i.id) else { return };
    if !one.items.iter().any(|i| i.id == ui_state.item) {
        ui_state.item = first;
    }
    let mut chosen = ui_state.item;
    let items = &mut one.items;
    let shown = items.clone();
    let mut remove = false;
    halves(
        ui,
        |ui| chosen = table(ui, view, &shown, chosen).unwrap_or(chosen),
        |ui, width| {
            let Some(item) = items.iter_mut().find(|i| i.id == ui_state.item) else { return };
            subtle(ui, width, &item.name.clone(), |ui| {
                ui.push_id(item.id, |ui| remove = item_fields(ui, item));
            });
        },
    );
    if remove {
        items.retain(|i| i.id != ui_state.item);
    }
    ui_state.item = chosen;
}

/// All fields of a device. True when it has to go.
fn item_fields(ui: &mut Ui, item: &mut Item) -> bool {
    let half = share(ui, 2);
    let full = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        parts::field(ui, tr("Tên gọi", "Name"), &mut item.name, half, false);
        let id = Id::new(("item", item.id));
        parts::kind_field(ui, id, half, &mut item.kind);
    });
    let mut list = [
        ("Model", &mut item.model, false),
        ("Serial", &mut item.serial, true),
        (tr("Địa chỉ", "Address"), &mut item.address, true),
        (tr("Vị trí", "Place"), &mut item.place, false),
    ];
    fields(ui, 2, &mut list);
    let mut list = [
        (tr("Trang quản lý", "Web page"), &mut item.web, true),
        (tr("Ghi chú", "Notes"), &mut item.notes, false),
    ];
    fields(ui, 1, &mut list);
    accounts(ui, &mut item.accounts, true);
    let label = tr("Bỏ thiết bị khỏi hồ sơ", "Remove the device");
    ui.add(theme::button(Kind::Danger, label).icon(icons::TRASH).width(full)).clicked()
}

/// The accounts of a device, with a button for another one.
pub fn accounts(ui: &mut Ui, list: &mut Vec<Account>, with_pin: bool) {
    let mut gone = None;
    let half = share(ui, 2);
    let several = list.len() > 1;
    for a in list.iter_mut() {
        ui.push_id(a.id, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                parts::field(ui, tr("Tên đăng nhập", "User name"), &mut a.user, half, true);
                parts::secret_field(ui, tr("Mật khẩu", "Password"), &mut a.password, half);
            });
            if with_pin || several {
                ui.horizontal(|ui| {
                    internet::pin(ui, &mut a.pinned);
                    if parts::remove(ui, a.id, false) {
                        gone = Some(a.id);
                    }
                });
            }
        });
    }
    list.retain(|a| Some(a.id) != gone);
    let label = match list.is_empty() {
        true => tr("Thêm tài khoản", "Add an account"),
        false => tr("Thêm tài khoản khác", "Add another account"),
    };
    if ui.add(theme::button(Kind::Soft, label).icon(icons::ADD)).clicked() {
        list.push(Account { id: new_id(), ..Account::default() });
    }
}
