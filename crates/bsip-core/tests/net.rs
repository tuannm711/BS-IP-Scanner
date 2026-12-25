use bsip_core::mac::Mac;
use bsip_core::net::{dns_server_for, Adapter};

fn adapter() -> Adapter {
    Adapter {
        name: "Ethernet".into(),
        ip: "192.168.1.37".parse().unwrap(),
        prefix: 24,
        mac: Some(Mac([0, 0x1D, 0xAA, 1, 2, 3])),
        gateway: None,
        dns: vec![],
        dhcp: None,
        wireless: false,
    }
}

#[test]
fn on_link_follows_the_prefix() {
    let mut adapter = adapter();
    assert!(adapter.is_on_link("192.168.1.254".parse().unwrap()));
    assert!(!adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 22;
    assert!(adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 0;
    assert!(adapter.is_on_link("8.8.8.8".parse().unwrap()));
}

#[test]
fn arp_does_not_work_over_a_vpn() {
    let vpn = Adapter { mac: None, ..adapter() };
    let other_end = "192.168.1.1".parse().unwrap();
    assert!(vpn.contains(other_end));
    assert!(!vpn.is_on_link(other_end), "without ARP the scan has to rely on ping");
}

#[test]
fn internal_addresses_are_not_told_to_public_dns_servers() {
    let (inside, outside) = ("192.168.1.9".parse().unwrap(), "8.8.4.4".parse().unwrap());
    let public = "1.1.1.1".parse().unwrap();
    let own = "192.168.1.2".parse().unwrap();
    let mut adapters = [adapter()];
    assert_eq!(dns_server_for(&adapters, inside), None);
    adapters[0].dns = vec![public];
    assert_eq!(dns_server_for(&adapters, inside), None);
    assert_eq!(dns_server_for(&adapters, outside), Some(public));
    adapters[0].dns = vec![public, own];
    assert_eq!(dns_server_for(&adapters, inside), Some(own));
}
