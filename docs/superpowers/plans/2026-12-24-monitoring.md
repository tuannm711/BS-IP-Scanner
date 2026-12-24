# Monitoring: plan

Specification: `../specs/2026-12-24-monitoring-design.md`. Branch `feature/monitor`.

**Rules:** those of `CLAUDE.md`; lines up to 100 characters; `--offline`, no new package (more
features of `windows-sys` are fine); SQL up to SQLite 3.24; the window thread never waits.

- [ ] **1. Decisions** `bsip-core/src/monitor/`: `schedule.rs` (next run in local time), `track.rs`
      (state of one target), `incident.rs`, `notice.rs` (kinds, quiet hours, texts, Telegram).
      Tests for each, without clock and network.
- [ ] **2. Database** `schema5.sql`, `store/monitor.rs`: settings, schedules, targets, samples,
      outages, notices, state of the service, lease; two programs on one file.
- [ ] **3. The loop** `bsip-app/src/service/watch.rs`: presence, rounds, schedules, notices, against
      fakes. The scan itself is shared with the window (`run.rs`).
- [ ] **4. Windows** `service/{control,install,place,toast,tray,telegram,secret}.rs`: service
      control manager, folder rights, moving the data, tray, toast, HTTPS, DPAPI.
- [ ] **5. Window** worker commands and messages, `screens/monitor/`: overview, history, settings.
- [ ] **6. Dialogs and joints**: turn on, turn off, devices, schedule, Telegram; Changes, device
      details, Settings, Scan button, sidebar.
- [ ] **7. Demonstration data, window tests, pictures against the drawings** in both themes and
      languages, small and normal window.
- [ ] **8. Documents, release build, merge into `develop`.**
