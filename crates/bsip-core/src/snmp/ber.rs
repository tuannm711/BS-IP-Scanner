//! The part of ASN.1 BER that SNMP uses.

use std::fmt;

/// An object identifier.
#[derive(Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Oid(pub Vec<u32>);

impl Oid {
    pub fn new(parts: &[u32]) -> Self {
        Self(parts.to_vec())
    }

    /// This one with more numbers behind it.
    pub fn with(&self, more: &[u32]) -> Self {
        Self(self.0.iter().chain(more).copied().collect())
    }

    /// The numbers behind `table`.
    pub fn below(&self, table: &Oid) -> Option<&[u32]> {
        self.0.strip_prefix(table.0.as_slice())
    }
}

impl fmt::Debug for Oid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let parts: Vec<String> = self.0.iter().map(u32::to_string).collect();
        f.write_str(&parts.join("."))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Value {
    Number(i64),
    Bytes(Vec<u8>),
    Oid(Oid),
    /// The device does not have this object.
    Missing,
}

pub const INTEGER: u8 = 0x02;
pub const OCTETS: u8 = 0x04;
pub const NULL: u8 = 0x05;
pub const OID: u8 = 0x06;
pub const SEQUENCE: u8 = 0x30;
const ADDRESS: u8 = 0x40;
const COUNTER: u8 = 0x41;
const GAUGE: u8 = 0x42;
const TICKS: u8 = 0x43;
const OPAQUE: u8 = 0x44;
const COUNTER64: u8 = 0x46;

/// One element: its tag, length and contents.
pub fn element(tag: u8, contents: &[u8]) -> Vec<u8> {
    let len = contents.len();
    let mut out = vec![tag];
    if len < 128 {
        out.push(len as u8);
    } else {
        let bytes = len.to_be_bytes();
        let used = &bytes[bytes.iter().position(|b| *b != 0).unwrap_or(7)..];
        out.push(0x80 | used.len() as u8);
        out.extend(used);
    }
    out.extend(contents);
    out
}

pub fn sequence(tag: u8, parts: &[Vec<u8>]) -> Vec<u8> {
    element(tag, &parts.concat())
}

pub fn integer(n: i64) -> Vec<u8> {
    let bytes = n.to_be_bytes();
    let sign = if n < 0 { 0xFF } else { 0 };
    let mut first = 0;
    // As few bytes as possible, but the first bit must stay the sign.
    while first < 7 && bytes[first] == sign && (bytes[first + 1] ^ sign) & 0x80 == 0 {
        first += 1;
    }
    element(INTEGER, &bytes[first..])
}

pub fn oid(oid: &Oid) -> Vec<u8> {
    let mut out = Vec::new();
    let mut put = |n: u32| {
        let digits = (0..5).rev().map(|i| (n >> (7 * i) & 0x7F) as u8);
        let mut digits: Vec<u8> = digits.skip_while(|d| *d == 0).collect();
        if digits.is_empty() {
            digits.push(0);
        }
        let last = digits.len() - 1;
        out.extend(digits.iter().enumerate().map(|(i, d)| if i < last { d | 0x80 } else { *d }));
    };
    if let [first, second, rest @ ..] = oid.0.as_slice() {
        put(first * 40 + second);
        rest.iter().for_each(|n| put(*n));
    }
    element(OID, &out)
}

/// Reads elements one after the other. Everything wrong is None.
#[derive(Clone, Copy)]
pub struct Reader<'a>(pub &'a [u8]);

impl<'a> Reader<'a> {
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn next(&mut self) -> Option<(u8, &'a [u8])> {
        let (tag, rest) = self.0.split_first()?;
        let (first, mut rest) = rest.split_first()?;
        let len = if *first < 128 {
            usize::from(*first)
        } else {
            let count = usize::from(first & 0x7F);
            if count == 0 || count > 4 || rest.len() < count {
                return None;
            }
            let (digits, behind) = rest.split_at(count);
            rest = behind;
            digits.iter().fold(0, |n, b| n << 8 | usize::from(*b))
        };
        if rest.len() < len {
            return None;
        }
        let (contents, behind) = rest.split_at(len);
        self.0 = behind;
        Some((*tag, contents))
    }

    pub fn expect(&mut self, tag: u8) -> Option<&'a [u8]> {
        self.next().filter(|(t, _)| *t == tag).map(|(_, c)| c)
    }

    pub fn inside(&mut self, tag: u8) -> Option<Reader<'a>> {
        self.expect(tag).map(Reader)
    }

    pub fn integer(&mut self) -> Option<i64> {
        self.expect(INTEGER).and_then(signed)
    }
}

fn signed(bytes: &[u8]) -> Option<i64> {
    if bytes.is_empty() || bytes.len() > 8 {
        return None;
    }
    let start = if bytes[0] & 0x80 != 0 { -1 } else { 0 };
    Some(bytes.iter().fold(start, |n: i64, b| n << 8 | i64::from(*b)))
}

/// Counters have no sign. One of 64 bits that is larger than an i64 stops there.
fn unsigned(bytes: &[u8]) -> Option<i64> {
    let bytes = if bytes.first() == Some(&0) { &bytes[1..] } else { bytes };
    if bytes.len() > 8 {
        return None;
    }
    let n = bytes.iter().fold(0u64, |n, b| n << 8 | u64::from(*b));
    Some(i64::try_from(n).unwrap_or(i64::MAX))
}

pub fn read_oid(bytes: &[u8]) -> Option<Oid> {
    let (mut out, mut n, mut open) = (Vec::new(), 0u64, false);
    for b in bytes {
        n = n << 7 | u64::from(b & 0x7F);
        if n > u64::from(u32::MAX) + 80 {
            return None;
        }
        open = b & 0x80 != 0;
        if open {
            continue;
        }
        if out.is_empty() {
            let first = (n / 40).min(2);
            out.extend([first as u32, u32::try_from(n - first * 40).ok()?]);
        } else {
            out.push(u32::try_from(n).ok()?);
        }
        n = 0;
        // The standard allows 128 numbers.
        if out.len() > 128 {
            return None;
        }
    }
    (!open).then_some(Oid(out))
}

pub fn value(tag: u8, contents: &[u8]) -> Option<Value> {
    Some(match tag {
        INTEGER => Value::Number(signed(contents)?),
        COUNTER | GAUGE | TICKS | COUNTER64 => Value::Number(unsigned(contents)?),
        OCTETS | OPAQUE | ADDRESS => Value::Bytes(contents.to_vec()),
        OID => Value::Oid(read_oid(contents)?),
        // No such object, no such instance, end of everything.
        NULL | 0x80..=0x82 => Value::Missing,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_come_back() {
        for n in [0, 1, 127, 128, 255, 256, 65_535, i64::MAX, -1, -128, -129, i64::MIN] {
            let bytes = integer(n);
            assert_eq!(Reader(&bytes).integer(), Some(n), "{bytes:02x?}");
        }
        assert_eq!(integer(127), [2, 1, 127]);
        assert_eq!(integer(128), [2, 2, 0, 128]);
        assert_eq!(value(COUNTER, &[0xFF; 4]), Some(Value::Number(0xFFFF_FFFF)));
        assert_eq!(value(COUNTER64, &[0xFF; 8]), Some(Value::Number(i64::MAX)));
        assert_eq!(value(COUNTER64, &[1; 10]), None);
    }

    #[test]
    fn oids_come_back() {
        for parts in [&[1, 3, 6, 1][..], &[1, 0, 8802, 1, 1, 2], &[2, 999, 3, u32::MAX, 0, 128]] {
            let bytes = oid(&Oid::new(parts));
            let mut reader = Reader(&bytes);
            assert_eq!(read_oid(reader.expect(OID).unwrap()).unwrap().0, parts);
        }
        assert_eq!(oid(&Oid::new(&[1, 3, 6, 1])), [6, 3, 0x2B, 6, 1]);
        assert!(read_oid(&[0x2B, 0x86]).is_none(), "it stops in the middle of a number");
        assert!(read_oid(&[0x2B, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x7F]).is_none());
        let table = Oid::new(&[1, 3, 6]);
        assert_eq!(table.with(&[7, 8]).below(&table), Some(&[7, 8][..]));
        assert_eq!(Oid::new(&[1, 4]).below(&table), None);
    }

    #[test]
    fn lengths_that_lie_are_refused() {
        let long = element(OCTETS, &[7; 300]);
        assert_eq!(long[..4], [4, 0x82, 1, 44]);
        assert_eq!(Reader(&long).expect(OCTETS).unwrap().len(), 300);
        for bad in [&[][..], &[4], &[4, 5, 1], &[4, 0x80, 0], &[4, 0x85, 1, 1, 1, 1, 1],
            &[4, 0x84, 0xFF, 0xFF, 0xFF, 0xFF, 0]]
        {
            assert!(Reader(bad).next().is_none(), "{bad:?}");
        }
    }
}
