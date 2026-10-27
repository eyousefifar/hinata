mod agent;
mod assistant;
mod chat;
mod http;
mod stt;
mod tts;
mod wav;
mod error;
mod pipeline;
mod prompt;

use error::{app_err, AppError};

use agent::RigAgentEngine;
use chat::{ChatEngine, ChatEvent, ChatMessage, LlamaChatEngine};
use stt::{ParakeetEngine, ServerStt, ServerSttHandle, SttEngine, TranscribeResult};
use tts::{KokoroEngine, SayEngine, TtsEngine};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use tauri::State;

/// Resolve a repo-relative dev path against the src-tauri dir.
fn repo_path(rel: &str) -> String {
    let manifest = env!("CARGO_MANIFEST_DIR");
    format!("{manifest}/../../{rel}")
}

fn env_or_envpath(env_key: &str, repo_rel: &str) -> String {
    std::env::var(env_key).unwrap_or_else(|_| repo_path(repo_rel))
}

struct AppState {
    stt: Arc<dyn SttEngine>,
    tts: Arc<dyn TtsEngine>,
    chat: Arc<dyn ChatEngine>,
    /// Shared with whichever engine was built; chat_cancel flips it.
    cancel: Arc<std::sync::atomic::AtomicBool>,
}

fn temp_wav(label: &str) -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir()
        .join(format!("hinata-{label}-{nanos}.wav"))
        .to_string_lossy()
        .to_string()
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
async fn stt_partial(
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
                crate::app_log(&format!("[stt] partial failed: {e:#}"));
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
async fn stt_final(
    request: tauri::ipc::Request<'_>,
    app: tauri::AppHandle,
    state: State<'_, AppState>,
) -> Result<TranscribeResult, AppError> {
    let pcm = raw_pcm(&request)?;
    use tauri::Manager as _;
    let dir = app.path().app_data_dir().map_err(|e| AppError::msg("stt", e.to_string()))?;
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
fn chat(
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
async fn history_load(app: tauri::AppHandle) -> Result<Vec<ChatMessage>, AppError> {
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
async fn history_save(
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

#[tauri::command]
fn chat_cancel(state: State<AppState>) {
    // Playback stop happens client-side; the synth process stays warm
    // (killing the Kokoro sidecar would cost seconds of re-warm-up).
    state
        .cancel
        .store(true, std::sync::atomic::Ordering::Relaxed);
}


/// Synthesize one sentence → raw WAV bytes over the IPC (no base64, no
/// data-URL on the webview side). Timings go to the app log.
#[tauri::command]
async fn tts_speak(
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

static WARMED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Append-only app log, shared by every thread. The handle stays open —
/// open+close per line was syscall churn under partial traffic — but each
/// line is flushed so diagnostics survive a hard kill.
pub(crate) fn app_log(msg: &str) {
    use std::io::Write as _;
    static LOG: std::sync::OnceLock<Option<std::sync::Mutex<std::io::BufWriter<std::fs::File>>>> =
        std::sync::OnceLock::new();
    let log = LOG.get_or_init(|| {
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open("/tmp/hinata-app.log")
            .ok()
            .map(|f| std::sync::Mutex::new(std::io::BufWriter::new(f)))
    });
    if let Some(f) = log.as_ref() {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_secs();
        let mut f = f.lock().unwrap();
        let _ = writeln!(f, "[{now}] {msg}");
        let _ = f.flush();
    }
}

#[tauri::command]
fn log_line(msg: String) {
    app_log(&msg);
}

/// Backend-only end-to-end check: fixture WAV → STT → chat first sentence
/// → TTS. Opt-in (`HINATA_SELFTEST=1`) so ordinary launches don't burn the
/// GPU right after warmup; the report also goes to /tmp/hinata-app.log.
#[tauri::command]
async fn selftest(state: State<'_, AppState>) -> Result<Vec<String>, AppError> {
    if std::env::var("HINATA_SELFTEST").as_deref() != Ok("1") {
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
    let wav = repo_path("models/sample.wav");
    let tr = stt.transcribe(&wav).map_err(|e| {
        app_log(&format!("[selftest] STT failed: {e}"));
        e.to_string()
    })?;
    step(format!("stt {:?}", tr.text), tr.elapsed_ms);

    let t1 = std::time::Instant::now();
    struct Collector {
        first_sentence: String,
        first_token_ms: u64,
    }
    let col = std::sync::Arc::new(std::sync::Mutex::new(Collector {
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

    let out = temp_wav("selftest");
    let synth_ms = tts.speak(&first_sentence, &out).map_err(|e| {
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

/// Mac-local assistant database. Stage 2 adds sixpath sync.
fn assistant_db_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = format!("{home}/Library/Application Support/com.hinata.mac");
    let _ = std::fs::create_dir_all(&dir);
    format!("{dir}/hinata.db")
}

fn plain_chat_engine(base_url: String, cancel: Arc<AtomicBool>) -> LlamaChatEngine {
    LlamaChatEngine {
        base_url,
        model: std::env::var("HINATA_CHAT_MODEL")
            .unwrap_or_else(|_| "qwen3.8-9b-distill-q4km".into()),
        cancel,
    }
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    // STT: warm `parakeet-server` (model resident, HTTP round trip per
    // turn, live partials possible). HINATA_STT=cli falls back to the
    // spawn-per-utterance CLI engine.
    let mut warm_stt: Option<Arc<ServerStt>> = None;
    let stt: Arc<dyn SttEngine> = match std::env::var("HINATA_STT").as_deref() {
        Ok("cli") => Arc::new(ParakeetEngine {
            cli_path: env_or_envpath("HINATA_STT_CLI", "parakeet.cpp/build/examples/cli/parakeet-cli"),
            model_path: env_or_envpath("HINATA_STT_MODEL", "models/tdt-1.1b-q8_0.gguf"),
        }),
        _ => {
            let server = ServerStt::new(
                std::env::var("HINATA_STT_PORT")
                    .ok()
                    .and_then(|p| p.parse().ok())
                    .unwrap_or(18092),
                env_or_envpath(
                    "HINATA_STT_SERVER",
                    "parakeet.cpp/build/examples/server/parakeet-server",
                ),
                env_or_envpath("HINATA_STT_MODEL", "models/tdt-1.1b-q8_0.gguf"),
            );
            let server = Arc::new(server);
            warm_stt = Some(server.clone());
            Arc::new(ServerSttHandle(server))
        }
    };
    // Engines: MLX Kokoro (M4 GPU, bf16, af_heart) is the default because it
    // is both the most natural and fast enough (0.44 s / 5.5 s sentence,
    // measured). `say` remains the bootstrap fallback (voice.md).
    let tts: Arc<dyn TtsEngine> = match std::env::var("HINATA_TTS").as_deref() {
        Ok("say") => {
            let voice = std::env::var("HINATA_TTS_VOICE")
                .ok()
                .or_else(SayEngine::detect_best_voice);
            app_log(&format!("[tts] engine=say voice={voice:?}"));
            Arc::new(SayEngine { voice })
        }
        Ok("kokoro-onnx") => Arc::new(KokoroEngine::new(
            env_or_envpath("HINATA_TTS_SCRIPT", "app/sidecars/tts/speak.py"),
            &std::env::var("HINATA_TTS_VOICE").unwrap_or_else(|_| "af_heart".into()),
        )),
        _ => {
            let script = env_or_envpath("HINATA_TTS_SCRIPT", "app/sidecars/tts-mlx/speak_mlx.py");
            app_log(&format!("[tts] engine=kokoro script={script}"));
            Arc::new(KokoroEngine::new(
                script,
                &std::env::var("HINATA_TTS_VOICE").unwrap_or_else(|_| "af_heart".into()),
            ))
        }
    };
    let cancel = Arc::new(AtomicBool::new(false));
    let chat_url = std::env::var("HINATA_CHAT_URL")
        .unwrap_or_else(|_| "http://127.0.0.1:18091/v1".into());
    let assistant_store_for_scheduler: Option<Arc<assistant::AssistantStore>>;
    let assistant_store: Option<Arc<assistant::AssistantStore>> =
        match assistant::AssistantStore::open(&assistant_db_path()) {
            Ok(st) => Some(Arc::new(st)),
            Err(e) => {
                app_log(&format!("[assistant] db open failed: {e}"));
                None
            }
        };
    assistant_store_for_scheduler = assistant_store.clone();
    let chat_engine: Arc<dyn ChatEngine> = if std::env::var("HINATA_AGENT").as_deref() == Ok("0") {
        app_log("[agent] off (HINATA_AGENT=0) — plain chat engine");
        Arc::new(plain_chat_engine(chat_url, cancel.clone()))
    } else {
        // SAFETY: runs once in `run()` before any thread spawns, so no
        // concurrent reader of the environment exists.
        unsafe {
            std::env::set_var("LLAMACPP_API_BASE_URL", &chat_url);
            std::env::set_var("LLAMACPP_API_KEY", "optional-local");
        }
        match agent::build_model() {
            Ok(model) => {
                let search = std::env::var("HINATA_SEARCH_URL")
                    .unwrap_or_else(|_| "http://127.0.0.1:18088".into());
                app_log(&format!(
                    "[agent] rig + web_search + day tools ({})",
                    assistant_store.is_some()
                ));
                Arc::new(RigAgentEngine {
                    model,
                    search_base_url: search,
                    assistant: assistant_store.clone(),
                    cancel: cancel.clone(),
                })
            }
            Err(e) => {
                app_log(&format!("[agent] rig init failed ({e}) — plain chat engine"));
                Arc::new(plain_chat_engine(chat_url, cancel.clone()))
            }
        }
    };

    // Restart hygiene: SIGTERM-killed previous instances orphan their GPU
    // sidecars, and two Kokoro processes contending for Metal at launch can
    // wedge the warm chain. Kill strays; our own are spawned after this.
    for stray in ["speak_mlx.py", "parakeet-server"] {
        let _ = std::process::Command::new("pkill").args(["-f", stray]).output();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));

    // Startup warm, strictly serialized: TTS first (mlx graph compile is
    // fragile under GPU contention), then the parakeet server model load.
    {
        let tts_warm = tts.clone();
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(500));
            {
                let path = std::env::temp_dir().join("hinata-warmup.wav");
                let t0 = std::time::Instant::now();
                match tts_warm.speak("Hello, I am ready when you are.", &path.to_string_lossy()) {
                    Ok(_) => app_log(&format!("[tts] warm ok in {}ms", t0.elapsed().as_millis())),
                    Err(e) => app_log(&format!("[tts] warm failed: {e}")),
                }
                let _ = std::fs::remove_file(&path);
            }
            if let Some(stt_server) = warm_stt {
                match stt_server.warm() {
                    Ok(_) => app_log("[stt] server warm ok"),
                    Err(e) => app_log(&format!("[stt] server warm failed: {e}")),
                }
            }
            WARMED.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }

    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .setup(move |app| {
            // M2: proactive alarms — tick every 20 s, speak due messages.
            if let Some(alarm_store) = assistant_store_for_scheduler {
                use tauri::Emitter as _;
                let handle = app.handle().clone();
                let alarm_handle = handle.clone();
                std::thread::spawn(move || {
                    let handle = alarm_handle;
                    loop {
                    std::thread::sleep(std::time::Duration::from_secs(20));
                    match alarm_store.fire_due_alarms() {
                        Ok(fired) => {
                            for a in fired {
                                let _ = handle.emit("assistant_due", a.message.clone());
                                app_log(&format!("[alarm] fired: {}", a.message));
                            }
                        }
                        Err(e) => app_log(&format!("[alarm] tick failed: {e}")),
                    }
                }
                });
            }
            Ok(())
        })
        .manage(AppState { stt, tts, chat: chat_engine, cancel })
        .invoke_handler(tauri::generate_handler![
            stt_partial,
            stt_final,
            chat,
            chat_cancel,
            tts_speak,
            history_load,
            history_save,
            log_line,
            selftest
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod command_registry_tests {
    /// Every `#[tauri::command]` fn must appear in the generate_handler list.
    /// Catches the "Command not found" class of bug at test time — this has
    /// shipped twice before (write_last_utt, stt_partial).
    ///
    /// Scans EVERY .rs file under src/ at test time (no list to forget to
    /// update when commands move between modules).
    #[test]
    fn every_command_is_registered() {
        fn collect_rs(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
            for entry in std::fs::read_dir(dir).expect("src dir readable") {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    collect_rs(&path, out);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    out.push(path);
                }
            }
        }
        let mut files = Vec::new();
        collect_rs(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut files);
        assert!(files.len() >= 5, "src walk found too few files — walk rot");

        let lib_src = include_str!("lib.rs");
        let mut commands = Vec::new();
        for file in &files {
            let src = std::fs::read_to_string(file).expect("read source");
            let mut expect_fn = false;
            for line in src.lines() {
                let line = line.trim();
                if line == "#[tauri::command]" {
                    expect_fn = true;
                    continue;
                }
                if expect_fn {
                    // commands may be sync (`fn`) or async (`async fn`)
                    let line = line.strip_prefix("async ").unwrap_or(line);
                    if let Some(rest) = line.strip_prefix("fn ") {
                        let name: String = rest
                            .chars()
                            .take_while(|c| c.is_alphanumeric() || *c == '_')
                            .collect();
                        if !name.is_empty() {
                            commands.push(name);
                        }
                        expect_fn = false;
                    } else if !line.is_empty() && !line.starts_with("//") {
                        expect_fn = false;
                    }
                }
            }
        }
        assert!(commands.len() >= 9, "expected the known commands — parser rot");
        let handler = lib_src
            .split("generate_handler!")
            .nth(1)
            .expect("generate_handler list");
        for name in commands {
            assert!(
                handler.contains(&name),
                "command `{name}` is not registered in generate_handler"
            );
        }
    }
}
