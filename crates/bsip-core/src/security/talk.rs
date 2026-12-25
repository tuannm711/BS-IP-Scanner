//! The first words with every kind of service. Each talk ends before the service would want a
//! name or a password.

use super::product::{self, Product};
use super::{words, Kind, Mark, Service};
use std::io::{Read, Write};

const MAX_READ: usize = 16 * 1024;

/// Reads until `is_enough`, or until the service is silent.
fn listen(stream: &mut impl Read, is_enough: impl Fn(&[u8]) -> bool) -> Vec<u8> {
    let (mut out, mut part) = (vec![], [0; 1_024]);
    while out.len() < MAX_READ && !is_enough(&out) {
        match stream.read(&mut part) {
            Ok(got @ 1..) => out.extend(&part[..got]),
            _ => break,
        }
    }
    out
}

fn text(data: &[u8]) -> String {
    String::from_utf8_lossy(data).into_owned()
}

fn has_line(data: &[u8]) -> bool {
    data.contains(&b'\n')
}

/// What a service says that speaks first.
pub fn greeting(stream: &mut impl Read) -> String {
    text(&listen(stream, has_line))
}

/// Reads a greeting of which the kind is known, or finds out the kind.
pub fn greeted(port: u16, kind: Kind, greeting: &str) -> Service {
    let first = greeting.lines().find(|l| l.starts_with("SSH-"));
    let kind = match kind {
        Kind::Other if first.is_some() => Kind::Ssh,
        Kind::Other if greeting.starts_with("220") && greeting.contains("FTP") => Kind::Ftp,
        Kind::Other if greeting.starts_with("220") && greeting.contains("SMTP") => Kind::Mail,
        Kind::Other if greeting.starts_with("+OK") || greeting.starts_with("* OK") => Kind::Mail,
        Kind::Other if greeting.starts_with("RFB ") => Kind::Vnc,
        kind => kind,
    };
    let mut out = Service::new(port, kind);
    out.text = words(greeting);
    out.system = product::system(greeting);
    match first {
        Some(line) if kind == Kind::Ssh => {
            out.text = words(line);
            out.products = product::ssh(line);
            // "1.99" means that both versions work.
            if line.starts_with("SSH-1.") {
                out.mark(Mark::Ssh1);
            }
        }
        _ => out.products = product::known(greeting),
    }
    out
}

/// MySQL and MariaDB begin with their version, or with a refusal.
pub fn mysql(port: u16, stream: &mut impl Read) -> Option<Service> {
    let data = listen(stream, |d| d.len() > 4 && d.len() >= 4 + usize::from(d[0]));
    let mut out = Service::new(port, Kind::Database);
    let body = data.get(4..)?;
    out.products = vec![Product::new("MySQL", "")];
    if let [10, rest @ ..] = body {
        let full = text(rest.split(|b| *b == 0).next()?);
        out.text = words(&full);
        out.system = product::system(&full);
        // MariaDB pretends to be an old MySQL first.
        let own = full.strip_prefix("5.5.5-").unwrap_or(&full);
        let number: String =
            own.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
        let name = if full.contains("MariaDB") { "MariaDB" } else { "MySQL" };
        out.products = vec![Product::new(name, &number)];
    } else if body.first() == Some(&0xFF) {
        out.text = words(&text(body.get(3..)?));
    } else {
        return None;
    }
    Some(out)
}

/// Takes apart what Telnet sends: letters, and options between them.
#[derive(Default)]
struct Telnet {
    said: Vec<u8>,
    state: State,
}

#[derive(Default, Clone, Copy)]
enum State {
    #[default]
    Letters,
    Command,
    /// The other side offers (true) or wants (false) something.
    Option(bool),
    Inside,
    InsideCommand,
}

impl Telnet {
    /// Reads some bytes and gives back our answer: no to everything.
    fn feed(&mut self, data: &[u8]) -> Vec<u8> {
        let mut answer = vec![];
        for byte in data {
            self.state = match (self.state, *byte) {
                (State::Letters, 255) => State::Command,
                (State::Letters, letter) => {
                    self.said.push(letter);
                    State::Letters
                }
                (State::Command, 251) => State::Option(true),
                (State::Command, 253) => State::Option(false),
                // A refusal needs no answer, only its option has to be skipped.
                (State::Command, 252 | 254) => State::InsideCommand,
                (State::Command, 250) => State::Inside,
                (State::Command, _) => State::Letters,
                (State::Option(offers), option) => {
                    answer.extend([255, if offers { 254 } else { 252 }, option]);
                    State::Letters
                }
                (State::Inside, 255) => State::InsideCommand,
                (State::Inside, _) => State::Inside,
                (State::InsideCommand, 255) => State::Inside,
                (State::InsideCommand, _) => State::Letters,
            };
        }
        answer
    }
}

/// Reads the greeting of Telnet up to the question for a name.
pub fn telnet(port: u16, stream: &mut (impl Read + Write)) -> Service {
    let (mut talk, mut part, mut read) = (Telnet::default(), [0; 1_024], 0);
    while read < MAX_READ {
        let Ok(got @ 1..) = stream.read(&mut part) else { break };
        read += got;
        let answer = talk.feed(&part[..got]);
        if !answer.is_empty() && stream.write_all(&answer).is_err() {
            break;
        }
        if text(&talk.said).trim_end().ends_with([':', '>', '#']) {
            break;
        }
    }
    greeted(port, Kind::Telnet, &text(&talk.said))
}

/// Reads which ways to log in a screen sharing service offers. None is chosen.
pub fn vnc(port: u16, stream: &mut (impl Read + Write)) -> Option<Service> {
    let mut hello = [0; 12];
    stream.read_exact(&mut hello).ok()?;
    let hello = text(&hello);
    let version = hello.strip_prefix("RFB ")?.trim();
    let (major, minor) = version.split_once('.')?;
    let (major, minor): (u32, u32) = (major.parse().ok()?, minor.parse().ok()?);
    let mut out = Service::new(port, Kind::Vnc);
    out.text = words(&hello);
    let is_old = major == 3 && minor < 7;
    stream.write_all(if is_old { b"RFB 003.003\n" } else { b"RFB 003.008\n" }).ok()?;
    let mut ways = vec![];
    let mut head = [0; 4];
    if is_old {
        if stream.read_exact(&mut head).is_ok() {
            ways.push(head[3]);
        }
    } else if stream.read_exact(&mut head[..1]).is_ok() {
        ways = vec![0; usize::from(head[0])];
        if stream.read_exact(&mut ways).is_err() {
            ways.clear();
        }
    }
    if ways.contains(&1) {
        out.mark(Mark::NoPassword);
    } else if !ways.is_empty() {
        out.mark(Mark::Login);
    }
    let has = |all: &[u8]| ways.iter().any(|w| all.contains(w));
    let name = match () {
        _ if has(&[16]) => "TightVNC",
        _ if has(&[30, 33, 35, 36]) => "Apple Remote Desktop",
        _ if has(&[5, 6, 13, 129, 130, 133]) => "RealVNC",
        _ => "VNC",
    };
    out.products = vec![Product::new(name, "")];
    // The number of the protocol, not of the program.
    out.text = format!("{}\n{}", out.text, format_args!("{major}.{minor}"));
    Some(out)
}

/// What Remote Desktop answers to one wish.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rdp {
    /// It goes on with TLS, on this very connection.
    Tls,
    /// It only wants its old encryption.
    Old,
    /// It insists on checking people first.
    NeedsNla,
    Refused,
}

/// Asks for a way to connect: TLS alone, or also with a check of the user before.
pub fn rdp(stream: &mut (impl Read + Write), with_nla: bool) -> Option<Rdp> {
    let wish = if with_nla { 3 } else { 1 };
    let question = [3, 0, 0, 19, 14, 0xE0, 0, 0, 0, 0, 0, 1, 0, 8, 0, wish, 0, 0, 0];
    stream.write_all(&question).ok()?;
    let mut head = [0; 4];
    stream.read_exact(&mut head).ok()?;
    let len = usize::from(u16::from_be_bytes([head[2], head[3]]));
    if head[0] != 3 || !(11..=512).contains(&len) {
        return None;
    }
    let mut body = vec![0; len - 4];
    stream.read_exact(&mut body).ok()?;
    if body[1] != 0xD0 {
        return None;
    }
    let code = body.get(11).copied();
    Some(match (body.get(7), code) {
        (Some(2), Some(0)) | (None, _) => Rdp::Old,
        (Some(2), Some(_)) => Rdp::Tls,
        (Some(3), Some(5)) => Rdp::NeedsNla,
        // "TLS is not allowed" and "there is no certificate for it".
        (Some(3), Some(2 | 3)) => Rdp::Old,
        _ => Rdp::Refused,
    })
}

/// Asks a camera which orders it knows, which every one answers without a password.
pub fn rtsp(port: u16, host: &str, stream: &mut (impl Read + Write)) -> Option<Service> {
    let question = format!(
        "OPTIONS rtsp://{host}:{port}/ RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: BS IP Scanner\r\n\r\n"
    );
    stream.write_all(question.as_bytes()).ok()?;
    let answer = text(&listen(stream, |d| d.windows(4).any(|w| w == b"\r\n\r\n")));
    if !answer.starts_with("RTSP/") {
        return None;
    }
    let mut out = Service::new(port, Kind::Camera);
    out.text = words(&answer);
    let name = crate::identify::web::header(&answer, "Server");
    out.products = name.map(product::server).unwrap_or_default();
    Some(out)
}

/// Asks Redis whether it is there. One that wants a password says so.
pub fn redis(port: u16, stream: &mut (impl Read + Write)) -> Option<Service> {
    stream.write_all(b"PING\r\n").ok()?;
    let answer = text(&listen(stream, has_line));
    let mut out = Service::new(port, Kind::Database);
    out.products = vec![Product::new("Redis", "")];
    out.text = words(&answer);
    match () {
        _ if answer.starts_with("+PONG") => out.mark(Mark::NoPassword),
        _ if answer.starts_with("-NOAUTH") => out.mark(Mark::Login),
        _ if answer.starts_with("-DENIED") => {}
        _ => return None,
    }
    Some(out)
}

#[cfg(test)]
pub mod sample {
    use std::io::{self, Read, Write};

    /// A service that says what it has to say and hears what we say.
    pub struct Wire {
        says: Vec<u8>,
        at: usize,
        /// So many bytes come at once.
        step: usize,
        pub heard: Vec<u8>,
    }

    impl Wire {
        pub fn new(says: &[u8]) -> Self {
            Self { says: says.to_vec(), at: 0, step: usize::MAX, heard: vec![] }
        }

        pub fn slow(says: &[u8]) -> Self {
            Self { step: 1, ..Self::new(says) }
        }
    }

    impl Read for Wire {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            let left = &self.says[self.at..];
            let len = left.len().min(buffer.len()).min(self.step);
            buffer[..len].copy_from_slice(&left[..len]);
            self.at += len;
            Ok(len)
        }
    }

    impl Write for Wire {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.heard.extend(buffer);
            Ok(buffer.len())
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::sample::Wire;
    use super::*;

    fn names(s: &Service) -> Vec<String> {
        s.products.iter().map(Product::text).collect()
    }

    #[test]
    fn a_greeting_tells_the_kind() {
        let of = |text: &str| greeted(9, Kind::Other, text);
        let ssh = of("SSH-2.0-OpenSSH_8.9p1 Ubuntu-3ubuntu0.10\r\n");
        assert_eq!((ssh.kind, ssh.system.as_str()), (Kind::Ssh, "Ubuntu"));
        assert!(!ssh.has(Mark::Ssh1));
        assert!(of("SSH-1.99-Cisco-1.25\r\n").has(Mark::Ssh1));
        assert_eq!(of("220 (vsFTPd 3.0.3) FTP\r\n").kind, Kind::Ftp);
        assert_eq!(of("220 mail ESMTP Postfix\r\n").kind, Kind::Mail);
        assert_eq!(of("hello\r\n").kind, Kind::Other);
    }

    #[test]
    fn telnet_is_refused_every_option_and_read_up_to_the_question() {
        let says = b"\xFF\xFD\x18\xFF\xFB\x01\xFF\xFA\x18\x01\xFF\xF0\xFF\xFC\x05\r\n\
            TL-SG3428 login: ";
        for mut wire in [Wire::new(says), Wire::slow(says)] {
            let s = telnet(23, &mut wire);
            assert_eq!((s.kind, s.text.as_str()), (Kind::Telnet, "TL-SG3428 login:"));
            assert_eq!(wire.heard, [255, 252, 24, 255, 254, 1]);
        }
    }

    #[test]
    fn vnc_without_a_password_is_seen_and_not_used() {
        let mut open = Wire::new(b"RFB 003.008\n\x02\x01\x10");
        let s = vnc(5900, &mut open).unwrap();
        assert!(s.has(Mark::NoPassword));
        assert_eq!((names(&s), s.text.as_str()), (vec!["TightVNC".into()], "RFB 003.008\n3.8"));
        assert_eq!(open.heard, b"RFB 003.008\n");
        let closed = vnc(5900, &mut Wire::new(b"RFB 003.889\n\x02\x1E\x02")).unwrap();
        assert!(closed.has(Mark::Login) && !closed.has(Mark::NoPassword));
        let old = |says: &[u8]| vnc(5900, &mut Wire::new(says)).unwrap();
        assert!(old(b"RFB 003.003\n\0\0\0\x01").has(Mark::NoPassword));
        assert!(old(b"RFB 003.003\n\0\0\0\x02").has(Mark::Login));
        assert!(vnc(5900, &mut Wire::new(b"HTTP/1.1 400 x")).is_none());
        // Too many failed logins: it names no way.
        assert!(vnc(5900, &mut Wire::new(b"RFB 003.008\n\0")).unwrap().marks.is_empty());
    }

    #[test]
    fn remote_desktop_tells_whether_it_checks_first() {
        let answer = |tail: &[u8]| {
            let len = 11 + tail.len();
            let head = [3, 0, 0, len as u8, len as u8 - 5, 0xD0, 0, 0, 0x12, 0x34, 0];
            [&head[..], tail].concat()
        };
        let ask = |tail: &[u8]| rdp(&mut Wire::new(&answer(tail)), false);
        assert_eq!(ask(&[2, 0, 8, 0, 1, 0, 0, 0]), Some(Rdp::Tls));
        assert_eq!(ask(&[3, 0, 8, 0, 5, 0, 0, 0]), Some(Rdp::NeedsNla));
        assert_eq!(ask(&[3, 0, 8, 0, 2, 0, 0, 0]), Some(Rdp::Old));
        assert_eq!(ask(&[]), Some(Rdp::Old));
        assert_eq!(rdp(&mut Wire::new(b"SSH-2.0-x\r\n"), false), None);
        let mut wire = Wire::new(b"");
        rdp(&mut wire, true);
        assert_eq!((wire.heard.len(), wire.heard[3], wire.heard[15]), (19, 19, 3));
    }

    #[test]
    fn cameras_and_databases_name_themselves() {
        let rtsp_answer = b"RTSP/1.0 200 OK\r\nCSeq: 1\r\nServer: Hipcam RealServer/V1.0\r\n\r\n";
        let s = rtsp(554, "10.0.0.5", &mut Wire::slow(rtsp_answer)).unwrap();
        assert_eq!(names(&s), ["Hipcam"]);
        assert!(rtsp(554, "10.0.0.5", &mut Wire::new(b"HTTP/1.1 400\r\n\r\n")).is_none());
        assert!(redis(6379, &mut Wire::new(b"+PONG\r\n")).unwrap().has(Mark::NoPassword));
        let closed = redis(6379, &mut Wire::new(b"-NOAUTH Authentication required.\r\n")).unwrap();
        assert!(closed.has(Mark::Login) && !closed.has(Mark::NoPassword));
        assert!(redis(6379, &mut Wire::new(b"-ERR unknown command\r\n")).is_none());

        let hello = |version: &[u8]| {
            let body = [&[10], version, &[0, 1, 2, 3, 4]].concat();
            [&[body.len() as u8, 0, 0, 0], body.as_slice()].concat()
        };
        let of = |data: &[u8]| mysql(3306, &mut Wire::new(data));
        let maria = of(&hello(b"5.5.5-10.6.12-MariaDB-0ubuntu0.22.04.1")).unwrap();
        assert_eq!(names(&maria), ["MariaDB 10.6.12"]);
        assert_eq!(maria.system, "Ubuntu");
        assert_eq!(names(&of(&hello(b"8.0.36")).unwrap()), ["MySQL 8.0.36"]);
        assert_eq!(names(&of(b"\x05\0\0\0\xFFj\x04No").unwrap()), ["MySQL"]);
        assert!(of(b"HTTP/1.1").is_none() && of(b"").is_none());
    }

    #[test]
    fn endless_and_strange_services_end() {
        let endless = vec![b'x'; 100_000];
        assert!(greeting(&mut Wire::new(&endless)).len() <= MAX_READ + 1_024);
        telnet(23, &mut Wire::new(&[255; 50_000]));
        for value in 0..=255 {
            let says = [value; 64];
            telnet(23, &mut Wire::new(&says));
            vnc(5900, &mut Wire::new(&says));
            rdp(&mut Wire::new(&says), false);
            mysql(3306, &mut Wire::new(&says));
        }
    }
}
