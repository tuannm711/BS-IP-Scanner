//! Requests and answers. There is no request that changes anything, on purpose.

use super::ber::{element, integer, oid, read_oid, sequence, value, Oid, Reader, Value};
use super::ber::{NULL, OCTETS, OID, SEQUENCE};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Get,
    Next,
    /// The next ones, at most so many per object.
    Bulk(u8),
}

pub const RESPONSE: u8 = 0xA2;
pub const REPORT: u8 = 0xA8;
/// The version in a message of version 2c.
const V2C: i64 = 1;

/// What is inside a message: the question.
pub fn question(ask: Ask, id: i32, objects: &[Oid]) -> Vec<u8> {
    let (tag, a, b) = match ask {
        Ask::Get => (0xA0, 0, 0),
        Ask::Next => (0xA1, 0, 0),
        Ask::Bulk(most) => (0xA5, 0, i64::from(most)),
    };
    let object = |o: &Oid| sequence(SEQUENCE, &[oid(o), element(NULL, &[])]);
    let objects: Vec<Vec<u8>> = objects.iter().map(object).collect();
    let list = sequence(SEQUENCE, &objects);
    sequence(tag, &[integer(id.into()), integer(a), integer(b), list])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Answer {
    pub tag: u8,
    pub id: i64,
    /// 0 is good; 1 is "too much for one answer".
    pub error: i64,
    pub values: Vec<(Oid, Value)>,
}

pub fn answer(reader: &mut Reader) -> Option<Answer> {
    let (tag, contents) = reader.next()?;
    if tag != RESPONSE && tag != REPORT {
        return None;
    }
    let mut r = Reader(contents);
    let (id, error, _) = (r.integer()?, r.integer()?, r.integer()?);
    let mut list = r.inside(SEQUENCE)?;
    let mut values = Vec::new();
    while !list.is_empty() {
        let mut one = list.inside(SEQUENCE)?;
        let name = read_oid(one.expect(OID)?)?;
        let (tag, contents) = one.next()?;
        values.push((name, value(tag, contents)?));
    }
    Some(Answer { tag, id, error, values })
}

/// A whole message of version 2c.
pub fn v2c(community: &str, question: Vec<u8>) -> Vec<u8> {
    let community = element(OCTETS, community.as_bytes());
    sequence(SEQUENCE, &[integer(V2C), community, question])
}

pub fn read_v2c(message: &[u8], community: &str) -> Option<Answer> {
    let mut r = Reader(message).inside(SEQUENCE)?;
    let is_ours = r.integer()? == V2C && r.expect(OCTETS)? == community.as_bytes();
    if !is_ours {
        return None;
    }
    answer(&mut r)
}
