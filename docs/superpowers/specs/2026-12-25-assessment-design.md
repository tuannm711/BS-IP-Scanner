# Phase 5: deep measurements and the assessment of a network

Approved by the owner on 2026-12-25 as Figma frames 119 to 140, with Cloudflare for the speed of the internet.

## 1. What it does

Three new tools (the way over time, who hands out addresses, speed), and a screen "Assessment" that puts
everything the app knows about a site into a score of 100 with a list of what to do first.

**Rules**

1. The app measures and recommends. It changes nothing on any device.
2. "Who hands out addresses" sends only DISCOVER, with the MAC address of this computer, and never asks for an
   address. Servers therefore see a computer they know, and no address is reserved for a stranger.
3. DHCP, speed and assessments with new measurements only while the computer is at the site
   (`reading::may_ask`). The way over time works everywhere and is not kept in the database.
4. The speed of the internet needs a server outside. The user agrees once, after reading which server it is,
   what it sees and how much data it takes. The service measures it only when the user turns that on.
   Only random bytes are sent.
5. A computer waits for a measurement by another one only while the dialog is open: a code of six digits,
   for one use, five minutes, three wrong tries. What arrives is counted and thrown away.
6. What was not measured costs no points, and is named on the screen and in the report.
   A danger that the user accepted costs points all the same.
7. Automatic tests send nothing outside of 127.0.0.1.

## 2. Parts

- `bsip-core::route`: the numbers of every hop over time, and where the trouble starts. Pure.
- `bsip-core::dhcp`: DISCOVER and OFFER as bytes, and what the offers mean. Pure. `win::dhcp` sends and listens.
- `bsip-core::speed`: the talk between two computers over anything that reads and writes, and the sums.
  `win::speed`: sockets, and the server of Cloudflare through WinHTTP.
- `bsip-core::assess`: the 48 checks, the score, the gain of every repair. Pure. No texts for people.
- `bsip-core::store::assess`, schema 8.
- `bsip-app`: `rating.rs` (collects what the checks look at, and keeps the result), `searching.rs` (asking for
  servers, and what is new about them), `advice.rs` (all texts), `screens/assess/`, `screens/tools/`, and the
  parts of worker and service.

## 3. The way over time

The number of hops is found first, then every hop is asked once a second (a ping that ends there), each on a
thread of its own. The last 60 minutes are kept in memory. Loss of a hop matters only when it goes on to the
target: the first hop from which on every hop that answers loses at least half as much as the target, and the
target loses more than 1%. Hop 1 or a private address before the first public one: inside the network, else
outside. A hop that never answers is normal when a later one does.

## 4. Who hands out addresses

One DISCOVER from port 68 of every adapter that is at the site, repeated twice within ten seconds, with the
broadcast flag, so that answers reach every program that listens. Windows lets several programs use the port
(`SO_REUSEADDR`); it was tried on this computer without sending. When nobody answers although this computer got
its address by DHCP, the firewall is the likely reason, and the screen says so.

A server is right when the user said so, or when it is the gateway of the site, or when it is the only one and
offers the gateway of the site. Any other is a stranger. An offer whose gateway is not in the network of the
site is named, because computers that take it lose the network. Only the VLAN of this computer is seen.

The range is what the user typed (or the profile has); its use is the number of devices seen in it in the last
seven days. More than 80% is tight.

## 5. Speed

- **Internet**: `speed.cloudflare.com`, HTTPS, `GET /__down?bytes=` and `POST /__up`, six connections, ten
  seconds each way, the first two seconds do not count. Pings to the same server before and during it give the
  delay, its growth under load, and the loss.
- **Two computers**: TCP port 47908 on the waiting side. Every connection starts with a random number of
  the waiting side; the other one answers with SHA-256 of the number and the code. Then ten seconds in each
  direction over four connections. The way between them comes from the map.

The plan is read from the profile ("300 Mbps", "1 Gbps") while it is open, and kept with the measurement.

## 6. The assessment

Six groups: security 30, wiring and VLANs 20, stability 20, internet 10, addresses 10, documents 10. The checks
and their points are in `assess::Check`; the points of a group are a sum that a test verifies. A check gives a
share from 0 to 1, or it is not known, or the user said that it does not apply here (with a reason).

Points of a group = points of the group × what was reached / what was measured, rounded. A group of which nothing
was measured is left out, and the score is the sum of the others brought to 100. Levels: from 90 good, from 75
fairly good, from 60 medium, below poor. The gain of a repair is the difference of the score with this check
passed, at least 1.

Checks that need the open profile, and the speed, keep their last result for 90 days when they cannot be done now,
with the day on which it was measured.

Every check that is not passed is one recommendation: now (exploited weakness, service without password, strange
DHCP server, gateway or range in danger), planned, or when convenient; with the time it takes, why, the steps, and
what the app has seen.

## 7. What is kept (schema 8)

`assessment`, `outcome` (each check: points, numbers, devices), `left_out` (not applicable, with the reason),
`speed`, `line` (the plan, the range of addresses and the last search, one row for each site), `dhcp_server` (with
what it offers and whether the user allowed it), and columns of `monitor` for the three new schedules. How often
the service searches for servers can be chosen, from 10 minutes to a day.

Changes that belong to the whole site (strange DHCP server, range nearly full, internet slower than the plan, score
changed) are findings like all others; they hang on the device they are about, else on the gateway.

New notices: strange DHCP server (told at once), range nearly full, slow internet, new score.

## 8. Tests

Packets with every kind of damage; a made-up DHCP server and a made-up speed partner on 127.0.0.1; all 48 checks
with facts that pass and that fail, and their texts in both languages; the schedules of the service with a clock
that the test moves. No test asks Cloudflare or broadcasts.
By hand: a real network with a second DHCP server, a real line.
