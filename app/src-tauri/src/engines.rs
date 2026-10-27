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

/// Kokoro-82M via the MLX python sidecar in `sidecars/tts-mlx/`. The
/// process stays alive (first generation costs a 4–12 s graph compile,
/// absorbed by the startup warm chain) and speaks one JSON line per
/// request, matched by id.
///
/// The child is owned by a dedicated supervisor thread; callers talk to it
/// over a channel. Exactly one synthesis runs at a time (the GPU contract)
/// without holding any lock across it — the old mutex-across-read_line let
/// a hung sidecar freeze every caller forever. A caller instead gives up
/// after a bounded wait and the voice path degrades to a clean error.
pub struct KokoroEngine {
    /// Only handle to the supervisor; dropping it (engine dropped) makes
    /// the supervisor kill the python process — no orphaned model in RAM.
    tx: Mutex<std::sync::mpsc::Sender<KokoroJob>>,
    /// Bound on waiting for one synthesis. Tests shrink it to exercise the
    /// hung-sidecar path without waiting two minutes.
    #[cfg(test)]
    synth_timeout: std::time::Duration,
}

enum KokoroJob {
    Synth {
        text: String,
        out_path: String,
        reply: std::sync::mpsc::SyncSender<anyhow::Result<u64>>,
    },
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

/// Bound on one synthesis: cold start is 4–12 s of graph compile, warm is
/// 0.3–1.5 s; past this the sidecar is considered hung.
const KOKORO_SYNTH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(120);

impl KokoroEngine {
    pub fn new(script_path: String, voice: &str) -> Self {
        let (tx, rx) = std::sync::mpsc::channel();
        let owner_script = script_path.clone();
        let owner_voice = voice.to_string();
        std::thread::Builder::new()
            .name("kokoro-sidecar".into())
            .spawn(move || kokoro_owner(rx, owner_script, owner_voice))
            .expect("spawn kokoro supervisor thread");
        Self {
            tx: Mutex::new(tx),
            #[cfg(test)]
            synth_timeout: KOKORO_SYNTH_TIMEOUT,
        }
    }

    fn request(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        #[cfg(test)]
        let timeout = self.synth_timeout;
        #[cfg(not(test))]
        let timeout = KOKORO_SYNTH_TIMEOUT;
        let (reply_tx, reply_rx) = std::sync::mpsc::sync_channel(1);
        self.tx
            .lock()
            .unwrap()
            .send(KokoroJob::Synth {
                text: text.into(),
                out_path: out_path.into(),
                reply: reply_tx,
            })
            .map_err(|_| anyhow::anyhow!("kokoro supervisor stopped"))?;
        match reply_rx.recv_timeout(timeout) {
            Ok(r) => r,
            Err(_) => anyhow::bail!("kokoro synthesis did not finish within {}s", timeout.as_secs()),
        }
    }
}

impl TtsEngine for KokoroEngine {
    fn speak(&self, text: &str, out_path: &str) -> anyhow::Result<u64> {
        self.request(text, out_path)
    }
}

/// The only thread that touches the child process. Jobs run one at a time;
/// when every sender is gone (engine dropped) the sidecar is killed.
fn kokoro_owner(rx: std::sync::mpsc::Receiver<KokoroJob>, script_path: String, voice: String) {
    let mut proc: Option<KokoroProc> = None;
    while let Ok(job) = rx.recv() {
        match job {
            KokoroJob::Synth { text, out_path, reply } => {
                let r = kokoro_synth(&mut proc, &script_path, &voice, &text, &out_path);
                // The requester may have timed out already — fine.
                let _ = reply.send(r);
            }
        }
    }
    if let Some(mut p) = proc.take() {
        let _ = p.child.kill();
    }
}

fn kokoro_synth(
    proc: &mut Option<KokoroProc>,
    script_path: &str,
    voice: &str,
    text: &str,
    out_path: &str,
) -> anyhow::Result<u64> {
    let t0 = Instant::now();
    let dead = proc
        .as_mut()
        .map(|p| matches!(p.child.try_wait(), Ok(Some(_))))
        .unwrap_or(true);
    if dead {
        *proc = Some(spawn_kokoro(script_path, voice)?);
    }
    let p = proc.as_mut().unwrap();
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

fn spawn_kokoro(script_path: &str, voice: &str) -> anyhow::Result<KokoroProc> {
    let py = format!(
        "{}/.venv/bin/python",
        std::path::Path::new(script_path)
            .parent()
            .ok_or_else(|| anyhow::anyhow!("bad script path"))?
            .display()
    );
    let mut child = Command::new(py)
        .arg(script_path)
        .arg("--serve")
        .arg("--voice")
        .arg(voice)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()?;
    let stdin = child.stdin.take().ok_or_else(|| anyhow::anyhow!("no stdin"))?;
    let stdout = BufReader::new(child.stdout.take().ok_or_else(|| anyhow::anyhow!("no stdout"))?);
    Ok(KokoroProc { child, stdin, stdout, id: 0 })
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
///
/// The spawn + health wait runs OUTSIDE the state lock: the old code held
/// the mutex across up to 15 s of cold start, serializing every partial
/// and final behind it. Concurrent callers either get the healthy server
/// or wait (bounded) on the single in-flight start.
pub struct ServerStt {
    pub port: u16,
    pub cli_path: String,
    pub model_path: String,
    state: Mutex<SttSupervisor>,
}

struct SttSupervisor {
    child: Option<Child>,
    /// The server answered /health (it binds only after the model is
    /// resident, so this means "ready to transcribe").
    ready: bool,
    /// One thread owns the current spawn+health wait; others wait on it.
    starting: bool,
}

/// Cold start = process spawn + 1.1B model load, measured ~5–15 s; past
/// this the spawn is treated as failed and killed.
const STT_START_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(60);

enum StartClaim {
    Ready,
    /// This thread owns the cold start (runs outside any lock).
    Claimed,
    /// Another thread is starting the server; wait for its outcome.
    Waiting,
}

impl ServerStt {
    fn claim(&self) -> StartClaim {
        let mut s = self.state.lock().unwrap();
        if s.ready && s.child.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None))) {
            return StartClaim::Ready;
        }
        if s.starting {
            return StartClaim::Waiting;
        }
        s.starting = true;
        s.ready = false;
        if let Some(mut c) = s.child.take() {
            let _ = c.kill();
        }
        StartClaim::Claimed
    }

    fn ensure_running(&self) -> anyhow::Result<()> {
        match self.claim() {
            StartClaim::Ready => Ok(()),
            StartClaim::Claimed => {
                let outcome = self.spawn_and_wait();
                let mut s = self.state.lock().unwrap();
                s.starting = false;
                match outcome {
                    Ok(child) => {
                        s.child = Some(child);
                        s.ready = true;
                        Ok(())
                    }
                    Err(e) => {
                        s.ready = false;
                        Err(e)
                    }
                }
            }
            StartClaim::Waiting => {
                let deadline = Instant::now() + STT_START_TIMEOUT;
                loop {
                    {
                        let s = self.state.lock().unwrap();
                        if s.ready {
                            return Ok(());
                        }
                        if !s.starting {
                            anyhow::bail!("parakeet-server failed to start (another thread's attempt)");
                        }
                    }
                    if Instant::now() > deadline {
                        anyhow::bail!("parakeet-server start timed out");
                    }
                    std::thread::sleep(std::time::Duration::from_millis(250));
                }
            }
        }
    }

    /// Spawn the server and poll /health until it responds. Runs with no
    /// lock held; the caller installs the result under the lock.
    fn spawn_and_wait(&self) -> anyhow::Result<Child> {
        let mut child = Command::new(&self.cli_path)
            .args([
                "--model", &self.model_path,
                "--host", "127.0.0.1",
                "--port", &self.port.to_string(),
            ])
            .stdout(Stdio::null())
            .stderr(Stdio::inherit())
            .spawn()?;
        let deadline = Instant::now() + STT_START_TIMEOUT;
        loop {
            if matches!(child.try_wait(), Ok(Some(_))) {
                anyhow::bail!("parakeet-server exited during startup");
            }
            if get_healthy(self.port) {
                return Ok(child);
            }
            if Instant::now() >= deadline {
                let _ = child.kill();
                anyhow::bail!(
                    "parakeet-server not healthy on {} within {}s",
                    self.port,
                    STT_START_TIMEOUT.as_secs()
                );
            }
            std::thread::sleep(std::time::Duration::from_millis(250));
        }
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
        Self {
            port,
            cli_path,
            model_path,
            state: Mutex::new(SttSupervisor { child: None, ready: false, starting: false }),
        }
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
        if let Some(mut c) = self.state.lock().unwrap().child.take() {
            let _ = c.kill();
        }
    }
}

/// GET /health. The server binds its port only AFTER the model is resident
/// (parakeet-server main.cpp: Model::load precedes svr.listen), so a 200
/// means ready to transcribe — a bare TCP connect also worked but only by
/// accident of that ordering; this matches what the code claims.
fn get_healthy(port: u16) -> bool {
    http_blocking()
        .get(format!("http://127.0.0.1:{port}/health"))
        .timeout(std::time::Duration::from_millis(500))
        .send()
        .map(|r| r.status().is_success())
        .unwrap_or(false)
}

#[cfg(test)]
mod sidecar_tests {
    use super::*;
    use std::time::Duration;

    /// A free loopback port (bind-and-release; a rare collision just means
    /// the stub fails to bind and the test fails loudly).
    fn free_port() -> u16 {
        std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port()
    }

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("hinata-sidecar-test-{tag}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// A stub kokoro sidecar: the engine takes the SCRIPT path and derives
    /// `<parent>/.venv/bin/python`, so the fixture builds that shape around
    /// a tiny sh wrapper (a symlink to /usr/bin/python3 would make the CLT
    /// shim dispatch on the name `python` and refuse to run).
    fn kokoro_fixture(tag: &str, body: &str) -> (KokoroEngine, std::path::PathBuf) {
        let dir = tmpdir(tag);
        let venv_bin = dir.join(".venv/bin");
        std::fs::create_dir_all(&venv_bin).unwrap();
        let py = venv_bin.join("python");
        std::fs::write(&py, "#!/bin/sh\nexec python3 \"$@\"\n").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&py, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let script = dir.join("speak_mlx_stub.py");
        std::fs::write(&script, body).unwrap();
        (KokoroEngine::new(script.to_string_lossy().into(), "af_heart"), dir)
    }

    const KOKORO_OK: &str = r#"
import sys, json, time, os
for line in sys.stdin:
    req = json.loads(line)
    time.sleep(float(os.environ.get("STUB_DELAY", "0.05")))
    with open(req["out"], "wb") as f:
        f.write(b"RIFFstub")
    print(json.dumps({"id": req["id"], "ok": True}), flush=True)
"#;

    /// Synthesis then dies without answering, on every request.
    const KOKORO_DIES: &str = r#"
import sys, json
for line in sys.stdin:
    json.loads(line)
    sys.exit(3)
"#;

    #[test]
    fn kokoro_synthesizes_via_the_owner_thread() {
        let (engine, dir) = kokoro_fixture("ok", KOKORO_OK);
        let out = dir.join("out.wav");
        let ms = engine
            .speak("hello", &out.to_string_lossy())
            .expect("synth ok");
        assert!(ms < 10_000);
        assert_eq!(std::fs::read(&out).unwrap(), b"RIFFstub");
        // Second request reuses the live sidecar (stub has no respawn
        // marker; success is the assertion — a respawn would also pass,
        // the die test below covers that path).
        engine.speak("again", &out.to_string_lossy()).unwrap();
    }

    #[test]
    fn kokoro_respawns_after_mid_request_death() {
        let (engine, dir) = kokoro_fixture("die", KOKORO_DIES);
        let out = dir.join("out.wav");
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
        // The supervisor noticed the death and spawned a fresh sidecar —
        // but this stub dies every time, so the retry must ALSO surface a
        // clean error, not hang. Bounded by the caller timeout either way.
        let t0 = Instant::now();
        assert!(engine.speak("hello", &out.to_string_lossy()).is_err());
        assert!(t0.elapsed() < Duration::from_secs(30), "error must be prompt");
    }

    #[test]
    fn kokoro_hung_sidecar_times_out_instead_of_freezing_forever() {
        let never = r#"
import sys, json, time
for line in sys.stdin:
    json.loads(line)
    time.sleep(600)
"#;
        let (mut engine, dir) = kokoro_fixture("hang", never);
        // Shrink the caller wait: this constructor knob exists for tests.
        engine.synth_timeout = Duration::from_secs(1);
        let out = dir.join("out.wav");
        let t0 = Instant::now();
        let err = engine.speak("hello", &out.to_string_lossy()).unwrap_err();
        assert!(t0.elapsed() < Duration::from_secs(5), "timeout must bound the wait");
        assert!(err.to_string().contains("did not finish"), "got: {err}");
    }

    /// A stub parakeet-server: answers GET /health and POST transcriptions.
    /// Writes `<model>.started` so tests can count spawns.
    fn parakeet_fixture(tag: &str) -> (ServerStt, std::path::PathBuf) {
        let dir = tmpdir(tag);
        let script = dir.join("parakeet_stub.py");
        std::fs::write(
            &script,
            r#"#!/usr/bin/env python3
import sys, json
from http.server import BaseHTTPRequestHandler, HTTPServer
args = sys.argv[1:]
port = int(args[args.index("--port") + 1])
model = args[args.index("--model") + 1]
open(model + ".started", "w").write("1")
class H(BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/health":
            body = b'{"status":"ok"}'
            self.send_response(200)
            self.send_header("Content-Length", str(len(body)))
            self.end_headers()
            self.wfile.write(body)
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        self.rfile.read(n)
        body = b"stub transcript"
        self.send_response(200)
        self.send_header("Content-Type", "text/plain")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)
    def log_message(self, *a):
        pass
HTTPServer(("127.0.0.1", port), H).serve_forever()
"#,
        )
        .unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let model = dir.join("stub-model.gguf");
        std::fs::write(&model, b"stub").unwrap();
        (
            ServerStt::new(
                free_port(),
                script.to_string_lossy().into(),
                model.to_string_lossy().into(),
            ),
            dir,
        )
    }

    fn started_spawns(dir: &std::path::Path) -> usize {
        std::fs::read_dir(dir)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().ends_with(".started"))
            .count()
    }

    #[test]
    fn parakeet_spawns_once_and_transcribes() {
        let (stt, dir) = parakeet_fixture("single");
        let r = stt.transcribe_pcm(&[0u8; 1600]).expect("transcribe");
        assert_eq!(r.text, "stub transcript");
        // Second turn: fast path, no new spawn.
        stt.transcribe_pcm(&[0u8; 1600]).unwrap();
        assert_eq!(started_spawns(&dir), 1, "a live server must not respawn");
    }

    #[test]
    fn parakeet_concurrent_callers_spawn_one_server() {
        let (stt, dir) = parakeet_fixture("concurrent");
        let dir = std::sync::Arc::new(dir);
        let stt = std::sync::Arc::new(stt);
        let mut handles = Vec::new();
        for _ in 0..4 {
            let stt = stt.clone();
            handles.push(std::thread::spawn(move || {
                stt.transcribe_pcm(&[0u8; 1600]).expect("transcribe");
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        assert_eq!(started_spawns(&dir), 1, "exactly one cold start");
    }
}
