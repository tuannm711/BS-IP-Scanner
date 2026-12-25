//! Who hands out addresses: the question and the answers of DHCP as bytes, and what they mean.
//! Only DISCOVER is ever written, so no address is taken.

use crate::mac::Mac;
use std::net::Ipv4Addr;

pub const SERVER_PORT: u16 = 67;
pub const CLIENT_PORT: u16 = 68;
const MAGIC: [u8; 4] = [99, 130, 83, 99];
const OPTIONS: usize = 240;
/// Older servers do not read shorter messages.
const SHORTEST: usize = 300;

/// What one server offers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Offer {
    pub server: Ipv4Addr,
    pub address: Ipv4Addr,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
    /// Seconds.
    pub lease: Option<u32>,
}

/// "Who hands out addresses?" With the MAC address of this computer, so that a server offers the
/// address it has already.
pub fn discover(xid: u32, mac: Mac) -> Vec<u8> {
    let mut out = vec![0u8; OPTIONS];
    // A question, Ethernet, six bytes of address.
    out[..3].copy_from_slice(&[1, 1, 6]);
    out[4..8].copy_from_slice(&xid.to_be_bytes());
    // The answer goes to everybody, because this program is not the DHCP client of Windows.
    out[10] = 0x80;
    out[28..34].copy_from_slice(&mac.0);
    out[236..240].copy_from_slice(&MAGIC);
    out.extend([53, 1, 1]);
    out.extend([61, 7, 1]);
    out.extend(mac.0);
    // What we want to know: mask, gateway, DNS, lease, server.
    out.extend([55, 5, 1, 3, 6, 51, 54]);
    out.push(255);
    out.resize(out.len().max(SHORTEST), 0);
    out
}

fn address(bytes: &[u8]) -> Option<Ipv4Addr> {
    let four: [u8; 4] = bytes.get(..4)?.try_into().ok()?;
    Some(Ipv4Addr::from(four)).filter(|ip| !ip.is_unspecified())
}

/// Reads an offer that answers our question. Anything else is none.
pub fn offer(message: &[u8], xid: u32, mac: Mac, from: Ipv4Addr) -> Option<Offer> {
    let is_ours = message.len() >= OPTIONS
        && message[0] == 2
        && message[4..8] == xid.to_be_bytes()
        && message[28..34] == mac.0
        && message[236..240] == MAGIC;
    if !is_ours {
        return None;
    }
    let mut out = Offer {
        server: from,
        address: address(&message[16..20])?,
        gateway: None,
        dns: vec![],
        lease: None,
    };
    let (mut rest, mut kind) = (&message[OPTIONS..], None);
    while let Some((&code, tail)) = rest.split_first() {
        match code {
            0 => {
                rest = tail;
                continue;
            }
            255 => break,
            _ => {}
        }
        let Some((&len, tail)) = tail.split_first() else { break };
        let Some(value) = tail.get(..usize::from(len)) else { break };
        rest = &tail[usize::from(len)..];
        match code {
            53 => kind = value.first().copied(),
            3 => out.gateway = address(value),
            6 => out.dns = value.chunks(4).take(4).filter_map(address).collect(),
            51 => {
                let four = value.get(..4).and_then(|v| v.try_into().ok());
                out.lease = four.map(u32::from_be_bytes);
            }
            54 => out.server = address(value).unwrap_or(out.server),
            _ => {}
        }
    }
    (kind == Some(2)).then_some(out)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    Right,
    Stranger,
}

/// Which servers belong here: those the user allowed, the gateway of the site, and the only one
/// when it leads to that gateway.
pub fn judge(offers: &[Offer], gateway: Option<Ipv4Addr>, allowed: &[Ipv4Addr]) -> Vec<Stand> {
    let is_right = |o: &Offer| {
        allowed.contains(&o.server)
            || gateway == Some(o.server)
            || (offers.len() == 1 && (gateway.is_none() || o.gateway == gateway))
    };
    offers.iter().map(|o| if is_right(o) { Stand::Right } else { Stand::Stranger }).collect()
}

/// `192.168.1.100-192.168.1.140`, `192.168.1.100 - 140` and the like. None when it is no range.
pub fn range(text: &str) -> Option<(Ipv4Addr, Ipv4Addr)> {
    let clean = text.replace(['–', '—'], "-").replace("đến", "-").replace("to", "-");
    let (first, last) = clean.split_once('-')?;
    let first: Ipv4Addr = first.trim().parse().ok()?;
    let last = last.trim();
    let last: Ipv4Addr = match last.parse::<u8>() {
        Ok(end) => {
            let [a, b, c, _] = first.octets();
            [a, b, c, end].into()
        }
        Err(_) => last.parse().ok()?,
    };
    (first <= last && u32::from(last) - u32::from(first) < 65_536).then_some((first, last))
}

pub fn size((first, last): (Ipv4Addr, Ipv4Addr)) -> usize {
    (u32::from(last) - u32::from(first)) as usize + 1
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const MAC: Mac = Mac([0x02, 0, 0, 0, 0, 7]);

    /// The answer of a made-up server.
    pub fn answer(question: &[u8], server: [u8; 4], address: [u8; 4], gateway: [u8; 4]) -> Vec<u8> {
        let mut out = question[..OPTIONS].to_vec();
        out[0] = 2;
        out[16..20].copy_from_slice(&address);
        out.extend([53, 1, 2, 0, 54, 4]);
        out.extend(server);
        out.extend([51, 4, 0, 0, 0x1C, 0x20, 3, 4]);
        out.extend(gateway);
        out.extend([6, 8]);
        out.extend(gateway);
        out.extend([9, 9, 9, 9, 255]);
        out
    }

    #[test]
    fn a_question_and_its_answer() {
        let question = discover(0x1234_5678, MAC);
        assert_eq!(question.len(), 300);
        // Only a DISCOVER: the option 53 has the value 1.
        assert_eq!(question[OPTIONS..OPTIONS + 3], [53, 1, 1]);
        let reply = answer(&question, [192, 168, 1, 88], [192, 168, 0, 103], [192, 168, 0, 1]);
        let from = Ipv4Addr::new(10, 0, 0, 1);
        let got = offer(&reply, 0x1234_5678, MAC, from).unwrap();
        assert_eq!(got.server, Ipv4Addr::new(192, 168, 1, 88));
        assert_eq!(got.address, Ipv4Addr::new(192, 168, 0, 103));
        assert_eq!(got.gateway, Some([192, 168, 0, 1].into()));
        assert_eq!(got.dns, [Ipv4Addr::new(192, 168, 0, 1), Ipv4Addr::new(9, 9, 9, 9)]);
        assert_eq!(got.lease, Some(7200));
        assert_eq!(offer(&reply, 1, MAC, from), None);
        assert_eq!(offer(&reply, 0x1234_5678, Mac([2, 0, 0, 0, 0, 8]), from), None);
        assert_eq!(offer(&question, 0x1234_5678, MAC, from), None);
    }

    #[test]
    fn damaged_answers_do_no_harm() {
        let question = discover(7, MAC);
        let good = answer(&question, [10, 0, 0, 1], [10, 0, 0, 9], [10, 0, 0, 1]);
        for len in 0..good.len() {
            let _ = offer(&good[..len], 7, MAC, [10, 0, 0, 1].into());
        }
        for at in OPTIONS..good.len() {
            for value in [0, 1, 3, 200, 255] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = offer(&bad, 7, MAC, [10, 0, 0, 1].into());
            }
        }
        // An ACK or NAK is no offer.
        let mut ack = good;
        ack[OPTIONS + 2] = 5;
        assert_eq!(offer(&ack, 7, MAC, [10, 0, 0, 1].into()), None);
    }

    #[test]
    fn who_belongs_here() {
        let one = |server: u8, gateway: u8| Offer {
            server: [10, 0, 0, server].into(),
            address: [10, 0, 0, 50].into(),
            gateway: Some([10, 0, 0, gateway].into()),
            dns: vec![],
            lease: None,
        };
        let gateway = Some([10, 0, 0, 1].into());
        use Stand::{Right, Stranger};
        assert_eq!(judge(&[one(1, 1), one(88, 99)], gateway, &[]), [Right, Stranger]);
        let allowed = [[10, 0, 0, 88].into()];
        assert_eq!(judge(&[one(1, 1), one(88, 99)], gateway, &allowed), [Right, Right]);
        // A server of its own that leads to the gateway.
        assert_eq!(judge(&[one(5, 1)], gateway, &[]), [Right]);
        assert_eq!(judge(&[one(5, 9)], gateway, &[]), [Stranger]);
        assert_eq!(judge(&[one(5, 1), one(6, 1)], gateway, &[]), [Stranger, Stranger]);
        assert_eq!(judge(&[one(5, 9)], None, &[]), [Right]);
    }

    #[test]
    fn ranges_as_people_write_them() {
        let whole = ([192, 168, 1, 100].into(), [192, 168, 1, 140].into());
        for text in [
            "192.168.1.100-192.168.1.140",
            "192.168.1.100 – 140",
            "192.168.1.100 đến 192.168.1.140",
        ] {
            assert_eq!(range(text), Some(whole), "{text}");
        }
        assert_eq!(size(whole), 41);
        for text in ["", "192.168.1.0/24", "192.168.1.9-192.168.1.2", "a-b", "10.0.0.1-11.0.0.1"] {
            assert_eq!(range(text), None, "{text}");
        }
    }
}
