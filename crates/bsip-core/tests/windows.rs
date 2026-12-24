//! Uses only this computer: the loopback address and the list of adapters.
#![cfg(windows)]

use bsip_core::diag::{trace, Reached};
use bsip_core::probe::{Echo, Prober};
use bsip_core::scan::StopFlag;
use bsip_core::win::WindowsProber;
use std::net::{Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
const SECOND: Duration = Duration::from_secs(1);

#[test]
fn pings_the_loopback_address() {
    let reply = WindowsProber::new().unwrap().ping(HERE, SECOND).expect("an answer");
    assert!(reply.rtt_ms < 100 && reply.ttl > 0);
}

#[test]
fn tells_open_ports_from_closed_ones() {
    let prober = WindowsProber::new().unwrap();
    let listener = TcpListener::bind((HERE, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(prober.connects(HERE, port, SECOND));
    drop(listener);
    let start = Instant::now();
    assert!(!prober.connects(HERE, port, Duration::from_millis(300)));
    assert!(start.elapsed() < Duration::from_secs(1), "the time limit holds");
}

#[test]
fn adapters_make_sense() {
    for adapter in WindowsProber::new().unwrap().adapters() {
        assert!(!adapter.name.is_empty());
        assert!((1..=32).contains(&adapter.prefix));
        assert!(!adapter.ip.is_loopback());
        assert!(adapter.contains(adapter.ip));
    }
}

#[test]
fn knows_its_own_mac_address() {
    let prober = WindowsProber::new().unwrap();
    for adapter in prober.adapters().iter().filter(|a| a.mac.is_some()) {
        assert_eq!(prober.arp(adapter.ip), adapter.mac);
    }
}

#[test]
fn this_computer_knows_its_own_name() {
    let prober = WindowsProber::new().unwrap();
    let Some(own) = prober.adapters().first().map(|a| a.ip) else { return };
    let names = prober.names(own, Duration::from_millis(50));
    assert_eq!(names.netbios, std::env::var("COMPUTERNAME").ok());
}

#[test]
fn an_echo_is_measured_exactly() {
    let prober = WindowsProber::new().unwrap();
    let (from, ms, echo) = prober.echo(HERE, 128, SECOND).expect("an answer");
    assert_eq!((from, echo), (HERE, Echo::Target));
    assert!(ms > 0.0 && ms < 100.0);
}

#[test]
fn the_way_to_this_computer_has_one_hop() {
    let mut hops = vec![];
    let prober = WindowsProber::new().unwrap();
    let reached = trace(HERE, &prober, &StopFlag::default(), |hop| hops.push(hop));
    assert_eq!((reached, hops.len(), hops[0].ip), (Reached::Target, 1, Some(HERE)));
}
