//! Questions to everybody in the subnet: SSDP, which finds UPnP devices, and WS-Discovery, which
//! finds cameras, printers and Windows computers.

use super::web::{follow, header, tag, Page};
use super::{Clue, Field, Heard};
use std::net::Ipv4Addr;

pub const SSDP: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 1900);
pub const WSD: (Ipv4Addr, u16) = (Ipv4Addr::new(239, 255, 255, 250), 3702);

/// Asks every UPnP device for its description. Answers are spread over up to two seconds.
pub fn ssdp_query() -> Vec<u8> {
    b"M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\n\
      ST: upnp:rootdevice\r\n\r\n"
        .to_vec()
}

/// Where the description is. A device may only name itself.
pub fn ssdp_answer(from: Ipv4Addr, data: &[u8]) -> Option<Heard> {
    let text = String::from_utf8_lossy(data);
    if !text.starts_with("HTTP/1.") {
        return None;
    }
    let base = Page { secure: false, port: 80, path: "/".into() };
    let location = header(&text, "Location").filter(|l| l.contains("://"))?;
    let page = follow(from, &base, location).filter(|page| !page.secure)?;
    Some(Heard::Upnp { port: page.port, path: page.path })
}

/// Asks for devices of one type, or of every type. `id` must be different every time.
pub fn wsd_query(id: u128, cameras_only: bool) -> Vec<u8> {
    let hex = format!("{id:032x}");
    let id = format!(
        "{}-{}-4{}-a{}-{}",
        &hex[..8], &hex[8..12], &hex[13..16], &hex[17..20], &hex[20..]
    );
    let types = match cameras_only {
        true => {
            "<d:Types xmlns:dn=\"http://www.onvif.org/ver10/network/wsdl\">\
             dn:NetworkVideoTransmitter</d:Types>"
        }
        false => "",
    };
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\" \
         xmlns:a=\"http://schemas.xmlsoap.org/ws/2004/08/addressing\" \
         xmlns:d=\"http://schemas.xmlsoap.org/ws/2005/04/discovery\"><s:Header>\
         <a:Action>http://schemas.xmlsoap.org/ws/2005/04/discovery/Probe</a:Action>\
         <a:MessageID>urn:uuid:{id}</a:MessageID>\
         <a:To>urn:schemas-xmlsoap-org:ws:2005:04:discovery</a:To></s:Header>\
         <s:Body><d:Probe>{types}</d:Probe></s:Body></s:Envelope>"
    )
    .into_bytes()
}

fn unquote(text: &str) -> String {
    let mut out = vec![];
    let mut bytes = text.as_bytes().iter();
    while let Some(b) = bytes.next() {
        let ahead = bytes.as_slice();
        let hex = ahead.get(..2).and_then(|h| std::str::from_utf8(h).ok());
        match hex.and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(code) if *b == b'%' => {
                out.push(code);
                bytes.nth(1);
            }
            _ => out.push(*b),
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn wsd_answer(data: &[u8]) -> Vec<Heard> {
    let xml = String::from_utf8_lossy(data);
    if !xml.contains("ProbeMatches") {
        return vec![];
    }
    let mut out = vec![];
    out.extend(tag(&xml, "Types").and_then(|types| Clue::new(Field::WsdType, &types)));
    for scope in tag(&xml, "Scopes").unwrap_or_default().split_whitespace() {
        let fields = [("/name/", Field::OnvifName), ("/hardware/", Field::OnvifHardware)];
        for (part, field) in fields {
            if let Some((start, value)) = scope.split_once(part) {
                if start.starts_with("onvif://") {
                    out.extend(Clue::new(field, &unquote(value)));
                }
            }
        }
    }
    out.into_iter().map(Heard::Clue).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const IP: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 5);

    #[test]
    fn a_description_must_be_on_the_device_that_answers() {
        let answer = |location: &str| {
            let head = "HTTP/1.1 200 OK\r\nST: upnp:rootdevice";
            let text = format!("{head}\r\nLOCATION: {location}\r\n\r\n");
            ssdp_answer(IP, text.as_bytes())
        };
        let path = "/rootDesc.xml".to_string();
        let page = Heard::Upnp { port: 5000, path };
        assert_eq!(answer("http://10.0.0.5:5000/rootDesc.xml"), Some(page));
        let printer = "http://10.0.0.5:9100/a";
        for other in ["http://10.0.0.6/a", printer, "https://10.0.0.5/a", "/a", ""] {
            assert_eq!(answer(other), None, "{other}");
        }
        assert_eq!(ssdp_answer(IP, b"NOTIFY * HTTP/1.1\r\nLocation: http://10.0.0.5/a"), None);
        assert_eq!(ssdp_answer(IP, &[0xFF; 40]), None);
    }

    #[test]
    fn a_camera_tells_its_name_and_hardware() {
        let xml = "<SOAP-ENV:Envelope><SOAP-ENV:Body><wsdd:ProbeMatches><wsdd:ProbeMatch>\
            <wsdd:Types>dn:NetworkVideoTransmitter tds:Device</wsdd:Types>\
            <wsdd:Scopes>onvif://www.onvif.org/type/video_encoder \
            onvif://www.onvif.org/name/HIKVISION%20DS-2CD2143G2-I\n\
            onvif://www.onvif.org/hardware/DS-2CD2143G2-I http://x/name/no</wsdd:Scopes>\
            <wsdd:XAddrs>http://10.0.0.5/onvif/device_service</wsdd:XAddrs>\
            </wsdd:ProbeMatch></wsdd:ProbeMatches></SOAP-ENV:Body></SOAP-ENV:Envelope>";
        let clue = |field, text: &str| Heard::Clue(Clue { field, text: text.into() });
        assert_eq!(
            wsd_answer(xml.as_bytes()),
            [
                clue(Field::WsdType, "dn:NetworkVideoTransmitter tds:Device"),
                clue(Field::OnvifName, "HIKVISION DS-2CD2143G2-I"),
                clue(Field::OnvifHardware, "DS-2CD2143G2-I"),
            ]
        );
        assert!(wsd_answer(&wsd_query(1, true)).is_empty(), "a question is not an answer");
        assert_eq!(unquote("50%%2541%zz%"), "50%%41%zz%");
    }

    #[test]
    fn the_question_has_a_valid_id() {
        let text = String::from_utf8(wsd_query(u128::MAX, false)).unwrap();
        assert!(text.contains("urn:uuid:ffffffff-ffff-4fff-afff-ffffffffffff<"));
        assert!(!text.contains("Types"));
    }
}
