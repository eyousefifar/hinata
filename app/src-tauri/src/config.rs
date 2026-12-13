//! Every environment knob and endpoint default in one place. Before this,
//! ports, model ids and voices were string literals scattered across
//! lib.rs, and two lines defined the default TTS voice differently.

/// Resolve a repo-relative dev path against the src-tauri dir.
pub(crate) fn repo_path(rel: &str) -> String {
    let manifest = env!("CARGO_MANIFEST_DIR");
    format!("{manifest}/../../{rel}")
}

pub(crate) fn env_or_envpath(env_key: &str, repo_rel: &str) -> String {
    std::env::var(env_key).unwrap_or_else(|_| repo_path(repo_rel))
}

fn env_or(env_key: &str, default: &str) -> String {
    std::env::var(env_key).unwrap_or_else(|_| default.into())
}

/// STT: warm tinyasr sidecar (English + Persian).
pub(crate) fn stt_sidecar_path() -> String {
    env_or_envpath(
        "HINATA_STT_BIN",
        "app/sidecars/stt-tinyasr/target/release/tinyasr-sidecar",
    )
}

pub(crate) fn stt_model_path() -> String {
    env_or_envpath("HINATA_STT_MODEL", "models/en-fa.tzf.gz")
}

pub(crate) fn stt_vad_path() -> String {
    env_or_envpath("HINATA_STT_VAD", "models/silero_vad.onnx.gz")
}

/// "auto" -> both languages; "en"/"fa" locks one.
pub(crate) fn stt_langs() -> String {
    match std::env::var("HINATA_STT_LANG").as_deref() {
        Ok("en") => "en".into(),
        Ok("fa") => "fa".into(),
        Ok("auto") | Ok("") | Err(_) => "en,fa".into(),
        Ok(other) => other.into(),
    }
}

pub(crate) fn stt_beam() -> usize {
    std::env::var("HINATA_STT_BEAM")
        .ok()
        .and_then(|b| b.parse().ok())
        .unwrap_or(5)
        .max(1)
}

pub(crate) fn whisper_script_path() -> String {
    env_or_envpath(
        "HINATA_WHISPER_SCRIPT",
        "app/sidecars/stt-whisper/transcribe_whisper.py",
    )
}

pub(crate) fn whisper_model() -> String {
    env_or("HINATA_WHISPER_MODEL", "large-v3-turbo")
}

/// The llama.cpp server on sixpath, through the SSH tunnel.
pub(crate) fn chat_url() -> String {
    env_or("HINATA_CHAT_URL", "http://127.0.0.1:18091/v1")
}

pub(crate) fn chat_model() -> String {
    env_or("HINATA_CHAT_MODEL", "qwen3.8-9b-distill-q4km")
}

pub(crate) fn tts_script_path() -> String {
    env_or_envpath("HINATA_TTS_SCRIPT", "app/sidecars/tts-mlx/speak_mlx.py")
}

pub(crate) fn tts_voice() -> String {
    env_or("HINATA_TTS_VOICE", "af_heart")
}

pub(crate) fn cilla_script_path() -> String {
    env_or_envpath("HINATA_CILLA_SCRIPT", "app/sidecars/tts-cilla/speak_cilla.py")
}

pub(crate) fn cilla_voice() -> String {
    env_or("HINATA_CILLA_VOICE", "prompts/voice1.wav")
}

pub(crate) fn kokoro_http_port() -> u16 {
    std::env::var("HINATA_KOKO_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(18093)
}

/// The backend selftest is opt-in so ordinary launches don't burn the GPU
/// right after warmup.
pub(crate) fn selftest_enabled() -> bool {
    std::env::var("HINATA_SELFTEST").as_deref() == Ok("1")
}
