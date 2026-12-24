use sis_core::net::Adapter;

#[test]
fn on_link_follows_the_prefix() {
    let mut adapter = Adapter {
        name: "Ethernet".into(),
        ip: "192.168.1.37".parse().unwrap(),
        prefix: 24,
        mac: None,
        gateway: None,
        dns: vec![],
    };
    assert!(adapter.is_on_link("192.168.1.254".parse().unwrap()));
    assert!(!adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 22;
    assert!(adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 0;
    assert!(adapter.is_on_link("8.8.8.8".parse().unwrap()));
}
