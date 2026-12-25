//! Sends the one question of DHCP and listens for the offers.

use crate::dhcp::{discover, offer, Offer};
use crate::mac::Mac;
use crate::profile::vault::random;
use crate::scan::StopFlag;
use std::io;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::os::windows::io::FromRawSocket;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinSock::{
    bind, setsockopt, WSASocketW, AF_INET, INVALID_SOCKET, IN_ADDR, IN_ADDR_0, SOCKADDR_IN,
    SOCK_DGRAM, SOL_SOCKET, SO_REUSEADDR, WSA_FLAG_NO_HANDLE_INHERIT, WSA_FLAG_OVERLAPPED,
};

/// Packets to everybody get lost easily, so the question goes out again after these times.
const AGAIN: [Duration; 3] =
    [Duration::ZERO, Duration::from_secs(2), Duration::from_secs(5)];
const MOST: usize = 32;

/// A socket at a port that the DHCP client of Windows may use as well.
fn shared(ip: Ipv4Addr, port: u16) -> io::Result<UdpSocket> {
    // The standard library starts Winsock with its first socket.
    drop(UdpSocket::bind((Ipv4Addr::LOCALHOST, 0))?);
    // SAFETY: the structures live during the calls and have the sizes that are given. The socket
    // belongs to `UdpSocket` from the start, which closes it on every way out.
    unsafe {
        // Without the second one the time limit of a read does nothing.
        let flags = WSA_FLAG_NO_HANDLE_INHERIT | WSA_FLAG_OVERLAPPED;
        let raw = WSASocketW(
            AF_INET.into(), SOCK_DGRAM, 0, std::ptr::null(), 0, flags,
        );
        if raw == INVALID_SOCKET {
            return Err(io::Error::last_os_error());
        }
        let socket = UdpSocket::from_raw_socket(raw as _);
        let on = 1u32.to_ne_bytes();
        if setsockopt(raw, SOL_SOCKET, SO_REUSEADDR, on.as_ptr(), 4) != 0 {
            return Err(io::Error::last_os_error());
        }
        let address = SOCKADDR_IN {
            sin_family: AF_INET,
            sin_port: port.to_be(),
            sin_addr: IN_ADDR { S_un: IN_ADDR_0 { S_addr: super::raw(ip) } },
            sin_zero: [0; 8],
        };
        let size = std::mem::size_of::<SOCKADDR_IN>() as i32;
        if bind(raw, (&address as *const SOCKADDR_IN).cast(), size) != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(socket)
    }
}

/// Asks from `own` and collects the offers until the time is up. Every server is listed once.
pub fn offers(
    own: SocketAddrV4,
    mac: Mac,
    to: SocketAddrV4,
    wait: Duration,
    stop: &StopFlag,
) -> io::Result<Vec<Offer>> {
    let socket = shared(*own.ip(), own.port())?;
    socket.set_broadcast(true)?;
    let xid = u32::from_ne_bytes(random());
    let question = discover(xid, mac);
    let (start, mut asked, mut buffer) = (Instant::now(), 0, vec![0; 2_048]);
    let mut out: Vec<Offer> = vec![];
    while start.elapsed() < wait && !stop.is_set() && out.len() < MOST {
        if AGAIN.get(asked).is_some_and(|at| start.elapsed() >= *at) {
            let sent = socket.send_to(&question, to);
            // The first one has to go out, or nobody was asked at all.
            if asked == 0 {
                sent?;
            }
            asked += 1;
        }
        let left = wait.saturating_sub(start.elapsed()).min(Duration::from_millis(200));
        socket.set_read_timeout(Some(left.max(Duration::from_millis(1))))?;
        let Ok((len, from)) = socket.recv_from(&mut buffer) else { continue };
        let std::net::IpAddr::V4(from) = from.ip() else { continue };
        if let Some(new) = offer(&buffer[..len], xid, mac, from) {
            if !out.iter().any(|o| o.server == new.server) {
                out.push(new);
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dhcp::tests::{answer, MAC};

    #[test]
    fn two_servers_answer_on_this_computer() {
        let server = UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let to = match server.local_addr().unwrap() {
            std::net::SocketAddr::V4(a) => a,
            _ => unreachable!(),
        };
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 2_048];
            let (len, from) = server.recv_from(&mut buffer).unwrap();
            let question = &buffer[..len];
            let one = answer(question, [10, 0, 0, 1], [10, 0, 0, 50], [10, 0, 0, 1]);
            let two = answer(question, [10, 0, 0, 88], [10, 9, 0, 50], [10, 9, 0, 1]);
            for reply in [&one[..], &one[..], b"noise", &two[..]] {
                server.send_to(reply, from).unwrap();
            }
        });
        let own = SocketAddrV4::new(Ipv4Addr::LOCALHOST, 0);
        let wait = Duration::from_millis(700);
        let got = offers(own, MAC, to, wait, &StopFlag::default()).unwrap();
        thread.join().unwrap();
        let servers: Vec<_> = got.iter().map(|o| o.server.octets()[3]).collect();
        assert_eq!(servers, [1, 88]);
    }

    #[test]
    fn the_port_can_be_shared() {
        let one = shared(Ipv4Addr::LOCALHOST, 0).unwrap();
        let port = one.local_addr().unwrap().port();
        assert!(shared(Ipv4Addr::LOCALHOST, port).is_ok());
    }
}
