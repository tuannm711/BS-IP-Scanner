//! What the background service needs and what it finds out.

use super::{Owner, Result, Store};
use crate::findings;
use crate::monitor::incident::{self, Outage};
use crate::monitor::notice;
use crate::monitor::picture::Span;
use crate::monitor::schedule::{How, Repeat, Schedule};
use crate::monitor::track::{Answer, Event};
use crate::monitor::{Goal, Hours, Monitor, Watch};
use rusqlite::{params, OptionalExtension, Row, Transaction};
use std::collections::{BTreeSet, HashMap};
use std::net::Ipv4Addr;

const HOUR: i64 = 3_600;
const DAY: i64 = 86_400;
/// Minutes are kept so long; the hours made of them for longer.
pub const KEEP_MINUTES: i64 = 7 * DAY;
/// An outage nobody looked at stops waiting for the user after this time.
const WAIT: i64 = 30 * DAY;
/// Somebody who scans has to say so again within this time.
const CLAIM: i64 = 30;
/// A message that could not be sent is given up after this time.
const SEND_WITHIN: i64 = DAY;
/// Asking until the user turns it on again.
pub const FOREVER: i64 = i64::MAX;

/// One target in one round.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sample {
    pub watch: i64,
    pub answer: Answer,
    pub slow: bool,
    pub lost: bool,
}

/// The last answer of a target.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Latest {
    /// When it was asked, not later than this.
    pub time: i64,
    pub ms: Option<u32>,
}

/// A notice as it was written by the service.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Notice {
    pub id: i64,
    pub site: i64,
    pub created: i64,
    /// Two notices with the same topic are about the same thing; the later one says it all.
    pub topic: String,
    /// The name of its picture.
    pub look: String,
    pub title: String,
    pub body: String,
    /// The same in one sentence, for the summary after the quiet hours.
    pub line: String,
    /// The texts that may leave this computer.
    pub far: String,
    pub far_line: String,
}

/// Where a notice goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Way {
    /// Not before the quiet hours end.
    pub held: bool,
    pub windows: bool,
    pub telegram: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Stopped,
    Running,
    Paused,
    /// This computer has no network.
    NoNetwork,
    /// The gateway here is not the one of a site that is monitored.
    Elsewhere,
    /// The gateway does not answer, so nobody knows which network this is.
    Unclear,
    /// Nothing is turned on.
    Idle,
}

impl State {
    const ALL: [State; 7] = [
        State::Stopped,
        State::Running,
        State::Paused,
        State::NoNetwork,
        State::Elsewhere,
        State::Unclear,
        State::Idle,
    ];

    fn code(self) -> &'static str {
        match self {
            State::Stopped => "stopped",
            State::Running => "running",
            State::Paused => "paused",
            State::NoNetwork => "no_network",
            State::Elsewhere => "elsewhere",
            State::Unclear => "unclear",
            State::Idle => "idle",
        }
    }
}

/// What the service says about itself, and what the user wants from it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Service {
    pub version: String,
    pub started: i64,
    pub alive: i64,
    pub state: State,
    /// The site it watches now.
    pub site: i64,
    /// When it asked all targets last.
    pub checked: i64,
    /// How far its scan is; `total` is 0 without one.
    pub done: usize,
    pub total: usize,
    pub next_scan: Option<(i64, How)>,
    /// Grows whenever it changed something that the window shows.
    pub revision: i64,
    pub paused_until: i64,
    pub silent_until: i64,
    /// A random word that links of our own notices carry.
    pub word: String,
}

/// The part of [`Service`] that the service writes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Beat {
    pub state: State,
    pub site: i64,
    pub done: usize,
    pub total: usize,
    pub next_scan: Option<(i64, How)>,
}

fn goal(code: &str, device: i64) -> Goal {
    match code {
        "internet" => Goal::Internet,
        "gateway" => Goal::Gateway,
        _ => Goal::Device(device),
    }
}

fn goal_code(goal: Goal) -> (&'static str, i64) {
    match goal {
        Goal::Internet => ("internet", 0),
        Goal::Gateway => ("gateway", 0),
        Goal::Device(id) => ("device", id),
    }
}

fn hours(code: &str) -> Hours {
    if code == "work" { Hours::Work } else { Hours::Always }
}

fn hours_code(hours: Hours) -> &'static str {
    match hours {
        Hours::Always => "always",
        Hours::Work => "work",
    }
}

fn how(code: &str) -> Option<How> {
    How::ALL.into_iter().find(|h| h.code() == code)
}

fn outage(r: &Row) -> rusqlite::Result<Outage> {
    let kind: String = r.get("kind")?;
    let slow = kind == incident::Kind::Slow.code();
    Ok(Outage {
        id: r.get("id")?,
        watch: r.get("watch_id")?,
        goal: goal(&r.get::<_, String>("goal")?, r.get("device_id")?),
        kind: if slow { incident::Kind::Slow } else { incident::Kind::Lost },
        start: r.get("started")?,
        end: r.get("ended")?,
        found: r.get("found")?,
        handled: r.get("handled")?,
        note: r.get("note")?,
    })
}

fn span(r: &Row) -> rusqlite::Result<Span> {
    Ok(Span {
        time: r.get(0)?,
        end: r.get(1)?,
        seconds: r.get(2)?,
        lost: r.get(3)?,
        ms_sum: r.get(4)?,
        ms_count: r.get(5)?,
        ms_max: r.get(6)?,
    })
}

const SPAN: &str = "min(time), max(time + seconds), sum(seconds),
    sum(CASE state WHEN 2 THEN seconds ELSE 0 END), sum(ms_sum), sum(ms_count), max(ms_max)";

/// How a site is watched, and what.
impl Store {
    pub fn monitor(&self, site: i64) -> Result<Monitor> {
        let mut query = self.db.prepare_cached("SELECT * FROM monitor WHERE site_id = ?1")?;
        let found = query.query_row([site], |r| {
            let kinds: String = r.get("kinds")?;
            Ok(Monitor {
                on: r.get("active")?,
                every: r.get("every")?,
                fails: r.get("fails")?,
                slow_ms: r.get("slow_ms")?,
                internet: Ipv4Addr::from(r.get::<_, u32>("internet")?),
                quiet: r.get("quiet")?,
                quiet_from: r.get("quiet_from")?,
                quiet_to: r.get("quiet_to")?,
                kinds: kinds.split(',').filter_map(notice::Kind::from_code).collect(),
                gear: r.get("gear")?,
                gear_every: r.get("gear_every")?,
                safety: r.get("safety")?,
                safety_day: r.get("safety_day")?,
                safety_at: r.get("safety_at")?,
                dhcp: r.get("dhcp")?,
                dhcp_every: r.get("dhcp_every")?,
                assess: r.get("assess")?,
                assess_day: r.get("assess_day")?,
                speed: r.get("speed")?,
                speed_day: r.get("speed_day")?,
                speed_at: r.get("speed_at")?,
            })
        });
        Ok(found.optional()?.unwrap_or_default().clamped())
    }

    pub fn save_monitor(&self, site: i64, m: &Monitor) -> Result<()> {
        let m = m.clone().clamped();
        let kinds: Vec<&str> = m.kinds.iter().map(|k| k.code()).collect();
        self.db.execute(
            "INSERT OR REPLACE INTO monitor
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
             ?16, ?17, ?18, ?19, ?20, ?21, ?22)",
            params![
                site,
                m.on,
                m.every,
                m.fails,
                m.slow_ms,
                u32::from(m.internet),
                m.quiet,
                m.quiet_from,
                m.quiet_to,
                kinds.join(","),
                m.gear,
                m.gear_every,
                m.safety,
                m.safety_day,
                m.safety_at,
                m.dhcp,
                m.dhcp_every,
                m.assess,
                m.assess_day,
                m.speed,
                m.speed_day,
                m.speed_at
            ],
        )?;
        Ok(())
    }

    /// Sites whose monitoring is on.
    pub fn monitored(&self) -> Result<Vec<i64>> {
        let sql = "SELECT site_id FROM monitor WHERE active = 1 ORDER BY site_id";
        let mut query = self.db.prepare_cached(sql)?;
        let sites = query.query_map([], |r| r.get(0))?;
        Ok(sites.collect::<rusqlite::Result<_>>()?)
    }

    /// Turns monitoring off everywhere. Everything else stays.
    pub fn stop_monitoring(&self) -> Result<()> {
        self.db.execute("UPDATE monitor SET active = 0", [])?;
        Ok(())
    }

    /// Schedules of the site, each with the time of its last run.
    pub fn schedules(&self, site: i64) -> Result<Vec<(Schedule, i64)>> {
        let sql = "SELECT * FROM schedule WHERE site_id = ?1 ORDER BY id";
        let mut query = self.db.prepare_cached(sql)?;
        let mut rows = query.query([site])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            let repeat = Repeat::from_code(&r.get::<_, String>("repeat")?);
            // None for something that a newer version wrote.
            if let Some((repeat, how)) = repeat.zip(how(&r.get::<_, String>("how")?)) {
                let (id, on, range) = (r.get("id")?, r.get("active")?, r.get("range")?);
                out.push((Schedule { id, on, how, range, repeat }, r.get("last")?));
            }
        }
        Ok(out)
    }

    /// Saves a new schedule (id 0) or replaces one. It runs at its next time after `now`.
    pub fn save_schedule(&self, site: i64, s: &Schedule, now: i64) -> Result<()> {
        let id = (s.id != 0).then_some(s.id);
        self.db.execute(
            "INSERT OR REPLACE INTO schedule VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![id, site, s.on, s.how.code(), s.range, s.repeat.code(), now],
        )?;
        Ok(())
    }

    pub fn delete_schedule(&self, id: i64) -> Result<()> {
        self.db.execute("DELETE FROM schedule WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn schedule_ran(&self, id: i64, now: i64) -> Result<()> {
        self.db.execute("UPDATE schedule SET last = ?1 WHERE id = ?2", [now, id])?;
        Ok(())
    }

    /// Everything that is watched at the site: the internet, the gateway, then devices by IP.
    pub fn watches(&self, site: i64) -> Result<Vec<Watch>> {
        let mut query = self.db.prepare_cached(
            "SELECT w.* FROM watch w LEFT JOIN device d ON d.id = w.device_id
             WHERE w.site_id = ?1 AND w.active = 1 AND (w.goal <> 'device' OR d.id IS NOT NULL)
             ORDER BY w.goal = 'device', w.goal DESC, d.ip, w.id",
        )?;
        let rows = query.query_map([site], |r| {
            let goal = goal(&r.get::<_, String>("goal")?, r.get("device_id")?);
            Ok(Watch { id: r.get("id")?, goal, hours: hours(&r.get::<_, String>("hours")?) })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The target for `goal`, also when it is not watched any more.
    pub fn watch_of(&self, site: i64, goal: Goal) -> Result<Option<i64>> {
        let (code, device) = goal_code(goal);
        let sql = "SELECT id FROM watch WHERE site_id = ?1 AND goal = ?2 AND device_id = ?3";
        let mut query = self.db.prepare_cached(sql)?;
        Ok(query.query_row(params![site, code, device], |r| r.get(0)).optional()?)
    }

    /// Watches the internet, the gateway and exactly these devices.
    pub fn set_watched(&mut self, site: i64, devices: &[(i64, Hours)]) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("UPDATE watch SET active = 0 WHERE site_id = ?1", [site])?;
        let fixed = [Goal::Internet, Goal::Gateway].map(|goal| (goal, Hours::Always));
        let devices = devices.iter().map(|(id, hours)| (Goal::Device(*id), *hours));
        for (goal, hours) in fixed.into_iter().chain(devices) {
            let (code, device) = goal_code(goal);
            tx.execute(
                "INSERT INTO watch (site_id, goal, device_id, hours, active)
                 VALUES (?1, ?2, ?3, ?4, 1) ON CONFLICT (site_id, goal, device_id)
                 DO UPDATE SET active = 1, hours = excluded.hours",
                params![site, code, device, hours_code(hours)],
            )?;
        }
        tx.commit()?;
        Ok(())
    }
}

/// What was measured.
impl Store {
    /// Saves one round: what every target answered, and what that means.
    pub fn save_round(
        &mut self,
        now: i64,
        every: i64,
        samples: &[Sample],
        events: &[(i64, Event)],
    ) -> Result<()> {
        let length = every.clamp(60, HOUR);
        let start = now - now.rem_euclid(length);
        let tx = self.db.transaction()?;
        // The hours that have to be computed again.
        let mut hours: BTreeSet<(i64, i64)> = BTreeSet::new();
        let hour = |time: i64| time - time.rem_euclid(HOUR);
        for s in samples {
            let state = if s.lost { 2 } else { i64::from(s.slow) };
            tx.prepare_cached(
                "INSERT INTO minute VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
                 ON CONFLICT (watch_id, time) DO UPDATE SET
                 state = max(state, excluded.state), ms_sum = ms_sum + excluded.ms_sum,
                 ms_count = ms_count + excluded.ms_count,
                 ms_max = max(ifnull(ms_max, excluded.ms_max), ifnull(excluded.ms_max, ms_max))",
            )?
            .execute(params![
                s.watch,
                start,
                length,
                state,
                s.answer.ms.unwrap_or(0),
                s.answer.ms.is_some(),
                s.answer.ms
            ])?;
            hours.insert((s.watch, hour(start)));
        }
        for (watch, event) in events {
            let (kind, state, since) = match event {
                Event::Lost { since } => (incident::Kind::Lost, 2, since),
                Event::Slow { since } => (incident::Kind::Slow, 1, since),
                Event::Back { until, .. } => {
                    end(&tx, *watch, incident::Kind::Lost, *until)?;
                    continue;
                }
                Event::Fast { until, .. } => {
                    end(&tx, *watch, incident::Kind::Slow, *until)?;
                    continue;
                }
            };
            tx.execute(
                "INSERT INTO outage (watch_id, kind, started, found) VALUES (?1, ?2, ?3, ?4)",
                params![watch, kind.code(), since, now],
            )?;
            // The rounds before it was sure belong to it as well.
            tx.execute(
                "UPDATE minute SET state = max(state, ?1)
                 WHERE watch_id = ?2 AND time > ?3 - seconds AND time <= ?4",
                params![state, watch, since, now],
            )?;
            hours.extend((hour(since - length)..=now).step_by(HOUR as usize).map(|h| (*watch, h)));
        }
        for (watch, hour) in hours {
            tx.prepare_cached(&format!(
                "INSERT OR REPLACE INTO hour SELECT watch_id, ?2, {SPAN} FROM minute
                 WHERE watch_id = ?1 AND time >= ?2 AND time < ?2 + 3600 GROUP BY watch_id"
            ))?
            .execute([watch, hour])?;
        }
        tx.execute("UPDATE service SET checked = ?1", [now])?;
        tx.commit()?;
        Ok(())
    }

    /// The last answer of every target of the site.
    pub fn latest(&self, site: i64) -> Result<HashMap<i64, Latest>> {
        let mut query = self.db.prepare_cached(
            "SELECT w.id, m.time + m.seconds, m.ms_sum, m.ms_count FROM watch w
             JOIN minute m ON m.watch_id = w.id
             AND m.time = (SELECT max(time) FROM minute WHERE watch_id = w.id)
             WHERE w.site_id = ?1",
        )?;
        let rows = query.query_map([site], |r| {
            let (sum, count): (u32, u32) = (r.get(2)?, r.get(3)?);
            let ms = (count > 0).then(|| (sum + count / 2) / count);
            Ok((r.get(0)?, Latest { time: r.get(1)?, ms }))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Minutes of every target of the site since `from`, put together in pieces of `length`
    /// seconds.
    pub fn recent(&self, site: i64, from: i64, length: i64) -> Result<HashMap<i64, Vec<Span>>> {
        let mut query = self.db.prepare_cached(&format!(
            "SELECT {SPAN}, watch_id FROM minute
             WHERE watch_id IN (SELECT id FROM watch WHERE site_id = ?1 AND active = 1)
             AND time >= ?2 GROUP BY watch_id, (time - ?2) / ?3"
        ))?;
        let mut out: HashMap<i64, Vec<Span>> = HashMap::new();
        let mut rows = query.query([site, from, length])?;
        while let Some(r) = rows.next()? {
            out.entry(r.get(7)?).or_default().push(span(r)?);
        }
        Ok(out)
    }

    /// What was measured of one target. Minutes when there are some for all of the time, else
    /// hours.
    pub fn spans(&self, watch: i64, from: i64, to: i64, now: i64) -> Result<Vec<Span>> {
        let sql = if from >= now - KEEP_MINUTES {
            "SELECT time, time + seconds, seconds, CASE state WHEN 2 THEN seconds ELSE 0 END,
             ms_sum, ms_count, ms_max FROM minute
             WHERE watch_id = ?1 AND time >= ?2 AND time < ?3 ORDER BY time"
        } else {
            "SELECT first, until, seconds, lost, ms_sum, ms_count, ms_max FROM hour
             WHERE watch_id = ?1 AND time >= ?2 AND time < ?3 ORDER BY time"
        };
        let mut query = self.db.prepare_cached(sql)?;
        let spans = query.query_map([watch, from, to], span)?;
        Ok(spans.collect::<rusqlite::Result<_>>()?)
    }

    /// Outages of the site that lasted until `since` or longer, and those that still wait for
    /// the user, the newest first.
    pub fn outages(&self, site: i64, since: i64) -> Result<Vec<Outage>> {
        let mut query = self.db.prepare_cached(
            "SELECT o.*, w.goal, w.device_id FROM outage o JOIN watch w ON w.id = o.watch_id
             WHERE w.site_id = ?1 AND (o.handled IS NULL OR o.ended IS NULL OR o.ended >= ?2)
             ORDER BY o.started DESC, o.id DESC",
        )?;
        let outages = query.query_map([site, since], outage)?;
        Ok(outages.collect::<rusqlite::Result<_>>()?)
    }

    pub fn handle_outages(&self, ids: &[i64], note: &str, now: i64) -> Result<()> {
        let sql = "UPDATE outage SET handled = ?1, note = ?2 WHERE id = ?3 AND handled IS NULL";
        for id in ids {
            self.db.execute(sql, params![now, note, id])?;
        }
        Ok(())
    }

    /// Remembers something that watching found out about the device with this address. False when
    /// it was known already, or there is no such device.
    pub fn add_finding(
        &self,
        site: i64,
        kind: findings::Kind,
        ip: Ipv4Addr,
        detail: &str,
        now: i64,
    ) -> Result<bool> {
        let added = self.db.execute(
            "INSERT INTO finding (device_id, kind, ip, detail, created)
             SELECT id, ?3, ?2, ?4, ?5 FROM device WHERE site_id = ?1 AND ip = ?2
             ORDER BY last_seen DESC LIMIT 1 ON CONFLICT DO NOTHING",
            params![site, u32::from(ip), kind.code(), detail, now],
        )?;
        Ok(added > 0)
    }

    /// Deletes what is too old. `keep_days` is for the hours and the outages.
    pub fn clean_history(&mut self, now: i64, keep_days: i64) -> Result<()> {
        let tx = self.db.transaction()?;
        tx.execute("DELETE FROM minute WHERE time < ?1", [now - KEEP_MINUTES])?;
        let old = now - keep_days * DAY;
        tx.execute("DELETE FROM hour WHERE time < ?1", [old])?;
        tx.execute("DELETE FROM outage WHERE ended < ?1", [old])?;
        tx.execute(
            "UPDATE outage SET handled = ?1 WHERE handled IS NULL AND ended < ?2",
            [now, now - WAIT],
        )?;
        tx.execute("DELETE FROM notice WHERE created < ?1", [now - KEEP_MINUTES])?;
        // Many small scans a day: only the last ones are worth their space.
        tx.execute(
            "DELETE FROM scan WHERE by_service = 1 AND ports = '' AND status <> 'running'
             AND started < ?1 AND EXISTS (SELECT 1 FROM scan s WHERE s.site_id = scan.site_id
             AND s.status = 'complete' AND s.id > scan.id)",
            [now - KEEP_MINUTES],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Deletes everything that was measured, and the outages.
    pub fn delete_history(&mut self) -> Result<()> {
        let tx = self.db.transaction()?;
        for table in ["minute", "hour", "outage", "notice"] {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// About how many bytes the history takes.
    pub fn history_size(&self) -> Result<u64> {
        let count = |table: &str| -> Result<i64> {
            let sql = format!("SELECT count(*) FROM {table}");
            Ok(self.db.query_row(&sql, [], |r| r.get(0))?)
        };
        // Measured with real tables: bytes per row with everything around it.
        Ok((count("minute")? * 22 + count("hour")? * 36 + count("outage")? * 60) as u64)
    }
}

fn end(tx: &Transaction, watch: i64, kind: incident::Kind, until: i64) -> Result<()> {
    tx.execute(
        "UPDATE outage SET ended = max(?1, started)
         WHERE watch_id = ?2 AND kind = ?3 AND ended IS NULL",
        params![until, watch, kind.code()],
    )?;
    Ok(())
}

fn read_notice(r: &Row) -> rusqlite::Result<Notice> {
    Ok(Notice {
        id: r.get("id")?,
        site: r.get("site_id")?,
        created: r.get("created")?,
        topic: r.get("topic")?,
        look: r.get("look")?,
        title: r.get("title")?,
        body: r.get("body")?,
        line: r.get("line")?,
        far: r.get("far")?,
        far_line: r.get("far_line")?,
    })
}

/// What is told.
impl Store {
    pub fn add_notice(&self, n: &Notice, way: Way) -> Result<()> {
        self.db.execute(
            "INSERT INTO notice (site_id, created, topic, look, title, body, line, far, far_line,
             held, shown, sent) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                n.site,
                n.created,
                n.topic,
                n.look,
                n.title,
                n.body,
                n.line,
                n.far,
                n.far_line,
                way.held,
                !way.windows,
                !way.telegram
            ],
        )?;
        Ok(())
    }

    fn notices(&self, filter: &str, value: i64) -> Result<Vec<Notice>> {
        let sql = format!("SELECT * FROM notice WHERE {filter} ORDER BY id");
        let mut query = self.db.prepare_cached(&sql)?;
        let notices = query.query_map([value], read_notice)?;
        Ok(notices.collect::<rusqlite::Result<_>>()?)
    }

    /// Notices for Windows that are not shown yet. Old ones are left out.
    pub fn notices_to_show(&self, now: i64) -> Result<Vec<Notice>> {
        self.notices("shown = 0 AND held = 0 AND created > ?1 - 86400", now)
    }

    pub fn notice_shown(&self, id: i64) -> Result<()> {
        self.db.execute("UPDATE notice SET shown = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Notices for Telegram that did not go out yet.
    pub fn notices_to_send(&self, now: i64) -> Result<Vec<Notice>> {
        self.notices("sent = 0 AND held = 0 AND created > ?1", now - SEND_WITHIN)
    }

    pub fn notice_sent(&self, id: i64) -> Result<()> {
        self.db.execute("UPDATE notice SET sent = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    /// What was kept back in the quiet hours. Of several notices about one thing only the last
    /// one is given. They are not kept any more after this.
    pub fn take_held(&mut self, site: i64) -> Result<Vec<Notice>> {
        let mut all = self.notices("held = 1 AND site_id = ?1", site)?;
        self.db.execute("DELETE FROM notice WHERE held = 1 AND site_id = ?1", [site])?;
        let last: HashMap<String, i64> = all.iter().map(|n| (n.topic.clone(), n.id)).collect();
        all.retain(|n| last[&n.topic] == n.id);
        Ok(all)
    }
}

/// How the service, the window and the tray talk to each other.
impl Store {
    /// Changes whenever another program changed the database.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.db.query_row("PRAGMA data_version", [], |r| r.get(0))?)
    }

    pub fn service(&self) -> Result<Service> {
        let mut query = self.db.prepare_cached("SELECT * FROM service")?;
        Ok(query.query_row([], |r| {
            let state: String = r.get("state")?;
            let (done, total): (i64, i64) = (r.get("done")?, r.get("total")?);
            let next_scan: i64 = r.get("next_scan")?;
            Ok(Service {
                version: r.get("version")?,
                started: r.get("started")?,
                alive: r.get("alive")?,
                state: State::ALL.into_iter().find(|s| s.code() == state).unwrap_or_default(),
                site: r.get("site_id")?,
                checked: r.get("checked")?,
                done: done as usize,
                total: total as usize,
                next_scan: how(&r.get::<_, String>("next_how")?).map(|how| (next_scan, how)),
                revision: r.get("revision")?,
                paused_until: r.get("paused_until")?,
                silent_until: r.get("silent_until")?,
                word: r.get("word")?,
            })
        })?)
    }

    pub fn service_started(&self, version: &str, now: i64) -> Result<()> {
        let sql = "UPDATE service SET version = ?1, started = ?2, alive = ?2, scan_wanted = 0";
        self.db.execute(sql, params![version, now])?;
        Ok(())
    }

    pub fn beat(&self, now: i64, b: Beat) -> Result<()> {
        self.db.execute(
            "UPDATE service SET alive = ?1, state = ?2, site_id = ?3, done = ?4, total = ?5,
             next_scan = ?6, next_how = ?7",
            params![
                now,
                b.state.code(),
                b.site,
                b.done as i64,
                b.total as i64,
                b.next_scan.map_or(0, |(time, _)| time),
                b.next_scan.map_or("", |(_, how)| how.code())
            ],
        )?;
        Ok(())
    }

    /// Tells the window that there is something new.
    pub fn bump(&self) -> Result<()> {
        self.db.execute("UPDATE service SET revision = revision + 1", [])?;
        Ok(())
    }

    /// Nothing is asked, scanned or told until then. 0 goes on at once.
    pub fn pause(&self, until: i64) -> Result<()> {
        self.db.execute("UPDATE service SET paused_until = ?1", [until])?;
        Ok(())
    }

    /// Nothing is told until then.
    pub fn silence(&self, until: i64) -> Result<()> {
        self.db.execute("UPDATE service SET silent_until = ?1", [until])?;
        Ok(())
    }

    /// Asks the service for a full scan of the site it watches.
    pub fn want_scan(&self) -> Result<()> {
        self.db.execute("UPDATE service SET scan_wanted = 1", [])?;
        Ok(())
    }

    /// True once after [`Store::want_scan`].
    pub fn take_wanted_scan(&self) -> Result<bool> {
        let sql = "UPDATE service SET scan_wanted = 0 WHERE scan_wanted = 1";
        Ok(self.db.execute(sql, [])? > 0)
    }

    /// Says that this program scans now, or that it still does. False when the other one scans.
    pub fn claim_scan(&self, now: i64) -> Result<bool> {
        let mine = self.owner == Owner::Service;
        let changed = self.db.execute(
            "UPDATE scanning SET by_service = ?1, until = ?2 + ?3
             WHERE by_service = ?1 OR until <= ?2",
            params![mine, now, CLAIM],
        )?;
        Ok(changed > 0)
    }

    /// The scan of this program that runs at the site.
    pub fn running_scan(&self, site: i64) -> Result<Option<i64>> {
        let sql = "SELECT max(id) FROM scan
                   WHERE site_id = ?1 AND by_service = ?2 AND status = 'running'";
        let mine = self.owner == Owner::Service;
        Ok(self.db.query_row(sql, params![site, mine], |r| r.get(0))?)
    }

    pub fn release_scan(&self) -> Result<()> {
        let mine = self.owner == Owner::Service;
        self.db.execute("UPDATE scanning SET until = 0 WHERE by_service = ?1", [mine])?;
        Ok(())
    }

    /// Does the other program scan now?
    pub fn other_scans(&self, now: i64) -> Result<bool> {
        let mine = self.owner == Owner::Service;
        let sql = "SELECT by_service <> ?1 AND until > ?2 FROM scanning";
        Ok(self.db.query_row(sql, params![mine, now], |r| r.get(0))?)
    }
}
