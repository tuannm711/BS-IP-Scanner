//! Saves what a screen shows as an Excel or CSV file.

use crate::app::App;
use crate::i18n::{date, date_time, now, tr};
use crate::model::Row;
use crate::screens::about::{basis_name, found_text, kind_name, system_text, vendor_text};
use crate::theme::{state_badge, Basis, Tone};
use crate::trf;
use bsip_core::export::Table;
use bsip_core::identify::Found;

/// A name that Windows accepts for a file.
fn file_name(parts: [&str; 3]) -> String {
    let name = parts.join(" ").replace('/', "-");
    let allowed = |c: &char| !"\\:*?\"<>|".contains(*c) && !c.is_control();
    let name: String = name.chars().filter(allowed).take(120).collect();
    format!("{}.xlsx", name.trim())
}

impl App {
    /// Asks where to save the table and writes it, both on another thread.
    pub fn export(&mut self, table: Table) {
        if self.exporting {
            return;
        }
        self.exporting = true;
        let site = self.site().map(|s| s.name.clone()).unwrap_or_default();
        let name = file_name([&site, &table.name, &date(now())]);
        self.worker.export(self.files.clone().set_file_name(name), table);
    }

    /// The answer to [`App::export`]: the name of the file, or nothing when the user left.
    pub fn exported(&mut self, answer: Result<Option<String>, String>) {
        self.exporting = false;
        match answer {
            Ok(Some(file)) => self.toast(trf!("Đã lưu {}", "{} is saved", file), Tone::Good),
            Ok(None) => {}
            Err(e) => {
                let text = trf!("Không lưu được tệp: {}", "The file was not saved: {}", e);
                self.toast(text, Tone::Bad);
            }
        }
    }

    /// Devices with everything known about them.
    pub fn device_table(&self, name: &str, rows: &[&Row]) -> Table {
        let site = self.site();
        let head = [
            tr("Địa chỉ IP", "IP address"),
            tr("Tên", "Name"),
            tr("Trạng thái", "State"),
            tr("Kết nối", "Connection"),
            tr("Loại", "Type"),
            tr("Độ chắc chắn", "Certainty"),
            tr("Hãng", "Maker"),
            "Model",
            tr("Hệ điều hành", "System"),
            "Serial",
            "Firmware",
            "MAC",
            "VLAN",
            tr("Cổng mở", "Open ports"),
            tr("Vị trí", "Location"),
            tr("Người phụ trách", "Owner"),
            tr("Ghi chú", "Notes"),
            tr("Thấy lần đầu", "First seen"),
            tr("Thấy lần cuối", "Last seen"),
        ];
        let line = |row: &&Row| {
            let id = &*row.identity;
            let text = |f: &Option<Found<String>>| f.as_ref().map(found_text).unwrap_or_default();
            let device = self.data.devices.iter().find(|d| Some(d.id) == row.device);
            let details = device.map(|d| d.details.clone()).unwrap_or_default();
            let ports: Vec<_> = row.ports().iter().map(u16::to_string).collect();
            let vlan = site.and_then(|s| s.vlan_of(row.ip));
            let sure = row.basis().map(|basis| match basis {
                // The file may go to people for whom "you" is someone else.
                Basis::Chosen => tr("Người dùng chọn", "Chosen by the user"),
                found => basis_name(found),
            });
            vec![
                row.ip.to_string(),
                row.name.clone().unwrap_or_default(),
                state_badge(row.state).0.to_string(),
                match row.online {
                    true => tr("Đang bật", "Online").to_string(),
                    false => tr("Đang tắt", "Offline").to_string(),
                },
                row.kind().map(kind_name).unwrap_or_default().to_string(),
                sure.unwrap_or_default().to_string(),
                vendor_text(row, site),
                text(&id.model),
                id.system.as_ref().map(system_text).unwrap_or_default(),
                text(&id.serial),
                text(&id.firmware),
                row.mac.map(|m| m.to_string()).unwrap_or_default(),
                vlan.map(|v| format!("{} {}", v.number, v.name)).unwrap_or_default(),
                ports.join(", "),
                details.location,
                details.owner,
                details.notes,
                date_time(row.first_seen),
                date_time(row.last_seen),
            ]
        };
        Table {
            name: name.into(),
            head: head.map(String::from).to_vec(),
            rows: rows.iter().map(line).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_get_allowed_names() {
        let name = file_name(["Kho: A/B", "Thiết bị", "24/12/2026"]);
        assert_eq!(name, "Kho A-B Thiết bị 24-12-2026.xlsx");
    }
}
