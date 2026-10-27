import { Channel, invoke } from "@tauri-apps/api/core";
import { runInAction, when } from "mobx";
import { historyStore } from "../stores/history.entity";
import { sessionStore } from "../stores/session.entity";
import { ttsStore } from "../stores/tts.entity";
import { playLoop, pumpSynthesis } from "./tts";

type ChatEvent =
  | { type: "delta"; text: string }
  | { type: "sentence"; text: string }
  | { type: "tool_started"; name: string }
  | { type: "tool_result"; name: string; summary: string }
  | { type: "error"; message: string }
  | { type: "done"; elapsed_ms: number; first_token_ms: number };

/** Commit the finished exchange into history and clear the live block. */
export function commitTurn(userText: string): void {
  const turn = sessionStore.finalizeTurn();
  historyStore.commit(turn.user ?? userText, turn.assistant);
  // The backend keeps the last 100 turns — don't ship more over the IPC.
  invoke("history_save", { history: historyStore.turns.slice(-100) }).catch(() => {});
}

export function sendTurn(userText: string): void {
  const channel = new Channel<ChatEvent>();
  const sessionId = sessionStore.sessionId;
  channel.onmessage = (ev: ChatEvent) => {
    if (sessionStore.sessionId !== sessionId) return; // barged in
    switch (ev.type) {
      case "delta":
        runInAction(() => {
          sessionStore.appendReply(ev.text);
        });
        break;
      case "sentence":
        runInAction(() => {
          sessionStore.setTiming("firstSentenceMs", Date.now() - sessionStore.tEndSpeech);
          ttsStore.enqueueSentence(ev.text);
        });
        pumpSynthesis(sessionId);
        void playLoop(sessionId);
        break;
      case "tool_started":
        runInAction(() => sessionStore.pushActivity(`searching: ${ev.name}`));
        break;
      case "tool_result":
        runInAction(() =>
          sessionStore.pushActivity(
            ev.summary ? `found: ${ev.summary.slice(0, 46)}…` : `${ev.name} done`,
          ),
        );
        break;
      case "error":
        runInAction(() => sessionStore.setError(ev.message));
        break;
      case "done":
        runInAction(() => sessionStore.setTiming("firstTokenMs", ev.first_token_ms));
        // Once speech drains, the exchange is complete: commit atomically.
        void when(() => ttsStore.drained)
          .then(() => {
            if (sessionStore.sessionId === sessionId) commitTurn(userText);
          })
          .catch(() => {});
        break;
    }
  };
  // A rejection here used to vanish (`void`) — the turn died with no UI
  // error and nothing in the log.
  invoke("chat", { userText, history: historyStore.recent, onEvent: channel }).catch(
    (e) => {
      invoke("log_line", { msg: `[chat] invoke failed: ${e}` }).catch(() => {});
      runInAction(() => sessionStore.setError(String(e)));
      sessionStore.setPhase("idle");
    },
  );
}
