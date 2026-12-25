//! Web pages and UPnP descriptions. Sends nothing itself: the caller brings `get`.

use super::{is_silent, Clue, Field, WEB_PORTS};
use std::net::Ipv4Addr;

/// The most that is read of one page.
pub const MAX_BODY: usize = 64 * 1024;
const MAX_STEPS: usize = 4;

/// A page on the device that is asked. There is no way to name another host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub secure: bool,
    pub port: u16,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Reply {
    pub status: u16,
    /// Lines of `Name: value`.
    pub headers: String,
    pub body: Vec<u8>,
}

impl Reply {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        header(&self.headers, name)
    }
}

pub(crate) fn header<'a>(lines: &'a str, name: &str) -> Option<&'a str> {
    lines.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim().eq_ignore_ascii_case(name).then(|| value.trim())
    })
}

/// Reads an address that a device gave. Nothing when it leads to another host or to a port that
/// must not get data.
pub fn follow(ip: Ipv4Addr, from: &Page, target: &str) -> Option<Page> {
    let target = target.trim();
    let target = target.split('#').next().unwrap_or_default();
    if target.is_empty() || target.len() > 1024 || !target.chars().all(|c| c.is_ascii_graphic()) {
        return None;
    }
    let lower = target.to_ascii_lowercase();
    let full = if lower.starts_with("http://") {
        Some((false, &target[7..]))
    } else if lower.starts_with("https://") {
        Some((true, &target[8..]))
    } else {
        target.strip_prefix("//").map(|rest| (from.secure, rest))
    };
    let page = match full {
        Some((secure, rest)) => {
            let at = rest.find(['/', '?']).unwrap_or(rest.len());
            let (host, path) = rest.split_at(at);
            let (name, port) = match host.split_once(':') {
                Some((name, port)) => (name, port.parse().ok()?),
                None => (host, if secure { 443 } else { 80 }),
            };
            if name.parse() != Ok(ip) {
                return None;
            }
            let slash = if path.starts_with('/') { "" } else { "/" };
            Page { secure, port, path: format!("{slash}{path}") }
        }
        None if target.starts_with('/') => Page { path: target.into(), ..from.clone() },
        // Another scheme, such as "javascript:".
        None if target.split('/').next().is_some_and(|first| first.contains(':')) => return None,
        None => {
            let path = from.path.split('?').next().unwrap_or("/");
            let folder = &path[..path.rfind('/').map_or(0, |i| i + 1)];
            Page { path: format!("{folder}{target}"), ..from.clone() }
        }
    };
    (!is_silent(page.port) && page.port != 0).then_some(page)
}

pub(crate) fn decode(body: &[u8]) -> String {
    match std::str::from_utf8(body) {
        Ok(text) => text.to_string(),
        // The end may be cut in the middle of a letter.
        Err(e) if e.valid_up_to() + 4 > body.len() => String::from_utf8_lossy(body).into_owned(),
        Err(_) => body.iter().map(|b| char::from(*b)).collect(),
    }
}

/// Replaces `&amp;` and its relatives. A fixed space becomes a wide gap.
pub(super) fn unescape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        rest = &rest[at..];
        let end = rest.char_indices().take(10).find(|(_, c)| *c == ';').map(|(i, _)| i);
        let known = end.and_then(|end| {
            let text = match &rest[1..end] {
                "amp" => "&".to_string(),
                "lt" => "<".into(),
                "gt" => ">".into(),
                "quot" => "\"".into(),
                "apos" => "'".into(),
                "nbsp" => "  ".into(),
                code => {
                    let code = code.strip_prefix('#')?;
                    let number = match code.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => code.parse().ok()?,
                    };
                    char::from_u32(number)?.to_string()
                }
            };
            Some((text, end + 1))
        });
        let (text, used) = known.unwrap_or(("&".into(), 1));
        out.push_str(&text);
        rest = &rest[used..];
    }
    out + rest
}

/// Line breaks and tabs become one space.
fn one_line(text: &str) -> String {
    text.split(['\r', '\n', '\t']).map(str::trim).filter(|t| !t.is_empty()).collect::<Vec<_>>()
        .join(" ")
}

fn find(html: &str, lower: &str, start: &str, end: &str) -> Option<String> {
    let from = lower.find(start)?;
    let from = from + lower[from..].find('>')? + 1;
    let to = from + lower[from..].find(end)?;
    Some(one_line(&unescape(&html[from..to])))
}

/// The text between the quotation marks after `key`.
fn quoted<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let rest = text[text.find(key)? + key.len()..].trim_start();
    let mark = rest.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    rest[1..].split(mark).next()
}

/// The page to which `<meta http-equiv="refresh">` leads.
fn refresh<'a>(html: &'a str, lower: &str) -> Option<&'a str> {
    let at = lower.find("http-equiv=\"refresh\"").or(lower.find("http-equiv=refresh"))?;
    let from = lower[..at].rfind('<')?;
    let to = at + lower[at..].find('>')?;
    let url = from + lower[from..to].find("url=")? + 4;
    html[url..to].trim_start_matches(['"', '\'', ' ']).split(['"', '\'', ' ']).next()
}

/// The page to which a script leads.
fn script_goto<'a>(html: &'a str, lower: &str) -> Option<&'a str> {
    ["location.href", "location.replace(", "location"].iter().find_map(|key| {
        let at = lower.find(key)? + key.len();
        let rest = html[at..].trim_start().trim_start_matches('=').trim_start();
        quoted(rest, "").filter(|target| target.starts_with('/'))
    })
}

fn realm(value: &str) -> Option<&str> {
    let at = value.to_ascii_lowercase().find("realm=")?;
    quoted(&value[at..], &value[at..at + 6])
}

/// Reads the first page at `port` and follows it to where the device leads.
pub fn ask(ip: Ipv4Addr, port: u16, get: impl Fn(&Page) -> Option<Reply>) -> Vec<Clue> {
    let secure = WEB_PORTS.iter().any(|(p, secure)| *p == port && *secure);
    ask_page(ip, Page { secure, port, path: "/".into() }, get)
}

/// The same from any page.
pub fn ask_page(
    ip: Ipv4Addr,
    mut page: Page,
    get: impl Fn(&Page) -> Option<Reply>,
) -> Vec<Clue> {
    let mut seen = vec![];
    let mut out = vec![];
    while seen.len() < MAX_STEPS && !seen.contains(&page) && !is_silent(page.port) {
        let Some(reply) = get(&page) else { break };
        seen.push(page.clone());
        let mut add = |field, text: Option<&str>| {
            out.extend(text.and_then(|t| Clue::new(field, t)).filter(|c| !out.contains(c)));
        };
        add(Field::WebServer, reply.header("Server"));
        add(Field::WebRealm, reply.header("WWW-Authenticate").and_then(realm));
        let html = decode(&reply.body);
        // Only ASCII letters change, so positions stay the same.
        let lower = html.to_ascii_lowercase();
        let mut next = None;
        if (300..400).contains(&reply.status) {
            next = reply.header("Location");
        } else if (200..300).contains(&reply.status) {
            let title = find(&html, &lower, "<title", "</title");
            add(Field::WebTitle, title.as_deref());
            next = refresh(&html, &lower);
            add(Field::WebGoto, script_goto(&html, &lower));
        }
        let Some(target) = next.and_then(|target| follow(ip, &page, target)) else { break };
        add(Field::WebGoto, Some(&target.path));
        page = target;
    }
    out
}

/// The text of the first `<name>`, with or without a namespace.
pub(super) fn tag(xml: &str, name: &str) -> Option<String> {
    let mut rest = xml;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        let end = rest.find('>')?;
        let head = rest[..end].split_whitespace().next().unwrap_or_default();
        if head.rsplit(':').next() == Some(name) && !rest[..end].ends_with('/') {
            let body = &rest[end + 1..];
            return Some(one_line(&unescape(&body[..body.find('<')?])));
        }
    }
    None
}

/// Clues in a UPnP description. Only the device itself counts, not the parts inside it.
pub fn description(body: &[u8]) -> Vec<Clue> {
    let xml = decode(body);
    let own = &xml[..xml.find("<deviceList").unwrap_or(xml.len())];
    let fields = [
        ("deviceType", Field::UpnpType),
        ("manufacturer", Field::UpnpMaker),
        ("modelName", Field::UpnpModel),
        ("friendlyName", Field::UpnpName),
        ("serialNumber", Field::UpnpSerial),
    ];
    let clue = |(name, field)| Clue::new(field, &tag(own, name)?);
    fields.into_iter().filter_map(clue).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const IP: Ipv4Addr = Ipv4Addr::new(10, 0, 0, 5);

    fn page(port: u16, path: &str) -> Page {
        Page { secure: false, port, path: path.into() }
    }

    #[test]
    fn it_only_follows_the_same_device() {
        let from = page(8080, "/a/b.html?x=1");
        for (target, expected) in [
            ("/login", Some(page(8080, "/login"))),
            ("c.html", Some(page(8080, "/a/c.html"))),
            ("http://10.0.0.5", Some(page(80, "/"))),
            ("http://10.0.0.5:81?q", Some(page(81, "/?q"))),
            ("HTTPS://10.0.0.5/x#y", Some(Page { secure: true, port: 443, path: "/x".into() })),
            ("//10.0.0.5/z", Some(page(80, "/z"))),
            ("http://10.0.0.6/", None),
            ("http://10.0.0.5.evil.example/", None),
            ("http://10.0.0.5@evil.example/", None),
            ("http://router.local/", None),
            ("http://10.0.0.5:9100/", None),
            ("http://10.0.0.5:515/", None),
            ("javascript:alert(1)", None),
            ("/a\r\nX: y", None),
            ("", None),
        ] {
            assert_eq!(follow(IP, &from, target), expected, "{target}");
        }
    }

    fn reply(status: u16, headers: &str, body: &str) -> Option<Reply> {
        Some(Reply { status, headers: headers.into(), body: body.into() })
    }

    fn texts(clues: Vec<Clue>) -> Vec<(Field, String)> {
        clues.into_iter().map(|c| (c.field, c.text)).collect()
    }

    #[test]
    fn it_reads_what_a_page_says() {
        let asked = RefCell::new(vec![]);
        let clues = ask(IP, 80, |p| {
            asked.borrow_mut().push(p.path.clone());
            match p.path.as_str() {
                "/" => reply(302, "HTTP/1.1 302\r\nserver: nginx\r\nLocation: /start\r\n", ""),
                "/start" => reply(200, "Server: nginx",
                    "<META HTTP-EQUIV=\"Refresh\" CONTENT=\"0; URL=web/in.htm\">"),
                _ => reply(200, "", "<html><TITLE lang=vi>\r\n HP&nbsp;Jet &#38; Mực\n</TITLE>"),
            }
        });
        assert_eq!(*asked.borrow(), ["/", "/start", "/web/in.htm"]);
        let expected = [
            (Field::WebServer, "nginx"),
            (Field::WebGoto, "/start"),
            (Field::WebGoto, "/web/in.htm"),
            (Field::WebTitle, "HP  Jet & Mực"),
        ];
        assert_eq!(texts(clues), expected.map(|(f, t)| (f, t.to_string())));
    }

    #[test]
    fn it_reads_the_name_in_a_password_question_and_answers_nothing() {
        let clues = ask(IP, 80, |_| {
            reply(401, "WWW-Authenticate: Basic Realm=\"TL-WR841N\"", "<title>401</title>")
        });
        assert_eq!(texts(clues), [(Field::WebRealm, "TL-WR841N".to_string())]);
    }

    #[test]
    fn scripts_are_read_but_not_followed() {
        let count = RefCell::new(0);
        let clues = ask(IP, 80, |_| {
            *count.borrow_mut() += 1;
            reply(200, "", "<script>window.location.href = \"/doc/page/login.asp?_1\";</script>")
        });
        assert_eq!(texts(clues), [(Field::WebGoto, "/doc/page/login.asp?_1".to_string())]);
        assert_eq!(*count.borrow(), 1);
    }

    #[test]
    fn circles_and_silent_ports_end() {
        let count = RefCell::new(0);
        ask(IP, 80, |_| {
            *count.borrow_mut() += 1;
            reply(302, "Location: /", "")
        });
        assert_eq!(*count.borrow(), 1);
        let clues = ask(IP, 9100, |_| panic!("printers print what they receive"));
        assert!(clues.is_empty());
    }

    #[test]
    fn a_description_tells_about_the_device_itself() {
        let xml = "<?xml version=\"1.0\"?><root xmlns=\"urn:schemas-upnp-org:device-1-0\"><device>
            <deviceType>urn:schemas-upnp-org:device:InternetGatewayDevice:1</deviceType>
            <friendlyName>Nh&#224; &amp; v&#432;&#7901;n</friendlyName>
            <manufacturer>TP-Link</manufacturer><modelName>Archer AX55</modelName>
            <serialNumber/><deviceList><device><modelName>WANDevice</modelName>
            <serialNumber>5</serialNumber></device></deviceList></device></root>";
        let expected = [
            (Field::UpnpType, "urn:schemas-upnp-org:device:InternetGatewayDevice:1"),
            (Field::UpnpMaker, "TP-Link"),
            (Field::UpnpModel, "Archer AX55"),
            (Field::UpnpName, "Nhà & vườn"),
        ];
        assert_eq!(texts(description(xml.as_bytes())), expected.map(|(f, t)| (f, t.to_string())));
    }

    #[test]
    fn damaged_pages_do_no_harm() {
        for text in ["<title", "<title>", "<a", "&", "&#xFFFFFFFF;", "<meta http-equiv=refresh>",
            "<modelName>x", "location=\"", "<meta http-equiv=\"refresh\" content=\"0;url=\">", "é<"]
        {
            ask(IP, 80, |_| reply(200, "WWW-Authenticate: realm=", text));
            description(text.as_bytes());
        }
        assert_eq!(decode(&[b'a', 0xE9, b'b', b'c', b'd', b'e']), "aébcde");
    }
}
