//! Engine traits + local implementations.
//!
//! Design rule 4 (architecture.md): STT, TTS, LLM live behind traits so
//! tests (and later stages) can swap fakes in. Stage 1 wires the real
//! engines: parakeet.cpp for STT, llama.cpp server for chat, `say`/Kokoro
//! for TTS.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;
use std::time::Instant;

#[derive(Serialize, Clone, Debug)]
pub struct TranscribeResult {
    pub text: String,
    pub elapsed_ms: u64,
}

/// 44-byte canonical WAV header for 16-bit mono PCM. `data_len` is the
/// payload size in bytes (`u32::MAX` for a streamed file of unknown length).
pub(crate) fn wav_header(data_len: u32, rate: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&data_len.saturating_add(36).to_le_bytes());
    h[8..12].copy_from_slice(b"WAVE");
    h[12..16].copy_from_slice(b"fmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    h[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    h[24..28].copy_from_slice(&rate.to_le_bytes());
    h[28..32].copy_from_slice(&(rate * 2).to_le_bytes()); // byte rate
    h[32..34].copy_from_slice(&2u16.to_le_bytes()); // block align
    h[34..36].copy_from_slice(&16u16.to_le_bytes()); // bits per sample
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

/// Wrap raw 16-bit mono PCM in a WAV container, one allocation.
pub(crate) fn with_wav_header(pcm: &[u8], rate: u32) -> Vec<u8> {
    let mut wav = Vec::with_capacity(44 + pcm.len());
    wav.extend_from_slice(&wav_header(pcm.len() as u32, rate));
    wav.extend_from_slice(pcm);
    wav
}

/// One async HTTP client for the app's lifetime — keep-alive to the sixpath
/// tunnel and the SearXNG tunnel instead of a fresh TCP+TLS setup per call.
/// Idle sockets are dropped after 30 s: a pooled socket whose tunnel channel
/// died silently would otherwise fail the next turn instantly.
pub(crate) fn http() -> &'static reqwest::Client {
    static CLIENT: std::sync::OnceLock<reqwest::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("http client")
    })
}

/// Same for the blocking side (loopback parakeet-server). Call only from
/// non-async threads (commands run via spawn_blocking, the warmup thread).
pub(crate) fn http_blocking() -> &'static reqwest::blocking::Client {
    static CLIENT: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .pool_idle_timeout(std::time::Duration::from_secs(30))
            .build()
            .expect("blocking http client")
    })
}

pub trait SttEngine: Send + Sync {
    /// Transcribe a complete WAV file.
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult>;
    /// Transcribe raw 16 kHz mono i16 PCM — the hot path (live partials and
    /// the final utterance both send bytes, never files). Default wraps a
    /// WAV header and goes via a temp file; the warm server overrides with
    /// an in-memory round trip.
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        let wav = with_wav_header(pcm, 16000);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("hinata-pcm-{nanos}.wav"));
        std::fs::write(&path, &wav)?;
        let r = self.transcribe(&path.to_string_lossy());
        let _ = std::fs::remove_file(&path);
        r
    }
}

/// Batch transcribe via the parakeet.cpp CLI (subcommand form, see STATE.md).
pub struct ParakeetEngine {
    pub cli_path: String,
    pub model_path: String,
}

impl SttEngine for ParakeetEngine {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        let out = Command::new(&self.cli_path)
            .args(["transcribe", "--model", &self.model_path, "--input", wav_path])
            .output()?;
        let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if !out.status.success() || text.is_empty() {
            anyhow::bail!(
                "parakeet failed ({}): {}",
                out.status,
                String::from_utf8_lossy(&out.stderr).trim()
            );
        }
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }
}

pub trait TtsEngine: Send + Sync {
    /// Synthesize one sentence to a 24 kHz WAV file. Returns synth ms.
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64>;
    /// Drop any cached process state (barge-in / reset).
    fn reset(&self) {}
}

/// macOS `say`: near-instant, native voices. Bootstrap engine (voice.md).
/// Picks the highest-quality installed English voice (Premium > Enhanced >
/// plain) unless `voice` is set explicitly.
pub struct SayEngine {
    pub voice: Option<String>,
}

impl SayEngine {
    /// Best installed `en_*` voice: "(Premium)" beats "(Enhanced)" beats
    /// the compact default. Names may contain spaces; the locale is the
    /// last column of `say -v '?'`.
    pub fn detect_best_voice() -> Option<String> {
        const KNOWN_GOOD: [&str; 6] = ["Alex", "Samantha", "Zoe", "Daniel", "Karen", "Moira"];
        let out = Command::new("say").args(["-v", "?"]).output().ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let mut best: Option<(u8, String)> = None;
        for line in text.lines() {
            let head = line.split('#').next().unwrap_or("").trim_end();
            let mut tokens = head.rsplitn(2, char::is_whitespace);
            let locale = tokens.next().unwrap_or("").trim();
            let name = tokens.next().unwrap_or("").trim();
            if !locale.starts_with("en_") || name.is_empty() {
                continue;
            }
            let rank = if name.contains("(Premium)") {
                4u8
            } else if name.contains("(Enhanced)") {
                3
            } else if KNOWN_GOOD.contains(&name) {
                2
            } else {
                1 // compact/novelty filler — only used if nothing better exists
            };
            if best.as_ref().map(|(r, _)| rank > *r).unwrap_or(true) {
                best = Some((rank, name.to_string()));
            }
        }
        best.map(|(_, n)| n)
    }
}

impl TtsEngine for SayEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        let t0 = Instant::now();
        let mut cmd = Command::new("say");
        if let Some(v) = &self.voice {
            cmd.args(["-v", v]);
        }
        let status = cmd
            .args(["-o", out_path, "--data-format=LEI16@24000", text])
            .status()?;
        if !status.success() {
            anyhow::bail!("say exited with {status}");
        }
        Ok(t0.elapsed().as_millis() as u64)
    }
}

/// Kokoro-82M ONNX via the uv-managed python sidecar in `sidecars/tts/`.
/// The python process stays alive (model load ~0.8 s, synth ~2.3 s per
/// sentence) and speaks one JSON line per request.
pub struct KokoroEngine {
    pub script_path: String,
    pub voice: String,
    proc: Mutex<Option<KokoroProc>>,
}

struct KokoroProc {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
    id: u64,
}

#[derive(Deserialize)]
struct KokoroLine {
    id: Option<u64>,
    #[serde(default)]
    ok: bool,
    #[serde(default)]
    error: Option<String>,
}

impl KokoroEngine {
    pub fn new(script_path: String, voice: &str) -> Self {
        Self {
            script_path,
            voice: voice.into(),
            proc: Mutex::new(None),
        }
    }

    fn spawn(&self) -> anyhow::Result<KokoroProc> {
        let py = format!(
            "{}/.venv/bin/python",
            std::path::Path::new(&self.script_path)
                .parent()
                .ok_or_else(|| anyhow::anyhow!("bad script path"))?
                .display()
        );
        let mut child = Command::new(py)
            .arg(&self.script_path)
            .arg("--serve")
            .arg("--voice")
            .arg(&self.voice)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
        let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
        Ok(KokoroProc { child, stdin, stdout, id: 0 })
    }
}

impl TtsEngine for KokoroEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        let t0 = Instant::now();
        let mut guard = self.proc.lock().unwrap();
        if guard.as_mut().map(|p| p.child.try_wait().ok().flatten().is_some()) == Some(true) {
            *guard = None;
        }
        if guard.is_none() {
            *guard = Some(self.spawn()?);
        }
        let p = guard.as_mut().unwrap();
        p.id += 1;
        let id = p.id;
        writeln!(
            p.stdin,
            "{}",
            serde_json::json!({ "id": id, "text": text, "out": out_path })
        )?;
        p.stdin.flush()?;
        // stdout also carries stray library prints — read until the line
        // for THIS request id arrives.
        let msg = loop {
            let mut line = String::new();
            p.stdout.read_line(&mut line)?;
            if line.is_empty() {
                anyhow::bail!("kokoro sidecar died");
            }
            match serde_json::from_str::<KokoroLine>(line.trim()) {
                Ok(m) if m.id == Some(id) => break m,
                _ => continue,
            }
        };
        if !msg.ok {
            anyhow::bail!("kokoro error: {}", msg.error.unwrap_or_default());
        }
        Ok(t0.elapsed().as_millis() as u64)
    }

    fn reset(&self) {
        let mut guard = self.proc.lock().unwrap();
        if let Some(mut p) = guard.take() {
            let _ = p.child.kill();
        }
    }
}

// Quitting the app must not orphan the python sidecar (it would keep the
// loaded model in RAM forever) — the Mutex-held proc is killed on drop.
impl Drop for KokoroEngine {
    fn drop(&mut self) {
        self.reset();
    }
}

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
        mut on_event: Box<dyn FnMut(ChatEvent) + Send>,
    ) -> anyhow::Result<()> {
        let t0 = Instant::now();
        self.cancel
            .store(false, std::sync::atomic::Ordering::Relaxed);
        let mut messages = vec![serde_json::json!({
            "role": "system",
            "content": "You are Hinata, a voice assistant and a warm presence. Your replies are spoken aloud: one or two short sentences, plain text, no markdown, no lists, no emoji. You remember earlier turns from the conversation you are given."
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
        // Transport blips (a stale pooled keep-alive socket whose tunnel
        // channel died, a brief Wi-Fi stall) fail the request instantly
        // while the tunnel itself is fine. Retries with backoff while
        // nothing has been spoken — measured stalls run 1–3 s, so one
        // 250 ms retry is not enough — and can never double-speak.
        let spoke = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        crate::app_log("[chat] turn start");
        let backoff = [250u64, 1000];
        let mut attempt = 0;
        let outcome = loop {
            let flag = spoke.clone();
            let mut proxy = |ev: ChatEvent| {
                if matches!(ev, ChatEvent::Delta { .. } | ChatEvent::Sentence { .. }) {
                    flag.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                on_event(ev);
            };
            match self.stream_once(&body, t0, &mut proxy) {
                ok @ Ok(_) => break ok,
                Err(e)
                    if attempt < backoff.len()
                        && !spoke.load(std::sync::atomic::Ordering::Relaxed) =>
                {
                    let wait = backoff[attempt];
                    crate::app_log(&format!(
                        "[chat] transport error before speech — retrying in {wait}ms: {e:#}"
                    ));
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    attempt += 1;
                }
                Err(e) => {
                    crate::app_log(&format!("[chat] turn failed: {e:#}"));
                    break Err(e);
                }
            }
        };
        let (first_token_ms, cancelled) = outcome?;
        if !cancelled {
            on_event(ChatEvent::Done {
                elapsed_ms: t0.elapsed().as_millis() as u64,
                first_token_ms,
            });
        }
        Ok(())
    }
}

// ---- warm server STT (parakeet-server, loopback) --------------------------

/// Newtype so an `Arc<ServerStt>` can sit behind the `Arc<dyn SttEngine>`
/// the app state holds — one instance serves both warmup and requests.
pub struct ServerSttHandle(pub std::sync::Arc<ServerStt>);

impl SttEngine for ServerSttHandle {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe(wav_path)
    }
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        self.0.transcribe_pcm(pcm)
    }
}

/// Talks to a locally-spawned `parakeet-server` (OpenAI transcription API).
/// The model stays resident, so per-turn cost is one HTTP round trip —
/// no process spawn + model load. Also enables live partials: the UI can
/// post the growing buffer while the user is still speaking.
pub struct ServerStt {
    pub port: u16,
    pub cli_path: String,
    pub model_path: String,
    child: Mutex<Option<Child>>,
}

impl ServerStt {
    fn ensure_running(&self) -> anyhow::Result<()> {
        let mut guard = self.child.lock().unwrap();
        let alive = guard
            .as_mut()
            .and_then(|c| c.try_wait().ok().flatten())
            .map(|_| false)
            .unwrap_or(true);
        if guard.is_some() && alive {
            return Ok(());
        }
        let _ = guard.take();
        let child = Command::new(&self.cli_path)
            .args([
                "--model", &self.model_path,
                "--host", "127.0.0.1",
                "--port", &self.port.to_string(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        *guard = Some(child);
        // Wait for /health (first spawn loads the model: up to ~15 s).
        for _ in 0..60 {
            if std::net::TcpStream::connect(("127.0.0.1", self.port)).is_ok() {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
        anyhow::bail!("parakeet-server did not come up on {}", self.port);
    }

    /// Post a complete WAV. Takes the buffer by value: callers already own
    /// it (file read or header wrap), and the multipart part needs owned
    /// bytes — passing `&[u8]` would add a full-buffer copy per call.
    fn post_wav(&self, wav: Vec<u8>) -> anyhow::Result<String> {
        let file = reqwest::blocking::multipart::Part::bytes(wav)
            .file_name("audio.wav")
            .mime_str("audio/wav")?;
        let form = reqwest::blocking::multipart::Form::new()
            .text("response_format", "text")
            .part("file", file);
        let text = http_blocking()
            .post(format!(
                "http://127.0.0.1:{}/v1/audio/transcriptions",
                self.port
            ))
            .timeout(std::time::Duration::from_secs(30))
            .multipart(form)
            .send()?
            .error_for_status()?
            .text()?;
        Ok(text.trim().to_string())
    }
}

impl ServerStt {
    pub fn new(port: u16, cli_path: String, model_path: String) -> Self {
        Self { port, cli_path, model_path, child: Mutex::new(None) }
    }

    /// Spawn the server and wait for its model to be ready.
    pub fn warm(&self) -> anyhow::Result<()> {
        self.ensure_running()
    }
}

impl SttEngine for ServerStt {
    fn transcribe(&self, wav_path: &str) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        let wav = std::fs::read(wav_path)?;
        self.ensure_running()?;
        let text = self.post_wav(wav)?;
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }

    /// Raw PCM in, header wrapped in memory, one loopback POST — no temp
    /// file, no disk IO on the partial or final path.
    fn transcribe_pcm(&self, pcm: &[u8]) -> anyhow::Result<TranscribeResult> {
        let t0 = Instant::now();
        self.ensure_running()?;
        let wav = with_wav_header(pcm, 16000);
        let text = self.post_wav(wav)?;
        Ok(TranscribeResult {
            text,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }
}

impl Drop for ServerStt {
    fn drop(&mut self) {
        if let Some(mut c) = self.child.lock().unwrap().take() {
            let _ = c.kill();
        }
    }
}
