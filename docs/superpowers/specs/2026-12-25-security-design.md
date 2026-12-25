# Phase 4: security

Approved by the owner on 2026-12-25 as Figma frames 102 to 118.

## 1. What it does

The app asks the open services of the devices of a site what they are, says which of them are a danger and
how to repair it, and keeps the result. It reads what a service tells everybody. Repairing is up to the user.

**Rules**

1. No login and no password is ever tried, so default passwords are not found. No weakness is tried out.
2. "Critical" is only: a weakness that is being used in real attacks and whose version fits, or a service
   that controls a device or its data and says itself that it wants no password.
3. Weaknesses are looked up on this computer, in a signed file from the page of releases. Nothing about the
   network leaves the computer.
4. Only while the gateway says that the computer is at the site, and after the user has confirmed that the
   owner of the network allows it. The checks by schedule are off at first. After sleep, the service looks at
   the gateway again before it asks anything.
5. No score for the whole network. That belongs to phase 5.

Nothing is sent to port 9100 and its neighbours (`identify::is_silent`), as everywhere.

## 2. Parts

- `bsip-core::security`: `talk` (one conversation per protocol, over anything that reads and writes), `tls`
  (hello and answer), `cert` (X.509), `product` (name and version out of an answer), `known` (the file of
  weaknesses, comparing versions), `judge` (what is a danger). No network, no clock, no database.
- `bsip-core::win::inspect`: connects and holds the conversations.
- `bsip-core::store::security`, schema 7.
- `bsip-app`: `checking.rs` (runs a check for the window and the service), `flaws.rs` (loads and fetches the
  file), `screens/security/`.

## 3. What is asked

| Port | Question | Read |
|---|---|---|
| 21, 25, 110, 143, 3306 | none, they speak first | greeting |
| 22 | none | version line; `1.` in it means the old SSH 1 |
| 23 | every option is refused, as a terminal without abilities does | greeting |
| 80, 443, 8080 and other web ports | `GET /`, no cookies, no login | `Server`, title, where it leads |
| TLS | up to four hellos: up to 1.2, 1.3, only 1.0, only 1.1 | version, certificate |
| 445 | the first message of SMB 1, and that of SMB 2 | is SMB 1 on, are signatures demanded |
| 3389 | the first message, once only with TLS | is the user checked first (NLA) |
| 5900, 5901 | the version, then the list of ways to log in | is "none" in the list |
| 554 | `OPTIONS` | `Server` |
| 6379 | `PING` | an answer without a password |

Mail over TLS (465, 993, 995) gets the hello first and is listened to afterwards. Ports whose name says
enough are named by their number and not asked: 53, 111, 135, 139, 1433, 1521, 2049, 5432, 27017.

When no open port of the site is known yet, the common ports are asked; a check that asked nothing would look
like safety. A check of some devices only ("check again") is not kept as a check of the site.

An open port that is not in the table is listened to; if it is silent, it gets a `GET /`, and then a hello of
TLS. Printers, cameras, IP phones, smart home devices and devices nobody knows get one connection at a time
("gentle"), and their unknown ports are only listened to. A device that stops answering is left alone and
named on the screen.

A server that knows only TLS 1.3 sends its certificate encrypted; then the certificate is unknown.

## 4. What is a danger

Critical: `exploited`, `no_password`. Warning: `telnet`, `ftp`, `smb1`, `flaw`, `certificate` (expired, or
within 30 days), `old_tls` (1.0 or 1.1 accepted), `weak_key` (RSA below 2,048 bits), `plain_page` (a device
that is managed over the web and has no HTTPS), `ssh1`, `no_nla`. Suggestion: `rdp`, `unsigned` (SMB),
`database`, `vnc` (open, with a password). A certificate that a device signed itself is no danger by itself.

The user can accept a danger of a device until a day, with a reason. What was not there at that time, such as
another weakness, is shown all the same. The list of accepted dangers opens from the totals. When the day comes the danger is back, with a finding.

## 5. The file of weaknesses

`scripts/make-flaws.ps1` builds it from the yearly files of the NVD and the list of known exploited
vulnerabilities of CISA. Only products that the app can recognise are in it. It is a text, one line per
weakness and range of versions (`known.rs`), compressed behind five lines: `data`, the day, the size, the
hash, and the signature of these four. The same five lines lie beside it as a small file, `BSIPFlaws.txt`. The text
begins with the word `data`, so it can never pass as a new version of the app. It lies in the release with
the tag `data`, a pre-release, so that it is never the latest version.

Left out: weaknesses that need access to the device itself (unless they are used in attacks), those that
nobody has rated yet, those that need a certain system below the program, and versions that the NVD does not
name. What Hikvision counts by the day of the build is written in the script. The NVD's files come from
nvd.nist.gov, the list of CISA from its own page on GitHub, because cisa.gov refuses scripts.

The app asks once a week. An older file than the one on the disk is refused.

How well a weakness fits: "version" when the version lies in the range; "maybe repaired" for Ubuntu, Debian,
Red Hat and their relatives, which repair without a new number; "version unknown" when only the model is
known. The last two are never critical.

## 6. What is kept

Schema 7: `safety` (each check), `checked` (when each device was asked), `answer` (what every port told last),
`certificate`, `danger` (since when, and when it was gone), `accepted`, `danger_note` (what the user wrote
about a danger; never in the report, which customers read), and in `monitor` whether and when the service
checks.
The setting `safety_since_<site>` says from when on new dangers are news. A device that did not answer keeps what it told before.

New findings: exploited weakness, a new risky port, a certificate that ends, an accepted danger whose day has
come. The first check of a site gives none of them but the first.

## 7. Tests

Conversations with made-up answers, damaged ones and endless ones; real TCP on 127.0.0.1; certificates made
once with invented names. No test asks GitHub, the NVD or a device.
