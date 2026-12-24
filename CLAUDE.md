# Project rules

BS IP Scanner: a Windows network scanner in Rust. `crates/bsip-core` is the engine (no UI),
`crates/bsip-app` the window. The window thread never waits for network, disk or database.
Until 2026-12-24 it was called SmartIPScan, with the crate prefix `sis-`.
Specification: `docs/superpowers/specs/`. Plans: `docs/superpowers/plans/`. Open checks: `docs/open-checks.md`.

## Workflow

1. **Never work on `main`.** Branch off `develop`, merge back into `develop`, release only from `main`.
2. **Talk to the owner in Vietnamese; write documentation and code comments in English.**
3. **Never make the same mistake twice.** Read `docs/lessons-learned.md` before starting, and record
   every problem there: problem, cause, fix, lesson.

## Rules no change may break

- Detect and report only: no login attempts, no exploits, no changes to devices.
- Nothing is ever sent to port 9100; printers print what they receive there.
- Scan only networks the owner has allowed. Automatic tests use 127.0.0.1 and fakes.
- No crate that compiles C or C++ code. No customer data, real scan results or passwords in this repository.

## Checks

    $env:PATH="$env:USERPROFILE\.cargo\bin;D:\DevTools\binutils;$env:PATH"
    cargo test --workspace
    cargo clippy --workspace --all-targets -- -D warnings
