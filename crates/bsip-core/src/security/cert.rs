//! Reads the certificate of a service (X.509). It only says what is written there; whether to
//! trust it is another question.

use crate::text::clean;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Certificate {
    /// For whom and by whom it was made.
    pub subject: String,
    pub issuer: String,
    /// The device signed it itself.
    pub own: bool,
    /// Seconds since 1970.
    pub from: i64,
    pub until: i64,
    /// `RSA`, `ECDSA`, `Ed25519`, or empty.
    pub key: String,
    pub bits: u32,
    /// Other names it is valid for.
    pub names: Vec<String>,
}

impl Certificate {
    /// Whole days until it ends; negative when it has ended.
    pub fn days_left(&self, now: i64) -> i64 {
        (self.until - now).div_euclid(86_400)
    }

    /// Easy to break by today's measure.
    pub fn is_weak(&self) -> bool {
        self.key == "RSA" && (1..2_048).contains(&self.bits)
    }
}

/// One element: its tag, what is in it, and what follows.
struct Element<'a> {
    tag: u8,
    inside: &'a [u8],
    whole: &'a [u8],
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<Element<'a>> {
        let data = self.0;
        let (tag, first) = (*data.first()?, *data.get(1)?);
        let (len, head) = match first {
            0..=0x7F => (usize::from(first), 2),
            0x81..=0x83 => {
                let size = usize::from(first & 0x7F);
                let bytes = data.get(2..2 + size)?;
                (bytes.iter().fold(0, |n, b| n << 8 | usize::from(*b)), 2 + size)
            }
            _ => return None,
        };
        let inside = data.get(head..head + len)?;
        self.0 = &data[head + len..];
        Some(Element { tag, inside, whole: &data[..head + len] })
    }

    fn of(&mut self, tag: u8) -> Option<Element<'a>> {
        self.next().filter(|e| e.tag == tag)
    }
}

const SEQUENCE: u8 = 0x30;
const INTEGER: u8 = 0x02;
const OID: u8 = 0x06;
const BITS: u8 = 0x03;
const OCTETS: u8 = 0x04;

const COMMON_NAME: &[u8] = &[0x55, 4, 3];
const ORGANISATION: &[u8] = &[0x55, 4, 10];
const OTHER_NAMES: &[u8] = &[0x55, 0x1D, 0x11];
const RSA: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 1, 1, 1];
const EC: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 2, 1];
const ED25519: &[u8] = &[0x2B, 0x65, 0x70];
const P256: &[u8] = &[0x2A, 0x86, 0x48, 0xCE, 0x3D, 3, 1, 7];
const P384: &[u8] = &[0x2B, 0x81, 4, 0, 34];
const P521: &[u8] = &[0x2B, 0x81, 4, 0, 35];

fn string(e: &Element) -> String {
    match e.tag {
        // Two bytes for each letter.
        0x1E => {
            let units: Vec<u16> =
                e.inside.as_chunks().0.iter().map(|c| u16::from_be_bytes(*c)).collect();
            String::from_utf16_lossy(&units)
        }
        _ => match std::str::from_utf8(e.inside) {
            Ok(text) => text.into(),
            Err(_) => e.inside.iter().map(|b| char::from(*b)).collect(),
        },
    }
}

/// The common name and the organisation.
fn name(data: &[u8]) -> (Option<String>, Option<String>) {
    let (mut common, mut organisation) = (None, None);
    let mut sets = Reader(data);
    while let Some(set) = sets.next() {
        let mut pairs = Reader(set.inside);
        while let Some(pair) = pairs.next() {
            let mut pair = Reader(pair.inside);
            let (Some(kind), Some(value)) = (pair.of(OID), pair.next()) else { continue };
            let text = clean(&string(&value));
            match kind.inside {
                COMMON_NAME => common = common.or(text),
                ORGANISATION => organisation = organisation.or(text),
                _ => {}
            }
        }
    }
    (common, organisation)
}

/// Days since 1970 of a day in the calendar.
fn days(year: i64, month: i64, day: i64) -> i64 {
    // The year begins in March, so that the odd day comes last.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, month) = (year.div_euclid(400), (month + 9) % 12);
    let (of_era, of_year) = (year.rem_euclid(400), (153 * month + 2) / 5 + day - 1);
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

fn time(e: &Element) -> Option<i64> {
    let text = std::str::from_utf8(e.inside).ok()?;
    let digits = text.trim_end_matches('Z');
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let (year, rest) = match e.tag {
        0x17 => {
            let year: i64 = digits.get(..2)?.parse().ok()?;
            (if year < 50 { 2_000 + year } else { 1_900 + year }, digits.get(2..)?)
        }
        0x18 => (digits.get(..4)?.parse().ok()?, digits.get(4..)?),
        _ => return None,
    };
    let two = |at: usize| rest.get(at..at + 2).map_or(Some(0), |t| t.parse::<i64>().ok());
    let (month, day) = (two(0)?, two(2)?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    Some(days(year, month, day) * 86_400 + two(4)? * 3_600 + two(6)? * 60 + two(8)?)
}

/// The kind and the size of a public key.
fn key(data: &[u8]) -> Option<(&'static str, u32)> {
    let mut parts = Reader(data);
    let mut algorithm = Reader(parts.of(SEQUENCE)?.inside);
    let kind = algorithm.of(OID)?.inside;
    match kind {
        RSA => {
            let bits = parts.of(BITS)?.inside.get(1..)?;
            let number = Reader(Reader(bits).of(SEQUENCE)?.inside).of(INTEGER)?.inside;
            let start = number.iter().position(|b| *b != 0)?;
            let size = (number.len() - start) as u32 * 8 - number[start].leading_zeros();
            Some(("RSA", size))
        }
        EC => {
            let size = match algorithm.of(OID)?.inside {
                P256 => 256,
                P384 => 384,
                P521 => 521,
                _ => 0,
            };
            Some(("ECDSA", size))
        }
        ED25519 => Some(("Ed25519", 256)),
        _ => None,
    }
}

/// The names in the extensions.
fn names(data: &[u8]) -> Vec<String> {
    let mut out = vec![];
    let Some(list) = Reader(data).of(SEQUENCE) else { return out };
    let mut extensions = Reader(list.inside);
    while let Some(extension) = extensions.next() {
        let mut parts = Reader(extension.inside);
        if parts.of(OID).is_none_or(|kind| kind.inside != OTHER_NAMES) {
            continue;
        }
        while let Some(part) = parts.next() {
            let Some(list) = Some(part).filter(|p| p.tag == OCTETS) else { continue };
            let Some(list) = Reader(list.inside).of(SEQUENCE) else { continue };
            let mut all = Reader(list.inside);
            while let Some(one) = all.next().filter(|_| out.len() < 20) {
                match (one.tag, one.inside) {
                    (0x82, _) => out.extend(clean(&string(&one))),
                    (0x87, [a, b, c, d]) => out.push(format!("{a}.{b}.{c}.{d}")),
                    _ => {}
                }
            }
        }
    }
    out
}

/// Reads a certificate in its binary form. Nothing when it is damaged.
pub fn read(data: &[u8]) -> Option<Certificate> {
    let whole = Reader(data).of(SEQUENCE)?;
    let mut parts = Reader(Reader(whole.inside).of(SEQUENCE)?.inside);
    let first = parts.next()?;
    if first.tag == 0xA0 {
        parts.of(INTEGER)?;
    }
    parts.of(SEQUENCE)?;
    let issuer = parts.of(SEQUENCE)?;
    let mut valid = Reader(parts.of(SEQUENCE)?.inside);
    let (from, until) = (time(&valid.next()?)?, time(&valid.next()?)?);
    let subject = parts.of(SEQUENCE)?;
    let (key, bits) = key(parts.of(SEQUENCE)?.inside).unwrap_or_default();
    let mut all = vec![];
    while let Some(part) = parts.next() {
        if part.tag == 0xA3 {
            all = names(part.inside);
        }
    }
    let (common, organisation) = name(subject.inside);
    let (by, by_organisation) = name(issuer.inside);
    Some(Certificate {
        subject: common.or(organisation).or(all.first().cloned()).unwrap_or_default(),
        issuer: by_organisation.or(by).unwrap_or_default(),
        own: issuer.whole == subject.whole,
        from,
        until,
        key: key.into(),
        bits,
        names: all,
    })
}

#[cfg(test)]
pub mod sample {
    //! Certificates put together by hand, with invented names.

    fn element(tag: u8, inside: &[u8]) -> Vec<u8> {
        let len = inside.len();
        let mut out = vec![tag];
        match len {
            0..=0x7F => out.push(len as u8),
            0x80..=0xFF => out.extend([0x81, len as u8]),
            _ => out.extend([0x82, (len >> 8) as u8, len as u8]),
        }
        out.extend(inside);
        out
    }

    fn name(organisation: &str, common: &str) -> Vec<u8> {
        let part = |kind: u8, text: &str| {
            let pair = [element(6, &[0x55, 4, kind]), element(12, text.as_bytes())].concat();
            element(0x31, &element(0x30, &pair))
        };
        let organisation = Some(organisation).filter(|o| !o.is_empty()).map(|o| part(10, o));
        element(0x30, &[organisation.unwrap_or_default(), part(3, common)].concat())
    }

    /// An RSA certificate; `issuer` is its organisation and its name.
    pub fn rsa(subject: &str, issuer: Option<(&str, &str)>, until: &str, bytes: usize) -> Vec<u8> {
        let algorithm = |oid: &[u8]| element(0x30, &[element(6, oid), vec![5, 0]].concat());
        let mut number = vec![0, 0xC1];
        number.resize(bytes + 1, 7);
        let number = element(0x30, &[element(2, &number), element(2, &[1, 0, 1])].concat());
        let public = element(3, &[vec![0], number].concat());
        let subject_name = name("", subject);
        let issuer = issuer.map_or(subject_name.clone(), |(o, c)| name(o, c));
        let names = [element(0x82, b"nas.example"), element(0x87, &[10, 0, 0, 5])].concat();
        let names = [element(6, super::OTHER_NAMES), element(4, &element(0x30, &names))].concat();
        let body = [
            element(0xA0, &element(2, &[2])),
            element(2, &[1]),
            algorithm(&[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 1, 1, 11]),
            issuer,
            element(0x30, &[element(0x17, b"200101000000Z"), element(0x17, until.as_bytes())]
                .concat()),
            subject_name,
            element(0x30, &[algorithm(super::RSA), public].concat()),
            element(0xA3, &element(0x30, &element(0x30, &names))),
        ];
        let rest = [algorithm(&[0x2A]), element(3, &[0; 9])].concat();
        element(0x30, &[element(0x30, &body.concat()), rest].concat())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_certificate_is_read() {
        let c = read(&sample::rsa("HP LaserJet", None, "220101000000Z", 128)).unwrap();
        assert_eq!((c.subject.as_str(), c.issuer.as_str()), ("HP LaserJet", "HP LaserJet"));
        assert!(c.own);
        assert_eq!((c.key.as_str(), c.bits, c.is_weak()), ("RSA", 1_024, true));
        assert_eq!((c.from, c.until), (1_577_836_800, 1_640_995_200));
        assert_eq!(c.names, ["nas.example", "10.0.0.5"]);
        assert_eq!((c.days_left(1_640_995_200 - 86_400), c.days_left(1_640_995_201)), (1, -1));
        let by = Some(("Let's Encrypt", "R11"));
        let c = read(&sample::rsa("nas.example", by, "270106120000Z", 256)).unwrap();
        assert_eq!((c.issuer.as_str(), c.own, c.is_weak()), ("Let's Encrypt", false, false));
    }

    #[test]
    fn damaged_ones_do_no_harm() {
        let data = sample::rsa("x", None, "270106120000Z", 128);
        for end in 0..data.len() {
            assert_eq!(read(&data[..end]), None);
        }
        for i in 0..data.len() {
            for value in [0, 0x7F, 0x82, 0xFF] {
                let mut data = data.clone();
                data[i] = value;
                read(&data);
            }
        }
    }

    #[test]
    fn the_calendar_is_right() {
        assert_eq!((days(1970, 1, 1), days(2000, 2, 29), days(2026, 12, 25)), (0, 11_016, 20_812));
    }
}
