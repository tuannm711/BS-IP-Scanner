//! What dangers are called, why they matter and how to repair them, for the screens, the notices
//! and the report.

use crate::i18n::{count, date, how_long, tr};
use crate::icons::{self, Icon};
use crate::theme::Tone;
use crate::trf;
use bsip_core::identify;
use bsip_core::security::judge::{Issue, Level};
use bsip_core::security::known::{Effect, Fit, Flaw};
use bsip_core::security::{Kind, Service};

const DAY: i64 = 86_400;

pub fn icon(issue: Issue) -> Icon {
    match issue {
        Issue::Exploited | Issue::Flaw => icons::BUG,
        Issue::NoPassword | Issue::OldTls | Issue::WeakKey => icons::UNLOCK,
        Issue::Telnet | Issue::Rdp | Issue::NoNla | Issue::Vnc | Issue::Ssh1 => icons::TERMINAL,
        Issue::Smb1 | Issue::Ftp => icons::NAS,
        Issue::Certificate => icons::CERTIFICATE,
        Issue::PlainPage => icons::GLOBE,
        Issue::Unsigned => icons::SHIELD,
        Issue::Database => icons::DATA,
    }
}

pub fn level_name(level: Level) -> &'static str {
    match level {
        Level::High => tr("Nghiêm trọng", "Critical"),
        Level::Warning => tr("Cảnh báo", "Warning"),
        Level::Advice => tr("Gợi ý", "Advice"),
    }
}

pub fn tone(level: Level) -> Tone {
    match level {
        Level::High => Tone::Bad,
        Level::Warning => Tone::Warning,
        Level::Advice => Tone::Neutral,
    }
}

/// Of a service. The page of a device that is managed over it has a name of its own.
pub fn service_name(kind: Kind, is_managed: bool) -> &'static str {
    match kind {
        Kind::Ssh => "SSH",
        Kind::Telnet => "Telnet",
        Kind::Rdp => "Remote Desktop",
        Kind::Vnc => "VNC",
        Kind::Ftp => "FTP",
        Kind::Smb => tr("Chia sẻ tệp SMB", "SMB file sharing"),
        Kind::Web if is_managed => tr("Trang quản lý", "Management page"),
        Kind::Web => tr("Trang web", "Web page"),
        Kind::Mail => tr("Thư điện tử", "E-mail"),
        Kind::Camera => tr("Hình camera RTSP", "Camera stream RTSP"),
        Kind::Database => tr("Cơ sở dữ liệu", "Database"),
        Kind::Other => tr("Dịch vụ khác", "Other service"),
    }
}

/// `OpenSSH 8.9p1, Ubuntu`, or None when it does not say.
pub fn program(service: &Service) -> Option<String> {
    let mut parts: Vec<String> = service.products.iter().take(2).map(|p| p.text()).collect();
    if service.kind == Kind::Smb && parts.is_empty() && !service.text.is_empty() {
        parts.push(service.text.replace(" - ", tr(" đến ", " to ")));
    }
    if !service.system.is_empty() {
        parts.push(service.system.clone());
    }
    if parts.is_empty() {
        let title = service.text.lines().find_map(|l| l.strip_prefix("Title: "));
        let greeting = service.text.lines().next().filter(|l| !l.starts_with("HTTP "));
        let greeting = greeting.filter(|_| service.kind != Kind::Web);
        parts.extend(title.or(greeting).map(str::to_string));
    }
    (!parts.is_empty()).then(|| parts.join(", "))
}

pub fn title(issue: Issue) -> &'static str {
    match issue {
        Issue::Exploited => {
            tr("Lỗ hổng đang bị lợi dụng", "A weakness that is used in attacks")
        }
        Issue::NoPassword => tr("Dịch vụ không đòi mật khẩu", "A service without a password"),
        Issue::Telnet => tr("Telnet đang mở", "Telnet is open"),
        Issue::Ftp => tr("FTP đang mở", "FTP is open"),
        Issue::Smb1 => tr("SMB phiên bản 1 đang bật", "SMB version 1 is on"),
        Issue::Flaw => tr("Phần mềm có lỗ hổng đã biết", "Software with known weaknesses"),
        Issue::Certificate => tr(
            "Chứng chỉ hết hạn hoặc sắp hết hạn",
            "Certificates that ended or end soon",
        ),
        Issue::OldTls => tr("Vẫn nhận TLS cũ", "Old TLS is still accepted"),
        Issue::WeakKey => tr("Khoá mã hoá quá ngắn", "The encryption key is too short"),
        Issue::PlainPage => {
            tr("Trang quản lý không mã hoá", "The management page is not encrypted")
        }
        Issue::Ssh1 => tr("Vẫn nhận SSH phiên bản 1", "SSH version 1 is still accepted"),
        Issue::NoNla => tr(
            "Remote Desktop không xác thực trước",
            "Remote Desktop does not check people first",
        ),
        Issue::Rdp => {
            tr("Remote Desktop mở cho cả mạng", "Remote Desktop is open to the network")
        }
        Issue::Vnc => tr("VNC mở cho cả mạng", "VNC is open to the network"),
        Issue::Unsigned => tr("SMB không bắt buộc chữ ký", "SMB does not require signatures"),
        Issue::Database => {
            tr("Cơ sở dữ liệu mở cho cả mạng", "A database is open to the network")
        }
    }
}

/// The title when it is known who has it: the same service, or the same type of device.
pub fn title_for(issue: Issue, service: Option<Kind>, device: Option<identify::Kind>) -> String {
    match (issue, service, device) {
        (Issue::NoPassword, Some(kind), _) if kind != Kind::Other => {
            let name = service_name(kind, false);
            trf!("{} không đòi mật khẩu", "{} without a password", name)
        }
        (Issue::Exploited, _, Some(kind)) => {
            let name = crate::screens::about::kind_name(kind);
            trf!("{} có lỗ hổng đang bị lợi dụng", "{}: a weakness that is used in attacks", name)
        }
        _ => title(issue).into(),
    }
}

/// One sentence behind the names of the devices in the list.
pub fn sentence(issue: Issue) -> &'static str {
    match issue {
        Issue::Exploited => tr(
            "Bản đang chạy nằm trong khoảng có lỗi, và đã có tấn công thật.",
            "The version is one of those with the error, and there are real attacks.",
        ),
        Issue::NoPassword => tr(
            "Ai trong mạng cũng vào được.",
            "Everybody in the network can get in.",
        ),
        Issue::Telnet => tr(
            "Mật khẩu đi trên mạng mà không được mã hoá.",
            "Passwords travel through the network without encryption.",
        ),
        Issue::Ftp => tr(
            "Tệp và mật khẩu đi trên mạng mà không được mã hoá.",
            "Files and passwords travel without encryption.",
        ),
        Issue::Smb1 => tr(
            "Giao thức cũ mà mã độc tống tiền hay dùng để lan.",
            "An old protocol that ransomware likes to spread with.",
        ),
        Issue::Flaw => {
            tr("Chưa thấy bị lợi dụng rộng rãi.", "No widespread attacks are known.")
        }
        Issue::Certificate => tr(
            "Trình duyệt và phần mềm khác sẽ báo lỗi.",
            "Browsers and other programs will complain.",
        ),
        Issue::OldTls => tr("Cách mã hoá cũ, đọc trộm được.", "An old encryption with errors."),
        Issue::WeakKey => {
            tr("Khoá ngắn có thể bị tính ra.", "Short keys can be worked out.")
        }
        Issue::PlainPage => tr("Chỉ có HTTP.", "It only has HTTP."),
        Issue::Ssh1 => tr("Phiên bản cũ có lỗi thiết kế.", "The old version is broken by design."),
        Issue::NoNla => tr(
            "Người lạ cũng tới được màn hình đăng nhập.",
            "Strangers get as far as the login screen.",
        ),
        Issue::Rdp => tr(
            "Nên chỉ cho máy của người quản trị kết nối tới.",
            "Only the computers of the administrators should reach it.",
        ),
        Issue::Vnc => tr(
            "Có đòi mật khẩu, nhưng ai trong mạng cũng thử được.",
            "It asks for a password, but everybody in the network can try.",
        ),
        Issue::Unsigned => tr(
            "Kẻ đứng giữa có thể sửa dữ liệu trên đường đi.",
            "Somebody in between can change the data on its way.",
        ),
        Issue::Database => tr(
            "Nên chỉ cho máy chủ ứng dụng kết nối tới.",
            "Only the servers that need it should reach it.",
        ),
    }
}

pub fn why(issue: Issue) -> &'static str {
    match issue {
        Issue::Exploited => tr(
            "Cơ quan an ninh mạng CISA của Mỹ ghi nhận kẻ xấu đang dùng lỗ hổng này để tấn công \
             thật. Phiên bản mà thiết bị tự nói ra nằm trong khoảng có lỗi, nên ai tới được thiết \
             bị cũng có thể dùng nó.",
            "The US agency CISA knows of real attacks with this weakness. The version that the \
             device tells is one of those with the error, so everybody who reaches the device can \
             use it.",
        ),
        Issue::NoPassword => tr(
            "Dịch vụ này cho vào ngay, không hỏi mật khẩu. Ai cắm được vào mạng đều xem, sửa hoặc \
             điều khiển được thiết bị, kể cả khách hoặc máy đã nhiễm mã độc.",
            "This service lets people in without asking for a password. Whoever is in the network \
             can see, change or control the device, also guests and infected computers.",
        ),
        Issue::Telnet => tr(
            "Telnet gửi mọi thứ dưới dạng chữ thường, kể cả tên và mật khẩu quản trị. Máy nào nghe \
             được đường truyền đều đọc được, rồi dùng lại để vào thiết bị.",
            "Telnet sends everything as plain text, also the name and password of the \
             administrator. Whoever can listen to the line can read them and use them again.",
        ),
        Issue::Ftp => tr(
            "FTP gửi tên, mật khẩu và nội dung tệp dưới dạng chữ thường. Máy nào nghe được đường \
             truyền đều đọc được.",
            "FTP sends names, passwords and files as plain text. Whoever can listen to the line \
             can read them.",
        ),
        Issue::Smb1 => tr(
            "SMB 1 đã hơn 30 năm tuổi và có những lỗi không sửa được. WannaCry và nhiều mã độc \
             tống tiền khác lan từ máy này sang máy kia bằng giao thức này.",
            "SMB 1 is more than 30 years old and has errors that cannot be repaired. WannaCry and \
             other ransomware spread from computer to computer with it.",
        ),
        Issue::Flaw => tr(
            "Phiên bản đang chạy có lỗi đã được công bố, nên cách lợi dụng có thể tìm thấy trên \
             mạng. Mức nguy hiểm thật còn tuỳ ai tới được dịch vụ này.",
            "The version in use has published errors, so the way to use them may be found on the \
             internet. How dangerous it is depends on who can reach the service.",
        ),
        Issue::Certificate => tr(
            "Khi chứng chỉ hết hạn, trình duyệt cảnh báo và phần mềm sao lưu, đồng bộ hoặc điện \
             thoại có thể ngừng kết nối. Người dùng quen bấm bỏ qua cảnh báo sẽ không nhận ra \
             trang giả.",
            "When a certificate has ended, browsers warn, and programs for backups or phones may \
             stop connecting. People who get used to such warnings do not notice a fake page.",
        ),
        Issue::OldTls => tr(
            "TLS 1.0 và 1.1 có lỗi trong cách mã hoá, nên kẻ đứng giữa có thể ép hai bên dùng bản \
             cũ rồi đọc trộm. Trình duyệt mới đã bỏ hai phiên bản này.",
            "TLS 1.0 and 1.1 have errors in their encryption. Somebody in between can force both \
             sides to use them and read along. Browsers have given them up.",
        ),
        Issue::WeakKey => tr(
            "Khoá ngắn hơn 2048 bit có thể bị tính ra bằng máy mạnh. Khi đó kẻ xấu giả làm thiết \
             bị này được.",
            "Keys with fewer than 2048 bits can be worked out with strong computers. Then somebody \
             else can pretend to be this device.",
        ),
        Issue::PlainPage => tr(
            "Trang quản lý chỉ có HTTP, nên mật khẩu quản trị đi trên mạng mà không được mã hoá.",
            "The page for managing the device only has HTTP, so the password of the administrator \
             travels without encryption.",
        ),
        Issue::Ssh1 => tr(
            "SSH phiên bản 1 có lỗi thiết kế, kẻ đứng giữa có thể đọc và sửa những gì bạn gõ.",
            "SSH version 1 is broken by design. Somebody in between can read and change what you \
             type.",
        ),
        Issue::NoNla => tr(
            "Máy hiện màn hình đăng nhập cho cả người chưa được kiểm tra. Các lỗ hổng lớn của \
             Remote Desktop như BlueKeep chỉ lợi dụng được theo cách này.",
            "The computer shows its login screen to people whom it has not checked. Severe \
             weaknesses of Remote Desktop such as BlueKeep need exactly this.",
        ),
        Issue::Rdp => tr(
            "Mã độc tống tiền thường vào bằng Remote Desktop, sau khi đoán được một mật khẩu yếu. \
             Càng ít máy tới được cổng này càng an toàn.",
            "Ransomware often comes in over Remote Desktop, after guessing a weak password. The \
             fewer computers can reach this port, the better.",
        ),
        Issue::Vnc => tr(
            "Mật khẩu VNC thường chỉ dài tối đa 8 ký tự và hình ảnh thường không được mã hoá. \
             Càng ít máy tới được cổng này càng an toàn.",
            "Passwords of VNC often have 8 letters at most, and the picture is often not \
             encrypted. The fewer computers can reach this port, the better.",
        ),
        Issue::Unsigned => tr(
            "Khi không bắt buộc chữ ký, kẻ đứng giữa có thể chuyển tiếp lần đăng nhập của người \
             dùng sang máy khác, hoặc sửa tệp trên đường đi.",
            "Without signatures somebody in between can pass the login of a user on to another \
             computer, or change files on their way.",
        ),
        Issue::Database => tr(
            "Cơ sở dữ liệu giữ thứ quý nhất của khách, mà thường chỉ có vài máy cần tới nó. Mở \
             cho cả mạng thì máy nào cũng thử mật khẩu được.",
            "The database has the most valuable things, and only a few computers need it. When it \
             is open to the network, every computer can try passwords.",
        ),
    }
}

type Step = (String, String);

/// What the user can do, one step after the other. `devices` have it.
pub fn steps(issue: Issue, devices: usize) -> Vec<Step> {
    let update = (
        tr("Cập nhật phần mềm của thiết bị", "Update the software of the device"),
        tr(
            "Tải bản mới từ trang của hãng, đúng đời máy. Sao lưu cấu hình trước khi cập nhật.",
            "Get the new version from the page of the maker, for exactly this model. Save the \
             settings first.",
        ),
    );
    let apart = (
        tr("Chặn đường vào từ ngoài", "Close the way in from outside"),
        tr(
            "Bỏ mở cổng trên router tới thiết bị này. Nếu cần xem từ xa, hãy dùng VPN.",
            "Take away port forwarding to this device. Use a VPN for access from outside.",
        ),
    );
    let few = (
        tr("Chỉ cho máy cần dùng kết nối tới", "Let only those in who need it"),
        tr(
            "Đặt luật trong tường lửa của máy, hoặc đưa máy vào VLAN riêng.",
            "With a rule in the firewall of the computer, or with a VLAN of its own.",
        ),
    );
    let list: Vec<(&str, &str)> = match issue {
        Issue::Exploited => vec![
            apart,
            update,
            (
                tr("Đổi mật khẩu quản trị", "Change the password of the administrator"),
                tr(
                    "Thiết bị có thể đã bị vào. Nhớ cập nhật lại trong hồ sơ khách hàng.",
                    "Somebody may have been in. Remember to update the customer profile.",
                ),
            ),
            (
                tr("Không có bản vá thì thay", "Replace it when there is no update"),
                tr(
                    "Trong lúc chờ, đưa thiết bị vào VLAN riêng không ra được internet.",
                    "Until then put it into a VLAN of its own without the internet.",
                ),
            ),
        ],
        Issue::NoPassword => vec![
            (
                tr("Đặt mật khẩu cho dịch vụ", "Set a password for the service"),
                tr(
                    "Trong phần cài đặt của chính dịch vụ. Dùng mật khẩu dài, không dùng lại ở nơi \
                     khác.",
                    "In the settings of the service itself. Take a long one that is used nowhere \
                     else.",
                ),
            ),
            (
                tr("Không dùng nữa thì tắt", "Turn it off when nobody uses it"),
                tr(
                    "Gỡ phần mềm hoặc tắt dịch vụ là chắc chắn nhất.",
                    "Removing the program or stopping the service is the safest.",
                ),
            ),
            few,
        ],
        Issue::Telnet => vec![
            (
                tr("Bật SSH hoặc HTTPS trước", "Turn on SSH or HTTPS first"),
                tr(
                    "Để vẫn còn đường vào thiết bị sau khi tắt Telnet.",
                    "So that there is still a way in when Telnet is off.",
                ),
            ),
            (
                tr("Tắt Telnet trên từng thiết bị", "Turn off Telnet on every device"),
                tr(
                    "TP-Link: mục Security, Access Security, Telnet Config. HP: mục Networking, \
                     Other Settings.",
                    "TP-Link: Security, Access Security, Telnet Config. HP: Networking, Other \
                     Settings.",
                ),
            ),
            (
                tr("Đổi mật khẩu quản trị", "Change the password of the administrator"),
                tr(
                    "Mật khẩu cũ có thể đã bị đọc. Nhớ cập nhật lại trong hồ sơ khách hàng.",
                    "The old one may have been read. Remember to update the customer profile.",
                ),
            ),
        ],
        Issue::Ftp => vec![
            (
                tr("Chuyển sang SFTP hoặc FTPS", "Move to SFTP or FTPS"),
                tr(
                    "Máy scan và camera đời mới thường có sẵn lựa chọn này.",
                    "Newer scanners and cameras usually have it.",
                ),
            ),
            (
                tr("Không dùng nữa thì tắt FTP", "Turn FTP off when nobody uses it"),
                tr(
                    "Máy in và NAS hay bật sẵn FTP mà không ai cần.",
                    "Printers and NAS devices often have it on although nobody needs it.",
                ),
            ),
            few,
        ],
        Issue::Smb1 => vec![
            (
                tr("Tìm máy còn cần SMB 1", "Find out who still needs SMB 1"),
                tr(
                    "Thường là máy scan, Windows XP hoặc đầu phát cũ. Cập nhật hoặc thay chúng.",
                    "Often old scanners, Windows XP or media players. Update or replace them.",
                ),
            ),
            (
                tr("Đặt phiên bản thấp nhất là SMB 2", "Make SMB 2 the lowest version"),
                tr(
                    "Synology: Control Panel, File Services, SMB, Advanced. Windows: bỏ mục SMB \
                     1.0/CIFS trong Windows Features.",
                    "Synology: Control Panel, File Services, SMB, Advanced. Windows: remove SMB \
                     1.0/CIFS in Windows Features.",
                ),
            ),
        ],
        Issue::Flaw => vec![
            update,
            (
                tr("Xem hệ điều hành đã vá chưa", "See if the system has repaired it"),
                tr(
                    "Ubuntu, Debian và Red Hat vá lỗi mà giữ nguyên số phiên bản. Cập nhật máy là \
                     đủ.",
                    "Ubuntu, Debian and Red Hat repair errors without a new number. Updating the \
                     computer is enough.",
                ),
            ),
            few,
        ],
        Issue::Certificate => vec![
            (
                tr("Gia hạn hoặc tạo chứng chỉ mới", "Renew the certificate"),
                tr(
                    "Trong phần chứng chỉ của thiết bị. Chứng chỉ tự ký thì tạo lại ngay tại đó.",
                    "In the part for certificates of the device. Its own ones can be made there.",
                ),
            ),
            (
                tr("Bật tự gia hạn nếu có", "Turn on automatic renewal"),
                tr(
                    "Let's Encrypt chỉ có hạn 90 ngày. Nếu không tự gia hạn, hãy xem cổng 80 và \
                     tên miền còn đúng không.",
                    "Let's Encrypt lasts 90 days only. When it does not renew itself, look at port \
                     80 and at the domain.",
                ),
            ),
        ],
        Issue::OldTls => vec![
            update,
            (
                tr("Tắt TLS 1.0 và 1.1", "Turn off TLS 1.0 and 1.1"),
                tr(
                    "Trong phần HTTPS, SSL hoặc bảo mật của thiết bị, chỉ để lại TLS 1.2 trở lên.",
                    "In the part for HTTPS, SSL or security keep only TLS 1.2 and newer.",
                ),
            ),
        ],
        Issue::WeakKey => vec![
            (
                tr("Tạo chứng chỉ mới", "Make a new certificate"),
                tr(
                    "Chọn khoá RSA từ 2048 bit, hoặc ECDSA từ 256 bit.",
                    "With an RSA key of 2048 bits or more, or ECDSA with 256.",
                ),
            ),
            update,
        ],
        Issue::PlainPage => vec![
            (
                tr("Bật HTTPS trên thiết bị", "Turn on HTTPS"),
                tr(
                    "Thường ở mục quản trị, bảo mật hoặc dịch vụ. Rồi tắt HTTP hoặc cho tự chuyển \
                     sang HTTPS.",
                    "Usually under administration, security or services. Then turn off HTTP or let \
                     it lead to HTTPS.",
                ),
            ),
            (
                tr("Không có HTTPS thì để riêng", "Put it apart when it has no HTTPS"),
                tr(
                    "Đưa thiết bị vào VLAN quản lý, chỉ người quản trị tới được.",
                    "Into a VLAN for managing that only administrators can reach.",
                ),
            ),
        ],
        Issue::Ssh1 => vec![
            (
                tr("Chỉ cho dùng SSH 2", "Allow only SSH 2"),
                tr(
                    "Trên switch Cisco: ip ssh version 2. Thiết bị khác: mục SSH trong phần quản \
                     trị.",
                    "On Cisco switches: ip ssh version 2. Others: SSH in the administration.",
                ),
            ),
            update,
        ],
        Issue::NoNla => vec![
            (
                tr("Bật xác thực trước khi kết nối", "Turn on Network Level Authentication"),
                tr(
                    "Windows: System Properties, Remote, đánh dấu Network Level Authentication.",
                    "Windows: System Properties, Remote, tick Network Level Authentication.",
                ),
            ),
            few,
        ],
        Issue::Rdp | Issue::Vnc => vec![
            few,
            (
                tr("Không dùng nữa thì tắt", "Turn it off when nobody uses it"),
                tr(
                    "Nhiều máy bật điều khiển từ xa cho một lần sửa chữa rồi quên tắt.",
                    "It is often turned on for one repair and then forgotten.",
                ),
            ),
            apart,
        ],
        Issue::Unsigned => vec![(
            tr("Bắt buộc chữ ký SMB", "Require SMB signatures"),
            tr(
                "Windows: chính sách Microsoft network server: Digitally sign communications \
                 (always). NAS: phần SMB, mục Server signing. Máy rất cũ có thể không vào được \
                 nữa.",
                "Windows: the policy Microsoft network server: Digitally sign communications \
                 (always). NAS: Server signing in the part for SMB. Very old computers may not get \
                 in any more.",
            ),
        )],
        Issue::Database => vec![
            few,
            (
                tr("Chỉ nghe trên máy đó nếu được", "Listen on the computer only"),
                tr(
                    "Khi ứng dụng chạy cùng máy, cho cơ sở dữ liệu nghe ở 127.0.0.1.",
                    "When the program runs on the same computer, 127.0.0.1 is enough.",
                ),
            ),
        ],
    };
    let mut out: Vec<Step> = list.into_iter().map(|(a, b)| (a.into(), b.into())).collect();
    let last = match devices {
        1 => tr(
            "Phần mềm chỉ hỏi lại đúng thiết bị này, mất vài giây.",
            "The app asks only this device again, which takes some seconds.",
        )
        .to_string(),
        n => trf!(
            "Phần mềm chỉ hỏi lại đúng {} thiết bị này, mất vài giây.",
            "The app asks only these {} devices again, which takes some seconds.",
            n
        ),
    };
    out.push((tr("Bấm Kiểm tra lại", "Check again").into(), last));
    out
}

/// How the app knows it.
pub fn how(issue: Issue) -> &'static str {
    match issue {
        Issue::Exploited | Issue::Flaw => tr(
            "Đọc phiên bản mà thiết bị tự nói ra, rồi đối chiếu với dữ liệu lỗ hổng trên máy này. \
             Không thử khai thác.",
            "It reads the version that the device tells, and compares it with the file of known \
             weaknesses on this computer. Nothing is tried out.",
        ),
        Issue::NoPassword => tr(
            "Kết nối tới cổng, đọc xem dịch vụ có đòi mật khẩu không rồi đóng lại. Không xem và \
             không sửa gì bên trong.",
            "It connects to the port, reads whether the service asks for a password, and leaves. \
             It looks at nothing inside and changes nothing.",
        ),
        Issue::Telnet => tr(
            "Kết nối tới cổng 23, đọc lời chào của thiết bị rồi đóng lại. Không gõ tên, không thử \
             mật khẩu.",
            "It connects to port 23, reads the greeting and leaves. It types no name and tries no \
             password.",
        ),
        Issue::Ftp | Issue::Vnc | Issue::Database => tr(
            "Kết nối tới cổng, đọc lời chào rồi đóng lại. Không gõ tên, không thử mật khẩu.",
            "It connects to the port, reads the greeting and leaves. It types no name and tries no \
             password.",
        ),
        Issue::Smb1 | Issue::Unsigned => tr(
            "Hỏi máy nhận những phiên bản SMB nào và có bắt buộc chữ ký không. Không đăng nhập và \
             không xem thư mục nào.",
            "It asks which versions of SMB are accepted and whether signatures are required. It \
             does not log in and looks at no folder.",
        ),
        Issue::Certificate | Issue::OldTls | Issue::WeakKey => tr(
            "Bắt đầu một kết nối mã hoá, đọc phiên bản và chứng chỉ mà thiết bị đưa ra, rồi đóng \
             lại.",
            "It begins an encrypted connection, reads the version and the certificate that the \
             device shows, and leaves.",
        ),
        Issue::PlainPage => tr(
            "Đọc trang đầu của thiết bị qua HTTP và thấy không có trang HTTPS nào. Không gõ gì vào \
             trang.",
            "It reads the first page over HTTP and finds no page with HTTPS. It types nothing into \
             the page.",
        ),
        Issue::Ssh1 => tr(
            "Đọc số phiên bản trong lời chào SSH rồi đóng lại.",
            "It reads the version in the greeting of SSH and leaves.",
        ),
        Issue::Rdp | Issue::NoNla => tr(
            "Hỏi máy nhận những cách bảo mật nào khi bắt đầu kết nối, rồi đóng lại. Không đăng \
             nhập.",
            "It asks which kinds of security are accepted when a connection begins, and leaves. It \
             does not log in.",
        ),
    }
}

/// Whether the names of menus in the steps depend on the model.
pub fn has_menus(issue: Issue) -> bool {
    matches!(
        issue,
        Issue::Telnet | Issue::Smb1 | Issue::OldTls | Issue::PlainPage | Issue::Certificate
            | Issue::NoNla | Issue::Unsigned | Issue::Ssh1
    )
}

/// `còn 12 ngày`, `đã hết hạn`.
pub fn end_text(until: i64, now: i64) -> String {
    match (until - now).div_euclid(DAY) {
        ..0 => tr("đã hết hạn", "has ended").into(),
        0 => tr("hết hạn hôm nay", "ends today").into(),
        n => trf!("còn {}", "has {} left", count(n as usize, "ngày", "day", "days")),
    }
}

/// `9,8`
pub fn points(points: u8) -> String {
    crate::i18n::decimal(f32::from(points) / 10.0)
}

/// What a weakness allows, in the words of the app. The file has it in English only.
pub fn flaw_text(f: &Flaw) -> String {
    if crate::i18n::is_english() && !f.about.is_empty() {
        return f.about.clone();
    }
    let what = match f.effect {
        Effect::Run => tr("Chạy lệnh từ xa trên thiết bị", "Runs commands on the device"),
        Effect::Enter => tr("Vào được mà không có quyền", "Lets people in without rights"),
        Effect::Read => tr("Đọc được thông tin lẽ ra phải kín", "Tells what should be secret"),
        Effect::Change => {
            tr("Kẻ đứng giữa sửa được dữ liệu", "Lets somebody change data on its way")
        }
        Effect::Stop => tr("Làm dịch vụ ngừng chạy", "Makes the service stop"),
        Effect::Other => tr("Lỗi bảo mật khác", "Another weakness"),
    };
    let open = f.open.then(|| tr(", không cần đăng nhập", ", without a login"));
    let hard = f.hard.then(|| tr(", khó khai thác", ", hard to use"));
    format!("{what}{}{}", open.unwrap_or_default(), hard.unwrap_or_default())
}

pub fn fit_text(fit: Fit, system: &str) -> String {
    match fit {
        Fit::Version => tr("Khớp phiên bản", "The version fits").into(),
        Fit::MaybeRepaired if system.is_empty() => {
            tr("Có thể đã vá", "Perhaps repaired").into()
        }
        Fit::MaybeRepaired => trf!("{} có thể đã vá", "{} may have it repaired", system),
        Fit::NoVersion => tr("Chưa rõ phiên bản", "Unknown version").into(),
    }
}

/// The danger behind a finding: its issue and its port.
pub fn of_place(place: &str) -> Option<(Issue, u16)> {
    let (issue, port) = place.split_once(':')?;
    Some((Issue::from_code(issue)?, port.parse().ok()?))
}

/// Title and sentence of a finding about a danger.
pub fn finding_texts(
    kind: bsip_core::findings::Kind,
    (name, place, detail): (&str, &str, &str),
    now: i64,
) -> (String, String) {
    use bsip_core::findings::Kind as F;
    let (issue, port) = of_place(place).unwrap_or((Issue::Flaw, 0));
    let service = match issue {
        Issue::Telnet => "Telnet",
        Issue::Ftp => "FTP",
        Issue::Vnc => "VNC",
        _ => "Remote Desktop",
    };
    match kind {
        F::Danger if issue == Issue::Exploited => (
            trf!("{} có lỗ hổng đang bị lợi dụng", "{}: a weakness that is used in attacks", name),
            trf!(
                "{}, theo dữ liệu lỗ hổng trên máy này.",
                "{}, says the file of known weaknesses.",
                detail
            ),
        ),
        F::Danger => (
            trf!("{} có dịch vụ không đòi mật khẩu", "{}: a service without a password", name),
            trf!(
                "Cổng {}. Ai trong mạng cũng vào được.",
                "Port {}. Everybody in the network can get in.",
                port
            ),
        ),
        F::Certificate => {
            let until = detail.parse().unwrap_or(0);
            let left = end_text(until, now);
            let day = date(until);
            let text = match until > now {
                true => trf!("Hết hạn ngày {}, cổng {}.", "It ends on {}, port {}.", day, port),
                false => {
                    trf!("Hết hạn từ ngày {}, cổng {}.", "It ended on {}, port {}.", day, port)
                }
            };
            (trf!("Chứng chỉ của {} {}", "The certificate of {} {}", name, left), text)
        }
        F::RiskyPort => (
            trf!("{} vừa mở {}", "{} has opened {}", name, service),
            trf!(
                "Cổng {}. Lần kiểm tra trước chưa có.",
                "Port {}. The check before did not find it.",
                port
            ),
        ),
        _ => (
            tr(
                "Đến hẹn xem lại một rủi ro đã chấp nhận",
                "Time to look at an accepted risk again",
            )
            .into(),
            trf!("{}: {}.", "{}: {}.", name, title(issue)),
        ),
    }
}

/// `khoảng 3 phút`
pub fn about_time(seconds: u64) -> String {
    let long = how_long(seconds.max(60) as i64);
    trf!("khoảng {}", "about {}", long)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::findings::Kind as F;

    #[test]
    fn every_issue_is_explained() {
        for issue in Issue::ALL {
            assert!(why(issue).len() > 60 && how(issue).len() > 30 && !title(issue).is_empty());
            let all = steps(issue, 2);
            assert!((2..=5).contains(&all.len()), "{issue:?}");
            assert!(all.last().unwrap().1.contains('2'));
            assert!(!sentence(issue).is_empty());
        }
    }

    #[test]
    fn findings_name_what_they_are_about() {
        let now = 1_782_000_000;
        let until = (now + 12 * DAY + 60).to_string();
        let texts = |kind, place, detail| finding_texts(kind, ("NAS", place, detail), now).0;
        assert_eq!(texts(F::Certificate, "certificate:443", &until),
            "Chứng chỉ của NAS còn 12 ngày");
        assert_eq!(texts(F::RiskyPort, "telnet:23", ""), "NAS vừa mở Telnet");
        assert_eq!(texts(F::Danger, "exploited:0", "CVE-1"), "NAS có lỗ hổng đang bị lợi dụng");
        let due = finding_texts(F::AcceptedDue, ("NAS", "telnet:23", ""), now);
        assert_eq!(due.1, "NAS: Telnet đang mở.");
        assert!(!finding_texts(F::Danger, ("NAS", "?", ""), now).1.is_empty());
    }

    #[test]
    fn programs_are_named_from_what_is_known() {
        let mut s = Service::new(445, Kind::Smb);
        assert_eq!(program(&s), None);
        s.text = "SMB 1.0 - 3.1.1".into();
        assert_eq!(program(&s).unwrap(), "SMB 1.0 đến 3.1.1");
        let page = Service { text: "HTTP 200\nTitle: Door".into(), ..Service::new(80, Kind::Web) };
        assert_eq!(program(&page).unwrap(), "Door");
        let bare = Service { text: "HTTP 200".into(), ..Service::new(80, Kind::Web) };
        assert_eq!(program(&bare), None);
    }
}
