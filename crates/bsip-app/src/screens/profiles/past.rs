//! What changed and when, with earlier passwords.

use super::parts;
use super::{Act, OpenUi};
use crate::i18n::{clock, date, tr};
use crate::screens::about::kind_name;
use crate::theme::{self, pal};
use bsip_core::identify::Kind;
use bsip_core::profile::history::Field;
use bsip_core::profile::{Change, Customer, Profile};
use eframe::egui::{vec2, Id, Ui};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Filter {
    #[default]
    All,
    Passwords,
    Others,
}

/// As many lines as are shown at once.
const MOST: usize = 200;

fn field_name(field: Field) -> &'static str {
    use Field as F;
    match field {
        F::Profile => tr("Hồ sơ", "Profile"),
        F::Contact => tr("Người liên hệ", "Contact"),
        F::Line => tr("Đường internet", "Internet line"),
        F::Item => tr("Thiết bị", "Device"),
        F::Account => tr("Tài khoản", "Account"),
        F::Wifi => "Wi-Fi",
        F::Dhcp => tr("Dải DHCP", "DHCP range"),
        F::Forward => tr("Mở cổng", "Open port"),
        F::File => tr("Tệp", "File"),
        F::Name => tr("Tên", "Name"),
        F::Address => tr("Địa chỉ", "Address"),
        F::Role => tr("Vai trò", "Role"),
        F::Phone => tr("Điện thoại", "Phone"),
        F::Email => "Email",
        F::Installed => tr("Ngày lắp", "Installed"),
        F::Installer => tr("Người lắp", "Installer"),
        F::Warranty => tr("Hết bảo hành", "Warranty until"),
        F::Notes => tr("Ghi chú", "Notes"),
        F::Provider => tr("Nhà cung cấp", "Provider"),
        F::Contract => tr("Số hợp đồng", "Contract"),
        F::Support => tr("Điện thoại hỗ trợ", "Support phone"),
        F::Plan => tr("Gói cước", "Plan"),
        F::Way => tr("Kiểu kết nối", "Connection"),
        F::Vlan => "VLAN",
        F::User => tr("Tên đăng nhập", "User name"),
        F::Password => tr("Mật khẩu", "Password"),
        F::StaticAddress => tr("IP tĩnh", "Static IP"),
        F::Gateway => "Gateway",
        F::Dns => "DNS",
        F::Mac => "MAC",
        F::Kind => tr("Loại", "Type"),
        F::Model => "Model",
        F::Serial => "Serial",
        F::Place => tr("Vị trí", "Place"),
        F::Web => tr("Trang quản lý", "Web page"),
        F::Security => tr("Bảo mật", "Security"),
        F::Range => tr("Dải cấp phát", "Range"),
        F::Outside => tr("Cổng ngoài", "Outside port"),
        F::Inside => tr("Tới", "To"),
        F::RemoteWay => tr("Cách vào từ xa", "Remote way in"),
        F::RemoteHost => tr("Tên miền động", "Dynamic name"),
        F::RemoteUser => tr("Tài khoản từ xa", "Remote account"),
        F::RemotePassword => tr("Mật khẩu từ xa", "Remote password"),
        F::Label => tr("Tên tài khoản", "Account name"),
    }
}

pub fn show(
    ui: &mut Ui,
    customer: &Customer,
    one: &Profile,
    state: &mut OpenUi,
    acts: &mut Vec<Act>,
) {
    let p = pal();
    let is_secret = |c: &Change| Field::from_code(c.field).is_some_and(Field::is_secret);
    let mut all: Vec<&Change> = one.history.iter().chain(&customer.history).collect();
    all.sort_by_key(|c| std::cmp::Reverse(c.time));
    let secrets = all.iter().filter(|c| is_secret(c)).count();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let items = [
            (Filter::All, tr("Tất cả", "All"), all.len()),
            (Filter::Passwords, tr("Mật khẩu", "Passwords"), secrets),
            (Filter::Others, tr("Thông tin khác", "Other"), all.len() - secrets),
        ];
        for (filter, label, count) in items {
            if theme::chip(ui, label, Some(count), state.past == filter).clicked() {
                state.past = filter;
            }
        }
    });
    all.retain(|c| match state.past {
        Filter::All => true,
        Filter::Passwords => is_secret(c),
        Filter::Others => !is_secret(c),
    });
    all.truncate(MOST);
    if all.is_empty() {
        theme::note(ui, tr("Chưa có thay đổi nào.", "Nothing has changed yet."));
    } else {
        let columns = [
            (tr("Lúc", "When"), 0.14),
            (tr("Mục", "What"), 0.28),
            (tr("Trước", "Before"), 0.29),
            (tr("Sau", "After"), 0.29),
        ];
        parts::list(ui, "past", &columns, (all.len(), 52.0), None, |ui, i, cells| {
            let c = all[i];
            let field = Field::from_code(c.field);
            let (at, width) = cells[0];
            let up = vec2(0.0, 9.0);
            let (day, time) = (date(c.time), clock(c.time));
            theme::text(ui.painter(), at - up, width, &day, theme::regular(13.0), p.text);
            theme::text(ui.painter(), at + up, width, &time, theme::regular(12.0), p.text2);
            let (at, width) = cells[1];
            let name = field.map_or(tr("Mục khác", "Other"), field_name);
            let (title, about) = match c.item.trim() {
                "" => (name, ""),
                item => (item, name),
            };
            let shift = if about.is_empty() { 0.0 } else { 9.0 };
            let up = vec2(0.0, shift);
            theme::text(ui.painter(), at - up, width, title, theme::semi(13.0), p.text);
            theme::text(ui.painter(), at + up, width, about, theme::regular(12.0), p.text2);
            for (n, value) in [&c.before, &c.after].into_iter().enumerate() {
                let cell = cells[2 + n];
                if is_secret(c) {
                    let id = Id::new(("past", c.time, c.field, &c.item, n));
                    let name = match n {
                        0 => tr("mật khẩu cũ", "the old password"),
                        _ => tr("mật khẩu", "the password"),
                    };
                    parts::secret_at(ui, cell, id, name, value, acts);
                    continue;
                }
                let kind = Kind::from_code(value).filter(|_| field == Some(Field::Kind));
                let text = kind.map_or(value.as_str(), |k| kind_name(k));
                parts::cell(ui, cell, text, theme::regular(13.0), p.text);
            }
        });
    }
    ui.add_space(4.0);
    let text = tr(
        "Mật khẩu cũ được giữ để bạn vẫn vào được thiết bị chưa đổi kịp. Lịch sử cũng được mã \
         hoá như phần còn lại của hồ sơ.",
        "Old passwords are kept, so that you can still get into a device that was not changed \
         yet. The history is encrypted like the rest of the profile.",
    );
    theme::label(ui, text, theme::regular(12.5), p.text2);
}
