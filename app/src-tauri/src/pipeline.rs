//! The one turn skeleton both chat engines run.
//!
//! Contract (shared by plain chat and the rig agent):
//! - log the turn start,
//! - retry transport blips while nothing has been spoken (backoff
//!   250 ms → 1 s) — a stale tunnel socket must not cost the user their
//!   turn, and a retry can never double-speak,
//! - on final failure emit `ChatEvent::Error` to the UI *and* return
//!   `Err` (the command layer logs and ignores it),
//! - on success emit `Done` exactly once, unless the stream was barged in.

use crate::engines::ChatEvent;

/// One streaming attempt. Returns (first_token_ms, cancelled) — or Err,
/// which is retryable only while nothing has been spoken.
pub(crate) type Attempt<'a> =
    &'a mut dyn FnMut(&mut dyn FnMut(ChatEvent)) -> anyhow::Result<(u64, bool)>;

pub(crate) fn run_turn(
    label: &str,
    t0: std::time::Instant,
    attempt: Attempt<'_>,
    mut on_event: Box<dyn FnMut(ChatEvent) + Send>,
) -> anyhow::Result<()> {
    let spoke = std::sync::atomic::AtomicBool::new(false);
    crate::app_log(&format!("[{label}] turn start"));
    let backoff = [250u64, 1000];
    let mut n = 0;
    let outcome = loop {
        {
            let spoke = &spoke;
            let mut proxy = |ev: ChatEvent| {
                if matches!(ev, ChatEvent::Delta { .. } | ChatEvent::Sentence { .. }) {
                    spoke.store(true, std::sync::atomic::Ordering::Relaxed);
                }
                on_event(ev);
            };
            match attempt(&mut proxy) {
                ok @ Ok(_) => break ok,
                Err(e)
                    if n < backoff.len()
                        && !spoke.load(std::sync::atomic::Ordering::Relaxed) =>
                {
                    let wait = backoff[n];
                    crate::app_log(&format!(
                        "[{label}] transport error before speech — retrying in {wait}ms: {e:#}"
                    ));
                    std::thread::sleep(std::time::Duration::from_millis(wait));
                    n += 1;
                }
                Err(e) => {
                    crate::app_log(&format!("[{label}] turn failed: {e:#}"));
                    on_event(ChatEvent::Error { message: e.to_string() });
                    break Err(e);
                }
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// Collect events from a `Box<dyn FnMut>` sink shared across attempts.
    type EventLog = Arc<Mutex<Vec<ChatEvent>>>;
    fn sink() -> (Box<dyn FnMut(ChatEvent) + Send>, EventLog) {
        let log: Arc<Mutex<Vec<ChatEvent>>> = Arc::new(Mutex::new(Vec::new()));
        let move_log = log.clone();
        let f = Box::new(move |ev: ChatEvent| move_log.lock().unwrap().push(ev));
        (f, log)
    }

    fn delta(text: &str) -> ChatEvent {
        ChatEvent::Delta { text: text.into() }
    }

    #[test]
    fn retries_while_silent_then_emits_done_once() {
        let (on_event, events) = sink();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = attempts.clone();
        let t0 = std::time::Instant::now();
        let mut attempt = move |_sink: &mut dyn FnMut(ChatEvent)| {
            if n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                anyhow::bail!("stale tunnel socket");
            }
            anyhow::Ok((42, false))
        };
        // Shorten the first backoff wait by pretending two attempts already
        // passed? No — the 250 ms wait is part of the contract; keep it.
        run_turn("chat", t0, &mut attempt, on_event).unwrap();
        assert_eq!(attempts.load(std::sync::atomic::Ordering::Relaxed), 2);
        let events = events.lock().unwrap();
        assert_eq!(events.len(), 1, "exactly Done, got {events:?}");
        assert!(matches!(events[0], ChatEvent::Done { first_token_ms: 42, .. }));
    }

    #[test]
    fn never_retries_after_speech_and_reports_error() {
        let (on_event, events) = sink();
        let attempts = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let n = attempts.clone();
        let t0 = std::time::Instant::now();
        let mut attempt = move |sink: &mut dyn FnMut(ChatEvent)| {
            // First attempt speaks, then stalls — the guard must refuse to
            // retry (a retry after speech could double-speak).
            if n.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0 {
                sink(delta("hello"));
            }
            anyhow::bail!("mid-sentence stall");
        };
        let err = run_turn("chat", t0, &mut attempt, on_event).unwrap_err();
        assert!(err.to_string().contains("mid-sentence stall"));
        assert_eq!(attempts.load(std::sync::atomic::Ordering::Relaxed), 1);
        let events = events.lock().unwrap();
        assert!(matches!(&events[0], ChatEvent::Delta { .. }));
        assert!(
            matches!(&events[1], ChatEvent::Error { message } if message.contains("mid-sentence")),
            "got {events:?}"
        );
        assert!(events.iter().all(|e| !matches!(e, ChatEvent::Done { .. })));
    }

    #[test]
    fn barged_in_stream_emits_nothing_after_cancel() {
        let (on_event, events) = sink();
        let t0 = std::time::Instant::now();
        let mut attempt = |_sink: &mut dyn FnMut(ChatEvent)| anyhow::Ok((7, true));
        run_turn("chat", t0, &mut attempt, on_event).unwrap();
        let events = events.lock().unwrap();
        assert!(events.is_empty(), "barge-in must be silent, got {events:?}");
    }
}
