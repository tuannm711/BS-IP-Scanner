//! Recognition rules: `data/rules.txt` says what a clue means.

use super::{Clue, Confidence, Field, Kind};
use std::sync::OnceLock;

static DATA: &str = include_str!("../../data/rules.txt");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Token {
    Is(char),
    Digit,
    /// Anything, also nothing. What follows starts a word.
    Any,
    /// The rest of a word.
    Word,
    /// The rest of a phrase, up to a mark or a wide gap.
    Phrase,
    Open,
    Close,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern(Vec<Token>);

fn same(a: char, b: char) -> bool {
    a == b || a.to_lowercase().eq(b.to_lowercase())
}

fn in_word(c: char) -> bool {
    !c.is_whitespace() && !matches!(c, ',' | ';' | '(' | ')' | '|' | '"' | '\'' | '<' | '>')
}

/// How far a phrase that starts at `at` can reach.
fn phrase_end(text: &[char], at: usize) -> usize {
    let ends = |i: usize| {
        let gap = text[i] == ' ' && matches!(text.get(i + 1), Some(' ' | '-'));
        gap || matches!(text[i], ',' | ';' | '(' | '|')
    };
    (at..text.len()).find(|i| ends(*i)).unwrap_or(text.len())
}

impl Pattern {
    pub fn new(text: &str) -> Self {
        let mut out = vec![];
        let mut inside = false;
        let mut chars = text.chars().peekable();
        while let Some(c) = chars.next() {
            out.push(match c {
                '<' => {
                    inside = true;
                    Token::Open
                }
                '>' => {
                    inside = false;
                    Token::Close
                }
                '#' => Token::Digit,
                '*' if inside && chars.next_if_eq(&'*').is_some() => Token::Phrase,
                '*' if inside => Token::Word,
                '*' => Token::Any,
                c => Token::Is(c),
            });
        }
        Self(out)
    }

    /// Compares the whole text. Returns the marked part, empty when nothing is marked.
    pub fn read(&self, text: &str) -> Option<String> {
        let text: Vec<char> = text.chars().collect();
        let mut marked = (0, 0);
        go(&self.0, &text, 0, &mut marked).then(|| {
            text[marked.0..marked.1].iter().collect::<String>().trim().to_string()
        })
    }
}

fn go(tokens: &[Token], text: &[char], at: usize, marked: &mut (usize, usize)) -> bool {
    let Some((token, rest)) = tokens.split_first() else { return at == text.len() };
    match token {
        Token::Is(c) => {
            text.get(at).is_some_and(|t| same(*t, *c)) && go(rest, text, at + 1, marked)
        }
        Token::Digit => {
            text.get(at).is_some_and(char::is_ascii_digit) && go(rest, text, at + 1, marked)
        }
        Token::Any => {
            let next = rest.iter().find(|t| **t != Token::Open);
            let word = match next {
                Some(Token::Is(c)) => c.is_alphanumeric(),
                Some(Token::Digit) => true,
                Some(_) => false,
                None => return true,
            };
            (at..=text.len())
                .filter(|i| !word || *i == 0 || !text[*i - 1].is_alphanumeric())
                .any(|i| go(rest, text, i, marked))
        }
        Token::Word | Token::Phrase => {
            let end = match token {
                Token::Word => (at..text.len()).find(|i| !in_word(text[*i])).unwrap_or(text.len()),
                _ => phrase_end(text, at),
            };
            (at..=end).rev().any(|i| go(rest, text, i, marked))
        }
        Token::Open => {
            marked.0 = at;
            go(rest, text, at, marked)
        }
        Token::Close => {
            marked.1 = at;
            go(rest, text, at, marked)
        }
    }
}

/// What a clue means according to one line of the file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Meaning {
    /// The text says nothing about the device.
    pub ignore: bool,
    pub kind: Option<Kind>,
    pub vendor: Option<String>,
    pub model: Option<String>,
    pub system: Option<String>,
    pub at_most: Option<Confidence>,
}

#[cfg_attr(not(test), allow(dead_code))]
pub struct Rule {
    pub line: usize,
    fields: Vec<Field>,
    pattern: Pattern,
    /// One of them must be open. Empty means that the ports do not matter.
    pub ports: Vec<u16>,
    meaning: Meaning,
    pub samples: Vec<&'static str>,
}

impl Rule {
    #[cfg(test)]
    pub fn fields(&self) -> &[Field] {
        &self.fields
    }
}

/// A name for a maker that is written in many ways.
struct Vendor {
    pattern: Pattern,
    name: &'static str,
}

pub struct Rules {
    pub all: Vec<Rule>,
    vendors: Vec<Vendor>,
}

fn some(text: &str) -> Option<String> {
    (!text.is_empty()).then(|| text.to_string())
}

impl Rules {
    fn parse(data: &'static str) -> Result<Self, String> {
        let (mut all, mut vendors) = (vec![], vec![]);
        for (n, line) in data.lines().enumerate() {
            if line.trim().is_empty() || line.starts_with("//") {
                continue;
            }
            let wrong = |what: &str| format!("line {}: {what}", n + 1);
            let mut parts = line.split('|').map(str::trim);
            let mut part = || parts.next().unwrap_or_default();
            let (fields, pattern) = (part(), Pattern::new(part()));
            if fields == "vendor" {
                vendors.push(Vendor { pattern, name: part() });
                continue;
            }
            let fields = fields
                .split(' ')
                .map(|f| Field::from_code(f).ok_or_else(|| wrong(f)))
                .collect::<Result<_, _>>()?;
            let ports = part();
            let ports = ports.split(' ').filter(|p| !p.is_empty());
            let ports = ports.map(|p| p.parse().map_err(|_| wrong(p))).collect::<Result<_, _>>()?;
            let kind = part();
            let mut meaning = Meaning { ignore: kind == "!", ..Meaning::default() };
            if !kind.is_empty() && !meaning.ignore {
                meaning.kind = Some(Kind::from_code(kind).ok_or_else(|| wrong(kind))?);
            }
            (meaning.vendor, meaning.model, meaning.system) =
                (some(part()), some(part()), some(part()));
            meaning.at_most = match part() {
                "" => None,
                "likely" => Some(Confidence::Likely),
                "guess" => Some(Confidence::Guess),
                other => return Err(wrong(other)),
            };
            let samples = part().split(" ~ ").collect();
            all.push(Rule { line: n + 1, fields, pattern, ports, meaning, samples });
        }
        Ok(Self { all, vendors })
    }

    pub fn get() -> &'static Self {
        static RULES: OnceLock<Rules> = OnceLock::new();
        RULES.get_or_init(|| Self::parse(DATA).expect("a test reads the same file"))
    }

    /// The first rule that fits.
    pub fn read(&self, clue: &Clue, ports: &[u16]) -> Option<(&Rule, Meaning)> {
        self.all.iter().find_map(|rule| {
            let open = rule.ports.is_empty() || rule.ports.iter().any(|p| ports.contains(p));
            if !open || !rule.fields.contains(&clue.field) {
                return None;
            }
            let marked = rule.pattern.read(&clue.text)?;
            let mut meaning = rule.meaning.clone();
            for text in [&mut meaning.vendor, &mut meaning.model, &mut meaning.system] {
                *text = text.take().map(|t| t.replace("$1", &marked)).filter(|t| !t.is_empty());
            }
            Some((rule, meaning))
        })
    }

    /// The short name of a maker, or the text itself.
    pub fn vendor(&self, text: &str) -> String {
        self.known_vendor(text).map_or_else(|| text.trim().to_string(), str::to_string)
    }

    fn known_vendor(&self, text: &str) -> Option<&'static str> {
        self.vendors.iter().find(|v| v.pattern.read(text).is_some()).map(|v| v.name)
    }

    /// Splits "HP LaserJet M404dn" into its maker and the rest.
    pub fn split_vendor<'a>(&self, model: &'a str) -> (Option<&'static str>, &'a str) {
        let Some(name) = self.known_vendor(model) else { return (None, model) };
        // The word that is cut off is the name, however it is written: "HIKVISION", "hp".
        let (first, rest) = model.split_once(' ').unwrap_or((model, ""));
        let first = first.trim_end_matches(',');
        let cut = same_text(first, name.split(' ').next().unwrap_or(name));
        let long = name.contains(' ') && model.len() > name.len() && {
            model.is_char_boundary(name.len()) && same_text(&model[..name.len()], name)
        };
        match () {
            _ if long => (Some(name), model[name.len()..].trim()),
            _ if cut && !name.contains(' ') => (Some(name), rest.trim()),
            _ => (Some(name), model),
        }
    }
}

pub(super) fn same_text(a: &str, b: &str) -> bool {
    a.chars().count() == b.chars().count() && a.chars().zip(b.chars()).all(|(a, b)| same(a, b))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(pattern: &str, text: &str) -> Option<String> {
        Pattern::new(pattern).read(text)
    }

    #[test]
    fn patterns_find_what_they_mark() {
        assert_eq!(read("*<TL-W#*>*", "Login - TL-W1201 v3").as_deref(), Some("TL-W1201"));
        assert_eq!(read("*<tl-wa*>*", "TL-WA1201").as_deref(), Some("TL-WA1201"));
        assert_eq!(read("*<DS#*>*", "xDS923+"), None, "only at the start of a word");
        assert_eq!(read("HP <LaserJet**>*", "HP LaserJet Pro M404dn  10.0.0.5").as_deref(),
            Some("LaserJet Pro M404dn"));
        assert_eq!(read("HP Server; HP <**> - *", "HP Server; HP Jet 5 - W1; X").as_deref(),
            Some("Jet 5"));
        assert_eq!(read("RouterOS", "RouterOS v7"), None, "the whole text counts");
        assert_eq!(read("*windows*", "SSH-2.0-OpenSSH_for_Windows_9").as_deref(), Some(""));
        assert_eq!(read("*é*", "É").as_deref(), Some(""));
        assert_eq!(read("", "").as_deref(), Some(""));
    }

    #[test]
    fn a_hostile_text_does_not_take_long() {
        let start = std::time::Instant::now();
        let text = "a ".repeat(127);
        for rule in &Rules::get().all {
            let _ = rule.pattern.read(&text);
        }
        assert!(read("*a*a*a*b", &text).is_none());
        assert!(start.elapsed().as_secs() < 2);
    }

    #[test]
    fn makers_get_one_name() {
        let rules = Rules::get();
        for (text, name) in [
            ("Hewlett Packard", "HP"),
            ("Hewlett Packard Enterprise", "HPE"),
            ("TP-LINK TECHNOLOGIES CO.,LTD.", "TP-Link"),
            ("Hangzhou Hikvision Digital Technology Co.,Ltd.", "Hikvision"),
            ("Cisco Meraki", "Cisco Meraki"),
            ("Somebody Ltd", "Somebody Ltd"),
        ] {
            assert_eq!(rules.vendor(text), name);
        }
        for (text, vendor, model) in [
            ("HP LaserJet M404dn", Some("HP"), "LaserJet M404dn"),
            ("HIKVISION DS-2CD2143G2-I", Some("Hikvision"), "DS-2CD2143G2-I"),
            ("Konica Minolta bizhub C258", Some("Konica Minolta"), "bizhub C258"),
            ("Brother", Some("Brother"), ""),
            ("DS923+", None, "DS923+"),
        ] {
            assert_eq!(rules.split_vendor(text), (vendor, model));
        }
    }
}
