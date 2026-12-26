# Open checks

Checks that need the owner, a real network or another computer. They should be done
before a release. The owner decided on 2026-12-25 to publish 0.1.0 with them open, and on 2026-12-26,
after trying most functions, to publish 0.1.1, and 0.1.2 on the same day. The notes of a release name what has no result from real equipment.

| Check | How | Added |
|---|---|---|
| A device that left is offline | Unplug one unimportant device, scan again within 30 s; it must be missing. If not, use the other ARP call from Task 6 of the scan engine plan | 2026-12-24 |
| Devices are recognised | Ask the owner first, then scan with "Identify devices" on. Compare type, maker, model and system with the labels; add a rule for each miss, without customer data | 2026-12-24 |
| Web pages of old devices | A device that knows only TLS 1.0 or 1.1 must still give its title | 2026-12-24 |
| The list agrees with another IP scanner | Scan the same range with both and explain every difference | 2026-12-24 |
| Ping and traceroute | An outside address agrees with `ping` and `tracert` (2026-12-25, `the_real_internet_is_measured`). Still open: the gateway of an allowed site for a minute, in the window | 2026-12-24 |
| The exe on a clean computer | Start `dist\BSIPScanner.exe` on a Windows 10 and a Windows 11 without development tools | 2026-12-24 |
| Clipboard history | Copy a password, press Win+V: it must not be listed. After 30 seconds nothing can be pasted | 2026-12-24 |
| A real printer | Print the handover sheet and the recovery key on A4; nothing may be cut off at the edges | 2026-12-24 |
| Windows lock | Open the profiles, start an edit, press Win+L, sign in again: the profiles are locked and the edit is offered again | 2026-12-24 |

## Monitoring

No automatic test installs a service, writes to `ProgramData` or the registry, or sends a message. Use
`dist\BSIPScanner.exe`, on a site whose owner allowed it.

| Check | How | Added |
|---|---|---|
| Turning on | Monitor, "Bật giám sát". Windows asks once; the service `BSIPScanner` runs, the sites and devices are all there, the profiles still open with the master password | 2026-12-24 |
| Refusing the rights | Answer "No" to Windows: a message says so, and the app works as before with the same data | 2026-12-24 |
| Turning off | The service, `C:\Program Files\BS IP Scanner` and the icon are gone, the data is back in `%LOCALAPPDATA%`, the history is kept unless the box was ticked | 2026-12-24 |
| Restart of Windows | Without signing in for five minutes, then sign in: these minutes were measured, and the icon is there | 2026-12-24 |
| A lost device | Unplug a watched, unimportant device: a notice after about 3 minutes, one more when it is back. Try both buttons of the notice | 2026-12-24 |
| The icon | Its menu, the red and the grey dot, pausing. Hide it in the settings: notices still come | 2026-12-24 |
| Exit | Right click on the icon, "Thoát": it asks once, then no `BSIPScanner.exe` is left, without a question about rights. "Khởi động lại" in the window brings both back, and so does a restart of Windows | 2026-12-26 |
| Sleep | Let the computer sleep for ten minutes: "Không đo", no outage and no notice | 2026-12-24 |
| Another network | Take the laptop elsewhere, or use a phone hotspot: the service pauses and measures nothing there | 2026-12-24 |
| Another Windows account | It cannot open `C:\ProgramData\BS IP Scanner`; the app starts there with its own data | 2026-12-24 |
| Telegram | A group got the test, and a real notice of a new device was sent on 2026-12-26. Still open: read it, no IP or MAC address may be in it | 2026-12-24 |
| Newer exe | Start a newer exe while the old service runs: the red banner, "Cập nhật dịch vụ", and the history goes on | 2026-12-24 |
| A week of running | The first night, 8 hours, had no gap, and the scan at 07:00 came. Memory and processor of the service stay low, and the database grows slowly | 2026-12-24 |

## Switches, VLANs and the map

SNMP was only tried with made-up devices. Ask the owner of the network first; the app only reads.

| Check | How | Added |
|---|---|---|
| A real switch, version 2c and 3 | Turn on SNMP (read only) at one switch, add the access, "Đọc ngay". Compare ports, speeds, VLANs and errors with the page of the switch | 2026-12-25 |
| Several makers | At least Cisco, TP-Link and DrayTek or MikroTik; note what is missing, without customer data | 2026-12-25 |
| The map | Compare it with the cables: which port leads where, access points, unmanaged switches | 2026-12-25 |
| A wrong password | The app says so, and the switch counts one try and not many | 2026-12-25 |
| Another network | At another site nothing is sent over SNMP; the screen says why | 2026-12-25 |
| Find the port | Take a computer that just sent something and look at the port; plug it elsewhere, read again: "đổi chỗ cắm" | 2026-12-25 |
| Reading by the service | Monitoring on, wait for two readings; unplug a line between switches where nobody is disturbed: one notice | 2026-12-25 |
| The files | Print the PDF on A3 or A4, open the Excel file | 2026-12-25 |

## Security checks

They were only tried with 127.0.0.1 and made-up devices. Ask the owner of the network first.

| Check | How | Added |
|---|---|---|
| A real site | Check the devices that are on. Compare ten services, two certificates and every critical entry with the devices themselves; nothing may stop working | 2026-12-25 |
| Fragile devices | Watch a printer and a camera during the check: the printer prints nothing, the camera keeps its picture | 2026-12-25 |
| Another network | At another site the check refuses to start and says why | 2026-12-25 |
| The file of weaknesses | Published on 2026-12-25; seven weaknesses agree with the lists of NIST, and the app fetches it (`the_real_file_is_fetched`). Again about once a month: `scripts/make-flaws.ps1`, then `gh release upload data --clobber` with both files | 2026-12-25 |
| From a file | Take `BSIPFlaws.dat` on a stick to a computer without internet, "Lấy từ tệp"; one changed byte: refused | 2026-12-25 |
| By the service | Turn the weekly check on, wait for it: the result is there, and one notice when something critical is new | 2026-12-25 |
| The report | Print the PDF, open the Excel file, once with and once without names and addresses | 2026-12-25 |

## Measurements and assessment

They were only tried with 127.0.0.1 and made-up numbers. Ask the owner of the network first.

| Check | How | Added |
|---|---|---|
| Who hands out addresses | Tools, "Cấp địa chỉ" at an allowed site: the router is listed as right within 10 s, and it reserves no new address. Repeat with the Windows firewall on, as a normal user | 2026-12-25 |
| A second server | On a test network, plug in a Wi-Fi router by a LAN port: it is a stranger, one notice comes, and it is gone after it was unplugged | 2026-12-25 |
| Speed of the internet | Compare with speedtest.net and the page of Cloudflare, by cable and by Wi-Fi. Note how much data it took | 2026-12-25 |
| Two computers | The app on both, code from one to the other; Windows asks about the firewall once. Compare with `iperf3`. A wrong code three times ends it | 2026-12-25 |
| The way over time | An outside address for an hour; compare with `mtr` or `pathping`. The computer stays quick | 2026-12-25 |
| A real assessment | At a site with switches: read every recommendation with the owner of the network. Is it true, is the order right, can the steps be followed? | 2026-12-25 |
| By the service | DHCP search every hour, speed once a week, assessment once a month: they come at their time, only at the site | 2026-12-25 |
| The report | Print the PDF, open the Excel file, once with and once without addresses | 2026-12-25 |

## Installing and removing

Tried on 2026-12-26 with real programs and shortcuts in one folder: installing, opening again, 0.1.2 in the place of
0.1.1 with a copy of the data, and an installed app that removes itself. The entry of Windows, the real Start menu
and the service were stand-ins.

| Check | How | Added |
|---|---|---|
| Installing | Open the loaded exe on an account that never had the app, "Cài vào máy này": Start menu, desktop and the list of apps in the settings of Windows show it, with icon and size | 2026-12-26 |
| Removing from Windows | Settings of Windows, Apps, BS IP Scanner, remove: the question of the app comes. Without the tick the data is there after installing again | 2026-12-26 |
| Removing with the data | Tick the box: the second question counts what is lost. After it neither `%LOCALAPPDATA%\BS IP Scanner` nor `Programs\BS IP Scanner` is there | 2026-12-26 |
| With monitoring | Remove with the service on, first "No" to Windows, then "Yes". After "No" everything works as before; after "Yes" service and icon are gone and the data is back in the folder of the user | 2026-12-26 |
| The icon in the corner | With an installed app it opens that one, and a window opened there can update itself | 2026-12-26 |
| SmartScreen and Defender | A loaded exe that installs itself on a clean computer: nothing is blocked | 2026-12-26 |

## Updates

0.1.0 was published on 2026-12-25. An exe with the version 0.0.9 fetched it from GitHub, refused it with one changed
byte, installed it and kept its data (`the_published_version_replaces_an_older_one`). Defender found nothing in the exe.

0.1.1 was published on 2026-12-26. The same test put it in the place of the published 0.1.0, and it started with the
old data. Defender found nothing in it.

0.1.2 was published on 2026-12-26. The published 0.1.1 fetched it from GitHub in the same test, made its copy of the
data, and 0.1.2 started with the old data. Defender found nothing in it.

| Check | How | Added |
|---|---|---|
| The first update in the window | 0.1.0 offers, loads and installs 0.1.1 by its buttons; data and settings stay | 2026-12-25 |
| With monitoring | The same with the service on, then "Cập nhật dịch vụ": Windows asks once, the history goes on | 2026-12-25 |
| SmartScreen | Load the exe with a browser on another computer and start it; note what Windows says | 2026-12-25 |
