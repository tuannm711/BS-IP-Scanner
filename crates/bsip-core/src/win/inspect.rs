//! Asks one open port what it is, over the network. What is said is in `security`; here are the
//! connections.

use super::ask::Timed;
use super::http;
use crate::identify::web::{self, decode, Page, Reply};
use crate::identify::{is_silent, smb, Field, WEB_PORTS};
use crate::security::product::{self, Product};
use crate::security::talk::{self, Rdp};
use crate::security::tls::{self, Version};
use crate::security::{words, Kind, Mark, Service, Tls};
use std::cell::RefCell;
use std::io;
use std::net::Ipv4Addr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Manner {
    /// For everything that one connection says.
    pub timeout: Duration,
    /// Also look at the encryption, which takes some more connections.
    pub tls: bool,
    /// The device may be fragile: ports that nobody knows are only listened to, and there is a
    /// pause before every connection.
    pub gentle: bool,
}

impl Default for Manner {
    fn default() -> Self {
        Self { timeout: Duration::from_secs(3), tls: true, gentle: false }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    Found(Box<Service>),
    /// Nobody listens there any more, or nothing may be sent there.
    Closed,
    /// The device did not even answer the connection.
    Silent,
}

const PAUSE: Duration = Duration::from_millis(200);
/// Services that speak first do it at once.
const FIRST_WORDS: Duration = Duration::from_millis(1_500);

struct Visit {
    ip: Ipv4Addr,
    port: u16,
    manner: Manner,
}

impl Visit {
    fn connect(&self) -> io::Result<Timed> {
        if self.manner.gentle {
            std::thread::sleep(PAUSE);
        }
        Timed::open(self.ip, self.port, self.manner.timeout)
    }

    fn open(&self) -> Option<Timed> {
        self.connect().ok()
    }

    /// The versions of TLS and the certificate. `connect` brings a connection on which TLS can
    /// begin at once.
    fn tls(&self, connect: impl Fn() -> Option<Timed>) -> Option<Tls> {
        if !self.manner.tls {
            return None;
        }
        let ask = |version: Version| {
            let mut random = [0; 32];
            getrandom::fill(&mut random).ok()?;
            tls::ask(&mut connect()?, version, &random)
        };
        let first = ask(Version::Tls12);
        let mut out = Tls::default();
        let more = tls::others(first.as_ref()).into_iter().filter_map(|version| {
            // One that answers with another version does not accept this one.
            ask(version).filter(|a| a.version == version)
        });
        let all: Vec<_> = more.chain(first.clone()).collect();
        for answer in all {
            if !out.versions.contains(&answer.version) {
                out.versions.push(answer.version);
            }
            out.certificate = out.certificate.or(answer.certificate);
        }
        out.versions.sort_unstable();
        (!out.versions.is_empty()).then_some(out)
    }

    fn page(&self, secure: bool) -> Option<Service> {
        let start = Page { secure, port: self.port, path: "/".into() };
        let replies: RefCell<Vec<Reply>> = RefCell::new(vec![]);
        let leaves = RefCell::new(false);
        let clues = web::ask_page(self.ip, start, |page| {
            // Another port is another service, with its own line.
            if page.port != self.port || page.secure != secure {
                *leaves.borrow_mut() |= page.secure && !secure;
                return None;
            }
            if self.manner.gentle {
                std::thread::sleep(PAUSE);
            }
            let reply = http::get(self.ip, page, self.manner.timeout)?;
            replies.borrow_mut().push(reply.clone());
            Some(reply)
        });
        let replies = replies.into_inner();
        let last = replies.last()?;
        let mut out = Service::new(self.port, Kind::Web);
        let told = |field| clues.iter().find(|c| c.field == field).map(|c| c.text.clone());
        let mut lines = vec![format!("HTTP {}", last.status)];
        if let Some(server) = told(Field::WebServer) {
            out.products = product::server(&server);
            out.system = product::system(&server);
            lines.push(format!("Server: {server}"));
        }
        let title = told(Field::WebTitle).or(told(Field::WebRealm));
        lines.extend(title.map(|title| format!("Title: {title}")));
        out.text = words(&lines.join("\n"));
        // An address of another name is not followed, but it may be encrypted too.
        let to_secure = |r: &Reply| {
            let to = r.header("Location").unwrap_or_default().to_ascii_lowercase();
            !secure && to.starts_with("https://")
        };
        if leaves.into_inner() || replies.iter().any(to_secure) {
            out.mark(Mark::ToSecure);
        }
        let page = decode(&last.body).to_ascii_lowercase();
        let goto = told(Field::WebGoto).unwrap_or_default().to_ascii_lowercase();
        let field = ["type=\"password\"", "type='password'", "type=password"];
        if last.status == 401 || field.iter().any(|f| page.contains(f)) || goto.contains("login") {
            out.mark(Mark::Login);
        }
        Some(out)
    }

    /// A web page, with or without encryption, whatever the port promises.
    fn web(&self, secure: bool) -> Option<Service> {
        let plain = |tls: Option<Tls>| {
            let mut out = self.page(true).or_else(|| {
                // It speaks TLS but no HTTP over it.
                tls.is_some().then(|| Service::new(self.port, Kind::Other))
            })?;
            out.tls = tls;
            Some(out)
        };
        if secure {
            return plain(self.tls(|| self.open())).or_else(|| self.page(false));
        }
        match self.page(false) {
            // Most servers say "bad request" when they expected TLS.
            Some(page) if !page.text.starts_with("HTTP 400") => Some(page),
            other => self.tls(|| self.open()).and_then(|tls| plain(Some(tls))).or(other),
        }
    }

    fn smb(&self) -> Option<Service> {
        let terms = self.open().and_then(|mut s| smb::terms(&mut s));
        let is_old = self.open().is_some_and(|mut s| smb::speaks_smb1(&mut s));
        let mut out = Service::new(self.port, Kind::Smb);
        let newest = terms.as_ref().map_or("1.0", |t| t.version);
        let oldest = if is_old { "1.0" } else { "2.0" };
        if terms.is_none() && !is_old {
            return Some(out);
        }
        out.text = format!("SMB {oldest} - {newest}");
        if is_old {
            out.mark(Mark::Smb1);
        }
        if terms.is_none_or(|t| !t.must_sign) {
            out.mark(Mark::Unsigned);
        }
        Some(out)
    }

    fn rdp(&self) -> Option<Service> {
        let first = talk::rdp(&mut self.open()?, false)?;
        let mut out = Service::new(self.port, Kind::Rdp);
        if matches!(first, Rdp::Tls | Rdp::Old) {
            out.mark(Mark::NoNla);
        }
        if first != Rdp::Old {
            out.tls = self.tls(|| {
                let mut stream = self.open()?;
                let answer = talk::rdp(&mut stream, first != Rdp::Tls)?;
                (answer == Rdp::Tls).then_some(stream)
            });
        }
        Some(out)
    }

    /// A port of which nothing is known.
    fn unknown(&self, first: Timed) -> Service {
        let mut first = first.within(FIRST_WORDS);
        let greeting = talk::greeting(&mut first);
        drop(first);
        if !greeting.is_empty() {
            let mut out = talk::greeted(self.port, Kind::Other, &greeting);
            if out.kind == Kind::Vnc {
                out = self.open().and_then(|mut s| talk::vnc(self.port, &mut s)).unwrap_or(out);
            }
            return out;
        }
        let page = if self.manner.gentle { None } else { self.web(false) };
        page.unwrap_or_else(|| Service::new(self.port, Kind::Other))
    }
}

/// Services that are named after their port and are not asked anything.
const BY_PORT: [(u16, Kind, &str); 9] = [
    (53, Kind::Other, "DNS"),
    (135, Kind::Other, "Windows RPC"),
    (139, Kind::Other, "NetBIOS"),
    (1_433, Kind::Database, "SQL Server"),
    (1_521, Kind::Database, "Oracle"),
    (5_432, Kind::Database, "PostgreSQL"),
    (27_017, Kind::Database, "MongoDB"),
    (111, Kind::Other, "RPC"),
    (2_049, Kind::Other, "NFS"),
];

/// Asks what listens at this port.
pub fn inspect(ip: Ipv4Addr, port: u16, manner: Manner) -> Outcome {
    if is_silent(port) || port == 0 {
        return Outcome::Closed;
    }
    let visit = Visit { ip, port, manner };
    // The first connection also shows whether the device is still there. Windows needs two
    // seconds to say that a port is closed, so it gets the whole time.
    let mut first = match visit.connect() {
        Ok(stream) => stream,
        Err(e) if e.kind() == io::ErrorKind::ConnectionRefused => return Outcome::Closed,
        Err(_) => return Outcome::Silent,
    };
    let web = WEB_PORTS.iter().find(|(p, _)| *p == port).map(|(_, secure)| *secure);
    let mut greeted = |kind| {
        let greeting = talk::greeting(&mut first);
        Some(talk::greeted(port, kind, &greeting))
    };
    let found = match port {
        21 => greeted(Kind::Ftp),
        22 => greeted(Kind::Ssh),
        25 | 110 | 143 | 587 => greeted(Kind::Mail),
        465 | 993 | 995 => {
            let mut out = Service::new(port, Kind::Mail);
            drop(first);
            out.tls = visit.tls(|| visit.open());
            Some(out)
        }
        23 => Some(talk::telnet(port, &mut first)),
        445 => {
            drop(first);
            visit.smb()
        }
        3_389 => {
            drop(first);
            visit.rdp()
        }
        3_306 => talk::mysql(port, &mut first),
        5_900..=5_903 => talk::vnc(port, &mut first),
        554 | 8_554 => talk::rtsp(port, &ip.to_string(), &mut first),
        6_379 => talk::redis(port, &mut first),
        631 => {
            drop(first);
            visit.web(false)
        }
        _ if web.is_some() => {
            drop(first);
            visit.web(web == Some(true))
        }
        _ => match BY_PORT.iter().find(|(p, ..)| *p == port) {
            Some((_, kind, name)) => {
                let mut out = Service::new(port, *kind);
                out.products = vec![Product::new(name, "")];
                Some(out)
            }
            None => Some(visit.unknown(first)),
        },
    };
    // Something listens there, but it does not speak what its port promises.
    Outcome::Found(Box::new(found.unwrap_or_else(|| Service::new(port, Kind::Other))))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::cert::sample::rsa;
    use crate::security::tls::sample::answer;
    use std::io::{Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;

    /// Lets every connection be answered by `reply`, which gets the first words of the other
    /// side; none when it is silent for a moment.
    fn serve(reply: impl Fn(&[u8]) -> Vec<u8> + Send + 'static) -> (u16, Arc<Mutex<Vec<Vec<u8>>>>) {
        let listener = TcpListener::bind((HERE, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let heard = Arc::new(Mutex::new(vec![]));
        let all = heard.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let Ok(mut stream) = stream else { break };
                let _ = stream.set_read_timeout(Some(Duration::from_millis(250)));
                let mut buffer = [0; 2_048];
                let len = stream.read(&mut buffer).unwrap_or(0);
                all.lock().unwrap().push(buffer[..len].to_vec());
                let _ = stream.write_all(&reply(&buffer[..len]));
            }
        });
        (port, heard)
    }

    fn quick(gentle: bool) -> Manner {
        Manner { timeout: Duration::from_millis(700), tls: true, gentle }
    }

    fn found(outcome: Outcome) -> Service {
        match outcome {
            Outcome::Found(service) => *service,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_unknown_port_is_recognised_by_what_it_says() {
        let (port, _) = serve(|_| b"SSH-2.0-dropbear_2012.55\r\n".to_vec());
        let s = found(inspect(HERE, port, quick(true)));
        assert_eq!((s.kind, s.products[0].text().as_str()), (Kind::Ssh, "Dropbear 2012.55"));
    }

    #[test]
    fn an_unknown_web_page_is_found_and_fragile_devices_are_only_listened_to() {
        let page = |heard: &[u8]| match heard.starts_with(b"GET / ") {
            true => b"HTTP/1.1 200 OK\r\nServer: nginx/1.24.0\r\nConnection: close\r\n\r\n\
                <title>Door</title><input type=\"password\">"
                .to_vec(),
            false => vec![],
        };
        let (port, heard) = serve(page);
        let s = found(inspect(HERE, port, quick(false)));
        assert_eq!((s.kind, s.text.as_str()),
            (Kind::Web, "HTTP 200\nServer: nginx/1.24.0\nTitle: Door"));
        assert!(s.has(Mark::Login) && !s.has(Mark::ToSecure) && s.tls.is_none());
        let asked = String::from_utf8_lossy(&heard.lock().unwrap().concat()).to_lowercase();
        assert!(!asked.contains("authorization") && !asked.contains("cookie"), "{asked}");

        let (port, heard) = serve(page);
        let s = found(inspect(HERE, port, quick(true)));
        assert_eq!((s.kind, s.text.as_str()), (Kind::Other, ""));
        assert!(heard.lock().unwrap().iter().all(Vec::is_empty));
    }

    #[test]
    fn encryption_is_seen_on_any_port() {
        let certificate = rsa("Door", None, "360314000000Z", 128);
        let (port, _) = serve(move |heard| match heard {
            // The version that a hello offers is at the same place in all of them.
            [22, _, _, _, _, 1, _, _, _, 3, offer, ..] => {
                let is_new = heard.windows(7).any(|w| w == [0, 43, 0, 3, 2, 3, 4]);
                match (is_new, *offer) {
                    (true, _) | (_, 2) => vec![21, 3, 1, 0, 2, 2, 70],
                    (_, 1) => answer(Version::Tls10, &certificate, 400),
                    _ => answer(Version::Tls12, &certificate, 400),
                }
            }
            _ => vec![],
        });
        let tls = found(inspect(HERE, port, quick(false))).tls.unwrap();
        assert_eq!(tls.versions, [Version::Tls10, Version::Tls12]);
        assert_eq!(tls.certificate.unwrap().bits, 1_024);
        let without = Manner { tls: false, ..quick(false) };
        assert_eq!(found(inspect(HERE, port, without)).tls, None);
    }

    #[test]
    fn a_page_that_leads_to_encryption_is_not_a_plain_one() {
        let (port, _) = serve(|heard| match heard.is_empty() {
            true => vec![],
            false => b"HTTP/1.1 301 Moved\r\nLocation: https://nas.example/\r\n\
                Content-Length: 0\r\n\r\n"
                .to_vec(),
        });
        assert!(found(inspect(HERE, port, quick(false))).has(Mark::ToSecure));
    }

    #[test]
    fn printers_get_nothing_and_closed_ports_are_closed() {
        for port in [9_100, 9_107, 515, 0] {
            assert_eq!(inspect(HERE, port, quick(false)), Outcome::Closed);
        }
        let port = {
            let listener = TcpListener::bind((HERE, 0)).unwrap();
            listener.local_addr().unwrap().port()
        };
        let slow = Manner { timeout: Duration::from_secs(5), ..quick(false) };
        assert_eq!(inspect(HERE, port, slow), Outcome::Closed);
    }
}
