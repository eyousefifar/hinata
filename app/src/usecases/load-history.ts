import { invoke } from "@tauri-apps/api/core";
import { historyStore, type Msg } from "../stores/history.entity";

/** Restore the persisted conversation (missing file → empty). */
export async function loadHistory(): Promise<void> {
  const turns = await invoke<Msg[]>("history_load");
  if (turns.length) historyStore.setTurns(turns);
}
