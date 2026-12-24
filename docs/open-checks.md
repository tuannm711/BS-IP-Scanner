# Open checks

Checks that need the owner, a real network or another computer. All of them must be done before phase 1 is released.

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
