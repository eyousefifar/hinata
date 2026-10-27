//! The agent engine: rig-core (0.45) driving the llama.cpp server with
//! tools, bridged into hinata's streaming voice pipeline.
//!
//! Why rig: ready-made multi-turn tool loop + streaming (verified against
//! rig 0.45's `agent_tool_call_streaming` example); we keep the voice-side
//! concerns — sentence splitting for TTS, cancellation, event chips.
//! Why SearXNG for web search: self-hosted on sixpath, keyless, private.


mod filters;
mod text;
mod tools;

use crate::assistant::AssistantStore;
use crate::chat::{runtime, speakable, ChatEngine, ChatEvent, ChatMessage, SentenceSplitter};
use chrono::Local;
use filters::ThinkFilter;
use futures_util::StreamExt;
use rig::agent::{AgentBuilder, MultiTurnStreamItem};
use rig::completion::ProviderOptions;
use rig::message::ToolResultContent;
use rig::operation::Completion;
use rig::providers::llamacpp;
use rig::providers::llamacpp::extension::LlamaCppOptions;
use rig::streaming::{Item, PartKind, StreamEvent};
use rig::DynModel;
use std::sync::atomic::Ordering;
use std::sync::Arc as StdArc;
use std::time::Instant;
use tools::{
    AddEvent, AddTask, CompleteTask, CurrentTimeTool, FetchPageTool, ListAlarms, ListEvents,
    ListTasks, Recall, Remember, SetAlarm, WebSearchTool,
};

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
        on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()> {
        let t0 = Instant::now();
        self.cancel.store(false, Ordering::Relaxed);

        let mut prompt = String::new();
        for m in history {
            prompt.push_str(&format!("{}: {}\n", m.role, m.content));
        }
        prompt.push_str(&format!("user: {user_text}"));

        let preamble = crate::prompt::agent_preamble(
            &Local::now().format("%A %Y-%m-%d %H:%M %Z").to_string(),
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

        crate::pipeline::run_turn("agent", t0, &mut |sink| {
            self.agent_turn(&agent, &prompt, t0, sink)
        }, on_event)
    }
}

impl RigAgentEngine {
    /// One agent attempt: (first_token_ms, cancelled).
    fn agent_turn(
        &self,
        agent: &rig::agent::Agent,
        prompt: &str,
        t0: Instant,
        on_event: &mut dyn FnMut(ChatEvent),
    ) -> anyhow::Result<(u64, bool)> {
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
            None => Ok((first.unwrap_or(0), true)), // barged in
            Some(Ok(())) => Ok((first.unwrap_or(0), false)),
            Some(Err(e)) => Err(anyhow::anyhow!(e)),
        }
    }
}

pub fn build_model() -> anyhow::Result<DynModel<Completion>> {
    Ok(llamacpp::from_env()?.chat(llamacpp::LLAMA_CPP).erase())
}

// ---- live tests (need the 18091 + 18088 tunnels up) -----------------------

#[cfg(test)]
mod live {
    use super::*;
    use crate::chat::ChatEvent;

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
        let history = [ChatMessage { role: "user".into(), content: "hi".into() }];
        // The app calls stream() from a plain thread (never inside a tokio
        // runtime) — mirror that here.
        let prompt = "Search the web for the latest stable Rust version, then tell me the version number.";
        {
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
            .expect("thread");
        }
        let log = events.lock().unwrap().clone();
        for line in &log {
            println!("{line}");
        }
        assert!(log.iter().any(|l| l.starts_with("tool_started web_search")), "no web_search call happened");
        assert!(log.iter().any(|l| l.starts_with("sentence ") || l.starts_with("delta+")), "no answer text");
    }
}


#[cfg(test)]
mod live_tool_round {
    use super::*;
    use crate::chat::ChatEvent;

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
