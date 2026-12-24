# BS IP Scanner: overall design and phase 1 specification

Date: 2026-12-24. Status: **approved by the owner on 2026-12-24**; so were the
screens in Figma. Plans: `docs/superpowers/plans/`.

## 1. Purpose

BS IP Scanner is a Windows desktop program for the person who runs one or more internal networks. It
scans addresses like the usual IP scanners, remembers every device, says which ones are known and
which are strangers, and later reviews VLANs, security and the network design itself.

It only detects and reports. It never exploits a weakness, changes a network device or cuts a device
off. It is meant for networks the user is allowed to scan.

## 2. Roadmap

Each phase ends in a usable release and gets its own specification. Phase 1b was added by the owner on
2026-12-24. Its place right after phase 1 is a proposal: it depends on nothing but sites, and phase 3
can reuse its encryption.

| Phase | Content |
|---|---|
| **1. Scan and recognise** (this document) | Sites, address and port scan, automatic identification (type, vendor, model, operating system), known/unknown devices, comparison of scans, ping, traceroute, export |
| **1b. Customer profiles** (section 16) | What was installed for each customer: configuration, addresses, accounts, contacts, internet provider. Encrypted, opened with a master password |
| 2. Monitor | Optional Windows service that the user can switch on and off, schedules, alerts, connection history |
| 3. VLANs and map | SNMP v2c/v3 read-only, model, serial and firmware of switches and routers, switch port of each device, review of every VLAN, topology map |
| 4. Security | Service versions, risky ports, old protocols, TLS certificates, CVE candidates |
| 5. Deep diagnosis and design review | MTR, rogue DHCP, throughput, scored report with recommendations |

## 3. Technology

The stack follows Smart Rename Studio, so its lessons and build setup carry over.

| Decision | Reason |
|---|---|
| Rust 1.100, `x86_64-pc-windows-gnu` | Already installed. Needs only `dlltool` and `as` from `D:\DevTools\binutils`; no gcc on PATH (L-02) |
| egui/eframe 0.31 (glow), `egui_extras` | Same look and widgets as Smart Rename Studio; virtualised tables |
| `windows-sys` | ICMP, ARP and adapter calls that need neither administrator rights nor Npcap |
| SQLite through `winsqlite3.dll` | Part of Windows, so no C compiler is needed |
| Threads and channels, no async runtime | Same model as the existing app; enough for the limits in 5.3 |
| WinHTTP (part of Windows) | HTTP and HTTPS to device web pages; Rust TLS libraries would need a C compiler |
| `quick-xml` | UPnP and WS-Discovery replies, pure Rust |
| `rust_xlsxwriter` | Excel export in pure Rust; the app writes CSV itself |
| `rfd` | The save dialog of Windows |

**Rule for dependencies:** no crate that compiles C or C++ code, because this machine cannot build it.

**SQLite, checked on 2026-12-24:** a small program built with this toolchain linked
`winsqlite3.dll` (3.53.4 here), opened a database in WAL mode and wrote to it. `rusqlite`
0.32 and 0.44 have no feature for this DLL, but 0.32 works with an import library that `dlltool` makes
from the DLL's export list (`SQLITE3_LIB_DIR` points to it). Tested with WAL mode and 500 rows.

Older Windows versions ship an older SQLite. SQL therefore uses nothing newer than SQLite 3.24 (no
`STRICT`, no `RETURNING`), and the app checks the version at start and explains the problem if it is
too old.

## 4. Structure

```
crates/
  bsip-core/   engine, no UI: targets, probes, scan, identity, findings, diff, store, export
  bsip-app/    egui app: screens, theme, background jobs
```

Phase 2 added the background service. It is the same exe with `--service`, not a crate of its own, and
shares the database with the window; a lease in the database keeps two scans from running at once. See
`2026-12-24-monitoring-design.md`.

| `bsip-core` module | Does | Depends on |
|---|---|---|
| `target` | Parses `192.168.1.0/24`, `10.0.0.5-90`, single addresses, lists and exclusions | nothing |
| `net` | Adapters, gateway, on-link check | Windows API |
| `probe` | `Prober` trait: ping, ARP, TCP connect, names. One Windows and one fake implementation | `net` |
| `scan` | Runs a scan, emits `ScanEvent`s, can be stopped | `target`, `probe` |
| `oui` | Vendor from MAC, randomised-MAC check | embedded table |
| `fingerprint` | Asks a host what it is; one file per protocol; returns raw facts | `net` |
| `classify` | Turns facts into type, vendor, model and OS with a confidence; rules are an embedded data file | nothing |
| `identity` | Matches a scanned host to a known device | nothing |
| `findings` | Turns a finished scan into findings | `identity` |
| `diff` | Compares two scans | nothing |
| `store` | All SQL, migrations, one writer thread | SQLite |
| `export` | Excel and CSV | nothing |
| `diag` | Continuous ping, traceroute | `probe` |

Flow: the app starts `scan` on a background thread → events go to `store` and, through a channel, to
the UI → at the end `identity` and `findings` run and the result is saved. The UI thread never does
network, disk or database work.

## 5. Scanning

### 5.1 Steps

1. **Discovery.** ICMP echo (`IcmpSendEcho`, 2 attempts, 1 s) for every address, plus ARP for
   on-link addresses, 2 attempts of about 3 s. ARP finds devices that ignore ping.
2. **Fallback for silent hosts outside the subnet** (option, off by default): TCP connect to 80, 443,
   445, 22 and 3389.
3. **Ports.** TCP connect to the chosen ports, on hosts found online only.
4. **Names.** Reverse DNS, NetBIOS node status (UDP 137), unicast mDNS. All are kept; the first
   available in that order is displayed, and a name typed by the user always wins. Names of internal
   addresses are never asked from a public DNS server.
5. **Vendor** from the MAC prefix.
6. **Identification** (section 6), which fills the table last.

A host is online if any probe got an answer. The evidence (ping, ARP, TCP) is stored and shown.

### 5.2 Port profiles

- **None**: discovery only.
- **Common** (default): 21, 22, 23, 25, 53, 80, 110, 135, 139, 143, 443, 445, 554, 631, 1433, 3306, 3389,
  5432, 5900, 8000, 8080, 8443, 9100.
- **Custom**: list or ranges typed by the user.

Only open ports are reported. Closed and filtered cannot be told apart reliably with a short timeout.

### 5.3 Limits

| Limit | Default | Range |
|---|---|---|
| Discovery workers | 256 | 1–256 |
| Port workers | 256 | 1–512 |
| Simultaneous connections to one host | 8 | 1–32 |
| TCP timeout | 500 ms | 100–5,000 ms |
| Addresses per scan | up to 65,536 | fixed |

- A **Gentle** switch uses 16 workers and 2 connections per host, for old or fragile equipment.
- Public address ranges need a confirmation that the user is allowed to scan them.
- Only IPv4 in phase 1.

### 5.4 Known limits, shown in the app

- MAC addresses are visible only in the subnet the PC is in. Other subnets show "MAC not available",
  except where NetBIOS reports one; that source is labelled.
- Windows may answer an ARP call from its cache, so a device that just left could look online. The
  choice between `SendARP` and `ResolveIpNetEntry2` is made by a test: a device that was unplugged
  must be offline in the next scan.

## 6. Identifying devices

### 6.1 Result

For every device the app tries to fill **type, vendor, model, operating system**, and serial or
firmware when the device announces them. Each value carries its source and a confidence:

| Confidence | Meaning | Example |
|---|---|---|
| **Confirmed** | The device states it in a field made for that purpose | ONVIF says camera, model DS-2CD… |
| **Likely** | A product name was recognised in a page title, banner or host name | Web page title "RouterOS" |
| **Guess** | Concluded from vendor, open ports and TTL | Printer vendor and port 9100 open |

Types: router, switch, access point, firewall, computer, server, phone or tablet, printer, camera or
recorder, NAS, TV or media player, IP phone, smart-home device, virtual machine, other, unknown.

- A value typed by the user always wins and is never overwritten by a scan.
- For each field the highest confidence wins. If two sources of equal confidence disagree, both are
  shown and the confidence drops one level.
- Without evidence the type stays "unknown". The app does not invent an answer.

### 6.2 Sources

None of them needs a password.

| Source | Request | Usually gives |
|---|---|---|
| mDNS | Service list and `_device-info` | Type and model of printers, Apple devices, TVs, speakers, NAS |
| SSDP/UPnP | M-SEARCH, then the description XML | Vendor, model, sometimes serial; routers, TVs, NAS |
| WS-Discovery | Probe | Cameras (ONVIF name and hardware), printers, Windows PCs |
| SMB2 | Negotiate and the first NTLM reply; no login is completed | Windows version and build, computer name, domain |
| IPP (631) | Get-Printer-Attributes | Printer model |
| HTTP/HTTPS | `GET /` on open web ports | Title and `Server` header |
| SSH | First line sent by the server | Product, OS family |
| MAC, names, ports, TTL | Already collected | Guesses |

- Windows build numbers do not always separate editions. The app then shows both possibilities, for
  example "Windows 11 or Server 2025 (build 26100)". Samba is recognised and not reported as Windows.
- mDNS, SSDP and WS-Discovery normally do not cross routers, so devices in other subnets give less.
  The app says so instead of showing an unexplained blank.

### 6.3 Safety

- Only requests that read. No login attempts, no default passwords. **Nothing is ever sent to port
  9100**, because printers print what they receive there.
- WinHTTP must not log on automatically, so the user's Windows credentials never reach a device.
  Certificate errors are ignored, because the page is only read for its title.
- At most 64 KB per reply and 3 s per request. Redirects and UPnP description addresses are followed
  only when they point to the same IP.
- Multicast replies from addresses outside the scan, or excluded from it, are ignored.
- Identification obeys the connection limits and the Gentle switch, and can be switched off.

### 6.4 When it runs

After the port step, for online devices that have no result yet, whose result is older than 7 days,
or whose open ports or names changed. "Identify again" forces it for the selected devices.

### 6.5 Rules

Recognition rules are a data file in the repository, so a new product needs no code change. First
coverage: Cisco, Aruba, MikroTik, Ubiquiti, TP-Link, Ruijie, DrayTek, Fortinet, Hikvision, Dahua,
Synology, QNAP, HP, Canon, Brother, Epson, Windows, Linux, Apple and the common virtual machines.
Every rule has a test with a sample reply, either recorded from a real device or taken from the
vendor's documentation; the sample says which.

## 7. Sites

Different sites may use the same addresses, so all data belongs to exactly one site.

A site has a name, notes, scan ranges with exclusions, a list of VLANs (number, name, subnet,
purpose) and a fingerprint: the IP and MAC of its gateway.

- At start the app suggests the site whose gateway matches.
- Redundant routers (VRRP, HSRP, GLBP) use standard MACs that other networks have as well. Such a MAC
  never confirms a site; the app then asks as if the fingerprint were unknown.
- If the selected site has a fingerprint that does not match the current gateway, the app asks before
  scanning. This keeps the devices of one customer out of another customer's list.
- In phase 1 the VLAN of a device is **derived from its subnet** and labelled so. Real VLAN data
  comes with SNMP in phase 3.

## 8. Devices

### 8.1 Identity

1. A known MAC means the same device, whatever its IP is.
2. Without a MAC, the host is taken for the device that had its IP last, and is marked **identity
   uncertain**. If that device was seen under its own MAC in the same scan, the host is a new device.
3. If such a device later shows a MAC, the app links the two records when that MAC is new; if the MAC
   already belongs to another device, that device wins and the uncertain record is kept as history.
4. If several addresses answer with the gateway's MAC (proxy ARP), that MAC is ignored for all of them
   except the gateway itself.
5. A locally administered MAC is marked **randomised MAC**: probably a phone or laptop that may
   appear as a new device again. Known prefixes of virtual machines and containers (for example
   `52:54:00`) are excluded from this mark.

### 8.2 State

| State | Meaning |
|---|---|
| **Unknown** | Default for every new device |
| **Approved** | The user knows it |
| **Not allowed** | The user does not want it here; it is highlighted whenever it is online. The app does not block it |

The user can also record a display name, owner, location, notes, corrections to the identified values, allowed VLANs and a
fixed IP. After the first scan of a site, many devices can be selected and approved at once.

### 8.3 Findings

| Finding | Severity |
|---|---|
| Device marked *not allowed* is online | High |
| The gateway's IP answers with another MAC | High |
| New unknown device | Warning |
| Approved device outside its allowed VLANs | Warning |
| Another MAC on an address that is some device's fixed IP | Warning |
| Another MAC on any other address | Information (normal with DHCP) |

A finding stays open until the user marks it as handled. The same finding for the same device does
not appear twice while it is open. Approving or refusing a device also handles its finding "new unknown
device"; a device that is no longer *not allowed* loses that finding too.

## 9. Comparing scans

The user picks two scans of one site; the default is the last two complete ones. The result lists
new, missing, changed IP, changed name, opened ports and closed ports.

- "Missing" covers only addresses that both scans covered.
- Port changes cover only ports that both scans tested.
- Stopped scans can be viewed but are never the default and never report missing devices.

## 10. Tools

- **Ping**: continuous, several targets, chart, with minimum, average, maximum, loss and jitter.
- **Traceroute**: ICMP with rising TTL, up to 30 hops, 3 probes per hop, names of the hops.
- **From a device**: open in browser, Remote Desktop, SSH, shared folder, copy, Wake-on-LAN.

External programs get only the IP address the app itself validated, never a name received from the
network.

## 11. Screens

The look, theme, title bar and controls come from Smart Rename Studio (copied, not shared). All text
goes through `tr(vi, en)`. Default window 1440×900, minimum 1100×680.

Design file: https://www.figma.com/design/B7XStCKiD2H4C2S8vwptKA (section `Màn hình`, 10 frames;
section `Thành phần`, shared components and colours for light and dark). The sketch below is only an
overview; where they differ, Figma wins.

The Scan screen also has an **address map**, approved with the drawings. One cell per address shows approved, unknown, not allowed, known but offline, and free addresses.

```
┌───────────────┬──────────────────────────────────────────────┬──────────────────┐
│ BS IP Scanner │ Site: Head office ▾   192.168.1.0/24   [Scan] │                  │
│               ├──────────────────────────────────────────────┤  Selected device │
│ WORK          │ Online 87 · Unknown 3 · Not allowed 0 · 12 s  │  Name, state     │
│ ▸ Scan        │ [All] [Unknown] [Findings]        Search…     │  Type, model, OS │
│   Devices     │ ┌──┬────────────┬────────┬────────┬────────┐ │  Names, evidence │
│   Changes     │ │● │ IP         │ Name   │ Type   │ State  │ │  VLAN            │
│   Tools       │ │● │ 192.168.1.1│ router │ …      │Approved│ │  Open ports      │
│ MANAGE        │ │● │ …          │        │        │Unknown │ │  First/last seen │
│   Sites       │ └──┴────────────┴────────┴────────┴────────┘ │                  │
│   Settings    ├──────────────────────────────────────────────┤ [Approve]        │
│               │ ▓▓▓▓▓░░ 64%   Stop                 [Export]   │ [Ping] [Open ▾]  │
└───────────────┴──────────────────────────────────────────────┴──────────────────┘
```

| Screen | Content |
|---|---|
| Scan | Table filling live while the scan runs, filters, details |
| Devices | Every device ever seen in the site, online or not; bulk approve, edit |
| Changes | Open findings; comparison of two scans |
| Tools | Ping and traceroute |
| Sites | Sites, ranges, VLANs, gateway fingerprint |
| Settings | Language, theme, limits, port profile, retention, data folder |

State is always shown by colour **and** text.

## 12. Data

- `%LOCALAPPDATA%\BS IP Scanner\bs-ip-scanner.db`, WAL mode. `BSIP_DATA_DIR` overrides the folder for tests.
- Tables: `site`, `site_range`, `vlan`, `device`, `device_address`, `device_fact`, `scan`, `scan_host`, `scan_port`,
  `finding`, `setting`.
- `PRAGMA user_version` holds the schema version. The file is copied before every migration.
- Results are written in batches during the scan. A scan found *running* at the next start is marked
  *interrupted* and treated like a stopped one; the devices it found are kept.
- Scans older than 365 days are removed (adjustable, can be off). Devices and open findings are kept.
- Phase 1 stores no passwords. They come with customer profiles (phase 1b) and SNMP (phase 3).
- `device_clue` (added with identification) holds what each device said, with its source; the device holds the time. Type, maker,
  model and confidence are concluded from it when the data is read. Values typed by the user, and a type the user chose (`device.kind`), are stored apart from it, so a scan cannot overwrite them.
- No telemetry. The app contacts only the addresses the user scans or tests, the local multicast
  groups of mDNS, SSDP and WS-Discovery, and the DNS server configured in Windows.

Export: the current table with its filters, as `.xlsx` or CSV (UTF-8 with BOM). Names come from the
network and may be hostile, so Excel cells are written as text, and CSV values starting with `=`, `+`,
`-` or `@` are prefixed with an apostrophe.

## 13. Errors

| Situation | Behaviour |
|---|---|
| No network adapter, or the adapter goes away during a scan | Scan stops, partial result kept, clear message |
| One probe fails | Counts as no answer; unexpected error codes go to the log and a counter on the scan |
| Malformed reply | Parsers check every length, never panic, limit names to 255 characters and strip control characters |
| Database cannot be opened or is full | Message with the path; the scan continues in memory and can be exported |
| Database written by a newer version | The app refuses to open it and changes nothing |

## 14. Tests and acceptance

- **Unit tests**: target parsing, identity rules, findings, diff, vendor lookup, classification rules, export escaping,
  packet parsers with recorded and damaged packets.
- **Engine tests** with the fake `Prober`: limits respected, stop works, events complete, proxy ARP.
- **Safety tests**: nothing is sent to port 9100; redirects and description addresses that point to
  another IP are refused; oversized replies are cut.
- **Store tests**: migrations, interrupted scan, newer schema.
- **Windows tests**: ping and TCP on the loopback address.
- **UI**: scripted run with screenshots, as in Smart Rename Studio.
- `cargo clippy --workspace --all-targets -- -D warnings` is clean.

Phase 1 is done when:

1. On a wired LAN, a /24 with about 100 devices shows addresses, names and common ports within 30 s,
   and identification ends within 60 s of the start, without administrator rights.
2. Stop takes effect within 4 s.
3. The table scrolls smoothly with 5,000 devices.
4. On a real network, the online list agrees with another IP scanner; every difference is explained.
5. A new device appears as unknown, and after approval no longer does.
6. The same address range at two sites never mixes.
7. On the owner's network, every **Confirmed** type is correct. Wrong **Likely** results and devices
   left unknown are listed and reviewed with the owner before the release.
8. The release is one exe that runs on a clean Windows 10 or 11.

## 15. Not in phase 1

Service, schedules, notifications, SNMP, real VLAN data, map, service versions for security checks, hardware and
software inventory inside PCs (WMI, needs an administrator account), CVE, IPv6, UDP port
scan, detection of two devices on one IP at the same moment, installer, command line.

## 16. Customer profiles (phase 1b): requirements

Not part of phase 1. This records what the owner asked for on 2026-12-24 and the first decisions. The
specification is `2026-12-24-customer-profiles-design.md`; where the two differ, that one counts.

**Problem.** The owner installs networks for different customers. Afterwards the customers do not
remember addresses, accounts and settings, and ask the installer. A profile keeps them ready.

### 16.1 Content

One customer can have several sites; each site has one profile.

| Group | Fields |
|---|---|
| Customer and contacts | Customer name, address, contact persons with role, phone and e-mail |
| Installation | Date, who installed it, warranty end, handover notes |
| Internet provider | Provider, contract number, plan, support phone, connection type, PPPoE account, static addresses, VLAN number |
| Devices | Link to a scanned device, or typed in: type, model, serial, location, management address, user name, password |
| Network settings | VLANs, DHCP ranges, Wi-Fi names and passwords, port forwarding, dynamic DNS, remote access |
| Files | Configuration backups, photos, wiring plans |
| History | When a value changed, with earlier passwords kept |

### 16.2 Protection

- **The whole profile is encrypted**, including contacts, provider and files, not only the passwords.
  Site names, scan ranges and scan results stay in the normal database, so scanning works while
  profiles are locked.
- A random data key encrypts the profiles. That key is stored only in wrapped form: once with a key
  derived from the master password (Argon2id), once with the recovery key. All of it in pure Rust.
- The master password is never stored. **Without it and without the recovery key the data is lost**;
  the app says so before the first profile is created and offers the recovery key for printing.
- Profiles lock after 5 minutes without use (adjustable) and when Windows is locked.
- Passwords are hidden until the user asks to see them. A copied password is removed from the clipboard
  after 30 seconds and kept out of the Windows clipboard history. Secrets never go to logs or to the
  normal Excel export.
- Limit, stated in the app: malware on a PC where the profiles are unlocked can still read them.

### 16.3 Use

- Search across all customers, open a profile from its site or from a scanned device.
- Encrypted backup file for another PC.
- Handover sheet for the customer. It asks for the master password again, and the user chooses whether
  passwords are printed.
- The app does not log in to devices with the stored accounts in this phase.

**Open point for phases 2 and 3:** the background service must work while profiles are locked, so it
cannot read SNMP credentials from them. Those need their own storage, decided in the phase 3
specification.
