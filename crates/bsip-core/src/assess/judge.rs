//! Gives points for every check.

use super::facts::{Facts, Member, Presence};
use super::{Check, Mark, Outcome, Seen, Why};
use crate::identify::Kind;
use crate::security::judge::Issue;
use std::collections::BTreeMap;

const DAYS_OF_A_BACKUP: i64 = 35;
/// So many outages in 30 days are more than an accident.
const OFTEN: usize = 5;

type Told = (Mark, Seen);

fn unknown(why: Why) -> Told {
    (Mark::Unknown(why), Seen::default())
}

fn points(points: u32, seen: Seen) -> Told {
    (Mark::Points(points), seen)
}

/// All points when nobody is on the list, else none.
fn nobody(check: Check, mut devices: Vec<i64>) -> Told {
    let mut had = std::collections::HashSet::new();
    devices.retain(|d| had.insert(*d));
    let seen = Seen { have: devices.len() as f64, devices, ..Seen::default() };
    points(if seen.devices.is_empty() { check.points() } else { 0 }, seen)
}

fn no_port(check: Check, ports: Vec<super::At>) -> Told {
    let devices = ports.iter().map(|p| p.0).collect();
    let (mark, mut seen) = nobody(check, devices);
    seen.have = ports.len() as f64;
    seen.ports = ports;
    (mark, seen)
}

/// The points for the first step that is reached.
fn steps(value: f64, steps: &[(f64, u32)]) -> u32 {
    steps.iter().find(|(least, _)| value >= *least).map_or(0, |(_, n)| *n)
}

fn is_server(kind: Option<Kind>) -> bool {
    matches!(kind, Some(Kind::Server | Kind::Nas))
}

fn is_gear(kind: Option<Kind>) -> bool {
    matches!(kind, Some(Kind::Switch | Kind::AccessPoint | Kind::Router | Kind::Firewall))
}

/// Devices that people work with, whose neighbours should not be cameras.
fn is_office(kind: Option<Kind>) -> bool {
    is_server(kind) || matches!(kind, Some(Kind::Computer | Kind::Printer))
}

/// The dangers that a check of the security is about.
pub fn issues_of(check: Check) -> &'static [Issue] {
    match check {
        Check::Exploited => &[Issue::Exploited],
        Check::Password => &[Issue::NoPassword],
        Check::Telnet => &[Issue::Telnet, Issue::Ftp],
        Check::Smb1 => &[Issue::Smb1],
        Check::Flaws => &[Issue::Flaw],
        Check::Certificates => &[Issue::Certificate],
        Check::OldTls => &[Issue::OldTls],
        Check::Ssh => &[Issue::Ssh1, Issue::WeakKey],
        Check::PlainPages => &[Issue::PlainPage],
        Check::Remote => &[Issue::Rdp, Issue::Vnc, Issue::NoNla],
        Check::Databases => &[Issue::Database],
        Check::Unsigned => &[Issue::Unsigned],
        _ => &[],
    }
}

/// Cameras and computers in one network: the smaller side is the one to move.
fn separate(members: &[Member]) -> Told {
    let mut nets: BTreeMap<u32, (Vec<i64>, Vec<i64>)> = BTreeMap::new();
    for m in members {
        let net = nets.entry(m.net).or_default();
        if m.kind == Some(Kind::Camera) {
            net.0.push(m.id);
        } else if is_office(m.kind) {
            net.1.push(m.id);
        }
    }
    let cameras: usize = nets.values().map(|n| n.0.len()).sum();
    if cameras == 0 {
        return unknown(Why::Nothing);
    }
    let mixed = nets.into_values().filter(|(c, o)| !c.is_empty() && !o.is_empty());
    let devices: Vec<i64> =
        mixed.flat_map(|(c, o)| if c.len() <= o.len() { c } else { o }).collect();
    let got = match devices.len() {
        0 => 4,
        // Most are where they belong.
        n if n == 1 && cameras > 1 || n * 10 <= cameras => 1,
        _ => 0,
    };
    points(got, Seen { have: devices.len() as f64, of: cameras as f64, devices, ..Seen::default() })
}

/// The worst of several targets.
fn reached(all: &[&Presence], scale: &[(f64, u32)], enough: f64) -> Told {
    let mut all = all.to_vec();
    all.sort_by(|a, b| a.share.total_cmp(&b.share));
    let Some(worst) = all.first() else { return unknown(Why::Monitoring) };
    let devices = all.iter().filter(|p| p.share < enough).filter_map(|p| p.device).collect();
    let seen = Seen { have: worst.share, of: worst.outages as f64, devices, ..Seen::default() };
    points(steps(worst.share, scale), seen)
}

fn one(f: &Facts, check: Check) -> Told {
    let there = !f.members.is_empty();
    let of = |pick: &dyn Fn(&&Member) -> bool| -> Vec<i64> {
        f.members.iter().filter(pick).map(|m| m.id).collect()
    };
    let wiring = |then: &dyn Fn(&super::wiring::Wiring) -> Told| {
        f.wiring.as_ref().map_or(unknown(Why::Switches), then)
    };
    let watching = |then: &dyn Fn(&super::facts::Watching) -> Told| {
        f.watching.as_ref().map_or(unknown(Why::Monitoring), then)
    };
    let full = check.points();
    match check {
        Check::Exploited | Check::Password | Check::Telnet | Check::Smb1 | Check::Flaws
        | Check::Certificates | Check::OldTls | Check::Ssh | Check::PlainPages | Check::Remote
        | Check::Databases | Check::Unsigned => {
            let Some(all) = &f.dangers else { return unknown(Why::Security) };
            let issues = issues_of(check);
            let mine = all.iter().filter(|(issue, _)| issues.contains(issue));
            nobody(check, mine.map(|(_, device)| *device).collect())
        }
        Check::Strangers | Check::Banned | Check::Names if !there => unknown(Why::Scan),
        Check::Strangers => {
            let devices = of(&|m| m.is_unknown);
            let (n, all) = (devices.len(), f.members.len());
            let got = if n == 0 { 2 } else { u32::from(n * 10 <= all) };
            points(got, Seen { have: n as f64, of: all as f64, devices, ..Seen::default() })
        }
        Check::Banned => nobody(check, of(&|m| m.is_banned)),

        Check::Links => wiring(&|w| {
            if w.links == 0 {
                return unknown(Why::Nothing);
            }
            let slowest = w.slow_links.first().map_or(1_000, |l| l.2);
            let seen = Seen {
                have: f64::from(slowest),
                of: w.links as f64,
                devices: w.slow_links.iter().map(|l| l.1).collect(),
                ports: w.slow_links.iter().map(|l| l.0).collect(),
            };
            points(if w.slow_links.is_empty() { full } else { 0 }, seen)
        }),
        Check::Separate if !there => unknown(Why::Scan),
        Check::Separate => separate(&f.members),
        Check::Chain => wiring(&|w| {
            let got = match w.depth {
                0..=3 => 3,
                4 => 1,
                _ => 0,
            };
            let devices = w.deepest.into_iter().collect();
            points(got, Seen { have: w.depth as f64, devices, ..Seen::default() })
        }),
        Check::Hidden => wiring(&|w| no_port(check, w.hidden.clone())),
        Check::Loops => wiring(&|w| {
            // A ring is good when the switches know about it, which they do not tell.
            let (mark, seen) = no_port(check, w.rings.clone());
            (if mark == Mark::Points(0) { Mark::Points(1) } else { mark }, seen)
        }),
        Check::PortErrors => wiring(&|w| no_port(check, w.errors.clone())),
        Check::SlowPorts => wiring(&|w| no_port(check, w.slow_ports.clone())),
        Check::Vlans => wiring(&|w| {
            if !w.knows_vlans {
                return unknown(Why::Nothing);
            }
            let (_, mut seen) = no_port(check, w.vlan_ports.clone());
            seen.of = w.undeclared as f64;
            points(u32::from(w.vlan_ports.is_empty() && w.undeclared == 0), seen)
        }),
        Check::Placed => wiring(&|w| match w.knows_vlans {
            true => nobody(check, w.misplaced.clone()),
            false => unknown(Why::Nothing),
        }),
        Check::Managed => wiring(&|w| match w.knows_vlans {
            true => nobody(check, w.managed.clone()),
            false => unknown(Why::Nothing),
        }),
        Check::Floors => match f.floors {
            Some((mbps, _)) => {
                let seen = Seen { have: f64::from(mbps), ..Seen::default() };
                points(u32::from(mbps >= 800.0), seen)
            }
            None => unknown(Why::Partner),
        },
        Check::Readable => wiring(&|w| {
            let (mark, mut seen) = nobody(check, w.unread.clone());
            seen.of = w.switches as f64;
            (mark, seen)
        }),

        Check::Gateway => watching(&|w| {
            let scale = [(0.999, 6), (0.995, 4), (0.99, 2)];
            reached(&w.gateway.iter().collect::<Vec<_>>(), &scale, 0.999)
        }),
        Check::Servers => watching(&|w| {
            let mine: Vec<_> = w.devices.iter().filter(|p| is_server(p.kind)).collect();
            reached(&mine, &[(0.995, 5), (0.99, 4), (0.97, 2), (0.95, 1)], 0.995)
        }),
        Check::Gear => watching(&|w| {
            let mine: Vec<_> = w.devices.iter().filter(|p| is_gear(p.kind)).collect();
            reached(&mine, &[(0.995, 4), (0.99, 3), (0.97, 1)], 0.995)
        }),
        Check::Drops => watching(&|w| {
            let mut often: Vec<_> = w.devices.iter().filter(|p| p.outages >= OFTEN).collect();
            often.sort_by_key(|p| std::cmp::Reverse(p.outages));
            let seen = Seen {
                have: w.devices.iter().map(|p| p.outages).max().unwrap_or(0) as f64,
                of: OFTEN as f64,
                devices: often.iter().filter_map(|p| p.device).collect(),
                ports: vec![],
            };
            match w.devices.len() {
                0 => unknown(Why::Monitoring),
                _ => points(2 - often.len().min(2) as u32, seen),
            }
        }),
        Check::LanDelay => watching(&|w| {
            let Some(ms) = w.gateway.and_then(|g| g.average_ms) else {
                return unknown(Why::Monitoring);
            };
            let seen = Seen { have: f64::from(ms), ..Seen::default() };
            points(if ms < 5.0 { 2 } else { u32::from(ms < 20.0) }, seen)
        }),
        Check::Watched if !there => unknown(Why::Scan),
        Check::Watched => {
            let important = |m: &&Member| is_server(m.kind) || m.kind == Some(Kind::Switch);
            let all = of(&important);
            if all.is_empty() {
                return unknown(Why::Nothing);
            }
            let watched = |id: &i64| {
                f.watching.iter().flat_map(|w| &w.devices).any(|p| p.device == Some(*id))
            };
            let count = all.len();
            let (mark, mut seen) = nobody(check, all.into_iter().filter(|d| !watched(d)).collect());
            seen.of = count as f64;
            (mark, seen)
        }

        Check::Plan => match f.line {
            None => unknown(Why::Speed),
            Some(line) => {
                let Some(plan) = line.plan.filter(|p| *p > 0.0) else { return unknown(Why::Plan) };
                let (down, plan) = (f64::from(line.down), f64::from(plan));
                let got = steps(down / plan, &[(0.8, 4), (0.6, 2), (0.4, 1)]);
                points(got, Seen { have: down, of: plan, ..Seen::default() })
            }
        },
        Check::Busy => match f.line.and_then(|l| Some(f64::from(l.busy? - l.delay?).max(0.0))) {
            None => unknown(Why::Speed),
            Some(more) => {
                let got = match more {
                    n if n < 60.0 => 3,
                    n if n < 120.0 => 2,
                    n if n < 250.0 => 1,
                    _ => 0,
                };
                points(got, Seen { have: more, ..Seen::default() })
            }
        },
        Check::Uptime => watching(&|w| {
            let all: Vec<_> = w.internet.iter().collect();
            reached(&all, &[(0.995, 2), (0.98, 1)], 0.995)
        }),
        Check::Loss => match f.line.and_then(|l| l.loss) {
            None => unknown(Why::Speed),
            Some(loss) => {
                let seen = Seen { have: f64::from(loss), ..Seen::default() };
                points(u32::from(loss < 0.01), seen)
            }
        },

        Check::OneServer => match &f.search {
            // Nobody hands out addresses, or the answers do not get here.
            None => unknown(Why::Search),
            Some(s) if s.servers == 0 => unknown(Why::Nothing),
            Some(s) => {
                let seen = Seen {
                    have: s.strangers.len() as f64,
                    of: s.servers as f64,
                    devices: s.strangers.iter().flatten().copied().collect(),
                    ports: vec![],
                };
                points(if s.strangers.is_empty() { full } else { 0 }, seen)
            }
        },
        Check::Room => match f.room {
            None => unknown(Why::Range),
            Some(room) => {
                let all = crate::dhcp::size((room.first, room.last));
                let share = room.used as f64 / all as f64;
                let got = if share < 0.8 { 2 } else { u32::from(share < 0.95) };
                points(got, Seen { have: room.used as f64, of: all as f64, ..Seen::default() })
            }
        },
        Check::Conflicts if !there => unknown(Why::Scan),
        Check::Conflicts => nobody(check, f.conflicts.clone()),
        Check::Overlap => {
            let Some(room) = f.room else { return unknown(Why::Range) };
            let inside = |m: &&Member| {
                m.fixed_ip.is_some_and(|ip| (room.first..=room.last).contains(&ip))
            };
            match f.members.iter().any(|m| m.fixed_ip.is_some()) {
                true => nobody(check, of(&inside)),
                false => unknown(Why::Nothing),
            }
        }
        Check::Fixed if !there => unknown(Why::Scan),
        Check::Fixed => {
            let should = |m: &&Member| {
                is_server(m.kind) || matches!(m.kind, Some(Kind::Switch | Kind::Printer))
            };
            let all = of(&should).len();
            if all == 0 {
                return unknown(Why::Nothing);
            }
            let (mark, mut seen) =
                nobody(check, of(&|m| should(m) && m.fixed_ip.is_none()));
            seen.of = all as f64;
            (mark, seen)
        }

        Check::Configs | Check::Logins => {
            let Some(papers) = &f.papers else { return unknown(Why::Locked) };
            if papers.gear == 0 {
                return unknown(Why::Nothing);
            }
            let missing = match check {
                Check::Configs => &papers.without_config,
                _ => &papers.without_login,
            };
            let got = match missing.len() {
                0 => 2,
                n => u32::from(n * 2 <= papers.gear),
            };
            let (have, of) = (missing.len() as f64, papers.gear as f64);
            points(got, Seen { have, of, devices: missing.clone(), ports: vec![] })
        }
        Check::Provider => match &f.papers {
            None => unknown(Why::Locked),
            Some(p) => points(u32::from(p.has_provider), Seen::default()),
        },
        Check::Contacts => match &f.papers {
            None => unknown(Why::Locked),
            Some(p) => {
                let seen = Seen { have: p.contacts as f64, ..Seen::default() };
                points(u32::from(p.contacts > 0), seen)
            }
        },
        Check::Names => {
            let devices = of(&|m| !m.has_name);
            let (n, all) = (devices.len(), f.members.len());
            let share = 1.0 - n as f64 / all as f64;
            let seen = Seen { have: n as f64, of: all as f64, devices, ports: vec![] };
            points(steps(share, &[(0.9, 2), (0.6, 1)]), seen)
        }
        Check::VlanNotes => match f.vlans {
            None | Some((0, _)) => unknown(Why::Nothing),
            Some((all, noted)) => {
                let seen = Seen { have: noted as f64, of: all as f64, ..Seen::default() };
                points(u32::from(noted >= all), seen)
            }
        },
        Check::Backup => {
            if !f.has_profiles {
                return unknown(Why::Nothing);
            }
            // Never is more than any number of days.
            let have = f.backup.map_or(-1.0, |days| days as f64);
            let is_fresh = f.backup.is_some_and(|days| days <= DAYS_OF_A_BACKUP);
            points(u32::from(is_fresh), Seen { have, ..Seen::default() })
        }
    }
}

/// Everything in the order of the list.
pub fn judge(facts: &Facts) -> Vec<Outcome> {
    let outcome = |check| {
        let (mark, seen) = one(facts, check);
        let kept = match check {
            Check::Floors => facts.floors.map(|(_, time)| time),
            Check::Plan | Check::Busy | Check::Loss => facts.line.map(|l| l.time),
            _ => None,
        };
        Outcome { check, mark, seen, kept }
    };
    Check::ALL.into_iter().map(outcome).collect()
}

#[cfg(test)]
mod tests {
    use super::super::facts::{Line, Papers, Room, Search, Watching};
    use super::super::wiring::Wiring;
    use super::super::score;
    use super::*;

    fn member(id: i64, kind: Kind, net: u32) -> Member {
        let ip = [192, 168, net as u8, id as u8].into();
        Member {
            id,
            ip,
            kind: Some(kind),
            has_name: true,
            is_unknown: false,
            is_banned: false,
            fixed_ip: Some(ip),
            net,
        }
    }

    fn presence(device: i64, kind: Kind, share: f64, outages: usize) -> Presence {
        let average_ms = Some(1.0);
        Presence { device: Some(device), kind: Some(kind), share, average_ms, outages }
    }

    /// A network without any fault, where everything was measured.
    fn good() -> Facts {
        let mut members = vec![
            member(2, Kind::Switch, 1),
            member(3, Kind::Server, 1),
            member(4, Kind::Computer, 1),
            member(5, Kind::Printer, 1),
        ];
        members.extend((20..32).map(|n| member(n, Kind::Camera, 30)));
        Facts {
            dangers: Some(vec![]),
            members,
            wiring: Some(Wiring {
                links: 3,
                depth: 2,
                deepest: Some(2),
                knows_vlans: true,
                switches: 1,
                ..Wiring::default()
            }),
            watching: Some(Watching {
                gateway: Some(presence(1, Kind::Router, 1.0, 0)),
                internet: Some(presence(0, Kind::Other, 0.999, 1)),
                devices: vec![
                    presence(2, Kind::Switch, 1.0, 0),
                    presence(3, Kind::Server, 0.999, 1),
                ],
            }),
            search: Some(Search { strangers: vec![], servers: 1 }),
            room: Some(Room {
                first: [192, 168, 1, 100].into(),
                last: [192, 168, 1, 140].into(),
                used: 20,
            }),
            conflicts: vec![],
            line: Some(Line {
                down: 290.0,
                delay: Some(20.0),
                busy: Some(40.0),
                loss: Some(0.0),
                plan: Some(300.0),
                time: 5,
            }),
            floors: Some((940.0, 7)),
            papers: Some(Papers { gear: 1, has_provider: true, contacts: 1, ..Papers::default() }),
            vlans: Some((2, 2)),
            backup: Some(3),
            has_profiles: true,
        }
    }

    fn got(facts: &Facts, check: Check) -> Outcome {
        judge(facts).into_iter().find(|o| o.check == check).unwrap()
    }

    #[test]
    fn a_good_network_has_all_points() {
        let all = judge(&good());
        for o in &all {
            assert!(o.is_passed(), "{o:?}");
        }
        assert_eq!(score(&all), Some(100));
    }

    #[test]
    fn without_facts_nothing_is_said() {
        let all = judge(&Facts::default());
        assert!(all.iter().all(|o| matches!(o.mark, Mark::Unknown(_))), "{all:?}");
        assert_eq!(score(&all), None);
    }

    #[test]
    fn every_check_can_fail() {
        let at = (2, 7);
        let mut bad = good();
        bad.dangers = Some(Issue::ALL.into_iter().map(|i| (i, 3)).collect());
        for m in &mut bad.members {
            (m.is_unknown, m.is_banned, m.has_name, m.net) = (true, true, false, 1);
        }
        bad.members[1].fixed_ip = None;
        bad.members[2].fixed_ip = Some([192, 168, 1, 120].into());
        bad.wiring = Some(Wiring {
            links: 1,
            slow_links: vec![(at, 3, 100)],
            depth: 5,
            hidden: vec![at],
            rings: vec![at],
            errors: vec![at],
            slow_ports: vec![at],
            vlan_ports: vec![at],
            undeclared: 1,
            knows_vlans: true,
            misplaced: vec![4],
            managed: vec![2],
            unread: vec![2],
            switches: 1,
            deepest: None,
        });
        bad.watching = Some(Watching {
            gateway: Some(Presence { average_ms: Some(50.0), ..presence(1, Kind::Router, 0.9, 9) }),
            internet: Some(presence(0, Kind::Other, 0.9, 9)),
            devices: vec![presence(2, Kind::Switch, 0.9, 9), presence(9, Kind::Nas, 0.9, 9)],
        });
        bad.search = Some(Search { strangers: vec![Some(88), None], servers: 3 });
        bad.room = bad.room.map(|r| Room { used: 41, ..r });
        bad.conflicts = vec![4];
        bad.line = Some(Line {
            down: 50.0,
            delay: Some(20.0),
            busy: Some(900.0),
            loss: Some(0.2),
            plan: Some(300.0),
            time: 5,
        });
        bad.floors = Some((94.0, 7));
        bad.papers = Some(Papers {
            without_config: vec![2],
            without_login: vec![2],
            gear: 1,
            has_provider: false,
            contacts: 0,
        });
        (bad.vlans, bad.backup) = (Some((3, 1)), None);
        let all = judge(&bad);
        for o in &all {
            assert!(o.is_failed(), "{o:?}");
        }
        // Only the ring gets a point, because it may be meant.
        assert_eq!(score(&all), Some(1));
    }

    #[test]
    fn a_device_out_of_many_costs_less() {
        let mut f = good();
        f.members[5].net = 1;
        let o = got(&f, Check::Separate);
        assert_eq!((o.points(), &o.seen.devices[..]), (Some(1), &[21][..]));
        // A computer among the cameras is the one to move.
        let mut f = good();
        f.members[2].net = 30;
        assert_eq!(got(&f, Check::Separate).seen.devices, [4]);
        // All in one network.
        f.members.iter_mut().for_each(|m| m.net = 1);
        assert_eq!(got(&f, Check::Separate).points(), Some(0));
        f.members.retain(|m| m.kind != Some(Kind::Camera));
        assert_eq!(got(&f, Check::Separate).mark, Mark::Unknown(Why::Nothing));
    }

    #[test]
    fn the_numbers_of_the_drawings() {
        let mut f = good();
        let watching = f.watching.as_mut().unwrap();
        watching.devices.push(presence(9, Kind::Nas, 0.971, 3));
        let nas = got(&f, Check::Servers);
        assert_eq!((nas.points(), nas.seen.devices, nas.seen.of), (Some(2), vec![9], 3.0));
        assert!(got(&f, Check::Drops).is_passed());
        f.line = f.line.map(|l| Line { down: 212.0, delay: Some(22.0), busy: Some(56.0), ..l });
        assert_eq!(got(&f, Check::Plan).points(), Some(2));
        assert_eq!(got(&f, Check::Busy).seen.have, 34.0);
        f.room = f.room.map(|r| Room { used: 37, ..r });
        let room = got(&f, Check::Room);
        assert_eq!((room.points(), room.seen.have, room.seen.of), (Some(1), 37.0, 41.0));
        f.line = f.line.map(|l| Line { plan: None, busy: None, ..l });
        assert_eq!(got(&f, Check::Plan).mark, Mark::Unknown(Why::Plan));
        assert_eq!(got(&f, Check::Busy).mark, Mark::Unknown(Why::Speed));
        assert_eq!(got(&f, Check::Floors).kept, Some(7));
    }
}
