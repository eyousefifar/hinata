import { invoke } from "@tauri-apps/api/core";

/** One line into /tmp/hinata-app.log — the shared Rust+JS diagnostic
 *  stream (selftest hooks reproduce app bugs from this file). */
export function logLine(msg: string): void {
  invoke("log_line", { msg }).catch(() => {});
}
