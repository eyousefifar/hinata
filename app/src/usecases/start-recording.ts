import { invoke } from "@tauri-apps/api/core";
import { capture } from "../core/capture";
import { sessionStore } from "../stores/session.entity";
import { bargeIn } from "./barge-in";
import { startPartials } from "./partials";

/** Tap speak (or Space): interrupt her if she is talking, open the mic, and
 *  start live partial transcription. */
export async function startRecording(): Promise<void> {
  if (sessionStore.phase === "recording") return; // ignore double-fire
  if (sessionStore.phase === "speaking") bargeIn();
  sessionStore.clearLive();
  try {
    await capture.start();
    sessionStore.turnActive = true;
    sessionStore.setPhase("recording");
    startPartials();
  } catch (e) {
    const err = e as Error;
    sessionStore.setError(`mic ${err.name ?? "Error"}: ${err.message ?? e}`);
    invoke("log_line", { msg: `[mic] ${err.name}: ${err.message}` }).catch(() => {});
    sessionStore.setPhase("idle");
  }
}
