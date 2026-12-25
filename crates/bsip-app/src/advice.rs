//! What is said about the checks of an assessment: what was measured, what is right, and what to
//! do. For the screens as well as for the report.

use crate::i18n::{count, decimal, how_long, share, tr};
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::rating::Rating;
use crate::screens::infra::speed_text;
use crate::shield::Shield;
use crate::{issues, trf, words};
use bsip_core::assess::{group_points, issues_of, Check, Group, Level, Mark, Outcome, Why};
use bsip_core::dhcp::Stand;
use bsip_core::security::judge::Issue;
use bsip_core::store::Assessment;

pub type Step = (String, String);

pub fn group_name(group: Group) -> &'static str {
    match group {
        Group::Security => tr("Bảo mật", "Security"),
        Group::Wiring => tr("Hạ tầng", "Infrastructure"),
        Group::Stability => tr("Ổn định", "Stability"),
        Group::Internet => "Internet",
        Group::Addresses => tr("Địa chỉ IP", "Addresses"),
        Group::Documents => tr("Hồ sơ", "Documents"),
    }
}

pub fn group_icon(group: Group) -> Icon {
    match group {
        Group::Security => icons::SECURITY,
        Group::Wiring => icons::NETWORK,
        Group::Stability => icons::GAUGE,
        Group::Internet => icons::GLOBE,
        Group::Addresses => icons::TAG,
        Group::Documents => icons::PROFILE,
    }
}

/// What a group looks at.
pub fn group_about(group: Group) -> &'static str {
    match group {
        Group::Security => tr(
            "Lỗ hổng, cổng rủi ro, mã hoá, thiết bị lạ",
            "Weaknesses, risky ports, encryption, unknown devices",
        ),
        Group::Wiring => tr(
            "Đường nối switch, VLAN, cổng lỗi, sơ đồ",
            "Lines between switches, VLANs, bad ports, the map",
        ),
        Group::Stability => tr(
            "Tỷ lệ có mặt của gateway, máy chủ, switch",
            "How often the gateway, servers and switches answer",
        ),
        Group::Internet => tr(
            "Tốc độ so với gói cước, độ trễ, mất gói",
            "Speed compared with the plan, delay, loss",
        ),
        Group::Addresses => tr(
            "Máy cấp địa chỉ, dải còn chỗ, trùng IP",
            "Who hands out addresses, room in the range, conflicts",
        ),
        Group::Documents => tr(
            "Tài khoản, liên hệ, cấu hình, sao lưu",
            "Accounts, contacts, settings, backups",
        ),
    }
}

pub fn level_name(level: Level) -> &'static str {
    match level {
        Level::Good => tr("Tốt", "Good"),
        Level::Fair => tr("Khá", "Fair"),
        Level::Medium => tr("Trung bình", "Medium"),
        Level::Poor => tr("Yếu", "Poor"),
    }
}

/// The check as something that should be so.
pub fn name(check: Check) -> &'static str {
    use Check::*;
    match check {
        Exploited => tr("Không có lỗ hổng đang bị khai thác", "No weakness under attack"),
        Password => tr("Mọi dịch vụ đều đòi mật khẩu", "Every service asks for a password"),
        Telnet => tr("Không dùng Telnet và FTP", "No Telnet and no FTP"),
        Smb1 => tr("Không dùng SMB phiên bản 1", "No SMB version 1"),
        Flaws => tr("Phần mềm không có lỗ hổng đã biết", "No known weaknesses"),
        Certificates => tr("Chứng chỉ còn hạn", "Certificates are valid"),
        OldTls => tr("Mã hoá không dùng TLS cũ", "No old versions of TLS"),
        Ssh => tr("SSH dùng khoá đủ mạnh", "SSH has strong keys"),
        PlainPages => tr("Trang quản trị có mã hoá", "Admin pages are encrypted"),
        Remote => tr("Điều khiển từ xa không mở rộng", "Remote control is not open to all"),
        Databases => tr("Cơ sở dữ liệu không mở ra mạng", "Databases are not open"),
        Unsigned => tr("Chia sẻ tệp có ký xác nhận", "File sharing is signed"),
        Strangers => tr("Mọi thiết bị đều đã nhận diện", "Every device is known"),
        Banned => tr("Không có thiết bị bị cấm", "No device that is not allowed"),
        Links => tr("Đường nối giữa các switch đủ nhanh", "Lines between switches are fast"),
        Separate => tr("Camera và văn phòng tách riêng", "Cameras are apart from the office"),
        Chain => tr("Không quá 3 switch nối tiếp", "At most 3 switches in a row"),
        Hidden => tr("Không có switch lạ trên đường dây", "No unknown switch on a line"),
        Loops => tr("Không có vòng lặp", "No loops"),
        PortErrors => tr("Cổng switch không báo lỗi", "Ports without errors"),
        SlowPorts => tr("Cổng chạy đúng tốc độ", "Ports run at full speed"),
        Vlans => tr("VLAN khớp ở hai đầu dây", "VLANs fit at both ends"),
        Placed => tr("Thiết bị ở đúng VLAN", "Devices are in the right VLAN"),
        Managed => tr("Switch quản lý ở VLAN riêng", "Switches are managed apart"),
        Floors => tr("Tốc độ giữa hai tầng", "Speed between two floors"),
        Readable => tr("Đọc được mọi switch", "Every switch can be read"),
        Gateway => tr("Gateway luôn trả lời", "The gateway always answers"),
        Servers => tr("Máy chủ và NAS luôn trả lời", "Servers and NAS always answer"),
        Gear => tr("Switch và Wi-Fi luôn trả lời", "Switches and Wi-Fi always answer"),
        Drops => tr("Không thiết bị nào hay rớt mạng", "Nothing drops out again and again"),
        LanDelay => tr("Độ trễ trong mạng thấp", "Low delay inside the network"),
        Watched => tr("Thiết bị quan trọng được giám sát", "Important devices are watched"),
        Plan => tr("Tốc độ internet đúng gói cước", "The internet is as fast as paid for"),
        Busy => tr("Độ trễ khi đường truyền bận", "Delay while the line is busy"),
        Uptime => tr("Internet luôn hoạt động", "The internet always works"),
        Loss => tr("Internet không mất gói", "The internet loses no packets"),
        OneServer => tr("Chỉ một nơi cấp địa chỉ IP", "One server hands out addresses"),
        Room => tr("Dải cấp địa chỉ còn chỗ", "The range has room"),
        Conflicts => tr("Không trùng địa chỉ IP", "No address is used twice"),
        Overlap => tr("IP cố định nằm ngoài dải cấp", "Fixed addresses are outside the range"),
        Fixed => tr("Máy chủ, máy in có IP cố định", "Servers and printers have fixed addresses"),
        Configs => tr("Cấu hình switch đã lưu lại", "Settings of the switches are kept"),
        Logins => tr("Mật khẩu switch đã ghi lại", "Logins of the switches are kept"),
        Provider => tr("Có thông tin nhà mạng", "The provider is written down"),
        Contacts => tr("Có người liên hệ của khách", "There is somebody to call"),
        Names => tr("Thiết bị có tên", "Devices have names"),
        VlanNotes => tr("VLAN có tên và dải mạng", "VLANs have a name and a network"),
        Backup => tr("Hồ sơ được sao lưu", "The profiles are backed up"),
    }
}

pub fn icon(check: Check) -> Icon {
    use Check::*;
    match check {
        Hidden | Readable | Managed | Gear => icons::SWITCH,
        Links | Chain | Loops | Floors => icons::LINK,
        PortErrors | SlowPorts => icons::SOCKET,
        Vlans | Placed | VlanNotes => icons::VLAN,
        Separate => icons::CAMERA,
        Gateway => icons::ROUTER,
        Servers => icons::NAS,
        Drops => icons::UNPLUG,
        LanDelay | Busy => icons::GAUGE,
        Watched => icons::PULSE,
        Plan => icons::SPEED,
        Uptime | Loss | Provider => icons::GLOBE,
        OneServer | Room | Conflicts | Overlap | Fixed | Names => icons::TAG,
        Configs => icons::FILE,
        Logins => icons::KEY,
        Contacts => icons::USER,
        Backup => icons::DATA,
        Strangers | Banned => icons::DEVICES,
        _ => issues_of(check).first().map_or(icons::SECURITY, |i| issues::icon(*i)),
    }
}

/// What is right, in few words.
pub fn goal(check: Check) -> &'static str {
    use Check::*;
    match check {
        Exploited | Password | Telnet | Smb1 | Flaws | Certificates | OldTls | Ssh | PlainPages
        | Remote | Databases | Unsigned | Strangers | Banned | Hidden | Loops | PortErrors
        | SlowPorts | Conflicts | Overlap => tr("Không có", "None"),
        Links => tr("Từ 1 Gbps", "At least 1 Gbps"),
        Separate => tr("Không lẫn nhau", "Not mixed"),
        Chain => tr("Tối đa 3 tầng", "At most 3"),
        Vlans => tr("Khớp mọi đường nối", "They fit everywhere"),
        Placed | Managed | Watched | Fixed => tr("Đủ mọi thiết bị", "All devices"),
        Floors => tr("Từ 800 Mbps", "At least 800 Mbps"),
        Readable | Configs | Logins => tr("Đủ mọi switch", "All switches"),
        Gateway => tr("Từ 99,9%", "At least 99.9%"),
        Servers | Gear | Uptime => tr("Từ 99,5%", "At least 99.5%"),
        Drops => tr("Dưới 5 lần trong 30 ngày", "Less than 5 in 30 days"),
        LanDelay => tr("Dưới 5 ms", "Below 5 ms"),
        Plan => tr("Từ 80% gói cước", "At least 80% of the plan"),
        Busy => tr("Tăng dưới 60 ms", "Less than 60 ms more"),
        Loss => tr("Dưới 1%", "Below 1%"),
        OneServer => tr("1 máy", "One"),
        Room => tr("Dưới 80%", "Below 80%"),
        Provider | Contacts => tr("Có ghi", "Written down"),
        Names => tr("Từ 90% thiết bị", "At least 90%"),
        VlanNotes => tr("Đủ mọi VLAN", "All VLANs"),
        Backup => tr("Trong 35 ngày", "Within 35 days"),
    }
}

/// Why something was not measured.
pub fn unknown(why: Why) -> &'static str {
    match why {
        Why::Scan => tr("Chưa quét mạng", "Not scanned"),
        Why::Switches => tr("Chưa đọc được switch nào", "No switch was read"),
        Why::Security => tr("Chưa kiểm tra bảo mật", "Security was not checked"),
        Why::Monitoring => tr("Chưa đủ 7 ngày giám sát", "Not watched for 7 days"),
        Why::Search => tr("Chưa tìm máy cấp địa chỉ", "Not searched"),
        Why::Speed => tr("Chưa đo tốc độ internet", "Internet not measured"),
        Why::Plan => tr("Chưa biết gói cước", "The plan is not known"),
        Why::Range => tr("Chưa biết dải đang cấp", "The range is not known"),
        Why::Partner => tr("Cần một máy ở mỗi tầng", "Needs a computer on each floor"),
        Why::Locked => tr("Hồ sơ đang khoá", "The profile is locked"),
        Why::Nothing => tr("Mạng này không có", "Not in this network"),
        Why::Again => tr("Chờ lần đánh giá tới", "Waits for the next assessment"),
    }
}

/// About how many minutes it takes, and whether the network stops meanwhile.
pub fn effort(o: &Outcome) -> (u32, bool) {
    use Check::*;
    let each = o.seen.devices.len().clamp(1, 8) as u32;
    match o.check {
        Exploited | Flaws => (30 * each, true),
        Password | Remote => (10 * each, false),
        Telnet | Ssh | OldTls | Unsigned => (15 * each, false),
        Smb1 | Certificates | PlainPages | Databases => (20 * each, false),
        Strangers | Names | Fixed => ((5 * each).max(10), false),
        Banned | OneServer => (15 * each, false),
        Links | Separate | PortErrors | SlowPorts => ((30 * each).max(60), true),
        Chain | Hidden | Loops => (120, true),
        Vlans | Placed | Managed => (60, true),
        Floors | Gateway | Servers | Gear | Drops | LanDelay | Uptime => (60, false),
        Plan | Loss | Provider | Contacts | Backup | Watched => (10, false),
        Busy | Room | Conflicts | Overlap => (15, false),
        Readable | Configs => (10 * each, false),
        Logins => (5 * each, false),
        VlanNotes => (10, false),
    }
}

/// `30 phút`, `Khoảng 1 giờ`
pub fn effort_text(o: &Outcome) -> String {
    how_long(i64::from(effort(o).0) * 60)
}

/// Texts that name devices of a site.
pub struct Teller<'a> {
    pub infra: &'a Infra,
    pub shield: &'a Shield,
    pub rating: &'a Rating,
    /// Without them no address is said, not even for a device without a name.
    pub addresses: bool,
}

impl Teller<'_> {
    pub fn device(&self, id: i64) -> String {
        match self.addresses || self.has_name(id) {
            true => match self.infra.device_name(id) {
                // It was deleted since.
                name if name.is_empty() => tr("thiết bị đã xoá", "a deleted device").into(),
                name => name,
            },
            false => tr("thiết bị chưa có tên", "a device without a name").into(),
        }
    }

    /// One name, or how many there are.
    fn who(&self, o: &Outcome) -> String {
        match o.seen.devices.as_slice() {
            [] => tr("thiết bị", "a device").into(),
            [one] => self.device(*one),
            more => count(more.len(), "thiết bị", "device", "devices"),
        }
    }

    fn names(&self, o: &Outcome) -> String {
        let all: Vec<String> = o.seen.devices.iter().map(|d| self.device(*d)).collect();
        let text = words::list(&all);
        // Names stay as they are written; only our own words get a capital letter.
        match o.seen.devices.first() {
            Some(d) if !self.addresses && !self.has_name(*d) => first_large(&text),
            _ => text,
        }
    }

    fn has_name(&self, id: i64) -> bool {
        self.infra.known(id).is_some_and(|k| !k.name.is_empty())
    }

    fn port(&self, o: &Outcome) -> Option<String> {
        let at = *o.seen.ports.first()?;
        let port = self.infra.port_short(at);
        Some(trf!("cổng {} của {}", "port {} of {}", port, self.device(at.0)))
    }

    /// The danger that a check of the security is about here.
    pub fn issue(&self, check: Check) -> Option<Issue> {
        let all = issues_of(check);
        let is_here = |i: &&Issue| self.shield.judged.dangers.iter().any(|d| d.issue == **i);
        all.iter().find(is_here).or(all.first()).copied()
    }

    /// What was measured.
    pub fn measured(&self, o: &Outcome) -> String {
        use Check::*;
        let (have, of) = (o.seen.have, o.seen.of);
        let n = have as usize;
        let none = || tr("Không có", "None").to_string();
        match &o.mark {
            Mark::Unknown(why) => return unknown(*why).into(),
            Mark::LeftOut => {
                let left = self.rating.left_out.iter().find(|l| l.check == o.check);
                return left.map_or_else(none, |l| l.reason.clone());
            }
            Mark::Points(_) => {}
        }
        let missing = |all: &str| match n {
            0 => all.to_string(),
            _ => trf!("Thiếu {} trên {}", "{} of {} are missing", n, of as usize),
        };
        match o.check {
            Links => match (o.seen.ports.first(), o.is_passed()) {
                (Some(_), false) => {
                    let far = o.seen.devices.first().map(|d| self.device(*d)).unwrap_or_default();
                    trf!("{} nối {}", "{} at {}", far, speed_text(have as u32))
                }
                _ => trf!("{} đường, từ 1 Gbps", "{} lines, 1 Gbps or more", of as usize),
            },
            Separate if n == 0 => {
                trf!("{} camera ở VLAN riêng", "{} cameras are apart", of as usize)
            }
            Separate if n == 1 => tr("1 camera ở chung", "1 camera is mixed").into(),
            Separate => trf!("{} camera ở chung", "{} cameras are mixed", n),
            Chain => trf!("Xa nhất {} tầng", "{} at most", n),
            Loops if n > 0 => count(n, "cổng có vòng", "port in a ring", "ports in a ring"),
            Hidden | PortErrors | SlowPorts if n > 0 => count(n, "cổng", "port", "ports"),
            Vlans if o.is_passed() => tr("Khớp", "They fit").into(),
            Vlans if n == 0 => {
                trf!("{} VLAN chưa khai báo", "{} VLANs are not declared", of as usize)
            }
            Vlans => count(n, "cổng lệch nhau", "port differs", "ports differ"),
            Floors => speed_words(have),
            Readable => match n {
                0 => trf!("Đọc được cả {}", "All {} were read", of as usize),
                _ => trf!("{} trên {} chưa đọc được", "{} of {} were not read", n, of as usize),
            },
            Gateway | Uptime => {
                trf!("{} trong 30 ngày", "{} in 30 days", share(have))
            }
            Servers | Gear => match o.seen.devices.first() {
                Some(worst) => format!("{} {}", self.device(*worst), share(have)),
                None => trf!("Thấp nhất {}", "{} at least", share(have)),
            },
            Drops => trf!("Nhiều nhất {} lần", "{} times at most", n),
            LanDelay => format!("{} ms", decimal(have as f32)),
            Watched | Fixed => missing(tr("Đủ", "All")),
            Plan => trf!("{:.0} trên {:.0} Mbps", "{:.0} of {:.0} Mbps", have, of),
            Busy => trf!("Tăng thêm {:.0} ms", "{:.0} ms more", have),
            Loss => share(have),
            OneServer => match of as usize {
                1 => tr("1 máy", "One").into(),
                all => trf!("{} máy cùng cấp", "{} of them", all),
            },
            Room => {
                trf!("{} trên {} địa chỉ đã dùng", "{} of {} are used", n, of as usize)
            }
            Configs | Logins => missing(tr("Đủ", "All")),
            Provider => match o.is_passed() {
                true => tr("Có", "Yes").into(),
                false => tr("Thiếu nhà mạng hoặc số hỗ trợ", "Name or support is missing").into(),
            },
            Contacts => match n {
                0 => tr("Chưa có", "Nobody").into(),
                n => count(n, "người", "person", "people"),
            },
            Names => match n {
                0 => tr("Đủ", "All").into(),
                _ => trf!("{} trên {} chưa có tên", "{} of {} have none", n, of as usize),
            },
            VlanNotes => trf!("{} trên {} VLAN", "{} of {} VLANs", n, of as usize),
            Backup => match have {
                d if d < 0.0 => tr("Chưa sao lưu lần nào", "Never").into(),
                d if d < 1.0 => tr("Hôm nay", "Today").into(),
                d => trf!("{} ngày trước", "{} days ago", d as usize),
            },
            _ if n == 0 => none(),
            _ => self.names(o),
        }
    }

    /// What to do, as a headline.
    pub fn title(&self, o: &Outcome) -> String {
        use Check::*;
        let who = self.who(o);
        let port = || self.port(o).unwrap_or_else(|| who.clone());
        match o.check {
            Exploited | Flaws => {
                trf!("Cập nhật phần mềm cho {}", "Update the software of {}", who)
            }
            Password => trf!("Đặt mật khẩu trên {}", "Set a password on {}", who),
            Telnet => match self.issue(Telnet) {
                Some(Issue::Ftp) => trf!("Tắt FTP trên {}", "Turn off FTP on {}", who),
                _ => trf!("Tắt Telnet trên {}", "Turn off Telnet on {}", who),
            },
            Smb1 => trf!("Tắt SMB phiên bản 1 trên {}", "Turn off SMB 1 on {}", who),
            Certificates => trf!("Gia hạn chứng chỉ của {}", "Renew the certificate of {}", who),
            OldTls => trf!("Tắt TLS cũ trên {}", "Turn off old TLS on {}", who),
            Ssh => trf!("Đổi khoá SSH của {}", "Replace the SSH key of {}", who),
            PlainPages => {
                trf!("Bật HTTPS cho trang quản trị của {}", "Turn on HTTPS at {}", who)
            }
            Remote => trf!(
                "Giới hạn điều khiển từ xa trên {}",
                "Limit the remote control of {}",
                who
            ),
            Databases => trf!("Đóng cơ sở dữ liệu trên {}", "Close the database on {}", who),
            Unsigned => {
                trf!("Bật ký xác nhận SMB trên {}", "Turn on signing for SMB on {}", who)
            }
            Strangers => trf!("Nhận diện {}", "Identify {}", who),
            Banned => trf!("Ngắt {} khỏi mạng", "Take {} off the network", who),
            Links => match o.seen.devices.as_slice() {
                [one] => {
                    trf!("Nối {} bằng đường 1 Gbps", "Connect {} with 1 Gbps", self.device(*one))
                }
                more => trf!(
                    "Nối {} switch bằng đường 1 Gbps",
                    "Connect {} switches with 1 Gbps",
                    more.len()
                ),
            },
            Separate => trf!("Chuyển {} sang VLAN camera", "Move {} to the camera VLAN", who),
            Chain => trf!("Nối {} gần gateway hơn", "Connect {} closer to the gateway", who),
            Hidden => trf!("Thay switch lạ sau {}", "Replace the switch behind {}", port()),
            Loops => trf!("Gỡ vòng lặp ở {}", "Undo the loop at {}", port()),
            PortErrors => trf!("Thay dây ở {}", "Replace the cable at {}", port()),
            SlowPorts => trf!("Đưa {} lên đủ tốc độ", "Bring {} to full speed", port()),
            Vlans => tr("Sửa VLAN lệch giữa hai đầu dây", "Make the VLANs fit").into(),
            Placed => trf!("Đưa {} về đúng VLAN", "Move {} to the right VLAN", who),
            Managed => trf!("Chuyển quản lý {} sang VLAN riêng", "Manage {} in its own VLAN", who),
            Floors => {
                tr("Tìm chỗ chậm giữa hai tầng", "Find what is slow between the floors").into()
            }
            Readable => trf!("Cho phép đọc {}", "Allow {} to be read", who),
            Gateway => {
                tr("Tìm nguyên nhân gateway mất kết nối", "Find out why the gateway fails").into()
            }
            Servers | Gear | Drops => {
                trf!("Tìm nguyên nhân {} mất kết nối", "Find out why {} drops out", who)
            }
            LanDelay => {
                tr("Tìm nguyên nhân mạng trễ", "Find out why the network is slow").into()
            }
            Watched => trf!("Giám sát {}", "Watch {}", who),
            Plan => {
                tr("Hỏi nhà mạng về tốc độ tải xuống", "Ask the provider about the speed").into()
            }
            Busy => tr("Bật QoS trên router", "Turn on QoS at the router").into(),
            Uptime | Loss => {
                tr("Báo nhà mạng đường truyền chập chờn", "Tell the provider about the line").into()
            }
            OneServer => trf!("Tắt cấp địa chỉ trên {}", "Turn off DHCP on {}", who),
            Room => tr("Nới dải cấp địa chỉ", "Make the range larger").into(),
            Conflicts => trf!("Đổi địa chỉ trùng của {}", "Change the address of {}", who),
            Overlap => {
                trf!("Đưa IP cố định của {} ra ngoài dải", "Move {} out of the range", who)
            }
            Fixed => trf!("Đặt IP cố định cho {}", "Give {} a fixed address", who),
            Configs => {
                trf!("Lưu cấu hình của {} vào hồ sơ", "Keep the settings of {}", who)
            }
            Logins => trf!("Ghi tài khoản của {} vào hồ sơ", "Keep the login of {}", who),
            Provider => tr("Ghi thông tin nhà mạng vào hồ sơ", "Write down the provider").into(),
            Contacts => tr("Ghi người liên hệ vào hồ sơ", "Write down who to call").into(),
            Names => trf!("Đặt tên cho {}", "Give {} a name", who),
            VlanNotes => tr("Ghi tên và dải mạng của VLAN", "Describe the VLANs").into(),
            Backup => tr("Sao lưu hồ sơ khách hàng", "Back up the profiles").into(),
        }
    }

    /// Why it is worth the time, in one line.
    pub fn reason(&self, o: &Outcome) -> String {
        use Check::*;
        if let Some(issue) = self.issue(o.check) {
            return issues::sentence(issue).trim_end_matches('.').into();
        }
        let have = o.seen.have;
        let text = match o.check {
            Links | Floors => tr(
                "Mọi thiết bị phía sau chia nhau đường này",
                "Every device behind it shares this line",
            ),
            Separate => tr(
                "Máy bị chiếm quyền sẽ thấy ngay mọi máy tính",
                "Whoever takes over a camera sees all the computers",
            ),
            Chain => tr(
                "Một switch hỏng làm mất mạng mọi thứ phía sau",
                "One broken switch takes everything behind it offline",
            ),
            Hidden => tr(
                "Phần mềm không thấy gì sau nó, và lỗi ở đó rất khó tìm",
                "Nothing behind it can be seen, and faults there are hard to find",
            ),
            Loops => tr("Vòng lặp có thể làm nghẽn cả mạng", "A loop can stop the whole network"),
            PortErrors => tr(
                "Dây hoặc đầu bấm kém làm mạng chậm từng lúc",
                "A bad cable makes the network slow now and then",
            ),
            SlowPorts => tr(
                "Thường do dây chỉ còn 4 lõi tốt",
                "Often only 4 wires of the cable still work",
            ),
            Vlans | Placed => tr(
                "Thiết bị có thể không tới được nơi cần tới",
                "Devices may not reach what they need",
            ),
            Managed => tr(
                "Mọi máy tính đều vào được trang quản trị switch",
                "Every computer can open the admin pages of the switches",
            ),
            Readable => tr(
                "Sơ đồ và các điểm về cổng còn thiếu switch này",
                "The map and the checks of the ports miss it",
            ),
            Gateway | Servers | Gear => {
                return trf!("Có mặt {} trong 30 ngày", "Answered {} of 30 days", share(have))
            }
            Drops => {
                let n = have as u32;
                return trf!("Mất kết nối {} lần trong 30 ngày", "{} outages in 30 days", n)
            }
            LanDelay => tr(
                "Trong mạng dây, gateway thường trả lời dưới 1 ms",
                "In a cabled network the gateway answers within 1 ms",
            ),
            Watched => tr(
                "Thiết bị hỏng mà không ai biết",
                "It may fail and nobody notices",
            ),
            Plan => {
                let part = share(have / o.seen.of.max(1.0));
                return trf!("Mới đạt {} gói cước", "Only {} of the plan", part);
            }
            Busy => tr("Gọi điện và họp trực tuyến dễ bị giật", "Calls and meetings are disturbed"),
            Uptime => return trf!("Có mặt {} trong 30 ngày", "Answered {} of 30 days", share(have)),
            Loss => return trf!("Mất {} gói tin", "{} of the packets are lost", share(have)),
            OneServer => tr(
                "Một số máy nhận sai gateway và mất mạng",
                "Some devices get a wrong gateway and lose the network",
            ),
            Room => {
                tr("Hết chỗ thì máy mới không vào được mạng", "New devices will get no address")
            }
            Conflicts => {
                tr("Hai máy giành nhau, cả hai chập chờn", "Both devices fail now and then")
            }
            Overlap => {
                tr("Router có thể cấp trùng địa chỉ này", "The router may hand it out again")
            }
            Fixed => {
                tr("Đổi địa chỉ thì máy khác không tìm thấy", "Others lose it when it changes")
            }
            Configs => {
                tr("Hỏng thiết bị là phải cấu hình lại từ đầu", "Else you start from nothing")
            }
            Logins => tr("Khi có sự cố sẽ không vào được thiết bị", "Else nobody can log in"),
            Provider => tr("Mất internet thì cần gọi đúng số ngay", "You need it when it fails"),
            Contacts => tr("Cần biết gọi ai khi có sự cố", "You need to know who to call"),
            Names => tr("Thiết bị không tên thì khó biết là lạ hay quen", "Else all look alike"),
            VlanNotes => {
                tr("Người sau sẽ biết VLAN nào để làm gì", "The next person will know why")
            }
            Backup => tr("Hỏng máy này là mất hết hồ sơ", "This computer has the only copy"),
            Strangers => tr("Có thể ai đó tự cắm thêm vào mạng", "Somebody may have added it"),
            Banned => tr("Bạn đã đánh dấu là không được phép", "You marked it as not allowed"),
            _ => "",
        };
        text.into()
    }

    /// The same with more words.
    pub fn why(&self, o: &Outcome) -> String {
        use Check::*;
        if let Some(issue) = self.issue(o.check) {
            return issues::why(issue).into();
        }
        let more = match o.check {
            Links => tr(
                "Đường 100 Mbps chỉ chuyển được khoảng 12 MB mỗi giây cho tất cả cộng lại. Sao \
                 chép tệp lớn hoặc xem camera cùng lúc là đầy.",
                "A line with 100 Mbps moves about 12 MB a second for everybody together. One large \
                 file or some cameras fill it.",
            ),
            Separate => tr(
                "Camera ít được cập nhật và hay có lỗ hổng. Khi ở chung mạng, người chiếm được \
                 camera sẽ dò tiếp được máy tính, máy chủ và máy in.",
                "Cameras are seldom updated and often have weaknesses. In the same network, \
                 whoever takes one over can go on to computers, servers and printers.",
            ),
            Chain => tr(
                "Mỗi switch trên đường đi thêm một chỗ có thể hỏng và một đường dây dùng chung.",
                "Every switch on the way is one more thing to break and one more shared line.",
            ),
            Hidden => tr(
                "Switch báo có nhiều thiết bị sau một cổng, nhưng không có thiết bị mạng nào được \
                 biết ở đó. Thường là một switch nhỏ ai đó cắm thêm.",
                "A switch sees many devices behind one port, but no network device is known there. \
                 It is often a small switch that somebody added.",
            ),
            Loops => tr(
                "Hai đường dây cùng nối tới một nơi. Nếu switch không bật chống vòng lặp thì gói \
                 tin chạy mãi và cả mạng đứng.",
                "Two cables lead to the same place. Unless the switches prevent loops, packets run \
                 for ever and the whole network stops.",
            ),
            Vlans | Placed => tr(
                "Hai đầu của một đường dây phải mang cùng VLAN, và mỗi thiết bị phải ở VLAN đúng \
                 với loại và địa chỉ của nó.",
                "Both ends of a line need the same VLANs, and every device belongs into the VLAN \
                 of its kind and its address.",
            ),
            Managed => tr(
                "Ai vào được trang quản trị của switch thì đổi được mọi VLAN. Chỉ máy của người \
                 quản trị mới nên tới được đó.",
                "Whoever gets into a switch can change every VLAN. Only the computer of the \
                 administrator should reach it.",
            ),
            Gateway => tr(
                "Khi gateway không trả lời thì cả mạng mất internet.",
                "Without the gateway nobody has the internet.",
            ),
            Servers | Gear | Drops => tr(
                "Lúc thiết bị mất kết nối, mọi máy phụ thuộc vào nó cũng dừng theo. Nguyên nhân \
                 hay gặp là nguồn điện, dây mạng, quá nóng hoặc tự khởi động lại.",
                "While it is gone, everything that needs it stops as well. The usual reasons are \
                 power, a cable, heat, or restarts.",
            ),
            OneServer => tr(
                "Thiết bị lấy địa chỉ từ máy nào trả lời trước. Máy lấy phải địa chỉ của máy lạ sẽ \
                 không ra được internet, và lỗi cứ đến rồi đi.",
                "A device takes the address of whoever answers first. With one of the stranger it \
                 has no internet, and the fault comes and goes.",
            ),
            Room => tr(
                "Khi dải đã hết, máy mới bật lên không có địa chỉ nên không vào được mạng.",
                "When the range is used up, the next device gets no address and no network.",
            ),
            _ => "",
        };
        match more {
            "" => format!("{}.", self.reason(o)),
            more => more.into(),
        }
    }

    /// What to do, one step after the other. The last one is about the app.
    pub fn steps(&self, o: &Outcome) -> Vec<Step> {
        use Check::*;
        let step = |title: &str, text: &str| (title.to_string(), text.to_string());
        let mut out: Vec<Step> = match o.check {
            check if self.issue(check).is_some() => {
                let issue = self.issue(check).unwrap_or(Issue::Flaw);
                let mut steps = issues::steps(issue, o.seen.devices.len());
                steps.pop();
                steps
            }
            Strangers => vec![
                step(
                    tr("Xem từng thiết bị ở màn Thiết bị", "Look at each on the Devices screen"),
                    tr("Loại, hãng và nơi cắm giúp đoán ra nó.", "Its type, maker and port help."),
                ),
                step(
                    tr("Đánh dấu Cho phép hoặc Không cho phép", "Approve it, or do not allow it"),
                    tr("Ghi thêm tên để lần sau nhận ra ngay.", "Give it a name as well."),
                ),
            ],
            Banned => vec![
                step(
                    tr("Tìm nơi thiết bị cắm vào", "Find where it is plugged in"),
                    tr("Màn Công cụ, mục Tìm nơi cắm.", "Tools, Find the port."),
                ),
                step(
                    tr("Rút dây, hoặc tắt cổng trên switch", "Unplug it, or turn the port off"),
                    tr(
                        "Qua Wi-Fi thì đổi mật khẩu Wi-Fi.",
                        "When it uses Wi-Fi, change the password of the Wi-Fi.",
                    ),
                ),
            ],
            Links | SlowPorts | PortErrors | Floors => vec![
                step(
                    tr("Xem đèn và tốc độ ở hai đầu", "Look at both ends"),
                    tr(
                        "Cả hai cổng phải là cổng 1 Gbps và để tự chọn tốc độ.",
                        "Both ports must be able to do 1 Gbps and choose the speed themselves.",
                    ),
                ),
                step(
                    tr("Thay dây mạng", "Replace the cable"),
                    tr(
                        "Dùng Cat5e trở lên, đủ 8 lõi. Dây đứt lõi chỉ chạy được 100 Mbps.",
                        "Cat5e or better with all 8 wires. A broken wire leaves 100 Mbps.",
                    ),
                ),
                step(
                    tr("Vẫn vậy thì đổi sang cổng khác", "Else use another port"),
                    tr(
                        "Nếu cổng khác chạy tốt thì cổng cũ đã hỏng.",
                        "When that one works, the old port is broken.",
                    ),
                ),
            ],
            Separate | Placed => vec![
                step(
                    tr("Tạo VLAN cho nhóm thiết bị này", "Make a VLAN for these devices"),
                    tr(
                        "Trên gateway và mọi switch ở giữa, có dải địa chỉ riêng.",
                        "At the gateway and all the switches between, with its own addresses.",
                    ),
                ),
                step(
                    tr("Đổi VLAN của cổng đang cắm", "Change the VLAN of its port"),
                    tr(
                        "Đặt cổng ở chế độ access với số VLAN mới.",
                        "Make it an access port with the new number.",
                    ),
                ),
                step(
                    tr("Khởi động lại thiết bị", "Restart the device"),
                    tr(
                        "Để nó nhận địa chỉ mới. Địa chỉ cố định thì phải đổi bằng tay.",
                        "So that it gets a new address. Change a fixed one by hand.",
                    ),
                ),
            ],
            Chain => vec![
                step(
                    tr("Kéo một đường dây về switch chính", "Run a cable to the main switch"),
                    tr(
                        "Nối switch xa nhất thẳng vào switch gần gateway.",
                        "Connect the farthest one directly to the switch at the gateway.",
                    ),
                ),
                step(
                    tr("Rút đường cũ trước khi cắm đường mới", "Unplug the old line first"),
                    tr("Cắm cả hai cùng lúc sẽ tạo vòng lặp.", "Both together make a loop."),
                ),
            ],
            Hidden => vec![
                step(
                    tr("Đi theo dây từ cổng này", "Follow the cable of this port"),
                    tr(
                        "Thường là switch nhỏ đặt dưới bàn hoặc trên trần.",
                        "Often a small switch below a desk or above the ceiling.",
                    ),
                ),
                step(
                    tr("Kéo thêm dây hoặc thay switch có quản lý", "More cables or a managed one"),
                    tr(
                        "Switch có quản lý cho biết ai cắm ở đâu và chống được vòng lặp.",
                        "It tells who is plugged in where, and prevents loops.",
                    ),
                ),
            ],
            Loops => vec![
                step(
                    tr("Xem hai đường dây ở màn Hạ tầng", "Look at both lines on the map"),
                    tr(
                        "Nếu là đường dự phòng thì để nguyên, chỉ cần bật chống vòng lặp.",
                        "A spare line may stay when loops are prevented.",
                    ),
                ),
                step(
                    tr("Bật RSTP trên cả hai switch", "Turn on RSTP at both switches"),
                    tr("Hoặc rút bớt một đường.", "Or unplug one of them."),
                ),
            ],
            Vlans => vec![
                step(
                    tr("So VLAN của hai cổng", "Compare the VLANs of both ports"),
                    tr("Màn Hạ tầng, chọn đường nối.", "Network screen, choose the line."),
                ),
                step(
                    tr("Khai báo cùng một danh sách ở hai đầu", "Give both ends the same list"),
                    tr(
                        "Sửa ở đầu xa trước, để không tự làm mất kết nối.",
                        "Begin at the far end, or you may cut yourself off.",
                    ),
                ),
            ],
            Managed => vec![
                step(
                    tr("Chọn một VLAN chỉ để quản lý", "Choose a VLAN for management"),
                    tr(
                        "Chỉ máy của người quản trị được vào.",
                        "Only the computer of the administrator gets in.",
                    ),
                ),
                step(
                    tr("Đổi địa chỉ quản lý của switch", "Move the address of the switches"),
                    tr("Sao lưu cấu hình trước, làm từng cái một.", "Save first, one at a time."),
                ),
            ],
            Readable => vec![
                step(
                    tr("Bật SNMP chỉ đọc trên thiết bị", "Turn on read-only SNMP"),
                    tr(
                        "Nên dùng SNMPv3, hoặc đổi community mặc định.",
                        "SNMPv3 is best, else change the community from the default.",
                    ),
                ),
                step(
                    tr("Khai báo ở màn Hạ tầng", "Enter it on the Network screen"),
                    tr("Bấm Thử kết nối để xem đọc được chưa.", "Test it there."),
                ),
            ],
            Gateway | Servers | Gear | Drops | LanDelay => vec![
                step(
                    tr("Xem các lần mất ở màn Giám sát", "Look at the outages"),
                    tr(
                        "Cùng một giờ mỗi ngày thường là do sao lưu, hẹn giờ hoặc nguồn điện.",
                        "The same hour every day often means backups, timers or power.",
                    ),
                ),
                step(
                    tr("Kiểm tra nguồn, dây mạng và nhiệt độ", "Check power, cable and heat"),
                    tr(
                        "Thử đổi sang cổng switch khác và một sợi dây khác.",
                        "Try another port and another cable.",
                    ),
                ),
                step(
                    tr("Đọc nhật ký của thiết bị", "Read the log of the device"),
                    tr(
                        "Tìm lần khởi động lại, lỗi ổ đĩa hoặc quá tải.",
                        "Look for restarts, bad disks or too much load.",
                    ),
                ),
            ],
            Watched => vec![step(
                tr("Bật giám sát cho các thiết bị này", "Watch these devices"),
                tr("Màn Giám sát, nút Chọn thiết bị.", "On the Monitoring screen."),
            )],
            Plan | Loss | Uptime => vec![
                step(
                    tr("Đo lại qua dây, lúc ít người dùng", "Measure again over a cable"),
                    tr(
                        "Công cụ, Tốc độ. Đo hai lần vào hai giờ khác nhau.",
                        "Tools, Speed. Twice, at different hours.",
                    ),
                ),
                step(
                    tr("Theo dõi đường đi trong một giờ", "Watch the way for an hour"),
                    tr(
                        "Công cụ, Theo dõi đường đi. Bảng đó cho biết lỗi nằm ở đâu.",
                        "Tools, Watch the way. It tells where the fault is.",
                    ),
                ),
                step(
                    tr("Gửi kết quả cho nhà mạng", "Send the results to the provider"),
                    tr("Kèm mã khách hàng trong hồ sơ.", "With the customer number."),
                ),
            ],
            Busy => vec![
                step(
                    tr("Bật QoS hoặc Smart Queue trên router", "Turn on QoS or smart queues"),
                    tr(
                        "Đặt mức khoảng 90% tốc độ đo được.",
                        "Set it to about 90% of the measured speed.",
                    ),
                ),
                step(
                    tr("Đo lại khi có người đang tải", "Measure while somebody downloads"),
                    tr("Độ trễ nên tăng dưới 60 ms.", "It should grow by less than 60 ms."),
                ),
            ],
            OneServer => vec![
                step(
                    tr("Tìm thiết bị", "Find the device"),
                    tr(
                        "Thường là router Wi-Fi ai đó mang tới cắm thêm.",
                        "It is often a Wi-Fi router that somebody brought.",
                    ),
                ),
                step(
                    tr("Tắt DHCP hoặc chuyển sang Access Point", "Turn off DHCP"),
                    tr(
                        "TP-Link: Advanced, Operation Mode, Access Point. Dây mạng cắm vào cổng \
                         LAN.",
                        "Or make it an access point. The cable goes into a LAN port.",
                    ),
                ),
            ],
            Room => vec![
                step(
                    tr("Mở phần DHCP của router", "Open the DHCP settings of the router"),
                    tr(
                        "Nới dải, nhưng chừa lại các địa chỉ cố định.",
                        "Make the range larger, but keep the fixed addresses out.",
                    ),
                ),
                step(
                    tr("Giảm thời hạn nếu có nhiều khách", "Shorten the lease with many guests"),
                    tr(
                        "8 giờ là hợp lý cho Wi-Fi khách.",
                        "8 hours are fine for the Wi-Fi of guests.",
                    ),
                ),
            ],
            Conflicts | Overlap | Fixed => vec![
                step(
                    tr("Chọn địa chỉ ngoài dải đang cấp", "Choose one outside the range"),
                    tr("Màn Thiết bị cho biết địa chỉ còn trống.", "See the Devices screen."),
                ),
                step(
                    tr("Đặt trên thiết bị hoặc giữ chỗ ở router", "Set it, or reserve it"),
                    tr(
                        "Giữ chỗ theo MAC ở router dễ quản lý hơn.",
                        "Reserving it by MAC at the router is easier to keep track of.",
                    ),
                ),
                step(
                    tr("Ghi IP cố định ở màn Thiết bị", "Write it down in the app"),
                    tr("Để phần mềm báo khi bị đổi.", "So that it tells you about changes."),
                ),
            ],
            Configs => vec![
                step(
                    tr("Tải tệp cấu hình từ trang quản trị", "Download the settings"),
                    tr("Thường ở mục Maintenance hoặc System.", "Often in Maintenance."),
                ),
                step(
                    tr("Đính kèm vào thiết bị trong hồ sơ", "Attach them in the profile"),
                    tr("Tệp được mã hoá cùng hồ sơ.", "They are encrypted with the profile."),
                ),
            ],
            Logins | Provider | Contacts => vec![step(
                tr("Mở hồ sơ của địa điểm này", "Open the profile of this site"),
                tr("Điền phần còn thiếu rồi lưu.", "Fill in what is missing and save."),
            )],
            Names => vec![step(
                tr("Đặt tên ở màn Thiết bị", "Give names on the Devices screen"),
                tr(
                    "Tên theo nơi đặt và công dụng, ví dụ IN-KETOAN.",
                    "By place and purpose, such as PRINTER-OFFICE.",
                ),
            )],
            VlanNotes => vec![step(
                tr("Mở màn Hạ tầng, mục VLAN", "Open Network, VLANs"),
                tr("Ghi tên và dải mạng cho từng số.", "Name each and give its network."),
            )],
            Backup => vec![step(
                tr("Mở màn Hồ sơ, bấm Sao lưu", "Open Profiles, press Back up"),
                tr("Cất tệp ở một máy hoặc ổ khác.", "Keep the file on another disk."),
            )],
            _ => vec![],
        };
        out.push(step(
            tr("Bấm Đánh giá lại", "Assess again"),
            tr(
                "Phần mềm đo lại phần này rồi tính lại điểm.",
                "The app measures this again and counts the points.",
            ),
        ));
        out
    }

    /// What the app has seen, as names and values.
    pub fn facts(&self, o: &Outcome) -> Vec<(&'static str, String)> {
        use Check::*;
        let mut out = vec![
            (tr("Đo được", "Measured"), self.measured(o)),
            (tr("Nên đạt", "Should be"), goal(o.check).to_string()),
        ];
        let is_names = matches!(o.check, Servers | Gear);
        if !o.seen.devices.is_empty() && out[0].1 != self.names(o) && !is_names {
            out.push((tr("Thiết bị", "Devices"), self.names(o)));
        }
        if let Some(port) = self.port(o) {
            let more = o.seen.ports.len() - 1;
            let text = match more {
                0 => first_large(&port),
                n => trf!("{} và {} cổng khác", "{} and {} more", first_large(&port), n),
            };
            out.push((tr("Cổng", "Port"), text));
        }
        if o.check == OneServer {
            let servers = self.rating.answered(&self.infra.site);
            let strange = servers.iter().find(|(_, stand)| *stand == Stand::Stranger);
            if let Some(gateway) = strange.and_then(|(s, _)| s.offer.gateway) {
                if self.addresses {
                    out.push((tr("Gateway lạ", "Its gateway"), gateway.to_string()));
                }
            }
        }
        out
    }

    /// The line below the name of a group.
    pub fn group_text(&self, outcomes: &[Outcome], group: Group) -> String {
        let of_group: Vec<&Outcome> =
            outcomes.iter().filter(|o| o.check.group() == group).collect();
        if group_points(outcomes, group).is_none() {
            let why = of_group.iter().find_map(|o| match o.mark {
                Mark::Unknown(why) => Some(unknown(why)),
                _ => None,
            });
            return why.unwrap_or(tr("Không áp dụng ở đây", "Left out")).into();
        }
        // What costs the most is said.
        let lost = |o: &&&Outcome| o.check.points() - o.points().unwrap_or(o.check.points());
        let mut bad: Vec<_> = of_group.iter().filter(|o| o.is_failed()).collect();
        bad.sort_by_key(|o| (std::cmp::Reverse(lost(o)), o.check));
        if bad.is_empty() {
            return tr("Mọi điểm đã đo đều đạt", "Everything that was measured is fine").into();
        }
        let titles: Vec<String> = bad.iter().take(2).map(|o| self.short(o)).collect();
        titles.join(", ")
    }

    /// Something wrong in some words.
    fn short(&self, o: &Outcome) -> String {
        use Check::*;
        let n = o.seen.have as usize;
        let who = self.who(o);
        let is_one = o.seen.devices.len() < 2;
        match o.check {
            Exploited if is_one => {
                trf!("{} có lỗ hổng đang bị khai thác", "{} has a flaw used in attacks", who)
            }
            Exploited => {
                trf!("{} có lỗ hổng đang bị khai thác", "{} have flaws used in attacks", who)
            }
            Password if is_one => trf!("{} không đòi mật khẩu", "{} asks for no password", who),
            Password => trf!("{} không đòi mật khẩu", "{} ask for no password", who),
            Telnet if is_one => trf!("{} dùng Telnet hoặc FTP", "{} uses Telnet or FTP", who),
            Telnet => trf!("{} dùng Telnet hoặc FTP", "{} use Telnet or FTP", who),
            Strangers => count(n, "thiết bị lạ", "unknown device", "unknown devices"),
            Links if is_one => trf!("{} nối chậm", "{} is connected slowly", who),
            Links => trf!("{} nối chậm", "{} are connected slowly", who),
            Separate => tr("camera chung mạng với máy tính", "cameras are in the office").into(),
            Hidden => tr("có switch lạ", "an unknown switch").into(),
            Gateway => trf!("gateway {}", "the gateway {}", share(o.seen.have)),
            Servers | Gear if is_one => trf!("{} hay mất kết nối", "{} drops out", who),
            Servers | Gear => trf!("{} hay mất kết nối", "{} drop out", who),
            Plan => trf!(
                "{} gói cước",
                "{} of the plan",
                share(o.seen.have / o.seen.of.max(1.0))
            ),
            OneServer => tr("có máy lạ cấp địa chỉ", "a stranger hands out addresses").into(),
            Room => tr("dải cấp sắp hết", "the range is nearly full").into(),
            check => trf!("{}: chưa đạt", "{}: not yet", name(check)),
        }
    }

    /// What is fine and worth a word, the most important first.
    pub fn praise(&self, outcomes: &[Outcome], most: usize) -> Vec<String> {
        let mut good: Vec<&Outcome> = outcomes.iter().filter(|o| o.is_passed()).collect();
        good.sort_by_key(|o| (std::cmp::Reverse(o.check.points()), o.check));
        good.into_iter().take(most).map(|o| name(o.check).to_string()).collect()
    }

    /// Why the points of a group are not those of an assessment before.
    pub fn change_text(&self, group: Group, now: &Assessment, before: &Assessment) -> String {
        let of = |a: &Assessment, check: Check| a.outcome(check).and_then(Outcome::points);
        let mut moved: Vec<(i64, Check)> = group
            .checks()
            .filter_map(|c| {
                let step = i64::from(of(now, c)?) - i64::from(of(before, c)?);
                (step != 0).then_some((step, c))
            })
            .collect();
        moved.sort_by_key(|(step, c)| (-step.abs(), *c));
        let up = now.group(group) >= before.group(group);
        let mine = moved.iter().find(|(step, _)| (*step > 0) == up);
        match mine {
            Some((step, check)) if *step > 0 => trf!("Đã đạt: {}", "Now fine: {}", name(*check)),
            Some((_, check)) => match now.outcome(*check) {
                Some(o) if o.is_failed() => first_large(&self.short(o)),
                _ => trf!("Không còn đạt: {}", "Not any more: {}", name(*check)),
            },
            None => tr("Số điểm đo được đã khác", "Other checks were measured").into(),
        }
    }
}

/// `1 Gbps`, `941 Mbps`
fn speed_words(mbps: f64) -> String {
    format!("{mbps:.0} Mbps")
}

pub fn first_large(text: &str) -> String {
    let mut all = text.chars();
    all.next().map_or(String::new(), |c| c.to_uppercase().chain(all).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_english;
    use bsip_core::assess::Seen;

    fn is_vietnamese(text: &str) -> bool {
        text.chars().any(|c| c.is_alphabetic() && !c.is_ascii())
    }

    #[test]
    fn every_check_is_explained_in_both_languages() {
        let (infra, shield, rating) = Default::default();
        let teller = Teller { infra: &infra, shield: &shield, rating: &rating, addresses: true };
        for check in Check::ALL {
            // Nothing, one and many things are wrong.
            for (have, devices) in [(0.0, vec![]), (0.5, vec![1]), (3.0, vec![1, 2, 3])] {
                let seen = Seen { have, of: 4.0, devices, ports: vec![] };
                let o = Outcome { check, mark: Mark::Points(0), seen, kept: None };
                let all = || {
                    let mut out = vec![name(check).to_string(), goal(check).into()];
                    out.extend([teller.title(&o), teller.reason(&o), teller.why(&o)]);
                    out.extend([teller.measured(&o), effort_text(&o)]);
                    let steps = teller.steps(&o);
                    assert!((2..=6).contains(&steps.len()), "{check:?} {steps:?}");
                    out.extend(steps.into_iter().map(|(title, _)| title));
                    out.extend(teller.facts(&o).into_iter().map(|(_, value)| value));
                    out
                };
                set_english(false);
                let own = all();
                assert!(own.iter().all(|x| !x.trim().is_empty()), "{check:?} {own:?}");
                assert!(!own.iter().any(|x| x.contains("  ") || x.contains("{}")), "{own:?}");
                set_english(true);
                let english = all();
                set_english(false);
                assert!(english.iter().all(|x| !is_vietnamese(x)), "{check:?} {english:?}");
                assert!(english.iter().all(|x| !x.trim().is_empty()), "{check:?} {english:?}");
                assert_eq!(own.len(), english.len());
                assert_ne!(own[2], english[2], "{check:?}");
            }
        }
    }

    #[test]
    fn a_failed_check_never_reads_like_a_good_one() {
        let (infra, shield, rating) = Default::default();
        let teller = Teller { infra: &infra, shield: &shield, rating: &rating, addresses: true };
        for check in Check::ALL {
            let o = Outcome { check, mark: Mark::Points(0), seen: Seen::default(), kept: None };
            assert_ne!(teller.group_text(&[o], check.group()), name(check), "{check:?}");
        }
    }
}
