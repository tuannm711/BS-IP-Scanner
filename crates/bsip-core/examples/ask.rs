//! Asks one device what it is and prints everything it said:
//! `cargo run -p bsip-core --example ask -- 192.168.1.1 80,443`

use bsip_core::identify::{conclude, observed, questions};
use bsip_core::probe::Prober;
use bsip_core::scan::{identify, Host, ScanOptions, StopFlag};
use bsip_core::target::parse_ports;
use bsip_core::win::WindowsProber;
use std::net::Ipv4Addr;
use std::time::Instant;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [ip, ports] = &args[..] else { return eprintln!("ask <address> <open ports>") };
    let ip: Ipv4Addr = ip.parse().expect("an address");
    let open_ports = parse_ports(ports).expect("ports");
    let prober = WindowsProber::new().expect("adapters");
    let options = ScanOptions::new(vec![ip], vec![]);
    let names = prober.names(ip, options.name_timeout);
    let ping = prober.ping(ip, options.ping_timeout);
    let mac = prober.is_on_link(ip).then(|| prober.arp(ip)).flatten();
    println!("{:?}", questions(&open_ports, vec![]));
    let host = Host { ip, mac, arp: false, ping, tcp: None, open_ports, names };
    let start = Instant::now();
    let (events, _keep) = std::sync::mpsc::channel();
    let hosts = std::slice::from_ref(&host);
    let told = identify(&options, hosts, &prober, &StopFlag::default(), &events);
    println!("{:.1} s", start.elapsed().as_secs_f32());
    let mut clues = observed(&host, false);
    clues.extend(told.into_values().flatten());
    for clue in &clues {
        println!("  {}: {}", clue.field.code(), clue.text);
    }
    println!("{:#?}", conclude(&clues));
}
