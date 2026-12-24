//! When to scan. All times are local seconds since 1970, so nothing here knows about time zones.

pub const DAY_MINUTES: u16 = 1_440;
const DAY: i64 = 86_400;
/// A scan that was missed is caught up within this time, not later.
const LATE: i64 = 3_600;

/// Monday is 0.
pub fn weekday(local: i64) -> u8 {
    // 1970-01-01 was a Thursday.
    (local.div_euclid(DAY) + 3).rem_euclid(7) as u8
}

/// Minutes since midnight.
pub fn minute(local: i64) -> u16 {
    (local.rem_euclid(DAY) / 60) as u16
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum How {
    /// Only which addresses are used.
    Find,
    Full,
    Gentle,
}

impl How {
    pub const ALL: [How; 3] = [How::Find, How::Full, How::Gentle];

    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        match self {
            How::Find => "find",
            How::Full => "full",
            How::Gentle => "gentle",
        }
    }
}

/// Times are minutes since midnight. `days` has one bit per weekday, Monday first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Often { every: u16, from: u16, to: u16, days: u8 },
    Daily { at: u16 },
    Weekly { day: u8, at: u16 },
}

impl Repeat {
    /// As it is kept in the database. Never change the form.
    pub fn code(self) -> String {
        match self {
            Repeat::Often { every, from, to, days } => format!("often {every} {from} {to} {days}"),
            Repeat::Daily { at } => format!("daily {at}"),
            Repeat::Weekly { day, at } => format!("weekly {day} {at}"),
        }
    }

    pub fn from_code(text: &str) -> Option<Self> {
        let mut words = text.split(' ');
        let name = words.next()?;
        let numbers: Vec<u16> = words.map(|w| w.parse().ok()).collect::<Option<_>>()?;
        let repeat = match (name, numbers.as_slice()) {
            ("often", &[every, from, to, days]) => {
                Repeat::Often { every, from, to, days: u8::try_from(days).ok()? }
            }
            ("daily", &[at]) => Repeat::Daily { at },
            ("weekly", &[day, at]) => Repeat::Weekly { day: u8::try_from(day).ok()?, at },
            _ => return None,
        };
        repeat.is_valid().then_some(repeat)
    }

    pub fn is_valid(self) -> bool {
        match self {
            Repeat::Often { every, from, to, days } => {
                every >= 5 && from <= to && to < DAY_MINUTES && days & 0x7f != 0
            }
            Repeat::Daily { at } => at < DAY_MINUTES,
            Repeat::Weekly { day, at } => day < 7 && at < DAY_MINUTES,
        }
    }

    /// The minutes of a weekday at which it runs.
    fn slots(self, weekday: u8) -> Vec<u16> {
        match self {
            Repeat::Often { every, from, to, days } if days >> weekday & 1 == 1 => {
                (from..=to).step_by(every.max(1).into()).collect()
            }
            Repeat::Daily { at } => vec![at],
            Repeat::Weekly { day, at } if day == weekday => vec![at],
            _ => vec![],
        }
    }

    /// The first time after `after`.
    pub fn next(self, after: i64) -> Option<i64> {
        let today = after.div_euclid(DAY);
        (today..=today + 7).find_map(|day| {
            let slots = self.slots(weekday(day * DAY)).into_iter();
            slots.map(|m| day * DAY + i64::from(m) * 60).find(|time| *time > after)
        })
    }

    /// How many times on a day on which it runs.
    pub fn per_day(self) -> usize {
        (0..7).map(|day| self.slots(day).len()).max().unwrap_or(0)
    }

    /// Is a scan to be started now? `last` is when the last one started.
    pub fn is_due(self, last: i64, now: i64) -> bool {
        self.next(last.max(now - LATE)).is_some_and(|time| time <= now)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Schedule {
    /// 0 until it is saved.
    pub id: i64,
    pub on: bool,
    pub how: How,
    /// One range of the site as it is written there. Empty means all of them.
    pub range: String,
    pub repeat: Repeat,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Monday 1970-01-05 plus days, hours and minutes.
    fn at(day: i64, hour: i64, minute: i64) -> i64 {
        (4 + day) * DAY + hour * 3_600 + minute * 60
    }

    const OFTEN: Repeat = Repeat::Often { every: 30, from: 420, to: 1_140, days: 0b0011_1111 };

    #[test]
    fn several_times_a_day() {
        assert_eq!(OFTEN.per_day(), 25);
        assert_eq!(OFTEN.next(at(0, 16, 1)), Some(at(0, 16, 30)));
        assert_eq!(OFTEN.next(at(0, 16, 30)), Some(at(0, 17, 0)));
        assert_eq!(OFTEN.next(at(0, 19, 0)), Some(at(1, 7, 0)), "the next morning");
        assert_eq!(OFTEN.next(at(5, 19, 0)), Some(at(7, 7, 0)), "not on Sunday");
    }

    #[test]
    fn once_a_day_and_once_a_week() {
        let daily = Repeat::Daily { at: 1_080 };
        assert_eq!(daily.next(at(2, 17, 59)), Some(at(2, 18, 0)));
        assert_eq!(daily.next(at(2, 18, 0)), Some(at(3, 18, 0)));
        let weekly = Repeat::Weekly { day: 6, at: 120 };
        assert_eq!(weekly.next(at(0, 0, 0)), Some(at(6, 2, 0)));
        assert_eq!(weekly.next(at(6, 2, 0)), Some(at(13, 2, 0)));
    }

    #[test]
    fn a_missed_scan_is_caught_up_for_an_hour() {
        let daily = Repeat::Daily { at: 1_080 };
        let yesterday = at(0, 18, 0);
        assert!(!daily.is_due(yesterday, at(1, 17, 59)));
        assert!(daily.is_due(yesterday, at(1, 18, 0)));
        assert!(daily.is_due(yesterday, at(1, 18, 50)), "the computer was off");
        assert!(!daily.is_due(at(1, 18, 50), at(1, 18, 55)), "not twice");
        assert!(!daily.is_due(yesterday, at(1, 19, 1)), "too late");
    }

    #[test]
    fn the_database_keeps_every_form_and_refuses_others() {
        for r in [OFTEN, Repeat::Daily { at: 0 }, Repeat::Weekly { day: 6, at: 1_439 }] {
            assert_eq!(Repeat::from_code(&r.code()), Some(r));
        }
        for bad in ["", "daily", "daily 1440", "often 0 0 0 1", "often 30 9 8 1", "weekly 7 0",
            "often 30 1 2 0", "daily x", "monthly 1"]
        {
            assert_eq!(Repeat::from_code(bad), None, "{bad}");
        }
    }
}
