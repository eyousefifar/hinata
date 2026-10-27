//! The rig tools: web search (SearXNG), page fetch, current time, and the
//! nine AssistantStore-backed day tools. The store tools share one shape —
//! typed args, a JSON schema, and a closure over the SQLite store on the
//! blocking pool — so `store_tool!` generates the plumbing; the
//! model-facing surface (name, description, schema, formatting) stays
//! explicit per tool. Before the macro, that plumbing was copied nine
//! times and drifted.

use crate::assistant::AssistantStore;
use chrono::Local;
use rig::prelude::*;
use rig::tool::ToolContext;
use serde::Deserialize;
use std::sync::Arc as StdArc;

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub(crate) struct ToolFailure(String);

fn tool_failure<E: std::fmt::Display>(e: E) -> ToolFailure {
    ToolFailure(e.to_string())
}

#[derive(Deserialize)]
pub struct SearchArgs {
    query: String,
}

#[derive(Clone)]
pub(crate) struct WebSearchTool {
    /// SearXNG JSON endpoint base, e.g. http://127.0.0.1:18088
    pub base_url: String,
}

impl WebSearchTool {
    /// GET + top-5 formatted results from SearXNG's JSON API.
    async fn search(&self, query: &str) -> anyhow::Result<String> {
        #[derive(serde::Deserialize)]
        struct R {
            title: String,
            url: String,
            #[serde(default)]
            content: String,
        }
        #[derive(serde::Deserialize)]
        struct SearxResponse {
            #[serde(default)]
            results: Vec<R>,
        }
        let resp: SearxResponse = crate::http::http()
            .get(format!("{}/search", self.base_url))
            .query(&[("q", query), ("format", "json"), ("language", "en")])
            .timeout(std::time::Duration::from_secs(10))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let mut out = String::new();
        for (i, r) in resp.results.iter().take(5).enumerate() {
            out.push_str(&format!("{}. {}\n   {}\n   {}\n", i + 1, r.title, r.url, r.content));
        }
        Ok(if out.is_empty() { "no results".into() } else { out })
    }
}

impl Tool for WebSearchTool {
    const NAME: &'static str = "web_search";
    type Error = ToolFailure;
    type Args = SearchArgs;
    type Output = String;

    fn description(&self) -> String {
        "Search the web for current information. Returns the top results \
         with title, url and snippet."
            .into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "query": { "type": "string", "description": "The search query" }
            },
            "required": ["query"]
        })
    }

    async fn call(&self, _ctx: &mut ToolContext, args: Self::Args) -> Result<String, ToolFailure> {
        self.search(&args.query).await.map_err(tool_failure)
    }
}

#[derive(Deserialize)]
pub struct UrlArgs {
    url: String,
}

#[derive(Clone, Default)]
pub(crate) struct FetchPageTool;

impl Tool for FetchPageTool {
    const NAME: &'static str = "fetch_page";
    type Error = ToolFailure;
    type Args = UrlArgs;
    type Output = String;

    fn description(&self) -> String {
        "Fetch a web page and return its readable text without HTML.".into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "url": { "type": "string", "description": "The page URL" }
            },
            "required": ["url"]
        })
    }

    async fn call(&self, _ctx: &mut ToolContext, args: Self::Args) -> Result<String, ToolFailure> {
        let html = crate::http::http()
            .get(&args.url)
            .timeout(std::time::Duration::from_secs(12))
            .send()
            .await
            .map_err(tool_failure)?
            .error_for_status()
            .map_err(tool_failure)?
            .text()
            .await
            .map_err(tool_failure)?;
        Ok(crate::agent::text::html_to_text(&html, 8000))
    }
}

#[derive(Deserialize)]
pub struct EmptyArgs {}

#[derive(Clone, Default)]
pub(crate) struct CurrentTimeTool;

impl Tool for CurrentTimeTool {
    const NAME: &'static str = "current_time";
    type Error = ToolFailure;
    type Args = EmptyArgs;
    type Output = String;

    fn description(&self) -> String {
        "Get the current local date and time.".into()
    }

    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({ "type": "object", "properties": {} })
    }

    async fn call(&self, _ctx: &mut ToolContext, _args: Self::Args) -> Result<String, ToolFailure> {
        // No child process, no clock syscall beyond chrono's cached TZ: the
        // `date` spawn this replaced cost a fork per tool call.
        Ok(Local::now().format("%Y-%m-%d %H:%M:%S %A %Z").to_string())
    }
}

// ---- day-management tools (AssistantStore-backed) --------------------------
//
// One small tool per verb; all of them delegate to the SQLite store on a
// blocking thread. Args are JSON the model writes — keep the shapes tiny and
// let Rust compute datetimes (a 1.1B model should not do timezone math).

async fn run_store<T, F>(store: StdArc<AssistantStore>, f: F) -> Result<T, ToolFailure>
where
    T: Send + 'static,
    F: FnOnce(&AssistantStore) -> anyhow::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(move || f(&store))
        .await
        .map_err(|e| tool_failure(e.to_string()))?
        .map_err(tool_failure)
}

/// Generate the newtype + `impl Tool` plumbing for one store tool. `$body`
/// is a closure `|st: &AssistantStore, a: Args| -> anyhow::Result<String>`;
/// everything the model sees is written out at the call site.
macro_rules! store_tool {
    ($name:ident, $tool_name:literal, $desc:literal, $args:ty, $params:expr, $body:expr) => {
        #[derive(Clone)]
        pub(crate) struct $name(pub(crate) StdArc<AssistantStore>);

        impl Tool for $name {
            const NAME: &'static str = $tool_name;
            type Error = ToolFailure;
            type Args = $args;
            type Output = String;

            fn description(&self) -> String {
                $desc.into()
            }
            fn parameters(&self) -> serde_json::Value {
                $params
            }
            async fn call(
                &self,
                _ctx: &mut ToolContext,
                a: Self::Args,
            ) -> Result<String, ToolFailure> {
                let store = self.0.clone();
                run_store(store, move |st| ($body)(st, a)).await
            }
        }
    };
}

#[derive(Deserialize)]
pub(crate) struct AddTaskArgs {
    title: String,
    #[serde(default)]
    notes: Option<String>,
    /// ISO-8601 datetime, optional.
    #[serde(default)]
    due_at: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
}

store_tool!(
    AddTask,
    "add_task",
    "Add a task or to-do. Optional ISO-8601 due date and priority (1 = high).",
    AddTaskArgs,
    serde_json::json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "notes": {"type": "string"},
            "due_at": {"type": "string", "description": "ISO-8601, optional"},
            "priority": {"type": "integer", "description": "1 = high, 0 = normal"}
        },
        "required": ["title"]
    }),
    |st: &AssistantStore, a: AddTaskArgs| -> anyhow::Result<String> {
        let t = st.add_task(&a.title, a.notes.as_deref(), a.due_at.as_deref(), a.priority.unwrap_or(0))?;
        Ok(format!("task #{} added: {}", t.id, t.title))
    }
);

#[derive(Deserialize)]
pub(crate) struct ListTasksArgs {
    #[serde(default = "default_true")]
    open_only: bool,
}
fn default_true() -> bool {
    true
}

store_tool!(
    ListTasks,
    "list_tasks",
    "List tasks. Open tasks by default; set open_only false to include done.",
    ListTasksArgs,
    serde_json::json!({
        "type": "object",
        "properties": {"open_only": {"type": "boolean", "description": "default true"}}
    }),
    |st: &AssistantStore, a: ListTasksArgs| -> anyhow::Result<String> {
        let tasks = st.list_tasks(a.open_only)?;
        if tasks.is_empty() {
            return Ok("no tasks".into());
        }
        Ok(tasks
            .iter()
            .map(|t| {
                format!(
                    "#{} [{}] {}{}",
                    t.id,
                    t.status,
                    t.title,
                    t.due_at.as_deref().map(|d| format!(" (due {d})")).unwrap_or_default()
                )
            })
            .collect::<Vec<_>>()
            .join("\n"))
    }
);

#[derive(Deserialize)]
pub(crate) struct CompleteTaskArgs {
    id: i64,
}

store_tool!(
    CompleteTask,
    "complete_task",
    "Mark a task done by its id.",
    CompleteTaskArgs,
    serde_json::json!({
        "type": "object",
        "properties": {"id": {"type": "integer"}},
        "required": ["id"]
    }),
    |st: &AssistantStore, a: CompleteTaskArgs| -> anyhow::Result<String> {
        let n = st.complete_task(a.id)?;
        Ok(if n > 0 { format!("task #{} done", a.id) } else { format!("no task #{}", a.id) })
    }
);

#[derive(Deserialize)]
pub(crate) struct AddEventArgs {
    title: String,
    starts_at: String,
    #[serde(default)]
    ends_at: Option<String>,
    #[serde(default)]
    location: Option<String>,
}

store_tool!(
    AddEvent,
    "add_event",
    "Add a calendar event. starts_at/ends_at are ISO-8601 datetimes.",
    AddEventArgs,
    serde_json::json!({
        "type": "object",
        "properties": {
            "title": {"type": "string"},
            "starts_at": {"type": "string", "description": "ISO-8601"},
            "ends_at": {"type": "string", "description": "ISO-8601, optional"},
            "location": {"type": "string"}
        },
        "required": ["title", "starts_at"]
    }),
    |st: &AssistantStore, a: AddEventArgs| -> anyhow::Result<String> {
        let e = st.add_event(&a.title, &a.starts_at, a.ends_at.as_deref(), a.location.as_deref(), None)?;
        Ok(format!("event #{} added: {} at {}", e.id, e.title, e.starts_at))
    }
);

#[derive(Deserialize)]
pub(crate) struct ListEventsArgs {
    /// Day offset from today: 0 = today, 1 = tomorrow, 7 = next week.
    #[serde(default)]
    day_offset: Option<i64>,
    /// Range length in days, default 1.
    #[serde(default)]
    days: Option<i64>,
}

store_tool!(
    ListEvents,
    "list_events",
    "List calendar events. day_offset: 0 = today, 1 = tomorrow; days: range length (default 1).",
    ListEventsArgs,
    serde_json::json!({
        "type": "object",
        "properties": {
            "day_offset": {"type": "integer"},
            "days": {"type": "integer"}
        }
    }),
    |st: &AssistantStore, a: ListEventsArgs| -> anyhow::Result<String> {
        let offset = a.day_offset.unwrap_or(0);
        let days = a.days.unwrap_or(1).max(1);
        let from = (Local::now() + chrono::Duration::days(offset))
            .format("%Y-%m-%dT00:00:00%:z")
            .to_string();
        let to = (Local::now() + chrono::Duration::days(offset + days))
            .format("%Y-%m-%dT00:00:00%:z")
            .to_string();
        let events = st.list_events_between(&from, &to)?;
        if events.is_empty() {
            return Ok("no events in that range".into());
        }
        Ok(events
            .iter()
            .map(|e| format!("#{} {} at {}", e.id, e.title, e.starts_at))
            .collect::<Vec<_>>()
            .join("\n"))
    }
);

#[derive(Deserialize)]
pub(crate) struct RememberArgs {
    fact: String,
}

store_tool!(
    Remember,
    "remember",
    "Save a lasting fact about the user (preferences, dates, names).",
    RememberArgs,
    serde_json::json!({
        "type": "object",
        "properties": {"fact": {"type": "string"}},
        "required": ["fact"]
    }),
    |st: &AssistantStore, a: RememberArgs| -> anyhow::Result<String> {
        let m = st.remember(&a.fact)?;
        Ok(format!("remembered #{}", m.id))
    }
);

#[derive(Deserialize)]
pub(crate) struct RecallArgs {
    query: String,
}

store_tool!(
    Recall,
    "recall",
    "Recall saved facts matching a query.",
    RecallArgs,
    serde_json::json!({
        "type": "object",
        "properties": {"query": {"type": "string"}},
        "required": ["query"]
    }),
    |st: &AssistantStore, a: RecallArgs| -> anyhow::Result<String> {
        let hits = st.recall(&a.query, 5)?;
        Ok(if hits.is_empty() {
            "nothing found".into()
        } else {
            hits.iter().map(|m| m.content.clone()).collect::<Vec<_>>().join("\n")
        })
    }
);

#[derive(Deserialize)]
pub(crate) struct SetAlarmArgs {
    fire_at: String,
    message: String,
    #[serde(default)]
    repeat: Option<String>, // none | daily | weekly
}

store_tool!(
    SetAlarm,
    "set_alarm",
    "Set an alarm: hinata will speak the message at fire_at (ISO-8601). repeat: none|daily|weekly.",
    SetAlarmArgs,
    serde_json::json!({
        "type": "object",
        "properties": {
            "fire_at": {"type": "string", "description": "ISO-8601"},
            "message": {"type": "string"},
            "repeat": {"type": "string", "enum": ["none", "daily", "weekly"]}
        },
        "required": ["fire_at", "message"]
    }),
    |st: &AssistantStore, a: SetAlarmArgs| -> anyhow::Result<String> {
        let al = st.set_alarm(&a.fire_at, &a.message, a.repeat.as_deref().unwrap_or("none"))?;
        Ok(format!("alarm #{} set for {}", al.id, al.fire_at))
    }
);

#[derive(Deserialize)]
pub(crate) struct ListAlarmsArgs {
    #[serde(default = "default_true")]
    armed_only: bool,
}

store_tool!(
    ListAlarms,
    "list_alarms",
    "List alarms. Armed only by default.",
    ListAlarmsArgs,
    serde_json::json!({
        "type": "object",
        "properties": {"armed_only": {"type": "boolean", "description": "default true"}}
    }),
    |st: &AssistantStore, a: ListAlarmsArgs| -> anyhow::Result<String> {
        let alarms = st.list_alarms(a.armed_only)?;
        Ok(if alarms.is_empty() {
            "no alarms".into()
        } else {
            alarms
                .iter()
                .map(|al| format!("#{} [{}] {} at {}", al.id, al.status, al.message, al.fire_at))
                .collect::<Vec<_>>()
                .join("\n")
        })
    }
);
