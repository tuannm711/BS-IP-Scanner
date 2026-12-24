# Open checks

Checks that need the owner, a real network or another computer. All of them must be done before a release.

| Check | How | Added |
|---|---|---|
| A device that left is offline | Unplug one unimportant device, scan again within 30 s; it must be missing. If not, use the other ARP call from Task 6 of the scan engine plan | 2026-12-24 |
| Devices are recognised | Ask the owner first, then scan with "Identify devices" on. Compare type, maker, model and system with the labels; add a rule for each miss, without customer data | 2026-12-24 |
| Web pages of old devices | A device that knows only TLS 1.0 or 1.1 must still give its title | 2026-12-24 |
| The list agrees with another IP scanner | Scan the same range with both and explain every difference | 2026-12-24 |
| Ping and traceroute | Ask the owner first. Ping the gateway and one outside address for a minute, trace the outside address, and compare with `ping` and `tracert` | 2026-12-24 |
| The exe on a clean computer | Start `dist\BSIPScanner.exe` on a Windows 10 and a Windows 11 without development tools | 2026-12-24 |
| 5,000 devices | Scroll the tables with 5,000 devices; it must stay smooth (section 14, point 3) | 2026-12-24 |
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
