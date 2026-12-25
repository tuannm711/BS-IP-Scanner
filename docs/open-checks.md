# Open checks

Checks that need the owner, a real network or another computer. All of them must be done
before a release is more than a pre-release. The owner decided on 2026-12-25 to publish 0.1.0 as a pre-release first; the
app does not offer pre-releases as updates.

| Check | How | Added |
|---|---|---|
| A device that left is offline | Unplug one unimportant device, scan again within 30 s; it must be missing. If not, use the other ARP call from Task 6 of the scan engine plan | 2026-12-24 |
| Devices are recognised | Ask the owner first, then scan with "Identify devices" on. Compare type, maker, model and system with the labels; add a rule for each miss, without customer data | 2026-12-24 |
| Web pages of old devices | A device that knows only TLS 1.0 or 1.1 must still give its title | 2026-12-24 |
| The list agrees with another IP scanner | Scan the same range with both and explain every difference | 2026-12-24 |
| Ping and traceroute | Ask the owner first. Ping the gateway and one outside address for a minute, trace the outside address, and compare with `ping` and `tracert` | 2026-12-24 |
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
| Sleep | Let the computer sleep for ten minutes: "Không đo", no outage and no notice | 2026-12-24 |
| Another network | Take the laptop elsewhere, or use a phone hotspot: the service pauses and measures nothing there | 2026-12-24 |
| Another Windows account | It cannot open `C:\ProgramData\BS IP Scanner`; the app starts there with its own data | 2026-12-24 |
| Telegram | The owner enters their own token and receiver and presses "Gửi thử". Then read a real notice: no IP or MAC address in it | 2026-12-24 |
| Newer exe | Start a newer exe while the old service runs: the red banner, "Cập nhật dịch vụ", and the history goes on | 2026-12-24 |
| A week of running | Memory and processor of the service stay low, and the database grows slowly | 2026-12-24 |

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
| The first file of weaknesses | After the key exists: `scripts/make-flaws.ps1`, then a pre-release with the tag `data` and both files. "Cập nhật dữ liệu" must fetch it. Compare five weaknesses with nvd.nist.gov. Again about once a month | 2026-12-25 |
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

## Updates

Nothing was released yet, so the way from one version to the next was only tried with a made-up GitHub.

| Check | How | Added |
|---|---|---|
| The key | The owner runs `scripts/new-update-key.ps1 -Copy <file outside the repository>` once, commits the public key, and keeps the copy and its password in two safe places | 2026-12-25 |
| The first update | Release 0.1.0 and then a small 0.1.1, each with the files from `dist` that `scripts/release.ps1` names. 0.1.0 has to find, load and install it; data and settings stay | 2026-12-25 |
| With monitoring | The same with the service on: Windows asks once, the history goes on | 2026-12-25 |
| A damaged file | Change one byte of the exe of a draft release for testing: refused and deleted | 2026-12-25 |
| Virus scanner | SmartScreen and Defender let the new exe start | 2026-12-25 |
