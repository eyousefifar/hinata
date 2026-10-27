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

/// STT: warm `parakeet-server` on this loopback port (model resident, HTTP
/// round trip per turn, live partials possible).
pub(crate) fn stt_port() -> u16 {
    std::env::var("HINATA_STT_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(18092)
}

pub(crate) fn stt_cli_path() -> String {
    env_or_envpath("HINATA_STT_CLI", "parakeet.cpp/build/examples/cli/parakeet-cli")
}

pub(crate) fn stt_server_path() -> String {
    env_or_envpath(
        "HINATA_STT_SERVER",
        "parakeet.cpp/build/examples/server/parakeet-server",
    )
}

pub(crate) fn stt_model_path() -> String {
    env_or_envpath("HINATA_STT_MODEL", "models/tdt-1.1b-q8_0.gguf")
}

/// The llama.cpp server on sixpath, through the SSH tunnel.
pub(crate) fn chat_url() -> String {
    env_or("HINATA_CHAT_URL", "http://127.0.0.1:18091/v1")
}

pub(crate) fn chat_model() -> String {
    env_or("HINATA_CHAT_MODEL", "qwen3.8-9b-distill-q4km")
}

/// SearXNG on sixpath, through the SSH tunnel.
pub(crate) fn search_url() -> String {
    env_or("HINATA_SEARCH_URL", "http://127.0.0.1:18088")
}

pub(crate) fn tts_script_path() -> String {
    env_or_envpath("HINATA_TTS_SCRIPT", "app/sidecars/tts-mlx/speak_mlx.py")
}

pub(crate) fn tts_voice() -> String {
    env_or("HINATA_TTS_VOICE", "af_heart")
}

/// The backend selftest is opt-in so ordinary launches don't burn the GPU
/// right after warmup.
pub(crate) fn selftest_enabled() -> bool {
    std::env::var("HINATA_SELFTEST").as_deref() == Ok("1")
}
