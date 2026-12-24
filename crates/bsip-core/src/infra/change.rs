//! Compares what the devices told before with what they tell now.

use super::map::{Gear, How, Known, Map, Node, Seat};
use super::review::{At, MANY_ERRORS};
use super::Reading;
use crate::identify::Kind;
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Moved { device: i64, from: At, to: At },
    Errors { at: At, count: i64 },
    /// So many devices are behind a port that had at most two.
    Crowd { at: At, devices: usize },
    /// Nothing is connected any more where another device of the network was.
    Down { at: At, far: Node },
    Vlans { at: At, removed: Vec<u16>, added: Vec<u16> },
    Firmware { gear: i64, old: String },
}

/// One side of the comparison.
#[derive(Clone, Copy)]
pub struct Side<'a> {
    pub gears: &'a [Gear<'a>],
    pub map: &'a Map,
}

impl<'a> Side<'a> {
    fn reading(&self, gear: i64) -> Option<&'a Reading> {
        self.gears.iter().find(|g| g.device == gear).map(|g| g.reading)
    }
}

/// `read` are the devices that answered now. The others tell nothing new.
pub fn compare(
    before: Side,
    now: Side,
    read: &[i64],
    known: &[Known],
    seats: &[Seat],
    errors: &BTreeMap<At, i64>,
) -> Vec<Change> {
    let mut out = Vec::new();
    for s in seats {
        let Some(place) = now.map.places.get(&s.device).filter(|p| p.live && p.how != How::Hand)
        else {
            continue;
        };
        let Some(to) = place.seen else { continue };
        let k = known.iter().find(|k| k.id == s.device);
        let made_up = k.and_then(|k| k.mac).is_some_and(|m| m.is_randomised());
        let both = read.contains(&s.gear) && read.contains(&to.0);
        let roams = s.wireless || made_up || is_wireless(known, place.at);
        if both && !roams && to != (s.gear, s.port) {
            out.push(Change::Moved { device: s.device, from: (s.gear, s.port), to });
        }
    }
    for h in now.map.hidden.iter().filter(|h| read.contains(&h.gear)) {
        let is_new = !before.map.hidden.iter().any(|b| (b.gear, b.port) == (h.gear, h.port));
        // A first reading finds everything, and nothing of it is new.
        if is_new && before.reading(h.gear).is_some() {
            let devices = h.devices.len() + h.strangers;
            out.push(Change::Crowd { at: (h.gear, h.port), devices });
        }
    }
    let mut lines: BTreeSet<At> = BTreeSet::new();
    for l in &before.map.links {
        for (end, far) in [(&l.upper, &l.lower), (&l.lower, &l.upper)] {
            let (Node::Device(gear), Some(port)) = (end.node, end.port) else { continue };
            if !read.contains(&gear) || l.how != How::Told {
                continue;
            }
            lines.insert((gear, port));
            let up = |side: Side| {
                let r = side.reading(gear)?;
                // A group works as long as one of its ports does.
                let is_it = |p: &&super::Port| p.index == port || p.group == Some(port);
                Some(r.ports.iter().filter(is_it).any(|p| p.up))
            };
            let other_end = |c: &Change| matches!(c, Change::Down { far, .. } if *far == end.node);
            let said = out.iter().any(other_end);
            if up(before) == Some(true) && up(now) == Some(false) && !said {
                out.push(Change::Down { at: (gear, port), far: far.node });
            }
        }
    }
    for gear in read {
        let (Some(old), Some(new)) = (before.reading(*gear), now.reading(*gear)) else { continue };
        for port in &new.ports {
            let at = (*gear, port.index);
            let count = errors.get(&at).copied().unwrap_or(0);
            if count > MANY_ERRORS {
                out.push(Change::Errors { at, count });
            }
            let Some(was) = old.port(port.index).filter(|_| lines.contains(&at)) else { continue };
            // One that does not tell its VLANs this time did not lose them.
            if !old.knows_vlans() || !new.knows_vlans() || !port.up {
                continue;
            }
            let (a, b) = (was.vlans(), port.vlans());
            let not_in = |x: &[u16], y: &[u16]| -> Vec<u16> {
                x.iter().filter(|v| !y.contains(v)).copied().collect()
            };
            let (removed, added) = (not_in(&a, &b), not_in(&b, &a));
            if !removed.is_empty() || !added.is_empty() {
                out.push(Change::Vlans { at, removed, added });
            }
        }
        let (a, b) = (&old.about.firmware, &new.about.firmware);
        if !a.is_empty() && !b.is_empty() && a != b {
            out.push(Change::Firmware { gear: *gear, old: a.clone() });
        }
    }
    out
}

fn is_wireless(known: &[Known], at: Node) -> bool {
    let Node::Device(id) = at else { return false };
    known.iter().any(|k| k.id == id && k.kind == Some(Kind::AccessPoint))
}

/// Where the devices sit from now on. `since` stays for those that did not move.
pub fn seats(map: &Map, known: &[Known], before: &[Seat], now: i64) -> Vec<Seat> {
    let mut out: Vec<Seat> = before.to_vec();
    for (device, place) in &map.places {
        let Some((gear, port)) = place.seen.filter(|_| place.live) else { continue };
        let wireless = is_wireless(known, place.at);
        let (device, vlan) = (*device, place.vlan);
        let seat = Seat { device, gear, port, vlan, wireless, since: now, last: now };
        match out.iter_mut().find(|s| s.device == device) {
            Some(old) => {
                let is_same = (old.gear, old.port) == (gear, port);
                *old = Seat { since: if is_same { old.since } else { now }, ..seat };
            }
            None => out.push(seat),
        }
    }
    out.sort_by_key(|s| s.device);
    out
}

#[cfg(test)]
mod tests {
    use super::super::map::build;
    use super::super::map::tests::{gears, known, switch};
    use super::*;

    fn office() -> (Vec<Known>, Vec<(i64, Reading)>) {
        let mut all: Vec<Known> = [2, 3].map(|n| known(n, Some(Kind::Switch))).into();
        all.push(known(4, Some(Kind::AccessPoint)));
        all.extend((10..18).map(|n| known(n, Some(Kind::Computer))));
        let two = switch(2, 8, &[(8, 3), (1, 10), (2, 11), (5, 4), (5, 12)]);
        let three = switch(3, 8, &[(8, 2), (1, 13)]);
        (all, vec![(2, two), (3, three)])
    }

    /// Reads once, changes something, reads again.
    fn after(
        errors: &BTreeMap<At, i64>,
        read: &[i64],
        change: impl FnOnce(&mut Vec<Known>, &mut Vec<(i64, Reading)>),
    ) -> Vec<Change> {
        let (mut all, old) = office();
        let mut new = old.clone();
        let old = gears(&old);
        let first = build(&all, &old, &[], &[], None);
        let seated = seats(&first, &all, &[], 100);
        let before = build(&all, &old, &seated, &[], None);
        change(&mut all, &mut new);
        let new = gears(&new);
        let now = build(&all, &new, &seated, &[], None);
        let side = |gears, map| Side { gears, map };
        compare(side(&old, &before), side(&new, &now), read, &all, &seated, errors)
    }

    fn see(r: &mut Reading, port: u32, n: u8) {
        r.learned.retain(|l| l.mac != super::super::map::tests::mac(n));
        r.learned.extend(switch(9, 1, &[(port, n)]).learned);
    }

    #[test]
    fn nothing_changed() {
        assert_eq!(after(&BTreeMap::new(), &[2, 3], |_, _| {}), []);
        // Devices that are off are not away.
        assert_eq!(after(&BTreeMap::new(), &[2, 3], |_, r| r[1].1.learned.truncate(1)), []);
    }

    #[test]
    fn a_device_at_another_port() {
        let to_three = |_: &mut Vec<Known>, r: &mut Vec<(i64, Reading)>| {
            r[0].1.learned.retain(|l| l.port != 1);
            see(&mut r[0].1, 8, 10);
            see(&mut r[1].1, 4, 10);
        };
        let moved = Change::Moved { device: 10, from: (2, 1), to: (3, 4) };
        assert_eq!(after(&BTreeMap::new(), &[2, 3], to_three), [moved]);
        // The first switch did not answer, so nobody knows.
        assert_eq!(after(&BTreeMap::new(), &[3], to_three), []);
        // From one access point to a cable: normal for a laptop.
        let laptop = |_: &mut Vec<Known>, r: &mut Vec<(i64, Reading)>| see(&mut r[0].1, 6, 12);
        assert_eq!(after(&BTreeMap::new(), &[2, 3], laptop), []);
    }

    #[test]
    fn a_new_crowd_and_a_line_that_is_down() {
        let crowd = |_: &mut Vec<Known>, r: &mut Vec<(i64, Reading)>| {
            (14..18).for_each(|n| see(&mut r[1].1, 7, n));
        };
        let expected = Change::Crowd { at: (3, 7), devices: 4 };
        assert_eq!(after(&BTreeMap::new(), &[2, 3], crowd), [expected]);
        let down = |_: &mut Vec<Known>, r: &mut Vec<(i64, Reading)>| {
            (r[0].1.ports[7].up, r[1].1.ports[7].up) = (false, false);
        };
        let found = after(&BTreeMap::new(), &[2, 3], down);
        let expected = Change::Down { at: (2, 8), far: Node::Device(3) };
        assert_eq!(found, [expected], "one line, one word");
    }

    #[test]
    fn vlans_firmware_and_errors() {
        let errors = [((2, 1), 1_284), ((2, 2), 90)].into();
        let found = after(&errors, &[2, 3], |_, r| {
            // Only lines between devices of the network count.
            r[0].1.ports[1].native = Some(5);
            r[1].1.ports[7].tagged = vec![20];
            r[1].1.about.firmware = "2".into();
        });
        assert_eq!(found, [
            Change::Errors { at: (2, 1), count: 1_284 },
            Change::Vlans { at: (3, 8), removed: vec![], added: vec![20] },
        ], "the firmware was unknown before");
    }

    #[test]
    fn a_seat_remembers_since_when() {
        let (all, mut read) = office();
        let first = seats(&build(&all, &gears(&read), &[], &[], None), &all, &[], 100);
        see(&mut read[1].1, 2, 13);
        let map = build(&all, &gears(&read), &first, &[], None);
        let second = seats(&map, &all, &first, 200);
        let of = |n| second.iter().find(|s| s.device == n).unwrap();
        assert_eq!((of(10).since, of(10).last), (100, 200));
        assert_eq!((of(13).port, of(13).since), (2, 200));
        assert!(of(12).wireless && !of(10).wireless);
    }
}
