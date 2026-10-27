//! The agent engine: rig-core (0.45) driving the llama.cpp server with
//! tools, bridged into hinata's streaming voice pipeline.
//!
//! Why rig: ready-made multi-turn tool loop + streaming (verified against
//! rig 0.45's `agent_tool_call_streaming` example); we keep the voice-side
//! concerns — sentence splitting for TTS, cancellation, event chips.
//! Why SearXNG for web search: self-hosted on sixpath, keyless, private.

use crate::assistant::AssistantStore;
use crate::engines::{runtime, speakable, ChatEngine, ChatEvent, ChatMessage, SentenceSplitter};
use futures_util::StreamExt;
use rig::agent::{AgentBuilder, MultiTurnStreamItem};
use rig::operation::Completion;
use rig::message::ToolResultContent;
use rig::prelude::*;
use rig::completion::ProviderOptions;
use rig::providers::llamacpp;
use rig::providers::llamacpp::extension::LlamaCppOptions;
use rig::streaming::{Item, PartKind, StreamEvent};
use rig::tool::ToolContext;
use rig::DynModel;
use serde::Deserialize;
use std::sync::atomic::Ordering;
use std::sync::Arc as StdArc;
use std::time::Instant;

// System prompt v2 (ADR-011). Measured on the distil: the old prompt's
// "otherwise answer directly" + "say the item id when you create one"
// suppressed tool calls — the model narrated actions and hallucinated item
// ids ("alarm ID 1001") instead of calling set_alarm (0/5 tool calls; with
// tool_choice Required, 2/2 with clean ISO-8601 arguments). Tool-forward
// wording, no id read-back, spoken-reply rules kept.
const SYSTEM: &str = "You are Hinata, a voice assistant and a warm presence. \
Your replies are spoken aloud: one or two short sentences, plain text, no markdown, no lists, no emoji. \
Tasks, events, alarms and saved facts must go through their tools: call the tool, then answer from its \
result — never claim an action worked without a tool result. \
Search the web when the answer needs current information. \
Today is {}.";

// ---- tools ----------------------------------------------------------------

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct ToolFailure(String);

fn tool_failure<E: std::fmt::Display>(e: E) -> ToolFailure {
    ToolFailure(e.to_string())
}

#[derive(Deserialize)]
pub struct SearchArgs {
    query: String,
}

#[derive(Clone)]
pub struct WebSearchTool {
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
        let resp: SearxResponse = crate::engines::http()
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
pub struct FetchPageTool;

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
        let html = crate::engines::http()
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
        Ok(html_to_text(&html, 8000))
    }
}

/// Tag-stripper good enough for reading: drops script/style, tags → spaces,
/// collapses whitespace, unescapes the common entities. No HTML parser dep.
/// Tag detection works on byte slices — no per-tag allocation (pages carry
/// thousands of tags).
fn has_tag_prefix(html: &str, i: usize, tag: &[u8]) -> bool {
    let bytes = html.as_bytes();
    bytes.len() >= i + tag.len() && bytes[i..i + tag.len()].eq_ignore_ascii_case(tag)
}

fn html_to_text(html: &str, max_chars: usize) -> String {
    let mut out = String::new();
    let mut skip = 0u32;
    let mut chars = html.char_indices().peekable();
    while let Some((i, c)) = chars.next() {
        if c == '<' {
            if has_tag_prefix(html, i, b"<script") || has_tag_prefix(html, i, b"<style") {
                skip += 1;
            }
            if has_tag_prefix(html, i, b"</script") || has_tag_prefix(html, i, b"</style") {
                skip = skip.saturating_sub(1);
            }
            for (_, c2) in chars.by_ref() {
                if c2 == '>' {
                    break;
                }
            }
            if !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }
        if skip > 0 {
            continue;
        }
        if c == '&' {
            let matched = [("&amp;", '&'), ("&lt;", '<'), ("&gt;", '>'), ("&quot;", '"'), ("&#39;", '\''), ("&nbsp;", ' ')]
                .iter()
                .find(|(ent, _)| html[i..].starts_with(ent));
            if let Some((ent, rep)) = matched {
                out.push(*rep);
                for _ in 1..ent.len() {
                    chars.next();
                }
                continue;
            }
        }
        if c.is_whitespace() {
            if !out.ends_with(' ') {
                out.push(' ');
            }
        } else {
            out.push(c);
        }
        if out.len() >= max_chars {
            break;
        }
    }
    out.trim().to_string()
}

#[derive(Deserialize)]
pub struct EmptyArgs {}

#[derive(Clone, Default)]
pub struct CurrentTimeTool;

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

// ---- the engine -----------------------------------------------------------

/// Strips `<think>…</think>` reasoning and stray think tags from streamed
/// content. With `tool_choice` forced, the distil occasionally closes a
/// think block inside the content stream; the raw tag must never reach TTS.
/// Holds back a possible partial tag at the buffer edge until the next
/// delta resolves it.
pub(crate) struct ThinkFilter {
    inside: bool,
    pending: String,
}

impl ThinkFilter {
    pub(crate) fn new() -> Self {
        Self { inside: false, pending: String::new() }
    }

    /// Returns the speakable text for this delta.
    pub(crate) fn push(&mut self, delta: &str) -> String {
        self.pending.push_str(delta);
        let buf = std::mem::take(&mut self.pending);
        let bytes = buf.as_bytes();
        let mut out = String::with_capacity(buf.len());
        let mut chars = buf.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            if c == '<' {
                let window = &bytes[i..];
                match window.iter().take(12).position(|&b| b == b'>') {
                    Some(off) => {
                        let tag = &buf[i..i + off + 1];
                        let lower = tag.to_ascii_lowercase();
                        if lower == "<think>" {
                            self.inside = true;
                        } else if lower == "</think>" {
                            self.inside = false;
                        } else if !self.inside {
                            out.push_str(tag);
                        }
                        for _ in 1..tag.chars().count() {
                            chars.next();
                        }
                    }
                    None if window.len() < 12 => {
                        // could complete on the next delta — hold it back
                        self.pending = buf[i..].to_string();
                        break;
                    }
                    None => {
                        if !self.inside {
                            out.push('<');
                        }
                    }
                }
                continue;
            }
            if !self.inside {
                out.push(c);
            }
        }
        out
    }
}

/// Streams rig's final-answer text through the voice pipeline; tool activity
/// surfaces as chips, never as speech.
#[derive(Clone)]
pub struct RigAgentEngine {
    pub model: DynModel<Completion>,
    pub search_base_url: String,
    pub assistant: Option<StdArc<AssistantStore>>,
    /// Barge-in flag: set → the active stream is dropped mid-flight.
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// Lightweight intent router: tool schemas cost ~350 prompt tokens
/// (~800 ms first token on the 8 GB card), so they attach only when the
/// utterance plausibly needs them. False negatives cost a retry; false
/// positives cost latency - this list biases toward recall.
fn wants_tools(user_text: &str) -> bool {
    let t = user_text.to_lowercase();
    [
        "search", "look up", "lookup", "google", "latest", "news", "today",
        "currently", "current ", "what time", "right now", "who won", "score",
        "weather", "price of", "stock", "version of", "release", "update on",
        "happened", "when did", "how many people", "population",
        "task", "to-do", "todo", "remind me", "reminder", "remember", "my day",
        "calendar", "schedule", "agenda", "meeting", "appointment", "alarm",
        "wake me", "due",
    ]
    .iter()
    .any(|k| t.contains(k))
}

impl ChatEngine for RigAgentEngine {
    fn stream(
        &self,
        history: &[ChatMessage],
        user_text: &str,
        mut on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()> {
        let t0 = Instant::now();
        self.cancel.store(false, Ordering::Relaxed);

        let mut prompt = String::new();
        for m in history {
            prompt.push_str(&format!("{}: {}\n", m.role, m.content));
        }
        prompt.push_str(&format!("user: {user_text}"));

        let preamble = format!(
            "{SYSTEM}\nToday is {}.",
            Local::now().format("%A %Y-%m-%d %H:%M %Z")
        );
        let mut builder = AgentBuilder::new(self.model.clone())
            .preamble(preamble)
            // The distil reasons by default; without this the thinking
            // consumes the whole token budget before any spoken content
            // (measured: 500 tokens, zero answer).
            .provider_options(ProviderOptions::new().set(
                LlamaCppOptions::new().chat_template_kwarg(
                    "enable_thinking",
                    serde_json::Value::Bool(false),
                ),
            ));
        if wants_tools(user_text) {
            builder = builder
                .tool(WebSearchTool { base_url: self.search_base_url.clone() })
                .tool(FetchPageTool)
                .tool(CurrentTimeTool)
                // The distil narrates instead of calling tools when the
                // choice is its own (ADR-011); forcing the call fixed it
                // 2/2 live with clean arguments.
                .tool_choice(rig::completion::message::ToolChoice::Required);
        }
        if let Some(store) = &self.assistant {
            builder = builder
                .tool(AddTask(store.clone()))
                .tool(ListTasks(store.clone()))
                .tool(CompleteTask(store.clone()))
                .tool(AddEvent(store.clone()))
                .tool(ListEvents(store.clone()))
                .tool(Remember(store.clone()))
                .tool(Recall(store.clone()))
                .tool(SetAlarm(store.clone()))
                .tool(ListAlarms(store.clone()));
        }
        let agent = builder.max_tokens(500).build();

        // Retries with backoff while nothing has been spoken — a transient
        // transport blip (stale tunnel socket, Wi-Fi stall) must not cost
        // the user their turn (engines.rs has the same guard).
        crate::app_log("[agent] turn start");
        let backoff = [250u64, 1000];
        let mut attempt = 0;
        let (first, _spoke, err) = loop {
            let (first, spoke, err) = self.agent_turn(&agent, &prompt, t0, &mut on_event);
            match err {
                Some(ref e) if attempt < backoff.len() && !spoke => {
                    let wait = backoff[attempt];
                    crate::app_log(&format!(
                        "[agent] transport error before speech — retrying in {wait}ms: {e:#}"
                    ));
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    attempt += 1;
                }
                Some(ref e) => {
                    crate::app_log(&format!("[agent] turn failed: {e:#}"));
                    break (first, spoke, err);
                }
                None => break (first, spoke, err),
            }
        };

        if let Some(message) = err {
            on_event(ChatEvent::Error { message });
            return Ok(());
        }
        on_event(ChatEvent::Done {
            elapsed_ms: t0.elapsed().as_millis() as u64,
            first_token_ms: first.unwrap_or(0),
        });
        Ok(())
    }
}

impl RigAgentEngine {
    /// One agent attempt. Returns (first_token_ms, spoke, error).
    fn agent_turn(
        &self,
        agent: &rig::agent::Agent,
        prompt: &str,
        t0: Instant,
        on_event: &mut dyn FnMut(ChatEvent),
    ) -> (Option<u64>, bool, Option<String>) {
        let mut think = ThinkFilter::new();
        // The distil occasionally loops and re-streams an identical
        // sentence; speaking it once per turn is the contract.
        let mut last_sentence = String::new();
        let mut first: Option<u64> = None;
        let mut spoke = false;

        let run = runtime().block_on(async {
            let mut stream = agent.prompt(prompt).max_turns(4).stream();
            let mut splitter = SentenceSplitter::new();

            while let Some(item) = stream.next().await {
                if self.cancel.load(Ordering::Relaxed) {
                    return None; // barged in: drop the run
                }
                let item = match item {
                    Ok(i) => i,
                    Err(e) => return Some(Err(e)),
                };
                match item {
                    MultiTurnStreamItem::StreamAssistantItem(Item::Event(ev)) => match ev {
                        StreamEvent::Text { text, .. } => {
                            let visible = think.push(&text);
                            if visible.is_empty() {
                                continue;
                            }
                            if first.is_none() {
                                first = Some(t0.elapsed().as_millis() as u64);
                            }
                            spoke = true;
                            on_event(ChatEvent::Delta { text: visible.clone() });
                            if let Some(sentence) = splitter.push(&visible) {
                                let sentence = speakable(&sentence);
                                if sentence != last_sentence {
                                    last_sentence = sentence.clone();
                                    on_event(ChatEvent::Sentence { text: sentence });
                                }
                            }
                        }
                        StreamEvent::Start { kind: PartKind::ToolCall, name, .. } => {
                            on_event(ChatEvent::ToolStarted {
                                name: name.map(|n| n.to_string()).unwrap_or_default(),
                            });
                        }
                        _ => {}
                    },
                    MultiTurnStreamItem::ToolResult { tool_result } => {
                        let summary: String = tool_result
                            .content
                            .iter()
                            .map(|c| match c {
                                ToolResultContent::Text(t) => t.text.clone(),
                                ToolResultContent::Json { value } => value.to_string(),
                                ToolResultContent::Image(_) => "<image>".into(),
                            })
                            .collect::<Vec<_>>()
                            .join(" ");
                        on_event(ChatEvent::ToolResult {
                            name: tool_result.call.to_string(),
                            summary: summary.chars().take(80).collect(),
                        });
                    }
                    MultiTurnStreamItem::FinalResponse(_) => {}
                    _ => {}
                }
            }
            if let Some(tail) = splitter.flush() {
                let tail = speakable(&tail);
                if spoke && tail != last_sentence {
                    on_event(ChatEvent::Sentence { text: tail });
                }
            }
            Some(Ok(()))
        });
        match run {
            None => (first, spoke, None), // barged in
            Some(Ok(())) => (first, spoke, None),
            Some(Err(e)) => (first, spoke, Some(e.to_string())),
        }
    }
}

pub fn build_model() -> anyhow::Result<DynModel<Completion>> {
    Ok(llamacpp::from_env()?.chat(llamacpp::LLAMA_CPP).erase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_html() {
        let html = "<html><head><style>p{color:red}</style></head><body>&lt;hi&gt; \
                    <p>hello   world</p><script>bad()</script></body></html>";
        assert_eq!(html_to_text(html, 8000), "<hi> hello world");
    }

    #[test]
    fn splitter_holds_short_fragments() {
        let mut s = SentenceSplitter::new();
        assert_eq!(s.push("Yes. No. "), None); // under 40 chars
        assert_eq!(s.flush().is_some(), true);
    }

    #[test]
    fn splitter_releases_sentences() {
        let mut s = SentenceSplitter::new();
        let long = "The capital of Japan is Tokyo, a very large city. ";
        assert_eq!(s.push(long).as_deref(), Some(long.trim()));
    }

    #[test]
    fn think_filter_strips_blocks_and_stray_tags() {
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("<think>hidden</think>visible"), "visible");
        let mut f = ThinkFilter::new();
        // tags split across deltas
        let a = f.push("before <thi");
        let b = f.push("nk>reasoning</thi");
        let c = f.push("nk> after");
        assert_eq!(format!("{a}{b}{c}"), "before  after");
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("stray </think> tail"), "stray  tail");
    }

    #[test]
    fn think_filter_passes_plain_text_and_angle_brackets() {
        let mut f = ThinkFilter::new();
        assert_eq!(f.push("5 < 10 and a <tag> stays"), "5 < 10 and a <tag> stays");
    }
}

// ---- live tests (need the 18091 + 18088 tunnels up) -----------------------

#[cfg(test)]
mod live {
    use super::*;
    use crate::engines::ChatEvent;

    #[tokio::test]
    #[ignore = "live: needs tunnels to sixpath (llama.cpp + SearXNG)"]
    async fn searches_and_answers() {
        unsafe {
            std::env::set_var("LLAMACPP_API_BASE_URL", "http://127.0.0.1:18091/v1");
            std::env::set_var("LLAMACPP_API_KEY", "optional-local");
        }
        let engine = RigAgentEngine {
            model: build_model().expect("rig model"),
            search_base_url: "http://127.0.0.1:18088".into(),
            assistant: Some(std::sync::Arc::new(
                crate::assistant::AssistantStore::in_memory(),
            )),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let on_event = Box::new(move |ev: ChatEvent| {
            let line = match &ev {
                ChatEvent::Delta { text } => format!("delta+{}", text.chars().count()),
                ChatEvent::Sentence { text } => format!("sentence {text:?}"),
                ChatEvent::ToolStarted { name } => format!("tool_started {name}"),
                ChatEvent::ToolResult { name, summary } => format!("tool_result {name}: {summary}"),
                ChatEvent::Error { message } => format!("error {message}"),
                ChatEvent::Done { elapsed_ms, first_token_ms } => {
                    format!("done elapsed={elapsed_ms}ms first_token={first_token_ms}ms")
                }
            };
            sink.lock().unwrap().push(line);
        });
        let history = [ChatMessage { role: "user".into(), content: "hi".into() }];
        // The app calls stream() from a plain thread (never inside a tokio
        // runtime) — mirror that here.
        let prompt = "Search the web for the latest stable Rust version, then tell me the version number.";
        let result = {
            let events = events.clone();
            let on_event = Box::new(move |ev: ChatEvent| {
                let line = match &ev {
                    ChatEvent::Delta { text } => format!("delta+{}", text.chars().count()),
                    ChatEvent::Sentence { text } => format!("sentence {text:?}"),
                    ChatEvent::ToolStarted { name } => format!("tool_started {name}"),
                    ChatEvent::ToolResult { name, summary } => format!("tool_result {name}: {summary}"),
                    ChatEvent::Error { message } => format!("error {message}"),
                    ChatEvent::Done { elapsed_ms, first_token_ms } => {
                        format!("done elapsed={elapsed_ms}ms first_token={first_token_ms}ms")
                    }
                };
                events.lock().unwrap().push(line);
            });
            let engine = engine.clone();
            let history: Vec<ChatMessage> = history.to_vec();
            std::thread::spawn(move || {
                engine.stream(&history, prompt, on_event).expect("agent run")
            })
            .join()
            .expect("thread")
        };
        result;
        let log = events.lock().unwrap().clone();
        for line in &log {
            println!("{line}");
        }
        assert!(log.iter().any(|l| l.starts_with("tool_started web_search")), "no web_search call happened");
        assert!(log.iter().any(|l| l.starts_with("sentence ") || l.starts_with("delta+")), "no answer text");
    }
}


// ---- day-management tools (AssistantStore-backed) --------------------------
//
// One small tool per verb; all of them delegate to the SQLite store on a
// blocking thread. Args are JSON the model writes — keep the shapes tiny and
// let Rust compute datetimes (a 1.1B model should not do timezone math).

use chrono::Local;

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

#[derive(Deserialize)]
struct AddTaskArgs {
    title: String,
    #[serde(default)]
    notes: Option<String>,
    /// ISO-8601 datetime, optional.
    #[serde(default)]
    due_at: Option<String>,
    #[serde(default)]
    priority: Option<i64>,
}

#[derive(Clone)]
struct AddTask(StdArc<AssistantStore>);

impl Tool for AddTask {
    const NAME: &'static str = "add_task";
    type Error = ToolFailure;
    type Args = AddTaskArgs;
    type Output = String;

    fn description(&self) -> String {
        "Add a task or to-do. Optional ISO-8601 due date and priority (1 = high).".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "title": {"type": "string"},
                "notes": {"type": "string"},
                "due_at": {"type": "string", "description": "ISO-8601, optional"},
                "priority": {"type": "integer", "description": "1 = high, 0 = normal"}
            },
            "required": ["title"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let t = st.add_task(&a.title, a.notes.as_deref(), a.due_at.as_deref(), a.priority.unwrap_or(0))?;
            Ok(format!("task #{} added: {}", t.id, t.title))
        })
        .await
    }
}

#[derive(Deserialize)]
struct ListTasksArgs {
    #[serde(default = "default_true")]
    open_only: bool,
}
fn default_true() -> bool { true }

#[derive(Clone)]
struct ListTasks(StdArc<AssistantStore>);

impl Tool for ListTasks {
    const NAME: &'static str = "list_tasks";
    type Error = ToolFailure;
    type Args = ListTasksArgs;
    type Output = String;

    fn description(&self) -> String {
        "List tasks. Open tasks by default; set open_only false to include done.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {"open_only": {"type": "boolean", "description": "default true"}}
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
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
        })
        .await
    }
}

#[derive(Deserialize)]
struct CompleteTaskArgs {
    id: i64,
}

#[derive(Clone)]
struct CompleteTask(StdArc<AssistantStore>);

impl Tool for CompleteTask {
    const NAME: &'static str = "complete_task";
    type Error = ToolFailure;
    type Args = CompleteTaskArgs;
    type Output = String;

    fn description(&self) -> String {
        "Mark a task done by its id.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {"id": {"type": "integer"}},
            "required": ["id"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let n = st.complete_task(a.id)?;
            Ok(if n > 0 { format!("task #{} done", a.id) } else { format!("no task #{}", a.id) })
        })
        .await
    }
}

#[derive(Deserialize)]
struct AddEventArgs {
    title: String,
    starts_at: String,
    #[serde(default)]
    ends_at: Option<String>,
    #[serde(default)]
    location: Option<String>,
}

#[derive(Clone)]
struct AddEvent(StdArc<AssistantStore>);

impl Tool for AddEvent {
    const NAME: &'static str = "add_event";
    type Error = ToolFailure;
    type Args = AddEventArgs;
    type Output = String;

    fn description(&self) -> String {
        "Add a calendar event. starts_at/ends_at are ISO-8601 datetimes.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "title": {"type": "string"},
                "starts_at": {"type": "string", "description": "ISO-8601"},
                "ends_at": {"type": "string", "description": "ISO-8601, optional"},
                "location": {"type": "string"}
            },
            "required": ["title", "starts_at"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let e = st.add_event(&a.title, &a.starts_at, a.ends_at.as_deref(), a.location.as_deref(), None)?;
            Ok(format!("event #{} added: {} at {}", e.id, e.title, e.starts_at))
        })
        .await
    }
}

#[derive(Deserialize)]
struct ListEventsArgs {
    /// Day offset from today: 0 = today, 1 = tomorrow, 7 = next week.
    #[serde(default)]
    day_offset: Option<i64>,
    /// Range length in days, default 1.
    #[serde(default)]
    days: Option<i64>,
}

#[derive(Clone)]
struct ListEvents(StdArc<AssistantStore>);

impl Tool for ListEvents {
    const NAME: &'static str = "list_events";
    type Error = ToolFailure;
    type Args = ListEventsArgs;
    type Output = String;

    fn description(&self) -> String {
        "List calendar events. day_offset: 0 = today, 1 = tomorrow; days: range length (default 1).".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "day_offset": {"type": "integer"},
                "days": {"type": "integer"}
            }
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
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
        })
        .await
    }
}

#[derive(Deserialize)]
struct RememberArgs {
    fact: String,
}

#[derive(Clone)]
struct Remember(StdArc<AssistantStore>);

impl Tool for Remember {
    const NAME: &'static str = "remember";
    type Error = ToolFailure;
    type Args = RememberArgs;
    type Output = String;

    fn description(&self) -> String {
        "Save a lasting fact about the user (preferences, dates, names).".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {"fact": {"type": "string"}},
            "required": ["fact"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let m = st.remember(&a.fact)?;
            Ok(format!("remembered #{}", m.id))
        })
        .await
    }
}

#[derive(Deserialize)]
struct RecallArgs {
    query: String,
}

#[derive(Clone)]
struct Recall(StdArc<AssistantStore>);

impl Tool for Recall {
    const NAME: &'static str = "recall";
    type Error = ToolFailure;
    type Args = RecallArgs;
    type Output = String;

    fn description(&self) -> String {
        "Recall saved facts matching a query.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {"query": {"type": "string"}},
            "required": ["query"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let hits = st.recall(&a.query, 5)?;
            Ok(if hits.is_empty() {
                "nothing found".into()
            } else {
                hits.iter().map(|m| m.content.clone()).collect::<Vec<_>>().join("\n")
            })
        })
        .await
    }
}

#[derive(Deserialize)]
struct SetAlarmArgs {
    fire_at: String,
    message: String,
    #[serde(default)]
    repeat: Option<String>, // none | daily | weekly
}

#[derive(Clone)]
struct SetAlarm(StdArc<AssistantStore>);

impl Tool for SetAlarm {
    const NAME: &'static str = "set_alarm";
    type Error = ToolFailure;
    type Args = SetAlarmArgs;
    type Output = String;

    fn description(&self) -> String {
        "Set an alarm: hinata will speak the message at fire_at (ISO-8601). repeat: none|daily|weekly.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {
                "fire_at": {"type": "string", "description": "ISO-8601"},
                "message": {"type": "string"},
                "repeat": {"type": "string", "enum": ["none", "daily", "weekly"]}
            },
            "required": ["fire_at", "message"]
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
            let al = st.set_alarm(&a.fire_at, &a.message, a.repeat.as_deref().unwrap_or("none"))?;
            Ok(format!("alarm #{} set for {}", al.id, al.fire_at))
        })
        .await
    }
}

#[derive(Deserialize)]
struct ListAlarmsArgs {
    #[serde(default = "default_true")]
    armed_only: bool,
}

#[derive(Clone)]
struct ListAlarms(StdArc<AssistantStore>);

impl Tool for ListAlarms {
    const NAME: &'static str = "list_alarms";
    type Error = ToolFailure;
    type Args = ListAlarmsArgs;
    type Output = String;

    fn description(&self) -> String {
        "List alarms. Armed only by default.".into()
    }
    fn parameters(&self) -> serde_json::Value {
        serde_json::json!({
            "type": "object",
            "properties": {"armed_only": {"type": "boolean", "description": "default true"}}
        })
    }
    async fn call(&self, _ctx: &mut ToolContext, a: Self::Args) -> Result<String, ToolFailure> {
        let store = self.0.clone();
        run_store(store, move |st| {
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
        })
        .await
    }
}

#[cfg(test)]
mod live_tool_round {
    use super::*;
    use crate::engines::ChatEvent;

    /// ADR-011 acceptance: a day-management request must produce a real
    /// tool call and a written row — the model narrating "I've set an
    /// alarm…" with `tool_calls: null` is the bug this guards against.
    #[tokio::test]
    #[ignore = "live: needs the 18091 tunnel (llama.cpp)"]
    async fn adds_task_via_tool() {
        unsafe {
            std::env::set_var("LLAMACPP_API_BASE_URL", "http://127.0.0.1:18091/v1");
            std::env::set_var("LLAMACPP_API_KEY", "optional-local");
        }
        let store = std::sync::Arc::new(crate::assistant::AssistantStore::in_memory());
        let engine = RigAgentEngine {
            model: build_model().expect("rig model"),
            search_base_url: "http://127.0.0.1:18088".into(),
            assistant: Some(store.clone()),
            cancel: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        let events = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
        let sink = events.clone();
        let run = std::thread::spawn(move || {
            engine
                .stream(
                    &[],
                    "add a task: buy oat milk",
                    Box::new(move |ev: ChatEvent| {
                        let line = match &ev {
                            ChatEvent::Delta { .. } => None,
                            ChatEvent::ToolStarted { name } => Some(format!("tool_started {name}")),
                            ChatEvent::ToolResult { name, summary } => {
                                Some(format!("tool_result {name}: {summary}"))
                            }
                            ChatEvent::Sentence { text } => Some(format!("sentence {text:?}")),
                            ChatEvent::Error { message } => Some(format!("error {message}")),
                            ChatEvent::Done { elapsed_ms, .. } => Some(format!("done {elapsed_ms}ms")),
                        };
                        if let Some(line) = line {
                            sink.lock().unwrap().push(line);
                        }
                    }),
                )
                .expect("agent run");
        });
        run.join().expect("thread");
        let log = events.lock().unwrap().clone();
        for line in &log {
            println!("{line}");
        }
        assert!(
            log.iter().any(|l| l.starts_with("tool_started add_task")),
            "no add_task call — forced tool_choice not effective"
        );
        let tasks = store.list_tasks(false).expect("list tasks");
        assert!(
            tasks.iter().any(|t| t.title.to_lowercase().contains("oat milk")),
            "task not written to the store: {tasks:?}"
        );
    }
}
