//! Reads JSON, as far as the answer of GitHub about a release needs it.

use std::iter::Peekable;
use std::str::Chars;

/// Deeper than this is no answer that we asked for.
const DEEPEST: usize = 32;

#[derive(Debug, Clone, PartialEq)]
pub enum Json {
    /// Null, true and false: nobody asks for them.
    Word,
    Number(f64),
    Text(String),
    List(Vec<Json>),
    Object(Vec<(String, Json)>),
}

impl Json {
    pub fn read(text: &str) -> Option<Self> {
        let mut rest = text.chars().peekable();
        let value = value(&mut rest, 0)?;
        skip(&mut rest);
        rest.next().is_none().then_some(value)
    }

    pub fn get(&self, key: &str) -> Option<&Json> {
        match self {
            Self::Object(all) => all.iter().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    pub fn text(&self, key: &str) -> Option<&str> {
        match self.get(key)? {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// A whole number that is not negative.
    pub fn number(&self, key: &str) -> Option<u64> {
        match self.get(key)? {
            Self::Number(n) if *n >= 0.0 && n.fract() == 0.0 && *n < 9e15 => Some(*n as u64),
            _ => None,
        }
    }

    pub fn list(&self, key: &str) -> &[Json] {
        match self.get(key) {
            Some(Self::List(all)) => all,
            _ => &[],
        }
    }
}

type Rest<'a> = Peekable<Chars<'a>>;

fn skip(rest: &mut Rest) {
    while rest.next_if(|c| matches!(c, ' ' | '\t' | '\r' | '\n')).is_some() {}
}

/// The next sign that is no space, when it is this one.
fn sign(rest: &mut Rest, wanted: char) -> Option<()> {
    skip(rest);
    rest.next_if_eq(&wanted).map(|_| ())
}

fn value(rest: &mut Rest, depth: usize) -> Option<Json> {
    if depth > DEEPEST {
        return None;
    }
    skip(rest);
    match rest.peek()? {
        '"' => text(rest).map(Json::Text),
        '[' => {
            let mut all = vec![];
            rest.next();
            if sign(rest, ']').is_some() {
                return Some(Json::List(all));
            }
            loop {
                all.push(value(rest, depth + 1)?);
                if sign(rest, ',').is_none() {
                    sign(rest, ']')?;
                    return Some(Json::List(all));
                }
            }
        }
        '{' => {
            let mut all = vec![];
            rest.next();
            if sign(rest, '}').is_some() {
                return Some(Json::Object(all));
            }
            loop {
                skip(rest);
                let key = text(rest)?;
                sign(rest, ':')?;
                all.push((key, value(rest, depth + 1)?));
                if sign(rest, ',').is_none() {
                    sign(rest, '}')?;
                    return Some(Json::Object(all));
                }
            }
        }
        _ => {
            let is_part = |c: &char| c.is_ascii_alphanumeric() || "+-.".contains(*c);
            let mut word = String::new();
            while let Some(c) = rest.next_if(is_part) {
                word.push(c);
            }
            match word.as_str() {
                "null" | "true" | "false" => Some(Json::Word),
                _ if word.starts_with(|c: char| c == '-' || c.is_ascii_digit()) => {
                    word.parse().ok().map(Json::Number)
                }
                _ => None,
            }
        }
    }
}

fn text(rest: &mut Rest) -> Option<String> {
    rest.next_if_eq(&'"')?;
    let mut out = String::new();
    loop {
        match rest.next()? {
            '"' => return Some(out),
            '\\' => match rest.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                'b' | 'f' => {}
                'u' => {
                    let mut code = four(rest)?;
                    // Letters beyond the first 65,536 come as two halves.
                    if (0xD800..0xDC00).contains(&code) {
                        rest.next_if_eq(&'\\')?;
                        rest.next_if_eq(&'u')?;
                        let low = four(rest)?.checked_sub(0xDC00).filter(|n| *n < 0x400)?;
                        code = 0x10000 + ((code - 0xD800) << 10) + low;
                    }
                    out.push(char::from_u32(code)?);
                }
                c => out.push(c),
            },
            c => out.push(c),
        }
    }
}

fn four(rest: &mut Rest) -> Option<u32> {
    (0..4).try_fold(0, |n, _| Some(n * 16 + rest.next()?.to_digit(16)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_is_read() {
        let json = r#" {"a": [1, -2.5e1, {"b": null}], "size": 12000000, "no": -1,
            "text": "S\u01a1 \"\u0111\u1ed3\"\n\ud83d\ude00", "empty": {}, "none": []} "#;
        let json = Json::read(json).unwrap();
        assert_eq!(json.list("a").len(), 3);
        assert_eq!(json.list("a")[1], Json::Number(-25.0));
        assert_eq!((json.number("size"), json.number("no")), (Some(12_000_000), None));
        assert_eq!(json.text("text"), Some("Sơ \"đồ\"\n😀"));
        assert!(json.text("size").is_none() && json.list("text").is_empty());
    }

    #[test]
    fn what_is_no_json_is_refused() {
        let deep = "[".repeat(100_000);
        let bad = ["", "{", "[1,]", "{\"a\" 1}", "[1] x", "\"\\ud800\"", "nul", "\"open", &deep];
        assert!(bad.iter().all(|text| Json::read(text).is_none()));
    }
}
