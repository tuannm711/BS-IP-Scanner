//! Sends the questions of `identify` and reads the answers.

use super::{http, raw};
use crate::dns::{describe_query, mdns_clues, services_query};
use crate::identify::multicast::{ssdp_answer, ssdp_query, wsd_answer, wsd_query, SSDP, WSD};
use crate::identify::web::{self, Page};
use crate::identify::{ipp, is_silent, smb, Clue, Field, Heard, Question, Told};
use crate::net::Adapter;
use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::os::windows::io::AsRawSocket;
use std::time::{Duration, Instant};
use windows_sys::Win32::Networking::WinSock::{setsockopt, IPPROTO_IP, IP_MULTICAST_IF, SOCKET};

const MDNS: (Ipv4Addr, u16) = (Ipv4Addr::new(224, 0, 0, 251), 5353);
/// More packets than this from one device are not read.
const MAX_PACKETS: u32 = 32;
/// After the first answer the rest follows quickly.
const NEXT_ANSWER: Duration = Duration::from_millis(200);
const MDNS_TIMEOUT: Duration = Duration::from_secs(1);

/// A connection that ends at a fixed time, also when the device sends one byte after the other.
pub(super) struct Timed {
    stream: TcpStream,
    end: Instant,
}

impl Timed {
    pub(super) fn open(ip: Ipv4Addr, port: u16, timeout: Duration) -> io::Result<Self> {
        if is_silent(port) {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let end = Instant::now() + timeout;
        let stream = TcpStream::connect_timeout(&SocketAddr::from((ip, port)), timeout)?;
        stream.set_write_timeout(Some(timeout))?;
        Ok(Self { stream, end })
    }

    /// Ends in this time at the latest.
    pub(super) fn within(mut self, time: Duration) -> Self {
        self.end = self.end.min(Instant::now() + time);
        self
    }
}

impl Read for Timed {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let left = self.end.saturating_duration_since(Instant::now());
        if left < Duration::from_millis(1) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

impl Write for Timed {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.stream.write(buffer)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.stream.flush()
    }
}

/// The line with which an SSH server starts. Nothing is sent.
fn ssh(stream: &mut impl Read) -> Option<Clue> {
    let mut text = vec![];
    let mut part = [0; 256];
    while text.len() < 4096 {
        let got = stream.read(&mut part).unwrap_or(0);
        text.extend(&part[..got]);
        let whole = String::from_utf8_lossy(&text);
        let start = whole.find("SSH-").filter(|at| *at == 0 || whole[..*at].ends_with('\n'));
        let line = start.map(|at| &whole[at..]);
        if let Some(line) = line.filter(|line| line.contains('\n') || got == 0) {
            return Clue::new(Field::Ssh, line.lines().next()?);
        }
        if got == 0 {
            break;
        }
    }
    None
}

/// Sends one question and collects the answers.
fn exchange(socket: &UdpSocket, question: &[u8], timeout: Duration) -> Vec<Vec<u8>> {
    let mut out = vec![];
    let mut buffer = vec![0; 9000];
    if socket.send(question).is_err() {
        return out;
    }
    let mut wait = timeout;
    while out.len() < MAX_PACKETS as usize {
        let read = socket.set_read_timeout(Some(wait)).and_then(|()| socket.recv(&mut buffer));
        let Ok(len) = read else { break };
        out.push(buffer[..len].to_vec());
        wait = NEXT_ANSWER;
    }
    out
}

fn mdns(ip: Ipv4Addr, timeout: Duration) -> io::Result<Vec<Clue>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0))?;
    socket.connect((ip, 5353))?;
    let answers = exchange(&socket, &services_query(), timeout);
    let mut out: Vec<Clue> = answers.iter().flat_map(|a| mdns_clues(a)).collect();
    for question in answers.iter().filter_map(|a| describe_query(a)).take(2) {
        out.extend(exchange(&socket, &question, timeout).iter().flat_map(|a| mdns_clues(a)));
    }
    Ok(out)
}

pub fn ask(ip: Ipv4Addr, question: &Question, timeout: Duration) -> Vec<Clue> {
    let page = |port, path: &str| Page { secure: false, port, path: path.into() };
    let open = |port| Timed::open(ip, port, timeout).ok();
    match question {
        Question::Mdns => mdns(ip, timeout.min(MDNS_TIMEOUT)).unwrap_or_default(),
        Question::Web { port } => web::ask(ip, *port, |page| http::get(ip, page, timeout)),
        Question::Upnp { port, path } => http::get(ip, &page(*port, path), timeout)
            .filter(|reply| reply.status == 200)
            .map(|reply| web::description(&reply.body))
            .unwrap_or_default(),
        Question::Ssh => open(22).and_then(|mut s| ssh(&mut s)).into_iter().collect(),
        Question::Smb => open(445).and_then(|mut s| smb::talk(&mut s)).unwrap_or_default(),
        Question::Ipp => {
            let body = ipp::request(ip);
            http::post(ip, &page(631, ipp::PATH), ipp::CONTENT_TYPE, &body, timeout)
                .map(|reply| ipp::answer(&reply.body))
                .unwrap_or_default()
        }
    }
}

/// The three questions that go to everybody.
fn questions_to_all() -> Vec<((Ipv4Addr, u16), Vec<u8>)> {
    let id = |n: u64| {
        let half = |salt: u64| {
            let mut hasher = RandomState::new().build_hasher();
            hasher.write_u64(n + salt);
            u128::from(hasher.finish())
        };
        half(0) << 64 | half(1)
    };
    vec![
        (SSDP, ssdp_query()),
        (WSD, wsd_query(id(0), false)),
        (WSD, wsd_query(id(2), true)),
        (MDNS, services_query()),
    ]
}

fn heard(from: Ipv4Addr, data: &[u8]) -> Vec<Heard> {
    if let Some(answer) = ssdp_answer(from, data) {
        return vec![answer];
    }
    let mut out = wsd_answer(data);
    out.extend(mdns_clues(data).into_iter().map(Heard::Clue));
    out
}

/// Sends `questions` through one adapter and listens until the time is up. Only answers from
/// `hosts` count.
fn listen(
    from: Ipv4Addr,
    questions: &[((Ipv4Addr, u16), Vec<u8>)],
    hosts: &HashSet<Ipv4Addr>,
    timeout: Duration,
) -> io::Result<Told> {
    let socket = UdpSocket::bind((from, 0))?;
    let address = raw(from).to_ne_bytes();
    // SAFETY: the socket is open, and the four bytes of the address are read during the call.
    let set = unsafe {
        let socket = socket.as_raw_socket() as SOCKET;
        setsockopt(socket, IPPROTO_IP, IP_MULTICAST_IF, address.as_ptr(), 4)
    };
    if set != 0 {
        return Err(io::Error::last_os_error());
    }
    let start = Instant::now();
    let mut out = vec![];
    let mut packets: HashMap<Ipv4Addr, u32> = HashMap::new();
    let mut buffer = vec![0; 65_536];
    let mut rounds = 0;
    while start.elapsed() < timeout {
        // Packets to everybody get lost easily, above all in Wi-Fi, so they are sent twice.
        if rounds < 2 && start.elapsed() >= Duration::from_millis(500) * rounds {
            rounds += 1;
            for (to, question) in questions {
                let _ = socket.send_to(question, *to);
            }
        }
        let left = timeout.saturating_sub(start.elapsed());
        let wait = left.min(Duration::from_millis(250)).max(Duration::from_millis(1));
        socket.set_read_timeout(Some(wait))?;
        // An error may belong to an earlier packet, so listening goes on until the time is up.
        let Ok((len, SocketAddr::V4(sender))) = socket.recv_from(&mut buffer) else { continue };
        let ip = *sender.ip();
        if !hosts.contains(&ip) {
            continue;
        }
        let count = packets.entry(ip).or_default();
        *count += 1;
        if *count <= MAX_PACKETS {
            out.extend(heard(ip, &buffer[..len]).into_iter().map(|answer| (ip, answer)));
        }
    }
    Ok(out)
}

pub fn ask_all(adapters: &[Adapter], hosts: &[Ipv4Addr], timeout: Duration) -> Told {
    let wanted: HashSet<Ipv4Addr> = hosts.iter().copied().collect();
    let near = |a: &&Adapter| hosts.iter().any(|ip| a.is_on_link(*ip));
    let questions = questions_to_all();
    std::thread::scope(|scope| {
        let listeners: Vec<_> = adapters
            .iter()
            .filter(near)
            .map(|a| scope.spawn(|| listen(a.ip, &questions, &wanted, timeout)))
            .collect();
        let answers = listeners.into_iter().filter_map(|l| l.join().ok()?.ok());
        answers.flatten().collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
    const SECOND: Duration = Duration::from_secs(1);

    /// Answers every connection with `answer` and gives back what was asked.
    fn serve(answers: Vec<Vec<u8>>) -> (u16, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let thread = std::thread::spawn(move || {
            let mut asked = vec![];
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(SECOND)).unwrap();
                let mut buffer = [0; 4096];
                let len = stream.read(&mut buffer).unwrap_or(0);
                asked.push(String::from_utf8_lossy(&buffer[..len]).into_owned());
                stream.write_all(&answer).unwrap();
            }
            asked
        });
        (port, thread)
    }

    fn page(port: u16) -> Page {
        Page { secure: false, port, path: "/a?b=1".into() }
    }

    #[test]
    fn a_page_is_read_without_logging_in() {
        let body = "<title>x</title>";
        let answer = format!(
            "HTTP/1.1 401 No\r\nWWW-Authenticate: NTLM\r\nWWW-Authenticate: Negotiate\r\n\
             Set-Cookie: a=b\r\nServer: Test\r\nContent-Length: {}\r\n\r\n{body}",
            body.len()
        );
        let (port, server) = serve(vec![answer.into_bytes()]);
        let reply = http::get(HERE, &page(port), SECOND).unwrap();
        assert_eq!((reply.status, reply.body.as_slice()), (401, body.as_bytes()));
        assert!(reply.headers.contains("Server: Test"));
        let asked = server.join().unwrap().concat();
        assert!(asked.starts_with("GET /a?b=1 HTTP/1.1\r\n"), "{asked}");
        assert!(!asked.to_lowercase().contains("authorization"), "{asked}");
    }

    #[test]
    fn redirects_come_back_and_long_pages_are_cut() {
        let answer = b"HTTP/1.1 302 Found\r\nLocation: http://10.0.0.1/\r\n\r\n".to_vec();
        let mut long = b"HTTP/1.1 200 OK\r\n\r\n".to_vec();
        long.resize(300_000, b'x');
        let (port, server) = serve(vec![answer, long]);
        let reply = http::get(HERE, &page(port), SECOND).unwrap();
        assert_eq!(reply.status, 302);
        assert_eq!(http::get(HERE, &page(port), SECOND).unwrap().body.len(), web::MAX_BODY);
        // The server cannot send the rest of the long page, which is what this test wants.
        drop(server);
    }

    #[test]
    fn a_question_with_a_body_is_sent_whole() {
        let answer = b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok";
        let (port, server) = serve(vec![answer.to_vec()]);
        let reply = http::post(HERE, &page(port), "application/ipp", b"body!", SECOND).unwrap();
        assert_eq!(reply.body, b"ok");
        let asked = server.join().unwrap().concat();
        assert!(asked.contains("POST /a?b=1") && asked.contains("Content-Type: application/ipp"));
        assert!(asked.contains("Content-Length: 5"), "{asked}");
    }

    #[test]
    fn a_slow_device_cannot_hold_the_scan() {
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            for _ in 0..100 {
                if stream.write_all(b"x").is_err() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let start = Instant::now();
        let mut stream = Timed::open(HERE, port, Duration::from_millis(400)).unwrap();
        assert_eq!(ssh(&mut stream), None);
        assert!(start.elapsed() < SECOND, "{:?}", start.elapsed());
        drop(stream);
        server.join().unwrap();
    }

    #[test]
    fn printers_get_nothing() {
        for port in [9100, 9107, 515] {
            assert!(Timed::open(HERE, port, SECOND).is_err());
            assert!(http::get(HERE, &page(port), SECOND).is_none());
        }
    }

    #[test]
    fn an_ssh_server_is_read_after_its_notice() {
        let text = |data: &str| ssh(&mut data.as_bytes()).map(|c| c.text);
        assert_eq!(text("Hello\r\nSSH-2.0-dropbear\r\n").as_deref(), Some("SSH-2.0-dropbear"));
        assert_eq!(text("SSH-2.0-x").as_deref(), Some("SSH-2.0-x"));
        assert_eq!(text("HTTP/1.1 400\r\n"), None);
        assert_eq!(text(""), None);
    }

    #[test]
    fn answers_are_collected_from_wanted_hosts_only() {
        let device = UdpSocket::bind((HERE, 0)).unwrap();
        let to = (HERE, device.local_addr().unwrap().port());
        let thread = std::thread::spawn(move || {
            let mut buffer = [0; 100];
            let (_, from) = device.recv_from(&mut buffer).unwrap();
            let answer = b"HTTP/1.1 200 OK\r\nLOCATION: http://127.0.0.1:80/d.xml\r\n\r\n";
            device.send_to(answer, from).unwrap();
        });
        let ask = |hosts: &[Ipv4Addr], time| {
            let hosts = hosts.iter().copied().collect();
            listen(HERE, &[(to, b"?".to_vec())], &hosts, time).unwrap()
        };
        let expected = Heard::Upnp { port: 80, path: "/d.xml".into() };
        assert_eq!(ask(&[HERE], Duration::from_millis(300)), [(HERE, expected)]);
        thread.join().unwrap();
        assert!(ask(&[], Duration::from_millis(50)).is_empty());
    }
}
