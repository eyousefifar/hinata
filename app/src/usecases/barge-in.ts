import { invoke } from "@tauri-apps/api/core";
import { sessionStore } from "../stores/session.entity";
import { ttsStore } from "../stores/tts.entity";
import { stopPartials } from "./partials";
import { commitTurn } from "./send-turn";

/** Interrupt her mid-sentence/mid-search: stop audio now, cancel the agent
 *  run, commit whatever was already said, and return to idle. */
export function bargeIn(): void {
  stopPartials();
  if (sessionStore.turnActive) commitTurn(sessionStore.transcript);
  sessionStore.bumpSession();
  ttsStore.stopAll();
  invoke("chat_cancel").catch(() => {});
  sessionStore.setPhase("idle");
}
