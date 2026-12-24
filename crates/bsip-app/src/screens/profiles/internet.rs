//! The lines to the internet.

use super::parts::{self, fields, heading, share, values};
use super::{overview, Act};
use crate::i18n::tr;
use crate::theme;
use bsip_core::profile::{new_id, Customer, Internet, Profile};
use eframe::egui::{Id, Ui};

pub const WAYS: [&str; 4] = ["PPPoE", "DHCP", "IP tĩnh", "4G/5G"];

/// The name of a kind of connection. The profile keeps the Vietnamese one.
pub fn way_name(way: &str) -> &str {
    if way == "IP tĩnh" { tr("IP tĩnh", "Static IP") } else { way }
}

fn title(line: &Internet, place: usize) -> String {
    match (line.name.trim(), place) {
        ("", 0) => tr("Đường internet chính", "Main internet line").into(),
        ("", _) => tr("Đường dự phòng", "Backup line").into(),
        (name, _) => name.into(),
    }
}

pub fn add(profile: &mut Profile) {
    profile.lines.push(Internet { id: new_id(), ..Internet::default() });
}

/// True when the user wants another line.
pub fn show(ui: &mut Ui, one: &Profile, acts: &mut Vec<Act>) -> bool {
    for (i, l) in one.lines.iter().enumerate() {
        heading(ui, &title(l, i), None);
        let way = way_name(&l.way);
        let list = [
            (tr("Nhà cung cấp", "Provider"), l.provider.as_str(), false),
            (tr("Số hợp đồng", "Contract"), &l.contract, true),
            (tr("Điện thoại hỗ trợ", "Support phone"), &l.support, true),
            (tr("Gói cước", "Plan"), &l.plan, false),
            (tr("Kiểu kết nối", "Connection"), way, false),
            (tr("VLAN của nhà mạng", "VLAN of the provider"), &l.vlan, true),
        ];
        values(ui, 3, &list, acts);
        let half = share(ui, 2);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(half);
                let user = [(tr("Tài khoản", "Account"), l.user.as_str(), true)];
                values(ui, 1, &user, acts);
            });
            let id = Id::new(("line", l.id));
            let label = tr("Mật khẩu", "Password");
            let name = overview::line_name();
            parts::secret_box(ui, label, (id, &name), &l.password, half, acts);
        });
        ui.add_space(6.0);
        let list = [
            (tr("IP tĩnh", "Static IP"), l.address.as_str(), true),
            ("Gateway", &l.gateway, true),
            ("DNS", &l.dns, true),
        ];
        values(ui, 3, &list, acts);
        if !l.notes.trim().is_empty() {
            theme::field_label(ui, tr("Ghi chú", "Notes"));
            theme::note(ui, &l.notes);
        }
        ui.add_space(10.0);
    }
    let title = match one.lines.len() {
        0 => "Internet",
        1 => tr("Đường dự phòng", "Backup line"),
        _ => tr("Đường khác", "Another line"),
    };
    let clicked = heading(ui, title, Some(tr("Thêm đường internet", "Add a line")));
    match one.lines.len() {
        0 => theme::note(ui, tr("Chưa ghi đường internet nào.", "No line is recorded yet.")),
        1 => theme::note(ui, tr("Chưa có đường internet thứ hai.", "There is no second line.")),
        _ => {}
    }
    clicked
}

pub fn edit(ui: &mut Ui, customer: &mut Customer, id: u64) {
    let Some(one) = customer.profile_mut(id) else { return };
    let mut gone = None;
    for (i, l) in one.lines.iter_mut().enumerate() {
        let name = title(l, i);
        ui.push_id(l.id, |ui| {
            ui.horizontal(|ui| {
                theme::label(ui, &name, theme::semi(14.0), theme::pal().text);
                if parts::remove(ui, l.id, false) {
                    gone = Some(l.id);
                }
            });
            let mut list = [
                (tr("Nhà cung cấp", "Provider"), &mut l.provider, false),
                (tr("Số hợp đồng", "Contract"), &mut l.contract, true),
                (tr("Điện thoại hỗ trợ", "Support phone"), &mut l.support, true),
            ];
            fields(ui, 3, &mut list);
            let third = share(ui, 3);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                parts::field(ui, tr("Gói cước", "Plan"), &mut l.plan, third, false);
                let mut way = WAYS.iter().position(|w| *w == l.way).unwrap_or(WAYS.len());
                let mut items: Vec<_> =
                    WAYS.iter().map(|w| way_name(w).to_string()).enumerate().collect();
                items.push((WAYS.len(), tr("Chưa chọn", "Not chosen").into()));
                let label = (tr("Kiểu kết nối", "Connection"), "way");
                if parts::select(ui, label, third, &mut way, &items) {
                    l.way = WAYS.get(way).copied().unwrap_or_default().into();
                }
                let label = tr("VLAN của nhà mạng", "VLAN of the provider");
                parts::field(ui, label, &mut l.vlan, third, true);
            });
            ui.add_space(4.0);
            let half = share(ui, 2);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                parts::field(ui, tr("Tài khoản", "Account"), &mut l.user, half, true);
                parts::secret_field(ui, tr("Mật khẩu", "Password"), &mut l.password, half);
            });
            pin(ui, &mut l.pinned);
            let mut list = [
                (tr("IP tĩnh", "Static IP"), &mut l.address, true),
                ("Gateway", &mut l.gateway, true),
                ("DNS", &mut l.dns, true),
            ];
            fields(ui, 3, &mut list);
            let full = ui.available_width();
            parts::field(ui, tr("Ghi chú", "Notes"), &mut l.notes, full, false);
            ui.add_space(8.0);
        });
    }
    one.lines.retain(|l| Some(l.id) != gone);
    let text = tr(
        "Khi đổi mật khẩu, mật khẩu cũ vẫn được giữ trong Lịch sử.",
        "When you change a password, the old one stays in History.",
    );
    theme::note(ui, text);
    let first = one.lines.is_empty();
    let title = if first { "Internet" } else { tr("Đường dự phòng", "Backup line") };
    if heading(ui, title, Some(tr("Thêm đường internet", "Add a line"))) {
        add(one);
    }
}

/// Puts a password on the overview.
pub fn pin(ui: &mut Ui, pinned: &mut bool) {
    theme::check(ui, pinned, tr("Ghim lên Tổng quan", "Pin to the overview"));
}
