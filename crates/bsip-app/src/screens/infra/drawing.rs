//! Where everything of the map stands, and how it is painted: into the window, and onto paper.

use super::super::about::kind_icon;
use super::{Chosen, Shade};
use crate::i18n::tr;
use crate::icons::{self, Icon};
use crate::infra::Infra;
use crate::theme::{Pal, Tone};
use crate::trf;
use bsip_core::identify::Kind;
use bsip_core::infra::map::{How, Link, Node};
use bsip_core::infra::review::{Issue, Look};
use eframe::egui::{pos2, vec2, Color32, Pos2, Rect, Vec2};
use std::collections::HashSet;

pub const BOX: Vec2 = vec2(144.0, 54.0);
const GAP: f32 = 12.0;
/// From the top of one line of boxes to the next.
const LEVEL: f32 = 134.0;
/// The horizontal part of a line is so far below the upper box.
const BEND: f32 = 26.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Item {
    Internet,
    Node(Node),
    /// The devices that hang directly on this point.
    Direct(Node),
}

/// A line of the drawing. The link is None from the internet and to a group of devices.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub from: Item,
    pub to: Item,
    pub link: Option<usize>,
    points: Vec<Pos2>,
    /// The middle of the text on it.
    label: Pos2,
}

impl Line {
    /// The part that belongs to this line only, with some room around it.
    pub fn hot(&self) -> Rect {
        let last = self.points.len().saturating_sub(2);
        let end = Rect::from_points(&self.points[last..]).expand(7.0);
        end.union(Rect::from_center_size(self.label, vec2(64.0, 22.0)))
    }
}

impl Item {
    pub fn name(self, infra: &Infra) -> String {
        texts(infra, Shade::State, self).0
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Layout {
    pub boxes: Vec<(Item, Rect)>,
    pub lines: Vec<Line>,
    pub size: Vec2,
}

/// A branch of the tree while it is put together. Places are counted from the middle of its top.
struct Branch {
    boxes: Vec<(Item, f32, usize)>,
    /// The left and the right end on every level.
    edges: Vec<(f32, f32)>,
}

impl Branch {
    fn leaf(item: Item) -> Self {
        Self { boxes: vec![(item, 0.0, 0)], edges: vec![(-BOX.x / 2.0, BOX.x / 2.0)] }
    }

    /// Puts the branches beside each other, as near as their boxes allow, and `item` above them.
    fn over(item: Item, below: Vec<Branch>) -> Self {
        let mut all: Vec<(Branch, f32)> = vec![];
        let mut right: Vec<f32> = vec![];
        for branch in below {
            let shift = branch.edges.iter().zip(&right).map(|((l, _), r)| r + GAP - l);
            let shift = shift.fold(f32::MIN, f32::max);
            let shift = if all.is_empty() { 0.0 } else { shift };
            for (level, (_, r)) in branch.edges.iter().enumerate() {
                match right.get_mut(level) {
                    Some(edge) => *edge = r + shift,
                    None => right.push(r + shift),
                }
            }
            all.push((branch, shift));
        }
        let mut out = Branch::leaf(item);
        let Some((_, last)) = all.last() else { return out };
        let middle = last / 2.0;
        for (branch, shift) in all {
            let shift = shift - middle;
            let boxes = branch.boxes.into_iter();
            out.boxes.extend(boxes.map(|(item, x, level)| (item, x + shift, level + 1)));
            for (level, (l, r)) in branch.edges.into_iter().enumerate() {
                match out.edges.get_mut(level + 1) {
                    Some(edge) => *edge = (edge.0.min(l + shift), edge.1.max(r + shift)),
                    None => out.edges.push((l + shift, r + shift)),
                }
            }
        }
        out
    }
}

struct Tree<'a> {
    infra: &'a Infra,
    seen: HashSet<Node>,
    /// The lines of the tree: from, to, link.
    lines: Vec<(Item, Item, Option<usize>)>,
}

impl Tree<'_> {
    fn branch(&mut self, node: Node) -> Branch {
        self.seen.insert(node);
        let map = &self.infra.map;
        let mut below: Vec<(usize, Node)> = vec![];
        for (i, link) in map.links.iter().enumerate() {
            let next = match node {
                n if link.upper.node == n => link.lower.node,
                n if link.lower.node == n => link.upper.node,
                _ => continue,
            };
            if self.seen.insert(next) {
                below.push((i, next));
            }
        }
        let mut branches = vec![];
        for (link, next) in below {
            self.lines.push((Item::Node(node), Item::Node(next), Some(link)));
            branches.push(self.branch(next));
        }
        // The wide ones first, so that small ones can stand above their edges.
        branches.sort_by_key(|b| std::cmp::Reverse(b.boxes.len()));
        if has_group(self.infra, node) {
            self.lines.push((Item::Node(node), Item::Direct(node), None));
            branches.insert(0, Branch::leaf(Item::Direct(node)));
        }
        Branch::over(Item::Node(node), branches)
    }
}

/// Does a point have devices that are drawn as a box of their own? Those at an access point or at
/// an unknown switch are told in its own box.
fn has_group(infra: &Infra, node: Node) -> bool {
    let is_wireless = match node {
        Node::Device(id) => infra.known(id).and_then(|k| k.kind) == Some(Kind::AccessPoint),
        Node::Hidden { .. } => true,
        Node::Box(_) => false,
    };
    !is_wireless && infra.map.on(node).next().is_some()
}

pub fn layout(infra: &Infra) -> Layout {
    let mut tree = Tree { infra, seen: HashSet::new(), lines: vec![] };
    let mut out = Layout::default();
    let mut left = 0.0;
    let gateway = infra.site.gateway_ip;
    for root in &infra.map.roots {
        if tree.seen.contains(root) {
            continue;
        }
        let mut branch = tree.branch(*root);
        let is_gateway = matches!(root, Node::Device(id) if infra.ip(*id) == gateway);
        if is_gateway && gateway.is_some() {
            branch = Branch::over(Item::Internet, vec![branch]);
            tree.lines.push((Item::Internet, Item::Node(*root), None));
        }
        let min = branch.edges.iter().map(|e| e.0).fold(f32::MAX, f32::min);
        let max = branch.edges.iter().map(|e| e.1).fold(f32::MIN, f32::max);
        for (item, x, level) in branch.boxes {
            let middle = pos2(left + x - min, level as f32 * LEVEL + BOX.y / 2.0);
            out.boxes.push((item, Rect::from_center_size(middle, BOX)));
            out.size.y = out.size.y.max(middle.y + BOX.y / 2.0);
        }
        out.size.x = left + max - min;
        left = out.size.x + 3.0 * GAP;
    }
    let place = |item: Item| out.boxes.iter().find(|(i, _)| *i == item).map(|(_, r)| *r);
    let mut lines: Vec<Line> = vec![];
    for (from, to, link) in &tree.lines {
        let (Some(a), Some(b)) = (place(*from), place(*to)) else { continue };
        let (start, end) = (a.center_bottom(), b.center_top());
        let label = pos2(end.x, (start.y + BEND + end.y) / 2.0);
        let points = bent(start, end);
        lines.push(Line { from: *from, to: *to, link: *link, points, label });
    }
    // What closes a ring goes below the boxes from one to the other.
    for (i, link) in infra.map.links.iter().enumerate() {
        if lines.iter().any(|l| l.link == Some(i)) {
            continue;
        }
        let (from, to) = (Item::Node(link.upper.node), Item::Node(link.lower.node));
        let (Some(a), Some(b)) = (place(from), place(to)) else { continue };
        let side = if a.center().x < b.center().x { 1.0 } else { -1.0 };
        let (start, end) = (
            a.center_bottom() + vec2(24.0 * side, 0.0),
            b.center_bottom() - vec2(24.0 * side, 0.0),
        );
        let low = start.y.max(end.y) + 14.0;
        let points = vec![start, pos2(start.x, low), pos2(end.x, low), end];
        let label = pos2((start.x + end.x) / 2.0, low);
        lines.push(Line { from, to, link: Some(i), points, label });
        out.size.y = out.size.y.max(low + 12.0);
    }
    out.lines = lines;
    out
}

/// Down, to the side and down again, with round corners.
fn bent(start: Pos2, end: Pos2) -> Vec<Pos2> {
    let across = end.x - start.x;
    if across.abs() < 1.0 {
        return vec![start, end];
    }
    let y = start.y + BEND;
    let r = 8.0_f32.min(across.abs() / 2.0);
    let side = across.signum();
    let mut points = vec![start];
    let quarter = |i: u8| f32::from(i) / 4.0 * std::f32::consts::FRAC_PI_2;
    for i in 0..=4 {
        let a = quarter(i);
        points.push(pos2(start.x + side * r * (1.0 - a.cos()), y - r + r * a.sin()));
    }
    for i in 0..=4 {
        let a = quarter(i);
        points.push(pos2(end.x - side * r * (1.0 - a.sin()), y + r - r * a.cos()));
    }
    points.push(end);
    points
}

/// The edge of a round rectangle, for lines with gaps.
pub fn outline(rect: Rect, r: f32) -> Vec<Pos2> {
    let corners = [
        (pos2(rect.right() - r, rect.top() + r), -90.0_f32),
        (pos2(rect.right() - r, rect.bottom() - r), 0.0),
        (pos2(rect.left() + r, rect.bottom() - r), 90.0),
        (pos2(rect.left() + r, rect.top() + r), 180.0),
    ];
    let mut points: Vec<Pos2> = corners
        .into_iter()
        .flat_map(|(middle, start)| {
            (0..=4).map(move |i| {
                let a = (start + 22.5 * i as f32).to_radians();
                middle + r * vec2(a.cos(), a.sin())
            })
        })
        .collect();
    points.extend(points.first().copied());
    points
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Face {
    Plain,
    Semi,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dash {
    None,
    Dashed,
    Dotted,
}

impl Dash {
    /// The length of a part and of the gap behind it.
    pub fn parts(self) -> Option<(f32, f32)> {
        match self {
            Dash::None => None,
            Dash::Dashed => Some((6.0, 5.0)),
            Dash::Dotted => Some((2.0, 4.0)),
        }
    }
}

/// Something the map can be painted on. All places are those of the [`Layout`].
pub trait Canvas {
    fn line(&mut self, points: &[Pos2], width: f32, color: Color32, dash: Dash);
    fn area(&mut self, rect: Rect, round: f32, fill: Color32, edge: (f32, Color32), dash: Dash);
    fn dot(&mut self, at: Pos2, radius: f32, color: Color32);
    /// One line from its left middle, cut when it is wider than `room`.
    fn text(&mut self, at: Pos2, room: f32, text: &str, face: Face, size: f32, color: Color32);
    fn width(&self, text: &str, face: Face, size: f32) -> f32;
    fn icon(&mut self, icon: Icon, at: Pos2, size: f32, color: Color32);
}

/// How a line looks and why.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mood {
    Usual,
    /// It belongs to what is looked for, such as a VLAN.
    Marked,
    Flawed,
    /// Not of interest now.
    Pale,
}

/// Does this link need a look?
pub fn is_flawed(infra: &Infra, link: &Link) -> bool {
    [&link.upper, &link.lower].into_iter().any(|end| match (end.node, end.port) {
        (Node::Device(gear), Some(port)) => infra.look((gear, port)) == Look::Flawed,
        _ => false,
    })
}

/// The slowest speed that one of the ends tells.
pub fn speed_of(infra: &Infra, link: &Link) -> Option<u32> {
    let speed = |end: &bsip_core::infra::map::End| {
        let Node::Device(gear) = end.node else { return None };
        infra.port((gear, end.port?)).map(|p| p.speed).filter(|s| *s > 0)
    };
    [&link.upper, &link.lower].into_iter().filter_map(speed).min()
}

pub fn mood(infra: &Infra, shade: Shade, line: &Line) -> Mood {
    let link = line.link.and_then(|i| infra.map.links.get(i));
    match (shade, link) {
        (Shade::State, Some(link)) if is_flawed(infra, link) => Mood::Flawed,
        (Shade::State, _) => Mood::Usual,
        (Shade::Speed, None) => Mood::Pale,
        (Shade::Speed, Some(link)) => match speed_of(infra, link) {
            None => Mood::Pale,
            Some(..1_000) => Mood::Flawed,
            Some(1_000) => Mood::Usual,
            Some(_) => Mood::Marked,
        },
        (Shade::Vlan(vlan), None) => match line.to {
            Item::Direct(node) if in_vlan(infra, node, vlan) > 0 => Mood::Marked,
            _ => Mood::Pale,
        },
        (Shade::Vlan(vlan), Some(link)) => {
            let ends = [&link.upper, &link.lower];
            let at = |i: usize| match (ends[i].node, ends[i].port) {
                (Node::Device(gear), Some(port)) => Some((gear, port)),
                _ => None,
            };
            let here = [at(0), at(1)];
            let is_cut = |i: &Issue| {
                matches!(i, Issue::Cut { vlan: v, has, lacks } if *v == vlan
                    && here.contains(&Some(*has)) && here.contains(&Some(*lacks)))
            };
            let carries = |at| infra.port(at).is_some_and(|p| p.carries(vlan));
            match () {
                () if infra.issues.iter().any(is_cut) => Mood::Flawed,
                () if here.into_iter().flatten().any(carries) => Mood::Marked,
                () => Mood::Pale,
            }
        }
    }
}

/// So many devices on a point are in a VLAN.
fn in_vlan(infra: &Infra, node: Node, vlan: u16) -> usize {
    infra.map.on(node).filter(|(_, place)| place.vlan == Some(vlan)).count()
}

/// Name, the line below it, the picture, and whether it answers; None when nobody knows.
fn texts(infra: &Infra, shade: Shade, item: Item) -> (String, String, Icon, Option<bool>) {
    let direct = |node| infra.map.on(node).count();
    match item {
        Item::Internet => ("Internet".into(), String::new(), icons::GLOBE, None),
        Item::Direct(node) => {
            let count = direct(node);
            let title = match count {
                1 => tr("1 thiết bị", "1 device").to_string(),
                n => trf!("{} thiết bị", "{} devices", n),
            };
            let by_hand = infra.map.on(node).all(|(_, place)| place.how == How::Hand);
            let below = match shade {
                Shade::Vlan(v) => {
                    trf!("{} ở VLAN {}", "{} in VLAN {}", in_vlan(infra, node, v), v)
                }
                _ if by_hand => tr("bạn ghi", "written by you").into(),
                _ => tr("cắm thẳng", "connected directly").into(),
            };
            (title, below, icons::DEVICES, None)
        }
        Item::Node(node @ Node::Device(id)) => {
            let known = infra.known(id);
            let kind = known.and_then(|k| k.kind);
            let below = match (kind, direct(node)) {
                (Some(Kind::AccessPoint), n @ 1..) => {
                    trf!("{} máy Wi-Fi", "{} on Wi-Fi", n)
                }
                _ => known.map(|k| k.ip.to_string()).unwrap_or_default(),
            };
            (infra.name(node), below, kind_icon(kind), known.map(|k| k.online))
        }
        Item::Node(node @ Node::Hidden { .. }) => {
            let hidden = infra.map.hidden.iter().find(|h| {
                Node::Hidden { gear: h.gear, port: h.port } == node
            });
            let count = hidden.map_or(0, |h| h.devices.len() + h.strangers);
            let below = trf!("{} thiết bị", "{} devices", count);
            (infra.name(node), below, icons::UNKNOWN, None)
        }
        Item::Node(node @ Node::Box(_)) => {
            let below = tr("không có IP, bạn ghi", "no IP, written by you").to_string();
            (infra.name(node), below, icons::SWITCH, None)
        }
    }
}

fn has_ports(kind: Option<Kind>) -> bool {
    matches!(kind, None | Some(Kind::Router | Kind::Switch | Kind::Firewall))
}

/// The short names of the ports at both ends: `23 – 24`.
pub fn ports_text(infra: &Infra, link: &Link) -> String {
    let name = |end: &bsip_core::infra::map::End| match (end.node, end.port) {
        (Node::Device(gear), Some(port)) if infra.port((gear, port)).is_some() => {
            infra.port_short((gear, port))
        }
        // The only socket of an access point says nothing.
        (Node::Device(id), _) if !has_ports(infra.known(id).and_then(|k| k.kind)) => String::new(),
        _ => crate::infra::short_port(&end.label).to_string(),
    };
    let both = [name(&link.upper), name(&link.lower)];
    both.into_iter().filter(|n| !n.is_empty()).collect::<Vec<_>>().join(" – ")
}

fn is_chosen(line: &Line, infra: &Infra, chosen: Option<Chosen>) -> bool {
    match (chosen, line.link.and_then(|i| infra.map.links.get(i))) {
        (Some(Chosen::Line(a, b)), Some(l)) => l.upper.node == a && l.lower.node == b,
        _ => false,
    }
}

pub fn draw(
    canvas: &mut dyn Canvas,
    infra: &Infra,
    layout: &Layout,
    p: &Pal,
    (shade, chosen): (Shade, Option<Chosen>),
) {
    let warm = Tone::Warning.colors_of(p);
    let usual = p.border_strong.lerp_to_gamma(p.text3, 0.35);
    let mut lines: Vec<(&Line, Mood)> =
        layout.lines.iter().map(|l| (l, mood(infra, shade, l))).collect();
    // What matters is painted over the rest.
    lines.sort_by_key(|(l, mood)| (is_chosen(l, infra, chosen), *mood == Mood::Flawed));
    for (line, mood) in &lines {
        let link = line.link.and_then(|i| infra.map.links.get(i));
        let how = match (link, line.to) {
            (Some(link), _) => link.how,
            (None, Item::Direct(node)) => {
                let mut all = infra.map.on(node).map(|(_, place)| place.how);
                if all.all(|h| h == How::Hand) { How::Hand } else { How::Told }
            }
            _ => How::Told,
        };
        let dash = match how {
            How::Told => Dash::None,
            How::Inferred => Dash::Dashed,
            How::Hand => Dash::Dotted,
        };
        let (width, color): (f32, _) = match mood {
            Mood::Usual => (1.6, usual),
            Mood::Marked => (2.4, p.accent),
            Mood::Flawed => (2.6, p.cell_unknown),
            Mood::Pale => (1.4, p.border),
        };
        let on = is_chosen(line, infra, chosen);
        let color = if on && *mood != Mood::Flawed { p.accent } else { color };
        canvas.line(&line.points, if on { width.max(2.6) } else { width }, color, dash);
    }
    for (line, mood) in &lines {
        let Some(link) = line.link.and_then(|i| infra.map.links.get(i)) else { continue };
        let text = match shade {
            Shade::Speed => speed_of(infra, link).map(super::speed_text).unwrap_or_default(),
            _ => ports_text(infra, link),
        };
        if text.is_empty() {
            continue;
        }
        let flawed = *mood == Mood::Flawed;
        let on = is_chosen(line, infra, chosen);
        let (fill, edge, color) = match (flawed, on) {
            (true, _) => (warm.0, p.cell_unknown, warm.1),
            (false, true) => (p.accent_soft, p.accent, p.accent_dark),
            _ => (p.surface, p.border, p.text2),
        };
        let icon = if flawed { 16.0 } else { 0.0 };
        let width = canvas.width(&text, Face::Code, 11.0) + icon + 16.0;
        let pill = Rect::from_center_size(line.label, vec2(width.max(22.0), 20.0));
        canvas.area(pill, 10.0, fill, (1.0, edge), Dash::None);
        let mut at = pos2(pill.center().x - (width - 16.0) / 2.0, pill.center().y);
        if flawed {
            canvas.icon(icons::WARNING, at + vec2(6.0, 0.0), 12.0, color);
            at.x += icon;
        }
        canvas.text(at, width, &text, Face::Code, 11.0, color);
    }
    for (item, rect) in &layout.boxes {
        let (name, below, icon, online) = texts(infra, shade, *item);
        let on = match (chosen, item) {
            (Some(Chosen::Node(a)), Item::Node(b)) => a == *b,
            (Some(Chosen::Direct(a)), Item::Direct(b)) => a == *b,
            _ => false,
        };
        let guess = matches!(item, Item::Node(Node::Hidden { .. }));
        let by_hand = matches!(item, Item::Node(Node::Box(_)));
        let (fill, edge) = match (on, guess) {
            (true, _) => (p.accent_soft, (1.6, p.accent)),
            (false, true) => (p.subtle, (1.0, p.border_strong)),
            _ => (p.surface, (1.0, p.border_strong.lerp_to_gamma(p.border, 0.4))),
        };
        let dash = match () {
            () if guess => Dash::Dashed,
            () if by_hand => Dash::Dotted,
            () => Dash::None,
        };
        canvas.area(*rect, 10.0, fill, edge, dash);
        let middle = rect.left_center();
        canvas.icon(icon, middle + vec2(19.0, 0.0), 16.0, p.text2);
        let at = middle + vec2(34.0, 0.0);
        let room = rect.width() - 34.0 - if online.is_some() { 24.0 } else { 8.0 };
        let shift = if below.is_empty() { 0.0 } else { 8.5 };
        canvas.text(at - vec2(0.0, shift), room, &name, Face::Semi, 12.5, p.text);
        let is_ip = matches!(item, Item::Node(Node::Device(_))) && below.contains('.');
        let face = if is_ip { Face::Code } else { Face::Plain };
        canvas.text(at + vec2(0.0, shift), room, &below, face, 11.5, p.text2);
        if let Some(online) = online {
            let color = if online { p.cell_approved } else { p.cell_offline };
            canvas.dot(rect.right_center() - vec2(14.0, 0.0), 4.0, color);
        }
    }
}

/// What the kinds of lines mean, for the colours that are chosen.
pub fn legend(shade: Shade) -> Vec<(Mood, Dash, String)> {
    let own = |text: &str| text.to_string();
    match shade {
        Shade::State => vec![
            (Mood::Usual, Dash::None, own(tr("Switch cho biết", "A switch says it"))),
            (Mood::Usual, Dash::Dashed, own(tr("Phần mềm suy ra", "The app concludes it"))),
            (Mood::Usual, Dash::Dotted, own(tr("Bạn ghi", "Written by you"))),
            (Mood::Flawed, Dash::None, own(tr("Có điểm cần xem", "Needs a look"))),
        ],
        Shade::Speed => vec![
            (Mood::Flawed, Dash::None, own(tr("Dưới 1 Gbps", "Below 1 Gbps"))),
            (Mood::Usual, Dash::None, own("1 Gbps")),
            (Mood::Marked, Dash::None, own(tr("Trên 1 Gbps", "Above 1 Gbps"))),
        ],
        Shade::Vlan(vlan) => vec![
            (Mood::Marked, Dash::None, trf!("Có VLAN {}", "Has VLAN {}", vlan)),
            (Mood::Flawed, Dash::None, own(tr("Bị đứt ở một đầu", "Cut at one end"))),
            (Mood::Pale, Dash::None, own(tr("Không có", "Has not"))),
        ],
    }
}

pub fn legend_color(mood: Mood, p: &Pal) -> Color32 {
    match mood {
        Mood::Usual => p.border_strong.lerp_to_gamma(p.text3, 0.35),
        Mood::Marked => p.accent,
        Mood::Flawed => p.cell_unknown,
        Mood::Pale => p.border,
    }
}

#[cfg(all(test, debug_assertions))]
pub mod tests {
    use super::*;
    use crate::reading::keep;
    use bsip_core::store::Store;

    /// The demonstration without a window.
    pub fn sample(name: &str) -> Infra {
        let path = format!("bsip-map-{name}-{}.db", std::process::id());
        let path = std::env::temp_dir().join(path);
        let _ = std::fs::remove_file(&path);
        crate::demo::fill_for_map(&path);
        let mut store = Store::open(&path).unwrap();
        let sites = store.sites().unwrap();
        let site = sites.iter().find(|s| s.name == "Văn phòng chính").unwrap().id;
        keep(&mut store, site, &[], crate::i18n::now()).unwrap();
        let infra = Infra::load(&store, site, crate::i18n::now()).unwrap();
        drop(store);
        for end in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{end}", path.display()));
        }
        infra
    }

    #[test]
    fn boxes_never_cover_each_other() {
        let infra = sample("boxes");
        let layout = layout(&infra);
        assert!(layout.boxes.len() >= 10, "{:?}", layout.boxes);
        for (i, (_, a)) in layout.boxes.iter().enumerate() {
            assert!(a.min.x >= -0.1 && a.max.x <= layout.size.x + 0.1);
            for (_, b) in &layout.boxes[i + 1..] {
                assert!(!a.intersects(*b), "{a:?} {b:?}");
            }
        }
        // The internet, the gateway and the first switch stand above each other.
        assert_eq!(layout.boxes[0].0, Item::Internet);
        assert_eq!(layout.boxes[0].1.center().x, layout.boxes[1].1.center().x);
        // Everything but the internet has a line that leads to it.
        assert_eq!(layout.lines.len(), layout.boxes.len() - 1);
        let flawed = layout.lines.iter().filter(|l| mood(&infra, Shade::State, l) == Mood::Flawed);
        let names: Vec<_> = flawed.filter_map(|l| l.link).collect();
        assert_eq!(names.len(), 1);
        assert_eq!(ports_text(&infra, &infra.map.links[names[0]]), "23 – 24");
    }
}
