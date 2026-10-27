import { listen } from "@tauri-apps/api/event";

/** The alarm scheduler (ADR-009) emits `assistant_due` when a proactive
 *  message should be spoken. Returns the unsubscribe function. */
export function subscribeDueAlarms(
  onDue: (message: string) => void,
): () => void {
  const un = listen<string>("assistant_due", (e) => onDue(e.payload ?? ""));
  return () => {
    un.then((f) => f()).catch(() => {});
  };
}
