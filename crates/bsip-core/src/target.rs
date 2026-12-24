//! Turns what the user types into addresses and ports.

use std::collections::BTreeSet;
use std::fmt;
use std::net::Ipv4Addr;

/// The most addresses one scan may cover.
pub const MAX_ADDRESSES: usize = 65_536;

/// Ports of the "Common" profile.
pub const COMMON_PORTS: [u16; 23] = [
    21, 22, 23, 25, 53, 80, 110, 135, 139, 143, 443, 445, 554, 631, 1433, 3306, 3389, 5432, 5900,
    8000, 8080, 8443, 9100,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// Nothing left to scan.
    Empty,
    /// This part of the text is not an address, range or port.
    Invalid(String),
    /// More than [`MAX_ADDRESSES`].
    TooMany,
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "nothing to scan"),
            Self::Invalid(part) => write!(f, "not understood: {part}"),
            Self::TooMany => write!(f, "more than {MAX_ADDRESSES} addresses"),
        }
    }
}

impl std::error::Error for TargetError {}

/// Splits on commas, semicolons and white space.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|p| !p.is_empty())
}

/// First and last address of one part: `10.0.0.5`, `10.0.0.0/24`, `10.0.0.5-90`,
/// `10.0.0.5-10.0.1.20`.
pub(crate) fn bounds(part: &str) -> Result<(u32, u32), TargetError> {
    let bad = || TargetError::Invalid(part.to_string());
    let ip = |s: &str| s.parse::<Ipv4Addr>().map(u32::from).map_err(|_| bad());
    if let Some((addr, prefix)) = part.split_once('/') {
        let addr = ip(addr)?;
        let prefix: u32 = prefix.parse().map_err(|_| bad())?;
        if prefix > 32 {
            return Err(bad());
        }
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        return Ok((addr & mask, addr | !mask));
    }
    if let Some((from, to)) = part.split_once('-') {
        let first = ip(from)?;
        let last = match to.parse::<u8>() {
            Ok(octet) => (first & 0xFFFF_FF00) | u32::from(octet),
            Err(_) => ip(to)?,
        };
        return if first <= last { Ok((first, last)) } else { Err(bad()) };
    }
    let one = ip(part)?;
    Ok((one, one))
}

/// Sorted addresses in `include` that are not in `exclude`. The network and broadcast address of
/// a block to scan are left out; an excluded block is excluded completely.
pub fn parse_targets(include: &str, exclude: &str) -> Result<Vec<Ipv4Addr>, TargetError> {
    let skip = parts(exclude).map(bounds).collect::<Result<Vec<_>, _>>()?;
    let mut all = BTreeSet::new();
    for part in parts(include) {
        let (mut first, mut last) = bounds(part)?;
        if part.contains('/') && last - first >= 3 {
            (first, last) = (first + 1, last - 1);
        }
        if (last - first) as usize >= MAX_ADDRESSES {
            return Err(TargetError::TooMany);
        }
        all.extend((first..=last).filter(|a| !skip.iter().any(|(f, l)| (f..=l).contains(&a))));
        if all.len() > MAX_ADDRESSES {
            return Err(TargetError::TooMany);
        }
    }
    if all.is_empty() {
        return Err(TargetError::Empty);
    }
    Ok(all.into_iter().map(Ipv4Addr::from).collect())
}

/// The shortest text for sorted addresses, such as `10.0.0.1-10.0.0.9,10.0.0.12`.
/// [`parse_targets`] reads it back.
pub fn to_text(addresses: &[Ipv4Addr]) -> String {
    let mut runs: Vec<(Ipv4Addr, Ipv4Addr)> = Vec::new();
    for ip in addresses {
        match runs.last_mut() {
            Some((_, last)) if u32::from(*ip).wrapping_sub((*last).into()) == 1 => *last = *ip,
            _ => runs.push((*ip, *ip)),
        }
    }
    let texts = runs.iter().map(|(first, last)| match first == last {
        true => first.to_string(),
        false => format!("{first}-{last}"),
    });
    texts.collect::<Vec<_>>().join(",")
}

/// Is this one subnet, range or address? For VLANs, whose addresses are never listed.
pub fn is_block(text: &str) -> bool {
    bounds(text.trim()).is_ok()
}

/// Sorted ports from text such as `80, 443, 8000-8010`. Empty text gives no ports.
pub fn parse_ports(text: &str) -> Result<Vec<u16>, TargetError> {
    let mut all = BTreeSet::new();
    for part in parts(text) {
        let bad = || TargetError::Invalid(part.to_string());
        let port = |s: &str| s.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad);
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to) = (port(from)?, port(to)?);
        if from > to {
            return Err(bad());
        }
        all.extend(from..=to);
    }
    Ok(all.into_iter().collect())
}

/// False for addresses on the internet, which need the user's confirmation.
pub fn is_internal(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let carrier_grade_nat = a == 100 && (64..128).contains(&b);
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || carrier_grade_nat
}
