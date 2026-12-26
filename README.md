# BS IP Scanner

A network scanner for Windows, made for people who look after the networks of several customers.
It finds every device, says what it is, draws how everything is connected, watches it, and tells
what should be better. It only looks: it never logs in anywhere to try passwords, never attacks and
never changes a device.

The app speaks Vietnamese and English.

![The map of a network, drawn from what the switches tell](docs/images/map.png)

*All names, addresses and numbers in the pictures are made up.*

## What it does

| | |
|---|---|
| **Scan** | Finds the devices of a network and tells maker, kind, model and system. Marks which ones are known, unknown or not allowed |
| **Infrastructure** | Reads switches over SNMP (2c and 3): ports, errors, VLANs. Draws the map, finds the port of a device, and shows VLANs that end halfway |
| **Security** | Open services, old encryption, certificates that end, versions with known weaknesses. Detects only |
| **Monitoring** | An optional service of Windows watches devices, gateway and internet, also when nobody is signed in. Notices in Windows and over Telegram |
| **Assessment** | 48 checks in six groups give a score and a list of what to do first |
| **Tools** | Ping, traceroute, the way watched over time, who hands out addresses, speed of the internet and between two computers |
| **Profiles** | Per customer: contacts, internet lines, logins, configuration files, encrypted with a master password |
| **Reports** | PDF and Excel, with or without names and addresses |

Every site has its own data, and nothing is asked in a network that is not the one of the site.

![The score of a network and what to do first](docs/images/assessment.png)

## Installing

Take `BSIPScanner.exe` from the [releases](https://github.com/tuannm711/BS-IP-Scanner/releases) and
start it on Windows 10 or 11 (64 bit). At the first start it offers to install itself: then it is in the
Start menu, and Windows lists it among the apps, where it can be removed. It also works without that,
straight from the file. Neither needs an administrator; Windows asks for one only when monitoring is
turned on or off.

Removing the app keeps the data, unless you tick that it goes as well.

The exe has no certificate of a paid authority, so SmartScreen may warn at the first start. Compare
its SHA-256 with the last line of `BSIPScanner.txt` of the same release:

```powershell
Get-FileHash .\BSIPScanner.exe
```

**Scan only networks whose owner allowed it.**

## Where the data is

- In `%LOCALAPPDATA%\BS IP Scanner`, and in `C:\ProgramData\BS IP Scanner` while monitoring is on.
- Profiles are encrypted (Argon2id and XChaCha20-Poly1305). Without the master password and without
  the recovery key nobody can open them, the author neither.
- The app has no account, no statistics and no advertising. It talks to the internet only for this:

| With | When |
|---|---|
| GitHub | Asks once a day for a new version and fetches it on a click. The list of known weaknesses is fetched on a click; after that the app asks once a week for a newer one. Both questions can be turned off |
| Cloudflare | Measures the speed, after the user has agreed |
| Telegram | Sends notices, when the user has set it up |
| The targets of the user | Ping, traceroute, and the address that monitoring uses to see whether the internet is there |

New versions are installed only when they are signed with the key of the author.

## Building

Needs Rust with the target `x86_64-pc-windows-gnu` and `dlltool` on the `PATH`.

```powershell
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
.\scripts\release.ps1
```

`crates/bsip-core` is the engine without a window, `crates/bsip-app` the window and the service.
The designs are in `docs/superpowers/specs`, what was learned in `docs/lessons-learned.md`, and what
still has to be checked on real networks in `docs/open-checks.md`.

## Licence

MIT, see `LICENSE`. `THIRD-PARTY.txt` has the licences of everything inside the exe; `scripts/make-licences.ps1` writes it.
