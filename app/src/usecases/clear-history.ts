import { invoke } from "@tauri-apps/api/core";
import { historyStore } from "../stores/history.entity";
import { bargeIn } from "./barge-in";

export function clearHistory(): void {
  bargeIn();
  historyStore.reset();
  invoke("history_save", { history: [] }).catch(() => {});
}
