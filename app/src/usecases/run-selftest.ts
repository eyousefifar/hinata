import { invoke } from "@tauri-apps/api/core";
import { logLine } from "./log-line";

let started = false;

/** Opt-in backend pipeline check (HINATA_SELFTEST=1); the report goes to
 *  the shared log either way. Guarded so React StrictMode cannot run it twice. */
export async function runSelftest(): Promise<void> {
  if (started) return;
  started = true;
  const report = await invoke<string[]>("selftest");
  logLine(`[selftest] ${report.join(" | ")}`);
}
