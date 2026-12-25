//! What is said about changes of a whole site: who hands out addresses, the internet, the score.

use crate::i18n::tr;
use crate::trf;
use bsip_core::findings::Kind;

/// The two numbers of a detail such as `37/41`.
fn numbers(detail: &str) -> (i64, i64) {
    let (a, b) = detail.split_once('/').unwrap_or((detail, ""));
    let read = |t: &str| t.trim().parse::<f64>().map_or(0, |n| n.round() as i64);
    (read(a), read(b))
}

/// Did the score go up?
pub fn is_good(kind: Kind, detail: &str) -> bool {
    let (before, now) = numbers(detail);
    kind == Kind::Score && now >= before
}

/// The headline and a sentence. `name` is the device it hangs on, `place` the address of a DHCP
/// server. With `far` no address is said, because the text leaves this computer.
pub fn texts(kind: Kind, name: &str, place: &str, detail: &str, far: bool) -> (String, String) {
    let (first, second) = numbers(detail);
    match kind {
        Kind::DhcpServer => {
            let title = tr("Có máy lạ cấp địa chỉ IP", "Somebody else hands out IP addresses");
            let who = if name.is_empty() || name == place {
                place.to_string()
            } else {
                format!("{name}, {place}")
            };
            let text = match (far, detail) {
                (true, _) => tr(
                    "Thiết bị nào nhận địa chỉ từ máy này có thể mất mạng.",
                    "Devices that take an address from it may lose the network.",
                )
                .into(),
                (_, "") => who,
                (_, gateway) => {
                    trf!("{}, đưa ra gateway {}", "{}, tells the gateway {}", who, gateway)
                }
            };
            (title.into(), text)
        }
        Kind::DhcpRoom => (
            tr("Dải cấp địa chỉ sắp hết", "The range of addresses is nearly used up").into(),
            match name {
                "" => trf!("{} trên {} địa chỉ đã dùng", "{} of {} are used", first, second),
                _ if far => {
                    trf!("{} trên {} địa chỉ đã dùng", "{} of {} are used", first, second)
                }
                name => trf!(
                    "{} trên {} địa chỉ của {} đã dùng",
                    "{} of {} addresses of {} are used",
                    first,
                    second,
                    name
                ),
            },
        ),
        Kind::SlowInternet => (
            tr("Internet chậm hơn gói cước", "The internet is slower than what you pay for")
                .into(),
            trf!("{} trên {} Mbps", "{} of {} Mbps", first, second),
        ),
        _ => {
            let title = match second >= first {
                true => tr("Điểm đánh giá tăng", "The score went up"),
                false => tr("Điểm đánh giá giảm", "The score went down"),
            };
            let text = match second >= first {
                true => trf!("Từ {} lên {}", "From {} to {}", first, second),
                false => trf!("Từ {} xuống {}", "From {} to {}", first, second),
            };
            (title.into(), text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_texts_of_the_drawing() {
        let all = |kind, name, place, detail| texts(kind, name, place, detail, false).1;
        assert_eq!(
            all(Kind::DhcpServer, "TL-WA1201", "192.168.1.88", "192.168.0.1"),
            "TL-WA1201, 192.168.1.88, đưa ra gateway 192.168.0.1"
        );
        assert_eq!(all(Kind::DhcpServer, "", "192.168.1.88", ""), "192.168.1.88");
        assert_eq!(
            all(Kind::DhcpRoom, "GW-VIGOR", "", "37/41"),
            "37 trên 41 địa chỉ của GW-VIGOR đã dùng"
        );
        assert_eq!(all(Kind::SlowInternet, "GW-VIGOR", "", "212/300"), "212 trên 300 Mbps");
        assert_eq!(all(Kind::Score, "", "", "54/62"), "Từ 54 lên 62");
        assert_eq!(texts(Kind::Score, "", "", "62/54", false).0, "Điểm đánh giá giảm");
        assert!(is_good(Kind::Score, "54/62") && !is_good(Kind::Score, "62/54"));
        assert!(!is_good(Kind::DhcpRoom, "1/2"));
        let far = texts(Kind::DhcpServer, "TL", "192.168.1.88", "192.168.0.1", true);
        assert!(!format!("{far:?}").contains("192"));
    }
}
