//! The menu of a device, opened with the right mouse button in a table.

use crate::app::{App, Then};
use crate::i18n::tr;
use crate::model::Row;
use crate::screens::profiles::Goal;
use crate::theme::{menu_line, MenuItem, Tone};
use crate::{icons, open, trf};
use bsip_core::mac::Mac;
use eframe::egui::Ui;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Do {
    Ping,
    Web(u16),
    RemoteDesktop,
    Ssh,
    SharedFolders,
    Edit(i64),
    /// Open it in the profile of the customer.
    Profile(i64),
    Wake(Mac),
    CopyIp,
    CopyMac(Mac),
}

/// Can a program use this port, and what the menu says about it. `tested` are the ports that a
/// scan tries now: nobody knows about the others.
fn port(row: &Row, port: u16, tested: &[u16]) -> (bool, String) {
    if row.ports().contains(&port) {
        (true, trf!("Cổng {}", "Port {}", port))
    } else if !row.online {
        (false, tr("Máy đang tắt", "The device is offline").into())
    } else if tested.contains(&port) {
        (false, trf!("Cổng {} không mở", "Port {} is not open", port))
    } else {
        (true, trf!("Chưa kiểm tra cổng {}", "Port {} was not checked", port))
    }
}

pub fn show(ui: &mut Ui, row: &Row, tested: &[u16]) -> Option<Do> {
    let mut chosen = None;
    let mut item = |ui: &mut Ui, icon, label: &str, below: &str, action: Option<Do>| {
        ui.add_enabled_ui(action.is_some(), |ui| {
            if ui.add(MenuItem::new(icon, label, below)).clicked() {
                chosen = action;
                ui.close_menu();
            }
        });
    };
    let below = tr("Xem độ trễ và mất gói theo thời gian", "Delay and lost packets over time");
    item(ui, icons::PULSE, tr("Ping liên tục", "Continuous ping"), below, Some(Do::Ping));
    let web = open::web_port(row.ports());
    let below = match web {
        Some(port) => trf!("Cổng {}", "Port {}", port),
        None => tr("Không thấy cổng web nào mở", "No web port is open").into(),
    };
    item(ui, icons::OPEN, tr("Mở trang web", "Open web page"), &below, web.map(Do::Web));
    let programs = [
        (icons::COMPUTER, "Remote Desktop", 3389, Do::RemoteDesktop),
        (icons::SERVER, "SSH", 22, Do::Ssh),
        (icons::NAS, tr("Thư mục chia sẻ", "Shared folders"), 445, Do::SharedFolders),
    ];
    for (icon, label, number, action) in programs {
        let (usable, below) = port(row, number, tested);
        item(ui, icon, label, &below, usable.then_some(action));
    }
    menu_line(ui);
    item(ui, icons::EDIT, tr("Sửa thông tin", "Edit"), "", row.device.map(Do::Edit));
    let below = tr("Tài khoản và mật khẩu đã cất", "The accounts that you keep");
    let label = tr("Mở trong hồ sơ", "Open in the profile");
    item(ui, icons::PROFILE, label, below, row.device.map(Do::Profile));
    let below = match row.mac {
        Some(_) => tr("Gửi Wake-on-LAN tới MAC này", "Sends Wake-on-LAN to its MAC address"),
        None => tr("Không biết MAC của máy này", "The MAC address is not known"),
    };
    item(ui, icons::PLAY, tr("Bật máy từ xa", "Wake up"), below, row.mac.map(Do::Wake));
    item(ui, icons::COPY, tr("Chép IP", "Copy IP"), "", Some(Do::CopyIp));
    item(ui, icons::COPY, tr("Chép MAC", "Copy MAC"), "", row.mac.map(Do::CopyMac));
    chosen
}

impl App {
    pub fn device_action(&mut self, ui: &Ui, action: Do, row: &Row) {
        let mut copy = |text: String| {
            self.toast(trf!("Đã chép {}", "{} copied", text), Tone::Good);
            ui.ctx().copy_text(text);
        };
        match action {
            Do::Ping => self.attempt(Then::Ping(row.ip)),
            Do::CopyIp => copy(row.ip.to_string()),
            Do::CopyMac(mac) => copy(mac.to_string()),
            Do::Web(port) => open::web(row.ip, port),
            Do::RemoteDesktop => open::remote_desktop(row.ip),
            Do::Ssh => open::ssh(row.ip),
            Do::SharedFolders => open::shared_folders(row.ip),
            Do::Profile(device) => self.attempt(Then::Profile(Goal::Device(device))),
            Do::Edit(device) => self.attempt(Then::Show(device)),
            Do::Wake(mac) => self.worker.wake(mac),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::probe::Names;
    use bsip_core::scan::Host;

    #[test]
    fn a_port_is_called_closed_only_when_it_was_tried() {
        let host = Host {
            ip: [10, 0, 0, 5].into(),
            mac: None,
            arp: false,
            ping: None,
            tcp: Some(22),
            open_ports: vec![22],
            names: Names::default(),
        };
        let mut row = Row {
            ip: host.ip,
            device: None,
            name: None,
            mac: None,
            state: Default::default(),
            online: true,
            first_seen: 0,
            last_seen: 0,
            host: Some(host),
            chosen: None,
            identity: Default::default(),
        };
        assert!(port(&row, 22, &[]).0);
        assert!(!port(&row, 3389, &[22, 3389]).0);
        assert!(port(&row, 3389, &[22]).0, "never tried, so the user may");
        (row.online, row.host) = (false, None);
        assert!(!port(&row, 22, &[]).0);
    }
}
