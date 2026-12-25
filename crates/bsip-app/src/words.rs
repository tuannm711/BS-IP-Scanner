//! What outages and notices are called, for the screens, for Windows and for Telegram.

use crate::i18n::{clock, from_to, how_long, moment, tr};
use crate::{issues, news, trf};
use bsip_core::findings::Kind as Found;
use bsip_core::monitor::incident::{Incident, Others, What};
use bsip_core::monitor::notice::Kind;
use bsip_core::monitor::Goal;

/// So many names are said; the others are counted.
const NAMES: usize = 4;

fn devices(n: usize) -> String {
    if n == 1 {
        tr("một thiết bị khác", "one other device").into()
    } else {
        trf!("{} thiết bị khác", "{} other devices", n)
    }
}

/// `A`, `A và B`, `A, B, C và 5 thiết bị khác`.
pub fn list(names: &[String]) -> String {
    let and = tr(" và ", " and ");
    match names {
        [] => String::new(),
        [one] => one.clone(),
        _ if names.len() > NAMES => {
            let (first, rest) = names.split_at(NAMES - 1);
            format!("{}{and}{}", first.join(", "), devices(rest.len()))
        }
        [first @ .., last] => format!("{}{and}{last}", first.join(", ")),
    }
}

/// An incident as the lists show it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    /// `NAS-BACKUP mất kết nối`
    pub title: String,
    /// `02:10 đến 02:14, 4 phút`
    pub when: String,
    /// What else is known about it. May be empty.
    pub about: String,
}

/// `Từ 15:48, đã 12 phút` or `02:10 đến 02:14, 4 phút`.
fn when(start: i64, end: Option<i64>, now: i64) -> String {
    match end {
        None => {
            let long = how_long(now - start);
            trf!("Từ {}, đã {}", "Since {}, for {}", moment(start, now), long)
        }
        Some(end) => format!("{}, {}", from_to(start, end, now), how_long(end - start)),
    }
}

/// The names of goals, `Internet` and `Gateway` included.
pub fn names(goals: &[Goal], name: &dyn Fn(Goal) -> String) -> Vec<String> {
    goals.iter().map(|g| name(*g)).collect()
}

/// What else was gone at that time, as one sentence.
pub fn others(others: &Others, name: &dyn Fn(Goal) -> String) -> String {
    match others {
        Others::None => tr("Các thiết bị khác vẫn trả lời.", "Everything else answered.").into(),
        Others::Together(goals) => {
            let list = list(&names(goals, name));
            trf!("Mất cùng {}.", "Lost together with {}.", list)
        }
        Others::Meanwhile(goals) => {
            let list = list(&names(goals, name));
            trf!("Lúc đó {} cũng đang mất.", "Also gone at that time: {}.", list)
        }
    }
}

/// `usual` is for slow answers: the average during the incident and on normal days.
pub fn incident(
    i: &Incident,
    name: &dyn Fn(Goal) -> String,
    usual: Option<(u32, Option<u32>)>,
    now: i64,
) -> Told {
    let first = i.outages[0].goal;
    let rest: Vec<Goal> = i.outages[1..].iter().map(|o| o.goal).collect();
    let (title, about) = match i.what {
        What::Device => {
            let title = trf!("{} mất kết nối", "{} is not answering", name(first));
            let past = trf!("{} đã mất kết nối", "{} did not answer", name(first));
            // English needs the past; Vietnamese says it with the time.
            let over = i.end.is_some() && crate::i18n::is_english();
            (if over { past } else { title }, others(&i.others, name))
        }
        What::Many => {
            let all: Vec<Goal> = i.outages.iter().map(|o| o.goal).collect();
            let list = list(&names(&all, name));
            let title = trf!("{} thiết bị mất cùng lúc", "{} devices lost at once", all.len());
            let about = trf!(
                "{}. Có thể chung một switch hoặc nguồn điện.",
                "{}. They may share a switch or a power supply.",
                list
            );
            (title, about)
        }
        What::Gateway => {
            let title = tr("Gateway không trả lời", "The gateway did not answer").to_string();
            let count = rest.iter().filter(|g| matches!(g, Goal::Device(_))).count();
            let internet = rest.contains(&Goal::Internet);
            let about = match (internet, count) {
                (false, 0) => others(&i.others, name),
                (true, 0) => tr("Internet mất cùng lúc.", "The internet was lost with it.").into(),
                (false, n) => {
                    trf!("{} thiết bị mất cùng lúc.", "{} devices were lost with it.", n)
                }
                (true, n) => trf!(
                    "Internet và {} thiết bị mất cùng lúc.",
                    "The internet and {} devices were lost with it.",
                    n
                ),
            };
            (title, about)
        }
        What::Internet => {
            let gone = match &i.others {
                Others::Together(g) | Others::Meanwhile(g) => g.contains(&Goal::Gateway),
                Others::None => false,
            };
            let about = if gone {
                tr("Gateway cũng không trả lời.", "The gateway did not answer either.")
            } else {
                tr(
                    "Gateway vẫn trả lời, nên lỗi nhiều khả năng ở modem hoặc nhà mạng.",
                    "The gateway answered, so the modem or the provider is the likely reason.",
                )
            };
            (tr("Mất internet", "No internet").into(), about.into())
        }
        What::Slow => {
            let title = trf!("{} phản hồi chậm", "{} answers slowly", name(first));
            let about = match usual {
                Some((ms, Some(usual))) => trf!(
                    "Trung bình {} ms, thường ngày {} ms.",
                    "{} ms on average, usually {} ms.",
                    ms,
                    usual
                ),
                Some((ms, None)) => trf!("Trung bình {} ms.", "{} ms on average.", ms),
                None => String::new(),
            };
            (title, about)
        }
    };
    Told { title, when: when(i.start, i.end, now), about }
}

/// The same in one sentence, for the summary after the quiet hours.
pub fn sentence(i: &Incident, name: &dyn Fn(Goal) -> String, now: i64) -> String {
    let title = match i.what {
        What::Many => {
            trf!("{} thiết bị mất kết nối", "{} devices were lost", i.outages.len())
        }
        _ => incident(i, name, None, now).title,
    };
    match i.end {
        None => trf!("{} từ {}, chưa có lại.", "{} since {}, not back yet.", title,
            clock(i.start)),
        Some(end) => {
            let long = how_long(end - i.start);
            let (from, to) = (clock(i.start), clock(end));
            trf!("{} {}, từ {} đến {}.", "{} for {}, from {} to {}.", title, long, from, to)
        }
    }
}

/// A device in a notice: its name, and what may be said about it outside this computer.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Who {
    pub near: Option<String>,
    pub far: Option<String>,
}

impl Who {
    fn is_empty(&self) -> bool {
        self.near.is_none() && self.far.is_none()
    }
}

/// A port in a notice about switches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Spot {
    /// The switch, or the device that is at another port now.
    pub who: Who,
    pub port: String,
    /// What the finding says; only numbers of it may leave this computer.
    pub detail: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fact {
    Lost { who: Vec<Who>, since: i64 },
    Back { who: Vec<Who>, since: i64, until: i64 },
    /// `others` devices were lost together with it.
    GatewayLost { since: i64, others: usize, internet: bool },
    GatewayBack { since: i64, until: i64 },
    InternetLost { since: i64 },
    InternetBack { since: i64, until: i64 },
    GatewayMac,
    New(Vec<Who>),
    NotAllowed(Vec<Who>),
    FixedIpTaken(Vec<Who>),
    WrongVlan(Vec<Who>),
    Slow { who: Vec<Who>, since: i64 },
    /// The switches told something new.
    Switches(Kind, Vec<Spot>),
    /// A check of the security found something new. The port of a spot is the place of the
    /// finding.
    Dangers(Kind, Vec<Spot>),
    /// Something about the whole site. The port of the spot is the place of the finding.
    Site(Kind, Spot),
    /// What was kept back in the quiet hours, one sentence each.
    Quiet { night: bool, near: Vec<String>, far: Vec<String> },
}

impl Fact {
    /// The name of its picture.
    pub fn look(&self) -> &'static str {
        match self {
            Fact::Lost { .. } | Fact::GatewayLost { .. } | Fact::NotAllowed(_) => "lost",
            Fact::GatewayMac | Fact::InternetLost { .. } => "lost",
            Fact::Back { .. } | Fact::GatewayBack { .. } | Fact::InternetBack { .. } => "back",
            Fact::New(_) | Fact::FixedIpTaken(_) | Fact::WrongVlan(_) => "new",
            Fact::Switches(Kind::LineDown | Kind::NewSwitch, _) => "lost",
            Fact::Dangers(Kind::Danger, _) | Fact::Site(Kind::DhcpServer, _) => "lost",
            Fact::Site(Kind::Score, s) if news::is_good(Found::Score, &s.detail) => "back",
            Fact::Switches(..) | Fact::Dangers(..) | Fact::Site(..) => "new",
            Fact::Slow { .. } => "slow",
            Fact::Quiet { .. } => "summary",
        }
    }

    /// The title, and the text below it without the name of the site. `far` leaves out what must
    /// not leave this computer.
    fn text(&self, far: bool, now: i64) -> (String, String) {
        let list = |who: &[Who]| who_list(who, far);
        let since = |time: i64| {
            trf!("Không trả lời từ {}.", "No answer since {}.", moment(time, now))
        };
        let gone = |from: i64, to: i64| {
            let long = how_long(to - from);
            trf!("Mất {}, từ {}.", "Gone for {}, from {}.", long, from_to(from, to, now))
        };
        // A name stays as it is written; only our own words get a capital letter.
        let capital = |text: String, who: &[Who]| {
            let named = who.iter().any(|w| if far { w.far.is_some() } else { w.near.is_some() });
            let mut letters = text.chars();
            match letters.next() {
                Some(c) if !named => c.to_uppercase().chain(letters).collect(),
                _ => text,
            }
        };
        match self {
            Fact::Lost { who, since: time } if who.len() >= 3 => (
                trf!("{} thiết bị mất kết nối cùng lúc", "{} devices lost at once", who.len()),
                format!("{}. {}", capital(list(who), who), since(*time)),
            ),
            Fact::Lost { who, since: time } => (
                capital(trf!("{} mất kết nối", "{} is not answering", list(who)), who),
                since(*time),
            ),
            Fact::Back { who, since, until } if who.len() >= 3 => (
                trf!("{} thiết bị đã có lại", "{} devices are back", who.len()),
                format!("{}. {}", capital(list(who), who), gone(*since, *until)),
            ),
            Fact::Back { who, since, until } => {
                let title = trf!("{} đã có lại", "{} is back", list(who));
                (capital(title, who), gone(*since, *until))
            }
            Fact::GatewayLost { since: time, others, internet } => {
                let mut text = since(*time);
                match (*others, internet) {
                    (0, false) => {}
                    (0, true) => text += tr(" Internet cũng mất.", " The internet is gone too."),
                    (n, _) => {
                        text += &trf!(" {} mất cùng lúc.", " Lost with it: {}.", devices(n));
                    }
                }
                (tr("Gateway không trả lời", "The gateway is not answering").into(), text)
            }
            Fact::GatewayBack { since, until } => {
                let title = tr("Gateway đã trả lời lại", "The gateway answers again");
                (title.into(), gone(*since, *until))
            }
            Fact::InternetLost { since: time } => {
                let title = tr("Mất internet", "No internet").to_string();
                let gateway = tr("Gateway vẫn trả lời.", "The gateway still answers.");
                (title, format!("{} {gateway}", since(*time)))
            }
            Fact::InternetBack { since, until } => {
                (tr("Internet đã có lại", "The internet is back").into(), gone(*since, *until))
            }
            Fact::GatewayMac => (
                tr("Gateway trả lời bằng MAC khác", "The gateway has another MAC address").into(),
                tr(
                    "Có thể là router mới hoặc thiết bị giả mạo. Giám sát đã tạm dừng.",
                    "It may be a new router or a fake one. Monitoring has paused.",
                )
                .into(),
            ),
            Fact::New(who) => match who.as_slice() {
                [_] => (
                    tr("Có thiết bị lạ", "An unknown device").into(),
                    format!("{}.", capital(list(who), who)),
                ),
                _ => (
                    trf!("{} thiết bị lạ", "{} unknown devices", who.len()),
                    format!("{}.", capital(list(who), who)),
                ),
            },
            Fact::NotAllowed(who) => (
                tr("Thiết bị không được phép đang bật", "A device that is not allowed is online")
                    .into(),
                format!("{}.", capital(list(who), who)),
            ),
            Fact::FixedIpTaken(who) => (
                tr("IP cố định bị thiết bị khác dùng", "Another device uses a fixed IP").into(),
                format!("{}.", capital(list(who), who)),
            ),
            Fact::WrongVlan(who) => (
                tr("Thiết bị ở sai VLAN", "A device is in the wrong VLAN").into(),
                format!("{}.", capital(list(who), who)),
            ),
            Fact::Slow { who, since } => (
                capital(trf!("{} phản hồi chậm", "{} answers slowly", list(who)), who),
                trf!("Từ {}.", "Since {}.", moment(*since, now)),
            ),
            Fact::Switches(kind, spots) => about_switches(*kind, spots, far),
            Fact::Dangers(kind, spots) => {
                let (title, text) = about_dangers(*kind, spots, far, now);
                (capital(title, &[]), text)
            }
            Fact::Site(kind, s) => {
                let found = match kind {
                    Kind::DhcpServer => Found::DhcpServer,
                    Kind::DhcpRoom => Found::DhcpRoom,
                    Kind::SlowInternet => Found::SlowInternet,
                    _ => Found::Score,
                };
                let name = if far { &s.who.far } else { &s.who.near };
                let name = name.as_deref().unwrap_or_default();
                let (title, text) = news::texts(found, name, &s.port, &s.detail, far);
                let dot = if text.ends_with('.') { "" } else { "." };
                (title, format!("{text}{dot}"))
            }
            Fact::Quiet { night, near, far: other } => {
                let lines = if far { other } else { near };
                let title = match (night, lines.len()) {
                    (true, n) => trf!("Đêm qua có {} việc", "Last night: {}", n),
                    (false, n) => trf!("Giờ yên lặng có {} việc", "In the quiet hours: {}", n),
                };
                (title, lines.join(" "))
            }
        }
    }

    /// Title and text for Windows.
    pub fn near(&self, site: &str, now: i64) -> (String, String) {
        let (title, text) = self.text(false, now);
        (title, format!("{site}. {text}"))
    }

    /// The message for Telegram.
    pub fn far(&self, site: &str, now: i64) -> String {
        let (title, text) = self.text(true, now);
        let site = if tells_address(site) { tr("Địa điểm", "A site") } else { site };
        format!("{title}\n{site}. {text}")
    }

    /// One sentence for the summary, near and far.
    pub fn line(&self, far: bool, now: i64) -> String {
        let (title, text) = self.text(far, now);
        format!("{title}: {text}")
    }
}

/// Title and text of what the switches told.
fn about_switches(kind: Kind, spots: &[Spot], far: bool) -> (String, String) {
    let place = |s: &Spot| {
        let gear = who_list(std::slice::from_ref(&s.who), far);
        trf!("cổng {} của {}", "port {} of {}", s.port, gear)
    };
    let places = || {
        let mut names: Vec<String> = spots.iter().take(NAMES).map(place).collect();
        if spots.len() > NAMES {
            names.push(trf!("{} chỗ khác", "{} other places", spots.len() - NAMES));
        }
        let text = names.join(", ");
        // The sentence begins with our own word.
        let mut letters = text.chars();
        let first = letters.next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
        format!("{first}{}.", letters.as_str())
    };
    let count = spots.len();
    if let [s] = spots {
        let number = || crate::i18n::grouped(s.detail.parse().unwrap_or(0));
        return match kind {
            Kind::LineDown => (
                trf!("Đứt đường nối ở {}", "A line is down at {}", place(s)),
                tr("Cổng này không còn tín hiệu.", "This port has no signal any more.").into(),
            ),
            Kind::NewSwitch => (
                trf!("Có switch lạ sau {}", "An unknown switch behind {}", place(s)),
                trf!(
                    "{} thiết bị cùng ở sau cổng này.",
                    "{} devices are behind this port.",
                    number()
                ),
            ),
            Kind::VlanChanged => {
                let (removed, added) = s.detail.split_once('\t').unwrap_or((&s.detail, ""));
                let text = match (removed, added) {
                    (gone, "") => trf!("Bỏ VLAN {}.", "Taken away: VLAN {}.", gone),
                    ("", new) => trf!("Thêm VLAN {}.", "Added: VLAN {}.", new),
                    (gone, new) => trf!(
                        "Bỏ VLAN {}, thêm VLAN {}.",
                        "Taken away: VLAN {}. Added: VLAN {}.",
                        gone,
                        new
                    ),
                };
                (trf!("VLAN thay đổi ở {}", "Other VLANs at {}", place(s)), text)
            }
            Kind::PortErrors => (
                trf!("Nhiều gói hỏng ở {}", "Damaged packets at {}", place(s)),
                trf!(
                    "{} gói trong 24 giờ. Thường do dây hoặc đầu bấm.",
                    "{} packets in 24 hours. Usually the cable or its plug.",
                    number()
                ),
            ),
            _ => {
                let name = who_list(std::slice::from_ref(&s.who), far);
                let title = trf!("{} đổi chỗ cắm", "{} is at another port", name);
                let gear = s.detail.rsplit('\t').next().filter(|g| !far && !g.is_empty());
                let text = match gear {
                    Some(gear) => {
                        trf!("Giờ ở cổng {} của {}.", "Now at port {} of {}.", s.port, gear)
                    }
                    None => trf!("Giờ ở cổng {}.", "Now at port {}.", s.port),
                };
                (title, text)
            }
        };
    }
    match kind {
        Kind::LineDown => (trf!("{} đường nối bị đứt", "{} lines are down", count), places()),
        Kind::NewSwitch => (trf!("Có {} switch lạ", "{} unknown switches", count), places()),
        Kind::VlanChanged => (trf!("{} cổng đổi VLAN", "{} ports: other VLANs", count), places()),
        Kind::PortErrors => {
            (trf!("{} cổng có nhiều gói hỏng", "{} ports: damaged packets", count), places())
        }
        _ => {
            let who: Vec<Who> = spots.iter().map(|s| s.who.clone()).collect();
            let title = trf!("{} thiết bị đổi chỗ cắm", "{} devices at other ports", count);
            (title, format!("{}.", who_list(&who, far)))
        }
    }
}

/// Title and text of what a check of the security found.
fn about_dangers(kind: Kind, spots: &[Spot], far: bool, now: i64) -> (String, String) {
    let count = spots.len();
    if let [s] = spots {
        let name = who_list(std::slice::from_ref(&s.who), far);
        let found = match kind {
            Kind::Danger => Found::Danger,
            Kind::Certificate => Found::Certificate,
            Kind::RiskyPort => Found::RiskyPort,
            _ => Found::AcceptedDue,
        };
        return issues::finding_texts(found, (&name, &s.port, &s.detail), now);
    }
    let title = match kind {
        Kind::Danger => {
            trf!("Có {} vấn đề nghiêm trọng mới", "{} new critical problems", count)
        }
        Kind::Certificate => trf!("{} chứng chỉ sắp hết hạn", "{} certificates end soon", count),
        Kind::RiskyPort => trf!("{} cổng rủi ro mới mở", "{} new risky ports", count),
        _ => trf!("{} rủi ro đến hẹn xem lại", "{} accepted risks to look at again", count),
    };
    let mut who: Vec<Who> = vec![];
    for s in spots.iter().filter(|s| !s.who.is_empty()) {
        if !who.contains(&s.who) {
            who.push(s.who.clone());
        }
    }
    let nameless = spots.iter().filter(|s| s.who.is_empty()).map(|s| s.who.clone());
    who.extend(nameless);
    (title, format!("{}.", who_list(&who, far)))
}

fn who_list(who: &[Who], far: bool) -> String {
    let pick = |w: &Who| if far { w.far.clone() } else { w.near.clone() };
    let mut names: Vec<String> = who.iter().filter_map(pick).collect();
    let unknown = who.len() - names.len();
    if unknown == 1 {
        names.push(tr("một thiết bị chưa rõ tên", "a device without a name").into());
    } else if unknown > 1 {
        names.push(trf!("{} thiết bị chưa rõ tên", "{} devices without a name", unknown));
    }
    list(&names)
}

/// Does a name give away an IP or MAC address? Some devices are called after theirs.
pub fn tells_address(name: &str) -> bool {
    // Four numbers with one sign between them: 192.168.1.15, ip-10-0-0-9.
    let is_ip = |word: &str| {
        let parts: Vec<&str> = word.split(['.', '-', '_']).collect();
        let small = |n: &&str| n.len() <= 3 && n.parse::<u16>().is_ok_and(|n| n < 256);
        parts.windows(4).any(|w| w.iter().all(small))
    };
    let hex = |c: char| c.is_ascii_hexdigit();
    let pairs = name.split(|c: char| !hex(c)).collect::<Vec<_>>();
    name.split(|c: char| !c.is_ascii_digit() && !".-_".contains(c)).any(is_ip)
        || pairs.iter().any(|p| p.len() >= 12)
        || pairs.windows(6).any(|w| w.iter().all(|p| p.len() == 2))
        || pairs.windows(3).any(|w| w.iter().all(|p| p.len() == 4))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::set_english;
    use bsip_core::monitor::incident::{incidents, Kind as Lasting, Outage};

    fn who(near: &str, far: Option<&str>) -> Who {
        Who { near: Some(near.into()), far: far.map(str::to_string) }
    }

    /// Every kind of notice about a device that is called after its addresses.
    fn all_facts() -> Vec<Fact> {
        let who = vec![who("192.168.1.15", None), Who::default(), who("NAS", Some("NAS"))];
        let (since, until) = (1_000, 5_000);
        let spot = |n: usize| Spot {
            who: who[n].clone(),
            port: "23".into(),
            detail: "192.168.1.4\tgi4\t192.168.1.3".into(),
        };
        let spots: Vec<Spot> = (0..6).map(|n| spot(n % 3)).collect();
        let of_switches = Kind::ALL.into_iter().filter(|k| k.is_of_switches());
        let one = |s: &Spot, kind| match kind {
            Kind::Moved => s.clone(),
            _ => Spot { detail: "20\t30".into(), ..s.clone() },
        };
        let mut all: Vec<Fact> = of_switches
            .flat_map(|k| {
                [Fact::Switches(k, vec![one(&spots[0], k)]), Fact::Switches(k, spots.clone())]
            })
            .collect();
        for k in Kind::ALL.into_iter().filter(|k| k.is_of_security()) {
            let danger = |s: &Spot| Spot { port: "telnet:23".into(), ..s.clone() };
            let dangers: Vec<Spot> = spots.iter().map(danger).collect();
            all.push(Fact::Dangers(k, dangers[..1].to_vec()));
            all.push(Fact::Dangers(k, dangers));
        }
        for k in Kind::ALL.into_iter().filter(|k| k.is_of_assessment()) {
            let port = "192.168.1.88".to_string();
            let detail = if k == Kind::DhcpServer { "192.168.0.1" } else { "37/41" };
            all.push(Fact::Site(k, Spot { who: who[0].clone(), port, detail: detail.into() }));
        }
        all.extend(vec![
            Fact::Lost { who: who.clone(), since },
            Fact::Lost { who: who[..1].to_vec(), since },
            Fact::Back { who: who.clone(), since, until },
            Fact::Back { who: who[..2].to_vec(), since, until },
            Fact::GatewayLost { since, others: 3, internet: true },
            Fact::GatewayBack { since, until },
            Fact::InternetLost { since },
            Fact::InternetBack { since, until },
            Fact::GatewayMac,
            Fact::New(who.clone()),
            Fact::New(who[..1].to_vec()),
            Fact::NotAllowed(who.clone()),
            Fact::FixedIpTaken(who.clone()),
            Fact::WrongVlan(who.clone()),
            Fact::Slow { who, since },
            Fact::Quiet { night: true, near: vec!["192.168.1.15".into()], far: vec!["x".into()] },
        ]);
        all
    }

    #[test]
    fn nothing_that_leaves_the_computer_has_an_address() {
        for english in [false, true] {
            set_english(english);
            for fact in all_facts() {
                let near = fact.near("Office", 6_000);
                assert!(!near.0.is_empty() && near.1.starts_with("Office. "), "{near:?}");
                for text in [fact.far("Office", 6_000), fact.line(true, 6_000)] {
                    assert!(!text.contains("192.168"), "{text}");
                    assert!(!tells_address(&text), "{text}");
                }
                let hidden = fact.far("Office 10.0.0.0", 6_000);
                assert!(!hidden.contains("10.0.0.0"), "{hidden}");
            }
        }
    }

    #[test]
    fn names_made_of_addresses_are_found() {
        let bad = ["192.168.1.15", "ip-10-0-0-9", "Cam 192_168_1_30", "PC-001DAA4F1208",
            "00:1d:aa:4f:12:08", "x-00-1D-AA-4F-12-08", "001d.aa4f.1208"];
        assert!(bad.iter().all(|n| tells_address(n)), "{bad:?}");
        let good = ["NAS-BACKUP", "SW-TANG-1", "ESP_3F91A2", "HP LaserJet M404dn", "PC-2024-12-24",
            "Vigor2927", "Camera 1.2.3"];
        for name in good {
            assert!(!tells_address(name), "{name}");
        }
    }

    #[test]
    fn notices_read_like_the_drawing() {
        set_english(false);
        let now = crate::i18n::now();
        let day = now - (crate::i18n::local_seconds(now)).rem_euclid(86_400);
        let at = |h: i64, m: i64| day + h * 3_600 + m * 60;
        let nas = vec![who("NAS-BACKUP", None)];
        let lost = Fact::Lost { who: nas.clone(), since: at(15, 48) };
        let site = "Văn phòng chính";
        let (title, text) = lost.near(site, at(16, 0));
        assert_eq!(title, "NAS-BACKUP mất kết nối");
        assert_eq!(text, "Văn phòng chính. Không trả lời từ 15:48.");
        let back = Fact::Back { who: nas, since: at(15, 48), until: at(16, 19) };
        let (title, text) = back.near(site, at(16, 20));
        assert_eq!(title, "NAS-BACKUP đã có lại");
        assert_eq!(text, "Văn phòng chính. Mất 31 phút, từ 15:48 đến 16:19.");
        let new = Fact::New(vec![who("TL-WA1201", None), Who::default()]);
        let (title, text) = new.near(site, now);
        assert_eq!(title, "2 thiết bị lạ");
        assert_eq!(text, "Văn phòng chính. TL-WA1201 và một thiết bị chưa rõ tên.");
        assert_eq!(new.far(site, now), "2 thiết bị lạ\nVăn phòng chính. 2 thiết bị chưa rõ tên.");
    }

    #[test]
    fn switches_tell_where() {
        set_english(false);
        let spot = |name: &str, port: &str, detail: &str| Spot {
            who: who(name, Some(name)),
            port: port.into(),
            detail: detail.into(),
        };
        let near = |kind, spots| Fact::Switches(kind, spots).near("Kho", 0);
        let errors = near(Kind::PortErrors, vec![spot("SW-TANG-1", "12", "1284")]);
        assert_eq!(errors.0, "Nhiều gói hỏng ở cổng 12 của SW-TANG-1");
        assert_eq!(errors.1, "Kho. 1.284 gói trong 24 giờ. Thường do dây hoặc đầu bấm.");
        let moved = spot("PC-KETOAN-02", "5", "SW-TANG-1\tgi14\tSW-TANG-1");
        let (title, text) = near(Kind::Moved, vec![moved]);
        assert_eq!(title, "PC-KETOAN-02 đổi chỗ cắm");
        assert_eq!(text, "Kho. Giờ ở cổng 5 của SW-TANG-1.");
        let two = vec![spot("SW-A", "1", ""), spot("SW-B", "2", "")];
        let (title, text) = near(Kind::LineDown, two);
        assert_eq!(title, "2 đường nối bị đứt");
        assert_eq!(text, "Kho. Cổng 1 của SW-A, cổng 2 của SW-B.");
        let vlans = near(Kind::VlanChanged, vec![spot("SW-A", "24", "20\t")]);
        assert_eq!(vlans.1, "Kho. Bỏ VLAN 20.");
    }

    #[test]
    fn incidents_say_what_is_likely() {
        set_english(false);
        let lost = |id, goal, start, end| Outage {
            id,
            watch: id,
            goal,
            kind: Lasting::Lost,
            start,
            end,
            found: start + 120,
            handled: None,
            note: String::new(),
        };
        let name = |goal: Goal| match goal {
            Goal::Device(n) => format!("PC-{n}"),
            Goal::Internet => "internet".into(),
            Goal::Gateway => "gateway".into(),
        };
        let say = |all: &[Outage]| {
            let i = incidents(all);
            (incident(&i[0], &name, None, 10_000), sentence(&i[0], &name, 10_000))
        };
        let many: Vec<Outage> =
            (1..=5).map(|n| lost(n, Goal::Device(n), 1_000, Some(1_240))).collect();
        let (told, line) = say(&many);
        assert_eq!(told.title, "5 thiết bị mất cùng lúc");
        assert!(told.about.starts_with("PC-1, PC-2, PC-3 và 2 thiết bị khác. Có thể"), "{told:?}");
        assert!(line.starts_with("5 thiết bị mất kết nối 4 phút, từ "), "{line}");
        let gateway = [lost(1, Goal::Gateway, 0, None), lost(2, Goal::Internet, 60, None),
            lost(3, Goal::Device(3), 60, None)];
        let (told, line) = say(&gateway);
        assert_eq!(told.title, "Gateway không trả lời");
        assert_eq!(told.about, "Internet và 1 thiết bị mất cùng lúc.");
        assert!(line.ends_with("chưa có lại."));
        assert!(say(&gateway[1..2]).0.about.starts_with("Gateway vẫn trả lời"));
        assert_eq!(say(&many[..1]).0.about, "Các thiết bị khác vẫn trả lời.");
        assert_eq!(say(&many[..2]).0.about, "Mất cùng PC-1.");
    }
}
