# Infrastructure and updates: plan

Specifications: `../specs/2026-12-24-infrastructure-design.md`, `../specs/2026-12-24-update-design.md`.
Branch `feature/infrastructure`.

**Rules:** those of `CLAUDE.md`; lines up to 100 characters; `--offline`, no new package (more features of
`windows-sys` are fine); SQL up to SQLite 3.24; the window thread never waits.

- [ ] **1. SNMP** `win/crypt.rs`, `snmp/{ber,packet,usm,mod}.rs`; RFC examples, damaged answers, UDP on 127.0.0.1.
- [ ] **2. Reading** `infra/read.rs`: a `Reading` from the tables, also of Cisco IOS; made-up devices.
- [ ] **3. Database** `schema6.sql`, `store/infra.rs`.
- [ ] **4. Map, review, changes** `infra/{map,review,change}.rs`.
- [ ] **5. Running** `reading.rs`, worker commands, demonstration network with four devices.
- [ ] **6. Screens** `screens/infra/`: map, devices, switch, VLANs, one VLAN, empty; pictures.
- [ ] **7. Dialogs** access, result, record by hand, export; banners.
- [ ] **8. Joints** changes, device details, tool, monitoring settings, service, notices.
- [ ] **9. Update** `json.rs`, `update.rs`, `--check`, scripts, settings, sidebar, dialogs.
- [ ] **10. Documents, all checks, release build, merge into `develop`, push.**
