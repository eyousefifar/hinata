//! App wiring: read config, pick engines, warm them serialized, hand the
//! command layer to Tauri. Every command body lives in commands.rs; the
//! turn skeleton in pipeline.rs; model-facing words in prompt.rs.

mod agent;
mod assistant;
mod chat;
mod commands;
mod config;
mod error;
#[cfg(test)]
mod fakes;
mod http;
mod logging;
mod pipeline;
mod prompt;
mod stt;
mod tts;
mod wav;

pub(crate) use logging::app_log;

use tauri::webview::{PermissionKind, PermissionResponse};
use agent::RigAgentEngine;
use chat::{ChatEngine, LlamaChatEngine};
use commands::AppState;
use stt::{SttEngine, TinyAsrEngine, WhisperEngine};
use tts::{CillaEngine, KokoroEngine, KokoroHttpEngine, SayEngine, TtsEngine, TtsRouter};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Set once the serialized startup warm chain finishes; the selftest waits
/// on it because a diagnostic under GPU contention measures the wrong
/// thing (and occasionally fails spuriously).
static WARMED: AtomicBool = AtomicBool::new(false);

/// Mac-local assistant database. Device-local by design; no sync.
fn assistant_db_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = format!("{home}/Library/Application Support/com.hinata.mac");
    let _ = std::fs::create_dir_all(&dir);
    format!("{dir}/hinata.db")
}

fn plain_chat_engine(base_url: String, cancel: Arc<AtomicBool>) -> LlamaChatEngine {
    LlamaChatEngine {
        base_url,
        model: config::chat_model(),
        cancel,
    }
}

/// Whisper is the default (GPU, quality); tinyasr is the CPU fallback.
fn select_stt() -> (Arc<dyn SttEngine>, Option<Arc<dyn SttEngine>>) {
    let langs = config::stt_langs();
    let beam = config::stt_beam();
    let mode = std::env::var("HINATA_STT").unwrap_or_else(|_| "whisper".into());
    let engine: Arc<dyn SttEngine> = match mode.as_str() {
        "tinyasr" => Arc::new(TinyAsrEngine::new(
            config::stt_sidecar_path(),
            config::stt_model_path(),
            config::stt_vad_path(),
            langs,
            beam,
        )),
        _ => {
            app_log(&format!(
                "[stt] whisper model={} script={}",
                config::whisper_model(),
                config::whisper_script_path()
            ));
            Arc::new(WhisperEngine::new(
                config::whisper_script_path(),
                config::whisper_model(),
                langs,
                beam,
            ))
        }
    };
    (engine.clone(), Some(engine))
}

/// English TTS: Kokoro MLX on macOS, Kokoros HTTP on Linux; `say` fallback.
fn select_en_tts() -> Arc<dyn TtsEngine> {
    let mode = std::env::var("HINATA_TTS_EN").unwrap_or_default();
    match mode.as_str() {
        "say" => {
            let voice = std::env::var("HINATA_TTS_VOICE")
                .ok()
                .or_else(SayEngine::detect_best_voice);
            app_log(&format!("[tts] en=say voice={voice:?}"));
            Arc::new(SayEngine { voice })
        }
        "kokoro-http" => {
            app_log("[tts] en=kokoro-http");
            Arc::new(KokoroHttpEngine::new(config::kokoro_http_port()))
        }
        "kokoro-mlx" => {
            let script = config::tts_script_path();
            app_log(&format!("[tts] en=kokoro-mlx script={script}"));
            Arc::new(KokoroEngine::new(script, &config::tts_voice()))
        }
        _ if cfg!(target_os = "macos") => {
            let script = config::tts_script_path();
            app_log(&format!("[tts] en=kokoro-mlx script={script}"));
            Arc::new(KokoroEngine::new(script, &config::tts_voice()))
        }
        _ => {
            app_log("[tts] en=kokoro-http");
            Arc::new(KokoroHttpEngine::new(config::kokoro_http_port()))
        }
    }
}

/// Persian TTS: Cilla Lite (warm Python sidecar).
fn select_fa_tts() -> Arc<dyn TtsEngine> {
    let script = config::cilla_script_path();
    app_log(&format!("[tts] fa=cilla script={script}"));
    Arc::new(CillaEngine::new(script, &config::cilla_voice()))
}

/// Kokoro English + Cilla Persian behind one script router.
fn select_tts() -> Arc<dyn TtsEngine> {
    if std::env::var("HINATA_TTS").as_deref() == Ok("say") {
        let voice = std::env::var("HINATA_TTS_VOICE")
            .ok()
            .or_else(SayEngine::detect_best_voice);
        app_log(&format!("[tts] global=say voice={voice:?}"));
        return Arc::new(SayEngine { voice });
    }
    Arc::new(TtsRouter::new(select_en_tts(), select_fa_tts()))
}

/// The rig agent unless `HINATA_AGENT=0` or rig init fails; the plain
/// streaming client is the fallback either way (one engine contract, two
/// frontends of the same pipeline).
fn select_chat(
    assistant_store: &Option<Arc<assistant::AssistantStore>>,
    cancel: Arc<AtomicBool>,
) -> Arc<dyn ChatEngine> {
    let chat_url = config::chat_url();
    if std::env::var("HINATA_AGENT").as_deref() == Ok("0") {
        app_log("[agent] off (HINATA_AGENT=0) — plain chat engine");
        return Arc::new(plain_chat_engine(chat_url, cancel));
    }
    // SAFETY: runs once in `run()` before any thread spawns, so no
    // concurrent reader of the environment exists.
    unsafe {
        std::env::set_var("LLAMACPP_API_BASE_URL", &chat_url);
        std::env::set_var("LLAMACPP_API_KEY", "optional-local");
    }
    match agent::build_model() {
        Ok(model) => {
            app_log(&format!(
                "[agent] rig + day tools ({})",
                assistant_store.is_some()
            ));
            Arc::new(RigAgentEngine {
                model,
                assistant: assistant_store.clone(),
                cancel,
            })
        }
        Err(e) => {
            app_log(&format!("[agent] rig init failed ({e}) — plain chat engine"));
            Arc::new(plain_chat_engine(chat_url, cancel))
        }
    }
}

/// Restart hygiene: SIGTERM-killed previous instances orphan their GPU
/// sidecars, and two Kokoro processes contending for Metal at launch can
/// wedge the warm chain. Kill strays; our own are spawned after this.
fn kill_stale_sidecars() {
    for stray in ["speak_mlx.py", "speak_cilla.py", "tinyasr-sidecar", "transcribe_whisper.py"] {
        let _ = std::process::Command::new("pkill").args(["-f", stray]).output();
    }
    std::thread::sleep(std::time::Duration::from_millis(300));
}

/// Startup warm, strictly serialized: TTS first (MLX graph compile is
/// fragile under GPU contention), then the ASR model load.
fn spawn_warm_chain(tts: Arc<dyn TtsEngine>, warm_stt: Option<Arc<dyn SttEngine>>) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(500));
        {
            let t0 = std::time::Instant::now();
            match tts.warm() {
                Ok(_) => app_log(&format!("[tts] warm ok in {}ms", t0.elapsed().as_millis())),
                Err(e) => app_log(&format!("[tts] warm failed: {e}")),
            }
        }
        if let Some(stt_server) = warm_stt {
            match stt_server.warm() {
                Ok(_) => app_log("[stt] server warm ok"),
                Err(e) => app_log(&format!("[stt] server warm failed: {e}")),
            }
        }
        WARMED.store(true, Ordering::Relaxed);
    });
}

/// Proactive alarms — tick every 20 s, speak due messages (ADR-009).
fn spawn_alarm_scheduler(store: Arc<assistant::AssistantStore>, handle: tauri::AppHandle) {
    use tauri::Emitter as _;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        match store.fire_due_alarms() {
            Ok(fired) => {
                for a in fired {
                    let _ = handle.emit("assistant_due", a.message.clone());
                    app_log(&format!("[alarm] fired: {}", a.message));
                }
            }
            Err(e) => app_log(&format!("[alarm] tick failed: {e}")),
        }
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let (stt, warm_stt) = select_stt();
    let tts = select_tts();
    let cancel = Arc::new(AtomicBool::new(false));
    let assistant_store = match assistant::AssistantStore::open(&assistant_db_path()) {
        Ok(st) => Some(Arc::new(st)),
        Err(e) => {
            app_log(&format!("[assistant] db open failed: {e}"));
            None
        }
    };
    let chat_engine = select_chat(&assistant_store, cancel.clone());

    kill_stale_sidecars();
    spawn_warm_chain(tts.clone(), warm_stt);

    let builder = tauri::Builder::default()
        .on_permission_request(|_webview, kind| match kind {
            // WebKitGTK asks before getUserMedia; allow the mic for this
            // local, single-window app. Camera/other prompts stay default.
            PermissionKind::Microphone => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        .manage(AppState {
            stt,
            tts,
            chat: chat_engine,
            cancel,
            assistant: assistant_store.clone(),
        })
        .invoke_handler(tauri::generate_handler![
            commands::stt_partial,
            commands::stt_final,
            commands::chat,
            commands::chat_cancel,
            commands::tts_speak,
            commands::history_load,
            commands::history_save,
            commands::log_line,
            commands::selftest,
            commands::day_snapshot,
            commands::focus_start,
            commands::focus_status,
            commands::focus_distraction,
            commands::focus_end
        ]);
    let builder = if let Some(store) = assistant_store {
        builder.setup(move |app| {
            spawn_alarm_scheduler(store, app.handle().clone());
            Ok(())
        })
    } else {
        builder
    };
    builder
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
                    // commands may be sync or async, bare or `pub(crate)`
                    let line = line
                        .strip_prefix("pub(crate) ")
                        .or_else(|| line.strip_prefix("pub "))
                        .unwrap_or(line);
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
