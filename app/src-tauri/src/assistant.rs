//! The day-management store: tasks, events, memories, alarms in local
//! SQLite. Mac-local first (works offline, private); Stage 2 adds sixpath
//! sync. Datetimes are RFC-3339 strings in the local offset.

use chrono::{Duration, Local};
use rusqlite::{Connection, params};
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
";

fn now() -> String {
    Local::now().to_rfc3339()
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

    /// Fuzzy recall: LIKE over words + most recent first. Semantic search
    /// arrives with Stage 2 (sixpath embeddings).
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
                        next = next + step;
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
    fn utc_stamped_alarms_fire_by_instant_not_lexical() {
        // The model writes fire_at with arbitrary offsets (observed: Z).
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
}
