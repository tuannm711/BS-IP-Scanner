use bsip_core::device::State;
use bsip_core::findings::{check, Before, Kind, Seen, Severity};
use bsip_core::mac::Mac;
use bsip_core::site::{Site, Vlan};
use std::net::Ipv4Addr;

fn ip(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 0, 0, d)
}
fn mac(n: u8) -> Mac {
    Mac([0, 0x1D, 0xAA, 0, 0, n])
}
/// Device 7 at 10.0.0.7 with MAC 7, approved.
fn seen() -> Seen {
    let (ip, mac) = (ip(7), Some(mac(7)));
    Seen { device: 7, ip, mac, is_new: false, state: State::Approved, allowed_vlans: vec![] }
}
fn site() -> Site {
    let vlan = |number, subnet: &str| Vlan { number, subnet: subnet.into(), ..Vlan::default() };
    Site {
        gateway_ip: Some(ip(1)),
        gateway_mac: Some(mac(1)),
        vlans: vec![vlan(1, "10.0.0.0/24"), vlan(20, "10.0.20.0/24")],
        ..Site::default()
    }
}
fn kinds(seen: Seen, before: &Before) -> Vec<(Kind, String)> {
    check(&site(), &[seen], before).into_iter().map(|f| (f.kind, f.detail)).collect()
}

#[test]
fn a_known_device_in_its_place_is_quiet() {
    let mut before = Before::default();
    before.macs.insert(ip(7), mac(7));
    before.fixed.insert(ip(7), 7);
    assert_eq!(kinds(Seen { allowed_vlans: vec![1, 20], ..seen() }, &before), []);
}

#[test]
fn state_and_novelty() {
    let none = Before::default();
    let banned = Seen { state: State::NotAllowed, ..seen() };
    assert_eq!(kinds(banned, &none), [(Kind::NotAllowed, String::new())]);
    let new = Seen { is_new: true, state: State::Unknown, ..seen() };
    assert_eq!(kinds(new, &none), [(Kind::NewDevice, String::new())]);
}

#[test]
fn wrong_vlan_needs_an_approved_device_and_a_known_vlan() {
    let none = Before::default();
    let wrong = Seen { allowed_vlans: vec![20], ..seen() };
    assert_eq!(kinds(wrong.clone(), &none), [(Kind::WrongVlan, "1".into())]);
    assert_eq!(kinds(Seen { state: State::Unknown, ..wrong.clone() }, &none), []);
    let outside = Seen { ip: Ipv4Addr::new(10, 9, 9, 9), ..wrong };
    assert_eq!(kinds(outside, &none), []);
}

#[test]
fn another_mac_is_judged_by_the_address() {
    let mut before = Before::default();
    before.macs.insert(ip(7), mac(8));
    assert_eq!(kinds(seen(), &before), [(Kind::MacChanged, mac(8).to_string())]);
    before.fixed.insert(ip(7), 8);
    assert_eq!(kinds(seen(), &before), [(Kind::FixedIpTaken, String::new())]);

    let gateway = Seen { ip: ip(1), ..seen() };
    assert_eq!(kinds(gateway.clone(), &before), [(Kind::GatewayChanged, mac(1).to_string())]);
    assert_eq!(kinds(Seen { mac: Some(mac(1)), ..gateway.clone() }, &before), []);
    assert_eq!(kinds(Seen { mac: None, ..gateway }, &before), [], "nothing to compare");
}

#[test]
fn codes_differ_and_severity_sorts() {
    let codes: std::collections::HashSet<_> = Kind::ALL.iter().map(|k| k.code()).collect();
    assert_eq!(codes.len(), Kind::ALL.len());
    assert!(Severity::High < Severity::Warning && Severity::Warning < Severity::Information);
}
