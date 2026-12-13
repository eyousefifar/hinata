//! The IPC surface: fourteen thin commands (≤ 25 lines each) that adapt the
//! engines to Tauri. Business logic lives in the engines; the commands
//! own only the IPC mechanics — raw bodies, blocking-pool hops, the
//! reused TTS wav path — and map every failure through `AppError`.

use crate::assistant::{AssistantStore, DaySnapshot, FocusSession};
use crate::error::{app_err, AppError};
use crate::logging::app_log;
use crate::stt::{SttEngine, TranscribeResult};
use crate::tts::TtsEngine;
use crate::wav;
use crate::{chat, config, WARMED};
use chat::{ChatEngine, ChatEvent, ChatMessage};
use std::sync::Arc;
use tauri::State;

/// The engines shared with every command; built once in `run()`.
pub(crate) struct AppState {
    pub(crate) stt: Arc<dyn SttEngine>,
    pub(crate) tts: Arc<dyn TtsEngine>,
    pub(crate) chat: Arc<dyn ChatEngine>,
    /// Shared with whichever engine was built; chat_cancel flips it.
    pub(crate) cancel: Arc<std::sync::atomic::AtomicBool>,
    /// Day/focus store for the UI. `None` only when the DB failed to open.
    pub(crate) assistant: Option<Arc<AssistantStore>>,
}

fn store(state: &AppState) -> Result<Arc<AssistantStore>, AppError> {
    state
        .assistant
        .clone()
        .ok_or_else(|| AppError::msg("assistant", "day store unavailable"))
}

/// The raw PCM body of a binary invoke (16 kHz mono i16 from the capture
/// worklet). One clone hands the bytes to the blocking pool.
fn raw_pcm(request: &tauri::ipc::Request<'_>) -> Result<Vec<u8>, AppError> {
    match request.body() {
        tauri::ipc::InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        _ => Err(AppError::msg("stt", "expected raw bytes body")),
    }
}

/// The most recent real utterance, kept on disk for offline diagnosis.
/// Overwritten every turn — never accumulates. Runs on its own thread: the
/// transcription never waits for the disk.
fn save_last_utt(dir: std::path::PathBuf, pcm: Vec<u8>) {
    let kb = pcm.len() / 1024;
    let wav = wav::with_wav_header(&pcm, 16000);
    if std::fs::create_dir_all(&dir).is_ok() {
        let _ = std::fs::write(dir.join("last-utterance.wav"), wav);
    }
    app_log(&format!("[audio] saved last-utterance.wav ({kb} KB)"));
}

/// Live partial transcription of the growing capture buffer (raw PCM; no
/// disk IO). Errors surface as an empty string — partials are best-effort.
#[tauri::command]
pub(crate) async fn stt_partial(
    request: tauri::ipc::Request<'_>,
    state: State<'_, AppState>,
) -> Result<String, AppError> {
    let pcm = raw_pcm(&request)?;
    let stt = state.stt.clone();
    tauri::async_runtime::spawn_blocking(move || {
        // Partials are best-effort, but never silently: a persistent
        // sidecar failure would otherwise show up as "no live transcript"
        // with nothing in the log.
        match stt.transcribe_pcm(&pcm) {
            Ok(r) => r.text,
            Err(e) => {
                app_log(&format!("[stt] partial failed: {e:#}"));
                String::new()
            }
        }
    })
    .await
    .map_err(|e| AppError::new("stt", anyhow::Error::msg(e)))
}

/// Final utterance: raw PCM in → transcript out. The diagnostic
/// last-utterance.wav is written on its own thread; the transcription is
/// in-memory end to end.
#[tauri::command]
pub(crate) async fn stt_final(
    request: tauri::ipc::Request<'_>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TranscribeResult, AppError> {
    let pcm = raw_pcm(&request)?;
    use tauri::Manager as _;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::msg("stt", e.to_string()))?;
    let pcm_for_diag = pcm.clone();
    std::thread::spawn(move || save_last_utt(dir, pcm_for_diag));
    let stt = state.stt.clone();
    tauri::async_runtime::spawn_blocking(move || stt.transcribe_pcm(&pcm))
        .await
        .map_err(|e| AppError::new("stt", anyhow::Error::msg(e)))?
        .inspect(|r| app_log(&format!("[stt] final {:?} in {}ms", r.text, r.elapsed_ms)))
        .map_err(app_err("stt"))
}

#[tauri::command]
pub(crate) fn chat(
    user_text: String,
    history: Vec<ChatMessage>,
    on_event: tauri::ipc::Channel<ChatEvent>,
    state: State<AppState>,
) -> Result<(), AppError> {
    // Proof the IPC crossing happened; the engine logs its own turn start
    // next. A gap between these two lines means the engine thread died.
    app_log(&format!(
        "[chat] invoke ({} chars, {} history turns)",
        user_text.len(),
        history.len()
    ));
    let engine = state.chat.clone();
    std::thread::spawn(move || {
        let _ = engine.stream(&history, &user_text, Box::new(move |ev| {
            // Send moves the event — a clone here would copy every token.
            let _ = on_event.send(ev);
        }));
    });
    Ok(())
}

#[tauri::command]
pub(crate) fn chat_cancel(state: State<AppState>) {
    // Playback stop happens client-side; the synth process stays warm
    // (killing the Kokoro sidecar would cost seconds of re-warm-up).
    state
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
}

// ---- Conversation history (the app-level "memory") -----------------------

fn history_path(app: &tauri::AppHandle) -> Result<std::path::PathBuf, AppError> {
    use tauri::Manager as _;
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::msg("history", e.to_string()))?;
    std::fs::create_dir_all(&dir).map_err(|e| AppError::new("history", e.into()))?;
    Ok(dir.join("history.json"))
}

#[tauri::command]
pub(crate) async fn history_load(app: tauri::AppHandle) -> Result<Vec<ChatMessage>, AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = history_path(&app)?;
        match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).map_err(|e| AppError::new("history", e.into())),
            Err(_) => Ok(Vec::new()),
        }
    })
    .await
    .map_err(|e| AppError::new("history", anyhow::Error::msg(e)))?
}

#[tauri::command]
pub(crate) async fn history_save(
    app: tauri::AppHandle,
    history: Vec<ChatMessage>,
) -> Result<(), AppError> {
    tauri::async_runtime::spawn_blocking(move || {
        // Keep the file bounded: the model only ever sees the last few turns.
        let trimmed: Vec<ChatMessage> =
            history.iter().rev().take(100).rev().cloned().collect();
        let bytes = serde_json::to_vec(&trimmed).map_err(|e| AppError::new("history", e.into()))?;
        std::fs::write(history_path(&app)?, bytes).map_err(|e| AppError::new("history", e.into()))
    })
    .await
    .map_err(|e| AppError::new("history", anyhow::Error::msg(e)))?
}

/// Synthesize one sentence → raw WAV bytes over the IPC (no base64, no
/// data-URL on the webview side). Timings go to the app log.
#[tauri::command]
pub(crate) async fn tts_speak(
    app: tauri::AppHandle,
    text: String,
    state: State<'_, AppState>,
) -> Result<tauri::ipc::Response, AppError> {
    use tauri::Manager as _;
    let tts = state.tts.clone();
    let dir = app
        .path()
        .app_data_dir()
        .map_err(|e| AppError::msg("tts", e.to_string()))?;
    tauri::async_runtime::spawn_blocking(move || {
        // One reused file per app: synth → read → overwritten next time.
        // No unique /tmp names churning per sentence, no delete round trip.
        let _ = std::fs::create_dir_all(&dir);
        let path = dir.join("tts-turn.wav");
        let synth_ms = tts
            .speak(&text, &path.to_string_lossy())
            .map_err(app_err("tts"))?;
        let bytes = std::fs::read(&path).map_err(|e| AppError::new("tts", e.into()))?;
        app_log(&format!("[tts] {synth_ms}ms {} bytes", bytes.len()));
        Ok(tauri::ipc::Response::new(bytes))
    })
    .await
    .map_err(|e| AppError::new("tts", anyhow::Error::msg(e)))?
}

#[tauri::command]
pub(crate) fn log_line(msg: String) {
    app_log(&msg);
}

/// Backend-only end-to-end check: fixture WAV → STT → chat first sentence
/// → TTS. Opt-in (`HINATA_SELFTEST=1`) so ordinary launches don't burn the
/// GPU right after warmup; the report also goes to /tmp/hinata-app.log.
#[tauri::command]
pub(crate) async fn selftest(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    if !config::selftest_enabled() {
        app_log("[selftest] skipped (set HINATA_SELFTEST=1)");
        return Ok(vec!["selftest skipped (HINATA_SELFTEST=1 to run)".into()]);
    }
    let stt = state.stt.clone();
    let tts = state.tts.clone();
    let chat = state.chat.clone();
    tauri::async_runtime::spawn_blocking(move || selftest_body(stt, tts, chat))
        .await
        .map_err(|e| AppError::new("selftest", anyhow::Error::msg(e)))?
        .map_err(|e| AppError::msg("selftest", e))
}

fn selftest_body(
    stt: Arc<dyn SttEngine>,
    tts: Arc<dyn TtsEngine>,
    chat: Arc<dyn ChatEngine>,
) -> Result<Vec<String>, String> {
    // Wait for the warm chain: a diagnostic that runs during GPU contention
    // measures the wrong thing (and occasionally fails spuriously).
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(45);
    while !WARMED.load(std::sync::atomic::Ordering::Relaxed) {
        if std::time::Instant::now() > deadline {
            app_log("[selftest] warm chain did not finish in 45s; running anyway");
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    let mut report = Vec::new();
    let mut step = |label: String, ms: u64| {
        report.push(format!("{label} {ms}ms"));
        app_log(&format!("[selftest] {label} {ms}ms"));
    };
    let t0 = std::time::Instant::now();
    // Self-contained seed: synthesize English, feed it back through ASR.
    let seed = std::env::temp_dir().join(format!(
        "hinata-selftest-seed-{}.wav",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let seed_ms = tts
        .speak("Hello, this is a Hinata self test.", &seed.to_string_lossy())
        .map_err(|e| {
            app_log(&format!("[selftest] seed tts failed: {e}"));
            e.to_string()
        })?;
    step("tts seed".into(), seed_ms);
    let tr = stt.transcribe(&seed.to_string_lossy()).map_err(|e| {
        app_log(&format!("[selftest] STT failed: {e}"));
        e.to_string()
    })?;
    let _ = std::fs::remove_file(&seed);
    step(format!("stt {:?}", tr.text), tr.elapsed_ms);

    let t1 = std::time::Instant::now();
    struct Collector {
        first_sentence: String,
        first_token_ms: u64,
    }
    let col = Arc::new(std::sync::Mutex::new(Collector {
        first_sentence: String::new(),
        first_token_ms: 0,
    }));
    let sink = col.clone();
    chat
        .stream(&[], &tr.text, Box::new(move |ev| {
            let mut c = sink.lock().unwrap();
            match &ev {
                ChatEvent::Sentence { text } => {
                    if c.first_sentence.is_empty() {
                        c.first_sentence = text.clone();
                    }
                }
                ChatEvent::Done { first_token_ms: f, .. } => c.first_token_ms = *f,
                _ => {}
            }
        }))
        .map_err(|e| {
            app_log(&format!("[selftest] chat failed: {e}"));
            e.to_string()
        })?;
    // stream() is synchronous: the collector is done once it returns.
    let (first_sentence, first_token_ms) = {
        let c = col.lock().unwrap();
        (c.first_sentence.clone(), c.first_token_ms)
    };
    step(format!("chat 1st sentence {:?}", first_sentence), t1.elapsed().as_millis() as u64);
    step("chat first_token".into(), first_token_ms);

    let out = std::env::temp_dir().join(format!(
        "hinata-selftest-{}.wav",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let synth_ms = tts.speak(&first_sentence, &out.to_string_lossy()).map_err(|e| {
        app_log(&format!("[selftest] tts failed: {e}"));
        e.to_string()
    })?;
    let bytes = std::fs::read(&out).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(&out);
    step(format!("tts {} bytes", bytes.len()), synth_ms);

    report.push(format!("TOTAL {}ms", t0.elapsed().as_millis()));
    app_log(&format!("[selftest] TOTAL {}ms", t0.elapsed().as_millis()));
    Ok(report)
}

// ---- day + focus (UI surface) ----------------------------------------------

/// Everything the day panel needs, in one read (ADR-017). The same query is
/// injected into a `DayQuery` prompt by the agent.
#[tauri::command]
pub(crate) async fn day_snapshot(state: State<'_, AppState>) -> Result<DaySnapshot, AppError> {
    let store = store(&state)?;
    tauri::async_runtime::spawn_blocking(move || store.day_snapshot())
        .await
        .map_err(|e| AppError::msg("assistant", e.to_string()))?
        .map_err(app_err("assistant"))
}

#[tauri::command]
pub(crate) fn focus_start(
    state: State<'_, AppState>,
    label: Option<String>,
    task_id: Option<i64>,
    planned_minutes: Option<i64>,
) -> Result<FocusSession, AppError> {
    state
        .assistant
        .as_ref()
        .ok_or_else(|| AppError::msg("assistant", "day store unavailable"))?
        .start_focus(task_id, label.as_deref(), planned_minutes.unwrap_or(25))
        .map_err(app_err("focus"))
}

#[tauri::command]
pub(crate) fn focus_status(state: State<'_, AppState>) -> Result<Option<FocusSession>, AppError> {
    state
        .assistant
        .as_ref()
        .ok_or_else(|| AppError::msg("assistant", "day store unavailable"))?
        .active_focus()
        .map_err(|e| AppError::msg("focus", e.to_string()))
}

#[tauri::command]
pub(crate) fn focus_distraction(state: State<'_, AppState>) -> Result<FocusSession, AppError> {
    state
        .assistant
        .as_ref()
        .ok_or_else(|| AppError::msg("assistant", "day store unavailable"))?
        .log_distraction()
        .map_err(app_err("focus"))
}

#[tauri::command]
pub(crate) fn focus_end(
    state: State<'_, AppState>,
    note: Option<String>,
    complete_task: Option<bool>,
) -> Result<FocusSession, AppError> {
    state
        .assistant
        .as_ref()
        .ok_or_else(|| AppError::msg("assistant", "day store unavailable"))?
        .end_focus(note.as_deref(), complete_task.unwrap_or(false))
        .map_err(app_err("focus"))
}
