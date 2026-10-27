import { invoke } from "@tauri-apps/api/core";
import { capture } from "../core/capture";
import { sessionStore } from "../stores/session.entity";
import { sendTurn } from "./send-turn";
import { stopPartials } from "./partials";

/** Tap stop (or Space again): finalize the utterance and send it. */
export async function stopRecording(): Promise<void> {
  if (sessionStore.phase !== "recording") return;
  stopPartials();
  sessionStore.markEndOfSpeech();
  capture.stop();
  sessionStore.setPhase("thinking");
  try {
    const pcm = capture.pcm();
    const { rms, peak } = capture.levels(pcm);
    invoke("log_line", {
      msg: `[audio] rms=${rms.toFixed(4)} peak=${peak.toFixed(3)} secs=${(pcm.length / 16000).toFixed(1)}`,
    }).catch(() => {});
    // One binary IPC crossing: raw PCM in (the diagnostic last-utterance.wav
    // is saved backend-side), transcript out.
    const res = await invoke<{ text: string; elapsed_ms: number }>(
      "stt_final",
      new Uint8Array(pcm.buffer),
    );
    sessionStore.setTranscript(res.text);
    sessionStore.setTiming("sttMs", res.elapsed_ms);
    if (!res.text) {
      sessionStore.turnActive = false;
      sessionStore.setPhase("idle");
      return;
    }
    sendTurn(res.text);
  } catch (e) {
    sessionStore.setError(String(e));
    sessionStore.setPhase("idle");
  }
}
