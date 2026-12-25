//! What open services say about themselves, and what is dangerous about it. Nothing here logs in,
//! tries a password or tries out a weakness. No clock and no database.

pub mod cert;
pub mod judge;
pub mod known;
pub mod product;
pub mod talk;
pub mod tls;

use cert::Certificate;
use product::Product;
use tls::Version;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Ssh,
    Telnet,
    Rdp,
    Vnc,
    Ftp,
    Smb,
    Web,
    Mail,
    /// The picture of a camera (RTSP).
    Camera,
    Database,
    Other,
}

const KINDS: [(Kind, &str); 11] = [
    (Kind::Ssh, "ssh"),
    (Kind::Telnet, "telnet"),
    (Kind::Rdp, "rdp"),
    (Kind::Vnc, "vnc"),
    (Kind::Ftp, "ftp"),
    (Kind::Smb, "smb"),
    (Kind::Web, "web"),
    (Kind::Mail, "mail"),
    (Kind::Camera, "camera"),
    (Kind::Database, "database"),
    (Kind::Other, "other"),
];

/// How the services are sorted on the screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Remote,
    Files,
    Web,
    Other,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Remote, Group::Files, Group::Web, Group::Other];
}

impl Kind {
    /// The name in the database. Never change one.
    pub fn code(self) -> &'static str {
        KINDS.iter().find(|(kind, _)| *kind == self).map_or("", |(_, code)| code)
    }

    pub fn from_code(code: &str) -> Self {
        KINDS.iter().find(|(_, c)| *c == code).map_or(Kind::Other, |(kind, _)| *kind)
    }

    pub fn group(self) -> Group {
        match self {
            Kind::Ssh | Kind::Telnet | Kind::Rdp | Kind::Vnc => Group::Remote,
            Kind::Ftp | Kind::Smb => Group::Files,
            Kind::Web => Group::Web,
            Kind::Mail | Kind::Camera | Kind::Database | Kind::Other => Group::Other,
        }
    }
}

/// Something that a service showed without being logged in to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Mark {
    /// It lets everybody in.
    NoPassword,
    /// It asks for a password.
    Login,
    /// A page without encryption that leads to an encrypted one.
    ToSecure,
    Smb1,
    /// SMB signatures are possible but nobody has to use them.
    Unsigned,
    Ssh1,
    /// Remote Desktop shows its login screen to people whom it has not checked.
    NoNla,
}

const MARKS: [(Mark, &str); 7] = [
    (Mark::NoPassword, "open"),
    (Mark::Login, "login"),
    (Mark::ToSecure, "to-secure"),
    (Mark::Smb1, "smb1"),
    (Mark::Unsigned, "unsigned"),
    (Mark::Ssh1, "ssh1"),
    (Mark::NoNla, "no-nla"),
];

impl Mark {
    pub fn code(self) -> &'static str {
        MARKS.iter().find(|(mark, _)| *mark == self).map_or("", |(_, code)| code)
    }

    pub fn from_code(code: &str) -> Option<Self> {
        MARKS.iter().find(|(_, c)| *c == code).map(|(mark, _)| *mark)
    }
}

/// How a service encrypts.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Tls {
    /// The versions that it accepted, the oldest first.
    pub versions: Vec<Version>,
    /// Unknown when it only speaks TLS 1.3, which hides it.
    pub certificate: Option<Certificate>,
}

/// What one open port told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Service {
    pub port: u16,
    pub kind: Kind,
    /// Its own words, one line below the other.
    pub text: String,
    /// The program that answers comes first.
    pub products: Vec<Product>,
    /// The system it runs on, when it says so.
    pub system: String,
    pub marks: Vec<Mark>,
    pub tls: Option<Tls>,
}

impl Service {
    pub fn new(port: u16, kind: Kind) -> Self {
        let (text, system) = (String::new(), String::new());
        Self { port, kind, text, products: vec![], system, marks: vec![], tls: None }
    }

    pub fn has(&self, mark: Mark) -> bool {
        self.marks.contains(&mark)
    }

    pub fn mark(&mut self, mark: Mark) {
        if !self.has(mark) {
            self.marks.push(mark);
        }
    }
}

/// The longest text of a service that is kept.
const MAX_TEXT: usize = 600;

/// Makes the words of a service safe to store and to show. Lines stay lines.
pub fn words(raw: &str) -> String {
    let lines = raw.split(['\r', '\n']).filter_map(crate::text::clean);
    let mut out = String::new();
    for line in lines {
        if out.len() + line.len() > MAX_TEXT {
            break;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        out.push_str(&line);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_read_back() {
        for (kind, code) in KINDS {
            assert_eq!((kind.code(), Kind::from_code(code)), (code, kind));
        }
        for (mark, code) in MARKS {
            assert_eq!((mark.code(), Mark::from_code(code)), (code, Some(mark)));
        }
    }

    #[test]
    fn words_keep_their_lines_and_lose_tricks() {
        assert_eq!(words("\r\n a\u{202E}b \r\n\r\n\x07\r\nc"), "ab\nc");
        let long = "x".repeat(200) + "\n";
        assert_eq!(words(&long.repeat(9)).lines().count(), 2);
    }
}
