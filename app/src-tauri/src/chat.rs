//! The chat layer: events, history messages, the shared sentence splitter
//! and tokio runtime, and the OpenAI-compatible streaming client that
//! talks to the llama.cpp server on sixpath. The turn skeleton (retry,
//! Done/Error contract) lives in pipeline.rs; model-facing words in
//! prompt.rs.

use crate::http::http;
use serde::{Deserialize, Serialize};
use std::time::Instant;

// ---- Chat ---------------------------------------------------------------

#[derive(Serialize, Clone, Debug)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ChatEvent {
    Delta { text: String },
    /// A complete sentence, ready for TTS.
    Sentence { text: String },
    /// The agent started a tool call (UI chip, never spoken).
    ToolStarted { name: String },
    /// A tool finished (UI chip).
    ToolResult { name: String, summary: String },
    /// The run failed mid-turn (UI error surface).
    Error { message: String },
    Done { elapsed_ms: u64, first_token_ms: u64 },
}

/// One past conversation turn, sent by the UI and persisted on disk.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

/// Spoken text must be plain: chat models sprinkle markdown that a TTS
/// voice would read aloud.
pub(crate) fn speakable(text: &str) -> String {
    let cleaned: String = text.chars().filter(|c| !matches!(c, '*' | '`' | '#')).collect();
    cleaned.trim().to_string()
}

/// Shared tokio runtime: one pool for the process, not one per turn. Two
/// workers cover our shape (one streaming request at a time; SQLite/tool
/// work runs on the blocking pool) without a parked thread per core.
pub(crate) fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: std::sync::OnceLock<tokio::runtime::Runtime> = std::sync::OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("tokio runtime")
    })
}

/// Stateful sentence splitter (voice.md: at least 40 chars, split on
/// sentence enders).
pub(crate) struct SentenceSplitter {
    buf: String,
    /// Bytes already scanned for enders — deltas only append, so the scan
    /// resumes here instead of re-walking the buffer on every token.
    scanned: usize,
}

impl SentenceSplitter {
    pub(crate) fn new() -> Self {
        Self { buf: String::new(), scanned: 0 }
    }

    pub(crate) fn push(&mut self, delta: &str) -> Option<String> {
        self.buf.push_str(delta);
        // The enders are all single-byte ASCII, so byte indexing is
        // char-boundary safe.
        while self.scanned < self.buf.len() {
            let i = self.scanned;
            self.scanned += 1;
            if matches!(self.buf.as_bytes()[i], b'.' | b'!' | b'?' | b'\n') {
                let (head, tail) = self.buf.split_at(i + 1);
                if head.trim().chars().count() >= 40 {
                    let sentence = head.trim().to_string();
                    self.buf = tail.trim_start().to_string();
                    self.scanned = 0;
                    return Some(sentence);
                }
            }
        }
        None
    }

    pub(crate) fn flush(&mut self) -> Option<String> {
        let tail = self.buf.trim().to_string();
        self.buf.clear();
        self.scanned = 0;
        (!tail.is_empty()).then_some(tail)
    }
}

pub trait ChatEngine: Send + Sync {
    fn stream(
        &self,
        history: &[ChatMessage],
        user_text: &str,
        on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()>;
}

/// OpenAI-compatible streaming client (llama.cpp server on sixpath).
pub struct LlamaChatEngine {
    pub base_url: String,
    pub model: String,
    /// Barge-in flag: set → the active stream is dropped mid-flight.
    pub cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

/// One parsed SSE line from the chat stream.
enum SseLine {
    /// Not a data line (comment, keepalive, malformed) — ignore.
    Skip,
    /// `data: [DONE]` — end of stream.
    Done,
    /// A content delta.
    Delta(String),
}

/// Parse an SSE line in place: no String is built unless the line carries a
/// content delta (the one unavoidable allocation — the text moves into the
/// event and the splitter).
fn parse_sse_line(line: &[u8]) -> SseLine {
    let line = line.strip_suffix(b"\r").unwrap_or(line);
    let Some(data) = line.strip_prefix(b"data: ") else {
        return SseLine::Skip;
    };
    if data == b"[DONE]" {
        return SseLine::Done;
    }
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(data) else {
        return SseLine::Skip;
    };
    let Some(delta) = v["choices"][0]["delta"]["content"].as_str() else {
        return SseLine::Skip;
    };
    if delta.is_empty() {
        return SseLine::Skip;
    }
    SseLine::Delta(delta.to_string())
}

impl LlamaChatEngine {
    /// One streaming attempt. Returns (first_token_ms, cancelled). Emits
    /// Delta/Sentence events as text arrives; the caller owns the Done.
    fn stream_once(
        &self,
        body: &serde_json::Value,
        t0: Instant,
        on_event: &mut dyn FnMut(ChatEvent),
    ) -> anyhow::Result<(u64, bool)> {
        runtime().block_on(async {
            let resp = http()
                .post(format!("{}/chat/completions", self.base_url))
                .json(body)
                .send()
                .await?
                .error_for_status()?;
            let mut stream = resp.bytes_stream();
            let mut splitter = SentenceSplitter::new();
            // Byte buffer, not a String: chunks are appended raw and lines
            // are parsed in place — zero per-line allocations.
            let mut sse: Vec<u8> = Vec::new();
            let mut first: Option<u64> = None;
            use futures_util::StreamExt;
            let mut cancelled = false;
            'outer: while let Some(chunk) = stream.next().await {
                if self.cancel.load(std::sync::atomic::Ordering::Relaxed) {
                    cancelled = true;
                    break;
                }
                sse.extend_from_slice(chunk?.as_ref());
                while let Some(pos) = sse.iter().position(|&b| b == b'\n') {
                    let line = parse_sse_line(&sse[..pos]);
                    sse.drain(..=pos);
                    match line {
                        SseLine::Skip => {}
                        SseLine::Done => break 'outer,
                        SseLine::Delta(delta) => {
                            if first.is_none() {
                                first = Some(t0.elapsed().as_millis() as u64);
                            }
                            on_event(ChatEvent::Delta { text: delta.clone() });
                            if let Some(sentence) = splitter.push(&delta) {
                                on_event(ChatEvent::Sentence { text: speakable(&sentence) });
                            }
                        }
                    }
                }
            }
            if let Some(tail) = splitter.flush() {
                on_event(ChatEvent::Sentence { text: speakable(&tail) });
            }
            anyhow::Ok((first.unwrap_or(0), cancelled))
        })
    }
}

impl ChatEngine for LlamaChatEngine {
    fn stream(
        &self,
        history: &[ChatMessage],
        user_text: &str,
        on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()> {
        let t0 = Instant::now();
        self.cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let mut messages = vec![serde_json::json!({
            "role": "system",
            "content": crate::prompt::chat_system()
        })];
        for m in history {
            messages.push(serde_json::json!({ "role": m.role, "content": m.content }));
        }
        messages.push(serde_json::json!({ "role": "user", "content": user_text }));
        let body = serde_json::json!({
            "model": self.model,
            "messages": messages,
            "stream": true,
            "max_tokens": 500,
            // The distil always thinks otherwise (~200 reasoning tokens
            // before the first word of content — fatal for the 2.5 s budget).
            "chat_template_kwargs": { "enable_thinking": false }
        });
        crate::pipeline::run_turn("chat", t0, &mut |sink| {
            self.stream_once(&body, t0, sink)
        }, on_event)
    }
}


#[cfg(test)]
mod splitter_tests {
    use super::*;

    #[test]
    fn holds_short_fragments() {
        let mut s = SentenceSplitter::new();
        assert_eq!(s.push("Yes. No. "), None); // under 40 chars
        assert!(s.flush().is_some());
    }

    #[test]
    fn releases_sentences() {
        let mut s = SentenceSplitter::new();
        let long = "The capital of Japan is Tokyo, a very large city. ";
        assert_eq!(s.push(long).as_deref(), Some(long.trim()));
    }
}

#[cfg(test)]
mod sse_tests {
    use super::*;

    fn parse(s: &str) -> SseLine {
        parse_sse_line(s.as_bytes())
    }

    #[test]
    fn parses_content_delta() {
        let line = r#"data: {"choices":[{"delta":{"content":"Hi"}}]}"#;
        assert!(matches!(parse(line), SseLine::Delta(t) if t == "Hi"));
    }

    #[test]
    fn done_marker_ends_stream() {
        assert!(matches!(parse("data: [DONE]"), SseLine::Done));
    }

    #[test]
    fn skips_noise_and_empty_deltas() {
        assert!(matches!(parse(": keepalive"), SseLine::Skip));
        assert!(matches!(parse("event: ping"), SseLine::Skip));
        assert!(matches!(
            parse(r#"data: {"choices":[{"delta":{"content":""}}]}"#),
            SseLine::Skip
        ));
        assert!(matches!(parse("garbage"), SseLine::Skip));
    }

    #[test]
    fn tolerates_crlf() {
        assert!(matches!(parse("data: [DONE]\r"), SseLine::Done));
    }
}
