//! The questions of the Tools screen.

use super::servers::name_of;
use super::speed::How;
use super::numbered;
use crate::app::{App, Dialog};
use crate::i18n::tr;
use crate::icons;
use crate::screens::assess::asks::Wish;
use crate::screens::dialogs::{action, actions, field, modal, problem, say, violet};
use crate::screens::monitor::asks::head;
use crate::screens::scan::hint_box;
use crate::screens::security::asks::facts;
use crate::theme::{self, pal, Kind, Tone};
use crate::trf;
use bsip_core::dhcp::{range, size};
use eframe::egui::{self, vec2, CornerRadius, Sense, Stroke, StrokeKind};
use std::net::Ipv4Addr;

/// The computer to measure with, as it is typed.
#[derive(Default)]
pub struct Other {
    address: String,
    code: String,
}

/// `482 913` and `482-913` are the same code.
fn read_code(text: &str) -> Option<String> {
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    let others = text.chars().any(|c| !c.is_ascii_digit() && !c.is_whitespace() && c != '-');
    (digits.len() == 6 && !others).then_some(digits)
}

pub fn partner(app: &mut App, ctx: &egui::Context, other: &mut Other) -> bool {
    let mut answer = None;
    let ip: Option<Ipv4Addr> = other.address.trim().parse().ok();
    let code = read_code(&other.code);
    let closed = modal(ctx, "partner", |ui| {
        let title = tr("Đo tốc độ với máy khác", "Measure with another computer");
        let about = tr(
            "Cần BS IP Scanner chạy trên cả hai máy.",
            "BS IP Scanner has to run on both computers.",
        );
        head(ui, icons::SWAP, violet(), title, about);
        theme::label(ui, tr("Trên máy kia", "On the other one"), theme::semi(13.0), pal().text);
        ui.spacing_mut().item_spacing.y = 8.0;
        let steps = [
            tr(
                "Mở BS IP Scanner, vào Công cụ, Tốc độ",
                "Open BS IP Scanner, go to Tools, Speed",
            ),
            tr("Bấm Chờ máy khác đo", "Press Wait for another"),
            tr("Đọc địa chỉ và mã gồm 6 số", "Read the address and the code with 6 digits"),
        ];
        numbered(ui, &steps.map(|s| (s.to_string(), String::new())));
        ui.spacing_mut().item_spacing.y = 16.0;
        let half = (ui.available_width() - 12.0) / 2.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            let label = tr("Địa chỉ của máy kia", "Address of the other one");
            field(ui, label, &mut other.address, "192.168.1.142", half, true);
            let label = tr("Mã trên máy kia", "Its code");
            field(ui, label, &mut other.code, "123 456", half, true);
        });
        let text = tr(
            "Đo khoảng 20 giây, mỗi chiều 10 giây. Đường nối giữa hai máy sẽ đầy trong lúc đó.",
            "It takes about 20 seconds, 10 in each direction. The line between them is full \
             meanwhile.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let ready = ip.is_some() && code.is_some() && app.measuring.is_none();
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Đo", "Measure"), true).icon(icons::PLAY).enabled(ready),
            ],
        );
    });
    if let (Some(1), Some(ip), Some(code)) = (answer, ip, code) {
        app.measure_with(ip, code);
    }
    answer.is_none() && !closed
}

pub fn waiting(app: &mut App, ctx: &egui::Context) -> bool {
    let p = pal();
    let Some(m) = app.measuring.as_ref().filter(|m| m.how == How::Wait) else { return false };
    let mut answer = None;
    let closed = modal(ctx, "waiting", |ui| {
        let title = tr("Đang chờ máy khác", "Waiting for another computer");
        let about = tr("Nhập hai dòng này trên máy kia.", "Type these two lines there.");
        head(ui, icons::CLOCK, violet(), title, about);
        let (rect, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), 122.0), Sense::hover());
        let line = Stroke::new(1.0_f32, p.border);
        ui.painter().rect(rect, CornerRadius::same(12), p.subtle, line, StrokeKind::Inside);
        let middle = |y: f32, text: &str, font: egui::FontId, color| {
            let width = theme::width_of(ui, text, font.clone());
            let at = rect.center_top() + vec2(-width / 2.0, y);
            theme::text(ui.painter(), at, width + 2.0, text, font, color);
        };
        match (&m.partner, &m.waits) {
            (Some(partner), _) => {
                let name = match partner.name.trim() {
                    "" => partner.ip.to_string(),
                    name => name.to_string(),
                };
                let text = trf!("Đang đo với {}", "Measuring with {}", name);
                middle(44.0, &text, theme::semi(16.0), p.text);
                middle(76.0, &m.text(), theme::regular(13.0), p.text2);
            }
            (None, Some((own, code))) => {
                middle(24.0, &own.to_string(), theme::mono(16.0), p.text);
                let code = format!("{} {}", &code[..3.min(code.len())], &code[3.min(code.len())..]);
                middle(60.0, &code, theme::bold(32.0), p.accent_dark);
                let text = tr(
                    "Mã dùng một lần, hết hạn sau 5 phút",
                    "The code works once and ends after 5 minutes",
                );
                middle(98.0, text, theme::regular(12.5), p.text2);
            }
            _ => middle(60.0, tr("Đang mở", "Opening"), theme::regular(13.0), p.text2),
        }
        let text = tr(
            "Máy này chỉ nhận dữ liệu đo từ đúng mã trên, rồi bỏ đi. Đóng hộp này là ngừng nhận.",
            "This computer only takes data that comes with this code, and throws it away. It stops \
             when you close this box.",
        );
        hint_box(ui, Tone::Neutral, Some(icons::SHIELD), text);
        say(
            ui,
            tr(
                "Nếu Windows hỏi, hãy cho phép ở mạng riêng.",
                "When Windows asks, allow it in private networks.",
            ),
        );
        answer = actions(
            ui,
            &[action(Kind::Secondary, tr("Ngừng chờ", "Stop waiting"), true).icon(icons::STOP)],
        );
    });
    if answer.is_some() || closed {
        app.stop_speed();
        return false;
    }
    true
}

/// About how much a measurement loads, in MB.
fn amount(down: f32, up: f32) -> u32 {
    let mb = (down + up) * 9.5 / 8.0;
    ((mb / 50.0).round() as u32 * 50).max(50)
}

/// Asks before the first measurement. `then` is the assessment that wants it.
pub fn internet(
    app: &mut App,
    ctx: &egui::Context,
    remember: &mut bool,
    then: Option<&Wish>,
) -> bool {
    let mut answer = None;
    let line = app.data.rating.line;
    let closed = modal(ctx, "internet", |ui| {
        let title = tr("Đo tốc độ internet", "Measure the internet");
        let about = tr(
            "Cần tải dữ liệu từ một máy chủ ở ngoài.",
            "This loads data from a server outside.",
        );
        head(ui, icons::GLOBE, violet(), title, about);
        let data = match line.plan_down {
            Some(down) => {
                let mb = amount(down, line.plan_up.unwrap_or(down));
                trf!(
                    "Số ngẫu nhiên, đường {} tốn khoảng {} MB",
                    "Random numbers, about {1} MB with {0}",
                    super::speed::mbps(down),
                    mb
                )
            }
            None => tr("Số ngẫu nhiên, thường vài trăm MB", "Random numbers, some hundred MB")
                .to_string(),
        };
        let own = |text: &str| text.to_string();
        facts(
            ui,
            &[
                (
                    tr("Máy chủ", "Server"),
                    own(tr(
                        "speed.cloudflare.com, của Cloudflare",
                        "speed.cloudflare.com, of Cloudflare",
                    )),
                ),
                (tr("Dữ liệu", "Data"), data),
                (
                    tr("Cloudflare thấy", "Cloudflare sees"),
                    own(tr(
                        "Địa chỉ IP công cộng của mạng này",
                        "The public address of this network",
                    )),
                ),
                (
                    tr("Không gửi", "Never sent"),
                    own(tr(
                        "Tên, thiết bị hay kết quả quét",
                        "Names, devices or results of scans",
                    )),
                ),
            ],
        );
        let text = tr(
            "Mạng sẽ chậm khoảng 20 giây. Không nên đo khi đang họp trực tuyến hoặc dùng 4G tính \
             tiền.",
            "The network is slow for about 20 seconds. Not a good idea during a video call, or on \
             a mobile line that costs money.",
        );
        hint_box(ui, Tone::Warning, Some(icons::WARNING), text);
        let label = tr(
            "Nhớ lựa chọn này, lần sau không hỏi",
            "Remember this and do not ask again",
        );
        theme::check(ui, remember, label);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Đồng ý và đo", "Agree and measure"), true)
                    .icon(icons::SPEED)
                    .enabled(app.measuring.is_none()),
            ],
        );
    });
    if answer == Some(1) {
        if *remember {
            app.worker.agree_speed();
        }
        match then {
            Some(wish) => app.begin_assessing(wish),
            None => app.measure_internet(),
        }
    } else if let Some(wish) = then.filter(|_| answer.is_some() || closed) {
        // Back to the question, without the internet.
        app.dialog = Some(Dialog::Assess(Wish { speed: false, ..wish.clone() }));
    }
    answer.is_none() && !closed
}

pub fn allow_server(
    app: &mut App,
    ctx: &egui::Context,
    ip: Ipv4Addr,
    note: &mut String,
) -> bool {
    let rating = app.data.rating.clone();
    let infra = app.data.infra.clone();
    let site = &infra.site;
    let Some(server) = rating.servers.iter().find(|s| s.offer.server == ip) else { return false };
    let name = name_of(&infra, ip);
    let row = app.rows.iter().find(|r| r.ip == ip);
    let vendor = row.map(|r| crate::screens::about::vendor_text(r, Some(site)));
    let mut answer = None;
    let closed = modal(ctx, "allow-server", |ui| {
        let title = trf!("{} được phép cấp địa chỉ?", "May {} hand out addresses?", name);
        let about = tr(
            "Phần mềm sẽ thôi báo máy này là máy lạ.",
            "The app will not call it a stranger any more.",
        );
        head(ui, icons::TAG, violet(), &title, about);
        let gateway = |g: Option<Ipv4Addr>| match g {
            Some(g) => format!(", gateway {g}"),
            None => String::new(),
        };
        let ranges = crate::screens::sites::range_text(site);
        let address = match vendor {
            Some(vendor) => format!("{ip}, {vendor}"),
            None => ip.to_string(),
        };
        let offers = format!("{}{}", server.offer.address, gateway(server.offer.gateway));
        facts(
            ui,
            &[
                (tr("Địa chỉ", "Address"), address),
                (tr("Đưa ra", "It offers"), offers),
                (
                    tr("Mạng này đang dùng", "This network uses"),
                    format!("{ranges}{}", gateway(site.gateway_ip)),
                ),
            ],
        );
        if server.offer.gateway != site.gateway_ip {
            let text = tr(
                "Gateway máy này đưa ra không có trong mạng. Nếu cho phép, một số máy vẫn có thể \
                 mất mạng.",
                "It offers a gateway that is not the one of this network. Some devices may still \
                 lose the network.",
            );
            hint_box(ui, Tone::Bad, Some(icons::WARNING), text);
        }
        let width = ui.available_width();
        let hint = tr("Ví dụ: cấp cho Wi-Fi khách", "Such as: for the Wi-Fi of guests");
        field(ui, tr("Ghi chú", "Note"), note, hint, width, false);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Cho phép máy này", "Allow it"), true)
                    .icon(icons::CHECK),
            ],
        );
    });
    if answer == Some(1) {
        app.worker.allow_server(app.settings.site, ip, true, note.trim().to_string());
        let text = trf!("Đã cho phép {} cấp địa chỉ.", "{} may hand out addresses now.", name);
        app.toast(text, Tone::Good);
    }
    answer.is_none() && !closed
}

pub fn address_range(app: &mut App, ctx: &egui::Context, text: &mut String) -> bool {
    let mut answer = None;
    let read = range(text);
    let closed = modal(ctx, "address-range", |ui| {
        let title = tr("Dải địa chỉ đang cấp", "The range that is handed out");
        let about = tr(
            "Xem trong phần DHCP của router. Phần mềm chỉ dùng để đếm chỗ còn trống.",
            "It is in the DHCP settings of the router. The app only uses it to count what is \
             left.",
        );
        head(ui, icons::TAG, violet(), title, about);
        let width = ui.available_width();
        let hint = "192.168.1.100 - 192.168.1.200";
        field(ui, tr("Dải", "Range"), text, hint, width, true);
        match read {
            Some(range) => say(ui, &trf!("{} địa chỉ.", "{} addresses.", size(range))),
            None if text.trim().is_empty() => {}
            None => problem(
                ui,
                tr(
                    "Dải cần dạng 192.168.1.100 - 192.168.1.200.",
                    "A range looks like 192.168.1.100 - 192.168.1.200.",
                ),
            ),
        }
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Huỷ", "Cancel"), true),
                action(Kind::Primary, tr("Lưu", "Save"), true).enabled(read.is_some()),
            ],
        );
    });
    if let (Some(1), Some(range)) = (answer, read) {
        app.worker.save_range(app.settings.site, range);
    }
    answer.is_none() && !closed
}

/// How to let the answers through the firewall of Windows.
pub fn firewall(app: &mut App, ctx: &egui::Context) -> bool {
    let mut answer = None;
    let closed = modal(ctx, "firewall", |ui| {
        let title = tr("Cho phép trong tường lửa Windows", "Allow it in the firewall of Windows");
        let about = tr(
            "Máy cấp địa chỉ trả lời trực tiếp cho phần mềm, và Windows chặn câu trả lời đó.",
            "The servers answer the app directly, and Windows keeps these answers away.",
        );
        head(ui, icons::SHIELD, violet(), title, about);
        ui.spacing_mut().item_spacing.y = 8.0;
        let step = |a: &str, b: &str| (a.to_string(), b.to_string());
        let steps = [
            step(
                tr("Mở Windows Security", "Open Windows Security"),
                tr(
                    "Vào Firewall & network protection, chọn Allow an app through firewall.",
                    "Firewall & network protection, then Allow an app through firewall.",
                ),
            ),
            step(
                tr("Bấm Change settings, tìm BS IP Scanner", "Change settings, BS IP Scanner"),
                tr(
                    "Chưa có thì bấm Allow another app và chọn tệp BSIPScanner.exe.",
                    "When it is missing, press Allow another app and choose BSIPScanner.exe.",
                ),
            ),
            step(
                tr("Đánh dấu cột Private rồi bấm OK", "Tick Private, then OK"),
                tr("Không cần đánh dấu Public.", "Public is not needed."),
            ),
        ];
        numbered(ui, &steps);
        ui.spacing_mut().item_spacing.y = 16.0;
        let button = action(Kind::Primary, tr("Tìm lại", "Search again"), true);
        answer = actions(
            ui,
            &[
                action(Kind::Secondary, tr("Đóng", "Close"), true),
                button.icon(icons::REFRESH).enabled(app.searching.is_none()),
            ],
        );
    });
    if answer == Some(1) {
        app.search_servers();
    }
    answer.is_none() && !closed
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_may_have_a_gap() {
        assert_eq!(read_code("482 913").as_deref(), Some("482913"));
        assert_eq!(read_code(" 482-913 ").as_deref(), Some("482913"));
        assert_eq!(read_code("48291"), None);
        assert_eq!(read_code("a482913"), None);
        assert_eq!(amount(300.0, 300.0), 700);
        assert_eq!(amount(10.0, 5.0), 50);
    }
}
