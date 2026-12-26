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

## L-22: a switch did more than it said

- **Problem:** "Icon in the corner of the screen" off would have ended the program of the icon, and with it
  every notice of Windows. Nobody would have noticed until an outage went untold.
- **Cause:** the icon and the notices live in one process, and the switch was about to stop the process.
- **Fix:** the program always runs while monitoring is on; the switch hides only the icon.
- **Lesson:** before connecting a switch, list everything that stops with it, and compare with its label.

## L-23: a rounded time shown as an exact one

- **Problem:** "last check 0 seconds ago", always.
- **Cause:** it was computed from the end of the minute slot, which lies in the future.
- **Fix:** the service writes the time of its last round (`service.checked`).
- **Lesson:** a time that is shown needs its own source. Slots are for bars.

## L-24: an open database cannot be moved

- **Problem:** turning monitoring on in a test failed with "another program has the data open".
- **Cause:** the test itself still held a `Store`; Windows does not move a file that is open.
- **Fix:** the store is closed before the move; if the `-wal` file is still there, somebody else has it open
  and the move is refused.
- **Lesson:** drop every handle before moving a file, and tell the user which program is in the way.

## L-25: a name can hold an address

- **Problem:** messages for Telegram must not have an IP or MAC address, but a device can be *named*
  `cam-192-168-1-34`, and a site `192.168.1.0/24`.
- **Fix:** `words::tells_address` finds addresses in names; the type or "a site" is told instead.
- **Lesson:** "we never send X" must be checked on the finished text, not on the fields it is made of.

## L-26: the first in a list is not the main one

- **Problem:** the demonstration monitored the wrong site.
- **Cause:** `sites()` sorts by name; the code took the first.
- **Lesson:** choose by name or number, never by position, when the order belongs to someone else.

## L-27: a table covered the round corners of its card

- **Problem:** the last row painted over the lower corners; the texts of cards were also stretched, and a
  card had an empty part below.
- **Fix:** `TABLE_FOOT` stays free; `theme::note` puts its text in `ui.vertical`; the height of the card comes
  from the frame before.
- **Lesson:** look at the lower edge of every card, with few rows and with many.

## L-28: a test that did not wait for its threads

- **Problem:** a test of the service loop failed now and then.
- **Cause:** the helper `tick()` returned while a round was still being answered.
- **Fix:** it ticks until nothing is under way.
- **Lesson:** a helper that starts work in threads returns only when this work is done.

## L-29: windows-sys 0.59 has no WinRT functions

- **Problem:** the feature `Win32_System_WinRT` does not exist, so the toast could not be linked.
- **Fix:** `combase.dll` is loaded from the system folder at run time, and the types of its functions are
  written out in `toast.rs`.
- **Lesson:** look for the feature in the `Cargo.toml` of the crate before planning with it.

## L-30: a try-out started with the real data folder

- **Problem:** the release exe, started for a quick look, used `%LOCALAPPDATA%` instead of a temporary folder.
  The folder was new and empty, so nothing was lost.
- **Cause:** `pwsh -Command '…$args[0]…' path` does not fill `$args`; `BSIP_DATA_DIR` was set to nothing,
  which PowerShell treats as "not set".
- **Fix:** a script file with a mandatory parameter that checks that the folder exists.
- **Lesson:** never start the app by hand from a line that can lose `BSIP_DATA_DIR`; check the variable first.

## L-31: a commit that clippy did not like

- **Problem:** the SNMP part was committed while clippy still had complaints; the next step had to fix them.
- **Cause:** only the tests had been run before the commit.
- **Lesson:** tests, clippy and the length of the lines, all three, before every commit.

## L-32: the gateway has a place as well

- **Problem:** the search said that the gateway is plugged into the first switch, and not that the way starts
  there. In the table of a switch the gateway is a device like any other.
- **Fix:** a device that is a node of the map is looked up there first, and only then among the places.
- **Lesson:** test every search with the first and the last device of the tree, not only with one in the middle.

## L-33: a test failed now and then, two threads and one folder

- **Problem:** a file could not be written into the folder that had just been made for it.
- **Cause:** the tests share one folder for copies, and every start of a worker deletes it.
- **Fix:** writing and deleting take the same lock; the test has a folder of its own.
- **Lesson:** a function that deletes "everything" gets the folder as a parameter, so that a test can give its own.

## L-34: pictures without compression

- **Problem:** the map as a picture had 16 MB.
- **Cause:** `png.rs` was written for icons and stored the points as they are.
- **Fix:** `miniz_oxide`, which was already in `Cargo.lock`; now below 1 MB.
- **Lesson:** look at the real file, its size included, before a new export is called done.

## L-35: silence looked like safety

- **Problem:** at a site without known open ports the security check asked nothing and found nothing wrong.
- **Fix:** the common ports are asked then. In the script for the file of weaknesses a missing year is an error.
- **Lesson:** "nothing found" and "nothing looked at" must never look the same. Test every check with no input.

## L-36: after sleep the service could ask a strange network

- **Problem:** for up to 45 s after waking up the service still believed to be at the old site, and could have
  started a scan or a check there.
- **Cause:** the last look at the gateway was used, whatever its age.
- **Fix:** `has_looked`: a scan or a check needs a look at the gateway that is at most 45 s old by the clock of the
  computer, so sleep makes it too old. A wish of the user waits for the next look and is not lost.
- **Lesson:** a permission that depends on the place is worth only as much as the age of the last look.

## L-37: the number behind a name is not always its version

- **Problem:** `Apache-Coyote/1.1` was read as Tomcat 1.1, which fits hundreds of weaknesses.
- **Cause:** Coyote is a part of Tomcat with a number of its own.
- **Fix:** Tomcat without a version. It was found only when the names were set against those of the NVD.
- **Lesson:** for every name in `product.rs`, ask what the number behind it counts.

## L-38: small things of phase 4

- Two tests with a folder of the same name: "database is locked". Names of test folders are unique.
- Windows needs about 2 s to say that a port of 127.0.0.1 is closed; tests with closed ports use few of them.
- `cisa.gov` answers scripts with 403. Its list is also on its page on GitHub; do not pretend to be a browser.
- The notes of the user stood in the report for the customer. Ask of every exported text who will read it.

## L-39: a time limit that Windows ignored

- **Problem:** the test of the DHCP search never ended.
- **Cause:** a socket made by `WSASocketW` without `WSA_FLAG_OVERLAPPED` ignores `SO_RCVTIMEO`.
- **Fix:** the flag is set in `win/dhcp.rs`.
- **Lesson:** test that every wait really ends, and run tests with a time limit from outside.

## L-40: a commit that did not compile

- **Problem:** 891ddc0 changed the database, and the window did not compile any more.
- **Cause:** only the tests of `bsip-core` were run before the commit.
- **Fix:** the next commit repaired it.
- **Lesson:** L-31 again: all checks of the whole workspace before every commit, also when only one crate changed.

## L-41: the name of a failed check reads like praise

- **Problem:** "Ports without errors" stood below a group that had lost points because of errors.
- **Cause:** checks are named after what is wanted, and the name was used for what is wrong.
- **Fix:** ": not yet" follows, and a test does this with all 48 checks.
- **Lesson:** a text that is used in two places has to be read in both.

## L-42: the order of answers got into a notice

- **Problem:** a test failed once in many runs: "pc-4 and pc-3" instead of "pc-3 and pc-4".
- **Cause:** devices answer in any order, and the notice kept that order.
- **Fix:** the answers of a round are sorted before they are judged.
- **Lesson:** a test that fails sometimes has found something. Look at it at once, do not only run it again.

## L-43: small things of phase 5

- A test held the lock of the made-up network twice in one line and waited for itself. Take several numbers out of
  one lock at once.
- Port 47808 belongs to BACnet; the measurement between two computers uses 47908.
- A row of the report was cut by the end of the page. Look at every page of a long document, not at the first.
- A function that only the demonstration used gave a warning in the release build, which no check looked at. Read the
  output of `scripts/release.ps1` as well.
- The folder of an older demonstration showed old numbers. Use a new folder when the made-up data changed.

## L-44: failures that looked like results

- **Problem:** a speed measurement that the server cut short counted as a slow line, and a DHCP question that could
  not be sent counted as "nobody answered".
- **Cause:** `unwrap_or_default()` and "some speed is a speed" threw the reason away.
- **Fix:** too little data is an error with its reason, and a question that was not sent counts as blocked.
- **Lesson:** a measurement has three ends: a value, nothing there, and not measured. Keep them apart up to the screen.

## L-45: a measurement of the wrong thing

- **Problem:** the table with 5,000 devices was very quick, because only 98 rows were in it.
- **Cause:** the devices had been added to another site.
- **Fix:** the test asserts the number of rows before it measures.
- **Lesson:** before a time is believed, check that the work was done.

## L-46: a program taken for the device, and a maker that the table left out

- **Problem:** a NAS of Synology was shown as Ubiquiti, because the program UniFi Network runs on it. Two Wi-Fi access
  points showed only "Linux" in the table, while the details beside it named the maker.
- **Cause:** the title of a web page counted more than the hardware address, also when it names a program that runs
  anywhere. The cell of the table chose the system instead of the maker when the model was not known.
- **Fix:** such programs are marked `!` in `rules.txt`; the cell always starts with the maker.
- **Lesson:** before a rule names a maker from a web page, ask whether the page can run on the hardware of someone
  else. After a real scan, compare every line with the real devices, not only the one that was reported.

## L-47: a receiver that Telegram does not know

- **Problem:** a test message reached a group but not a person entered as `@name`, and the window only repeated the
  English words of Telegram.
- **Cause:** a bot can use the `@name` of a channel only. For a person it needs their number, and they have to write to
  the bot first. The window accepted the name without saying so.
- **Fix:** the test looks up the number among those who wrote to the bot and saves it; a refusal says what to do.
- **Lesson:** for a service of someone else, read the rules for every kind of input the window accepts, and turn its
  usual refusals into a next step.

## L-48: an icon without a way out

- **Problem:** the menu of the icon had no "Exit". The owner found no way to end what runs in the background. The
  hidden window of the icon also had the title of the app, so a second start could bring that one to the front.
- **Cause:** the design knew only "pause" and "turn off"; the app looks for its open window by the title.
- **Fix:** "Thoát" stops the service and ends the window and the icon; the hidden window has its own name.
- **Lesson:** whatever runs in the background needs a visible way to end it, in the place where it is seen.

## L-49: "nothing to install" was not what people look for

- **Problem:** the owner looked for a setup file, and found only an exe that runs.
- **Cause:** one exe was planned as an advantage. Nobody had asked how a user finds the app again a week later, or
  how to remove it.
- **Fix:** the exe offers to install itself for this user, and Windows lists it so that it can be removed.
- **Lesson:** plan the first hour and the last one of a program as well: how it comes, where it is found again, how it
  goes.

## L-50: what only reads a database can leave files behind

- **Problem:** after a look at the data with a read-only connection, two files lay beside the database, and the test
  that lists what is left failed.
- **Cause:** SQLite in WAL mode makes `-wal` and `-shm` for every reader, and one that may not write cannot take them
  away.
- **Fix:** `Peek` opens the file for writing and never writes.
- **Lesson:** a test that compares the whole folder finds what a test of single files misses.

## L-51: a text chosen before the language is known

- **Problem:** the titles of the two small windows were always Vietnamese.
- **Cause:** `tr` ran in `main`, before the settings with the language were read.
- **Fix:** both texts go into the window, which chooses after reading.
- **Lesson:** call `tr` where a text is shown, never before the settings are there.

## First real network, 2026-12-24

A /24 with 21 devices: discovery 8.4 s, ports 1.5 s, names 1.0 s, 11 s in total. Two scans in a row gave
the same list. `SendARP` returned an error after 3 s for a device that Windows still listed as reachable,
so it does not simply repeat the cache; the check with an unplugged device is still open. For plan 2:

- A gateway can have a locally administered MAC and must not be marked as a phone.
- One device can have two network ports and then appears twice, with the same name.
- This computer itself has no name in the list; take it from Windows.
