# Project rules

BS IP Scanner: a Windows network scanner in Rust. `crates/sis-core` is the engine (no UI).
The owner chose this name on 2026-12-24. The working name was SmartIPScan; the project folder and the
crate prefix `sis-` still come from it and are never shown to users.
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
