//! Wi-Fi, address ranges, open ports and the way in from outside.

use super::parts::{self, fact, heading, pair, share, subtle};
use super::{internet, overview, Act, View};
use crate::i18n::tr;
use crate::theme::{self, pal};
use bsip_core::profile::{new_id, Customer, Dhcp, Forward, Profile, Wifi};
use eframe::egui::{Id, Ui};

const SECURITY: [&str; 5] = ["WPA3", "WPA2/WPA3", "WPA2", "WPA2 Enterprise", "Không mật khẩu"];

fn security_name(name: &str) -> &str {
    if name == SECURITY[4] { tr("Không mật khẩu", "Open") } else { name }
}

fn vlans(ui: &mut Ui, width: f32, view: &View) {
    subtle(ui, width, "VLAN", |ui| {
        let text = tr(
            "Lấy từ mục Địa điểm. Sửa ở đó để phần quét dùng chung.",
            "Taken from Sites. Edit them there, because scanning uses them too.",
        );
        theme::label(ui, text, theme::regular(12.5), pal().text2);
        ui.spacing_mut().item_spacing.y = 0.0;
        let all = view.site.map(|s| s.vlans.as_slice()).unwrap_or_default();
        for v in all {
            let name = format!("{} {}", v.number, v.name);
            theme::fact(ui, &name, &v.subnet, true);
        }
        if all.is_empty() {
            let text = tr("Chưa khai báo VLAN nào.", "No VLAN is described yet.");
            theme::note(ui, text);
        }
    });
}

pub fn show(ui: &mut Ui, view: &View, one: &Profile, acts: &mut Vec<Act>) {
    let p = pal();
    let net = &one.network;
    heading(ui, "Wi-Fi", None);
    if net.wifi.is_empty() {
        theme::note(ui, tr("Chưa ghi mạng Wi-Fi nào.", "No Wi-Fi network is recorded yet."));
    } else {
        let columns = [
            (tr("Tên Wi-Fi", "Wi-Fi name"), 0.28),
            (tr("Mật khẩu", "Password"), 0.36),
            (tr("Bảo mật", "Security"), 0.22),
            ("VLAN", 0.14),
        ];
        let size = (net.wifi.len(), 42.0);
        parts::list(ui, "wifi", &columns, size, None, |ui, i, cells| {
            let w = &net.wifi[i];
            parts::cell(ui, cells[0], &w.name, theme::semi(13.0), p.text);
            let name = overview::wifi_name(&w.name);
            parts::secret_at(ui, cells[1], Id::new(("wifi", w.id)), &name, &w.password, acts);
            let security = security_name(&w.security);
            parts::cell(ui, cells[2], security, theme::regular(13.0), p.text2);
            parts::cell(ui, cells[3], &w.vlan, theme::mono(12.5), p.text);
        });
    }
    ui.add_space(4.0);
    pair(
        ui,
        |ui, _| {
            heading(ui, tr("Cấp địa chỉ (DHCP)", "Address ranges (DHCP)"), None);
            if net.dhcp.is_empty() {
                return theme::note(ui, tr("Chưa ghi dải nào.", "No range is recorded yet."));
            }
            let columns = [("VLAN", 0.3), (tr("Dải cấp phát", "Range"), 0.7)];
            let size = (net.dhcp.len(), 38.0);
            parts::list(ui, "dhcp", &columns, size, None, |ui, i, cells| {
                parts::cell(ui, cells[0], &net.dhcp[i].vlan, theme::mono(12.5), p.text);
                parts::cell(ui, cells[1], &net.dhcp[i].range, theme::mono(12.5), p.text);
            });
        },
        |ui, _| {
            heading(ui, tr("Mở cổng vào trong", "Open ports"), None);
            if net.forwards.is_empty() {
                return theme::note(ui, tr("Không mở cổng nào.", "No port is open."));
            }
            let columns = [(tr("Cổng ngoài", "Outside"), 0.35), (tr("Tới", "To"), 0.65)];
            let size = (net.forwards.len(), 38.0);
            parts::list(ui, "forwards", &columns, size, None, |ui, i, cells| {
                parts::cell(ui, cells[0], &net.forwards[i].outside, theme::mono(12.5), p.text);
                parts::cell(ui, cells[1], &net.forwards[i].inside, theme::mono(12.5), p.text);
            });
        },
    );
    ui.add_space(4.0);
    let remote = &net.remote;
    pair(
        ui,
        |ui, width| {
            subtle(ui, width, tr("Truy cập từ xa", "Remote access"), |ui| {
                let unset = [&remote.way, &remote.host, &remote.user];
                if unset.iter().all(|t| t.trim().is_empty()) && remote.password.is_empty() {
                    return theme::note(ui, parts::missing());
                }
                ui.spacing_mut().item_spacing.y = 0.0;
                fact(ui, tr("Cách vào", "Way in"), &remote.way, false, acts);
                fact(ui, tr("Tên miền động", "Dynamic name"), &remote.host, true, acts);
                fact(ui, tr("Tài khoản", "Account"), &remote.user, true, acts);
                ui.add_space(6.0);
                let id = Id::new(("remote", one.id));
                let name = overview::remote_name();
                let full = ui.available_width();
                let label = tr("Mật khẩu", "Password");
                parts::secret_box(ui, label, (id, &name), &remote.password, full, acts);
            });
        },
        |ui, width| vlans(ui, width, view),
    );
}

pub fn edit(ui: &mut Ui, view: &View, customer: &mut Customer, id: u64) {
    let Some(one) = customer.profile_mut(id) else { return };
    let net = &mut one.network;
    if heading(ui, "Wi-Fi", Some(tr("Thêm Wi-Fi", "Add Wi-Fi"))) {
        let security = SECURITY[2].into();
        net.wifi.push(Wifi { id: new_id(), security, ..Wifi::default() });
    }
    let mut gone = None;
    for w in &mut net.wifi {
        ui.push_id(w.id, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let width = ui.available_width() - 26.0 - 4.0 * 8.0;
                let label = tr("Tên Wi-Fi", "Wi-Fi name");
                parts::field(ui, label, &mut w.name, width * 0.28, false);
                let label = tr("Mật khẩu", "Password");
                parts::secret_field(ui, label, &mut w.password, width * 0.34);
                let mut at = SECURITY.iter().position(|s| *s == w.security).unwrap_or(2);
                let items: Vec<_> =
                    SECURITY.iter().map(|s| security_name(s).to_string()).enumerate().collect();
                let label = (tr("Bảo mật", "Security"), "security");
                if parts::select(ui, label, width * 0.26, &mut at, &items) {
                    w.security = SECURITY[at].into();
                }
                parts::field(ui, "VLAN", &mut w.vlan, width * 0.12, true);
                if parts::remove(ui, w.id, true) {
                    gone = Some(w.id);
                }
            });
            internet::pin(ui, &mut w.pinned);
        });
    }
    net.wifi.retain(|w| Some(w.id) != gone);
    ui.add_space(4.0);
    let title = tr("Cấp địa chỉ (DHCP)", "Address ranges (DHCP)");
    if heading(ui, title, Some(tr("Thêm dải", "Add a range"))) {
        net.dhcp.push(Dhcp { id: new_id(), ..Dhcp::default() });
    }
    for d in &mut net.dhcp {
        let labels = ["VLAN", tr("Dải cấp phát", "Range")];
        if two(ui, d.id, labels, (&mut d.vlan, &mut d.range)) {
            gone = Some(d.id);
        }
    }
    net.dhcp.retain(|d| Some(d.id) != gone);
    ui.add_space(4.0);
    let title = tr("Mở cổng vào trong", "Open ports");
    if heading(ui, title, Some(tr("Thêm cổng", "Add a port"))) {
        net.forwards.push(Forward { id: new_id(), ..Forward::default() });
    }
    for f in &mut net.forwards {
        let labels = [tr("Cổng ngoài", "Outside"), tr("Tới", "To")];
        if two(ui, f.id, labels, (&mut f.outside, &mut f.inside)) {
            gone = Some(f.id);
        }
    }
    net.forwards.retain(|f| Some(f.id) != gone);
    ui.add_space(4.0);
    heading(ui, tr("Truy cập từ xa", "Remote access"), None);
    let remote = &mut net.remote;
    let mut list = [
        (tr("Cách vào", "Way in"), &mut remote.way, false),
        (tr("Tên miền động", "Dynamic name"), &mut remote.host, true),
    ];
    parts::fields(ui, 2, &mut list);
    let half = share(ui, 2);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        parts::field(ui, tr("Tài khoản", "Account"), &mut remote.user, half, true);
        ui.push_id("remote", |ui| {
            parts::secret_field(ui, tr("Mật khẩu", "Password"), &mut remote.password, half);
        });
    });
    internet::pin(ui, &mut remote.pinned);
    ui.add_space(4.0);
    let full = ui.available_width();
    vlans(ui, full, view);
}

/// A line with two fields and a bin. True when it has to go.
fn two(ui: &mut Ui, id: u64, labels: [&str; 2], (a, b): (&mut String, &mut String)) -> bool {
    ui.push_id(id, |ui| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let width = ui.available_width() - 26.0 - 2.0 * 8.0;
            parts::field(ui, labels[0], a, width * 0.3, true);
            parts::field(ui, labels[1], b, width * 0.7, true);
            parts::remove(ui, id, true)
        })
        .inner
    })
    .inner
}
