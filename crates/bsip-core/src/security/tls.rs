//! The first two messages of an encrypted connection: ours, and what the service answers. It
//! tells which versions it accepts and shows its certificate. The connection ends there, so no
//! key is ever agreed on.

use super::cert::{self, Certificate};
use std::io::{Read, Write};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Version {
    Ssl3,
    Tls10,
    Tls11,
    Tls12,
    Tls13,
}

impl Version {
    pub const ALL: [Version; 5] =
        [Version::Ssl3, Version::Tls10, Version::Tls11, Version::Tls12, Version::Tls13];

    pub fn text(self) -> &'static str {
        match self {
            Version::Ssl3 => "SSL 3",
            Version::Tls10 => "1.0",
            Version::Tls11 => "1.1",
            Version::Tls12 => "1.2",
            Version::Tls13 => "1.3",
        }
    }

    pub fn from_text(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.text() == text)
    }

    fn number(self) -> u16 {
        0x0300 + Self::ALL.iter().position(|v| *v == self).unwrap_or(0) as u16
    }

    fn from_number(number: u16) -> Option<Self> {
        Self::ALL.into_iter().find(|v| v.number() == number)
    }

    /// Known to be breakable.
    pub fn is_old(self) -> bool {
        self < Version::Tls12
    }
}

/// Everything that devices of the last twenty years may want. The choice shows only what they
/// accept; nothing is sent with it.
const OLD_CIPHERS: [u16; 22] = [
    0xC02F, 0xC02B, 0xC030, 0xC02C, 0xCCA8, 0xCCA9, 0xC013, 0xC014, 0xC009, 0xC00A, 0x009C, 0x009D,
    0x009E, 0x002F, 0x0035, 0x003C, 0x0033, 0x0039, 0x000A, 0x0005, 0x0004, 0x0016,
];
const NEW_CIPHERS: [u16; 3] = [0x1301, 0x1302, 0x1303];
/// More than a chain of certificates needs.
const MAX_ANSWER: usize = 64 * 1024;

fn sized(out: &mut Vec<u8>, inside: &[u8]) {
    out.extend((inside.len() as u16).to_be_bytes());
    out.extend(inside);
}

fn extension(out: &mut Vec<u8>, kind: u16, inside: &[u8]) {
    out.extend(kind.to_be_bytes());
    sized(out, inside);
}

/// Our first message. `most` is the newest version that we say we know.
fn hello(most: Version, random: &[u8; 32]) -> Vec<u8> {
    let is_new = most == Version::Tls13;
    let number = if is_new { Version::Tls12.number() } else { most.number() };
    let mut body = number.to_be_bytes().to_vec();
    body.extend(random);
    // TLS 1.3 wants a session number, as old boxes on the way expect one.
    body.push(if is_new { 32 } else { 0 });
    if is_new {
        body.extend(random);
    }
    let ciphers: &[u16] = if is_new { &NEW_CIPHERS } else { &OLD_CIPHERS };
    sized(&mut body, &ciphers.iter().flat_map(|c| c.to_be_bytes()).collect::<Vec<_>>());
    body.extend([1, 0]);
    let mut more = vec![];
    // X25519, P-256, P-384, P-521.
    extension(&mut more, 10, &[0, 8, 0, 29, 0, 23, 0, 24, 0, 25]);
    extension(&mut more, 11, &[1, 0]);
    let signatures = [4, 3, 8, 4, 4, 1, 5, 3, 8, 5, 5, 1, 8, 6, 6, 1, 8, 7, 2, 1, 2, 3];
    let mut list = vec![];
    sized(&mut list, &signatures);
    extension(&mut more, 13, &list);
    if is_new {
        extension(&mut more, 43, &[2, 3, 4]);
        extension(&mut more, 45, &[1, 1]);
        let mut share = vec![0, 29];
        sized(&mut share, random);
        let mut shares = vec![];
        sized(&mut shares, &share);
        extension(&mut more, 51, &shares);
    }
    sized(&mut body, &more);
    let mut message = vec![1, 0];
    sized(&mut message, &body);
    let mut out = vec![22, 3, if most == Version::Ssl3 { 0 } else { 1 }];
    sized(&mut out, &message);
    out
}

/// The version that a service chose, and its certificate when it is shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub version: Version,
    pub certificate: Option<Certificate>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

/// The version in the answer to our hello.
fn chosen(body: &[u8]) -> Option<Version> {
    let version = u16_at(body, 0)?;
    let session = usize::from(*body.get(34)?);
    // Session, cipher, compression; then the extensions, where TLS 1.3 says its true version.
    let mut at = 35 + session + 3;
    if let Some(len) = u16_at(body, at) {
        at += 2;
        let end = (at + usize::from(len)).min(body.len());
        while at + 4 <= end {
            let (kind, len) = (u16_at(body, at)?, usize::from(u16_at(body, at + 2)?));
            if kind == 43 && len == 2 {
                return Version::from_number(u16_at(body, at + 4)?);
            }
            at += 4 + len;
        }
    }
    Version::from_number(version)
}

fn u24(data: &[u8]) -> usize {
    data.iter().take(3).fold(0, |n, b| n << 8 | usize::from(*b))
}

/// Says hello and reads until the certificate has come. Nothing when the service refuses.
pub fn ask(stream: &mut (impl Read + Write), most: Version, random: &[u8; 32]) -> Option<Answer> {
    stream.write_all(&hello(most, random)).ok()?;
    let mut messages: Vec<u8> = vec![];
    let mut version = None;
    let mut read = 0;
    while read < MAX_ANSWER {
        let mut head = [0; 5];
        if stream.read_exact(&mut head).is_err() {
            break;
        }
        let len = usize::from(u16::from_be_bytes([head[3], head[4]]));
        // Anything but a message of the greeting: an alarm, or no TLS at all.
        if head[0] != 22 || head[1] != 3 || len == 0 || len > 0x4800 {
            break;
        }
        let mut part = vec![0; len];
        if stream.read_exact(&mut part).is_err() {
            break;
        }
        read += len;
        messages.extend(part);
        while messages.len() >= 4 && messages.len() >= 4 + u24(&messages[1..]) {
            let end = 4 + u24(&messages[1..]);
            let (kind, body) = (messages[0], &messages[4..end]);
            match (kind, version) {
                (2, None) => {
                    let found = chosen(body)?;
                    // Everything after this is encrypted.
                    if found == Version::Tls13 {
                        return Some(Answer { version: found, certificate: None });
                    }
                    version = Some(found);
                }
                (11, Some(version)) => {
                    let certificate = body.get(3..6).and_then(|len| {
                        cert::read(body.get(6..6 + u24(len))?)
                    });
                    return Some(Answer { version, certificate });
                }
                // The end of the greeting without a certificate, or something unexpected.
                (14, _) | (_, None) => return Some(Answer { version: version?, certificate: None }),
                _ => {}
            }
            messages.drain(..end);
        }
    }
    version.map(|version| Answer { version, certificate: None })
}

/// Which hellos are still worth asking after the first answer, which offered TLS 1.2.
pub fn others(first: Option<&Answer>) -> Vec<Version> {
    let mut out = vec![Version::Tls13];
    match first.map(|a| a.version) {
        Some(Version::Tls12) => out.extend([Version::Tls10, Version::Tls11]),
        Some(Version::Tls11) => out.push(Version::Tls10),
        _ => {}
    }
    out
}

#[cfg(test)]
pub mod sample {
    use super::*;

    /// What a service answers that chooses `version`, cut into records of `size`.
    pub fn answer(version: Version, certificate: &[u8], size: usize) -> Vec<u8> {
        let is_new = version == Version::Tls13;
        let mut body = version.number().min(0x0303).to_be_bytes().to_vec();
        body.extend([9; 32]);
        body.extend([0, 0xC0, 0x2F, 0]);
        if is_new {
            body.extend([0, 6, 0, 43, 0, 2, 3, 4]);
        }
        let mut messages = vec![2, 0];
        sized(&mut messages, &body);
        let long = |inside: &[u8]| [&(inside.len() as u32).to_be_bytes()[1..], inside].concat();
        messages.push(11);
        messages.extend(long(&long(&long(certificate))));
        messages.extend([14, 0, 0, 0]);
        let mut out = vec![];
        for part in messages.chunks(size) {
            out.extend([22, 3, 3]);
            sized(&mut out, part);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::security::cert::sample::rsa;
    use crate::security::talk::sample::Wire;

    fn say(answer: &[u8], most: Version) -> Option<Answer> {
        ask(&mut Wire::new(answer), most, &[5; 32])
    }

    #[test]
    fn the_version_and_the_certificate_are_read() {
        let certificate = rsa("Vigor Router", None, "360314000000Z", 256);
        for size in [1, 7, 100, 16_000] {
            let answer = sample::answer(Version::Tls12, &certificate, size);
            let found = say(&answer, Version::Tls12).unwrap();
            assert_eq!(found.version, Version::Tls12);
            assert_eq!(found.certificate.unwrap().subject, "Vigor Router");
        }
        let new = say(&sample::answer(Version::Tls13, &certificate, 99), Version::Tls13).unwrap();
        assert_eq!(new, Answer { version: Version::Tls13, certificate: None });
        let old = say(&sample::answer(Version::Tls10, b"broken", 99), Version::Tls12).unwrap();
        assert_eq!(old, Answer { version: Version::Tls10, certificate: None });
    }

    #[test]
    fn refusals_and_other_services_are_no_answer() {
        assert_eq!(say(&[21, 3, 1, 0, 2, 2, 70], Version::Tls10), None);
        assert_eq!(say(b"HTTP/1.1 400 Bad Request\r\n\r\n", Version::Tls12), None);
        assert_eq!(say(b"", Version::Tls12), None);
        let whole = sample::answer(Version::Tls12, &rsa("x", None, "360314000000Z", 128), 50);
        for end in 0..whole.len() {
            say(&whole[..end], Version::Tls12);
        }
        for i in 0..whole.len() {
            let mut whole = whole.clone();
            whole[i] = 0xFF;
            say(&whole, Version::Tls12);
        }
    }

    #[test]
    fn the_lengths_of_our_hello_are_right() {
        for version in Version::ALL {
            let data = hello(version, &[1; 32]);
            assert_eq!(usize::from(u16_at(&data, 3).unwrap()) + 5, data.len());
            assert_eq!(u24(&data[6..]) + 9, data.len());
            let session = usize::from(data[9 + 34]);
            let at = 9 + 35 + session;
            let ciphers = usize::from(u16_at(&data, at).unwrap());
            let more = at + 2 + ciphers + 2;
            assert_eq!(more + 2 + usize::from(u16_at(&data, more).unwrap()), data.len());
        }
        assert_eq!(others(None), [Version::Tls13]);
        let tls12 = Answer { version: Version::Tls12, certificate: None };
        assert_eq!(others(Some(&tls12)).len(), 3);
    }
}
