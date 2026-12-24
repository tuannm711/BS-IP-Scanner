# Customer profiles: phase 1b specification

Date: 2026-12-24. Status: **requirements and drawings approved by the owner on 2026-12-24** (section 16
of the phase 1 specification; Figma frames 32 to 58). Plan: `docs/superpowers/plans/2026-12-24-profiles.md`.

## 1. Purpose

The owner installs networks for customers who later forget addresses, accounts and settings, and ask the
installer. A profile keeps them ready: what was installed, for whom, with which accounts. It is encrypted
and opened with a master password.

The app only keeps the accounts. It never logs in to a device with them.

## 2. Content

A **customer** has a name, an address and contact persons. A customer has one **profile** per site.

| Part | Fields |
|---|---|
| Contact | Name, role, phone, e-mail |
| Installation | Date, who installed, warranty end, handover notes |
| Internet, one or more lines | Name, provider, contract, support phone, plan, connection type, VLAN, account, password, static address, gateway, DNS, notes |
| Device | Link to a scanned device or typed: name, type, model, serial, MAC, place, address, web page, notes, any number of accounts (label, user, password) |
| Network | Wi-Fi (name, password, security, VLAN), DHCP ranges, port forwarding, remote access (way, dynamic name, user, password) |
| File | Name, size, date, what it belongs to; the content is stored apart |
| History | Time, field, item, value before and after |

- VLANs are shown from the site and are edited there.
- Every password can be **pinned**; pinned ones stand on the overview under "often asked".
- **History** is written by comparing the profile before and after a save. Earlier passwords stay readable.
- The three dates are typed as `dd/mm/yyyy`. The overview says how many days of warranty are left when
  there are 90 or fewer.
- Deleting a site keeps the profile; it then has no site and can be given another one.

## 3. Encryption

| Matter | Decision |
|---|---|
| Data key | 32 random bytes from Windows (`getrandom`) |
| Encryption | XChaCha20-Poly1305 with a random 24-byte nonce for each write |
| Key from the password | Argon2id, 64 MiB, 3 passes, 1 lane, random 16-byte salt. The numbers are stored, so they can grow |
| Recovery key | 160 random bits as 8 groups of 4 letters (Crockford Base32, so no I, L, O, U). The same Argon2id wraps the data key a second time |
| What each block is bound to | Vault, kind and id of the row are authenticated, so a block cannot be moved to another place |
| Crates | `argon2`, `chacha20poly1305`, `zeroize`: pure Rust, exact versions |

- **Encrypted:** everything of section 2, file contents and names, and edits that are not saved.
- **Not encrypted:** sites, ranges, VLANs, devices and scans, as before. The database shows how many
  customers and files exist and how large they are. The app says nothing more than "locked" about them.
- The master password has at least 12 characters. It is brought to one Unicode form first (NFC), because
  Vietnamese keyboards can write the same letter in two ways.
- **Changing the password** wraps the same data key again. A backup file made before keeps its password.
- **The recovery key is shown once.** Using it asks for a new master password and makes a new recovery
  key; the old one stops working.
- **Without the password and the recovery key the data is lost.** The app says so before the first profile.
- After a wrong password the app waits 5, 10, 20, 40, then 60 seconds. Nothing is ever deleted for wrong
  passwords. This only slows down typing; what protects a stolen file is Argon2id and the password.
- `PRAGMA secure_delete` is on, so an old wrapped key does not stay in free pages.
- **Limit, said in the app:** malware on this PC can read profiles while they are open. Windows and egui
  may also keep copies of shown text in memory until the app ends.

## 4. Locking

- Profiles lock after 5 minutes (1 to 60) without a mouse or key action in the app, when Windows is
  locked, by "Lock now", and when the app ends. A notice appears 30 seconds before.
- A thread of its own does this. It must not depend on painting, because a minimised window is not painted.
- Locking wipes the data key and everything decrypted, deletes opened temporary files, and keeps an
  unsaved edit as an encrypted draft. After unlocking the app offers to go on with it.
- Scanning and every other screen work while profiles are locked. Entry points then say only "Unlock".

## 5. Passwords on screen and in the clipboard

- Hidden until asked for; hidden again after 30 seconds.
- A copied password is marked so that Windows keeps it out of the clipboard history and the cloud
  clipboard. It is removed after 30 seconds (10 to 120), but only if the clipboard still holds it.
- Never in logs, error messages, the normal export or `Debug` output.

## 6. Search

One field searches all customers: names, addresses, contacts, contracts, IP and MAC addresses, Wi-Fi names,
serials, notes. **Passwords are not searched.** A result names its site and tab and opens it.

## 7. Files

- Added with a dialog or by dropping them on the window. The original is not touched. At most 50 MB each.
- "Open" writes a temporary copy for another program and deletes it at locking, at the end, and at the next
  start. "Save as" writes a copy that is not encrypted; the app says so.
- Programs and scripts (`.exe`, `.bat`, `.js`, `.lnk` and similar) can be saved but not opened.

## 8. Handover sheet

- The user chooses the parts. Wi-Fi passwords are on by default, device and PPPoE passwords off. Any
  password needs the master password again.
- The preview shows the pages. Printing goes through the printer that the user picks in the Windows dialog.
  "Save PDF" uses the printer "Microsoft Print to PDF". The app itself never sends anything to port 9100.
- The recovery key is printed the same way.

## 9. Backup

- One file `.bsip` with one or all customers, with or without attached files. It is encrypted with the same
  data key and holds both wrapped keys, so the master password or recovery key of that day opens it.
- It also holds name, gateway, ranges and VLANs of the sites, inside the encrypted part.
- Reading it: a customer that is not on this PC is added. For one that is, the user chooses: keep this one,
  replace it, or keep both. Replacing writes the differences into the history.
- A site with the same name is used again; otherwise it is created. A device link is found again by MAC.
- The file is read completely and checked before anything is changed.

## 10. Structure

| Part | Job |
|---|---|
| `bsip-core/src/profile/code.rs` | Records as bytes. Fields are only ever appended; older files get defaults |
| `profile/model.rs` | Customer, profile and their parts; `Secret` |
| `profile/vault.rs` | Keys, sealing, recovery key |
| `profile/history.rs`, `search.rs`, `backup.rs` | What their names say |
| `store/vault.rs`, `schema4.sql` | The tables `vault` and `sealed` |
| `bsip-app/src/book.rs` | The open profiles, shared by window, worker and the locking thread |
| `bsip-app/src/clip.rs`, `attach.rs` | Clipboard, temporary files |
| `bsip-app/src/sheet.rs`, `print.rs` | The pages of the handover sheet; the printer and the PDF file |
| `bsip-app/src/screens/profiles/` | One file per tab, the locked screen and the dialogs |

The window thread never derives a key, encrypts or reads files.

## 11. Tests and acceptance

- Wrong password, wrong recovery key, a changed byte anywhere, a block moved to another row: all refused.
- The database, its log and a backup contain none of the typed names or passwords (searched as UTF-8 and
  UTF-16).
- Old password and old recovery key stop working after a change.
- A record with unknown extra fields and one with missing fields are both read.
- Idle time, Windows lock and "Lock now" leave nothing decrypted in the shared state; the draft comes back.
- Import: add, keep, replace, keep both, damaged file changes nothing.
- Screens in Vietnamese and English, light and dark, at 1100×680 and 1440×960, compared with Figma.
- By hand, before release: clipboard history of Windows, real printer and PDF, Windows lock (Win+L).

## 12. Not in this phase

Logging in to devices, sharing between several users, synchronisation, a mobile app, SNMP credentials for
the background service (phase 3 decides where those are kept).
