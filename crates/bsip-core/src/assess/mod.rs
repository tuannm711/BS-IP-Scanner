//! Puts everything that is known about a site into a score of 100. The scale is that of this app:
//! it compares a network with itself over time and is no certificate. No texts for people in here.

pub mod facts;
mod judge;
pub mod wiring;

pub use judge::{issues_of, judge};

use crate::infra::review::At;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Security,
    Wiring,
    Stability,
    Internet,
    Addresses,
    Documents,
}

impl Group {
    pub const ALL: [Group; 6] = [
        Group::Security,
        Group::Wiring,
        Group::Stability,
        Group::Internet,
        Group::Addresses,
        Group::Documents,
    ];

    /// Together 100.
    pub fn points(self) -> u32 {
        match self {
            Group::Security => 30,
            Group::Wiring | Group::Stability => 20,
            Group::Internet | Group::Addresses | Group::Documents => 10,
        }
    }

    pub fn checks(self) -> impl Iterator<Item = Check> {
        Check::ALL.into_iter().filter(move |c| c.group() == self)
    }
}

macro_rules! checks {
    ($count:literal: $($name:ident $code:literal $group:ident $points:literal,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        pub enum Check { $($name,)* }

        impl Check {
            /// In the order of the list on the screen.
            pub const ALL: [Check; $count] = [$(Check::$name,)*];

            /// The name in the database. Never change one.
            pub fn code(self) -> &'static str {
                match self { $(Check::$name => $code,)* }
            }

            pub fn group(self) -> Group {
                match self { $(Check::$name => Group::$group,)* }
            }

            /// Of the points of its group.
            pub fn points(self) -> u32 {
                match self { $(Check::$name => $points,)* }
            }
        }
    };
}

checks! { 48:
    // No weakness that is being used in attacks.
    Exploited "exploited" Security 6,
    // No service that lets everybody in.
    Password "password" Security 5,
    // No Telnet and no FTP.
    Telnet "telnet" Security 3,
    Smb1 "smb1" Security 2,
    Flaws "flaws" Security 3,
    Certificates "certificates" Security 2,
    OldTls "old_tls" Security 1,
    // SSH with an old protocol or a weak key.
    Ssh "ssh" Security 1,
    PlainPages "plain_pages" Security 1,
    // Remote Desktop and VNC open to the whole network.
    Remote "remote" Security 1,
    Databases "databases" Security 1,
    Unsigned "unsigned" Security 1,
    // Everybody in the network is known.
    Strangers "strangers" Security 2,
    // Nobody is online who is not allowed.
    Banned "banned" Security 1,

    Links "links" Wiring 2,
    Separate "separate" Wiring 4,
    Chain "chain" Wiring 3,
    Hidden "hidden" Wiring 2,
    Loops "loops" Wiring 2,
    PortErrors "port_errors" Wiring 1,
    SlowPorts "slow_ports" Wiring 1,
    // Both ends of a line have the same VLANs, and the site declares them.
    Vlans "vlans" Wiring 1,
    // Every device is in the VLAN of its kind and its address.
    Placed "placed" Wiring 1,
    // Switches are not managed from the network of the computers.
    Managed "managed" Wiring 1,
    // The speed between two computers.
    Floors "floors" Wiring 1,
    // Every switch tells about itself.
    Readable "readable" Wiring 1,

    Gateway "gateway" Stability 6,
    Servers "servers" Stability 5,
    Gear "gear" Stability 4,
    // Nothing goes away again and again.
    Drops "drops" Stability 2,
    LanDelay "lan_delay" Stability 2,
    Watched "watched" Stability 1,

    Plan "plan" Internet 4,
    Busy "busy" Internet 3,
    Uptime "uptime" Internet 2,
    Loss "loss" Internet 1,

    OneServer "one_server" Addresses 4,
    Room "room" Addresses 2,
    Conflicts "conflicts" Addresses 2,
    // No fixed address is in the range that is handed out.
    Overlap "overlap" Addresses 1,
    // Servers, printers and network devices have a fixed address.
    Fixed "fixed" Addresses 1,

    Configs "configs" Documents 2,
    Logins "logins" Documents 2,
    Provider "provider" Documents 1,
    Contacts "contacts" Documents 1,
    Names "names" Documents 2,
    VlanNotes "vlan_notes" Documents 1,
    Backup "backup" Documents 1,
}

impl Check {
    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.code() == code)
    }

    /// Can it be known only while the profile is open?
    pub fn needs_profile(self) -> bool {
        matches!(self, Check::Configs | Check::Logins | Check::Provider | Check::Contacts)
    }

    /// Does the last result stay good for a while, because it cannot be measured at any time?
    pub fn lasts(self) -> bool {
        self.needs_profile() || matches!(self, Check::Plan | Check::Busy | Check::Floors)
    }
}

/// How long such a result is good for.
pub const LASTS: i64 = 90 * 86_400;

/// Why something was not measured.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Why {
    Scan,
    /// No switch was read.
    Switches,
    Security,
    /// Less than seven days were watched, or nothing of this kind is watched.
    Monitoring,
    Search,
    Speed,
    /// Nobody said how fast the line should be.
    Plan,
    /// The range of the DHCP server is not known.
    Range,
    Partner,
    Locked,
    /// There is nothing of this kind here.
    Nothing,
    /// The user took it back after it was left out, and nobody assessed since.
    Again,
}

impl Why {
    pub const ALL: [Why; 12] = [
        Why::Scan,
        Why::Switches,
        Why::Security,
        Why::Monitoring,
        Why::Search,
        Why::Speed,
        Why::Plan,
        Why::Range,
        Why::Partner,
        Why::Locked,
        Why::Nothing,
        Why::Again,
    ];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            Why::Scan => "scan",
            Why::Switches => "switches",
            Why::Security => "security",
            Why::Monitoring => "monitoring",
            Why::Search => "search",
            Why::Speed => "speed",
            Why::Plan => "plan",
            Why::Range => "range",
            Why::Partner => "partner",
            Why::Locked => "locked",
            Why::Nothing => "nothing",
            Why::Again => "again",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|w| w.code() == code)
    }
}

/// What was seen, for the texts. What the numbers mean depends on the check.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub have: f64,
    pub of: f64,
    /// The devices it is about, the worst first.
    pub devices: Vec<i64>,
    pub ports: Vec<At>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    /// So many of its points.
    Points(u32),
    Unknown(Why),
    /// The user said that it does not apply here.
    LeftOut,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outcome {
    pub check: Check,
    pub mark: Mark,
    pub seen: Seen,
    /// When it was measured, for a result that was kept from an assessment before.
    pub kept: Option<i64>,
}

impl Outcome {
    pub fn points(&self) -> Option<u32> {
        match self.mark {
            Mark::Points(n) => Some(n.min(self.check.points())),
            _ => None,
        }
    }

    pub fn is_passed(&self) -> bool {
        self.points() == Some(self.check.points())
    }

    pub fn is_failed(&self) -> bool {
        self.points().is_some_and(|n| n < self.check.points())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Level {
    Poor,
    Medium,
    Fair,
    Good,
}

impl Level {
    pub fn of(score: u32) -> Self {
        match score {
            90.. => Level::Good,
            75.. => Level::Fair,
            60.. => Level::Medium,
            _ => Level::Poor,
        }
    }
}

/// The points of a group, out of [`Group::points`]. None when nothing of it was measured.
pub fn group_points(outcomes: &[Outcome], group: Group) -> Option<u32> {
    let of_group = || outcomes.iter().filter(|o| o.check.group() == group);
    let measured: u32 =
        of_group().filter(|o| o.points().is_some()).map(|o| o.check.points()).sum();
    let got: u32 = of_group().filter_map(Outcome::points).sum();
    // Rounded to the nearest whole point.
    (measured > 0).then(|| (group.points() * got * 2 + measured) / (measured * 2))
}

/// The score out of 100. None when nothing was measured.
pub fn score(outcomes: &[Outcome]) -> Option<u32> {
    let groups = Group::ALL.into_iter().filter_map(|g| Some((group_points(outcomes, g)?, g)));
    let (got, of) = groups.fold((0, 0), |sum, (n, g)| (sum.0 + n, sum.1 + g.points()));
    (of > 0).then(|| (got * 200 + of) / (of * 2))
}

/// The score when these checks are passed one day.
pub fn score_with(outcomes: &[Outcome], repaired: &[Check]) -> Option<u32> {
    let mut then = outcomes.to_vec();
    for o in then.iter_mut().filter(|o| repaired.contains(&o.check)) {
        o.mark = Mark::Points(o.check.points());
    }
    score(&then)
}

/// How soon something should be done.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Urgency {
    Now,
    Planned,
    /// When there is time.
    Someday,
}

fn urgency(o: &Outcome) -> Urgency {
    use Check::{Configs, Exploited, Gateway, Names, OneServer, Password, Plan, Room};
    match o.check {
        Exploited | Password | OneServer => Urgency::Now,
        Gateway | Room if o.points() == Some(0) => Urgency::Now,
        Room | Plan | Configs | Names => Urgency::Someday,
        c if c.points() >= 2 => Urgency::Planned,
        _ => Urgency::Someday,
    }
}

/// One thing to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Task {
    pub check: Check,
    pub urgency: Urgency,
    /// About so many points more.
    pub gain: u32,
}

/// Everything that is not passed, in the order in which it should be done.
pub fn tasks(outcomes: &[Outcome]) -> Vec<Task> {
    let now = score(outcomes).unwrap_or(0);
    let task = |o: &Outcome| {
        let then = score_with(outcomes, &[o.check]).unwrap_or(now);
        let gain = then.saturating_sub(now).max(1);
        Task { check: o.check, urgency: urgency(o), gain }
    };
    let mut all: Vec<Task> = outcomes.iter().filter(|o| o.is_failed()).map(task).collect();
    all.sort_by_key(|t| (t.urgency, std::cmp::Reverse(t.gain), t.check));
    all
}

/// Is somebody able to do harm at this moment?
pub fn is_critical(o: &Outcome) -> bool {
    o.is_failed() && matches!(o.check, Check::Exploited | Check::Password)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Everything passed, apart from these.
    pub fn with(changes: &[(Check, Mark)]) -> Vec<Outcome> {
        let one = |check: Check| {
            let own = changes.iter().find(|(c, _)| *c == check).map(|(_, m)| m.clone());
            let mark = own.unwrap_or(Mark::Points(check.points()));
            Outcome { check, mark, seen: Seen::default(), kept: None }
        };
        Check::ALL.into_iter().map(one).collect()
    }

    #[test]
    fn the_points_of_every_group_fit() {
        assert_eq!(Group::ALL.iter().map(|g| g.points()).sum::<u32>(), 100);
        for group in Group::ALL {
            assert_eq!(group.checks().map(Check::points).sum::<u32>(), group.points(), "{group:?}");
        }
        for check in Check::ALL {
            assert_eq!(Check::from_code(check.code()), Some(check));
        }
        for why in Why::ALL {
            assert_eq!(Why::from_code(why.code()), Some(why));
        }
        let mut codes: Vec<_> = Check::ALL.iter().map(|c| c.code()).collect();
        codes.sort_unstable();
        codes.dedup();
        assert_eq!(codes.len(), 48);
    }

    /// The example of the drawings.
    pub fn office() -> Vec<Outcome> {
        use Check::*;
        let unknown = |c, w| (c, Mark::Unknown(w));
        with(&[
            (Exploited, Mark::Points(0)),
            (Password, Mark::Points(0)),
            (Telnet, Mark::Points(0)),
            (Smb1, Mark::Points(0)),
            (Certificates, Mark::Points(0)),
            (Links, Mark::Points(0)),
            (Separate, Mark::Points(1)),
            (Hidden, Mark::Points(0)),
            unknown(Floors, Why::Partner),
            (Servers, Mark::Points(2)),
            (Plan, Mark::Points(2)),
            (OneServer, Mark::Points(0)),
            (Room, Mark::Points(1)),
            (Configs, Mark::Points(0)),
            unknown(Logins, Why::Locked),
            unknown(Provider, Why::Locked),
            unknown(Contacts, Why::Locked),
        ])
    }

    #[test]
    fn the_score_of_the_drawings() {
        let all = office();
        let groups = Group::ALL.map(|g| group_points(&all, g).unwrap());
        assert_eq!(groups, [12, 13, 17, 8, 5, 7]);
        assert_eq!(score(&all), Some(62));
        assert_eq!(Level::of(62), Level::Medium);
        let tasks = tasks(&all);
        assert_eq!(tasks.len(), 13);
        let first: Vec<_> = tasks[..3].iter().map(|t| (t.check, t.gain)).collect();
        assert_eq!(first, [(Check::Exploited, 6), (Check::Password, 5), (Check::OneServer, 4)]);
        let done: Vec<Check> = tasks[..3].iter().map(|t| t.check).collect();
        assert_eq!(score_with(&all, &done), Some(77));
        let now = |t: &&Task| t.urgency == Urgency::Now;
        assert_eq!(tasks.iter().filter(now).count(), 3);
        assert_eq!(all.iter().filter(|o| is_critical(o)).count(), 2);
    }

    #[test]
    fn what_was_not_measured_costs_nothing() {
        assert_eq!(score(&with(&[])), Some(100));
        assert_eq!(score(&[]), None);
        let half: Vec<(Check, Mark)> = Check::ALL
            .into_iter()
            .filter(|c| c.group() != Group::Security)
            .map(|c| (c, Mark::Unknown(Why::Scan)))
            .chain([(Check::Exploited, Mark::Points(0)), (Check::Password, Mark::LeftOut)])
            .collect();
        let all = with(&half);
        assert_eq!(group_points(&all, Group::Wiring), None);
        // 19 of the 25 points that count.
        assert_eq!(group_points(&all, Group::Security), Some(23));
        assert_eq!(score(&all), Some(77));
        let nothing: Vec<_> =
            Check::ALL.into_iter().map(|c| (c, Mark::Unknown(Why::Scan))).collect();
        assert_eq!(score(&with(&nothing)), None);
        assert_eq!(super::tasks(&with(&nothing)), []);
    }
}
