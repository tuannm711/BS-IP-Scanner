use bsip_core::dns::{ptr_answer, ptr_query};
use bsip_core::netbios::{status_answer, status_query};
use bsip_core::text::clean;
use std::net::Ipv4Addr;

const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);

/// Reply to `ptr_query(7, IP, false)` that says `printer.lan`; the owner name is a pointer.
fn dns_reply() -> Vec<u8> {
    let mut data = ptr_query(7, IP, false);
    data[2] = 0x81;
    data[7] = 1;
    data.extend([0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 60, 0, 13]);
    data.extend(b"\x07printer\x03lan\x00");
    data
}

fn netbios_reply() -> Vec<u8> {
    let mut data = status_query(9)[..46].to_vec();
    data[2] = 0x84;
    data.extend([0, 0x21, 0, 1, 0, 0, 0, 0, 0, 0, 2]);
    data.extend(b"WORKGROUP      \x00\x84\x00");
    data.extend(b"PC-KETOAN-01   \x00\x04\x00");
    data.extend([0x00, 0x1D, 0xAA, 1, 2, 3]);
    data
}

#[test]
fn dns_question_is_the_reversed_address() {
    let data = ptr_query(0x1234, IP, false);
    assert_eq!(data[..4], [0x12, 0x34, 1, 0]);
    assert_eq!(&data[12..], b"\x0250\x011\x03168\x03192\x07in-addr\x04arpa\x00\x00\x0c\x00\x01");
    assert_eq!(ptr_query(0, IP, true).last_chunk::<2>(), Some(&[0x80, 1]));
}

#[test]
fn dns_name() {
    assert_eq!(ptr_answer(&dns_reply(), 7).as_deref(), Some("printer.lan"));
    assert_eq!(ptr_answer(&dns_reply(), 8), None, "reply to another question");
    assert_eq!(ptr_answer(&ptr_query(7, IP, false), 7), None, "a question is not a reply");
}

#[test]
fn dns_pointer_circle_ends() {
    let mut data = dns_reply();
    let at = data.len() - 13;
    data[at..at + 2].copy_from_slice(&[0xC0, at as u8]);
    assert_eq!(ptr_answer(&data, 7), None);
}

#[test]
fn netbios_name_and_mac() {
    let (name, mac) = status_answer(&netbios_reply(), 9).unwrap();
    assert_eq!(name.as_deref(), Some("PC-KETOAN-01"), "the group name comes first and is skipped");
    assert_eq!(mac.unwrap().to_string(), "00:1D:AA:01:02:03");
    assert!(status_answer(&netbios_reply(), 10).is_none());
}

#[test]
fn damaged_packets_never_panic() {
    for good in [dns_reply(), netbios_reply()] {
        for len in 0..good.len() {
            let _ = (ptr_answer(&good[..len], 7), status_answer(&good[..len], 9));
        }
        for at in 0..good.len() {
            for value in [0, 0x3F, 0x40, 0xC0, 0xFF] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = (ptr_answer(&bad, 7), status_answer(&bad, 9));
            }
        }
    }
}

#[test]
fn names_from_the_network_are_cleaned() {
    assert_eq!(clean("  a\u{0}b\u{202E}c\r\n").as_deref(), Some("abc"));
    assert_eq!(clean("\u{0}\u{7}  "), None);
    assert_eq!(clean(&"x".repeat(900)).unwrap().len(), 255);
    assert_eq!(clean("Máy in").as_deref(), Some("Máy in"));
}
