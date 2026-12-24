use bsip_core::identity::{Index, Match};
use bsip_core::mac::Mac;
use std::net::Ipv4Addr;

const A: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 1);
const B: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 2);
const M: Mac = Mac([0, 1, 2, 3, 4, 5]);
const N: Mac = Mac([0, 1, 2, 3, 4, 6]);

#[test]
fn a_mac_address_beats_the_ip() {
    let mut index = Index::default();
    index.add(1, A, Some(M));
    index.add(2, B, None);
    assert_eq!(index.find(B, Some(M)), Match::Known(1), "2 stays as history");
    assert_eq!(index.find(A, Some(N)), Match::New);
}

#[test]
fn a_first_mac_address_is_adopted_once() {
    let mut index = Index::default();
    index.add(2, B, None);
    assert_eq!(index.find(B, Some(N)), Match::Adopt(2));
    index.add(2, B, Some(N));
    assert_eq!(index.find(B, Some(N)), Match::Known(2));
    assert_eq!(index.find(B, Some(M)), Match::New);
}

#[test]
fn without_a_mac_address_the_last_user_of_the_ip_is_taken() {
    let mut index = Index::default();
    assert_eq!(index.find(A, None), Match::New);
    index.add(1, A, Some(M));
    index.add(2, A, Some(N));
    assert_eq!(index.find(A, None), Match::Known(2));
}
