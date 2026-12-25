//! Scans from the command line, to try the engine before there is an app:
//! `cargo run --release -p bsip-core --example scan -- 192.168.1.0/24 [ports]`
//! Only scan networks you are allowed to scan.

use bsip_core::scan::{run, ScanEvent, ScanOptions, StopFlag};
use bsip_core::win::WindowsProber;
use bsip_core::{oui, target};
use std::error::Error;
use std::sync::mpsc::channel;
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let prober = WindowsProber::new()?;
    let Some(range) = args.next() else {
        for a in prober.adapters() {
            println!("{}: {}/{} gateway {:?} dns {:?}", a.name, a.ip, a.prefix, a.gateway, a.dns);
        }
        return Ok(());
    };
    let ports = match args.next() {
        Some(text) => target::parse_ports(&text)?,
        None => target::COMMON_PORTS.to_vec(),
    };
    let targets = target::parse_targets(&range, "")?;
    if let Some(ip) = targets.iter().find(|ip| !target::is_internal(**ip)) {
        return Err(format!("{ip} is on the internet; only internal networks are scanned").into());
    }
    let mut options = ScanOptions::new(targets, ports);
    options.gateway = prober.adapters().iter().find_map(|a| a.gateway);

    let start = Instant::now();
    let (tx, rx) = channel();
    let printer = std::thread::spawn(move || {
        for event in rx {
            if let ScanEvent::Progress { phase, done, total } = event {
                if done == total {
                    eprintln!("{:>5.1} s  {phase:?} {done}/{total}", start.elapsed().as_secs_f32());
                }
            }
        }
    });
    let report = run(&options, &prober, &StopFlag::default(), &tx);
    drop(tx);
    printer.join().expect("printer thread");

    for h in &report.hosts {
        let mac = h.mac.or(h.names.netbios_mac);
        println!(
            "{:<15} {:<17} {:<28.28} {:<24.24} {:?}",
            h.ip.to_string(),
            mac.map(|m| m.to_string()).unwrap_or_default(),
            mac.and_then(oui::vendor).unwrap_or_default(),
            h.names.best().unwrap_or_default(),
            h.open_ports,
        );
    }
    println!("{} hosts in {:.1} s", report.hosts.len(), start.elapsed().as_secs_f32());
    Ok(())
}
