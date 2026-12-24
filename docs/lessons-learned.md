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
