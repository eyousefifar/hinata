# Hinata — TODO

> Ordered ladder. Each task has acceptance criteria (AC) and doc refs.
> Mark done items with `[x]` and move status into STATE.md. Do not skip stages.

## Stages

- [x] **Stage 1 — design + lean repo** (done 2026-12-13)
- [ ] **Stage 2 — TTS: Kokoro English + Cilla Lite Persian** (current)
- [ ] **Stage 3 — ASR: tinyasr, remove Parakeet** (current)
- [ ] Stage 4 — optimize + clean the voice path
- [ ] Stage 5 — focus store + day tools
- [ ] Stage 6 — agent context, toolsets, confirmation
- [ ] Stage 7 — global hotkey + day/focus UI
- [ ] Stage 8 — EN/FA e2e + packaging

---

## Stage 1 — design + lean repo

- [x] Pivot to a private, active day/focus assistant (ADR-013/016).
- [x] Choose tinyasr `en-fa` for ASR; remove Parakeet (ADR-014).
- [x] Choose Kokoro English + Cilla Lite Persian (ADR-015).
- [x] Define focus sessions and the intent/tool surface (ADR-017).
- [x] Delete superseded docs/modules and rewrite the design docs.
- [x] Verify `cargo test`, `bun test`, `bun run build`.

## Stage 2 — TTS: Kokoro English + Cilla Lite Persian

- [x] Generic warm JSON-line sidecar (`SidecarEngine`) with timeout, respawn,
      owner thread.
- [x] `KokoroEngine` (Mac MLX) and `KokoroHttpEngine` (Linux Kokoros
      `koko openai` on `:18093`).
- [x] `CillaEngine` + `app/sidecars/tts-cilla/speak_cilla.py`; setup script for
      the gated model; warm Persian voice.
- [x] `TtsRouter` picks by script; both engines warm at launch.
- [x] Remove old Kokoro-only config; add Cilla/Kokoro env knobs.
- [x] Real smoke tests: Cilla produced a 3.8 s Persian WAV; Kokoros served an
      English WAV over HTTP; Cilla sidecar JSON round-trip works.
- [x] Live app selftest: TTS seed → tinyasr → chat → TTS, TOTAL 2474 ms;
      UI renders with `WEBKIT_DISABLE_DMABUF_RENDERER=1`.
- [x] WebKitGTK mic permission: Tauri `on_permission_request` allows
      Microphone; `getUserMedia` recorded 2.3 s. Speak button unblocked.
- [ ] Bundle/launch notes: Cilla `.venv`/`model/` and Kokoros env paths.
      → AC: EN and FA replies are audible; first audio ≤ 900 ms; no orphaned
      sidecars; missing Cilla model gives a clear error.

## Stage 3 — ASR: tinyasr, remove Parakeet

- [x] tinyasr sidecar crate (`app/sidecars/stt-tinyasr`) pinned to upstream
      rev `70ba462`; models `en-fa.tzf.gz` + `silero_vad.onnx.gz`.
- [x] `TinyAsrEngine` replaces `ParakeetEngine`/`ServerStt`; warm JSON-line
      sidecar; partials/final use the same path.
- [x] Config: `HINATA_STT_BIN`, `HINATA_STT_MODEL`, `HINATA_STT_VAD`,
      `HINATA_STT_LANG`, `HINATA_STT_BEAM`.
- [x] Real smoke test: English 50 ms, Persian 42 ms after model load.
- [x] Delete `e2e/stt-bench.mjs`; update `e2e/run.mjs` to the tinyasr sidecar.
- [x] Remove the remaining `parakeet.cpp` references from config/docs/
      `.gitignore`; no dead Parakeet process.
- [ ] Locked language in the UI (`en`/`fa`/`auto`); show detected language.
      → AC: 20/20 English + 20/20 Persian commands transcribe; no dead
      Parakeet process; ASR p50 ≤ 400 ms; partials update once per request.

## Stage 4 — optimize + clean the voice path

- [x] One `warm` contract; shared sidecar engine; one timeout policy.
- [x] Kill hung sidecars on timeout (caller-triggered child kill).
- [ ] Reuse temp WAV paths / avoid disk on partials where possible.
- [x] `playLoop` timeout + `audio.play()` rejection handling (no stuck orb).
- [x] `cargo clippy -D warnings` clean; `cargo build --release` green.
- [ ] Remove remaining stale docs/leftovers; release size check.
      → AC: no warnings; no orphaned children; stuck-audio regression test.

## Stage 5 — focus store + day tools

- [ ] `focus_sessions` table: one active session, task link, minutes,
      distractions, end summary.
- [ ] Day snapshot query; focus tools; missing task/event/alarm CRUD tools.
      → AC: start → distract ×2 → end round-trip; restart keeps state.

## Stage 6 — agent context, toolsets, confirmation

- [ ] Intent router (`DayQuery`, `DayWrite`, `Focus`, `Chat`, `Destructive`).
- [ ] DayQuery pre-fetches snapshot; writes force tools; destructive actions
      use a Rust-owned pending confirmation.
- [ ] Prompt: answer in the user’s language; no web; no invented data.
      → AC: 40 EN + 40 FA eval ≥ 90% correct; no unsafe delete.

## Stage 7 — global hotkey + day/focus UI

- [ ] Tauri global shortcut; in-app PTT fallback; Wayland caveat.
- [ ] HUD, day panel, focus strip, text input.
      → AC: invoke from another app; day panel updates from voice; timer runs.

## Stage 8 — EN/FA e2e + packaging

- [ ] Command matrix: add/list/complete task, remember/recall, alarm, day
      query, focus; English + Persian.
- [ ] First-audio median ≤ 2.5 s; packaged app launches; models download.
      → AC: 20/20 EN + 20/20 FA pass; no orphaned sidecars.
