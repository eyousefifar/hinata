//! The one command error type (the Rust/IPC boundary). Libraries inside the
//! crate speak `anyhow`; commands map failures through `AppError` exactly
//! once at the boundary: the log gets the full chain with a subsystem kind,
//! the webview gets a clean message. Before this, every call site did its
//! own `map_err(|e| e.to_string())` — and `stt_partial` swallowed
//! everything silently.

use serde::Serialize;

#[derive(Debug, thiserror::Error)]
#[error("{kind}: {message}")]
pub struct AppError {
    kind: &'static str,
    message: String,
}

impl AppError {
    /// Build from any failure. Logs the full `{e:#}` chain once — at the
    /// boundary, never scattered per call site.
    pub fn new(kind: &'static str, err: anyhow::Error) -> Self {
        crate::app_log(&format!("[{kind}] failed: {err:#}"));
        Self {
            kind,
            message: err.to_string(),
        }
    }

    /// Non-anyhow message (IPC shape errors, preformatted diagnostics).
    pub fn msg(kind: &'static str, message: impl Into<String>) -> Self {
        Self {
            kind,
            message: message.into(),
        }
    }
}

/// Closure factory for `.map_err(app_err("stt"))` at command boundaries.
pub(crate) fn app_err(kind: &'static str) -> impl Fn(anyhow::Error) -> AppError {
    move |e| AppError::new(kind, e)
}

impl Serialize for AppError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}
