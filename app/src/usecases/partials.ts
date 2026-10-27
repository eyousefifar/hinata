import { invoke } from "@tauri-apps/api/core";
import { capture } from "../core/capture";
import { sessionStore } from "../stores/session.entity";

// Resource timers live here (module scope), not in the stores — they are
// cancelled on stop/barge-in. Errors are swallowed: partials are best-effort.
let timer: number | null = null;
let inFlight = false;

export function startPartials(): void {
  timer = window.setInterval(() => {
    if (sessionStore.phase !== "recording" || inFlight) return;
    const pcm = capture.pcm();
    if (pcm.length < 16000 * 0.6) return; // need ≥0.6 s of audio
    inFlight = true;
    // Raw PCM over the binary IPC — no WAV encode, no JSON number array.
    invoke("stt_partial", new Uint8Array(pcm.buffer))
      .then((text: unknown) => {
        if (sessionStore.phase === "recording" && typeof text === "string" && text.trim()) {
          sessionStore.setTranscript(text.trim());
        }
      })
      .catch(() => {})
      .finally(() => {
        inFlight = false;
      });
  }, 800);
}

export function stopPartials(): void {
  if (timer !== null) {
    clearInterval(timer);
    timer = null;
  }
  inFlight = false;
}
