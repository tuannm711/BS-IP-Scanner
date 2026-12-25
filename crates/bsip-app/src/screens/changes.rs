//! The Changes screen: what looked unusual after a scan.

use super::{assess, empty, infra, line, security, tools};
use super::monitor::{incident_look, View};
use crate::app::{App, Dialog, Handled, Then};
use crate::i18n::{now, tr, when};
use crate::infra::short_port;
use crate::icons::Icon;
use crate::theme::{self, pal, Kind as Look, Tone};
use crate::{icons, issues, news, trf};
use bsip_core::device::Device;
use bsip_core::findings::{Finding, Kind, Severity};
use super::about::found_text;
use crate::model::Row;
use bsip_core::identify::short_vendor;
use bsip_core::monitor::incident::Incident;
use bsip_core::monitor::Goal;
use bsip_core::oui;
use bsip_core::security::judge::Issue;
use bsip_core::site::Site;
use eframe::egui::{pos2, vec2, CornerRadius, Rect, Sense, Stroke, Ui};

const ROW_H: f32 = 70.0;

fn icon_of(kind: Kind) -> Icon {
    match kind {
        Kind::NotAllowed => icons::BLOCK,
        Kind::GatewayChanged => icons::WARNING,
        Kind::NewDevice => icons::UNKNOWN,
        Kind::WrongVlan | Kind::MacChanged => icons::SWAP,
        Kind::FixedIpTaken => icons::PLACE,
        Kind::Moved => icons::SWAP,
        Kind::PortErrors => icons::SOCKET,
        Kind::HiddenSwitch => icons::SWITCH,
        Kind::LineDown => icons::UNPLUG,
        Kind::PortVlans => icons::VLAN,
        Kind::Firmware => icons::CHIP,
        Kind::Danger => icons::BUG,
        Kind::RiskyPort => icons::TERMINAL,
        Kind::Certificate => icons::CERTIFICATE,
        Kind::AcceptedDue => icons::CALENDAR,
        Kind::DhcpServer | Kind::DhcpRoom => icons::TAG,
        Kind::SlowInternet => icons::SPEED,
        Kind::Score => icons::CHART,
    }
}

fn tone_of(f: &Finding) -> Tone {
    match f.kind.severity() {
        _ if news::is_good(f.kind, &f.detail) => Tone::Good,
        Severity::High => Tone::Bad,
        Severity::Warning => Tone::Warning,
        Severity::Information => Tone::Neutral,
    }
}

/// The headline and one sentence that explains it.
pub fn describe(
    f: &Finding,
    devices: &[Device],
    site: Option<&Site>,
    row: Option<&Row>,
) -> (String, String) {
    let device = devices.iter().find(|d| d.id == f.device);
    let ip = f.ip.to_string();
    let name = device.and_then(|d| d.name()).unwrap_or(&ip).to_string();
    let mac = device.and_then(|d| d.mac);
    let mac_text = mac.map(|m| m.to_string()).unwrap_or_default();
    match f.kind {
        Kind::NewDevice => {
            let title = match name == ip {
                true => trf!("Thiết bị lạ: {}", "New device: {}", ip),
                false => trf!("Thiết bị lạ: {} tại {}", "New device: {} at {}", name, ip),
            };
            let kind = row.filter(|r| r.kind().is_some()).map(Row::kind_text);
            let vendor = match row.and_then(|r| r.identity.vendor.as_ref()) {
                Some(vendor) => Some(found_text(vendor)),
                None => mac.and_then(oui::vendor).map(short_vendor),
            };
            let mut text = match (kind, vendor) {
                (Some(kind), Some(vendor)) => trf!(
                    "{} của {}, chưa từng thấy ở địa điểm này.",
                    "{} made by {}, never seen at this site before.",
                    kind,
                    vendor
                ),
                (None, Some(vendor)) => trf!(
                    "Hãng {}, chưa từng thấy ở địa điểm này.",
                    "Made by {}, never seen at this site before.",
                    vendor
                ),
                _ if mac.is_some_and(|m| m.is_randomised()) => tr(
                    "Có thể là điện thoại. Máy dùng MAC ngẫu nhiên nên có thể hiện lại như \
                     thiết bị mới.",
                    "Probably a phone. Its MAC address is random, so it may appear as new again.",
                )
                .into(),
                (Some(kind), None) => trf!(
                    "{}, chưa từng thấy ở địa điểm này.",
                    "{}, never seen at this site before.",
                    kind
                ),
                (None, None) => {
                    tr("Chưa từng thấy ở địa điểm này.", "Never seen at this site before.").into()
                }
            };
            let ports = row.map_or(&[][..], |r| r.ports());
            if !ports.is_empty() {
                let ports: Vec<_> = ports.iter().map(u16::to_string).collect();
                text += &trf!(" Cổng mở: {}.", " Open ports: {}.", ports.join(", "));
            }
            (title, text)
        }
        Kind::NotAllowed => (
            trf!("Thiết bị không được phép đang bật: {}", "A device you refused is on: {}", name),
            trf!("Đang dùng IP {}.", "It uses {}.", ip),
        ),
        Kind::GatewayChanged => (
            trf!("Gateway {} trả lời bằng MAC khác", "Gateway {} has another MAC address", ip),
            trf!(
                "Trước là {}, giờ là {}. Bình thường nếu bạn vừa thay router; nếu không, hãy \
                 kiểm tra ngay.",
                "It was {} and is {} now. Fine if you replaced the router; otherwise check it now.",
                f.detail,
                mac_text
            ),
        ),
        Kind::WrongVlan => {
            let allowed = device.map(|d| &d.details.allowed_vlans[..]).unwrap_or_default();
            let vlan_name = |n: &u16| {
                let vlan = site.and_then(|s| s.vlans.iter().find(|v| v.number == *n));
                match vlan.filter(|v| !v.name.is_empty()) {
                    Some(v) => format!("{n} ({})", v.name),
                    None => n.to_string(),
                }
            };
            let allowed: Vec<_> = allowed.iter().map(vlan_name).collect();
            (
                trf!("Sai VLAN: {} đang ở VLAN {}", "Wrong VLAN: {} is in {}", name, f.detail),
                trf!(
                    "Máy này chỉ được phép ở VLAN {}. IP lúc phát hiện là {}.",
                    "It may only be in VLAN {}. Its address was {}.",
                    allowed.join(", "),
                    ip
                ),
            )
        }
        Kind::FixedIpTaken => {
            let owner = devices.iter().find(|d| d.details.fixed_ip == Some(f.ip));
            let owner = owner.and_then(|d| d.name()).unwrap_or("?");
            (
                trf!("{} dùng IP cố định của máy khác", "{} uses a fixed IP of another", name),
                trf!("IP {} dành cho {}.", "{} belongs to {}.", ip, owner),
            )
        }
        Kind::MacChanged => (
            trf!("{} đổi sang MAC khác", "{} has another MAC address", ip),
            trf!(
                "Trước là {}. Thường gặp khi IP được cấp tự động.",
                "It was {}. Normal when addresses are given out automatically.",
                f.detail
            ),
        ),
        Kind::Moved => {
            let mut parts = f.detail.split('\t');
            let mut part = || parts.next().unwrap_or("?");
            let (gear, port, now) = (part(), short_port(part()), part());
            (
                trf!("{} đổi chỗ cắm", "{} is at another port", name),
                trf!(
                    "Trước ở cổng {} của {}, giờ ở cổng {} của {}.",
                    "It was at port {} of {} and is at port {} of {} now.",
                    port,
                    gear,
                    short_port(&f.place),
                    now
                ),
            )
        }
        Kind::PortErrors => (
            trf!(
                "Cổng {} của {} nhận nhiều gói hỏng",
                "Port {} of {} receives damaged packets",
                short_port(&f.place),
                name
            ),
            trf!(
                "{} gói trong 24 giờ. Thường do dây hoặc đầu bấm; hãy thử thay dây.",
                "{} packets in 24 hours. Usually the cable or its plug; try another cable.",
                crate::i18n::grouped(f.detail.parse().unwrap_or(0))
            ),
        ),
        Kind::HiddenSwitch => (
            trf!(
                "Có switch lạ sau cổng {} của {}",
                "An unknown switch behind port {} of {}",
                short_port(&f.place),
                name
            ),
            trf!(
                "{} thiết bị cùng ở sau cổng này, mà không switch nào tự giới thiệu.",
                "{} devices are behind this port, and no switch there introduced itself.",
                f.detail
            ),
        ),
        Kind::LineDown => (
            trf!("Đứt đường nối {} – {}", "The line {} – {} is down", name, f.detail),
            trf!(
                "Cổng {} của {} không còn tín hiệu.",
                "Port {} of {} has no signal any more.",
                short_port(&f.place),
                name
            ),
        ),
        Kind::PortVlans => {
            let (removed, added) = f.detail.split_once('\t').unwrap_or((&f.detail, ""));
            let port = short_port(&f.place);
            let title = match (removed, added) {
                (gone, "") => trf!(
                    "VLAN {} bị bỏ khỏi cổng {} của {}",
                    "VLAN {} was taken from port {} of {}",
                    gone,
                    port,
                    name
                ),
                ("", new) => trf!(
                    "VLAN {} được thêm vào cổng {} của {}",
                    "VLAN {} was added to port {} of {}",
                    new,
                    port,
                    name
                ),
                _ => trf!(
                    "Cổng {} của {} đổi VLAN",
                    "Port {} of {} has other VLANs",
                    port,
                    name
                ),
            };
            let text = match (removed, added) {
                ("" , _) => tr(
                    "Cổng này nối sang switch khác. Bình thường nếu bạn vừa cấu hình lại.",
                    "This port leads to another switch. Fine if you just changed it.",
                )
                .to_string(),
                (_, "") => tr(
                    "Cổng này nối sang switch khác, nên thiết bị ở phía kia có thể mất mạng.",
                    "This port leads to another switch, so devices behind it may be cut off.",
                )
                .to_string(),
                _ => trf!("Bỏ {}, thêm {}.", "Taken away: {}. Added: {}.", removed, added),
            };
            (title, text)
        }
        Kind::Firmware => {
            let (old, new) = f.detail.split_once('\t').unwrap_or((&f.detail, "?"));
            (
                trf!("{} có phần mềm khác", "{} has other firmware", name),
                trf!("Trước là {}, giờ là {}.", "It was {} and is {} now.", old, new),
            )
        }
        Kind::Danger | Kind::RiskyPort | Kind::Certificate | Kind::AcceptedDue => {
            issues::finding_texts(f.kind, (&name, &f.place, &f.detail), now())
        }
        Kind::DhcpServer | Kind::DhcpRoom | Kind::SlowInternet | Kind::Score => {
            // A server that no scan has seen hangs on the gateway, whose name would be wrong.
            let is_other = f.kind == Kind::DhcpServer && f.place != ip;
            let name = if is_other { "" } else { name.as_str() };
            news::texts(f.kind, name, &f.place, &f.detail, false)
        }
    }
}

/// The issue behind a finding of the security.
fn danger_of(f: &Finding) -> Option<Issue> {
    let kinds = [Kind::Danger, Kind::RiskyPort, Kind::Certificate, Kind::AcceptedDue];
    issues::of_place(&f.place).filter(|_| kinds.contains(&f.kind)).map(|(issue, _)| issue)
}

/// Is it about something that the tools measure?
fn is_measured(kind: Kind) -> bool {
    matches!(kind, Kind::DhcpServer | Kind::DhcpRoom | Kind::SlowInternet)
}

enum Action {
    Show(i64),
    /// A switch, and one of its ports.
    Switch(i64, Option<u32>),
    History(Goal),
    Danger(Issue),
    Tool(tools::Tab),
    Score,
    Done(Handled, String),
}

/// What stands in the lists: a finding of a scan, or an incident of monitoring.
#[derive(Clone, Copy)]
enum Entry<'a> {
    Finding(&'a bsip_core::store::OpenFinding),
    Handled(&'a bsip_core::store::HandledFinding),
    Incident(&'a Incident),
}

impl App {
    pub fn changes_screen(&mut self, ui: &mut Ui) {
        let p = pal();
        let mut rest = ui.max_rect();
        let head = line(&mut rest, 34.0, 14.0);
        let title = tr("Thay đổi", "Changes");
        theme::at(ui, head, |ui| theme::title(ui, title));
        let x = theme::width_of(ui, title, theme::bold(25.0)) + 14.0;
        let about = tr(
            "Những điều phần mềm thấy khác thường khi quét và khi giám sát",
            "What looked unusual in scans and while watching",
        );
        let views = [
            (false, tr("Cần xem", "To look at")),
            (true, tr("So sánh hai lần quét", "Compare two scans")),
        ];
        theme::views(ui, head, &mut self.compare_ui.on, &views);
        if self.compare_ui.on {
            return self.compare(ui, rest);
        }
        let at = head.left_center() + vec2(x, 2.0);
        let room = head.width() - x - 270.0;
        theme::text(ui.painter(), at, room, about, theme::regular(13.0), p.text2);
        let mut action = None;
        let mut waiting: Vec<(i64, Entry)> =
            self.data.open.iter().map(|f| (f.created, Entry::Finding(f))).collect();
        waiting.extend(self.open_incidents().map(|i| (i.start, Entry::Incident(i))));
        let mut done: Vec<(i64, Entry)> =
            self.data.handled.iter().map(|f| (f.handled, Entry::Handled(f))).collect();
        done.extend(self.watching.incidents.iter().filter_map(|i| {
            Some((i.handled()?, Entry::Incident(i)))
        }));
        for list in [&mut waiting, &mut done] {
            list.sort_by_key(|(time, _)| std::cmp::Reverse(*time));
        }
        theme::page(ui, rest, "changes", |ui| {
            let open = waiting.len();
            if open == 0 && self.data.site == self.settings.site {
                let scanned = self.numbers.get(&self.data.site).is_some_and(|n| n.scans > 0);
                let texts = match scanned {
                    true => (
                        tr("Không có gì cần xem", "Nothing to look at"),
                        tr(
                            "Lần quét gần nhất không thấy thiết bị lạ hay thay đổi bất thường.",
                            "The last scan saw no new devices and nothing unusual.",
                        ),
                    ),
                    false => (
                        tr("Chưa quét lần nào", "Not scanned yet"),
                        tr(
                            "Sau mỗi lần quét, thiết bị lạ và thay đổi bất thường hiện ở đây.",
                            "After each scan, new devices and unusual changes appear here.",
                        ),
                    ),
                };
                let (icon, colors) = match scanned {
                    true => (icons::CHECK, Tone::Good.colors()),
                    false => (icons::SCAN, (p.accent_soft, p.accent)),
                };
                let size = vec2(ui.available_width(), 172.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                theme::card_at(ui.painter(), rect);
                empty(ui, rect, Some((icon, colors)), texts, None);
            }
            let title = tr("Đang chờ bạn xem", "Waiting for you");
            if open > 0 {
                section(ui, title, open, |ui, i| self.open_row(ui, waiting[i], &mut action));
            }
            ui.add_space(12.0);
            if !done.is_empty() {
                let title = tr("Đã xử lý gần đây", "Handled lately");
                section(ui, title, done.len(), |ui, i| self.handled_row(ui, done[i]));
            }
        });
        match action {
            Some(Action::Show(device)) => self.attempt(Then::Show(device)),
            Some(Action::Switch(gear, port)) => {
                self.attempt(Then::Infra(infra::View::Switch(gear, port)));
            }
            Some(Action::History(goal)) => self.attempt(Then::Watch(View::History(goal))),
            Some(Action::Danger(issue)) => {
                self.attempt(Then::Shield(security::View::Issue(issue)));
            }
            Some(Action::Tool(tab)) => self.attempt(Then::Tool(tab)),
            Some(Action::Score) => self.attempt(Then::Rate(assess::View::Overview)),
            Some(Action::Done(what, title)) => {
                self.dialog = Some(Dialog::Handle { what, title, note: String::new() });
            }
            None => {}
        }
    }

    fn describe(&self, f: &Finding) -> (String, String) {
        let row = self.rows.iter().find(|r| r.device == Some(f.device));
        describe(f, &self.data.devices, self.site(), row)
    }

    /// The switch and the port that a finding is about, when it is about one that was read.
    fn port_of(&self, f: &Finding) -> Option<(i64, Option<u32>)> {
        let infra = &self.data.infra;
        match f.kind {
            Kind::Moved => {
                let (gear, port) = infra.map.places.get(&f.device)?.seen?;
                Some((gear, Some(port)))
            }
            Kind::PortErrors | Kind::HiddenSwitch | Kind::LineDown | Kind::PortVlans => {
                let ports = &infra.reading(f.device)?.ports;
                let port = ports.iter().find(|p| infra.port_name((f.device, p.index)) == f.place);
                Some((f.device, port.map(|p| p.index)))
            }
            Kind::Firmware => infra.reading(f.device).map(|_| (f.device, None)),
            _ => None,
        }
    }

    /// The icon, the headline and the sentence of an entry.
    fn entry(&self, entry: Entry) -> ((Icon, Tone), (String, String)) {
        let look = |f: &Finding| (icon_of(f.kind), tone_of(f));
        match entry {
            Entry::Finding(f) => (look(&f.finding), self.describe(&f.finding)),
            Entry::Handled(f) => (look(&f.finding), self.describe(&f.finding)),
            Entry::Incident(i) => {
                let told = self.told(i);
                let dot = if told.when.ends_with('.') { "" } else { "." };
                let about = format!("{}{dot} {}", told.when, told.about);
                (incident_look(i), (told.title, about.trim_end().to_string()))
            }
        }
    }

    fn open_row(&self, ui: &mut Ui, (time, entry): (i64, Entry), action: &mut Option<Action>) {
        let (look, texts) = self.entry(entry);
        let title = texts.0.clone();
        let rect = entry_row(ui, look, texts, &when(time, now()), 236.0);
        theme::at_right(ui, rect, |ui| {
            let done = theme::button(Look::Soft, tr("Đã xử lý", "Handled")).icon(icons::CHECK);
            let is_done = ui.add(done).clicked();
            let label = match entry {
                Entry::Incident(_) => tr("Xem lịch sử", "Show history"),
                Entry::Finding(f) if self.port_of(&f.finding).is_some() => {
                    tr("Xem trên switch", "Show at switch")
                }
                Entry::Finding(f) if danger_of(&f.finding).is_some() => {
                    tr("Xem cách sửa", "Show repair")
                }
                Entry::Finding(f) if is_measured(f.finding.kind) => {
                    tr("Xem kết quả đo", "Show results")
                }
                Entry::Finding(f) if f.finding.kind == Kind::Score => {
                    tr("Xem đánh giá", "Show score")
                }
                _ => tr("Xem thiết bị", "Show device"),
            };
            let show = ui.add(theme::button(Look::Secondary, label)).clicked();
            let (what, goal) = match entry {
                Entry::Finding(f) => {
                    let seen = self.port_of(&f.finding);
                    let goal = match f.finding.kind {
                        Kind::Score => Action::Score,
                        Kind::SlowInternet => Action::Tool(tools::Tab::Speed),
                        Kind::DhcpServer | Kind::DhcpRoom => Action::Tool(tools::Tab::Servers),
                        _ => match (seen, danger_of(&f.finding)) {
                            (Some((gear, port)), _) => Action::Switch(gear, port),
                            (None, Some(issue)) => Action::Danger(issue),
                            _ => Action::Show(f.finding.device),
                        },
                    };
                    (Handled::Finding(f.id), goal)
                }
                Entry::Incident(i) => {
                    (Handled::Outages(i.ids()), Action::History(i.outages[0].goal))
                }
                Entry::Handled(_) => return,
            };
            if is_done {
                *action = Some(Action::Done(what, title));
            } else if show {
                *action = Some(goal);
            }
        });
    }

    fn handled_row(&self, ui: &mut Ui, (time, entry): (i64, Entry)) {
        let (look, (title, text)) = self.entry(entry);
        let note = match entry {
            Entry::Handled(f) => f.note.as_str(),
            Entry::Incident(i) => &i.outages[0].note,
            Entry::Finding(_) => "",
        };
        let text = match note {
            "" => text,
            note => trf!("Ghi chú: {}", "Note: {}", note),
        };
        let rect = entry_row(ui, look, (title, text), &when(time, now()), 100.0);
        theme::at_right(ui, rect, |ui| {
            theme::badge(ui, tr("Đã xử lý", "Handled"), Tone::Neutral);
        });
    }
}

/// A card with a heading, and `rows` rows below it.
fn section(ui: &mut Ui, title: &str, rows: usize, mut add: impl FnMut(&mut Ui, usize)) {
    let p = pal();
    let height = 42.0 + ROW_H * rows as f32 + 2.0;
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let mut inner = theme::card_at(ui.painter(), rect);
    let head = line(&mut inner, 42.0, 0.0);
    let round = CornerRadius { nw: 13, ne: 13, sw: 0, se: 0 };
    ui.painter().rect_filled(head, round, p.subtle);
    ui.painter().hline(head.x_range(), head.bottom() - 0.5, Stroke::new(1.0_f32, p.border));
    let at = head.left_center() + vec2(18.0, 0.0);
    let painted = theme::text(ui.painter(), at, 400.0, title, theme::semi(14.0), p.text);
    let at = pos2(painted.right() + 8.0, at.y);
    theme::text(ui.painter(), at, 60.0, &rows.to_string(), theme::mono(12.0), p.text3);
    for i in 0..rows {
        let row = line(&mut inner, ROW_H, 0.0);
        if ui.is_rect_visible(row) {
            theme::at(ui, row, |ui| add(ui, i));
        }
        if i + 1 < rows {
            let line = Stroke::new(1.0_f32, p.border_soft);
            ui.painter().hline(row.x_range(), row.bottom() - 0.5, line);
        }
    }
}

/// Paints one entry and returns the area at its right end for buttons.
fn entry_row(
    ui: &Ui,
    (icon, tone): (Icon, Tone),
    texts: (String, String),
    time: &str,
    end: f32,
) -> Rect {
    let p = pal();
    let rect = ui.max_rect().shrink2(vec2(18.0, 0.0));
    let painter = ui.painter();
    let center = rect.left_center() + vec2(18.0, 0.0);
    let tile = Rect::from_center_size(center, vec2(36.0, 36.0));
    theme::icon_tile(painter, tile, icon, tone.colors());
    let time_w = theme::width_of(ui, time, theme::regular(12.5));
    let right = rect.right() - end - time_w - 14.0;
    theme::text(painter, pos2(right, center.y), 150.0, time, theme::regular(12.5), p.text2);
    let left = tile.right() + 14.0;
    let width = right - left - 16.0;
    let (title, text) = texts;
    theme::text(painter, pos2(left, center.y - 11.0), width, &title, theme::semi(13.5), p.text);
    let at = pos2(left, center.y + 11.0);
    let painted = theme::text(painter, at, width, &text, theme::regular(13.0), p.text2);
    if painted.width() > width - 14.0 {
        let id = ui.id().with(("text", at.y as i32));
        ui.interact(painted, id, Sense::hover()).on_hover_text(&text);
    }
    rect.with_min_x(rect.right() - end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bsip_core::device::{Details, State};
    use bsip_core::mac::Mac;

    #[test]
    fn every_finding_is_explained() {
        let device = Device {
            id: 1,
            mac: Some(Mac([0, 0x1D, 0xAA, 0, 0, 1])),
            ip: [192, 168, 1, 7].into(),
            network_name: Some("PC-KHO".into()),
            state: State::Approved,
            details: Details { allowed_vlans: vec![20], ..Details::default() },
            first_seen: 0,
            last_seen: 0,
            identified: None,
        };
        for kind in Kind::ALL {
            let (detail, place) = ("1".into(), "192.168.1.7".into());
            let f = Finding { kind, device: 1, ip: device.ip, detail, place };
            let (title, text) = describe(&f, std::slice::from_ref(&device), None, None);
            let both = format!("{title} {text}");
            let is_named = !matches!(kind, Kind::SlowInternet | Kind::Score);
            assert!(!is_named || both.contains("PC-KHO") || both.contains("192.168.1.7"), "{both}");
            assert!(text.len() > 8, "{text}");
            // A device that was deleted must not break the list.
            describe(&f, &[], None, None);
        }
    }
}
