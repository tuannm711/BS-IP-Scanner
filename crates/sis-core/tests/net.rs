use sis_core::mac::Mac;
use sis_core::net::Adapter;

fn adapter() -> Adapter {
    Adapter {
        name: "Ethernet".into(),
        ip: "192.168.1.37".parse().unwrap(),
        prefix: 24,
        mac: Some(Mac([0, 0x1D, 0xAA, 1, 2, 3])),
        gateway: None,
        dns: vec![],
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
