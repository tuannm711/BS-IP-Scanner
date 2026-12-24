# Scan Engine Implementation Plan (phase 1, plan 1 of 4)

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tested scan engine without a user interface: it finds hosts, open ports, names and MAC vendors on an IPv4 network, and can be tried from the command line.

**Architecture:** One library crate, `bsip-core`. The scan talks to the network only through the `Prober` trait, so its rules are tested against a network in memory; `win` holds the only Windows code. Results leave the engine as events on a channel and as a report at the end.

**Tech Stack:** Rust 1.100 (`x86_64-pc-windows-gnu`), `windows-sys` 0.59, standard library threads and channels, PowerShell 7 for the vendor script.

**Specification:** `docs/superpowers/specs/2026-12-24-bs-ip-scanner-phase1-design.md`, sections 3 to 5 and 14.

All code below was built and tested as one prototype on this machine on 2026-12-24: all 31 tests passed and clippy was clean. The prototype scanned only 127.0.0.1. Nothing has been tried on a real network yet; Task 6 does that.

**Status, 2026-12-24:** Tasks 1 to 5 are done. A review afterwards changed `target.rs`, `net.rs` and `win.rs` (lessons L-04 and L-05), so the repository, not the code below, is current; there are now 34 tests. Task 6: Step 1 is done and led to L-06 and L-07, among them two ARP attempts and 256 discovery workers; Steps 2 and 3 are postponed because the owner is not at the site, see `docs/open-checks.md`.

## Plans of phase 1

| Plan | Content | Result to look at |
|---|---|---|
| **1. Scan engine** (this one) | Targets, discovery, ports, names, vendors | Command-line scan |
| 2. App and data | Database, sites, devices, states, findings; the screens Scan, Devices, Sites, Settings, first start, wrong site | The app scans and remembers devices |
| 3. Identification | mDNS, SSDP, WS-Discovery, SMB2, IPP, HTTP(S), SSH; rules and confidence | Type, vendor, model and OS in the app |
| 4. Compare, tools, release | Findings list, comparison, export, ping, traceroute, one-exe release | Finished phase 1 |

Plans 2 to 4 are written one at a time, each when the one before it is done, because each depends on what that one shows.

**Changed on 2026-12-24:** plan 2 became two plans, so there are five; the current table is in `2026-12-24-data.md`.

## Global Constraints

- **No crate that compiles C or C++ code**; this machine cannot build it.
- Only IPv4 in phase 1. No administrator rights and no Npcap.
- Limits: discovery workers 128, port workers 256, 8 connections per host, TCP timeout 500 ms, ping 2 attempts of 1 s, 65,536 addresses. Gentle: 16 workers, 2 connections per host.
- The scan only connects to ports; it sends **no data** to them. Nothing is ever sent to port 9100.
- Parsers check every length, never panic, and limit names to 255 characters without control characters.
- **Scan only networks the owner has allowed.** Automatic tests use 127.0.0.1 and the fake network only.
- Documents and code comments in English; talk to the owner in Vietnamese.
- Never work on `main`: branch off `develop`. Do not push; there is no remote yet.
- `cargo clippy --workspace --all-targets -- -D warnings` stays clean. `rustfmt` is not installed here; keep lines within 100 characters by hand.

Until Task 5, `cargo` warns about the unused dependency `windows-sys`; that is expected.

Run this once in every new PowerShell window, otherwise `cargo` and `dlltool` are not found:

```powershell
$env:PATH="$env:USERPROFILE\.cargo\bin;D:\DevTools\binutils;$env:PATH"
```

## Files

| File | Does |
|---|---|
| `Cargo.toml`, `crates/bsip-core/Cargo.toml` | Workspace and crate |
| `CLAUDE.md`, `docs/lessons-learned.md`, `.gitignore`, `.gitattributes` | Project rules |
| `src/target.rs` | Text to addresses and ports |
| `src/mac.rs`, `src/oui.rs`, `data/oui.tsv` | MAC addresses and vendors |
| `scripts/update-oui.ps1` | Writes `oui.tsv` from the IEEE lists |
| `src/text.rs`, `src/dns.rs`, `src/netbios.rs` | Clean names; build and read packets |
| `src/net.rs`, `src/probe.rs` | `Adapter`; the `Prober` trait and its types |
| `src/scan.rs` | The scan itself |
| `src/win.rs` | Adapters, ping, ARP, TCP and name queries on Windows |
| `examples/scan.rs` | Command-line trial |

`src`, `data`, `examples` and `tests` are inside `crates/bsip-core/`.

---

### Task 1: Repository and scan targets

**Files:**
- Create: `.gitignore`, `.gitattributes`, `CLAUDE.md`, `docs/lessons-learned.md`, `Cargo.toml`, `crates/bsip-core/Cargo.toml`, `crates/bsip-core/src/lib.rs`, `crates/bsip-core/src/target.rs`
- Test: `crates/bsip-core/tests/target.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `target::parse_targets(include: &str, exclude: &str) -> Result<Vec<Ipv4Addr>, TargetError>`, `target::parse_ports(&str) -> Result<Vec<u16>, TargetError>`, `target::is_internal(Ipv4Addr) -> bool`, `target::COMMON_PORTS: [u16; 23]`, `target::MAX_ADDRESSES: usize`.

- [x] **Step 1: Create the project files**

`.gitignore`:

```
/target/
.vs/
.vscode/
.idea/
Thumbs.db
.claude/
```

`.gitattributes` (the vendor table must keep its line ends):

```
*.tsv text eol=lf
```

`CLAUDE.md`:

```markdown
# Project rules

BS IP Scanner: a Windows network scanner in Rust. `crates/bsip-core` is the engine (no UI).
Specification: `docs/superpowers/specs/`. Plans: `docs/superpowers/plans/`.

## Workflow

1. **Never work on `main`.** Branch off `develop`, merge back into `develop`, release only from `main`.
2. **Talk to the owner in Vietnamese; write documentation and code comments in English.**
3. **Never make the same mistake twice.** Read `docs/lessons-learned.md` before starting, and record
   every problem there: problem, cause, fix, lesson.

## Rules no change may break

- Detect and report only: no login attempts, no exploits, no changes to devices.
- Nothing is ever sent to port 9100; printers print what they receive there.
- Scan only networks the owner has allowed. Automatic tests use 127.0.0.1 and fakes.
- No crate that compiles C or C++ code. No customer data, real scan results or passwords in this repository.

## Checks

    $env:PATH="$env:USERPROFILE\.cargo\bin;D:\DevTools\binutils;$env:PATH"
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings
```

`docs/lessons-learned.md`:

```markdown
# Lessons learned

## L-01: rusqlite has no switch for the SQLite of Windows

- **Problem:** the feature `winsqlite3` exists neither in `rusqlite` 0.32 nor in 0.44.
- **Fix:** `dlltool` makes an import library named `libsqlite3.a` from the export list of
  `winsqlite3.dll`, and `SQLITE3_LIB_DIR` points `libsqlite3-sys` 0.30 to it. Tested: the program uses
  `winsqlite3.dll`, WAL mode and transactions work.
- **Lesson:** try a dependency on this machine before a plan relies on it.

## L-02: `rustfmt` is not installed

- **Problem:** `cargo fmt` fails on this toolchain.
- **Lesson:** keep lines within 100 characters by hand, and do not make `cargo fmt` a check.
```

`Cargo.toml`:

```toml
[workspace]
resolver = "2"
members = ["crates/bsip-core"]

[workspace.package]
version = "0.1.0"
edition = "2021"
license = "MIT"

[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 4
strip = true

[profile.dev.package."*"]
opt-level = 2
```

`crates/bsip-core/Cargo.toml`:

```toml
[package]
name = "bsip-core"
version.workspace = true
edition.workspace = true
license.workspace = true

[dependencies]

[target.'cfg(windows)'.dependencies]
windows-sys = { version = "0.59", features = [
    "Win32_Foundation",
    "Win32_NetworkManagement_IpHelper",
    "Win32_NetworkManagement_Ndis",
    "Win32_Networking_WinSock",
] }
```

- [x] **Step 2: Create the repository**

```powershell
git init -b main
git add .gitignore .gitattributes CLAUDE.md docs
git commit -m "docs: add specification, plan and project rules" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
git switch -c develop
git switch -c feature/scan-engine
```

- [x] **Step 3: Write the failing test** in `crates/bsip-core/tests/target.rs`

```rust
use bsip_core::target::{is_internal, parse_ports, parse_targets, TargetError, COMMON_PORTS};
use std::net::Ipv4Addr;

fn list(include: &str, exclude: &str) -> Vec<String> {
    parse_targets(include, exclude).unwrap().iter().map(Ipv4Addr::to_string).collect()
}

#[test]
fn a_block_leaves_out_network_and_broadcast() {
    let all = list("192.168.1.77/24", "");
    assert_eq!(all.len(), 254);
    assert_eq!((all[0].as_str(), all[253].as_str()), ("192.168.1.1", "192.168.1.254"));
}

#[test]
fn very_small_blocks_keep_every_address() {
    assert_eq!(list("10.0.0.4/31", ""), ["10.0.0.4", "10.0.0.5"]);
    assert_eq!(list("10.0.0.4/32", ""), ["10.0.0.4"]);
}

#[test]
fn ranges_lists_and_duplicates() {
    assert_eq!(list("10.0.0.5-7", ""), ["10.0.0.5", "10.0.0.6", "10.0.0.7"]);
    assert_eq!(list("10.0.0.254-10.0.1.1", "").len(), 4);
    assert_eq!(list("10.0.0.2, 10.0.0.1;10.0.0.2", ""), ["10.0.0.1", "10.0.0.2"]);
}

#[test]
fn exclusions_are_removed() {
    assert_eq!(list("10.0.0.1-5", "10.0.0.2-4"), ["10.0.0.1", "10.0.0.5"]);
    assert_eq!(parse_targets("10.0.0.1", "10.0.0.0/24"), Err(TargetError::Empty));
}

#[test]
fn wrong_text_names_the_part() {
    for bad in ["10.0.0.300", "10.0.0.0/33", "10.0.0.9-3", "abc", "10.0.0.1-"] {
        let text = format!("10.0.0.1, {bad}");
        assert_eq!(parse_targets(&text, ""), Err(TargetError::Invalid(bad.into())), "{bad}");
    }
    assert_eq!(parse_targets("  ", ""), Err(TargetError::Empty));
}

#[test]
fn size_limit() {
    assert_eq!(parse_targets("10.0.0.0/16", "").unwrap().len(), 65_534);
    assert_eq!(parse_targets("10.0.0.0/15", ""), Err(TargetError::TooMany));
    assert_eq!(parse_targets("0.0.0.0/0", ""), Err(TargetError::TooMany));
}

#[test]
fn ports() {
    assert_eq!(parse_ports("443, 80 8000-8002,80").unwrap(), [80, 443, 8000, 8001, 8002]);
    assert_eq!(parse_ports("").unwrap(), Vec::<u16>::new());
    for bad in ["0", "70000", "90-80", "http"] {
        assert_eq!(parse_ports(bad), Err(TargetError::Invalid(bad.into())));
    }
    assert!(COMMON_PORTS.windows(2).all(|w| w[0] < w[1]));
}

#[test]
fn internal_addresses() {
    for ip in ["10.1.2.3", "172.16.0.1", "192.168.1.1", "100.64.0.1", "169.254.1.1", "127.0.0.1"] {
        assert!(is_internal(ip.parse().unwrap()), "{ip}");
    }
    for ip in ["8.8.8.8", "172.32.0.1", "100.128.0.1"] {
        assert!(!is_internal(ip.parse().unwrap()), "{ip}");
    }
}
```

Create `crates/bsip-core/src/lib.rs` with only its first line, so the crate builds:

```rust
//! The engine of BS IP Scanner. No user interface in here.
```

- [x] **Step 4: Run it and see it fail**

Run: `cargo test -p bsip-core --test target`
Expected: FAIL, `unresolved import bsip_core::target`.

- [x] **Step 5: Write `crates/bsip-core/src/target.rs`**

```rust
//! Turns what the user types into addresses and ports.

use std::collections::BTreeSet;
use std::fmt;
use std::net::Ipv4Addr;

/// The most addresses one scan may cover.
pub const MAX_ADDRESSES: usize = 65_536;

/// Ports of the "Common" profile.
pub const COMMON_PORTS: [u16; 23] = [
    21, 22, 23, 25, 53, 80, 110, 135, 139, 143, 443, 445, 554, 631, 1433, 3306, 3389, 5432, 5900,
    8000, 8080, 8443, 9100,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TargetError {
    /// Nothing left to scan.
    Empty,
    /// This part of the text is not an address, range or port.
    Invalid(String),
    /// More than [`MAX_ADDRESSES`].
    TooMany,
}

impl fmt::Display for TargetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => write!(f, "nothing to scan"),
            Self::Invalid(part) => write!(f, "not understood: {part}"),
            Self::TooMany => write!(f, "more than {MAX_ADDRESSES} addresses"),
        }
    }
}

impl std::error::Error for TargetError {}

/// Splits on commas, semicolons and white space.
fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|p| !p.is_empty())
}

/// First and last address of one part: `10.0.0.5`, `10.0.0.0/24`, `10.0.0.5-90`,
/// `10.0.0.5-10.0.1.20`. Network and broadcast addresses of a block are left out.
fn bounds(part: &str) -> Result<(u32, u32), TargetError> {
    let bad = || TargetError::Invalid(part.to_string());
    let ip = |s: &str| s.parse::<Ipv4Addr>().map(u32::from).map_err(|_| bad());
    if let Some((addr, prefix)) = part.split_once('/') {
        let addr = ip(addr)?;
        let prefix: u32 = prefix.parse().map_err(|_| bad())?;
        if prefix > 32 {
            return Err(bad());
        }
        let mask = u32::MAX.checked_shl(32 - prefix).unwrap_or(0);
        let (first, last) = (addr & mask, addr | !mask);
        return Ok(if prefix <= 30 { (first + 1, last - 1) } else { (first, last) });
    }
    if let Some((from, to)) = part.split_once('-') {
        let first = ip(from)?;
        let last = match to.parse::<u8>() {
            Ok(octet) => (first & 0xFFFF_FF00) | u32::from(octet),
            Err(_) => ip(to)?,
        };
        return if first <= last { Ok((first, last)) } else { Err(bad()) };
    }
    let one = ip(part)?;
    Ok((one, one))
}

/// Sorted addresses in `include` that are not in `exclude`.
pub fn parse_targets(include: &str, exclude: &str) -> Result<Vec<Ipv4Addr>, TargetError> {
    let skip = parts(exclude).map(bounds).collect::<Result<Vec<_>, _>>()?;
    let mut all = BTreeSet::new();
    for part in parts(include) {
        let (first, last) = bounds(part)?;
        if (last - first) as usize >= MAX_ADDRESSES {
            return Err(TargetError::TooMany);
        }
        all.extend((first..=last).filter(|a| !skip.iter().any(|(f, l)| (f..=l).contains(&a))));
        if all.len() > MAX_ADDRESSES {
            return Err(TargetError::TooMany);
        }
    }
    if all.is_empty() {
        return Err(TargetError::Empty);
    }
    Ok(all.into_iter().map(Ipv4Addr::from).collect())
}

/// Sorted ports from text such as `80, 443, 8000-8010`. Empty text gives no ports.
pub fn parse_ports(text: &str) -> Result<Vec<u16>, TargetError> {
    let mut all = BTreeSet::new();
    for part in parts(text) {
        let bad = || TargetError::Invalid(part.to_string());
        let port = |s: &str| s.parse::<u16>().ok().filter(|p| *p > 0).ok_or_else(bad);
        let (from, to) = part.split_once('-').unwrap_or((part, part));
        let (from, to) = (port(from)?, port(to)?);
        if from > to {
            return Err(bad());
        }
        all.extend(from..=to);
    }
    Ok(all.into_iter().collect())
}

/// False for addresses on the internet, which need the user's confirmation.
pub fn is_internal(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    let carrier_grade_nat = a == 100 && (64..128).contains(&b);
    ip.is_private() || ip.is_loopback() || ip.is_link_local() || carrier_grade_nat
}
```

`crates/bsip-core/src/lib.rs`:

```rust
//! The engine of BS IP Scanner. No user interface in here.

pub mod target;
```

- [x] **Step 6: Run the test**

Run: `cargo test -p bsip-core --test target`
Expected: PASS, 8 tests.

- [x] **Step 7: Commit**

```powershell
git add Cargo.toml Cargo.lock crates
git commit -m "feat: read scan targets and ports" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

---

### Task 2: MAC addresses and vendors

**Files:**
- Create: `crates/bsip-core/src/mac.rs`, `crates/bsip-core/src/oui.rs`, `crates/bsip-core/data/oui.tsv`, `scripts/update-oui.ps1`
- Modify: `crates/bsip-core/src/lib.rs`
- Test: `crates/bsip-core/tests/mac.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `mac::Mac(pub [u8; 6])` with `Display`, `FromStr`, `Mac::from_device([u8; 6]) -> Option<Mac>`, `Mac::is_randomised(self) -> bool`; `oui::vendor(Mac) -> Option<&'static str>`.

- [x] **Step 1: Write the failing test** in `crates/bsip-core/tests/mac.rs`

```rust
use bsip_core::mac::Mac;
use bsip_core::oui::{vendor, Table};

fn mac(text: &str) -> Mac {
    text.parse().unwrap()
}

#[test]
fn reads_the_usual_spellings() {
    for text in ["00:1D:AA:4F:12:08", "00-1d-aa-4f-12-08", "001d.aa4f.1208", "001DAA4F1208"] {
        assert_eq!(mac(text).to_string(), "00:1D:AA:4F:12:08");
    }
    for bad in ["", "00:1D:AA:4F:12", "00:1D:AA:4F:12:0G", "00:1D:AA:4F:12:08:09"] {
        assert!(bad.parse::<Mac>().is_err(), "{bad}");
    }
}

#[test]
fn only_addresses_of_one_device() {
    assert!(Mac::from_device([0; 6]).is_none());
    assert!(Mac::from_device([0xFF; 6]).is_none());
    assert!(Mac::from_device([0x01, 0, 0x5E, 0, 0, 1]).is_none());
    assert!(Mac::from_device([0, 0x1D, 0xAA, 1, 2, 3]).is_some());
}

#[test]
fn randomised_addresses() {
    assert!(mac("DA:A1:19:00:00:01").is_randomised());
    assert!(!mac("00:1D:AA:00:00:01").is_randomised());
    assert!(!mac("52:54:00:12:34:56").is_randomised(), "virtual machine");
    assert!(!mac("02:42:AC:11:00:02").is_randomised(), "container");
}

#[test]
fn the_longest_prefix_wins() {
    let table = Table::parse("70B3D5\tIEEE\n70B3D5123\tSmall Maker\n8C1F641\tMiddle Maker\n");
    assert_eq!(table.vendor(mac("70:B3:D5:12:30:01")), Some("Small Maker"));
    assert_eq!(table.vendor(mac("70:B3:D5:99:90:01")), Some("IEEE"));
    assert_eq!(table.vendor(mac("8C:1F:64:12:30:01")), Some("Middle Maker"));
    assert_eq!(table.vendor(mac("00:00:01:00:00:01")), None);
}

#[test]
fn the_built_in_table_knows_real_vendors() {
    assert!(vendor(mac("00:1D:AA:4F:12:08")).unwrap().contains("DrayTek"));
    assert!(vendor(mac("00:11:32:00:00:01")).unwrap().contains("Synology"));
    assert_eq!(vendor(mac("DA:A1:19:00:00:01")), None);
}
```

- [x] **Step 2: Run it and see it fail**

Run: `cargo test -p bsip-core --test mac`
Expected: FAIL, `unresolved import bsip_core::mac`.

- [x] **Step 3: Write `crates/bsip-core/src/mac.rs`**

```rust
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
```

- [x] **Step 4: Write `crates/bsip-core/src/oui.rs`**

```rust
//! Vendor names from the IEEE registry.

use crate::mac::Mac;
use std::sync::OnceLock;

/// Lines of `PREFIX<TAB>Vendor`, sorted, with prefixes of 6, 7 or 9 hexadecimal digits.
/// Written by `scripts/update-oui.ps1`.
static DATA: &str = include_str!("../data/oui.tsv");

pub struct Table<'a>(Vec<(&'a str, &'a str)>);

impl<'a> Table<'a> {
    pub fn parse(text: &'a str) -> Self {
        let mut rows: Vec<_> = text.lines().filter_map(|l| l.split_once('\t')).collect();
        rows.sort_unstable();
        Self(rows)
    }

    /// The longest matching prefix wins, because small blocks are cut out of large ones.
    pub fn vendor(&self, mac: Mac) -> Option<&'a str> {
        let digits = mac.to_string().replace(':', "");
        [9, 7, 6].iter().find_map(|len| {
            let at = self.0.binary_search_by(|(p, _)| (*p).cmp(&digits[..*len])).ok()?;
            Some(self.0[at].1)
        })
    }
}

/// Vendor of a real hardware address; nothing for a randomised one.
pub fn vendor(mac: Mac) -> Option<&'static str> {
    static TABLE: OnceLock<Table<'static>> = OnceLock::new();
    if mac.is_randomised() {
        return None;
    }
    TABLE.get_or_init(|| Table::parse(DATA)).vendor(mac)
}
```

`crates/bsip-core/src/lib.rs`:

```rust
//! The engine of BS IP Scanner. No user interface in here.

pub mod mac;
pub mod oui;
pub mod target;
```

- [x] **Step 5: Write `scripts/update-oui.ps1`**

```powershell
# Writes crates/bsip-core/data/oui.tsv from the public IEEE registry.
#   .\scripts\update-oui.ps1                  downloads the three lists (about 5 MB)
#   .\scripts\update-oui.ps1 -From C:\lists   uses oui.csv, mam.csv and oui36.csv in that folder
param([string]$From, [string]$Out = "$PSScriptRoot\..\crates\bsip-core\data\oui.tsv")
$ErrorActionPreference = 'Stop'

$lists = [ordered]@{ 'oui.csv' = 'oui/oui.csv'; 'mam.csv' = 'oui28/mam.csv'; 'oui36.csv' = 'oui36/oui36.csv' }
$temp = $null
if (-not $From) {
    $temp = Join-Path ([IO.Path]::GetTempPath()) "bsip-oui-$PID"
    New-Item -ItemType Directory -Path $temp | Out-Null
    foreach ($name in $lists.Keys) {
        Invoke-WebRequest "https://standards-oui.ieee.org/$($lists[$name])" -OutFile (Join-Path $temp $name)
    }
    $From = $temp
}
try {
    $rows = [Collections.Generic.SortedDictionary[string, string]]::new([StringComparer]::Ordinal)
    foreach ($name in $lists.Keys) {
        foreach ($row in Import-Csv (Join-Path $From $name) -Encoding utf8) {
            $prefix = $row.Assignment.Trim().ToUpperInvariant()
            $vendor = ($row.'Organization Name' -replace '\s+', ' ').Trim()
            if ($prefix -match '^([0-9A-F]{6}|[0-9A-F]{7}|[0-9A-F]{9})$' -and $vendor -and $vendor -ne 'Private') {
                $rows[$prefix] = $vendor
            }
        }
    }
    if ($rows.Count -eq 0) { throw 'No vendors found; the old table is kept.' }
    $text = [Text.StringBuilder]::new()
    foreach ($row in $rows.GetEnumerator()) { [void]$text.Append("$($row.Key)`t$($row.Value)`n") }
    [IO.File]::WriteAllText([IO.Path]::GetFullPath($Out), $text.ToString())
    "$($rows.Count) vendors written to $([IO.Path]::GetFullPath($Out))"
} finally {
    if ($temp) { Remove-Item -Recurse -Force $temp }
}
```

- [x] **Step 6: Make the vendor table**

This downloads three public lists from `standards-oui.ieee.org`, about 5 MB. **Ask the owner before downloading.** If they prefer, they can download the files themselves and use `-From`.

Run: `pwsh -File scripts\update-oui.ps1`
Expected: one line with the number of vendors, tens of thousands, and `crates/bsip-core/data/oui.tsv` exists.

- [x] **Step 7: Run the test**

Run: `cargo test -p bsip-core --test mac`
Expected: PASS, 5 tests.

- [x] **Step 8: Commit**

```powershell
git add crates scripts
git commit -m "feat: read MAC addresses and find their vendors" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

---

### Task 3: Names from the network

**Files:**
- Create: `crates/bsip-core/src/text.rs`, `crates/bsip-core/src/dns.rs`, `crates/bsip-core/src/netbios.rs`
- Modify: `crates/bsip-core/src/lib.rs`
- Test: `crates/bsip-core/tests/packets.rs`

**Interfaces:**
- Consumes: `mac::Mac::from_device` (Task 2).
- Produces: `text::clean(&str) -> Option<String>`; `dns::ptr_query(id: u16, ip: Ipv4Addr, unicast_reply: bool) -> Vec<u8>`; `dns::ptr_answer(&[u8], id: u16) -> Option<String>`; `netbios::status_query(id: u16) -> Vec<u8>`; `netbios::status_answer(&[u8], id: u16) -> Option<(Option<String>, Option<Mac>)>`.

- [x] **Step 1: Write the failing test** in `crates/bsip-core/tests/packets.rs`

```rust
use bsip_core::dns::{ptr_answer, ptr_query};
use bsip_core::netbios::{status_answer, status_query};
use bsip_core::text::clean;
use std::net::Ipv4Addr;

const IP: Ipv4Addr = Ipv4Addr::new(192, 168, 1, 50);

/// Reply to `ptr_query(7, IP, false)` that says `printer.lan`; the owner name is a pointer.
fn dns_reply() -> Vec<u8> {
    let mut data = ptr_query(7, IP, false);
    data[2] = 0x81;
    data[7] = 1;
    data.extend([0xC0, 12, 0, 12, 0, 1, 0, 0, 0, 60, 0, 13]);
    data.extend(b"\x07printer\x03lan\x00");
    data
}

fn netbios_reply() -> Vec<u8> {
    let mut data = status_query(9)[..46].to_vec();
    data[2] = 0x84;
    data.extend([0, 0x21, 0, 1, 0, 0, 0, 0, 0, 0, 2]);
    data.extend(b"WORKGROUP      \x00\x84\x00");
    data.extend(b"PC-KETOAN-01   \x00\x04\x00");
    data.extend([0x00, 0x1D, 0xAA, 1, 2, 3]);
    data
}

#[test]
fn dns_question_is_the_reversed_address() {
    let data = ptr_query(0x1234, IP, false);
    assert_eq!(data[..4], [0x12, 0x34, 1, 0]);
    assert_eq!(&data[12..], b"\x0250\x011\x03168\x03192\x07in-addr\x04arpa\x00\x00\x0c\x00\x01");
    assert_eq!(ptr_query(0, IP, true).last_chunk::<2>(), Some(&[0x80, 1]));
}

#[test]
fn dns_name() {
    assert_eq!(ptr_answer(&dns_reply(), 7).as_deref(), Some("printer.lan"));
    assert_eq!(ptr_answer(&dns_reply(), 8), None, "reply to another question");
    assert_eq!(ptr_answer(&ptr_query(7, IP, false), 7), None, "a question is not a reply");
}

#[test]
fn dns_pointer_circle_ends() {
    let mut data = dns_reply();
    let at = data.len() - 13;
    data[at..at + 2].copy_from_slice(&[0xC0, at as u8]);
    assert_eq!(ptr_answer(&data, 7), None);
}

#[test]
fn netbios_name_and_mac() {
    let (name, mac) = status_answer(&netbios_reply(), 9).unwrap();
    assert_eq!(name.as_deref(), Some("PC-KETOAN-01"), "the group name comes first and is skipped");
    assert_eq!(mac.unwrap().to_string(), "00:1D:AA:01:02:03");
    assert!(status_answer(&netbios_reply(), 10).is_none());
}

#[test]
fn damaged_packets_never_panic() {
    for good in [dns_reply(), netbios_reply()] {
        for len in 0..good.len() {
            let _ = (ptr_answer(&good[..len], 7), status_answer(&good[..len], 9));
        }
        for at in 0..good.len() {
            for value in [0, 0x3F, 0x40, 0xC0, 0xFF] {
                let mut bad = good.clone();
                bad[at] = value;
                let _ = (ptr_answer(&bad, 7), status_answer(&bad, 9));
            }
        }
    }
}

#[test]
fn names_from_the_network_are_cleaned() {
    assert_eq!(clean("  a\u{0}b\u{202E}c\r\n").as_deref(), Some("abc"));
    assert_eq!(clean("\u{0}\u{7}  "), None);
    assert_eq!(clean(&"x".repeat(900)).unwrap().len(), 255);
    assert_eq!(clean("Máy in").as_deref(), Some("Máy in"));
}
```

- [x] **Step 2: Run it and see it fail**

Run: `cargo test -p bsip-core --test packets`
Expected: FAIL, `unresolved import bsip_core::dns`.

- [x] **Step 3: Write `crates/bsip-core/src/text.rs`**

```rust
//! Text that came from the network.

/// Longest name kept.
pub const MAX_NAME: usize = 255;

/// Makes a name safe to store and show: no control characters or direction marks, limited length.
/// Nothing is left of a name that holds only such characters.
pub fn clean(raw: &str) -> Option<String> {
    let hidden = |c: char| {
        c.is_control()
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}')
            || matches!(c, '\u{2066}'..='\u{2069}' | '\u{FEFF}')
    };
    let text: String = raw.chars().filter(|c| !hidden(*c)).take(MAX_NAME).collect();
    let text = text.trim();
    (!text.is_empty()).then(|| text.to_string())
}
```

- [x] **Step 4: Write `crates/bsip-core/src/dns.rs`**

```rust
//! The part of DNS needed to ask for the name of an address, over DNS and over mDNS.

use crate::text::clean;
use std::net::Ipv4Addr;

const PTR: u16 = 12;

/// Asks for the name of `ip`. `unicast_reply` sets the mDNS bit that asks for a direct answer.
pub fn ptr_query(id: u16, ip: Ipv4Addr, unicast_reply: bool) -> Vec<u8> {
    let recursion = if unicast_reply { 0 } else { 1 };
    let mut out = vec![(id >> 8) as u8, id as u8, recursion, 0, 0, 1, 0, 0, 0, 0, 0, 0];
    let [a, b, c, d] = ip.octets();
    for label in format!("{d}.{c}.{b}.{a}.in-addr.arpa").split('.') {
        out.push(label.len() as u8);
        out.extend(label.as_bytes());
    }
    out.extend([0, 0, PTR as u8, if unicast_reply { 0x80 } else { 0 }, 1]);
    out
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*data.get(at)?, *data.get(at + 1)?]))
}

/// Reads a name and returns it with the position after it. Follows at most 16 pointers, so a
/// packet whose pointers form a circle ends as an error.
fn name_at(data: &[u8], mut at: usize) -> Option<(String, usize)> {
    let (mut out, mut after, mut jumps) = (Vec::new(), None, 0);
    loop {
        let len = *data.get(at)? as usize;
        match len {
            0 => {
                let name = String::from_utf8_lossy(&out).into_owned();
                return Some((name, after.unwrap_or(at + 1)));
            }
            1..=63 => {
                if !out.is_empty() {
                    out.push(b'.');
                }
                out.extend(data.get(at + 1..at + 1 + len)?);
                if out.len() > 255 {
                    return None;
                }
                at += 1 + len;
            }
            0xC0.. => {
                jumps += 1;
                if jumps > 16 {
                    return None;
                }
                after.get_or_insert(at + 2);
                at = usize::from(u16_at(data, at)? & 0x3FFF);
            }
            _ => return None,
        }
    }
}

/// The first name in a reply to [`ptr_query`] with the same `id`.
pub fn ptr_answer(data: &[u8], id: u16) -> Option<String> {
    let is_reply = data.get(2)? & 0x80 != 0;
    if u16_at(data, 0)? != id || !is_reply {
        return None;
    }
    let (questions, answers) = (u16_at(data, 4)?, u16_at(data, 6)?);
    let mut at = 12;
    for _ in 0..questions {
        at = name_at(data, at)?.1 + 4;
    }
    for _ in 0..answers {
        let start = name_at(data, at)?.1;
        let (kind, len) = (u16_at(data, start)?, usize::from(u16_at(data, start + 8)?));
        let body = start + 10;
        data.get(body..body + len)?;
        if kind == PTR {
            let name = name_at(data, body)?.0;
            return clean(name.trim_end_matches(".local"));
        }
        at = body + len;
    }
    None
}
```

- [x] **Step 5: Write `crates/bsip-core/src/netbios.rs`**

```rust
//! NetBIOS node status: the computer name and MAC address of Windows and Samba machines.

use crate::mac::Mac;
use crate::text::clean;

/// Asks a computer for all its names (RFC 1002, 4.2.17).
pub fn status_query(id: u16) -> Vec<u8> {
    let mut out = vec![(id >> 8) as u8, id as u8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0x20];
    // "*" and 15 zero bytes, each half byte written as a letter from A.
    out.extend(b"CKAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA");
    out.extend([0, 0, 0x21, 0, 1]);
    out
}

/// Computer name and MAC address from a reply to [`status_query`] with the same `id`.
pub fn status_answer(data: &[u8], id: u16) -> Option<(Option<String>, Option<Mac>)> {
    let is_reply = data.get(2)? & 0x80 != 0;
    if data.get(..2)? != id.to_be_bytes() || !is_reply {
        return None;
    }
    // Header 12, name 34, type and class 4, time to live 4, length 2.
    let count = usize::from(*data.get(56)?);
    let names = data.get(57..57 + count * 18)?;
    let name = names.chunks(18).find_map(|entry| {
        let group = entry[16] & 0x80 != 0;
        let computer = entry[15] == 0 && !group;
        computer.then(|| clean(&String::from_utf8_lossy(&entry[..15]))).flatten()
    });
    let mac = data
        .get(57 + count * 18..63 + count * 18)
        .and_then(|m| Mac::from_device(m.try_into().ok()?));
    Some((name, mac))
}
```

`crates/bsip-core/src/lib.rs`:

```rust
//! The engine of BS IP Scanner. No user interface in here.

pub mod dns;
pub mod mac;
pub mod netbios;
pub mod oui;
pub mod target;
pub mod text;
```

- [x] **Step 6: Run the test**

Run: `cargo test -p bsip-core --test packets`
Expected: PASS, 6 tests.

- [x] **Step 7: Commit**

```powershell
git add crates
git commit -m "feat: ask for names over DNS, mDNS and NetBIOS" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

---

### Task 4: The scan

**Files:**
- Create: `crates/bsip-core/src/probe.rs`, `crates/bsip-core/src/scan.rs`
- Modify: `crates/bsip-core/src/lib.rs`
- Test: `crates/bsip-core/tests/scan.rs`

**Interfaces:**
- Consumes: `mac::Mac` (Task 2).
- Produces: `probe::Prober` (trait), `probe::PingReply { rtt_ms: u32, ttl: u8 }`, `probe::Names` with `best()`; `scan::run(&ScanOptions, &dyn Prober, &StopFlag, &Sender<ScanEvent>) -> ScanReport`; `scan::ScanOptions::new(targets, ports)` and `.gentle()`; `scan::StopFlag` with `stop()` and `is_set()`; `scan::{Host, Phase, ScanEvent, ScanReport}`.

- [x] **Step 1: Write the failing test** in `crates/bsip-core/tests/scan.rs`

```rust
use bsip_core::mac::Mac;
use bsip_core::probe::{Names, PingReply, Prober};
use bsip_core::scan::{run, Phase, ScanEvent, ScanOptions, ScanReport, StopFlag};
use std::collections::HashMap;
use std::net::Ipv4Addr;
use std::sync::mpsc::channel;
use std::sync::Mutex;
use std::time::Duration;

/// A network in memory. Addresses in 10.0.0.0/24 are on link.
#[derive(Default)]
struct Fake {
    macs: HashMap<Ipv4Addr, Mac>,
    pings: Vec<Ipv4Addr>,
    open: Vec<(Ipv4Addr, u16)>,
    /// Connections now and the most seen at once, per host.
    busy: Mutex<HashMap<Ipv4Addr, (usize, usize)>>,
    delay: Duration,
    stop_after_connects: Option<(usize, StopFlag)>,
    connects: Mutex<Vec<(Ipv4Addr, u16)>>,
}

impl Prober for Fake {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        ip.octets()[..3] == [10, 0, 0]
    }
    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        self.macs.get(&ip).copied()
    }
    fn ping(&self, ip: Ipv4Addr, _: Duration) -> Option<PingReply> {
        self.pings.contains(&ip).then_some(PingReply { rtt_ms: 1, ttl: 64 })
    }
    fn connects(&self, ip: Ipv4Addr, port: u16, _: Duration) -> bool {
        let count = {
            let mut all = self.connects.lock().unwrap();
            all.push((ip, port));
            all.len()
        };
        if let Some((limit, flag)) = &self.stop_after_connects {
            if count >= *limit {
                flag.stop();
            }
        }
        {
            let mut busy = self.busy.lock().unwrap();
            let slot = busy.entry(ip).or_default();
            slot.0 += 1;
            slot.1 = slot.1.max(slot.0);
        }
        std::thread::sleep(self.delay);
        self.busy.lock().unwrap().get_mut(&ip).unwrap().0 -= 1;
        self.open.contains(&(ip, port))
    }
    fn names(&self, ip: Ipv4Addr, _: Duration) -> Names {
        Names { netbios: Some(format!("HOST-{}", ip.octets()[3])), ..Names::default() }
    }
}

fn ip(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 0, 0, d)
}
fn far(d: u8) -> Ipv4Addr {
    Ipv4Addr::new(10, 9, 9, d)
}
fn mac(n: u8) -> Mac {
    Mac([0, 0x1D, 0xAA, 0, 0, n])
}
fn scan(o: &ScanOptions, net: &Fake) -> (ScanReport, Vec<ScanEvent>) {
    let (tx, rx) = channel();
    let report = run(o, net, &StopFlag::default(), &tx);
    drop(tx);
    (report, rx.into_iter().collect())
}

#[test]
fn finds_hosts_ports_and_names() {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        pings: vec![ip(1), far(7)],
        open: vec![(ip(1), 443), (ip(1), 80), (far(7), 22)],
        ..Fake::default()
    };
    let o = ScanOptions::new(vec![ip(1), ip(2), ip(3), far(7), far(8)], vec![22, 80, 443]);
    let (report, events) = scan(&o, &net);

    let online: Vec<_> = report.hosts.iter().map(|h| h.ip).collect();
    assert_eq!(online, [ip(1), ip(2), far(7)]);
    assert!(!report.stopped);
    let (first, quiet, remote) = (&report.hosts[0], &report.hosts[1], &report.hosts[2]);
    assert_eq!(first.open_ports, [80, 443]);
    assert_eq!(first.names.best(), Some("HOST-1"));
    assert!(quiet.arp && quiet.ping.is_none(), "found by ARP although it ignores ping");
    assert_eq!((remote.mac, remote.arp), (None, false));

    assert_eq!(events.iter().filter(|e| matches!(e, ScanEvent::Found(_))).count(), 3);
    assert!(events.contains(&ScanEvent::PortOpen(ip(1), 443)));
    for (phase, total) in [(Phase::Discovery, 5), (Phase::Ports, 9), (Phase::Names, 3)] {
        assert!(events.contains(&ScanEvent::Progress { phase, done: total, total }), "{phase:?}");
    }
}

#[test]
fn proxy_arp_does_not_make_hosts() {
    let everyone = (1..=20).map(|d| (ip(d), mac(1))).collect();
    let net = Fake { macs: everyone, pings: vec![ip(1), ip(9)], ..Fake::default() };
    let mut o = ScanOptions::new((1..=20).map(ip).collect(), vec![]);
    o.gateway = Some(ip(1));
    let hosts = scan(&o, &net).0.hosts;
    let found: Vec<_> = hosts.iter().map(|h| (h.ip, h.mac)).collect();
    assert_eq!(found, [(ip(1), Some(mac(1))), (ip(9), None)]);
}

#[test]
fn silent_hosts_need_the_tcp_option() {
    let net = Fake { open: vec![(far(5), 445)], ..Fake::default() };
    let mut o = ScanOptions::new(vec![far(5)], vec![]);
    assert!(scan(&o, &net).0.hosts.is_empty());
    o.tcp_fallback = true;
    assert_eq!(scan(&o, &net).0.hosts[0].tcp, Some(445));
}

#[test]
fn connections_per_host_are_limited() {
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1)), (ip(2), mac(2))]),
        delay: Duration::from_millis(3),
        ..Fake::default()
    };
    let mut o = ScanOptions::new(vec![ip(1), ip(2)], (1..=60).collect());
    o.per_host = 4;
    scan(&o, &net);
    assert!(net.busy.lock().unwrap().values().all(|(now, most)| *now == 0 && *most <= 4));
    let mut tried = net.connects.lock().unwrap().clone();
    tried.sort_unstable();
    tried.dedup();
    assert_eq!(tried.len(), 120, "every port of both hosts was tried once");
}

#[test]
fn stop_ends_the_scan_early() {
    let stop = StopFlag::default();
    let net = Fake {
        macs: HashMap::from([(ip(1), mac(1))]),
        stop_after_connects: Some((10, stop.clone())),
        ..Fake::default()
    };
    let o = ScanOptions::new(vec![ip(1)], (1..=5000).collect());
    let (tx, _rx) = channel();
    let report = run(&o, &net, &stop, &tx);
    assert!(report.stopped);
    assert_eq!(report.hosts.len(), 1, "what was found is kept");
    assert!(net.connects.lock().unwrap().len() < 100);
}

#[test]
fn nobody_has_to_listen() {
    let net = Fake { macs: HashMap::from([(ip(1), mac(1))]), ..Fake::default() };
    let (tx, rx) = channel();
    drop(rx);
    let o = ScanOptions::new(vec![ip(1)], vec![80]);
    assert_eq!(run(&o, &net, &StopFlag::default(), &tx).hosts.len(), 1);
}

#[test]
fn stop_also_ends_the_search_for_hosts() {
    let net = Fake { macs: (1..=50).map(|d| (ip(d), mac(d))).collect(), ..Fake::default() };
    let stop = StopFlag::default();
    stop.stop();
    let (tx, _rx) = channel();
    let report = run(&ScanOptions::new((1..=50).map(ip).collect(), vec![]), &net, &stop, &tx);
    assert!(report.stopped && report.hosts.is_empty());
}
```

- [x] **Step 2: Run it and see it fail**

Run: `cargo test -p bsip-core --test scan`
Expected: FAIL, `unresolved import bsip_core::probe`.

- [x] **Step 3: Write `crates/bsip-core/src/probe.rs`**

```rust
//! What the scanner can ask a host. The real answers come from `win`, test answers from fakes.

use crate::mac::Mac;
use std::net::Ipv4Addr;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingReply {
    pub rtt_ms: u32,
    pub ttl: u8,
}

/// Names of one host, by source.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Names {
    pub dns: Option<String>,
    pub netbios: Option<String>,
    pub mdns: Option<String>,
    /// MAC address told by NetBIOS; the only source for hosts in other subnets.
    pub netbios_mac: Option<Mac>,
}

impl Names {
    /// The name to show when the user has not typed one.
    pub fn best(&self) -> Option<&str> {
        [&self.dns, &self.netbios, &self.mdns].into_iter().find_map(|n| n.as_deref())
    }
}

/// Every call blocks until there is an answer or the time is up.
pub trait Prober: Sync {
    /// True when ARP can reach the address.
    fn is_on_link(&self, ip: Ipv4Addr) -> bool;
    fn arp(&self, ip: Ipv4Addr) -> Option<Mac>;
    fn ping(&self, ip: Ipv4Addr, timeout: Duration) -> Option<PingReply>;
    /// True when the port accepts a connection. Sends no data.
    fn connects(&self, ip: Ipv4Addr, port: u16, timeout: Duration) -> bool;
    fn names(&self, ip: Ipv4Addr, timeout: Duration) -> Names;
}
```

- [x] **Step 4: Write `crates/bsip-core/src/scan.rs`**

```rust
//! Runs one scan: find hosts, try ports, ask for names.

use crate::mac::Mac;
use crate::probe::{Names, PingReply, Prober};
use std::collections::BTreeMap;
use std::net::Ipv4Addr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// Ports tried on silent hosts in other subnets when the user turned that on.
pub const FALLBACK_PORTS: [u16; 5] = [80, 443, 445, 22, 3389];

#[derive(Debug, Clone)]
pub struct ScanOptions {
    pub targets: Vec<Ipv4Addr>,
    pub ports: Vec<u16>,
    /// Its MAC address answering for other addresses means proxy ARP, not a host.
    pub gateway: Option<Ipv4Addr>,
    pub discovery_workers: usize,
    pub port_workers: usize,
    pub per_host: usize,
    pub ping_timeout: Duration,
    pub ping_attempts: u32,
    pub tcp_timeout: Duration,
    pub name_timeout: Duration,
    pub tcp_fallback: bool,
}

impl ScanOptions {
    pub fn new(targets: Vec<Ipv4Addr>, ports: Vec<u16>) -> Self {
        Self {
            targets,
            ports,
            gateway: None,
            discovery_workers: 128,
            port_workers: 256,
            per_host: 8,
            ping_timeout: Duration::from_secs(1),
            ping_attempts: 2,
            tcp_timeout: Duration::from_millis(500),
            name_timeout: Duration::from_secs(1),
            tcp_fallback: false,
        }
    }

    /// Slower, for old or fragile equipment.
    pub fn gentle(mut self) -> Self {
        (self.discovery_workers, self.port_workers, self.per_host) = (16, 16, 2);
        self
    }
}

/// Ends a running scan from another thread.
#[derive(Debug, Clone, Default)]
pub struct StopFlag(Arc<AtomicBool>);

impl StopFlag {
    pub fn stop(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }
}

/// One online host. `arp`, `ping` and `tcp` are the evidence that it is online.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host {
    pub ip: Ipv4Addr,
    pub mac: Option<Mac>,
    /// The host answered ARP itself.
    pub arp: bool,
    pub ping: Option<PingReply>,
    /// The port that answered when nothing else did.
    pub tcp: Option<u16>,
    pub open_ports: Vec<u16>,
    pub names: Names,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Discovery,
    Ports,
    Names,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanEvent {
    Progress { phase: Phase, done: usize, total: usize },
    /// A host was found; its ports and names follow.
    Found(Host),
    PortOpen(Ipv4Addr, u16),
    Named(Ipv4Addr, Names),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScanReport {
    pub hosts: Vec<Host>,
    /// The user ended the scan, so missing hosts and ports mean nothing.
    pub stopped: bool,
}

/// Calls `work` for every item on up to `workers` threads until done or stopped.
fn pool<T: Sync>(workers: usize, items: &[T], stop: &StopFlag, work: impl Fn(&T) + Sync) {
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..workers.max(1).min(items.len()) {
            scope.spawn(|| {
                while !stop.is_set() {
                    match items.get(next.fetch_add(1, Ordering::Relaxed)) {
                        Some(item) => work(item),
                        None => break,
                    }
                }
            });
        }
    });
}

struct Progress<'a> {
    phase: Phase,
    done: AtomicUsize,
    total: usize,
    events: &'a Sender<ScanEvent>,
}

impl<'a> Progress<'a> {
    fn new(phase: Phase, total: usize, events: &'a Sender<ScanEvent>) -> Self {
        let _ = events.send(ScanEvent::Progress { phase, done: 0, total });
        Self { phase, done: AtomicUsize::new(0), total, events }
    }

    fn step(&self) {
        let done = self.done.fetch_add(1, Ordering::Relaxed) + 1;
        let event = ScanEvent::Progress { phase: self.phase, done, total: self.total };
        let _ = self.events.send(event);
    }
}

fn discover(
    ip: Ipv4Addr,
    gateway_mac: Option<Mac>,
    o: &ScanOptions,
    prober: &dyn Prober,
    stop: &StopFlag,
) -> Option<Host> {
    let on_link = prober.is_on_link(ip);
    let mac = if on_link { prober.arp(ip) } else { None };
    let proxied = mac.is_some() && mac == gateway_mac && o.gateway != Some(ip);
    if on_link && mac.is_none() {
        // Without an ARP answer nothing else can reach a host in our own subnet.
        return None;
    }
    let mac = mac.filter(|_| !proxied);
    let ping = (0..o.ping_attempts.max(1))
        .take_while(|_| !stop.is_set())
        .find_map(|_| prober.ping(ip, o.ping_timeout));
    let silent = mac.is_none() && ping.is_none();
    let tcp = if silent && o.tcp_fallback {
        FALLBACK_PORTS
            .into_iter()
            .take_while(|_| !stop.is_set())
            .find(|port| prober.connects(ip, *port, o.tcp_timeout))
    } else {
        None
    };
    (!silent || tcp.is_some()).then(|| Host {
        ip,
        mac,
        arp: mac.is_some(),
        ping,
        tcp,
        open_ports: vec![],
        names: Names::default(),
    })
}

/// Runs the whole scan on the calling thread and its workers. Events arrive while it runs; it is
/// fine when nobody listens.
pub fn run(
    o: &ScanOptions,
    prober: &dyn Prober,
    stop: &StopFlag,
    events: &Sender<ScanEvent>,
) -> ScanReport {
    let gateway_mac = o.gateway.filter(|g| prober.is_on_link(*g)).and_then(|g| prober.arp(g));
    let found = Mutex::new(BTreeMap::new());

    let progress = Progress::new(Phase::Discovery, o.targets.len(), events);
    pool(o.discovery_workers, &o.targets, stop, |ip| {
        if let Some(host) = discover(*ip, gateway_mac, o, prober, stop) {
            let _ = events.send(ScanEvent::Found(host.clone()));
            found.lock().unwrap().insert(*ip, host);
        }
        progress.step();
    });
    let online: Vec<Ipv4Addr> = found.lock().unwrap().keys().copied().collect();

    // Each host gets `per_host` lanes that try their ports one after the other, so no host ever
    // sees more connections at once.
    let lanes: Vec<(Ipv4Addr, usize)> = (0..o.per_host.max(1).min(o.ports.len()))
        .flat_map(|lane| online.iter().map(move |ip| (*ip, lane)))
        .collect();
    let progress = Progress::new(Phase::Ports, online.len() * o.ports.len(), events);
    pool(o.port_workers, &lanes, stop, |(ip, lane)| {
        for port in o.ports.iter().skip(*lane).step_by(o.per_host.max(1)) {
            if stop.is_set() {
                return;
            }
            if prober.connects(*ip, *port, o.tcp_timeout) {
                let _ = events.send(ScanEvent::PortOpen(*ip, *port));
                found.lock().unwrap().get_mut(ip).expect("host is online").open_ports.push(*port);
            }
            progress.step();
        }
    });

    let progress = Progress::new(Phase::Names, online.len(), events);
    pool(o.discovery_workers, &online, stop, |ip| {
        let names = prober.names(*ip, o.name_timeout);
        let _ = events.send(ScanEvent::Named(*ip, names.clone()));
        found.lock().unwrap().get_mut(ip).expect("host is online").names = names;
        progress.step();
    });

    let mut hosts: Vec<Host> = found.into_inner().unwrap().into_values().collect();
    for host in &mut hosts {
        host.open_ports.sort_unstable();
    }
    ScanReport { hosts, stopped: stop.is_set() }
}
```

`crates/bsip-core/src/lib.rs`:

```rust
//! The engine of BS IP Scanner. No user interface in here.

pub mod dns;
pub mod mac;
pub mod netbios;
pub mod oui;
pub mod probe;
pub mod scan;
pub mod target;
pub mod text;
```

- [x] **Step 5: Run the test**

Run: `cargo test -p bsip-core --test scan`
Expected: PASS, 7 tests.

- [x] **Step 6: Commit**

```powershell
git add crates
git commit -m "feat: scan for hosts, ports and names" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

---

### Task 5: Windows probes and the command-line trial

**Files:**
- Create: `crates/bsip-core/src/net.rs`, `crates/bsip-core/src/win.rs`, `crates/bsip-core/examples/scan.rs`
- Modify: `crates/bsip-core/src/lib.rs`
- Test: `crates/bsip-core/tests/net.rs`, `crates/bsip-core/tests/windows.rs`

**Interfaces:**
- Consumes: `probe::{Prober, PingReply, Names}` (Task 4), `dns` and `netbios` (Task 3), `scan::run` (Task 4), `oui::vendor` (Task 2), `target` (Task 1).
- Produces: `net::Adapter { name, ip, prefix, mac, gateway, dns }` with `is_on_link(Ipv4Addr) -> bool`; `win::adapters() -> io::Result<Vec<Adapter>>`; `win::WindowsProber::new() -> io::Result<Self>` with `adapters() -> &[Adapter]`, implements `Prober`.

- [x] **Step 1: Write the failing tests**

`crates/bsip-core/tests/net.rs`:

```rust
use bsip_core::net::Adapter;

#[test]
fn on_link_follows_the_prefix() {
    let mut adapter = Adapter {
        name: "Ethernet".into(),
        ip: "192.168.1.37".parse().unwrap(),
        prefix: 24,
        mac: None,
        gateway: None,
        dns: vec![],
    };
    assert!(adapter.is_on_link("192.168.1.254".parse().unwrap()));
    assert!(!adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 22;
    assert!(adapter.is_on_link("192.168.2.1".parse().unwrap()));
    adapter.prefix = 0;
    assert!(adapter.is_on_link("8.8.8.8".parse().unwrap()));
}
```

`crates/bsip-core/tests/windows.rs`:

```rust
//! Uses only this computer: the loopback address and the list of adapters.
#![cfg(windows)]

use bsip_core::probe::Prober;
use bsip_core::win::WindowsProber;
use std::net::{Ipv4Addr, TcpListener};
use std::time::{Duration, Instant};

const HERE: Ipv4Addr = Ipv4Addr::LOCALHOST;
const SECOND: Duration = Duration::from_secs(1);

#[test]
fn pings_the_loopback_address() {
    let reply = WindowsProber::new().unwrap().ping(HERE, SECOND).expect("an answer");
    assert!(reply.rtt_ms < 100 && reply.ttl > 0);
}

#[test]
fn tells_open_ports_from_closed_ones() {
    let prober = WindowsProber::new().unwrap();
    let listener = TcpListener::bind((HERE, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    assert!(prober.connects(HERE, port, SECOND));
    drop(listener);
    let start = Instant::now();
    assert!(!prober.connects(HERE, port, Duration::from_millis(300)));
    assert!(start.elapsed() < Duration::from_secs(1), "the time limit holds");
}

#[test]
fn adapters_make_sense() {
    for adapter in WindowsProber::new().unwrap().adapters() {
        assert!(!adapter.name.is_empty());
        assert!((1..=32).contains(&adapter.prefix));
        assert!(!adapter.ip.is_loopback());
        assert!(adapter.is_on_link(adapter.ip));
    }
}

#[test]
fn knows_its_own_mac_address() {
    let prober = WindowsProber::new().unwrap();
    for adapter in prober.adapters().iter().filter(|a| a.mac.is_some()) {
        assert_eq!(prober.arp(adapter.ip), adapter.mac);
    }
}
```

- [x] **Step 2: Run them and see them fail**

Run: `cargo test -p bsip-core --test net --test windows`
Expected: FAIL, `unresolved import bsip_core::net` and `bsip_core::win`.

- [x] **Step 3: Write `crates/bsip-core/src/net.rs`**

```rust
//! Network adapters of this computer.

use crate::mac::Mac;
use std::net::Ipv4Addr;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Adapter {
    pub name: String,
    pub ip: Ipv4Addr,
    pub prefix: u8,
    pub mac: Option<Mac>,
    pub gateway: Option<Ipv4Addr>,
    pub dns: Vec<Ipv4Addr>,
}

impl Adapter {
    /// True when `ip` is in the subnet of this adapter, so ARP can reach it.
    pub fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        let mask = u32::MAX.checked_shl(32 - u32::from(self.prefix)).unwrap_or(0);
        u32::from(ip) & mask == u32::from(self.ip) & mask
    }
}
```

- [x] **Step 4: Write `crates/bsip-core/src/win.rs`**

```rust
//! Questions to the network through the Windows API. Needs no administrator rights.

use crate::mac::Mac;
use crate::net::Adapter;
use crate::probe::{Names, PingReply, Prober};
use crate::{dns, netbios};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::io;
use std::net::{Ipv4Addr, SocketAddr, TcpStream, UdpSocket};
use std::ptr::{null, null_mut};
use std::time::Duration;
use windows_sys::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS, INVALID_HANDLE_VALUE};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho, SendARP,
    GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_MULTICAST, ICMP_ECHO_REPLY,
    IF_TYPE_SOFTWARE_LOOPBACK, IP_ADAPTER_ADDRESSES_LH, IP_OPTION_INFORMATION, IP_SUCCESS,
};
use windows_sys::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows_sys::Win32::Networking::WinSock::{AF_INET, SOCKADDR_IN, SOCKET_ADDRESS};

/// An address in the byte order Windows wants.
fn raw(ip: Ipv4Addr) -> u32 {
    u32::from_ne_bytes(ip.octets())
}

/// # Safety
/// `address` must come from `GetAdaptersAddresses` called with `AF_INET`.
unsafe fn ipv4(address: &SOCKET_ADDRESS) -> Option<Ipv4Addr> {
    let socket = address.lpSockaddr.cast::<SOCKADDR_IN>();
    if socket.is_null() || (*socket).sin_family != AF_INET {
        return None;
    }
    Some(Ipv4Addr::from((*socket).sin_addr.S_un.S_addr.to_ne_bytes()))
}

/// Connected IPv4 adapters, those with a gateway first.
pub fn adapters() -> io::Result<Vec<Adapter>> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST;
    let mut size = 16 * 1024u32;
    // u64 keeps the buffer aligned for the structures inside.
    let mut buffer: Vec<u64>;
    loop {
        buffer = vec![0; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast();
        // SAFETY: `first` points to `size` writable bytes.
        match unsafe { GetAdaptersAddresses(AF_INET.into(), flags, null(), first, &mut size) } {
            ERROR_SUCCESS => break,
            ERROR_BUFFER_OVERFLOW => continue,
            232 => return Ok(vec![]), // ERROR_NO_DATA: no adapter at all
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    let mut out = Vec::new();
    let mut next: *const IP_ADAPTER_ADDRESSES_LH = buffer.as_ptr().cast();
    // SAFETY: Windows filled the buffer with a list that ends in a null pointer, and the buffer
    // lives until the end of this function.
    unsafe {
        while let Some(a) = next.as_ref() {
            next = a.Next;
            if a.OperStatus != IfOperStatusUp || a.IfType == IF_TYPE_SOFTWARE_LOOPBACK {
                continue;
            }
            let name: Vec<u16> =
                (0..).map(|i| *a.FriendlyName.add(i)).take_while(|c| *c != 0).collect();
            let gateway = a.FirstGatewayAddress.as_ref().and_then(|g| ipv4(&g.Address));
            let mut dns = Vec::new();
            let mut server = a.FirstDnsServerAddress;
            while let Some(s) = server.as_ref() {
                dns.extend(ipv4(&s.Address));
                server = s.Next;
            }
            let mac = (a.PhysicalAddressLength == 6)
                .then(|| a.PhysicalAddress[..6].try_into().ok().and_then(Mac::from_device))
                .flatten();
            let mut unicast = a.FirstUnicastAddress;
            while let Some(u) = unicast.as_ref() {
                unicast = u.Next;
                if let Some(ip) = ipv4(&u.Address) {
                    out.push(Adapter {
                        name: String::from_utf16_lossy(&name),
                        ip,
                        prefix: u.OnLinkPrefixLength,
                        mac,
                        gateway,
                        dns: dns.clone(),
                    });
                }
            }
        }
    }
    out.sort_by_key(|a| a.gateway.is_none());
    Ok(out)
}

/// Sends `question` and returns the first datagram the same address sends back.
fn ask(to: SocketAddr, question: &[u8], timeout: Duration) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(to).ok()?;
    socket.set_read_timeout(Some(timeout)).ok()?;
    socket.send(question).ok()?;
    let mut reply = vec![0; 4096];
    let len = socket.recv(&mut reply).ok()?;
    reply.truncate(len);
    Some(reply)
}

fn random_id() -> u16 {
    RandomState::new().build_hasher().finish() as u16
}

pub struct WindowsProber {
    adapters: Vec<Adapter>,
}

impl WindowsProber {
    pub fn new() -> io::Result<Self> {
        Ok(Self { adapters: adapters()? })
    }

    pub fn adapters(&self) -> &[Adapter] {
        &self.adapters
    }
}

impl Prober for WindowsProber {
    fn is_on_link(&self, ip: Ipv4Addr) -> bool {
        self.adapters.iter().any(|a| a.is_on_link(ip))
    }

    fn arp(&self, ip: Ipv4Addr) -> Option<Mac> {
        if let Some(own) = self.adapters.iter().find(|a| a.ip == ip) {
            return own.mac;
        }
        let mut bytes = [0u8; 8];
        let mut len = bytes.len() as u32;
        // SAFETY: `bytes` has room for the `len` bytes announced.
        let code = unsafe { SendARP(raw(ip), 0, bytes.as_mut_ptr().cast(), &mut len) };
        if code != 0 || len != 6 {
            return None;
        }
        Mac::from_device(bytes[..6].try_into().ok()?)
    }

    fn ping(&self, ip: Ipv4Addr, timeout: Duration) -> Option<PingReply> {
        const DATA: [u8; 32] = *b"BS IP Scanner ping..............";
        let mut reply = [0u64; 32];
        let ms = timeout.as_millis().clamp(1, 60_000) as u32;
        let options = IP_OPTION_INFORMATION {
            Ttl: 128,
            Tos: 0,
            Flags: 0,
            OptionsSize: 0,
            OptionsData: null_mut(),
        };
        // SAFETY: the reply buffer holds one ICMP_ECHO_REPLY, the data and the 8 bytes Windows asks
        // for on top; it is aligned for the structure. The handle is closed on every path.
        unsafe {
            let handle = IcmpCreateFile();
            if handle == INVALID_HANDLE_VALUE {
                return None;
            }
            let size = std::mem::size_of_val(&reply) as u32;
            let count = IcmpSendEcho(
                handle, raw(ip), DATA.as_ptr().cast(), DATA.len() as u16, &options,
                reply.as_mut_ptr().cast(), size, ms,
            );
            IcmpCloseHandle(handle);
            let echo = &*reply.as_ptr().cast::<ICMP_ECHO_REPLY>();
            (count > 0 && echo.Status == IP_SUCCESS && echo.Address == raw(ip))
                .then_some(PingReply { rtt_ms: echo.RoundTripTime, ttl: echo.Options.Ttl })
        }
    }

    fn connects(&self, ip: Ipv4Addr, port: u16, timeout: Duration) -> bool {
        TcpStream::connect_timeout(&SocketAddr::from((ip, port)), timeout).is_ok()
    }

    fn names(&self, ip: Ipv4Addr, timeout: Duration) -> Names {
        let server = self.adapters.iter().find(|a| a.is_on_link(ip)).or(self.adapters.first());
        let server = server.and_then(|a| a.dns.first().copied());
        std::thread::scope(|scope| {
            let dns = scope.spawn(|| {
                let id = random_id();
                let reply = ask((server?, 53).into(), &dns::ptr_query(id, ip, false), timeout)?;
                dns::ptr_answer(&reply, id)
            });
            let mdns = scope.spawn(|| {
                let id = random_id();
                let reply = ask((ip, 5353).into(), &dns::ptr_query(id, ip, true), timeout)?;
                dns::ptr_answer(&reply, id)
            });
            let id = random_id();
            let status = ask((ip, 137).into(), &netbios::status_query(id), timeout)
                .and_then(|reply| netbios::status_answer(&reply, id));
            let (netbios, netbios_mac) = status.unwrap_or_default();
            Names {
                dns: dns.join().ok().flatten(),
                mdns: mdns.join().ok().flatten(),
                netbios,
                netbios_mac,
            }
        })
    }
}
```

`crates/bsip-core/src/lib.rs`:

```rust
//! The engine of BS IP Scanner. No user interface in here.

pub mod dns;
pub mod mac;
pub mod net;
pub mod netbios;
pub mod oui;
pub mod probe;
pub mod scan;
pub mod target;
pub mod text;
#[cfg(windows)]
pub mod win;
```

- [x] **Step 5: Write `crates/bsip-core/examples/scan.rs`**

```rust
//! Scans from the command line, to try the engine before there is an app:
//! `cargo run --release -p bsip-core --example scan -- 192.168.1.0/24 [ports]`
//! Only scan networks you are allowed to scan.

use bsip_core::scan::{run, ScanEvent, ScanOptions, StopFlag};
use bsip_core::win::WindowsProber;
use bsip_core::{oui, target};
use std::error::Error;
use std::sync::mpsc::channel;
use std::time::Instant;

fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let prober = WindowsProber::new()?;
    let Some(range) = args.next() else {
        for a in prober.adapters() {
            println!("{}: {}/{} gateway {:?} dns {:?}", a.name, a.ip, a.prefix, a.gateway, a.dns);
        }
        return Ok(());
    };
    let ports = match args.next() {
        Some(text) => target::parse_ports(&text)?,
        None => target::COMMON_PORTS.to_vec(),
    };
    let targets = target::parse_targets(&range, "")?;
    if let Some(ip) = targets.iter().find(|ip| !target::is_internal(**ip)) {
        return Err(format!("{ip} is on the internet; only internal networks are scanned").into());
    }
    let mut options = ScanOptions::new(targets, ports);
    options.gateway = prober.adapters().iter().find_map(|a| a.gateway);

    let start = Instant::now();
    let (tx, rx) = channel();
    let printer = std::thread::spawn(move || {
        for event in rx {
            if let ScanEvent::Progress { phase, done, total } = event {
                if done == total {
                    eprintln!("{:>5.1} s  {phase:?} {done}/{total}", start.elapsed().as_secs_f32());
                }
            }
        }
    });
    let report = run(&options, &prober, &StopFlag::default(), &tx);
    drop(tx);
    printer.join().expect("printer thread");

    for h in &report.hosts {
        let mac = h.mac.or(h.names.netbios_mac);
        println!(
            "{:<15} {:<17} {:<28.28} {:<24.24} {:?}",
            h.ip.to_string(),
            mac.map(|m| m.to_string()).unwrap_or_default(),
            mac.and_then(oui::vendor).unwrap_or_default(),
            h.names.best().unwrap_or_default(),
            h.open_ports,
        );
    }
    println!("{} hosts in {:.1} s", report.hosts.len(), start.elapsed().as_secs_f32());
    Ok(())
}
```

- [x] **Step 6: Run all tests and clippy**

Run: `cargo test --workspace`
Expected: PASS, 31 tests in six files.

Run: `cargo clippy --workspace --all-targets -- -D warnings`
Expected: no warnings.

- [x] **Step 7: Try it on this computer only**

Run: `cargo run --release -p bsip-core --example scan -- 127.0.0.1`
Expected: three progress lines, then one host `127.0.0.1` with the ports open on this PC (135 and 445 in the prototype), in about 3 seconds.

- [x] **Step 8: Commit**

```powershell
git add crates
git commit -m "feat: probe the network through the Windows API" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

---

### Task 6: Check on the owner's network

The automatic tests cannot show whether the engine agrees with real devices. This task needs the owner: **ask which range may be scanned, and wait for the answer.** Do not write addresses, names or MACs of real devices into the repository.

**Files:**
- Modify: `docs/lessons-learned.md`; `crates/bsip-core/src/win.rs` only if Step 3 fails.

**Interfaces:**
- Consumes: the example from Task 5.
- Produces: measured times and a decision on ARP for plan 2.

- [ ] **Step 1: Scan the allowed range twice**

Run: `cargo run --release -p bsip-core --example scan -- <range the owner gave>`
Expected: both runs list the same devices, apart from phones that sleep. With about 100 devices in a /24, addresses, ports and names are complete within 30 s.

- [ ] **Step 2: Compare with another IP scanner the owner trusts**

Every difference gets an explanation: device asleep, found by ARP only, firewall, or a fault to fix.

- [ ] **Step 3: Check that a device that left is offline**

The owner unplugs one device from the LAN. Scan again within 30 s.
Expected: the device is missing. If it is still listed without a ping time, Windows answered ARP from its cache. Then replace the body of `arp` in `win.rs`, after the check for the own address, with a call that always asks the network:

```rust
        // SAFETY: a zeroed row is valid, and the call only writes into it. The flush makes Windows
        // ask the network instead of its cache.
        unsafe {
            let mut row: MIB_IPNET_ROW2 = std::mem::zeroed();
            row.Address.Ipv4.sin_family = AF_INET;
            row.Address.Ipv4.sin_addr.S_un.S_addr = raw(ip);
            let mut index = 0;
            if GetBestInterface(raw(ip), &mut index) != 0 {
                return None;
            }
            row.InterfaceIndex = index;
            if ResolveIpNetEntry2(&mut row, null()) != 0 || row.PhysicalAddressLength != 6 {
                return None;
            }
            Mac::from_device(row.PhysicalAddress[..6].try_into().ok()?)
        }
```

Import `GetBestInterface`, `ResolveIpNetEntry2` and `MIB_IPNET_ROW2` from `IpHelper` and remove `SendARP`. Then run `cargo test --workspace` and Steps 1 and 3 again.

- [ ] **Step 4: Record and commit**

Add to `docs/lessons-learned.md`: the times, the number of devices, which ARP call is used and why, and every fault found. No real addresses.

```powershell
git add docs crates
git commit -m "docs: record the check on a real network" -m "Co-Authored-By: Claude Opus 5.6 <noreply@anthropic.com>"
```

- [ ] **Step 5: Merge into `develop`**

```powershell
cargo test --workspace
git switch develop
git merge --no-ff feature/scan-engine -m "Merge the scan engine into develop"
```

Then write plan 2.

## What this plan leaves to later plans

- Limits are not checked against their allowed ranges here; the Settings screen does that (plan 2).
- The confirmation for public addresses is a dialog of the app (plan 2). The example simply refuses them.
- Identity rules, findings, database and export (plans 2 and 4); identification (plan 3).
- Adapter loss during a scan and the counter of unexpected errors belong to the app's scan job (plan 2).
