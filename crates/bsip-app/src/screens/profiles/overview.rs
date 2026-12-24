//! The first tab: what is asked for often, the customer and the contacts.

use super::parts::{self, fact, fields, heading, pair, secret_box, share, subtle};
use super::{place, Act, View};
use crate::i18n::{self, now, tr};
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::profile::{new_id, Contact, Customer, Profile, Secret};
use eframe::egui::{self, vec2, Id, Sense, Ui};

#[derive(PartialEq, Eq)]
pub enum Wish {
    Nothing,
    Delete,
}

fn installation(ui: &mut Ui, width: f32, one: &Profile) {
    let or_none = |text: &str| match text.trim() {
        "" => parts::missing().to_string(),
        text => text.into(),
    };
    subtle(ui, width, tr("Lắp đặt", "Installation"), |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        theme::fact(ui, tr("Ngày lắp", "Installed"), &or_none(&one.installed), false);
        theme::fact(ui, tr("Người lắp", "Installer"), &or_none(&one.installer), false);
        let badge = match i18n::days_until(&one.warranty, now()) {
            Some(days @ 0..=90) => {
                Some((trf!("Còn {} ngày", "{} days left", days), Tone::Warning))
            }
            Some(..0) => Some((tr("Đã hết", "Over").to_string(), Tone::Neutral)),
            _ => None,
        };
        let label = badge.as_ref().map_or("", |b| &b.0);
        let badge_w = theme::width_of(ui, label, theme::semi(12.0)) + 26.0;
        let name = tr("Hết bảo hành", "Warranty until");
        let at = theme::fact_with(ui, name, &or_none(&one.warranty), false, badge_w);
        if let Some((label, tone)) = &badge {
            theme::badge_at(ui.painter(), at, badge_w, label, *tone);
        }
    });
}

/// Every pinned password: its id, what stands above it, and what the clipboard message calls it.
fn pinned(one: &Profile) -> Vec<(u64, String, String, &Secret)> {
    let mut all = vec![];
    for wifi in one.network.wifi.iter().filter(|w| w.pinned) {
        let name = wifi_name(&wifi.name);
        all.push((wifi.id, format!("Wi-Fi {}", wifi.name), name, &wifi.password));
    }
    for item in &one.items {
        for a in item.accounts.iter().filter(|a| a.pinned) {
            let label = format!("{}, {}", item.name, a.user);
            all.push((a.id, label, account_name(&item.name), &a.password));
        }
    }
    for l in one.lines.iter().filter(|l| l.pinned) {
        let label = format!("{} {}", way(&l.way), l.provider);
        all.push((l.id, label, line_name(), &l.password));
    }
    if one.network.remote.pinned {
        let label = tr("Truy cập từ xa", "Remote access").to_string();
        all.push((one.id, label, remote_name(), &one.network.remote.password));
    }
    all
}

pub fn wifi_name(name: &str) -> String {
    trf!("mật khẩu Wi-Fi {}", "Wi-Fi password of {}", name)
}

pub fn account_name(name: &str) -> String {
    trf!("mật khẩu {}", "password of {}", name)
}

pub fn line_name() -> String {
    tr("mật khẩu internet", "internet password").into()
}

pub fn remote_name() -> String {
    tr("mật khẩu truy cập từ xa", "remote access password").into()
}

fn way(way: &str) -> &str {
    if way.trim().is_empty() { "Internet" } else { way }
}

pub fn show(
    ui: &mut Ui,
    view: &View,
    customer: &Customer,
    one: &Profile,
    acts: &mut Vec<Act>,
) -> Wish {
    let p = pal();
    let full = ui.available_width();
    let columns = if full < 600.0 { 2 } else { 3 };
    subtle(ui, full, tr("Hay được hỏi", "Often asked"), |ui| {
        let pinned = pinned(one);
        if pinned.is_empty() {
            let text = tr(
                "Bấm Sửa rồi đánh dấu “Ghim” cạnh một mật khẩu để đưa lên đây.",
                "Press Edit and tick “Pin” beside a password to see it here.",
            );
            theme::note(ui, text);
        }
        let width = share(ui, columns);
        for line in pinned.chunks(columns) {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (id, label, name, secret) in line {
                    let id = Id::new(("pinned", id));
                    secret_box(ui, label, (id, name), secret, width, acts);
                }
            });
            ui.add_space(2.0);
        }
    });
    ui.add_space(4.0);
    let about_customer = |ui: &mut Ui, width: f32, acts: &mut Vec<Act>| {
        subtle(ui, width, tr("Khách hàng", "Customer"), |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            fact(ui, tr("Tên", "Name"), &customer.name, false, acts);
            fact(ui, tr("Địa chỉ", "Address"), &customer.address, false, acts);
            let places: Vec<_> =
                customer.profiles.iter().map(|p| place(view.sites, p)).collect();
            let text = match places.len() {
                1 => places[0].clone(),
                n => trf!("{} nơi: {}", "{} places: {}", n, places.join(", ")),
            };
            theme::fact(ui, tr("Địa điểm", "Sites"), &text, false);
        });
    };
    pair(ui, |ui, width| about_customer(ui, width, acts), |ui, width| installation(ui, width, one));
    ui.add_space(4.0);
    heading(ui, tr("Người liên hệ", "Contacts"), None);
    if customer.contacts.is_empty() {
        let text = tr("Chưa có người liên hệ nào.", "There is no contact yet.");
        theme::note(ui, text);
    } else {
        let columns = [
            (tr("Tên", "Name"), 0.24),
            (tr("Vai trò", "Role"), 0.22),
            (tr("Điện thoại", "Phone"), 0.24),
            ("Email", 0.3),
        ];
        let all = &customer.contacts;
        parts::list(ui, "contacts", &columns, (all.len(), 40.0), None, |ui, i, cells| {
            let c = &all[i];
            parts::cell(ui, cells[0], &c.name, theme::semi(13.0), p.text);
            parts::cell(ui, cells[1], &c.role, theme::regular(13.0), p.text2);
            for (cell, value) in [(cells[2], &c.phone), (cells[3], &c.email)] {
                let (at, width) = cell;
                parts::cell(ui, (at, width - 28.0), value, theme::mono(12.5), p.text);
                if !value.trim().is_empty() {
                    let at = at + vec2(width - 12.0, 0.0);
                    parts::copy_at(ui, at, &format!("contact{i}"), value, acts);
                }
            }
        });
    }
    ui.add_space(4.0);
    heading(ui, tr("Ghi chú bàn giao", "Handover notes"), None);
    let empty = tr("Chưa có ghi chú.", "There are no notes yet.");
    theme::note(ui, if one.notes.trim().is_empty() { empty } else { &one.notes });
    ui.add_space(12.0);
    let (line, _) = ui.allocate_exact_size(vec2(full, theme::CONTROL_H), Sense::hover());
    let button = theme::button(Kind::Danger, tr("Xoá hồ sơ", "Delete the profile"));
    let clicked = theme::at_right(ui, line, |ui| ui.add(button.icon(icons::TRASH)).clicked());
    if clicked { Wish::Delete } else { Wish::Nothing }
}

pub fn edit(ui: &mut Ui, view: &View, all: &[Customer], customer: &mut Customer, id: u64) {
    let half = share(ui, 2);
    let columns = [
        (tr("Tên khách hàng", "Name of the customer"), &mut customer.name, false),
        (tr("Địa chỉ", "Address"), &mut customer.address, false),
    ];
    fields(ui, 2, &mut { columns });
    let taken: Vec<i64> = all.iter().flat_map(|c| &c.profiles).map(|p| p.site).collect();
    if let Some(one) = customer.profile_mut(id) {
        let none = (0, tr("Không gắn với địa điểm nào", "No site").to_string());
        let free = view.sites.iter().filter(|s| s.key == one.site || !taken.contains(&s.key));
        let mut sites: Vec<_> = std::iter::once(none).chain(free.map(|s| (s.key, s.name.clone())))
            .collect();
        if !sites.iter().any(|s| s.0 == one.site) {
            // Its site was deleted.
            sites[0].0 = one.site;
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let label = (tr("Địa điểm trong phần mềm", "Site in this app"), "profile-site");
            parts::select(ui, label, half, &mut one.site, &sites);
            if !view.sites.iter().any(|s| s.key == one.site) {
                let label = tr("Tên nơi lắp đặt", "Name of the place");
                parts::field(ui, label, &mut one.name, half, false);
            }
        });
        ui.add_space(4.0);
        let mut columns = [
            (tr("Ngày lắp", "Installed"), &mut one.installed, true),
            (tr("Người lắp", "Installer"), &mut one.installer, false),
            (tr("Hết bảo hành", "Warranty until"), &mut one.warranty, true),
        ];
        fields(ui, 3, &mut columns);
    }
    let label = tr("Thêm người liên hệ", "Add a contact");
    if heading(ui, tr("Người liên hệ", "Contacts"), Some(label)) {
        customer.contacts.push(Contact { id: new_id(), ..Contact::default() });
    }
    let mut gone = None;
    for c in &mut customer.contacts {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.push_id(c.id, |ui| {
                let width = (ui.available_width() - 26.0 - 32.0) / 4.0;
                let list = [
                    (tr("Tên", "Name"), &mut c.name, false),
                    (tr("Vai trò", "Role"), &mut c.role, false),
                    (tr("Điện thoại", "Phone"), &mut c.phone, true),
                    ("Email", &mut c.email, true),
                ];
                for (label, value, code) in list {
                    parts::field(ui, label, value, width, code);
                }
                if parts::remove(ui, c.id, true) {
                    gone = Some(c.id);
                }
            });
        });
    }
    customer.contacts.retain(|c| Some(c.id) != gone);
    ui.add_space(4.0);
    if let Some(one) = customer.profile_mut(id) {
        notes(ui, tr("Ghi chú bàn giao", "Handover notes"), &mut one.notes, 4);
    }
}

/// A field with several lines.
pub fn notes(ui: &mut Ui, label: &str, value: &mut String, rows: usize) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 6.0;
        theme::field_label(ui, label);
        let width = ui.available_width();
        let field = egui::TextEdit::multiline(value).desired_rows(rows);
        ui.add(field.margin(egui::Margin::symmetric(10, 7)).desired_width(width - 20.0));
    });
}
