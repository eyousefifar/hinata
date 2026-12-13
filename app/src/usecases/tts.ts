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

/** Plays one audio element, but never hangs the turn: autoplay rejection,
 *  decode failure, or a missing `ended` event all resolve. */
function playToEnd(audio: HTMLAudioElement): Promise<void> {
  return new Promise((resolve) => {
    let done = false;
    let timer: number | undefined;
    const finish = () => {
      if (done) return;
      done = true;
      if (timer !== undefined) clearTimeout(timer);
      resolve();
    };
    const seconds = Number.isFinite(audio.duration) && audio.duration > 0 ? audio.duration : 8;
    timer = setTimeout(finish, Math.min(60_000, seconds * 1000 + 1500));
    audio.onended = finish;
    audio.onerror = finish;
    audio.play().then(() => {}).catch(finish);
  });
}

/** Plays ready audio in order; resolves when the queue drains or barges. */
export async function playLoop(sessionId: number): Promise<void> {
  if (ttsStore.playing) return;
  ttsStore.setPlaying(true);
  runInAction(() => sessionStore.setPhase("speaking"));
  while (sessionStore.sessionId === sessionId) {
    const audio = ttsStore.takeReady();
    if (!audio) {
      if (ttsStore.settled) break;
      await new Promise((r) => setTimeout(r, 25));
      continue;
    }
    ttsStore.beginPlaying(audio);
    sessionStore.setTiming("firstAudioMs", Date.now() - sessionStore.tEndSpeech);
    await playToEnd(audio);
    ttsStore.finishPlaying(audio);
  }
  ttsStore.setPlaying(false);
  if (sessionStore.sessionId === sessionId) sessionStore.setPhase("idle");
}
