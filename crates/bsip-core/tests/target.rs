use bsip_core::target::{
    is_internal, parse_ports, parse_targets, to_text, TargetError, COMMON_PORTS,
};
use std::net::Ipv4Addr;

fn list(include: &str, exclude: &str) -> Vec<String> {
    parse_targets(include, exclude).unwrap().iter().map(Ipv4Addr::to_string).collect()
}

#[test]
fn a_block_leaves_out_network_and_broadcast() {
    let all = list("192.168.1.77/24", "");
    assert_eq!(all.len(), 254);
    assert_eq!((all[0].as_str(), all[253].as_str()), ("192.168.1.1", "192.168.1.254"));
}

#[test]
fn very_small_blocks_keep_every_address() {
    assert_eq!(list("10.0.0.4/31", ""), ["10.0.0.4", "10.0.0.5"]);
    assert_eq!(list("10.0.0.4/32", ""), ["10.0.0.4"]);
}

#[test]
fn ranges_lists_and_duplicates() {
    assert_eq!(list("10.0.0.5-7", ""), ["10.0.0.5", "10.0.0.6", "10.0.0.7"]);
    assert_eq!(list("10.0.0.254-10.0.1.1", "").len(), 4);
    assert_eq!(list("10.0.0.2, 10.0.0.1;10.0.0.2", ""), ["10.0.0.1", "10.0.0.2"]);
}

#[test]
fn exclusions_are_removed() {
    assert_eq!(list("10.0.0.1-5", "10.0.0.2-4"), ["10.0.0.1", "10.0.0.5"]);
    assert_eq!(parse_targets("10.0.0.1", "10.0.0.0/24"), Err(TargetError::Empty));
    let rest = list("10.0.0.0/23", "10.0.0.0/24");
    assert_eq!(rest[0], "10.0.1.0", "an excluded block is excluded up to its last address");
}

#[test]
fn wrong_text_names_the_part() {
    for bad in ["10.0.0.300", "10.0.0.0/33", "10.0.0.9-3", "abc", "10.0.0.1-"] {
        let text = format!("10.0.0.1, {bad}");
        assert_eq!(parse_targets(&text, ""), Err(TargetError::Invalid(bad.into())), "{bad}");
    }
    assert_eq!(parse_targets("  ", ""), Err(TargetError::Empty));
}

#[test]
fn size_limit() {
    assert_eq!(parse_targets("10.0.0.0/16", "").unwrap().len(), 65_534);
    assert_eq!(parse_targets("10.0.0.0/15", ""), Err(TargetError::TooMany));
    assert_eq!(parse_targets("0.0.0.0/0", ""), Err(TargetError::TooMany));
}

#[test]
fn ports() {
    assert_eq!(parse_ports("443, 80 8000-8002,80").unwrap(), [80, 443, 8000, 8001, 8002]);
    assert_eq!(parse_ports("").unwrap(), Vec::<u16>::new());
    for bad in ["0", "70000", "90-80", "http"] {
        assert_eq!(parse_ports(bad), Err(TargetError::Invalid(bad.into())));
    }
    assert!(COMMON_PORTS.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn internal_addresses() {
    for ip in ["10.1.2.3", "172.16.0.1", "192.168.1.1", "100.64.0.1", "169.254.1.1", "127.0.0.1"] {
        assert!(is_internal(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1"] {
        assert!(!is_internal(ip.parse().unwrap()), "{ip}");
    }
}

#[test]
fn addresses_as_short_text() {
    let all = parse_targets("10.0.0.0/24, 10.0.1.7, 10.0.1.9-10", "10.0.0.5").unwrap();
    let text = to_text(&all);
    assert_eq!(text, "10.0.0.1-10.0.0.4,10.0.0.6-10.0.0.254,10.0.1.7,10.0.1.9-10.0.1.10");
    assert_eq!(parse_targets(&text, "").unwrap(), all);
    assert_eq!(to_text(&[]), "");
}

#[test]
fn a_block_is_one_subnet_range_or_address() {
    for good in ["10.0.0.0/8", " 192.168.20.0/24 ", "10.0.0.5-90", "10.0.0.5"] {
        assert!(bsip_core::target::is_block(good), "{good}");
    }
    for bad in ["", "10.0.0.0/33", "kho", "10.0.0.0/24, 10.0.1.0/24"] {
        assert!(!bsip_core::target::is_block(bad), "{bad}");
    }
}
