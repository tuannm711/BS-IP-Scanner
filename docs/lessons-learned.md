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

## L-03: the IEEE site refuses a script that claims to be a browser

- **Problem:** `update-oui.ps1` sent `Mozilla/5.0` as its name and got "Request Rejected".
- **Fix:** the script no longer changes its user agent; the download then works.
- **Lesson:** a tool says what it is. If a site still refuses, download the lists by hand and use `-From`.

## L-04: a VPN adapter does not use ARP

- **Problem:** found in review. An address in the subnet of an adapter without a MAC address counted as
  "on link", so the missing ARP answer made every host behind a VPN look offline.
- **Fix:** `Adapter::is_on_link` needs a MAC address; `Adapter::contains` is the plain subnet check.
- **Lesson:** test scan rules for a VPN as well as for a LAN.

## L-05: exclusions must cover the whole block

- **Problem:** found in review. Excluding `10.0.0.0/24` still scanned `10.0.0.255` in a larger range,
  because the rule that skips broadcast addresses was also used for exclusions.
- **Lesson:** an exclusion is a promise not to touch an address; round it up, never down.

## L-06: do not ask public DNS servers about internal addresses

- **Problem:** a PC may use only public DNS servers. The scan would have told them every internal
  address, for nothing: they cannot know the names.
- **Fix:** `dns_server_for` picks an internal server for internal addresses, or none.

## L-07: one missed ARP answer is not "offline"

- **Problem:** on the first real network two devices were missing in several scans although Windows knew
  them minutes later. This could not be reproduced, so they may simply have been away. But one device
  that ignores ping did miss one of three direct ARP questions.
- **Checked:** asking 32, 128 or 254 addresses at once finds the same devices, so parallel ARP is safe.
- **Fix:** two ARP attempts, and 256 workers instead of 128, so discovery still takes about 8 s for a /24.
- **Lesson:** compare every real scan with a second source, here the neighbour table of Windows.

## L-08: a gateway MAC address is not always unique

- **Problem:** found in review. Redundant routers use MAC addresses from a standard (VRRP, HSRP, GLBP), so
  the networks of two customers can have the same one, and their devices would have been mixed.
- **Fix:** `Mac::is_virtual_router`; such an address never confirms a site.
- **Lesson:** ask of every "unique" value who assigns it.

## L-09: egui already makes disabled controls pale

- **Problem:** our button also made its colours pale when disabled. Both together made "Save" and
  "Open web page" invisible, and nothing in the code or the tests looked wrong.
- **Fix:** a control paints its normal colours; egui fades them.
- **Lesson:** look at a picture of every state, also the disabled one.

## L-10: something half typed belongs to one site

- **Problem:** found while reading the code. A site that was being edited stayed in memory when another
  one was opened, so it could have been lost or saved in the wrong place.
- **Fix:** opening a site clears everything that belongs to the one before, and the user must save or
  discard first.
- **Lesson:** for every change of site ask what is still in memory from the last one.

## L-11: `cargo test` does not build the program

- **Problem:** pictures of the app showed the old version after a change, because `cargo test` and
  `cargo clippy` leave `target/debug/BSIPScanner.exe` as it was.
- **Fix:** `cargo build -p bsip-app` before every picture.
- **Lesson:** when a change is not visible, first ask whether the running program is the new one.

## L-12: two numbers with one name

- **Problem:** the line after a scan said "0 findings" next to a badge with 4: one counted new findings,
  the other open ones.
- **Fix:** both show the open ones.
- **Lesson:** when a number appears twice on the screen, take it from one place.

## L-13: Windows names a build that is not its own

- **Problem:** over SMB this computer, build 26300, called itself 26100. Versions of Windows that share
  their network code also share this number.
- **Fix:** the rules name every version that fits, such as "Windows 11 22H2 or 23H2".
- **Lesson:** say only what the answer proves, and compare with a computer whose version is known.

## L-14: the end of a quick scan was not shown

- **Problem:** results were sent to the window at most every so often, and what was left at the end only
  came from the data file. When saving failed, the last results were missing. A test with a quick made-up
  network found it.
- **Fix:** the rest is sent when the scan ends.
- **Lesson:** whoever collects before sending must also send at the end.

## L-15: one check for two different things

- **Problem:** a traceroute to an address that was already pinged said "already measured". Both used the
  same check for duplicates.
- **Fix:** only pings are compared with pings.
- **Lesson:** when a second function joins an existing one, look at every shortcut they share.

## L-16: making room by hiding a meaning

- **Problem:** in small windows the type of a device was cut, so the word for how sure it is was taken
  away and only the bars stayed. A test that looks for the word failed; it looked like a chance failure,
  because other programs ran at the same time.
- **Fix:** the word has its own line in small windows.
- **Lesson:** move things that do not fit, never drop them. Read a failing test before running it again.

## L-17: the exe named the user who built it

- **Problem:** error messages in a release exe hold the paths of source files, with the name of the
  Windows user in them, 293 times.
- **Fix:** `scripts/release.ps1` replaces these paths and stops when the name is still in the exe.
- **Lesson:** search the finished file for private data, not only the source. Give out only the exe in `dist`.

## L-18: a list that seemed complete

- **Problem:** the list of types ended exactly after a line, so nothing showed that six more follow. A new
  height changed nothing, because egui limits every popup to 400 points. Without that limit the list
  covered the title bar.
- **Fix:** `default_area_size` is larger, and `select_menu` counts the room itself and cuts the last line in
  half.
- **Lesson:** look at a list that scrolls in the smallest and in the normal window, and ask how the user
  sees that it goes on.

## L-19: `cargo metadata` downloads for every platform

- **Problem:** the owner had allowed 14 packages. `cargo metadata`, run to resolve them, fetched 207: also
  everything that Linux, macOS and Android builds would need.
- **Fix:** the 193 others were removed from the cargo cache; none had been compiled. `argon2` is used
  without `alloc`, because that would need two more packages.
- **Lesson:** resolve with `cargo update --workspace`, compare `Cargo.lock` with what was allowed, then
  `cargo fetch --target x86_64-pc-windows-gnu`. Afterwards work with `--offline` again.

## L-20: the rectangle of a text field is smaller than the field

- **Problem:** the eye in a password field stood too far to the left, and the red frame was drawn inside
  the field.
- **Cause:** the response of egui's `TextEdit` leaves out the margin.
- **Fix:** `response.rect + theme::SECRET_PAD`.
- **Lesson:** add the margin before placing anything relative to a text field.

## L-21: the PDF had the wrong paper size

- **Problem:** the first PDF was written in Letter, although the sheet is laid out for A4.
- **Cause:** `CreateDCW` without a `DEVMODEW` takes the paper that is set in Windows.
- **Fix:** `print.rs` asks for A4; a test, run by hand, compares the shape of the page.
- **Lesson:** open the finished file and look at its size. "The file exists" does not show this.

## First real network, 2026-12-24

A /24 with 21 devices: discovery 8.4 s, ports 1.5 s, names 1.0 s, 11 s in total. Two scans in a row gave
the same list. `SendARP` returned an error after 3 s for a device that Windows still listed as reachable,
so it does not simply repeat the cache; the check with an unplugged device is still open. For plan 2:

- A gateway can have a locally administered MAC and must not be marked as a phone.
- One device can have two network ports and then appears twice, with the same name.
- This computer itself has no name in the list; take it from Windows.
