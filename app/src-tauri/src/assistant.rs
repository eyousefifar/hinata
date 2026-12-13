//! The day-management store: tasks, events, memories, alarms in local
//! SQLite. Device-local by design (works offline, private); no sync.
//! Datetimes are RFC-3339 strings in the local offset.

use chrono::{Duration, Local};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

pub struct AssistantStore {
    conn: Mutex<Connection>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Task {
    pub id: i64,
    pub title: String,
    pub notes: Option<String>,
    pub due_at: Option<String>,
    pub priority: i64,
    pub status: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Event {
    pub id: i64,
    pub title: String,
    pub starts_at: String,
    pub ends_at: Option<String>,
    pub location: Option<String>,
    pub notes: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Memory {
    pub id: i64,
    pub content: String,
    pub created_at: String,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Alarm {
    pub id: i64,
    pub fire_at: String,
    pub message: String,
    pub repeat: String, // none | daily | weekly
    pub status: String, // armed | fired | cancelled
    pub created_at: String,
}

/// One focus session. At most one is `active` — enforced by a partial unique
/// index, so a restart (or a double-tap) cannot create two.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct FocusSession {
    pub id: i64,
    pub task_id: Option<i64>,
    pub label: Option<String>,
    pub planned_minutes: i64,
    pub started_at: String,
    pub ended_at: Option<String>,
    pub status: String, // active | done
    pub distractions: i64,
    pub note: Option<String>,
}

impl FocusSession {
    /// Whole minutes spent, capped at now for an active session.
    pub fn elapsed_minutes(&self) -> i64 {
        let Ok(start) = chrono::DateTime::<chrono::FixedOffset>::parse_from_rfc3339(&self.started_at)
        else {
            return 0;
        };
        let end = self
            .ended_at
            .as_deref()
            .and_then(|s| chrono::DateTime::<chrono::FixedOffset>::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Local))
            .unwrap_or_else(Local::now);
        let secs = end.signed_duration_since(start).num_seconds().max(0);
        secs / 60
    }

    /// Compact, speakable summary. No HTML, no markdown.
    pub fn summary(&self) -> String {
        let what = self
            .label
            .as_deref()
            .filter(|l| !l.trim().is_empty())
            .map(|l| format!(" on {l}"))
            .unwrap_or_default();
        let spent = self.elapsed_minutes();
        let state = if self.status == "active" {
            let left = (self.planned_minutes - spent).max(0);
            format!("{spent} of {} min ({left} left)", self.planned_minutes)
        } else {
            format!("{spent} min, planned {}", self.planned_minutes)
        };
        let d = self.distractions;
        let distract = match d {
            0 => "no distractions".to_string(),
            1 => "1 distraction".to_string(),
            n => format!("{n} distractions"),
        };
        format!("focus{what}: {state}, {distract}")
    }
}

/// Everything the day view and a `DayQuery` answer need, in one read.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct DaySnapshot {
    pub now: String,
    pub open_tasks: Vec<Task>,
    pub overdue_tasks: Vec<Task>,
    pub events_today: Vec<Event>,
    pub next_alarms: Vec<Alarm>,
    pub focus: Option<FocusSession>,
    pub recent_memories: Vec<Memory>,
}

impl DaySnapshot {
    /// Plain-text rendering for the prompt and the day panel. Each section is
    /// omitted when empty so a quiet day stays short.
    // Stage 6 injects this into `DayQuery` prompts (ADR-017).
    #[allow(dead_code)]
    pub fn render(&self) -> String {
        let mut out = Vec::new();
        if let Some(f) = &self.focus {
            out.push(format!("Focus: {}", f.summary()));
        }
        if self.open_tasks.is_empty() {
            out.push("Tasks: none open".into());
        } else {
            out.push(format!("Tasks: {} open", self.open_tasks.len()));
            for t in self.open_tasks.iter().take(8) {
                let due = t.due_at.as_deref().map(|d| format!(" (due {d})")).unwrap_or_default();
                let late = if self.overdue_tasks.iter().any(|o| o.id == t.id) { " [overdue]" } else { "" };
                out.push(format!("- #{} {}{due}{late}", t.id, t.title));
            }
        }
        if !self.events_today.is_empty() {
            out.push(format!("Events today: {}", self.events_today.len()));
            for e in self.events_today.iter().take(8) {
                out.push(format!("- #{} {} at {}", e.id, e.title, e.starts_at));
            }
        }
        if !self.next_alarms.is_empty() {
            out.push(format!("Alarms: {}", self.next_alarms.len()));
            for a in self.next_alarms.iter().take(3) {
                out.push(format!("- #{} {} at {}", a.id, a.message, a.fire_at));
            }
        }
        if !self.recent_memories.is_empty() {
            out.push("Recent notes:".into());
            for m in self.recent_memories.iter().take(5) {
                out.push(format!("- {}", m.content));
            }
        }
        out.join("\n")
    }
}


const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS tasks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  notes TEXT,
  due_at TEXT,
  priority INTEGER NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'open',
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  title TEXT NOT NULL,
  starts_at TEXT NOT NULL,
  ends_at TEXT,
  location TEXT,
  notes TEXT
);
CREATE TABLE IF NOT EXISTS memories (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  content TEXT NOT NULL,
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS alarms (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  fire_at TEXT NOT NULL,
  message TEXT NOT NULL,
  repeat TEXT NOT NULL DEFAULT 'none',
  status TEXT NOT NULL DEFAULT 'armed',
  created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS focus_sessions (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  task_id INTEGER,
  label TEXT,
  planned_minutes INTEGER NOT NULL,
  started_at TEXT NOT NULL,
  ended_at TEXT,
  status TEXT NOT NULL DEFAULT 'active',
  distractions INTEGER NOT NULL DEFAULT 0,
  note TEXT
);
-- ADR-017: one active session at a time, guaranteed by the database.
CREATE UNIQUE INDEX IF NOT EXISTS one_active_focus
  ON focus_sessions(status) WHERE status = 'active';
";

fn now() -> String {
    Local::now().to_rfc3339()
}

fn parse_local(s: &str) -> Option<chrono::DateTime<Local>> {
    chrono::DateTime::<chrono::FixedOffset>::parse_from_rfc3339(s)
        .ok()
        .map(|d| d.with_timezone(&Local))
}

const FOCUS_SELECT: &str = concat!(
    "SELECT id, task_id, label, planned_minutes, started_at, ended_at, status, ",
    "distractions, note FROM focus_sessions"
);

fn focus_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<FocusSession> {
    Ok(FocusSession {
        id: r.get(0)?,
        task_id: r.get(1)?,
        label: r.get(2)?,
        planned_minutes: r.get(3)?,
        started_at: r.get(4)?,
        ended_at: r.get(5)?,
        status: r.get(6)?,
        distractions: r.get(7)?,
        note: r.get(8)?,
    })
}


impl AssistantStore {
    pub fn open(path: &str) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        // The engine and the alarm scheduler share the file; wait instead of
        // erroring when the other side holds the write lock.
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(SCHEMA)?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        let conn = Connection::open_in_memory().expect("in-memory db");
        conn.execute_batch(SCHEMA).expect("schema");
        Self { conn: Mutex::new(conn) }
    }

    // ---- tasks -------------------------------------------------------------

    pub fn add_task(
        &self,
        title: &str,
        notes: Option<&str>,
        due_at: Option<&str>,
        priority: i64,
    ) -> rusqlite::Result<Task> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO tasks (title, notes, due_at, priority, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![title, notes, due_at, priority, now()],
        )?;
        let id = conn.last_insert_rowid();
        Ok(Task {
            id,
            title: title.into(),
            notes: notes.map(String::from),
            due_at: due_at.map(String::from),
            priority,
            status: "open".into(),
            created_at: now(),
        })
    }

    pub fn list_tasks(&self, open_only: bool) -> rusqlite::Result<Vec<Task>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, notes, due_at, priority, status, created_at FROM tasks \
             WHERE (?1 = 0 OR status = 'open') ORDER BY status DESC, due_at IS NULL, due_at, priority DESC, id DESC",
        )?;
        let rows = stmt.query_map(params![open_only as i64], |r| {
            Ok(Task {
                id: r.get(0)?,
                title: r.get(1)?,
                notes: r.get(2)?,
                due_at: r.get(3)?,
                priority: r.get(4)?,
                status: r.get(5)?,
                created_at: r.get(6)?,
            })
        })?;
        rows.collect()
    }

    pub fn complete_task(&self, id: i64) -> rusqlite::Result<usize> {
        let conn = self.conn.lock().unwrap();
        conn.execute("UPDATE tasks SET status='done' WHERE id=?1", params![id])
    }

    // ---- events ------------------------------------------------------------

    pub fn add_event(
        &self,
        title: &str,
        starts_at: &str,
        ends_at: Option<&str>,
        location: Option<&str>,
        notes: Option<&str>,
    ) -> rusqlite::Result<Event> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO events (title, starts_at, ends_at, location, notes) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![title, starts_at, ends_at, location, notes],
        )?;
        Ok(Event {
            id: conn.last_insert_rowid(),
            title: title.into(),
            starts_at: starts_at.into(),
            ends_at: ends_at.map(String::from),
            location: location.map(String::from),
            notes: notes.map(String::from),
        })
    }

    pub fn list_events_between(&self, from: &str, to: &str) -> rusqlite::Result<Vec<Event>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, title, starts_at, ends_at, location, notes FROM events \
             WHERE starts_at >= ?1 AND starts_at <= ?2 ORDER BY starts_at",
        )?;
        let rows = stmt.query_map(params![from, to], |r| {
            Ok(Event {
                id: r.get(0)?,
                title: r.get(1)?,
                starts_at: r.get(2)?,
                ends_at: r.get(3)?,
                location: r.get(4)?,
                notes: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    // ---- memories ----------------------------------------------------------

    pub fn remember(&self, content: &str) -> rusqlite::Result<Memory> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO memories (content, created_at) VALUES (?1, ?2)",
            params![content, now()],
        )?;
        Ok(Memory {
            id: conn.last_insert_rowid(),
            content: content.into(),
            created_at: now(),
        })
    }

    /// Fuzzy recall: LIKE over words + most recent first. Local only; no
    /// embeddings or sync.
    pub fn recall(&self, query: &str, limit: usize) -> rusqlite::Result<Vec<Memory>> {
        let conn = self.conn.lock().unwrap();
        let like = format!(
            "%{}%",
            query
                .split_whitespace()
                .next()
                .unwrap_or(query)
        );
        let mut stmt = conn.prepare(
            "SELECT id, content, created_at FROM memories \
             WHERE content LIKE ?1 ORDER BY id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![like, limit as i64], |r| {
            Ok(Memory { id: r.get(0)?, content: r.get(1)?, created_at: r.get(2)? })
        })?;
        rows.collect()
    }

    // ---- alarms ------------------------------------------------------------

    pub fn set_alarm(
        &self,
        fire_at: &str,
        message: &str,
        repeat: &str,
    ) -> rusqlite::Result<Alarm> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO alarms (fire_at, message, repeat, status, created_at) VALUES (?1, ?2, ?3, 'armed', ?4)",
            params![fire_at, message, repeat, now()],
        )?;
        Ok(Alarm {
            id: conn.last_insert_rowid(),
            fire_at: fire_at.into(),
            message: message.into(),
            repeat: repeat.into(),
            status: "armed".into(),
            created_at: now(),
        })
    }

    pub fn list_alarms(&self, armed_only: bool) -> rusqlite::Result<Vec<Alarm>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, fire_at, message, repeat, status, created_at FROM alarms \
             WHERE (?1 = 0 OR status = 'armed') ORDER BY fire_at",
        )?;
        let rows = stmt.query_map(params![armed_only as i64], |r| {
            Ok(Alarm {
                id: r.get(0)?,
                fire_at: r.get(1)?,
                message: r.get(2)?,
                repeat: r.get(3)?,
                status: r.get(4)?,
                created_at: r.get(5)?,
            })
        })?;
        rows.collect()
    }

    /// Due alarms = armed and fire_at <= now. Stored timestamps may carry
    /// any UTC offset (the model writes them), so they are parsed and
    /// compared as instants — a lexical compare fired hours off across
    /// mixed offsets. Unparseable entries are skipped and logged rather
    /// than fired blind.
    pub fn fire_due_alarms(&self) -> rusqlite::Result<Vec<Alarm>> {
        let now = Local::now();
        let armed = {
            let conn = self.conn.lock().unwrap();
            let mut stmt = conn.prepare(
                "SELECT id, fire_at, message, repeat FROM alarms WHERE status='armed' ORDER BY fire_at",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        let mut fired = Vec::new();
        {
            let conn = self.conn.lock().unwrap();
            for (id, fire_at, message, repeat) in armed {
                let Ok(due_at) =
                    chrono::DateTime::<chrono::FixedOffset>::parse_from_rfc3339(&fire_at)
                        .map(|dt| dt.with_timezone(&Local))
                else {
                    crate::app_log(&format!(
                        "[assistant] alarm #{id} has unparseable fire_at {fire_at:?} — skipped"
                    ));
                    continue;
                };
                if due_at > now {
                    continue;
                }
                conn.execute(
                    "UPDATE alarms SET status='fired' WHERE id=?1",
                    params![id],
                )?;
                if repeat != "none" {
                    let step = match repeat.as_str() {
                        "daily" => Duration::days(1),
                        "weekly" => Duration::weeks(1),
                        _ => Duration::zero(),
                    };
                    let mut next = due_at + step;
                    // skip past occurrences for repeating alarms
                    while next <= now {
                        next += step;
                    }
                    conn.execute(
                        "INSERT INTO alarms (fire_at, message, repeat, status, created_at) VALUES (?1, ?2, ?3, 'armed', ?4)",
                        params![next.to_rfc3339(), message, repeat, now.to_rfc3339()],
                    )?;
                }
                fired.push(Alarm {
                    id,
                    fire_at,
                    message,
                    repeat,
                    status: "fired".into(),
                    created_at: now.to_rfc3339(),
                });
            }
        }
        Ok(fired)
    }

    // ---- focus -------------------------------------------------------------

    pub fn active_focus(&self) -> rusqlite::Result<Option<FocusSession>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            &format!("{FOCUS_SELECT} WHERE status='active' ORDER BY id DESC LIMIT 1"),
            [],
            focus_from_row,
        )
        .optional()
    }

    /// Start a session. Refuses when one is already active or when the task
    /// link does not exist — the model should be told why, not guess.
    pub fn start_focus(
        &self,
        task_id: Option<i64>,
        label: Option<&str>,
        planned_minutes: i64,
    ) -> anyhow::Result<FocusSession> {
        if planned_minutes <= 0 {
            anyhow::bail!("planned_minutes must be positive");
        }
        let conn = self.conn.lock().unwrap();
        let existing = conn
            .query_row(
                &format!("{FOCUS_SELECT} WHERE status='active' LIMIT 1"),
                [],
                focus_from_row,
            )
            .optional()?;
        if let Some(f) = existing {
            anyhow::bail!("a focus session is already active — {}", f.summary());
        }
        if let Some(id) = task_id {
            let n: i64 = conn.query_row(
                "SELECT COUNT(*) FROM tasks WHERE id=?1",
                params![id],
                |r| r.get(0),
            )?;
            if n == 0 {
                anyhow::bail!("no task #{id}");
            }
        }
        let started_at = now();
        conn.execute(
            "INSERT INTO focus_sessions (task_id, label, planned_minutes, started_at) \
             VALUES (?1, ?2, ?3, ?4)",
            params![task_id, label, planned_minutes, started_at],
        )?;
        Ok(FocusSession {
            id: conn.last_insert_rowid(),
            task_id,
            label: label.map(String::from),
            planned_minutes,
            started_at,
            ended_at: None,
            status: "active".into(),
            distractions: 0,
            note: None,
        })
    }

    pub fn log_distraction(&self) -> anyhow::Result<FocusSession> {
        let conn = self.conn.lock().unwrap();
        let id: Option<i64> = conn
            .query_row("SELECT id FROM focus_sessions WHERE status='active' LIMIT 1", [], |r| {
                r.get(0)
            })
            .optional()?;
        let Some(id) = id else {
            anyhow::bail!("no active focus session");
        };
        conn.execute(
            "UPDATE focus_sessions SET distractions = distractions + 1 WHERE id=?1",
            params![id],
        )?;
        Ok(conn.query_row(&format!("{FOCUS_SELECT} WHERE id=?1"), params![id], focus_from_row)?)
    }

    pub fn end_focus(
        &self,
        note: Option<&str>,
        complete_task: bool,
    ) -> anyhow::Result<FocusSession> {
        let conn = self.conn.lock().unwrap();
        let active: Option<(i64, Option<i64>)> = conn
            .query_row(
                "SELECT id, task_id FROM focus_sessions WHERE status='active' LIMIT 1",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let Some((id, task_id)) = active else {
            anyhow::bail!("no active focus session");
        };
        conn.execute(
            "UPDATE focus_sessions SET status='done', ended_at=?1, note=COALESCE(?2, note) \
             WHERE id=?3",
            params![now(), note, id],
        )?;
        if let (true, Some(tid)) = (complete_task, task_id) {
            conn.execute("UPDATE tasks SET status='done' WHERE id=?1", params![tid])?;
        }
        Ok(conn.query_row(&format!("{FOCUS_SELECT} WHERE id=?1"), params![id], focus_from_row)?)
    }

    // ---- day snapshot ------------------------------------------------------

    /// One read for the day panel and for `DayQuery` prompt injection
    /// (ADR-017). Bounded: 3 alarms, 5 recent notes; tasks/events render
    /// capped in `DaySnapshot::render`.
    pub fn day_snapshot(&self) -> anyhow::Result<DaySnapshot> {
        let now_dt = Local::now();
        let start = now_dt
            .date_naive()
            .and_hms_opt(0, 0, 0)
            .and_then(|d| d.and_local_timezone(Local).single())
            .unwrap_or(now_dt);
        let end = start + Duration::days(1);
        let stamp = |d: &chrono::DateTime<Local>| d.format("%Y-%m-%dT%H:%M:%S%:z").to_string();

        let open_tasks = self.list_tasks(true)?;
        let overdue_tasks: Vec<Task> = open_tasks
            .iter()
            .filter(|t| {
                t.due_at
                    .as_deref()
                    .and_then(parse_local)
                    .is_some_and(|d| d < now_dt)
            })
            .cloned()
            .collect();
        Ok(DaySnapshot {
            now: now_dt.to_rfc3339(),
            open_tasks,
            overdue_tasks,
            events_today: self.list_events_between(&stamp(&start), &stamp(&end))?,
            next_alarms: self.list_alarms(true)?.into_iter().take(3).collect(),
            focus: self.active_focus()?,
            recent_memories: self.recall("", 5)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_round_trip() {
        let s = AssistantStore::in_memory();
        let t = s.add_task("call dentist", Some("cleaning"), None, 1).unwrap();
        assert_eq!(t.status, "open");
        let open = s.list_tasks(true).unwrap();
        assert_eq!(open.len(), 1);
        s.complete_task(t.id).unwrap();
        assert!(s.list_tasks(true).unwrap().is_empty());
        assert_eq!(s.list_tasks(false).unwrap()[0].status, "done");
    }

    #[test]
    fn events_in_range() {
        let s = AssistantStore::in_memory();
        s.add_event("standup", "2026-10-26T09:00:00+03:00", None, None, None).unwrap();
        s.add_event("retro", "2026-10-28T17:00:00+03:00", None, None, None).unwrap();
        let day = s.list_events_between("2026-10-26T00:00:00+03:00", "2026-10-26T23:59:00+03:00").unwrap();
        assert_eq!(day.len(), 1);
        assert_eq!(day[0].title, "standup");
    }

    #[test]
    fn remember_and_recall() {
        let s = AssistantStore::in_memory();
        s.remember("my sister's birthday is June 3").unwrap();
        s.remember("I prefer window seats").unwrap();
        let hits = s.recall("birthday", 5).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].content.contains("birthday"));
    }

    #[test]
    fn alarms_fire_once_and_repeat_forward() {
        let s = AssistantStore::in_memory();
        let past = (Local::now() - Duration::minutes(5)).to_rfc3339();
        s.set_alarm(&past, "stretch", "none").unwrap();
        let fired = s.fire_due_alarms().unwrap();
        assert_eq!(fired.len(), 1);
        assert_eq!(fired[0].message, "stretch");
        assert!(s.fire_due_alarms().unwrap().is_empty(), "must not refire");
    }

    #[test]
    fn repeating_alarm_reschedules_past_occurrences() {
        let s = AssistantStore::in_memory();
        let past = (Local::now() - Duration::hours(30)).to_rfc3339();
        s.set_alarm(&past, "meds", "daily").unwrap();
        let fired = s.fire_due_alarms().unwrap();
        assert_eq!(fired.len(), 1);
        let armed = s.list_alarms(true).unwrap();
        assert_eq!(armed.len(), 1, "rescheduled");
        let next = chrono::DateTime::<chrono::FixedOffset>::parse_from_rfc3339(&armed[0].fire_at)
            .unwrap()
            .with_timezone(&Local);
        assert!(next > Local::now(), "next occurrence must be in the future");
        assert!((next - Local::now()) < Duration::hours(25));
    }

    #[test]
    fn utc_stamped_alarms_fire_by_instant_not_lexical() {        // The model writes fire_at with arbitrary offsets (observed: Z).
        // A Z-stamped time sorts *before* the local (+03:30) now string
        // while still hours in the future — the old lexical compare fired
        // it early.
        let s = AssistantStore::in_memory();
        let utc = |offset_h: i64| {
            (Local::now() + Duration::hours(offset_h))
                .with_timezone(&chrono::Utc)
                .format("%Y-%m-%dT%H:%M:%SZ")
                .to_string()
        };
        let stamp = |s: &AssistantStore, fire_at: &str, msg: &str| {
            s.conn.lock().unwrap().execute(
                "INSERT INTO alarms (fire_at, message, repeat, status, created_at) \
                 VALUES (?1, ?2, 'none', 'armed', 'x')",
                params![fire_at, msg],
            ).unwrap();
        };
        stamp(&s, &utc(-1), "past");
        stamp(&s, &utc(2), "future");
        let fired = s.fire_due_alarms().unwrap();
        assert_eq!(fired.len(), 1, "only the truly-past alarm fires: {fired:?}");
        assert_eq!(fired[0].message, "past");
        assert!(s.fire_due_alarms().unwrap().is_empty(), "must not refire");
    }

    #[test]
    fn focus_start_distract_end_round_trip() {
        let s = AssistantStore::in_memory();
        let f = s.start_focus(None, Some("the report"), 25).unwrap();
        assert_eq!(f.status, "active");
        assert_eq!(f.distractions, 0);

        let active = s.active_focus().unwrap().expect("active session");
        assert_eq!(active.id, f.id);

        s.log_distraction().unwrap();
        let after = s.log_distraction().unwrap();
        assert_eq!(after.distractions, 2);

        let done = s.end_focus(Some("shipped the draft"), false).unwrap();
        assert_eq!(done.status, "done");
        assert!(done.ended_at.is_some());
        assert_eq!(done.distractions, 2);
        assert!(
            done.summary().contains("2 distractions"),
            "summary: {}",
            done.summary()
        );
        assert!(s.active_focus().unwrap().is_none(), "no active session after end");
        assert!(s.log_distraction().is_err(), "cannot distract without a session");
    }

    #[test]
    fn only_one_focus_session_can_be_active() {
        let s = AssistantStore::in_memory();
        s.start_focus(None, Some("first"), 25).unwrap();
        let err = s.start_focus(None, Some("second"), 25).unwrap_err();
        assert!(
            err.to_string().contains("already active"),
            "unexpected error: {err}"
        );
        // The database index is the second line of defence: even a direct
        // insert cannot create a second active row.
        let direct = s.conn.lock().unwrap().execute(
            "INSERT INTO focus_sessions (planned_minutes, started_at, status) \
             VALUES (10, 'x', 'active')",
            [],
        );
        assert!(direct.is_err(), "partial unique index must reject a second active row");
    }

    #[test]
    fn focus_session_survives_reopen() {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("hinata-focus-{nanos}.db"));
        let path_str = path.to_string_lossy().to_string();
        {
            let s = AssistantStore::open(&path_str).unwrap();
            s.start_focus(None, Some("deep work"), 50).unwrap();
            s.log_distraction().unwrap();
        }
        let s = AssistantStore::open(&path_str).unwrap();
        let active = s.active_focus().unwrap().expect("session survives restart");
        assert_eq!(active.label.as_deref(), Some("deep work"));
        assert_eq!(active.distractions, 1);
        assert_eq!(active.planned_minutes, 50);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn start_focus_rejects_unknown_task() {
        let s = AssistantStore::in_memory();
        let err = s.start_focus(Some(99), Some("x"), 25).unwrap_err();
        assert!(err.to_string().contains("no task #99"), "unexpected: {err}");
    }

    #[test]
    fn ending_focus_can_complete_the_linked_task() {
        let s = AssistantStore::in_memory();
        let t = s.add_task("write the draft", None, None, 0).unwrap();
        s.start_focus(Some(t.id), None, 25).unwrap();
        s.end_focus(None, true).unwrap();
        let tasks = s.list_tasks(false).unwrap();
        assert_eq!(tasks[0].status, "done", "linked task completes on end");
    }

    #[test]
    fn day_snapshot_marks_overdue_and_renders() {
        let s = AssistantStore::in_memory();
        let past = (Local::now() - Duration::hours(3)).to_rfc3339();
        let future = (Local::now() + Duration::hours(5)).to_rfc3339();
        s.add_task("late thing", None, Some(&past), 0).unwrap();
        s.add_task("later thing", None, Some(&future), 0).unwrap();
        s.remember("likes oat milk").unwrap();
        s.start_focus(None, Some("writing"), 30).unwrap();

        let snap = s.day_snapshot().unwrap();
        assert_eq!(snap.open_tasks.len(), 2);
        assert_eq!(snap.overdue_tasks.len(), 1);
        assert_eq!(snap.overdue_tasks[0].title, "late thing");
        assert!(snap.focus.is_some());
        assert_eq!(snap.recent_memories.len(), 1);

        let text = snap.render();
        assert!(text.contains("late thing") && text.contains("[overdue]"), "{text}");
        assert!(text.contains("later thing") && !text.contains("later thing [overdue]"), "{text}");
        assert!(text.contains("likes oat milk"), "{text}");
        assert!(text.contains("Focus:"), "{text}");
    }
}
