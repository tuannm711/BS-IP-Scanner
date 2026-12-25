//! The tool that finds the port where a device is connected, and the way there.

use super::{speed_text, View};
use crate::app::{App, Then};
use crate::i18n::{moment, now, tr};
use crate::infra::{short_port, Infra};
use crate::screens::about::kind_icon;
use crate::screens::tools::{card_title, input_line};
use crate::screens::{empty, line};
use crate::theme::{self, pal, Kind, Tone};
use crate::{icons, trf};
use bsip_core::infra::map::{End, Known, Node};
use eframe::egui::{pos2, vec2, Align2, Color32, CornerRadius, Rect, Sense, Ui};

/// So many devices are offered when several match.
const MANY: usize = 8;

#[derive(Default)]
pub struct Search {
    text: String,
    asked: String,
    chosen: Option<i64>,
}

impl Search {
    pub fn ask(&mut self, text: &str) {
        self.text = text.trim().into();
        self.asked = self.text.clone();
        self.chosen = None;
    }
}

/// Devices with this address, MAC address or name; else those whose name contains it.
fn matches<'a>(infra: &'a Infra, text: &str) -> Vec<&'a Known> {
    let text = text.trim().to_lowercase();
    if text.is_empty() {
        return vec![];
    }
    let mac = text.parse::<bsip_core::mac::Mac>().ok();
    let named = |k: &Known| infra.device_name(k.id).to_lowercase();
    let is_it = |k: &&Known| {
        k.ip.to_string() == text || mac.is_some() && k.mac == mac || named(k) == text
    };
    let exact: Vec<_> = infra.known.iter().filter(is_it).collect();
    if !exact.is_empty() {
        return exact;
    }
    infra.known.iter().filter(|k| named(k).contains(&text)).collect()
}

/// One device on the way: what it is, and where the way goes in and out.
#[derive(Debug, PartialEq)]
pub(in crate::screens) struct Stop {
    pub(in crate::screens) node: Node,
    enters: String,
    leaves: String,
}

fn label(infra: &Infra, end: &End) -> String {
    match (end.node, end.port) {
        (Node::Device(gear), Some(port)) => infra.port_short((gear, port)),
        _ => short_port(&end.label).to_string(),
    }
}

/// From the gateway to the device. The device itself comes last.
pub(in crate::screens) fn way(infra: &Infra, device: i64) -> Vec<Stop> {
    let own = Node::Device(device);
    let place = infra.map.places.get(&device);
    // The gateway is where the way begins, though a switch sees it too.
    let is_joined = infra.map.links.iter().any(|l| l.lower.node == own || l.upper.node == own);
    let Some(end) = is_joined.then_some(own).or(place.map(|p| p.at)) else { return vec![] };
    let links = infra.map.down_to(end);
    let first = links.first().map_or(end, |l| l.upper.node);
    let mut out = vec![Stop { node: first, enters: String::new(), leaves: String::new() }];
    for l in links {
        if let Some(before) = out.last_mut() {
            before.leaves = label(infra, &l.upper);
        }
        let enters = label(infra, &l.lower);
        out.push(Stop { node: l.lower.node, enters, leaves: String::new() });
    }
    if end != own {
        if let (Some(last), Some(place)) = (out.last_mut(), place) {
            last.leaves = match place.seen {
                Some(at) if Node::Device(at.0) == end => infra.port_short(at),
                None => short_port(&place.label).to_string(),
                _ => String::new(),
            };
        }
        out.push(Stop { node: own, enters: String::new(), leaves: String::new() });
    }
    out
}

/// `vào cổng 24, ra cổng 22`
fn ports(stop: &Stop) -> String {
    match (stop.enters.as_str(), stop.leaves.as_str()) {
        ("", "") => String::new(),
        ("", out) => trf!("ra cổng {}", "leaves at port {}", out),
        (into, "") => trf!("vào cổng {}", "enters at port {}", into),
        (into, out) => {
            trf!("vào cổng {}, ra cổng {}", "enters at port {}, leaves at port {}", into, out)
        }
    }
}

/// The headline of the answer and the line below it.
fn answer(infra: &Infra, k: &Known, way: &[Stop]) -> (String, String) {
    let name = infra.device_name(k.id);
    let before = way.len().checked_sub(2).map(|i| &way[i]);
    let title = match before {
        Some(Stop { node, leaves, .. }) if !leaves.is_empty() => trf!(
            "{} cắm ở cổng {} của {}",
            "{} is at port {} of {}",
            name,
            leaves,
            infra.name(*node)
        ),
        Some(stop) => trf!("{} nối qua {}", "{} is connected to {}", name, infra.name(stop.node)),
        None => trf!("{} là đầu của đường đi", "The way begins at {}", name),
    };
    let place = infra.map.places.get(&k.id);
    let mut facts = Vec::new();
    facts.extend(k.mac.map(|m| format!("MAC {m}")));
    // The speed of the port is that of an access point, not of what is behind it.
    let own = place.filter(|p| p.seen.is_some_and(|at| Node::Device(at.0) == p.at));
    let port = own.and_then(|p| infra.port(p.seen?)).filter(|p| p.up && p.speed > 0);
    facts.extend(port.map(|p| speed_text(p.speed)));
    facts.extend(place.and_then(|p| p.vlan).map(|v| format!("VLAN {v}")));
    if place.is_some_and(|p| !p.live) {
        facts.push(tr("lần đọc cuối không thấy", "not seen by the last reading").into());
    }
    (title, facts.join(", "))
}

impl App {
    pub(in crate::screens) fn find_place(&mut self, ui: &mut Ui, rest: Rect) {
        let p = pal();
        let infra = self.data.infra.clone();
        let size = vec2(rest.width().min(760.0), rest.height());
        let area = Rect::from_min_size(rest.min, size);
        let card = theme::card_at(ui.painter(), area);
        let mut inner = card.shrink2(vec2(20.0, 0.0)).with_min_y(card.top() + 16.0);
        let head = line(&mut inner, theme::CONTROL_H, 10.0);
        let title = tr("Tìm nơi cắm", "Find the port");
        let about = tr("Thiết bị đang ở cổng nào", "Where a device is connected");
        card_title(ui, head, title, about);
        if infra.is_empty() {
            let text = tr(
                "Phần mềm cần đọc switch qua SNMP để biết thiết bị cắm ở đâu.",
                "The app has to read the switches over SNMP to know where devices are.",
            );
            let icon = (icons::NETWORK, (p.accent_soft, p.accent));
            let title = tr("Chưa đọc switch nào", "No switch was read");
            let label = tr("Mở Hạ tầng", "Open Network");
            let button = theme::button(Kind::Primary, label);
            if empty(ui, card.with_min_y(inner.top()), Some(icon), (title, text), Some(button)) {
                self.attempt(Then::Infra(View::Map));
            }
            return;
        }
        let field = line(&mut inner, theme::CONTROL_H, 16.0);
        let button = theme::button(Kind::Primary, tr("Tìm", "Find")).icon(icons::SEARCH);
        let search = &mut self.tools_ui.search;
        let hint = tr("Tên máy, IP hoặc MAC", "Name, IP or MAC address");
        if input_line(ui, field, theme::input(&mut search.text, hint, 0.0), button) {
            let text = search.text.clone();
            search.ask(&text);
        }
        let found = matches(&infra, &search.asked);
        let one = match (&found[..], search.chosen) {
            ([one], _) => Some(*one),
            (all, Some(id)) => all.iter().find(|k| k.id == id).copied(),
            _ => None,
        };
        theme::at(ui, inner.with_max_y(card.bottom() - 14.0), |ui| {
            let area = eframe::egui::ScrollArea::vertical().id_salt("place");
            area.auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                match one {
                    Some(k) => show(ui, &infra, k),
                    None if search.asked.is_empty() => {}
                    None if found.is_empty() => {
                        let title = trf!("Không có “{}”", "There is no “{}”", search.asked);
                        let text = tr(
                            "Không thiết bị nào ở địa điểm này có tên, IP hay MAC như vậy.",
                            "No device of this site has such a name, IP or MAC address.",
                        );
                        told(ui, Tone::Warning, &title, text);
                    }
                    None => {
                        let text = trf!("{} thiết bị khớp", "{} devices match", found.len());
                        theme::label(ui, &text, theme::semi(12.5), p.text2);
                        ui.add_space(6.0);
                        for k in found.iter().take(MANY) {
                            let name = infra.device_name(k.id);
                            if row(ui, kind_icon(k.kind), &name, &k.ip.to_string(), true) {
                                search.chosen = Some(k.id);
                            }
                        }
                    }
                }
                ui.add_space(12.0);
                let last = infra.times().map(|(_, last)| moment(last, now()));
                let mut text = last.map_or(String::new(), |last| {
                    trf!("Theo lần đọc lúc {}. ", "As read at {}. ", last)
                });
                text += tr(
                    "Chỉ tìm được máy vừa gửi dữ liệu trong khoảng 5 phút. Switch quên MAC của \
                     máy im lặng.",
                    "Only devices that sent something in the last 5 minutes are found. A switch \
                     forgets the MAC address of a silent one.",
                );
                theme::label(ui, &text, theme::regular(12.0), p.text2);
            });
        });
    }
}

fn show(ui: &mut Ui, infra: &Infra, k: &Known) {
    let way = way(infra, k.id);
    if way.is_empty() {
        let title = trf!("Chưa thấy {}", "{} is not seen", infra.device_name(k.id));
        let text = tr(
            "Không switch nào thấy thiết bị này. Có thể nó đang tắt hoặc ở sau thiết bị chưa đọc.",
            "No switch sees this device. It may be off, or behind one that was not read.",
        );
        return told(ui, Tone::Warning, &title, text);
    }
    let (title, facts) = answer(infra, k, &way);
    told(ui, Tone::Good, &title, &facts);
    ui.add_space(16.0);
    let is_gateway = match way[0].node {
        Node::Device(id) => infra.ip(id).is_some() && infra.ip(id) == infra.site.gateway_ip,
        _ => false,
    };
    let title = match is_gateway {
        true => tr("Đường đi từ gateway", "The way from the gateway"),
        false => tr("Đường đi", "The way"),
    };
    theme::label(ui, title, theme::semi(12.5), pal().text2);
    ui.add_space(6.0);
    let last = way.len() - 1;
    for (i, stop) in way.iter().enumerate() {
        let device = match stop.node {
            Node::Device(id) => infra.known(id),
            _ => None,
        };
        let icon = match (stop.node, device) {
            (_, Some(k)) => kind_icon(k.kind),
            (Node::Hidden { .. }, _) => icons::UNKNOWN,
            _ => icons::SWITCH,
        };
        let text = match device {
            Some(k) if i == last => k.ip.to_string(),
            _ => ports(stop),
        };
        row(ui, icon, &infra.name(stop.node), &text, false);
    }
}

/// The answer in a coloured box.
fn told(ui: &mut Ui, tone: Tone, title: &str, text: &str) {
    let (bg, fg) = tone.colors();
    let width = ui.available_width();
    let room = width - 60.0;
    let lay = |text: &str, font| ui.painter().layout(text.into(), font, fg, room);
    let (title, text) = (lay(title, theme::semi(13.5)), lay(text, theme::regular(12.5)));
    let height = title.size().y + text.size().y + 3.0;
    let (rect, _) = ui.allocate_exact_size(vec2(width, height + 26.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), bg);
    let icon = if tone == Tone::Good { icons::SOCKET } else { icons::WARNING };
    theme::icon(painter, icon, rect.left_center() + vec2(23.0, 0.0), 18.0, fg);
    let at = Align2::LEFT_TOP.anchor_size(rect.min + vec2(44.0, 13.0), title.size()).min;
    let below = at + vec2(0.0, title.size().y + 3.0);
    painter.galley(at, title, Color32::PLACEHOLDER);
    painter.galley(below, text, Color32::PLACEHOLDER);
}

/// A device on a line of its own. True when it can be clicked and was.
fn row(ui: &mut Ui, icon: icons::Icon, name: &str, text: &str, clicks: bool) -> bool {
    let p = pal();
    let sense = if clicks { Sense::click() } else { Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), sense);
    let painter = ui.painter();
    if clicks && response.hovered() {
        painter.rect_filled(rect, CornerRadius::same(8), p.hover);
    }
    let at = rect.left_center();
    theme::icon(painter, icon, at + vec2(8.0, 0.0), 16.0, p.text2);
    theme::text(painter, at + vec2(28.0, 0.0), 150.0, name, theme::semi(13.5), p.text);
    let x = rect.left() + 190.0;
    let room = rect.right() - x;
    theme::text(painter, pos2(x, at.y), room, text, theme::regular(13.0), p.text2);
    clicks && response.on_hover_cursor(eframe::egui::CursorIcon::PointingHand).clicked()
}

#[cfg(all(test, debug_assertions))]
mod tests {
    use super::*;

    #[test]
    fn a_device_is_found_with_its_way() {
        let infra = super::super::drawing::tests::sample("find");
        let found = matches(&infra, " 192.168.1.142 ");
        assert_eq!(found.len(), 1);
        let steps = way(&infra, found[0].id);
        let texts: Vec<String> =
            steps.iter().map(|s| format!("{}: {}", infra.name(s.node), ports(s))).collect();
        let wanted = [
            "GW-VIGOR: ra cổng LAN1",
            "SW-TANG-1: vào cổng 24, ra cổng 22",
            "SW-KHO: vào cổng 9, ra cổng 4",
            "PC-KHO-02: ",
        ];
        assert_eq!(texts, wanted);
        let (title, facts) = answer(&infra, found[0], &steps);
        assert_eq!(title, "PC-KHO-02 cắm ở cổng 4 của SW-KHO");
        assert!(facts.ends_with("1 Gbps, VLAN 1") && facts.starts_with("MAC "), "{facts}");

        assert_eq!(matches(&infra, "pc-kho-02").len(), 1);
        let mac = found[0].mac.unwrap().to_string();
        assert_eq!(matches(&infra, &mac).len(), 1);
        assert!(matches(&infra, "pc-kho").len() > 1);
        assert!(matches(&infra, "").is_empty() && matches(&infra, "khong-co").is_empty());
        // A switch is on the way itself, and the gateway is where it begins.
        let switch = matches(&infra, "SW-KHO")[0];
        let steps = way(&infra, switch.id);
        assert_eq!(steps.len(), 3);
        assert_eq!(answer(&infra, switch, &steps).0, "SW-KHO cắm ở cổng 22 của SW-TANG-1");
        let gateway = matches(&infra, "192.168.1.1")[0];
        let steps = way(&infra, gateway.id);
        assert_eq!(answer(&infra, gateway, &steps).0, "GW-VIGOR là đầu của đường đi");
    }
}
