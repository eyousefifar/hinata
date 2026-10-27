import { runInAction } from "mobx";
import { invoke } from "@tauri-apps/api/core";
import { sessionStore } from "../stores/session.entity";
import { ttsStore } from "../stores/tts.entity";

/** Raw WAV bytes → playable element. A Blob URL skips the base64 + data-URL
 *  string copies; the entity revokes it when playback ends. */
function wavAudio(bytes: ArrayBuffer): HTMLAudioElement {
  return new Audio(URL.createObjectURL(new Blob([bytes], { type: "audio/wav" })));
}

/** Synthesizes ahead: sentence N+1 renders while N plays, so speech is
 *  continuous. Exits when the session generation moves (barge-in). */
export function pumpSynthesis(sessionId: number): void {
  if (ttsStore.synthBusy) return;
  ttsStore.setSynthBusy(true);
  void (async () => {
    while (sessionStore.sessionId === sessionId) {
      const text = ttsStore.takePending();
      if (text === undefined) break;
      try {
        const bytes = await invoke<ArrayBuffer>("tts_speak", { text });
        if (sessionStore.sessionId !== sessionId) break;
        ttsStore.pushReady(wavAudio(bytes));
      } catch (e) {
        runInAction(() => sessionStore.setError(String(e)));
        break;
      }
    }
    runInAction(() => ttsStore.setSynthBusy(false));
  })();
}

/** Plays ready audio in order; resolves when the queue drains or barges. */
export async function playLoop(sessionId: number): Promise<void> {
  if (ttsStore.playing) return;
  ttsStore.setPlaying(true);
  runInAction(() => sessionStore.setPhase("speaking"));
  while (sessionStore.sessionId === sessionId) {
    const audio = ttsStore.takeReady();
    if (!audio) {
      if (ttsStore.drained) break;
      await new Promise((r) => setTimeout(r, 25));
      continue;
    }
    ttsStore.beginPlaying(audio);
    sessionStore.setTiming("firstAudioMs", Date.now() - sessionStore.tEndSpeech);
    audio.play().catch(() => {});
    await new Promise<void>((res) => {
      audio.onended = () => res();
      audio.onerror = () => res();
    });
    ttsStore.finishPlaying(audio);
  }
  ttsStore.setPlaying(false);
  if (sessionStore.sessionId === sessionId) sessionStore.setPhase("idle");
}
