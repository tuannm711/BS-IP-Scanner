//! Who hands out addresses here, which of them does not belong here, and how much room is left.

use super::{bar, card_head, numbered};
use crate::app::{App, Dialog, Screen, Then};
use crate::i18n::{clock, count, how_long, now, tr, when};
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::reading::Refusal;
use crate::screens::{banner_box, empty, infra};
use crate::searching::{is_tight, Found};
use crate::theme::{self, pal, Column, Kind, Tone};
use crate::trf;
use bsip_core::dhcp::{size, Stand};
use bsip_core::scan::StopFlag;
use bsip_core::store::Server;
use eframe::egui::{vec2, Color32, Rect, Sense, Ui};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};

const ROW_H: f32 = 46.0;
const DAY: i64 = 86_400;

/// A search that runs now.
pub struct Searching {
    pub site: i64,
    pub stop: StopFlag,
    pub started: Instant,
}

/// Why nobody was asked.
pub fn refusal_text(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::NoNetwork => tr(
            "Máy này chưa kết nối mạng, nên chưa đo.",
            "This computer is not in a network, so nothing was measured.",
        ),
        Refusal::Elsewhere => tr(
            "Máy đang ở mạng khác, nên chưa đo. Gateway không khớp địa điểm này.",
            "This is another network, so nothing was measured. The gateway is not that of the \
             site.",
        ),
        Refusal::Unclear => tr(
            "Chưa chắc đây là địa điểm này, nên chưa đo. Hãy ghi MAC của gateway ở màn Địa điểm.",
            "It is not certain that this is the site, so nothing was measured. Write down the MAC \
             address of its gateway on the Sites screen.",
        ),
    }
}

/// The name of the device at an address, or the address.
pub fn name_of(infra: &Infra, ip: Ipv4Addr) -> String {
    match infra.known.iter().find(|k| k.ip == ip) {
        Some(k) => infra.device_name(k.id),
        None => ip.to_string(),
    }
}

/// The switch and the port where a device is seen.
pub fn port_of(infra: &Infra, device: i64) -> Option<(i64, u32)> {
    infra.map.places.get(&device).and_then(|place| place.seen)
}

/// `8 giờ`, `7 ngày`
fn lease_text(seconds: Option<u32>) -> String {
    match seconds.map(i64::from) {
        None => tr("Không cho biết", "Not told").into(),
        Some(s) if s >= i64::from(u32::MAX) => tr("Mãi mãi", "For ever").into(),
        Some(s) if s >= DAY && s % DAY == 0 => {
            count((s / DAY) as usize, "ngày", "day", "days")
        }
        Some(s) => how_long(s),
    }
}

fn list(all: &[Ipv4Addr]) -> String {
    all.iter().map(|ip| ip.to_string()).collect::<Vec<_>>().join(", ")
}

/// What to do about a server that does not belong here.
pub fn steps(name: &str, place: Option<(String, String)>, right: &str) -> Vec<(String, String)> {
    let find = match place {
        Some((switch, port)) => trf!(
            "Đi theo cổng {} của {}. Thường là router Wi-Fi ai đó mang tới cắm thêm.",
            "Follow port {} of {}. It is often a Wi-Fi router that somebody brought.",
            port,
            switch
        ),
        None => trf!(
            "Chưa biết {} cắm ở đâu. Đọc switch ở màn Hạ tầng rồi xem lại. Thường là router Wi-Fi \
             ai đó mang tới cắm thêm.",
            "It is not known where {} is plugged in. Read the switches on the Network screen. It \
             is often a Wi-Fi router that somebody brought.",
            name
        ),
    };
    vec![
        (tr("Tìm thiết bị", "Find the device").into(), find),
        (
            tr(
                "Tắt DHCP hoặc chuyển sang chế độ Access Point",
                "Turn off DHCP, or make it an access point",
            )
            .into(),
            tr(
                "TP-Link: mục Advanced, Operation Mode, Access Point. Dây mạng cắm vào cổng LAN.",
                "TP-Link: Advanced, Operation Mode, Access Point. The cable goes into a LAN port.",
            )
            .into(),
        ),
        (
            tr("Không cần nữa thì rút ra", "Unplug it when nobody needs it").into(),
            tr(
                "Các máy đã nhận sai địa chỉ sẽ tự đúng lại sau khi cắm lại dây mạng.",
                "Devices with a wrong address get a right one after their cable was unplugged.",
            )
            .into(),
        ),
        (
            tr("Bấm Tìm lại", "Search again").into(),
            trf!("Chỉ còn {} trả lời là xong.", "It is done when only {} answers.", right),
        ),
    ]
}

/// How the app finds them.
fn how(ui: &mut Ui) {
    let p = pal();
    let texts = [
        tr(
            "Gửi một câu hỏi “ai cấp địa chỉ?” tới cả mạng rồi ghi lại câu trả lời. Phần mềm không \
             nhận địa chỉ nào và không đổi gì trên máy này.",
            "It asks the whole network “who hands out addresses?” and writes down the answers. It \
             takes no address and changes nothing on this computer.",
        ),
        tr(
            "Chỉ thấy máy ở cùng VLAN với máy này. Lần đầu, tường lửa của Windows có thể hỏi bạn.",
            "Only servers in the same VLAN are seen. The firewall of Windows may ask you the first \
             time.",
        ),
    ];
    ui.spacing_mut().item_spacing.y = 8.0;
    for text in texts {
        theme::label(ui, text, theme::regular(13.0), p.text2);
    }
}

impl App {
    /// Asks who hands out addresses here.
    pub fn search_servers(&mut self) {
        if self.searching.is_some() {
            return;
        }
        let Some(site) = self.site().cloned() else { return };
        self.tools_ui.found = None;
        let id = site.id;
        let stop = self.worker.search_servers(site);
        self.searching = Some(Searching { site: id, stop, started: Instant::now() });
    }

    /// The end of a search.
    pub fn servers_news(&mut self, site: i64, found: Result<Found, Refusal>) {
        self.searching = self.searching.take().filter(|s| s.site != site);
        if site == self.settings.site {
            self.tools_ui.found = Some(found);
        }
    }

    pub fn stop_search(&mut self) {
        if let Some(search) = self.searching.take() {
            search.stop.stop();
        }
    }

    pub(super) fn servers_page(&mut self, ui: &mut Ui, mut rest: Rect) {
        let rating = self.data.rating.clone();
        let infra = self.data.infra.clone();
        let Some(site) = self.site().cloned() else { return };
        self.servers_banner(ui, &mut rest);
        let servers = rating.answered(&site);
        if rating.line.searched.is_none() {
            let card = theme::card_at(ui.painter(), rest);
            let look = (icons::TAG, theme::Tile::Teal.colors());
            let texts = (
                tr("Ai đang cấp địa chỉ IP?", "Who hands out addresses?"),
                tr(
                    "Mỗi mạng chỉ nên có một máy cấp địa chỉ. Một router Wi-Fi cắm thêm cũng có \
                     thể tự cấp, làm một số máy mất mạng lúc có lúc không. Phần mềm hỏi trong \
                     10 giây và không nhận địa chỉ nào.",
                    "A network needs exactly one server that hands out addresses. A Wi-Fi router \
                     that somebody added may do it too, and then some devices lose the network now \
                     and then. The app asks for 10 seconds and takes no address.",
                ),
            );
            let button = theme::button(Kind::Primary, tr("Tìm", "Search")).icon(icons::SEARCH);
            let button = self.searching.is_none().then_some(button);
            if empty(ui, card, Some(look), texts, button) {
                self.search_servers();
            }
            return;
        }
        let strange = servers.iter().find(|(_, stand)| *stand == Stand::Stranger);
        let strange = strange.map(|(s, _)| (*s).clone());
        let (mut show, mut allow, mut range) = (None, None, false);
        theme::page(ui, rest, "servers", |ui| {
            ui.spacing_mut().item_spacing.y = 16.0;
            let rows = servers.len().max(1) as f32;
            let height = 46.0 + theme::HEAD_H + rows * ROW_H + theme::TABLE_FOOT + 3.0;
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let inner = theme::card_at(ui.painter(), rect);
            let time = rating.line.searched.unwrap_or(0);
            let about = trf!("Hỏi {}, chờ 10 giây", "Asked {}, for 10 seconds", asked(time));
            let title = tr("Các máy đã trả lời", "Who answered");
            let (_, body) = card_head(ui, inner, title, &about);
            table(ui, body, &infra, &servers);

            let low = if strange.is_some() { 372.0 } else { 236.0 };
            let size = vec2(ui.available_width(), low);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let x = rect.left() + (rect.width() * 0.56).round();
            let (left, column) = rect.split_left_right_at_x(x);
            let left = theme::card_at(ui.painter(), left.with_max_x(x - 16.0));
            let about_how = tr("Phần mềm tìm thế nào", "How the app finds them");
            let room = match &strange {
                Some(server) => {
                    let ip = server.offer.server;
                    let device = infra.known.iter().find(|k| k.ip == ip).map(|k| k.id);
                    let place = device.and_then(|d| port_of(&infra, d));
                    let name = name_of(&infra, ip);
                    let title = trf!("Xử lý {}", "What to do about {}", name);
                    let (_, body) = card_head(ui, left, &title, "");
                    let (body, bar) = body.split_top_bottom_at_y(body.bottom() - 58.0);
                    let words = place.map(|at| (infra.device_name(at.0), infra.port_short(at)));
                    let right = site.gateway_ip.map(|g| name_of(&infra, g));
                    let right = right.unwrap_or_else(|| "gateway".into());
                    theme::page(ui, body.shrink2(vec2(18.0, 12.0)), "stranger", |ui| {
                        numbered(ui, &steps(&name, words, &right));
                    });
                    theme::at(ui, bar.shrink2(vec2(18.0, 12.0)), |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let label = tr("Xem trên switch", "Show at the switch");
                            let button = theme::button(Kind::Soft, label).icon(icons::SOCKET);
                            if place.is_some() && ui.add(button).clicked() {
                                show = place.map(|(gear, port)| {
                                    Then::Infra(infra::View::Switch(gear, Some(port)))
                                });
                            }
                            let label = tr("Xem thiết bị", "Show the device");
                            let button = theme::button(Kind::Secondary, label);
                            if device.is_some() && ui.add(button).clicked() {
                                show = device.map(Then::Show);
                            }
                            let label = tr("Đây là máy của tôi", "This one is mine");
                            if ui.add(theme::button(Kind::Secondary, label)).clicked() {
                                allow = Some(ip);
                            }
                        });
                    });
                    let (top, below) = column.split_top_bottom_at_y(column.top() + 166.0);
                    let below = below.with_min_y(below.top() + 16.0);
                    let below = theme::card_at(ui.painter(), below);
                    let (_, body) = card_head(ui, below, about_how, "");
                    theme::at(ui, body.shrink2(vec2(18.0, 14.0)), how);
                    top
                }
                None => {
                    let (_, body) = card_head(ui, left, about_how, "");
                    theme::at(ui, body.shrink2(vec2(18.0, 14.0)), how);
                    column
                }
            };
            let room = theme::card_at(ui.painter(), room);
            let (head, body) = card_head(ui, room, tr("Dải đang cấp", "The range"), "");
            theme::at_right(ui, head, |ui| {
                let label = tr("Sửa dải", "Change");
                range = ui.add(theme::button(Kind::Soft, label).icon(icons::EDIT)).clicked();
            });
            theme::at(ui, body.shrink2(vec2(18.0, 14.0)), |ui| {
                range_room(ui, rating.line.range, rating.used);
            });
        });
        if let Some(then) = show {
            self.attempt(then);
        }
        if let Some(server) = allow {
            self.dialog = Some(Dialog::AllowServer { server, note: String::new() });
        }
        if range {
            let text = rating.line.range.map(|(a, b)| format!("{a} - {b}")).unwrap_or_default();
            self.dialog = Some(Dialog::AddressRange { text });
        }
    }

    fn servers_banner(&mut self, ui: &mut Ui, rest: &mut Rect) {
        let p = pal();
        let rating = self.data.rating.clone();
        let infra = self.data.infra.clone();
        if let Some(search) = &self.searching {
            ui.ctx().request_repaint_after(Duration::from_millis(500));
            let left = 10u64.saturating_sub(search.started.elapsed().as_secs());
            let title = tr("Đang hỏi cả mạng", "Asking the whole network");
            let text = match left {
                0 => tr("Sắp xong.", "Nearly done.").to_string(),
                n => trf!("Còn khoảng {} giây.", "About {} seconds left.", n),
            };
            let button = theme::button(Kind::Secondary, tr("Dừng", "Stop")).icon(icons::STOP);
            let look = (icons::TAG, (p.accent_soft, p.accent_dark));
            if banner_box(ui, rest, look, (title, &text), Some(button)) {
                self.stop_search();
            }
            return;
        }
        let bad = |icon: Icon| (icon, Tone::Bad.colors());
        match &self.tools_ui.found {
            Some(Err(refusal)) => {
                let title = tr("Chưa tìm được", "Nothing was searched");
                let texts = (title, refusal_text(*refusal));
                banner_box(ui, rest, (icons::PLACE, Tone::Warning.colors()), texts, None);
                return;
            }
            Some(Ok(found)) if found.blocked => {
                let texts = (
                    tr("Windows đang chặn câu trả lời", "Windows keeps the answers away"),
                    tr(
                        "Cho BS IP Scanner nhận kết nối ở mạng riêng rồi tìm lại.",
                        "Let BS IP Scanner receive connections in private networks, then search \
                         again.",
                    ),
                );
                let button = theme::button(Kind::Secondary, tr("Xem cách làm", "Show me how"));
                let look = (icons::SHIELD, Tone::Warning.colors());
                if banner_box(ui, rest, look, texts, Some(button)) {
                    self.dialog = Some(Dialog::Firewall);
                }
                return;
            }
            _ => {}
        }
        let Some(site) = self.site() else { return };
        let Some(searched) = rating.line.searched else { return };
        let servers = rating.answered(site);
        let strange: Vec<&Server> =
            servers.iter().filter(|(_, s)| *s == Stand::Stranger).map(|(s, _)| *s).collect();
        if let Some(first) = strange.first() {
            let name = name_of(&infra, first.offer.server);
            let title = trf!(
                "Có {} máy đang cấp địa chỉ, trong đó {} máy lạ",
                "{} servers hand out addresses, {} of them do not belong here",
                servers.len(),
                strange.len()
            );
            let text = match first.offer.gateway {
                Some(gateway) if Some(gateway) != site.gateway_ip => trf!(
                    "{} đưa ra gateway {} không có trong mạng này. Máy nào nhận địa chỉ từ đó sẽ \
                     mất mạng.",
                    "{} offers the gateway {}, which is not in this network. Whoever gets an \
                     address there loses the network.",
                    name,
                    gateway
                ),
                _ => trf!(
                    "{} cũng cấp địa chỉ. Hai máy cùng cấp dễ đưa ra địa chỉ trùng nhau.",
                    "{} hands out addresses too. Two servers may give the same one twice.",
                    name
                ),
            };
            banner_box(ui, rest, bad(icons::WARNING), (&title, &text), None);
            return;
        }
        if servers.is_empty() {
            let texts = (
                tr("Không máy nào trả lời", "Nobody answered"),
                tr(
                    "Có thể mạng này dùng địa chỉ cố định, hoặc máy cấp địa chỉ ở VLAN khác.",
                    "This network may use fixed addresses, or the server is in another VLAN.",
                ),
            );
            banner_box(ui, rest, (icons::TAG, Tone::Neutral.colors()), texts, None);
            return;
        }
        // One that was there in the last days and is gone now.
        let gone = |s: &&Server| !s.allowed && s.last < searched && searched - s.last < 7 * DAY;
        if let Some(gone) = rating.servers.iter().find(gone) {
            let names: Vec<String> =
                servers.iter().map(|(s, _)| name_of(&infra, s.offer.server)).collect();
            let title =
                trf!("Chỉ còn {} cấp địa chỉ", "Only {} is left", crate::words::list(&names));
            let gone = name_of(&infra, gone.offer.server);
            let text = trf!("{} đã thôi cấp.", "{} has stopped.", gone);
            let judged = rating.last().is_some_and(|a| a.time < searched);
            let button =
                theme::button(Kind::Secondary, tr("Đánh giá lại", "Assess again"));
            let look = (icons::CHECK, Tone::Good.colors());
            if banner_box(ui, rest, look, (&title, &text), judged.then_some(button)) {
                self.attempt(Then::Go(Screen::Assess));
            }
        }
    }
}

/// `lúc 15:02 hôm nay`
pub fn asked(time: i64) -> String {
    let day = when(time, now());
    match day.strip_prefix(tr("Hôm nay ", "Today ")) {
        Some(_) => trf!("lúc {} hôm nay", "at {} today", clock(time)),
        None => day.to_lowercase(),
    }
}

fn table(ui: &mut Ui, body: Rect, infra: &Infra, servers: &[(&Server, Stand)]) {
    let p = pal();
    if servers.is_empty() {
        let at = body.left_top() + vec2(18.0, 30.0);
        let text = tr("Không máy nào trả lời.", "Nobody answered.");
        theme::text(ui.painter(), at, body.width() - 36.0, text, theme::regular(13.0), p.text2);
        return;
    }
    let narrow = body.width() < 1000.0;
    let col = |title, min, share| Column { title, min, share };
    let mut columns = vec![
        col(tr("Máy cấp", "Server"), 128.0, 1.0),
        col(tr("Địa chỉ đưa ra", "It offers"), 112.0, 0.4),
        col("Gateway", 108.0, 0.4),
        col("DNS", if narrow { 100.0 } else { 150.0 }, 0.6),
        col(tr("Thời hạn", "Lease"), 66.0, 0.2),
        col(tr("Nơi cắm", "Place"), 130.0, 0.8),
        col(tr("Trạng thái", "State"), 92.0, 0.2),
    ];
    if narrow {
        columns.remove(5);
    }
    let body = body.with_max_y(body.bottom() - theme::TABLE_FOOT);
    let gateway = infra.site.gateway_ip;
    let _ = theme::table(
        ui,
        body,
        ("servers", &columns, servers.len(), ROW_H),
        |i| servers[i].0.offer.server,
        |_| false,
        |row, i| {
            let (server, stand) = servers[i];
            let offer = &server.offer;
            let device = infra.known.iter().find(|k| k.ip == offer.server).map(|k| k.id);
            let (at, room) = row.cell(0);
            let name = name_of(infra, offer.server);
            let ip = offer.server.to_string();
            let painter = row.ui.painter();
            if name == ip {
                theme::text(painter, at, room, &ip, theme::mono(12.5), p.text);
            } else {
                let up = at - vec2(0.0, 9.0);
                theme::text(painter, up, room, &name, theme::semi(13.0), p.text);
                let low = at + vec2(0.0, 9.0);
                theme::text(painter, low, room, &ip, theme::mono(12.0), p.text2);
            }
            let is_strange = stand == Stand::Stranger;
            // Red is only what cannot be right in this network.
            let near = |ip: Ipv4Addr| {
                gateway.is_none_or(|g| u32::from(g) >> 8 == u32::from(ip) >> 8)
            };
            let bad = |wrong: bool| -> Color32 {
                if wrong && is_strange { Tone::Bad.colors().1 } else { p.text }
            };
            let code = theme::mono(12.5);
            let address = offer.address.to_string();
            row.text(1, &address, code.clone(), bad(!near(offer.address)));
            let way = offer.gateway.map(|g| g.to_string());
            let way = way.unwrap_or_else(|| tr("Không có", "None").into());
            row.text(2, &way, code.clone(), bad(offer.gateway != gateway));
            row.text(3, &list(&offer.dns), code, bad(offer.dns.iter().any(|d| {
                d.is_private() && !near(*d)
            })));
            row.text(4, &lease_text(offer.lease), theme::regular(13.0), p.text);
            if !narrow {
                let place = device.and_then(|d| port_of(infra, d));
                let place = match place {
                    Some(at) => trf!(
                        "{}, cổng {}",
                        "{}, port {}",
                        infra.device_name(at.0),
                        infra.port_short(at)
                    ),
                    None => tr("Chưa biết", "Not known").into(),
                };
                row.text(5, &place, theme::regular(13.0), p.text2);
            }
            let (label, tone) = match (stand, server.allowed) {
                (Stand::Stranger, _) => (tr("Máy lạ", "Stranger"), Tone::Bad),
                (_, true) => (tr("Bạn cho phép", "Allowed"), Tone::Neutral),
                _ => (tr("Đúng máy", "Right"), Tone::Good),
            };
            row.badge(columns.len() - 1, label, tone);
        },
        |_, _| {},
    );
}

/// The range with its bar, or how to tell it.
fn range_room(ui: &mut Ui, range: Option<(Ipv4Addr, Ipv4Addr)>, used: Option<usize>) {
    let p = pal();
    ui.spacing_mut().item_spacing.y = 8.0;
    let Some((range, used)) = range.zip(used) else {
        let text = tr(
            "Chưa biết dải nào đang cấp. Phần mềm tự lấy từ hồ sơ khi hồ sơ mở, hoặc bạn nhập bằng \
             nút Sửa dải.",
            "The range is not known. The app takes it from the profile while that is open, or you \
             type it with the button Change.",
        );
        theme::label(ui, text, theme::regular(13.0), p.text2);
        return;
    };
    let text = trf!("{} đến {}", "{} to {}", range.0, range.1);
    theme::label(ui, &text, theme::mono(13.0), p.text);
    let all = size(range);
    let tight = is_tight(used, range);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let color = if tight { p.cell_unknown } else { p.cell_approved };
    bar(ui, rect, used as f32 / all.max(1) as f32, color);
    let left = all.saturating_sub(used);
    let text = match tight {
        true => trf!(
            "{} trên {} địa chỉ đã có máy dùng. Còn {} chỗ, nên nới dải hoặc giảm thời hạn.",
            "{} of {} addresses are used. {} are left, so make the range larger or the lease \
             shorter.",
            used,
            all,
            left
        ),
        false => trf!(
            "{} trên {} địa chỉ đã có máy dùng. Còn {} chỗ.",
            "{} of {} addresses are used. {} are left.",
            used,
            all,
            left
        ),
    };
    theme::label(ui, &text, theme::regular(13.0), p.text2);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leases_are_said_as_people_say_them() {
        assert_eq!(lease_text(Some(86_400)), "1 ngày");
        assert_eq!(lease_text(Some(8 * 3_600)), "8 giờ");
        assert_eq!(lease_text(Some(u32::MAX)), "Mãi mãi");
        assert_eq!(lease_text(None), "Không cho biết");
    }
}
