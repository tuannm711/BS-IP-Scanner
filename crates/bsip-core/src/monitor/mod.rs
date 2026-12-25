//! What the background service decides. No clock and no network in here: both come from the
//! caller, so that everything can be tested.

pub mod incident;
pub mod notice;
pub mod picture;
pub mod schedule;
pub mod track;

use notice::Kind;
use std::net::Ipv4Addr;

/// So many devices of one site can be watched.
pub const MAX_WATCHED: usize = 200;

/// How one site is watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Monitor {
    pub on: bool,
    /// Seconds between two rounds.
    pub every: u32,
    /// Rounds without an answer until a target counts as lost.
    pub fails: u32,
    pub slow_ms: u32,
    /// Pinged to know whether the internet is there.
    pub internet: Ipv4Addr,
    /// In the quiet hours nothing is told; minutes since midnight.
    pub quiet: bool,
    pub quiet_from: u16,
    pub quiet_to: u16,
    /// What the user wants to be told.
    pub kinds: Vec<Kind>,
    /// Read the switches again and again, after so many minutes.
    pub gear: bool,
    pub gear_every: u32,
    /// Check the security once a week, at a weekday (Monday is 0) and a minute.
    pub safety: bool,
    pub safety_day: u8,
    pub safety_at: u16,
    /// Look after so many minutes whether somebody hands out addresses who does not belong here.
    pub dhcp: bool,
    pub dhcp_every: u32,
    /// Assess the site once a month on a day of the month, with what is known.
    pub assess: bool,
    pub assess_day: u8,
    /// Measure the internet once a week.
    pub speed: bool,
    pub speed_day: u8,
    pub speed_at: u16,
}

impl Default for Monitor {
    fn default() -> Self {
        Self {
            on: false,
            every: 60,
            fails: 3,
            slow_ms: 200,
            internet: Ipv4Addr::new(1, 1, 1, 1),
            quiet: true,
            quiet_from: 22 * 60,
            quiet_to: 6 * 60,
            kinds: Kind::ALL.into_iter().filter(|k| k.is_on_at_first()).collect(),
            gear: true,
            gear_every: 30,
            safety: false,
            safety_day: 0,
            safety_at: 12 * 60,
            dhcp: true,
            dhcp_every: 60,
            assess: true,
            assess_day: 25,
            speed: false,
            speed_day: 6,
            speed_at: 2 * 60,
        }
    }
}

impl Monitor {
    /// The same with every number inside its limits.
    pub fn clamped(mut self) -> Self {
        self.every = self.every.clamp(10, 3_600);
        self.fails = self.fails.clamp(2, 10);
        self.slow_ms = self.slow_ms.clamp(1, 5_000);
        self.gear_every = self.gear_every.clamp(5, 1_440);
        self.safety_day %= 7;
        self.safety_at %= schedule::DAY_MINUTES;
        self.dhcp_every = self.dhcp_every.clamp(10, 1_440);
        // Every month has 28 days.
        self.assess_day = self.assess_day.clamp(1, 28);
        self.speed_day %= 7;
        self.speed_at %= schedule::DAY_MINUTES;
        self.quiet_from %= schedule::DAY_MINUTES;
        self.quiet_to %= schedule::DAY_MINUTES;
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Goal {
    Internet,
    Gateway,
    Device(i64),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Hours {
    #[default]
    Always,
    /// 07:00 to 19:00, Monday to Saturday.
    Work,
}

impl Hours {
    /// `local` is the local time in seconds since 1970.
    pub fn contains(self, local: i64) -> bool {
        let (day, minute) = (schedule::weekday(local), schedule::minute(local));
        self == Hours::Always || day < 6 && (7 * 60..19 * 60).contains(&minute)
    }
}

/// A target that is asked again and again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    pub id: i64,
    pub goal: Goal,
    pub hours: Hours,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn working_hours_end_at_seven_and_leave_out_sunday() {
        // 1970-01-05 was a Monday.
        let at = |day: i64, hour: i64| (4 + day) * 86_400 + hour * 3_600;
        assert!(Hours::Work.contains(at(0, 7)) && Hours::Work.contains(at(5, 18)));
        assert!(!Hours::Work.contains(at(0, 6)) && !Hours::Work.contains(at(0, 19)));
        assert!(!Hours::Work.contains(at(6, 12)) && Hours::Always.contains(at(6, 3)));
    }

    #[test]
    fn limits_are_kept() {
        let wild =
            Monitor { every: 1, fails: 99, slow_ms: 0, quiet_to: 5_000, ..Default::default() };
        let m = wild.clamped();
        assert_eq!((m.every, m.fails, m.slow_ms), (10, 10, 1));
        assert!(m.quiet_to < 1_440);
        assert!(!m.kinds.contains(&Kind::Slow) && m.kinds.contains(&Kind::Lost));
    }
}
