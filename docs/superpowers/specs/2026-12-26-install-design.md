# Installing and removing the app

Approved by the owner on 2026-12-26 as Figma frames 141 to 152 (section `Cài đặt và gỡ phần mềm`), and built for
0.1.2.

## 1. What it does

The release stays one exe. Opened from a download it offers to install itself, for this user only, or to go on
as it is. There is no second setup file, and no tool that makes one.

Installed means: a copy in `%LOCALAPPDATA%\Programs\BS IP Scanner`, an entry in the Start menu, one on the
desktop when wanted, and an entry under the installed apps of Windows. The folder belongs to the user, so
installing needs no administrator rights and the update button keeps working. Only the background service needs
them, as before.

The data stays where it is, in both ways of running. Nothing is ever kept on a USB stick.

## 2. When it asks

| Opened | Then |
|---|---|
| Never asked, nothing installed, no data yet | The question (141) |
| Data from a version before 0.1.2 | No question; the settings offer it (147) |
| "Chạy trực tiếp" chosen before | No question; the settings offer it (147) |
| Installed one is older than this file | Offers to update it (144) |
| Installed one is the same version | Opens the installed one, no question |
| Installed one is newer | Opens only the installed one (145): old code may not read newer data |
| `BSIP_DATA_DIR` is set | Never asks, never installs |

## 3. Installing

1. Copy the exe under another name into the folder, read it again and compare, rename. The mark that Windows puts
   on files from the internet stays behind.
2. Write the entries: Start menu, desktop, `HKCU\...\CurrentVersion\Uninstall\BSIPScanner`.
3. Start the installed one and close. It says where to find the app from now on (143).

A step that fails undoes the ones before it (151). The downloaded file is not deleted; the text says that the
user may do it. Updating over an older one goes through the copy of the data and the trial start of the update
design.

The icon in the corner opens the installed exe when there is one. This ends the limit that a window opened from
there cannot update itself.

## 4. Removing

From the settings (146) or from Windows, which starts the installed exe with `--uninstall`. Both show 148.

1. A scan that runs: wait for it or stop it (151).
2. The service is on: turn it off the known way, with the question of Windows. A "no" ends everything here, with
   nothing changed.
3. Take out the entries and the icon in the corner.
4. Only when ticked, and after a second question that counts what is lost (149): delete the data. Only files the
   app knows are deleted, and the folder only when it is empty then. The question offers a backup of the
   profiles first: the app opens there, and the removal is started again afterwards.
5. The exe. Windows does not delete a program that runs, but it can be moved. It goes to
   `%TEMP%\BS IP Scanner\removed-<number>`, which the app empties at its next start, and otherwise Windows does
   when it cleans up. So no second program is needed that deletes the first one.

The order on the disk is service, exe, entries, data: whatever fails, the data is the last thing that goes. The
open window of the app is asked to close first. When it does not, because it asks something, nothing is changed.

An exe that runs directly has nothing to remove; the settings show 147 instead.

## 5. Tests

Folder, entries and the start of a program are a trait, as with the service and the update. No test writes to the
registry, the Start menu or the desktop. The real way is checked by hand: install, update, remove with and
without data, with the service on and off, on a clean Windows.

A debug build with `BSIP_DEMO=1`, `BSIP_DEMO_SETUP=trial` and a `BSIP_DATA_DIR` goes the whole way with real
programs and shortcuts inside that folder. `BSIP_SHOTS=none,turn` then installs, starts the installed one, and lets
that one remove itself.
