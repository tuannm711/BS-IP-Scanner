//! Wake-on-LAN: asks a computer that is switched off to start.

use crate::mac::Mac;
use crate::net::Adapter;
use std::io;
use std::net::{Ipv4Addr, UdpSocket};

/// Six times FF and then the MAC address sixteen times.
pub fn packet(mac: Mac) -> [u8; 102] {
    let mut out = [0xFF; 102];
    for part in out[6..].chunks_mut(6) {
        part.copy_from_slice(&mac.0);
    }
    out
}

/// The last address of the subnet, which every device in it listens to.
fn broadcast(adapter: &Adapter) -> Ipv4Addr {
    let mask = u32::MAX.checked_shl(32 - u32::from(adapter.prefix.min(32))).unwrap_or(0);
    Ipv4Addr::from(u32::from(adapter.ip) | !mask)
}

/// Sends the packet into every network with hardware addresses. There is no answer: whether the
/// computer starts depends on its settings.
pub fn send(mac: Mac, adapters: &[Adapter]) -> io::Result<()> {
    let mut result = Err(io::ErrorKind::NotConnected.into());
    for adapter in adapters.iter().filter(|a| a.mac.is_some() && a.prefix < 31) {
        let sent = UdpSocket::bind((adapter.ip, 0)).and_then(|socket| {
            socket.set_broadcast(true)?;
            socket.send_to(&packet(mac), (broadcast(adapter), 9))
        });
        if sent.is_ok() || result.is_err() {
            result = sent.map(|_| ());
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_packet_repeats_the_address_sixteen_times() {
        let p = packet(Mac([1, 2, 3, 4, 5, 6]));
        assert_eq!(p[..6], [0xFF; 6]);
        assert!(p[6..].chunks(6).all(|c| c == [1, 2, 3, 4, 5, 6]) && p.len() == 6 + 16 * 6);
    }

    #[test]
    fn it_goes_to_the_whole_subnet_and_needs_a_network() {
        let adapter = Adapter {
            name: String::new(),
            ip: [10, 10, 1, 7].into(),
            prefix: 22,
            mac: None,
            gateway: None,
            dns: vec![],
            dhcp: None,
            wireless: false,
        };
        assert_eq!(broadcast(&adapter), Ipv4Addr::new(10, 10, 3, 255));
        // Without a hardware address, as in a VPN, nothing is sent.
        assert!(send(Mac([1, 2, 3, 4, 5, 6]), &[adapter]).is_err());
    }
}
