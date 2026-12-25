//! Questions to the network through the Windows API. Needs no administrator rights.

mod ask;
pub mod crypt;
pub mod dhcp;
mod http;
pub mod inspect;
mod letters;
pub mod speed;

pub use http::{download, post_form, WebError};
pub use letters::composed;

use crate::identify::{Clue, Question, Told};
use crate::mac::Mac;
use crate::net::{dns_server_for, Adapter};
use crate::probe::{Echo, Names, PingReply, Prober};
use crate::{dns, netbios};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, SendARP,
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, ICMP_ECHO_REPLY,
    IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH, IP_DEST_HOST_UNREACHABLE,
    IP_DEST_NET_UNREACHABLE, IP_DEST_PORT_UNREACHABLE, IP_DEST_PROT_UNREACHABLE,
    IP_OPTION_INFORMATION, IP_SUCCESS, IP_TTL_EXPIRED_TRANSIT,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

/// An address in the byte order Windows wants.
fn raw(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

/// # Safety
/// `address` must come from `GetAdaptersAddresses` called with `AF_INET`.
unsafe fn ipv4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let socket = address.lpSockaddr.cast::<SOCKADDR_IN>();
    if socket.is_null() || (*socket).sin_family != AF_INET {
        return None;
    }
    Some(Ipv4Addr::from((*socket).sin_addr.S_un.S_addr.to_ne_bytes()))
}

/// Connected IPv4 adapters, those with a gateway first.
pub fn adapters() -> io::Result<Vec<Adapter>> {
    /// `IF_TYPE_IEEE80211`
    const WI_FI: u32 = 71;
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16 * 1024u32;
    // u64 keeps the buffer aligned for the structures inside.
    let mut buffer: Vec<u64>;
    loop {
        buffer = vec![0; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast();
        // SAFETY: `first` points to `size` writable bytes.
        match unsafe { GetAdaptersAddresses(AF_INET.into(), flags, null(), first, &mut size) } {
            ERROR_SUCCESS => break,
            ERROR_BUFFER_OVERFLOW => continue,
            232 => return Ok(vec![]), // ERROR_NO_DATA: no adapter at all
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    let mut out = Vec::new();
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = buffer.as_ptr().cast();
    // SAFETY: Windows filled the buffer with a list that ends in a null pointer, and the buffer
    // lives until the end of this function.
    unsafe {
        while let Some(a) = next.as_ref() {
            next = a.Next;
            if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let name: Vec<u16> =
                (0..).map(|i| *a.FriendlyName.add(i)).take_while(|c| *c != 0).collect();
            let gateway = a.FirstGatewayAddress.as_ref().and_then(|g| ipv4(&g.Address));
            let mut dns = Vec::new();
            let mut server = a.FirstDnsServerAddress;
            while let Some(s) = server.as_ref() {
                dns.extend(ipv4(&s.Address));
                server = s.Next;
            }
            let dhcp = ipv4(&a.Dhcpv4Server);
            let wireless = a.IfType == WI_FI;
            let mac = (a.PhysicalAddressLength == 6)
                .then(|| a.PhysicalAddress[..6].try_into().ok().and_then(Mac::from_device))
                .flatten();
            let mut unicast = a.FirstUnicastAddress;
            while let Some(u) = unicast.as_ref() {
                unicast = u.Next;
                if let Some(ip) = ipv4(&u.Address) {
                    out.push(Adapter {
                        name: String::from_utf16_lossy(&name),
                        ip,
                        prefix: u.OnLinkPrefixLength,
                        mac,
                        gateway,
                        dns: dns.clone(),
                        dhcp,
                        wireless,
                    });
                }
            }
        }
    }
    out.sort_by_key(|a| a.gateway.is_none());
    Ok(out)
}

/// Sends `question` and returns the first datagram the same address sends back.
fn ask(to: SocketAddr, question: &[u8], timeout: Duration) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(to).ok()?;
    socket.set_read_timeout(Some(timeout)).ok()?;
    socket.send(question).ok()?;
    let mut reply = vec![0; 4096];
    let len = socket.recv(&mut reply).ok()?;
    reply.truncate(len);
    Some(reply)
}

fn random_id() -> u16 {
    RandomState::new().build_hasher().finish() as u16
}

/// One ping, and how many milliseconds the answer took. Windows itself counts whole ones only.
fn icmp(ip: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(ICMP_ECHO_REPLY, f32)> {
    const DATA: [u8; 32] = *b"BS IP Scanner ping..............";
    let mut reply = [0u64; 32];
    let ms = timeout.as_millis().clamp(1, 60_000) as u32;
    let options = IP_OPTION_INFORMATION {
        Ttl: ttl,
        Tos: 0,
        Flags: 0,
        OptionsSize: 0,
        OptionsData: null_mut(),
    };
    // SAFETY: the reply buffer holds one ICMP_ECHO_REPLY, the data and the 8 bytes Windows asks
    // for on top; it is aligned for the structure. The handle is closed on every path. The
    // pointers inside the copy that is returned are never followed.
    unsafe {
        let handle = IcmpCreateFile();
        if handle == INVALID_HANDLE_VALUE {
            return None;
        }
        let size = std::mem::size_of_val(&reply) as u32;
        let start = Instant::now();
        let count = IcmpSendEcho(
            handle, raw(ip), DATA.as_ptr().cast(), DATA.len() as u16, &options,
            reply.as_mut_ptr().cast(), size, ms,
        );
        let took = start.elapsed().as_secs_f32() * 1000.0;
        IcmpCloseHandle(handle);
        (count > 0).then(|| (*reply.as_ptr().cast::<ICMP_ECHO_REPLY>(), took))
    }
}

pub struct WindowsProber {
    adapters: Vec<Adapter>,
}

impl WindowsProber {
    pub fn new() -> io::Result<Self> {
        Ok(Self { adapters: adapters()? })
    }

    pub fn adapters(&self) -> &[Adapter] {
        &self.adapters
    }
}

impl Prober for WindowsProber {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        self.adapters.iter().any(|a| a.is_on_link(ip))
    }

    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        if let Some(own) = self.adapters.iter().find(|a| a.ip == ip) {
            return own.mac;
        }
        let mut bytes = [0u8; 8];
        let mut len = bytes.len() as u32;
        // SAFETY: `bytes` has room for the `len` bytes announced.
        let code = unsafe { SendARP(raw(ip), 0, bytes.as_mut_ptr().cast(), &mut len) };
        if code != 0 || len != 6 {
            return None;
        }
        Mac::from_device(bytes[..6].try_into().ok()?)
    }

    fn ping(&self, ip: Ipv4Addr, timeout: Duration) -> Option<PingReply> {
        let (echo, _) = icmp(ip, 128, timeout)?;
        (echo.Status == IP_SUCCESS && echo.Address == raw(ip))
            .then_some(PingReply { rtt_ms: echo.RoundTripTime, ttl: echo.Options.Ttl })
    }

    fn echo(&self, ip: Ipv4Addr, ttl: u8, timeout: Duration) -> Option<(Ipv4Addr, f32, Echo)> {
        let (reply, ms) = icmp(ip, ttl, timeout)?;
        let from = Ipv4Addr::from(reply.Address.to_ne_bytes());
        let echo = match reply.Status {
            IP_SUCCESS if from == ip => Echo::Target,
            IP_TTL_EXPIRED_TRANSIT => Echo::Passed,
            IP_DEST_NET_UNREACHABLE | IP_DEST_HOST_UNREACHABLE | IP_DEST_PROT_UNREACHABLE
            | IP_DEST_PORT_UNREACHABLE => Echo::Refused,
            _ => return None,
        };
        (!from.is_unspecified()).then_some((from, ms, echo))
    }

    fn dns_name(&self, ip: Ipv4Addr, timeout: Duration) -> Option<String> {
        let (server, id) = (dns_server_for(&self.adapters, ip)?, random_id());
        let reply = ask((server, 53).into(), &dns::ptr_query(id, ip, false), timeout)?;
        dns::ptr_answer(&reply, id)
    }

    fn connects(&self, ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
        TcpStream::connect_timeout(&SocketAddr::from((ip, port)), timeout).is_ok()
    }

    fn names(&self, ip: Ipv4Addr, timeout: Duration) -> Names {
        if self.adapters.iter().any(|a| a.ip == ip) {
            // This computer does not answer its own questions.
            let netbios = std::env::var("COMPUTERNAME").ok();
            return Names { netbios, ..Names::default() };
        }
        std::thread::scope(|scope| {
            let dns = scope.spawn(|| self.dns_name(ip, timeout));
            let mdns = scope.spawn(|| {
                let id = random_id();
                let reply = ask((ip, 5353).into(), &dns::ptr_query(id, ip, true), timeout)?;
                dns::ptr_answer(&reply, id)
            });
            let id = random_id();
            let status = ask((ip, 137).into(), &netbios::status_query(id), timeout)
                .and_then(|reply| netbios::status_answer(&reply, id));
            let (netbios, netbios_mac) = status.unwrap_or_default();
            Names {
                dns: dns.join().ok().flatten(),
                mdns: mdns.join().ok().flatten(),
                netbios,
                netbios_mac,
            }
        })
    }

    fn ask_all(&self, hosts: &[Ipv4Addr], timeout: Duration) -> Told {
        ask::ask_all(&self.adapters, hosts, timeout)
    }

    fn ask(&self, ip: Ipv4Addr, question: &Question, timeout: Duration) -> Vec<Clue> {
        ask::ask(ip, question, timeout)
    }
}
