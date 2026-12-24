# Phase 3: switches, VLANs and the network map

Approved by the owner on 2026-12-24 as Figma frames 76 to 94.

## 1. What it does

The app asks switches and routers over SNMP which ports, VLANs and neighbours they have. From that it
knows the port of every device, draws the map, and reviews every VLAN. Where there is no SNMP the user
records connections by hand.

**Rules.** Read only: the code can build GET, GETNEXT and GETBULK and no other request, so it cannot change
a device. Only the access that the user entered is used, and only for the devices the user chose for it;
nothing is guessed, also not "public". Nothing is asked while the gateway says that the computer is at
another site: a community string must not travel through a foreign network.

## 2. Parts

- `bsip-core::snmp`: the packets (`ber`, `packet`), the security of version 3 (`usm`), and `Session`, which
  asks through a `Wire`. The real wire is UDP; tests bring their own. No clock, no database.
- `bsip-core::win::crypt`: hashes, HMAC, AES and the check of a signature by Windows itself (CNG), so no new
  package is needed.
- `bsip-core::infra`: `read` asks one device and gives a `Reading`; `map` puts the readings of a site
  together; `review` finds what is wrong with the VLANs; `change` compares two readings.
- `bsip-app`: `infra.rs` (what the screens show), `reading.rs` (runs the questions for the window and the
  service), `screens/infra/`.

### SNMP

Version 2c, and version 3 with a user: no protection, authentication only, or both. SHA-1, SHA-256, SHA-512
and MD5; AES-128. DES is left out: it is broken, and every device that knows only DES can still be read
without encryption. Version 3 learns the engine id, boots and time first, repeats once after "not in time
window", and accepts only answers whose signature, engine and request number fit.

One question at a time per device, up to 20 values in one answer; two seconds of waiting, two repeats, at
most 90 seconds and 50,000 values per device. A table that does not go forward ends.

### What is read

| What | From |
|---|---|
| name, place, contact, uptime, description | SNMPv2-MIB `system` |
| maker, model, serial number, firmware | ENTITY-MIB, else the description and the number of the maker |
| ports: name, text, state, speed, errors | IF-MIB `ifTable` and `ifXTable` |
| the fastest speed of a port | MAU-MIB, else its name (`gi`, `te`) |
| which device is behind a port | Q-BRIDGE-MIB `dot1qTpFdbTable`, else BRIDGE-MIB `dot1dTpFdbTable` |
| VLANs of a port | Q-BRIDGE-MIB; Cisco IOS: CISCO-VLAN-MEMBERSHIP-MIB and CISCO-VTP-MIB |
| neighbours | LLDP-MIB, and CDP for Cisco |
| power over Ethernet | POWER-ETHERNET-MIB; per port only where the maker tells it (Cisco) |

Cisco IOS keeps one table of addresses per VLAN and gives it for `community@VLAN` or the context
`vlan-N`. That is the documented way to choose the table and no other access.

What a device does not tell stays unknown and is shown so; it is never guessed. All texts from the
network go through `text::clean`.

## 3. The map

- Two devices that were read are joined when LLDP or CDP says so. Without it, port p of A and port q of B
  are joined when each sees the other behind that port and no third device is behind both.
- Every other device belongs to the port where it is seen and that leads to no other switch.
- Behind a port: one device is there itself; an access point and others are its Wi-Fi; three or more
  devices without an access point are an **inferred** switch (dashed). Addresses of virtual machines and
  a telephone with a computer behind it do not count as a switch.
- The gateway is at the top. Lines that close a ring are drawn as well.
- What the user recorded by hand is drawn dotted, with "bạn ghi". What a switch says wins; a difference is
  shown and the record stays.

## 4. The review

"Cần xem": a VLAN that one end of a line carries and the other does not; two ends with different native
VLANs; a device whose allowed VLANs, or the subnet of whose address, belong to another VLAN than its port; a VLAN on a switch that the site does not declare.
"Gợi ý": one camera, phone or access point outside the VLAN where at least three quarters (and three or
more) of its kind are; switches managed in the VLAN of the users; a declared VLAN that no switch knows.

A VLAN is declared at the site as before. The page of one VLAN shows its path, its devices, those that
should be there, and seven checks.

## 5. What is kept

Schema 6, one transaction per device that was read:

- `snmp_access`: site, name, version, user, algorithms, and the secrets encrypted by Windows for this
  computer. They are never in an export, a backup of the profiles, or the log. The copies of the whole
  database before an update do have them, still encrypted, in the folder of the data.
- `snmp_use`: which access is for which device.
- `gear`, `gear_port`, `gear_vlan`, `gear_learned`, `gear_near`, `gear_address`: the last good reading of a
  device. A failed try keeps the old reading and says since when.
- `gear_error`: the counter of errors of a port over the last 24 hours.
- `seat`: where a device was seen last, and since when.
- `box` and `link`: switches without an address, and connections, both recorded by hand.
- `finding.place`: the port, so that two ports of one switch can have a finding each.
- `monitor.gear` and `monitor.gear_every`: does the service read switches, and how many minutes lie between
  two readings (5 to 1,440).

## 6. Changes and monitoring

New findings: device moved to another port; many errors on a port (over 1,000 in 24 hours); new
unknown switch behind a port; a line between switches is down; VLANs of a line changed; firmware changed.
A first reading has nothing to compare with and gives none of these.

With monitoring on, the service reads every 30 minutes (can be changed) when the site is certain. Notices:
line down, unknown switch, VLANs changed are on; moved device and errors are off.

## 7. Screens

As drawn: map (76, 82), devices (77), one switch (78), VLANs (79), one VLAN (80), nothing yet (81), access
(83 to 86), record by hand (87), place in the details of a device (88), find the port (89), export (90),
banners (91), changes (92), settings (93), colours of the map (94).

## 8. Tests

A made-up SNMP device answers in memory and, over real UDP, on 127.0.0.1. The security of version 3 is
checked against the examples of RFC 3414 and RFC 7860. Damaged and endless answers must neither crash nor
hang. Against real switches: by hand, `docs/open-checks.md`.
