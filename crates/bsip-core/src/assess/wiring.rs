//! What is wrong with the cables, taken from the map and the review.

use crate::identify::Kind;
use crate::infra::map::{How, Link, Node};
use crate::infra::review::{At, Flaw, Issue, View};
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Wiring {
    /// Lines between devices of the network that were read, and those below 1 Gbps with the
    /// upper port and the speed in Mbps, the slowest first.
    pub links: usize,
    pub slow_links: Vec<(At, i64, u32)>,
    /// So many switches one after the other at most, and the last one.
    pub depth: usize,
    pub deepest: Option<i64>,
    pub hidden: Vec<At>,
    /// Lines that close a ring.
    pub rings: Vec<At>,
    pub errors: Vec<At>,
    pub slow_ports: Vec<At>,
    /// Ports where the VLANs of both ends differ.
    pub vlan_ports: Vec<At>,
    /// VLANs that the site does not declare.
    pub undeclared: usize,
    pub knows_vlans: bool,
    pub misplaced: Vec<i64>,
    pub managed: Vec<i64>,
    /// Switches that nobody could read, and all of them.
    pub unread: Vec<i64>,
    pub switches: usize,
}

/// The port and the speed of a line: that of the slower end that is known.
fn speed(view: &View, link: &Link) -> Option<(At, i64, u32)> {
    let (Node::Device(upper), Node::Device(lower)) = (link.upper.node, link.lower.node) else {
        return None;
    };
    let ends = [(upper, link.upper.port), (lower, link.lower.port)];
    let known = ends.into_iter().filter_map(|(gear, port)| {
        let at = (gear, port?);
        let port = view.port(at).filter(|p| p.up && p.speed > 0)?;
        Some((at, port.speed))
    });
    let known: Vec<(At, u32)> = known.collect();
    let slowest = known.iter().map(|k| k.1).min()?;
    Some((known[0].0, lower, slowest))
}

/// Takes the root of a point in a set of joined points.
fn root(joined: &mut HashMap<Node, Node>, mut node: Node) -> Node {
    while let Some(up) = joined.get(&node).copied().filter(|up| *up != node) {
        node = up;
    }
    node
}

pub fn wiring(view: &View, issues: &[Issue], flaws: &BTreeMap<At, Vec<Flaw>>) -> Option<Wiring> {
    if view.gears.is_empty() {
        return None;
    }
    let mut out = Wiring::default();
    let is_switch = |id: i64| {
        let told = view.known.iter().find(|k| k.id == id).and_then(|k| k.kind);
        told == Some(Kind::Switch)
            || told.is_none() && view.reading(id).is_some_and(|r| r.is_switch())
    };
    let told = || view.map.links.iter().filter(|l| l.how == How::Told);
    let mut ports_of_links: BTreeSet<At> = BTreeSet::new();
    for link in told() {
        let Some((at, lower, mbps)) = speed(view, link) else { continue };
        // The line to an access point or a router is one as well.
        out.links += 1;
        for end in [&link.upper, &link.lower] {
            if let (Node::Device(gear), Some(port)) = (end.node, end.port) {
                ports_of_links.insert((gear, port));
            }
        }
        if mbps < 1_000 {
            out.slow_links.push((at, lower, mbps));
        }
    }
    out.slow_links.sort_by_key(|(at, _, mbps)| (*mbps, *at));

    // Links are in the order from the gateway outwards.
    let mut depth: BTreeMap<Node, usize> = BTreeMap::new();
    let own = |node: Node| match node {
        Node::Device(id) => usize::from(is_switch(id)),
        Node::Hidden { .. } | Node::Box(_) => 1,
    };
    for start in &view.map.roots {
        depth.insert(*start, own(*start));
    }
    for l in &view.map.links {
        let above = depth.get(&l.upper.node).copied().unwrap_or_else(|| own(l.upper.node));
        depth.entry(l.lower.node).or_insert(above + own(l.lower.node));
    }
    if let Some((node, count)) = depth.iter().max_by_key(|(_, count)| **count) {
        out.depth = *count;
        out.deepest = match node {
            Node::Device(id) => Some(*id),
            Node::Hidden { gear, .. } => Some(*gear),
            Node::Box(_) => None,
        };
    }

    let mut joined: HashMap<Node, Node> = HashMap::new();
    for l in told() {
        let (a, b) = (root(&mut joined, l.upper.node), root(&mut joined, l.lower.node));
        if a != b {
            joined.insert(b, a);
        } else if let (Node::Device(gear), Some(port)) = (l.upper.node, l.upper.port) {
            out.rings.push((gear, port));
        }
    }

    out.hidden = view.map.hidden.iter().map(|h| (h.gear, h.port)).collect();
    for (at, flaws) in flaws {
        for flaw in flaws {
            match flaw {
                Flaw::Errors(_) => out.errors.push(*at),
                Flaw::Slow { .. } if !ports_of_links.contains(at) => out.slow_ports.push(*at),
                _ => {}
            }
        }
    }
    out.knows_vlans = view.gears.iter().any(|g| g.reading.knows_vlans());
    for issue in issues {
        match issue {
            Issue::Cut { lacks, .. } => out.vlan_ports.push(*lacks),
            Issue::Native { a, .. } => out.vlan_ports.push(a.0),
            Issue::Undeclared { .. } => out.undeclared += 1,
            Issue::WrongVlan { device, .. } | Issue::Kin { device, .. } => {
                out.misplaced.push(*device);
            }
            Issue::Managed { gears, .. } => out.managed.extend(gears),
            Issue::Nowhere { .. } => {}
        }
    }
    out.vlan_ports.dedup();
    let switches = view.known.iter().filter(|k| k.kind == Some(Kind::Switch));
    for k in switches {
        out.switches += 1;
        if view.reading(k.id).is_none() {
            out.unread.push(k.id);
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infra::map::build;
    use crate::infra::map::tests::{gears, known, switch};
    use crate::infra::map::Known;
    use crate::infra::review::{flaws, review};
    use crate::infra::Reading;
    use crate::site::Site;

    fn see(all: &[Known], read: &[(i64, Reading)]) -> Wiring {
        let (site, gears) = (Site::default(), gears(read));
        let map = build(all, &gears, &[], &[], Some(1));
        let view = View { site: &site, known: all, gears: &gears, map: &map };
        let issues = review(&view);
        let ports = read.iter().flat_map(|(g, r)| r.ports.iter().map(|p| (*g, p.index)));
        let flaws = ports.map(|at| (at, flaws(&view, &issues, at, 0))).collect();
        wiring(&view, &issues, &flaws).unwrap()
    }

    /// A gateway and three switches in a row.
    fn row() -> (Vec<Known>, Vec<(i64, Reading)>) {
        let mut all = vec![known(1, Some(Kind::Router))];
        all.extend([2, 3, 4].map(|n| known(n, Some(Kind::Switch))));
        let read = vec![
            (2, switch(2, 8, &[(1, 1), (8, 3), (8, 4)])),
            (3, switch(3, 8, &[(1, 1), (1, 2), (8, 4)])),
            (4, switch(4, 8, &[(1, 1), (1, 2), (1, 3)])),
        ];
        (all, read)
    }

    #[test]
    fn a_row_of_switches() {
        let (all, mut read) = row();
        let w = see(&all, &read);
        assert_eq!((w.depth, w.deepest), (3, Some(4)));
        assert_eq!((w.rings, w.slow_links, w.switches), (vec![], vec![], 3));
        read[1].1.ports[7].speed = 1_000;
        read[2].1.ports[0].speed = 100;
        let w = see(&all, &read);
        assert_eq!(w.slow_links, [((3, 8), 4, 100)]);
        // The line is told once, not again as a slow port.
        assert_eq!(w.slow_ports, []);
        read.pop();
        assert_eq!(see(&all, &read).unread, [4]);
    }
}
