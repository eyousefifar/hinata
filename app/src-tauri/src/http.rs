//! One HTTP client per process (async + blocking), keep-alive with a
//! bounded idle pool: a fresh TCP+TLS per call was the old cost, and a
//! stale pooled socket to a dead tunnel channel failed turns instantly
//! until the 30 s idle drop was added.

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

