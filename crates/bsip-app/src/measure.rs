//! Continuous ping, traceroute and the way watched over time. Each measurement has a thread of
//! its own and tells the window what it saw.

use crate::network::Network;
use bsip_core::diag::{trace, Hop, Reached};
use bsip_core::probe::{Echo, Prober};
use bsip_core::route::{self, Answer};
use bsip_core::scan::StopFlag;
use std::net::{Ipv4Addr, SocketAddr, ToSocketAddrs};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

const EVERY: Duration = Duration::from_secs(1);

/// What a measurement tells; `id` is the one it was started with.
#[derive(Debug)]
pub enum News {
    /// Where the typed name leads to. Without an address the measurement has ended.
    Found { id: u64, ip: Option<Ipv4Addr>, name: Option<String> },
    /// One ping, sent at this time. None when it was not answered.
    Ping { id: u64, at: Instant, ms: Option<f32> },
    Hop { id: u64, hop: Hop },
    Traced { id: u64, reached: Reached },
    /// How all hops of a watched way answered in one round.
    Round { id: u64, answers: Vec<Answer> },
}

/// The address the user means, and its name. An address on many devices is none.
fn find(text: &str, prober: &dyn Prober) -> Option<(Ipv4Addr, Option<String>)> {
    let typed: Option<Ipv4Addr> = text.parse().ok();
    let ip = match typed {
        Some(ip) => ip,
        None => (text, 0).to_socket_addrs().ok()?.find_map(|a| match a {
            SocketAddr::V4(a) => Some(*a.ip()),
            SocketAddr::V6(_) => None,
        })?,
    };
    if ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() {
        return None;
    }
    let name = match typed {
        Some(_) => prober.dns_name(ip, EVERY),
        None => Some(text.to_string()),
    };
    Some((ip, name))
}

/// Finds the address and reports it. None when there is nothing to measure.
fn begin(id: u64, text: &str, prober: &dyn Prober, tell: &dyn Fn(News)) -> Option<Ipv4Addr> {
    let found = find(text, prober);
    let ip = found.as_ref().map(|(ip, _)| *ip);
    tell(News::Found { id, ip, name: found.and_then(|(_, name)| name) });
    ip
}

/// Pings once a second until the other end of `stop` is gone.
pub fn ping(id: u64, text: &str, network: &dyn Network, stop: &Receiver<()>, tell: impl Fn(News)) {
    let Ok(prober) = network.prober() else {
        return tell(News::Found { id, ip: None, name: None });
    };
    let Some(ip) = begin(id, text, prober.as_ref(), &tell) else { return };
    loop {
        let at = Instant::now();
        let ms = match prober.echo(ip, 128, EVERY) {
            Some((_, ms, Echo::Target)) => Some(ms),
            _ => None,
        };
        tell(News::Ping { id, at, ms });
        let rest = EVERY.saturating_sub(at.elapsed());
        if stop.recv_timeout(rest) != Err(RecvTimeoutError::Timeout) {
            return;
        }
    }
}

pub fn way(id: u64, text: &str, network: &dyn Network, stop: &StopFlag, tell: impl Fn(News)) {
    let Ok(prober) = network.prober() else {
        return tell(News::Found { id, ip: None, name: None });
    };
    let Some(ip) = begin(id, text, prober.as_ref(), &tell) else { return };
    let reached = trace(ip, prober.as_ref(), stop, |hop| tell(News::Hop { id, hop }));
    tell(News::Traced { id, reached });
}

/// Asks every hop once a second until it is stopped.
pub fn watch(id: u64, text: &str, network: &dyn Network, stop: &StopFlag, tell: impl Fn(News)) {
    let Ok(prober) = network.prober() else {
        return tell(News::Found { id, ip: None, name: None });
    };
    let Some(ip) = begin(id, text, prober.as_ref(), &tell) else { return };
    let show = |answers| tell(News::Round { id, answers });
    route::watch(ip, prober.as_ref(), stop, EVERY, show);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::WindowsNetwork;
    use std::sync::Mutex;

    /// By hand only: measures the real internet, to be compared with `ping` and `tracert`.
    #[test]
    #[ignore = "needs the internet, and a few hundred MB"]
    fn the_real_internet_is_measured() {
        let (target, network) = ("1.1.1.1", WindowsNetwork);
        let news = Mutex::new(vec![]);
        let tell = |n: News| news.lock().unwrap().push(n);
        let (end, stop) = std::sync::mpsc::channel();
        std::thread::scope(|scope| {
            scope.spawn(move || ping(1, target, &WindowsNetwork, &stop, tell));
            std::thread::sleep(Duration::from_secs(20));
            drop(end);
        });
        let answers: Vec<Option<f32>> = std::mem::take(&mut *news.lock().unwrap())
            .into_iter()
            .filter_map(|n| if let News::Ping { ms, .. } = n { Some(ms) } else { None })
            .collect();
        let good: Vec<f32> = answers.iter().flatten().copied().collect();
        let average = good.iter().sum::<f32>() / good.len().max(1) as f32;
        println!("ping: {} of {} answered, {average:.1} ms", good.len(), answers.len());

        way(2, target, &network, &StopFlag::default(), tell);
        for n in std::mem::take(&mut *news.lock().unwrap()) {
            match n {
                News::Hop { hop, .. } => println!("{:2} {:?} {:?}", hop.number, hop.ip, hop.times),
                News::Traced { reached, .. } => println!("{reached:?}"),
                _ => {}
            }
        }

        let (flag, mut seen) = (StopFlag::default(), route::Route::default());
        std::thread::scope(|scope| {
            scope.spawn(|| watch(3, target, &network, &flag, tell));
            std::thread::sleep(Duration::from_secs(30));
            flag.stop();
        });
        for n in std::mem::take(&mut *news.lock().unwrap()) {
            if let News::Round { answers, .. } = n {
                seen.add(seen.now + 1, &answers);
            }
        }
        println!("way: {} hops, {} rounds, {:?}", seen.points.len(), seen.rounds, seen.verdict());

        let speed = network.internet(&StopFlag::default(), &|_| {}).unwrap();
        println!("{speed:?}, Wi-Fi: {}", crate::rating::is_wireless(&network));
        assert!(!good.is_empty() && speed.down > 0.0 && speed.up > 0.0);
    }
}
