//! Hardware addresses.

use std::fmt;
use std::str::FromStr;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Mac(pub [u8; 6]);

/// Prefixes that virtual machines and containers use. They carry the "locally administered" bit
/// but belong to one machine for its whole life.
const VIRTUAL: [[u8; 3]; 3] = [[0x52, 0x54, 0x00], [0x02, 0x42, 0xAC], [0x02, 0x42, 0x0A]];

impl Mac {
    /// Accepts only addresses that can belong to one device.
    pub fn from_device(bytes: [u8; 6]) -> Option<Self> {
        let group = bytes[0] & 1 == 1;
        (!group && bytes != [0; 6]).then_some(Self(bytes))
    }

    /// True when the device probably made the address up, as phones do.
    pub fn is_randomised(self) -> bool {
        let prefix = [self.0[0], self.0[1], self.0[2]];
        self.0[0] & 2 == 2 && !VIRTUAL.contains(&prefix)
    }

    /// True for the addresses of redundant routers (VRRP, HSRP, GLBP). They come from a standard,
    /// so different networks have the same ones.
    pub fn is_virtual_router(self) -> bool {
        matches!(
            self.0,
            [0x00, 0x00, 0x5E, 0x00, 0x01, _]
                | [0x00, 0x00, 0x0C, 0x07, 0xAC, _]
                | [0x00, 0x00, 0x0C, 0x9F, 0xF0..=0xFF, _]
                | [0x00, 0x07, 0xB4, 0x00, _, _]
        )
    }
}

impl fmt::Display for Mac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let [a, b, c, d, e, g] = self.0;
        write!(f, "{a:02X}:{b:02X}:{c:02X}:{d:02X}:{e:02X}:{g:02X}")
    }
}

impl FromStr for Mac {
    type Err = ();

    /// Accepts `AA:BB:CC:DD:EE:FF`, `aa-bb-…`, `aabb.ccdd.eeff` and plain digits.
    fn from_str(text: &str) -> Result<Self, ()> {
        let digits: Vec<u8> = text
            .chars()
            .filter(|c| !matches!(c, ':' | '-' | '.'))
            .map(|c| c.to_digit(16).map(|d| d as u8).ok_or(()))
            .collect::<Result<_, _>>()?;
        if digits.len() != 12 {
            return Err(());
        }
        let mut bytes = [0; 6];
        for (byte, pair) in bytes.iter_mut().zip(digits.chunks(2)) {
            *byte = pair[0] << 4 | pair[1];
        }
        Ok(Self(bytes))
    }
}
