use bsip_core::mac::Mac;
use bsip_core::site::{Presence, Range, Site, Vlan};
use bsip_core::target::TargetError;

fn range(include: &str, exclude: &str) -> Range {
    Range { include: include.into(), exclude: exclude.into() }
}
fn vlan(number: u16, subnet: &str) -> Vlan {
    Vlan { number, subnet: subnet.into(), ..Vlan::default() }
}

#[test]
fn targets_of_all_ranges() {
    let mut site = Site::default();
    assert_eq!(site.targets(), Err(TargetError::Empty));
    site.ranges = vec![range("192.168.1.0/24", ""), range("192.168.20.0/24", "192.168.20.200-210")];
    assert_eq!(site.targets().unwrap().len(), 254 + 243);
    site.ranges.push(range("10.0.0.x", ""));
    assert_eq!(site.targets(), Err(TargetError::Invalid("10.0.0.x".into())));
}

#[test]
fn too_many_addresses_together() {
    let ranges = vec![range("10.1.0.0/16", ""), range("10.2.0.0/16", "")];
    assert_eq!(Site { ranges, ..Site::default() }.targets(), Err(TargetError::TooMany));
}

#[test]
fn the_smallest_subnet_gives_the_vlan() {
    let vlans = vec![vlan(1, "10.0.0.0/8"), vlan(20, " 10.0.20.0/24"), vlan(99, "not typed yet")];
    let site = Site { vlans, ..Site::default() };
    let of = |ip: &str| site.vlan_of(ip.parse().unwrap()).map(|v| v.number);
    assert_eq!(of("10.0.20.0"), Some(20));
    assert_eq!(of("10.0.20.255"), Some(20));
    assert_eq!(of("10.0.21.1"), Some(1));
    assert_eq!(of("192.168.1.1"), None);
}

#[test]
fn the_gateway_tells_the_site() {
    let (own, other) = (Mac([0, 1, 2, 3, 4, 5]), Mac([0, 1, 2, 3, 4, 6]));
    let mut site = Site { gateway_mac: Some(own), ..Site::default() };
    assert_eq!(site.presence(Some(own)), Presence::Here);
    assert_eq!(site.presence(Some(other)), Presence::Elsewhere);
    assert_eq!(site.presence(None), Presence::Unclear);
    site.gateway_mac = None;
    assert_eq!(site.presence(Some(own)), Presence::Unclear);
}

#[test]
fn a_virtual_router_address_does_not_tell_the_site() {
    let (vrrp, glbp) = ("00:00:5E:00:01:01", "00:07:B4:00:01:01");
    for shared in [vrrp, glbp, "00:00:0C:07:AC:01", "00:00:0C:9F:F0:01"] {
        let mac: Mac = shared.parse().unwrap();
        let site = Site { gateway_mac: Some(mac), ..Site::default() };
        assert_eq!(site.presence(Some(mac)), Presence::Unclear, "{shared}");
        let other = Some(Mac([0, 1, 2, 3, 4, 5]));
        assert_eq!(site.presence(other), Presence::Elsewhere, "{shared}");
    }
    let cisco: Mac = "00:00:0C:12:34:56".parse().unwrap();
    let site = Site { gateway_mac: Some(cisco), ..Site::default() };
    assert_eq!(site.presence(Some(cisco)), Presence::Here);
}
