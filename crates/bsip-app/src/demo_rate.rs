//! The measurements and assessments of the made-up network.

use crate::i18n::now;
use crate::network::{Pair, Waiting};
use crate::rating;
use crate::screens::tools::way::Way;
use bsip_core::assess::{score, Check, Mark};
use bsip_core::dhcp::Offer;
use bsip_core::findings::Kind;
use bsip_core::monitor::Monitor;
use bsip_core::route::{Answer, Route};
use bsip_core::scan::StopFlag;
use bsip_core::speed::{Partner, Progress, Speed, Stage, Trouble};
use bsip_core::store::{Result, Store};
use std::net::Ipv4Addr;
use std::path::Path;
use std::time::Duration;

const DAY: i64 = 86_400;

fn ip(n: u8) -> Ipv4Addr {
    Ipv4Addr::new(192, 168, 1, n)
}

/// The router, and a wireless box that somebody plugged in.
pub fn offers() -> Vec<Offer> {
    let gateway = Offer {
        server: ip(1),
        address: ip(37),
        gateway: Some(ip(1)),
        dns: vec![ip(1), Ipv4Addr::new(8, 8, 8, 8)],
        lease: Some(86_400),
    };
    let other = Ipv4Addr::new(192, 168, 0, 1);
    let stranger = Offer {
        server: ip(88),
        address: Ipv4Addr::new(192, 168, 0, 104),
        gateway: Some(other),
        dns: vec![other],
        lease: Some(7_200),
    };
    vec![gateway, stranger]
}

const INTERNET: Speed =
    Speed { down: 212.0, up: 198.0, delay: Some(12.0), busy: Some(86.0), loss: Some(0.0) };
const PAIR: Speed =
    Speed { down: 94.0, up: 94.0, delay: Some(1.0), busy: Some(3.0), loss: Some(0.0) };

/// Tells the progress, and needs `seconds` for it.
fn measure(
    end: Speed,
    seconds: u64,
    stop: &StopFlag,
    tell: &dyn Fn(Progress),
) -> std::result::Result<Speed, Trouble> {
    const STEPS: u32 = 50;
    for i in 0..STEPS {
        if stop.is_set() {
            return Err(Trouble::Stopped);
        }
        let done = i as f32 / STEPS as f32;
        let wave = 0.9 + (i * i % 11) as f32 * 0.02;
        let (stage, mbps) = match done {
            d if d < 0.1 => (Stage::Delay, 0.0),
            d if d < 0.55 => (Stage::Down, end.down * wave),
            _ => (Stage::Up, end.up * wave),
        };
        tell(Progress { stage, mbps, done });
        std::thread::sleep(Duration::from_millis(seconds * 1_000 / u64::from(STEPS)));
    }
    Ok(end)
}

pub fn internet(
    seconds: u64,
    stop: &StopFlag,
    tell: &dyn Fn(Progress),
) -> std::result::Result<Speed, Trouble> {
    measure(INTERNET, seconds, stop, tell)
}

pub fn partner() -> Partner {
    Partner { ip: ip(142), name: "PC-KHO-02".into() }
}

pub fn measure_with(
    at: Ipv4Addr,
    code: &str,
    seconds: u64,
    stop: &StopFlag,
    tell: &dyn Fn(Progress),
) -> Pair {
    if at != partner().ip {
        return Err(Trouble::NoAnswer);
    }
    if code != "482913" {
        return Err(Trouble::WrongCode);
    }
    Ok((partner(), measure(PAIR, seconds, stop, tell)?))
}

/// Nobody comes; the code can be looked at.
pub fn wait_for(stop: &StopFlag, tell: &(dyn Fn(Waiting) + Sync)) -> Pair {
    tell(Waiting::Code("482913".into()));
    while !stop.is_set() {
        std::thread::sleep(Duration::from_millis(50));
    }
    Err(Trouble::Stopped)
}

/// A quarter of an hour on the way to a server, with trouble behind the second hop.
pub fn way() -> Way {
    let target = Ipv4Addr::new(8, 8, 8, 8);
    let mut route = Route::default();
    for second in 0..900u32 {
        let wave = (second * second * 7 + second * 13) % 11;
        let is_bad = second > 500 && (second * 7 + second / 9) % 13 < 2;
        let hop = |number: u8, at: [u8; 4], ms: f32, name: Option<&str>| Answer {
            number,
            ip: (!is_bad || number == 1).then(|| at.into()),
            ms: (!is_bad || number == 1).then_some(ms + wave as f32 * 0.2),
            name: name.filter(|_| second == 0).map(String::from),
        };
        let slow = if second > 500 { 16.0 } else { 0.0 };
        route.add(
            second,
            &[
                hop(1, [192, 168, 1, 1], 0.6, Some("GW-VIGOR")),
                hop(2, [100, 64, 0, 1], 2.9 + slow, None),
                hop(3, [203, 0, 113, 1], 4.0 + slow, None),
                Answer { number: 4, ip: None, ms: None, name: None },
                hop(5, [203, 0, 113, 14], 11.7 + slow, None),
                hop(6, target.octets(), 13.6 + slow, Some("dns.google")),
            ],
        );
    }
    Way::made("8.8.8.8", target, route)
}

/// Speeds, servers and three assessments; the last one was twenty minutes ago.
pub fn fill(path: &Path) -> Result<()> {
    let mut store = Store::open(path)?;
    let site = store.sites()?.iter().find(|s| s.name == "Văn phòng chính").map_or(0, |s| s.id);
    let time = now();
    let monitor = store.monitor(site)?;
    store.save_monitor(site, &Monitor { dhcp_every: 60, ..monitor })?;
    store.save_plan(site, Some(300.0), Some(300.0))?;
    store.save_range(site, Some((ip(100), ip(140))))?;
    let slower = |down, up| Speed { down, up, ..INTERNET };
    store.save_speed(site, None, &slower(287.0, 262.0), false, time - 60 * DAY)?;
    store.save_speed(site, None, &slower(241.0, 230.0), false, time - 30 * DAY)?;
    store.save_speed(site, Some(&partner()), &PAIR, false, time - 3 * 3_600)?;
    rating::keep_internet(&mut store, site, &INTERNET, false, time - 40 * 60)?;
    store.save_offers(site, &offers()[..1], time - 5 * DAY)?;
    let found = crate::searching::Found { offers: offers(), blocked: false };
    if let Some(site) = store.sites()?.iter().find(|s| s.id == site) {
        crate::searching::keep(&mut store, site, &found, time - 18 * 60)?;
    }
    let known = crate::demo_guard::known();
    rating::assess(&mut store, site, None, known.as_ref(), time - 15 * 60)?;
    let Some(last) = store.assessments(site, 1)?.pop() else { return Ok(()) };
    let worse: [&[Check]; 2] = [
        &[Check::Names],
        &[Check::PortErrors, Check::Watched, Check::Strangers, Check::Telnet],
    ];
    let mut outcomes = last.outcomes;
    for (i, checks) in worse.into_iter().enumerate() {
        for o in &mut outcomes {
            // What was slower or stranger came only lately.
            if i == 0 && matches!(o.check, Check::Plan | Check::OneServer) {
                o.mark = Mark::Points(o.check.points());
            } else if checks.contains(&o.check) {
                o.mark = Mark::Points(0);
            }
        }
        let score = score(&outcomes);
        store.save_assessment(site, score, &outcomes, time - 30 * DAY * (i as i64 + 1))?;
        if let (0, Some(before), Some(now)) = (i, score, last.score) {
            let detail = format!("{before}/{now}");
            store.add_news(site, Kind::Score, None, "", &detail, time - 15 * 60)?;
        }
    }
    Ok(())
}
