import { invoke } from "@tauri-apps/api/core";
import { logLine } from "./log-line";

/** Opt-in backend pipeline check (HINATA_SELFTEST=1); the report goes to
 *  the shared log either way. */
export async function runSelftest(): Promise<void> {
  const report = await invoke<string[]>("selftest");
  logLine(`[selftest] ${report.join(" | ")}`);
}
