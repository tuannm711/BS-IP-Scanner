//! The file of known weaknesses: reading it, and comparing versions with it. It is a text with
//! one line for every weakness and range of versions, sorted by product.
//!
//! ```text
//! data
//! 2026-12-20
//! dropbear|<2016.74|CVE-2016-7406|98|-|run|open|Format string ...
//! ```
//!
//! The columns: product, range, number, points of ten times CVSS, `x` when it is being used in
//! attacks, what it allows, how hard it is, and a short text in English.

use super::product::{key, Product};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::ops::Range;

/// The first line. No version of the app begins like this, so neither file passes as the other.
pub const TITLE: &str = "data";

/// What somebody can do with a weakness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Effect {
    /// Run own programs on the device.
    Run,
    /// Get in without a password, or with more rights.
    Enter,
    /// Read what is secret.
    Read,
    /// Change what is stored or sent.
    Change,
    /// Make it stop.
    Stop,
    Other,
}

const EFFECTS: [(Effect, &str); 6] = [
    (Effect::Run, "run"),
    (Effect::Enter, "enter"),
    (Effect::Read, "read"),
    (Effect::Change, "change"),
    (Effect::Stop, "stop"),
    (Effect::Other, "other"),
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Flaw {
    /// Such as `CVE-2016-7406`.
    pub number: String,
    /// The first repaired version, when it is known.
    pub repaired: String,
    /// CVSS, ten times: 98 is 9.8.
    pub points: u8,
    /// CISA knows of attacks that use it.
    pub exploited: bool,
    pub effect: Effect,
    /// Nobody has to log in for it.
    pub open: bool,
    /// It needs luck or special conditions.
    pub hard: bool,
    pub about: String,
}

/// How sure it is that a weakness is there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fit {
    /// The version is inside the range.
    Version,
    /// It is, but its system repairs errors without a new number.
    MaybeRepaired,
    /// The product is right, and its version is not known.
    NoVersion,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    /// Comes before the version without it: `1.0rc1` is older than `1.0`.
    Early(String),
    End,
    Letters(String),
    Number(u64),
}

fn rank(part: &Part) -> u8 {
    match part {
        Part::Early(_) => 0,
        Part::End => 1,
        Part::Letters(_) => 2,
        Part::Number(_) => 3,
    }
}

fn parts(version: &str) -> Vec<Part> {
    let mut out = vec![];
    let lower = version.to_ascii_lowercase();
    let mut rest = lower.as_str();
    while let Some(first) = rest.chars().next() {
        let same = |c: char| {
            first.is_ascii_digit() && c.is_ascii_digit()
                || first.is_ascii_alphabetic() && c.is_ascii_alphabetic()
        };
        let end = rest.find(|c| !same(c)).unwrap_or(rest.len());
        if end == 0 {
            rest = &rest[first.len_utf8()..];
            continue;
        }
        let word = &rest[..end];
        out.push(match word {
            _ if first.is_ascii_digit() => Part::Number(word.parse().unwrap_or(u64::MAX)),
            "rc" | "alpha" | "beta" | "pre" | "dev" => Part::Early(word.into()),
            _ => Part::Letters(word.into()),
        });
        rest = &rest[end..];
    }
    // "7.0" and "7" are the same.
    while out.last() == Some(&Part::Number(0)) {
        out.pop();
    }
    out
}

/// Which version is older.
pub fn compare(a: &str, b: &str) -> Ordering {
    let (a, b) = (parts(a), parts(b));
    for i in 0..a.len().max(b.len()) {
        let (a, b) = (a.get(i).unwrap_or(&Part::End), b.get(i).unwrap_or(&Part::End));
        let order = match (a, b) {
            (Part::Number(a), Part::Number(b)) => a.cmp(b),
            (Part::Letters(a), Part::Letters(b)) | (Part::Early(a), Part::Early(b)) => a.cmp(b),
            // "1.0" and "1.0.0rc1": a zero is as good as nothing.
            (Part::Number(0), Part::End) | (Part::End, Part::Number(0)) => Ordering::Equal,
            _ => rank(a).cmp(&rank(b)),
        };
        if order != Ordering::Equal {
            return order;
        }
    }
    Ordering::Equal
}

/// OpenSSH outside of OpenBSD is called "9.8p1", which is 9.8.
fn plain<'a>(product: &str, version: &'a str) -> &'a str {
    match version.split_once('p') {
        Some((plain, _)) if product == "openssh" => plain,
        _ => version,
    }
}

/// Is `version` inside a range such as `>=8.5,<9.8`? `*` holds every version.
fn is_inside(product: &str, version: &str, range: &str) -> bool {
    let version = plain(product, version);
    range == "*"
        || range.split(',').all(|limit| {
            let test = |sign: &str| {
                limit.strip_prefix(sign).map(|l| compare(version, plain(product, l)))
            };
            // The longer signs come first.
            if let Some(order) = test(">=") {
                order != Ordering::Less
            } else if let Some(order) = test("<=") {
                order != Ordering::Greater
            } else if let Some(order) = test("<") {
                order == Ordering::Less
            } else if let Some(order) = test(">") {
                order == Ordering::Greater
            } else {
                test("=") == Some(Ordering::Equal)
            }
        })
}

/// The whole file, as text. Only the lines that are asked for are taken apart.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Known {
    /// The day it was made, such as `2026-12-20`.
    pub date: String,
    text: String,
    products: HashMap<String, Range<usize>>,
}

/// More for one product would hide what matters.
const MAX_PER_PRODUCT: usize = 200;

impl Known {
    /// Nothing when this is another file.
    pub fn read(text: String) -> Option<Self> {
        let mut lines = text.split_inclusive('\n');
        let (title, day) = (lines.next()?, lines.next()?);
        if title.trim_end() != TITLE || !is_day(day.trim_end()) {
            return None;
        }
        let date = day.trim_end().to_string();
        let mut at = title.len() + day.len();
        let mut products: HashMap<String, Range<usize>> = HashMap::new();
        for line in lines {
            let end = at + line.len();
            if let Some((product, _)) = line.split_once('|') {
                match products.get_mut(product) {
                    Some(range) if range.end == at => range.end = end,
                    // The lines of one product belong together.
                    Some(_) => return None,
                    None => {
                        products.insert(product.to_string(), at..end);
                    }
                }
            }
            at = end;
        }
        Some(Self { date, text, products })
    }

    pub fn is_empty(&self) -> bool {
        self.products.is_empty()
    }

    /// Does the file know this product at all?
    pub fn has(&self, product: &str) -> bool {
        self.products.contains_key(product)
    }

    /// The weaknesses of a program, the worst first. `quiet` means that its system repairs
    /// errors without a new number.
    pub fn flaws(&self, product: &Product, quiet: bool) -> Vec<(Flaw, Fit)> {
        let name = key(&product.name);
        let Some(range) = self.products.get(&name) else { return vec![] };
        let fit = match (product.version.is_empty(), quiet) {
            (true, _) => Fit::NoVersion,
            (_, true) => Fit::MaybeRepaired,
            _ => Fit::Version,
        };
        let mut out: Vec<(Flaw, Fit)> = vec![];
        for line in self.text[range.clone()].lines() {
            let mut columns = line.splitn(8, '|').skip(1);
            let mut next = || columns.next().unwrap_or_default();
            let (range, number, points, attacks) = (next(), next(), next(), next());
            // Without a version only what is being used in attacks is worth a word.
            let is_in = match fit {
                Fit::NoVersion => attacks == "x",
                _ => is_inside(&name, &product.version, range),
            };
            if !is_in || out.iter().any(|(flaw, _)| flaw.number == number) {
                continue;
            }
            let (effect, how, about) = (next(), next(), next());
            let effect = EFFECTS.iter().find(|(_, code)| *code == effect);
            out.push((
                Flaw {
                    number: number.into(),
                    repaired: range
                        .split(',')
                        .find_map(|l| l.strip_prefix('<').filter(|l| !l.starts_with('=')))
                        .unwrap_or_default()
                        .into(),
                    points: points.parse().unwrap_or(0),
                    exploited: attacks == "x",
                    effect: effect.map_or(Effect::Other, |(effect, _)| *effect),
                    open: how.contains("open"),
                    hard: how.contains("hard"),
                    about: about.into(),
                },
                fit,
            ));
        }
        out.sort_by_key(|(f, _)| (!f.exploited, u8::MAX - f.points, f.number.clone()));
        out.truncate(MAX_PER_PRODUCT);
        out
    }
}

/// `2026-12-20`
fn is_day(text: &str) -> bool {
    text.len() == 10
        && text.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }
        })
}

#[cfg(test)]
pub mod sample {
    pub const TEXT: &str = "data\n2026-12-20\n\
        dropbear|<2016.74|CVE-2016-7406|98|-|run|open|Format string\n\
        hikvision|<210628|CVE-2021-36260|98|x|run|open|Command injection\n\
        nginx|>=0.6.18,<1.20.1|CVE-2021-23017|77|-|run|open hard|Resolver\n\
        openssh|<=7.7|CVE-2018-15473|53|-|read|open|User names\n\
        openssh|<9.6|CVE-2023-48795|59|-|change|open hard|Terrapin\n\
        openssh|>=8.5p1,<9.8|CVE-2024-6387|81|-|run|open hard|regreSSHion\n";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_are_put_in_order() {
        let order = [
            "0.9", "1.0rc1", "1.0", "1.0.1", "1.0.2a", "1.0.2k", "1.1", "1.9.9", "1.10", "8.5p1",
            "8.5p2", "2012.55", "2016.74",
        ];
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                assert_eq!(compare(a, b), i.cmp(&j), "{a} {b}");
            }
        }
        for (a, b) in [("7", "7.0"), ("7.0.0", "7"), ("V1.2", "v1.2"), ("1_2", "1.2"), ("", "0")] {
            assert_eq!(compare(a, b), Ordering::Equal, "{a} {b}");
        }
    }

    #[test]
    fn ranges_have_both_ends() {
        let inside = |v, r| is_inside("nginx", v, r);
        assert!(inside("1.18.0", ">=0.6.18,<1.20.1") && !inside("1.20.1", ">=0.6.18,<1.20.1"));
        assert!(!inside("0.6.17", ">=0.6.18,<1.20.1") && inside("0.6.18", ">=0.6.18,<1.20.1"));
        assert!(inside("7.0", "=7") && !inside("7.1", "=7") && inside("5", "*"));
        assert!(inside("2", ">1") && !inside("1", ">1") && inside("1", "<=1"));
        assert!(!inside("1", "nonsense"));
        assert!(is_inside("openssh", "7.7p1", "<=7.7") && !is_inside("openssh", "9.8p1", "<9.8"));
        assert!(!is_inside("ntp", "4.2.8p15", "<4.2.8p11"));
    }

    fn numbers(product: &str, version: &str, quiet: bool) -> Vec<(String, Fit)> {
        let known = Known::read(sample::TEXT.into()).unwrap();
        let all = known.flaws(&Product::new(product, version), quiet).into_iter();
        all.map(|(flaw, fit)| (flaw.number, fit)).collect()
    }

    #[test]
    fn weaknesses_are_found_by_product_and_version() {
        let ubuntu = numbers("OpenSSH", "8.9p1", true);
        let numbers_of: Vec<_> = ubuntu.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(numbers_of, ["CVE-2024-6387", "CVE-2023-48795"]);
        assert!(ubuntu.iter().all(|(_, fit)| *fit == Fit::MaybeRepaired));
        assert_eq!(numbers("OpenSSH", "9.8p1", false), []);
        assert_eq!(numbers("Dropbear", "2012.55", false)[0].1, Fit::Version);
        assert_eq!(numbers("Dropbear", "", false), []);
        assert_eq!(numbers("Hikvision", "", false), [("CVE-2021-36260".into(), Fit::NoVersion)]);
        assert_eq!(numbers("Hikvision", "210628", false), []);
        assert_eq!(numbers("Unheard of", "1", false), []);
        let known = Known::read(sample::TEXT.into()).unwrap();
        let (flaw, _) = known.flaws(&Product::new("Hikvision", "190120"), false).remove(0);
        assert_eq!((flaw.repaired.as_str(), flaw.points, flaw.exploited), ("210628", 98, true));
        assert_eq!((flaw.effect, flaw.open, flaw.hard), (Effect::Run, true, false));
    }

    #[test]
    fn other_files_are_refused() {
        for text in ["", "data", "0.2.0\n5\n", "data\n20.12.2026\n", "data\n2026-12-20"] {
            let read = Known::read(text.into());
            assert_eq!(read.is_some(), text == "data\n2026-12-20", "{text}");
        }
        let torn = format!("{}dropbear|*|CVE-1|1|-|run||x\n", sample::TEXT);
        assert_eq!(Known::read(torn), None);
        // Damaged lines are no danger.
        let odd = Known::read("data\n2026-12-20\nnginx|\nnginx\nboa|*\n".into()).unwrap();
        assert!(odd.flaws(&Product::new("nginx", "1"), false).is_empty());
        assert_eq!(odd.flaws(&Product::new("Boa", "1"), false).len(), 1);
    }
}
