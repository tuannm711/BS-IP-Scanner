# Phase 2: monitoring

Approved by the owner on 2026-12-24 as Figma frames 59 to 75, with Telegram (frame 72). Built the same
day; what needs a real computer or network is in `docs/open-checks.md`.

## 1. What it does

A background service of Windows scans by schedule, asks chosen devices again and again whether
they are there, and tells the user when something happens, also while the window is closed. It
stays off until the user turns it on. Without it the app works as before.

It only reads, like the rest of the app: ARP, ping, and the questions of a normal scan.

## 2. Parts

One exe, four ways to start it:

| Started as | Runs as | Does |
|---|---|---|
| `BSIPScanner.exe` | the user | the window |
| `--service` | `NT AUTHORITY\LocalService`, started by Windows | watching, schedules, notices, Telegram |
| `--tray` | the user, at sign-in | the icon in the corner and the notices of Windows |
| `--install SID`, `--remove` | administrator, after the question of Windows | puts the service in or takes it out, then ends |

A service cannot show anything on the screen of the user, which is why the tray is its own process.

- `bsip-core::monitor` holds everything that can be decided without Windows: schedules, the state
  of a watched target, incidents, notices, the text for Telegram. No clock and no network inside;
  both come from the caller.
- `bsip-app::service` runs it: the loop, installing, moving the data, the tray, the toast.

### Installing

1. The window asks Windows for administrator rights (`runas`) for `--install SID`, where SID is the
   user who asked. The account that gives the rights can be another one.
2. The helper copies the exe to `C:\Program Files\BS IP Scanner`. A service must not run from a
   folder where a normal program can replace it. It creates `C:\ProgramData\BS IP Scanner`, which
   only this user, the service, SYSTEM and administrators can open. "The service" is its own SID
   (`NT SERVICE\BSIPScanner`), not everything that runs as `LocalService`. It creates the service
   `BSIPScanner` (starts with Windows, delayed). The user may start and stop it without rights.
3. The window closes its database, moves it into the new folder, opens it there and starts the
   service. When any step fails, the database is opened where it was, and the reason is shown.
4. The tray is entered under `Run` of the user and started. The switch "Biểu tượng ở góc màn hình"
   hides only the icon: the program goes on, because it also shows the notices.
5. "Thoát" in the menu of the icon asks once, then stops the service and closes the window and the
   icon. Nothing is removed: the service and the icon start again with Windows, or with
   "Khởi động lại" in the window (added on 2026-12-26 on the owner's word).

Turning off does the same backwards. The history stays unless the user ticks the box.

The window uses the database in `ProgramData` when there is one that it can write, else the one in
`%LOCALAPPDATA%`. `BSIP_DATA_DIR` still wins over both; with it nothing is ever installed.

### Two programs, one database

SQLite in WAL mode allows it. Writing transactions start as `IMMEDIATE` and wait up to 10 seconds.

- A scan carries who runs it. Each program ends only its own interrupted scans.
- One lease in the database says who scans now. It is renewed while the scan runs and ends by itself
  after 30 seconds, so a crash blocks nobody. The window shows that the service scans; the service
  waits for the window.
- There is no pipe and no port. The window and the tray write a wish into the database (pause until,
  scan now, be quiet until); the service looks at `PRAGMA data_version` every second. The service
  writes its state there; the others look the same way.
- The profiles stay encrypted. The service has no master password and never reads them.

## 3. When it measures

Every second the service decides one of: running, paused by the user, no network, elsewhere, place
unclear, no site.

- It measures only the site whose gateway MAC address answers here (`Site::presence` is `Here`).
  Several sites can be turned on; the computer watches the one where it stands.
- A gateway MAC address that is missing or shared (VRRP) makes the place unclear. Turning on then
  needs one check by the user: the site is measured when its gateway answers at the expected address.
- When the gateway answers with another MAC address although no adapter changed, that is a finding
  (`GatewayChanged`) and a notice, and then the pause. The app cannot know whether it is a new
  router, a fake one, or another network.
- When the time between two rounds is longer than three intervals, the computer slept. That time is
  "not measured", never an outage.

### Watching

Targets: the internet address, the gateway, and up to 200 devices. Per round every target is asked
at the same time, at most 64 at once.

- A device in the same subnet is there when its own MAC address answers ARP. An answer from another
  MAC address does not count. Otherwise, or when its MAC address is unknown, a ping decides.
- The time of the answer comes from the ping. A device without ping is present and has no time.
- Lost: no answer for N rounds in a row (2 to 10, default 3). The outage starts at the first of them.
  One answer ends it.
- Slow: every answer took longer than the limit (default 200 ms) for 5 minutes. It ends when answers
  are faster for one minute.
- "Working hours" is 07:00 to 19:00, Monday to Saturday. Outside it the device is not asked, and an
  open outage is closed without a notice.
- Port 9100 is never used; watching uses no port at all.

### Schedules

Find devices (no ports, no questions), full scan (the ports and options of the settings), or gentle
scan. All ranges of the site or one of them. Several times a day, once a day, or once a week. A time
that was missed because the computer was off is not caught up, except once within the following hour.

## 4. What is kept

Schema 5. Times are seconds since 1970.

- `monitor`: per site on or off and its limits, quiet hours and kinds of notices.
- `schedule`, `watch` (a target of a site; removed ones keep their history).
- `minute` (target, start, seconds covered, state, asked, answered, average and highest time) for
  7 days, and `hour`, which is computed from it, for as long as the user keeps history (default a
  year). State: present, lost, slow. A round that turns out to belong to an outage is marked
  afterwards, so the strips, the percentage and the list of outages never disagree (L-12).
- `outage`: target, kind, start, end, when it was found, when the user handled it and the note.
- `notice`: what is to be told, to whom it still has to go.
- `service`: one row, the state of the service and the wishes of the user. `checked` is the exact time of
  the last round; the minutes are rounded and cannot tell it.
- `scan.by_service`, and the lease `scanning`. Scans of the service without ports ("Tìm thiết bị") are
  deleted after 7 days; with one every half hour they would bury the others.
- An outage that nobody handled stops waiting on the Changes screen after 30 days.

"Có mặt" is the time present divided by the time measured.

## 5. Incidents

Outages of one site become incidents for the lists:

- three or more devices that were lost within two minutes: one incident, "Có thể chung một switch
  hoặc nguồn điện".
- internet lost while the gateway answered: "nhiều khả năng ở modem hoặc nhà mạng".
- internet lost together with the gateway: part of the incident of the gateway.

They appear on the Monitor screen, on the Changes screen (with "Xem lịch sử") and count there until
the user handles them.

## 6. Notices

Kinds, each with a switch: new device, not allowed, watched device lost (and back), internet or
gateway, gateway MAC address, fixed IP taken, wrong VLAN (off), slow (off).

What happens in one round is told in one notice per kind. In the quiet hours notices are kept and
told as one when they end. "Tắt báo 1 giờ" silences both ways for an hour; what happened is in the
lists.

**Windows**: a toast with buttons, for which the tray enters the app under
`HKCU\Software\Classes\AppUserModelId`. When toasts do not work, the balloon of the icon is used.
The buttons open `bsip-scanner:` links. They carry a random word from the database, so that a web
page cannot silence notices.

**Telegram** (off by default): the service sends `sendMessage` to `api.telegram.org` over HTTPS with
a checked certificate. The message has the name of the site, the name of the device (or its type,
when the user chose so) and what happened. Never an IP or MAC address, never anything of a profile;
an unnamed device is "một thiết bị chưa rõ tên". A test checks this for every kind of message.
The token is encrypted with the key of this computer (DPAPI) and never appears in the log. A message
that could not be sent is tried again for 24 hours, so an internet outage is told afterwards.
A bot cannot write to the `@name` of a person, only to their number, and only after they wrote to the
bot. So "Gửi thử" with an `@name` that is refused asks `getUpdates` once who wrote to the bot, takes
the number of the person with that name and saves the number. Nothing else is read from Telegram, and
the service never asks.

## 7. Screens

As drawn: Monitor (59, 61, 64), history (60), settings of a site (63), changes (62), dialogs (65, 66,
69, 70, 72), banners (73), settings block (74), device details (75), menu of the pause (67). The menu
of the icon (68) is a menu of Windows. One addition: the settings block has a line for Telegram,
which opens frame 72.

A service that is older than the window shows the red banner with the button "Cập nhật dịch vụ".

## 8. Tests

Fakes for the network, the clock, the service control and Telegram. No test installs a service,
writes to `ProgramData` or the registry, or sends a message. By hand, by the owner: section
"Monitoring" of `docs/open-checks.md`.
