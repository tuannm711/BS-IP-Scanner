# Updating the app

Approved by the owner on 2026-12-24 as Figma frames 95 to 101.

## 1. What it does

Once a day, when the app starts, and on request it asks GitHub for the newest release of
`tuannm711/BS-IP-Scanner`. When there is a newer one the sidebar says so. Nothing is downloaded or
installed without a click. The question carries the name of the app and nothing about the user.

It needs a public repository: a private one answers "not found" without a login.

## 2. A release

Three files: `BSIPScanner.exe`, `BSIPScanner.txt` and `BSIPScanner.sig`. The text has the version, the size and
the SHA-256 of the exe, one per line. The signature is ECDSA P-256 over this text. `scripts/release.ps1`
makes all three.

The private key is made by the owner with `scripts/new-update-key.ps1`, stays on their computer, encrypted by
Windows, and is never in the repository. The public key is part of the app. A build without a public key
tells about new versions but only opens the page.

Because the signature covers the version, an old signed exe cannot be passed off as a new one.

## 3. Steps

1. Download the text and the signature, check them, compare the version with this one.
2. Download the exe into the data folder, at most as large as the text says, and check size and hash.
3. Copy the database (`VACUUM INTO`, so it is complete while the service writes). Copies go after 30 days.
4. Start the new exe with `--check <copy>`, without a window: it opens a second copy of the database, brings
   it to its own version and ends with 0. Any other end, or 30 seconds: stop, nothing has changed.
5. Rename the running exe to `.old`, put the new one in its place, start it, close. When the second rename
   fails the first is undone.
6. The new one deletes `.old`, says "updated", and, when the service is older, updates it. Windows asks for
   administrator rights then; a "no" leaves the red banner that already exists.

A folder that cannot be written is found before the download. Closing asks about unsaved changes and a
running scan as always.

Difference to frame 101: because of step 4 a version that does not start is found *before* anything is
replaced. The text says "vẫn đang dùng" instead of "đã tự quay về".

## 4. Errors

No answer: one quiet line in the settings. Wrong signature, size or hash: the file is deleted and
the user told. Limits: 256 KB for texts, 200 MB for the exe, only HTTPS, certificates checked.

## 5. Tests

A made-up GitHub; signatures by a key that the test makes; a small exe is not needed, the start of a program is
a trait. The real way is checked by hand with the first two releases.
