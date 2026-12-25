//! What the app says about the type of a device and why it thinks so.

use crate::i18n::{is_english, tr};
use crate::icons::{self, Icon};
use crate::model::Row;
use crate::theme::Basis;
use crate::trf;
use bsip_core::identify::{short_vendor, Clue, Confidence, Field, Found, Identity, Kind};
use bsip_core::oui;
use bsip_core::site::Site;

pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Router => "Router",
        Kind::Switch => "Switch",
        Kind::AccessPoint => tr("Điểm Wi-Fi", "Access point"),
        Kind::Firewall => tr("Tường lửa", "Firewall"),
        Kind::Computer => tr("Máy tính", "Computer"),
        Kind::Server => tr("Máy chủ", "Server"),
        Kind::Phone => tr("Điện thoại", "Phone"),
        Kind::Printer => tr("Máy in", "Printer"),
        Kind::Camera => "Camera",
        Kind::Nas => "NAS",
        Kind::Tv => tr("Tivi", "TV"),
        Kind::IpPhone => tr("Điện thoại IP", "IP phone"),
        Kind::SmartHome => tr("Nhà thông minh", "Smart home"),
        Kind::VirtualMachine => tr("Máy ảo", "Virtual machine"),
        Kind::Other => tr("Loại khác", "Other"),
    }
}

pub fn kind_icon(kind: Option<Kind>) -> Icon {
    match kind {
        Some(Kind::Router) => icons::ROUTER,
        Some(Kind::Switch) => icons::SWITCH,
        Some(Kind::AccessPoint) => icons::WIFI,
        Some(Kind::Firewall) => icons::SHIELD,
        Some(Kind::Computer | Kind::VirtualMachine) => icons::COMPUTER,
        Some(Kind::Server) => icons::SERVER,
        Some(Kind::Phone | Kind::IpPhone) => icons::PHONE,
        Some(Kind::Printer) => icons::PRINTER,
        Some(Kind::Camera) => icons::CAMERA,
        Some(Kind::Nas) => icons::NAS,
        Some(Kind::Tv) => icons::TV,
        Some(Kind::SmartHome) => icons::CHIP,
        Some(Kind::Other) | None => icons::UNKNOWN,
    }
}

pub fn confidence_name(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Confirmed => tr("Chắc chắn", "Confirmed"),
        Confidence::Likely => tr("Có khả năng", "Likely"),
        Confidence::Guess => tr("Suy đoán", "Guess"),
    }
}

pub fn basis_name(basis: Basis) -> &'static str {
    match basis {
        Basis::Found(confidence) => confidence_name(confidence),
        Basis::Chosen => tr("Bạn chọn", "Your choice"),
    }
}

/// The type of a device: what the user chose, else what the app found.
impl Row {
    pub fn kind(&self) -> Option<Kind> {
        self.chosen.or(self.identity.kind.as_ref().map(|k| k.value))
    }

    pub fn kind_text(&self) -> String {
        match self.chosen {
            Some(kind) => kind_name(kind).into(),
            None => kind_text(&self.identity),
        }
    }

    pub fn basis(&self) -> Option<Basis> {
        let found = self.identity.kind.as_ref().map(|k| Basis::Found(k.confidence));
        self.chosen.map(|_| Basis::Chosen).or(found)
    }
}

/// What the app says itself about a type that the user chose.
pub fn chosen_text(row: &Row) -> Option<String> {
    let chosen = row.chosen?;
    let found = kind_text(&row.identity);
    Some(match &row.identity.kind {
        None => tr(
            "Bạn đã chọn loại này. Phần mềm chưa tự nhận ra được.",
            "You chose this type. The app could not find it out itself.",
        )
        .into(),
        Some(k) if k.value == chosen && k.or.is_none() => tr(
            "Bạn đã chọn loại này, và phần mềm cũng nhận ra như vậy.",
            "You chose this type, and the app thinks the same.",
        )
        .into(),
        Some(k) if k.confidence == Confidence::Confirmed => trf!(
            "Bạn đã chọn loại này. Phần mềm nhận ra là {}, và những lần quét sau không đổi lựa \
             chọn của bạn.",
            "You chose this type. The app found {}, and later scans do not change your choice.",
            found
        ),
        Some(_) => trf!(
            "Bạn đã chọn loại này. Phần mềm đoán là {}, và những lần quét sau không đổi lựa \
             chọn của bạn.",
            "You chose this type. The app guesses {}, and later scans do not change your choice.",
            found
        ),
    })
}

/// What usually answers at a port. Nobody has checked what really does.
fn port_name(port: u16) -> Option<&'static str> {
    Some(match port {
        21 => "FTP",
        22 => "SSH",
        23 => "Telnet",
        25 => tr("gửi mail (SMTP)", "mail (SMTP)"),
        53 => "DNS",
        80 | 8000 | 8080 => tr("trang web", "web page"),
        443 | 8443 => tr("trang web (HTTPS)", "web page (HTTPS)"),
        110 => tr("nhận mail (POP3)", "mail (POP3)"),
        143 => tr("nhận mail (IMAP)", "mail (IMAP)"),
        135 => "Windows RPC",
        139 | 445 => tr("chia sẻ tệp (SMB)", "file sharing (SMB)"),
        554 => tr("hình camera (RTSP)", "camera (RTSP)"),
        631 => tr("in qua mạng (IPP)", "printing (IPP)"),
        1433 => "SQL Server",
        3306 => "MySQL",
        3389 => "Remote Desktop",
        5432 => "PostgreSQL",
        5900 => "VNC",
        9100 => tr("máy in", "printer"),
        _ => return None,
    })
}

pub fn port_text(port: u16) -> String {
    match port_name(port) {
        Some(name) => format!("{port}, {name}"),
        None => port.to_string(),
    }
}

fn two(first: &str, or: Option<&str>) -> String {
    match or {
        Some(or) => trf!("{} hoặc {}", "{} or {}", first, or),
        None => first.to_string(),
    }
}

/// The type that the app found, or that it is not known.
pub fn kind_text(identity: &Identity) -> String {
    match &identity.kind {
        Some(f) => two(kind_name(f.value), f.or.map(kind_name)),
        None => tr("Chưa rõ", "Not known").into(),
    }
}

pub fn found_text(found: &Found<String>) -> String {
    two(&found.value, found.or.as_deref())
}

/// The operating system. The rules write "or" and "to" in English.
pub fn system_text(found: &Found<String>) -> String {
    let text = found_text(found);
    if is_english() {
        return text;
    }
    text.replace(" or ", " hoặc ").replace(" to ", " đến ")
}

/// The maker: as recognised, or that of the network card.
pub fn vendor_text(row: &Row, site: Option<&Site>) -> String {
    if let Some(vendor) = &row.identity.vendor {
        return found_text(vendor);
    }
    let is_gateway = site.is_some_and(|s| s.gateway_ip == Some(row.ip));
    let Some(mac) = row.mac else { return tr("Không có MAC", "No MAC address").into() };
    match oui::vendor(mac) {
        Some(vendor) => short_vendor(vendor),
        // The gateway may use such an address without being a phone.
        None if mac.is_randomised() && !is_gateway => tr("MAC ngẫu nhiên", "Random MAC").into(),
        None => tr("Chưa rõ hãng", "Maker not known").into(),
    }
}

/// The most useful words about a device for one cell of a table.
pub fn maker_and_model(row: &Row, site: Option<&Site>) -> String {
    let vendor = row.identity.vendor.as_ref().map(found_text);
    match (vendor, &row.identity.model, &row.identity.system) {
        (Some(vendor), Some(model), _) => format!("{vendor} {}", found_text(model)),
        (Some(vendor), None, Some(system)) => format!("{vendor} · {}", system_text(system)),
        (None, Some(model), _) => found_text(model),
        (None, None, Some(system)) => system_text(system),
        (_, None, None) => vendor_text(row, site),
    }
}

/// The name of the source for one line.
pub fn source_name(field: Field) -> &'static str {
    use Field::*;
    match field {
        WebTitle | WebServer | WebRealm | WebGoto => tr("Trang web", "Web page"),
        Ssh => "SSH",
        UpnpType | UpnpMaker | UpnpModel | UpnpName | UpnpSerial => "UPnP",
        MdnsService | MdnsMaker | MdnsModel | MdnsPrinter | MdnsName | MdnsCategory
        | MdnsSerial | MdnsFirmware => "mDNS",
        OnvifName | OnvifHardware => "ONVIF",
        WsdType => "WS-Discovery",
        SmbVersion | SmbName | SmbDomain => tr("Chia sẻ tệp (SMB)", "File sharing (SMB)"),
        IppModel | IppFirmware => tr("Dịch vụ in (IPP)", "Printing (IPP)"),
        Mac | MacVendor | RandomMac => tr("Địa chỉ MAC", "MAC address"),
        Name => tr("Tên máy", "Host name"),
        Port => tr("Cổng mở", "Open ports"),
        Ttl => "Ping",
        Gateway => "Gateway",
    }
}

/// The part of a long identifier that people can read.
fn short(clue: &Clue) -> &str {
    let text = clue.text.as_str();
    match clue.field {
        Field::UpnpType => text.rsplit(':').nth(1).unwrap_or(text),
        Field::WsdType => text.rsplit([' ', ':']).next().unwrap_or(text),
        Field::MdnsService => text.split('.').next().unwrap_or(text).trim_start_matches('_'),
        _ => text,
    }
}

/// One sentence that says what a clue tells.
pub fn sentence(clue: &Clue) -> String {
    use Field::*;
    let text = short(clue);
    match clue.field {
        WebTitle => trf!(
            "Trang web của thiết bị có tiêu đề “{}”.", "Its web page has the title “{}”.", text
        ),
        WebServer => trf!(
            "Máy chủ web của thiết bị tự xưng là “{}”.", "Its web server calls itself “{}”.", text
        ),
        WebRealm => trf!(
            "Trang đăng nhập của thiết bị ghi “{}”.", "Its web login says “{}”.", text
        ),
        WebGoto => trf!("Trang web dẫn tới “{}”.", "Its web page leads to “{}”.", text),
        Ssh => trf!("Dịch vụ SSH tự xưng là “{}”.", "Its SSH service calls itself “{}”.", text),
        MdnsService => trf!(
            "Thiết bị thông báo dịch vụ “{}”.", "It announces the service “{}”.", text
        ),
        MdnsCategory => trf!(
            "Thiết bị khai nhóm HomeKit số {}.", "It names the HomeKit category {}.", text
        ),
        SmbVersion => trf!(
            "Dịch vụ chia sẻ tệp báo Windows phiên bản {}.",
            "Its file sharing names Windows version {}.",
            text
        ),
        MacVendor => {
            trf!("Địa chỉ MAC thuộc {}.", "The MAC address belongs to {}.", short_vendor(text))
        }
        Mac => trf!(
            "Địa chỉ MAC {} thuộc dải của máy ảo.",
            "The MAC address {} is one of virtual machines.",
            text
        ),
        RandomMac => tr(
            "Máy dùng MAC ngẫu nhiên như điện thoại.",
            "It uses a random MAC address, as phones do.",
        )
        .into(),
        Name => trf!("Tên máy là “{}”.", "Its name is “{}”.", text),
        Port => trf!("Cổng {} đang mở.", "Port {} is open.", text),
        Ttl => tr("Máy trả lời ping giống Windows.", "It answers ping as Windows does.").into(),
        Gateway => tr("Đây là gateway của mạng.", "It is the gateway of the network.").into(),
        field => trf!(
            "Thiết bị tự khai qua {}: “{}”.", "It says over {}: “{}”.", source_name(field), text
        ),
    }
}

/// Why the app thinks so: the clues that decided, and the network card when it agrees.
pub fn why(row: &Row) -> String {
    let mut out: Vec<String> = row.identity.reasons().into_iter().map(sentence).collect();
    let card = row.mac.and_then(oui::vendor);
    if let (Some(card), Some(vendor)) = (card, &row.identity.vendor) {
        if short_vendor(card) == vendor.value {
            out.extend(Clue::new(Field::MacVendor, card).map(|c| sentence(&c)));
        }
    }
    let mut seen: Vec<String> = vec![];
    out.retain(|s| !seen.contains(s) && { seen.push(s.clone()); true });
    out.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::identify::conclude;

    #[test]
    fn long_identifiers_are_shortened() {
        let text = |field, text: &str| sentence(&Clue::new(field, text).unwrap());
        let kind = "urn:schemas-upnp-org:device:InternetGatewayDevice:1";
        assert!(text(Field::UpnpType, kind).contains("“InternetGatewayDevice”"));
        assert!(text(Field::WsdType, "wsdp:Device pub:Computer").contains("“Computer”"));
        assert!(text(Field::MdnsService, "_ipp._tcp").contains("“ipp”"));
        assert!(text(Field::MacVendor, "Hewlett Packard").contains("HP."));
    }

    #[test]
    fn systems_are_said_in_vietnamese() {
        let clue = Clue::new(Field::SmbVersion, "10.0.17763").unwrap();
        let system = conclude(&[clue]).system.unwrap();
        assert_eq!(system_text(&system), "Windows 10 1809 hoặc Server 2019");
    }

    /// The table and the details beside it must name the same maker.
    #[test]
    fn the_table_always_names_the_maker() {
        let row = |clues: &[(Field, &str)]| {
            let clues: Vec<_> = clues.iter().filter_map(|(f, t)| Clue::new(*f, t)).collect();
            Row {
                ip: [10, 0, 0, 5].into(),
                device: None,
                name: None,
                mac: None,
                state: Default::default(),
                online: true,
                first_seen: 0,
                last_seen: 0,
                host: None,
                chosen: None,
                identity: std::sync::Arc::new(conclude(&clues)),
            }
        };
        let maker = (Field::MacVendor, "Ubiquiti Inc");
        let linux = (Field::Ssh, "SSH-2.0-dropbear_2024.86");
        let model = (Field::UpnpModel, "U6-Lite");
        for (clues, expected) in [
            (&[maker, linux][..], "Ubiquiti · Linux"),
            (&[maker], "Ubiquiti"),
            (&[linux], "Linux"),
            (&[maker, linux, model], "Ubiquiti U6-Lite"),
            (&[], "Không có MAC"),
        ] {
            assert_eq!(maker_and_model(&row(clues), None), expected);
        }
    }
}
