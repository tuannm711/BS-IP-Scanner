//! Sends a message with a bot of Telegram. Nothing is ever read from there but the answer to it.

use super::watch::{Post, SendError};
use std::time::Duration;

const HOST: &str = "api.telegram.org";
const TIMEOUT: Duration = Duration::from_secs(20);

pub struct Telegram;

/// `123456789:AA…`. Anything else would end up in the address of the request.
pub fn is_token(token: &str) -> bool {
    let is_key = |k: &str| {
        k.len() >= 20 && k.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-".contains(&b))
    };
    let is_number = |n: &str| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit());
    token.len() <= 128 && token.split_once(':').is_some_and(|(n, k)| is_number(n) && is_key(k))
}

/// The number of a chat, negative for a group, or `@name` of a channel.
pub fn is_receiver(to: &str) -> bool {
    let is_name = |n: &str| {
        (4..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    match to.strip_prefix('@') {
        Some(name) => is_name(name),
        None => {
            let n = to.strip_prefix('-').unwrap_or(to);
            (1..=20).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit())
        }
    }
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' => out.push(b as char),
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

/// What Telegram says about an error: the text of `"description":"…"`.
fn description(body: &str) -> Option<String> {
    let rest = body.split_once("\"description\":\"")?.1;
    let text: String = rest.chars().take_while(|c| *c != '"').filter(|c| !c.is_control()).collect();
    Some(text.chars().take(200).collect())
}

fn judge(answer: Option<(u16, Vec<u8>)>) -> Result<(), SendError> {
    match answer {
        None => Err(SendError::NotReached),
        Some((200, _)) => Ok(()),
        // Trouble at their side; it can be better in a minute.
        Some((500.., _)) => Err(SendError::NotReached),
        Some((status, body)) => {
            let text = description(&String::from_utf8_lossy(&body));
            Err(SendError::Refused(text.unwrap_or_else(|| format!("HTTP {status}"))))
        }
    }
}

impl Post for Telegram {
    fn send(&self, token: &str, to: &str, text: &str) -> Result<(), SendError> {
        if !is_token(token) || !is_receiver(to) {
            return Err(SendError::Refused("token or receiver".into()));
        }
        let form = format!("chat_id={}&text={}", encode(to), encode(text));
        let path = format!("/bot{token}/sendMessage");
        judge(bsip_core::win::post_form(HOST, &path, &form, TIMEOUT))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_tokens_and_receivers_are_used() {
        assert!(is_token("123456789:AAbbCCddEEffGGhhIIjj-_0123456789abc"));
        let long = format!("1:{}", "a".repeat(200));
        let bad = ["", "123", "123:short", "x:AAbbCCddEEffGGhhIIjj", "1:AAbbCCddEEffGGhhIIjj/../x",
            "1:AAbbCCddEEffGGhhIIjj?a=1", long.as_str()];
        assert!(bad.iter().all(|t| !is_token(t)));
        assert!(["123456789", "-1001234567890", "@office_alerts"].iter().all(|t| is_receiver(t)));
        assert!(["", "-", "@", "@a b", "12a", "1&text=x"].iter().all(|t| !is_receiver(t)));
    }

    #[test]
    fn answers_are_understood() {
        assert_eq!(encode("Mất 2&3\n"), "M%E1%BA%A5t%202%263%0A");
        assert_eq!(judge(Some((200, vec![]))), Ok(()));
        assert_eq!(judge(None), Err(SendError::NotReached));
        assert_eq!(judge(Some((502, vec![]))), Err(SendError::NotReached));
        let body = br#"{"ok":false,"error_code":401,"description":"Unauthorized"}"#.to_vec();
        assert_eq!(judge(Some((401, body))), Err(SendError::Refused("Unauthorized".into())));
        assert_eq!(judge(Some((400, vec![]))), Err(SendError::Refused("HTTP 400".into())));
    }
}
