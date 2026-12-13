# Hinata — TODO

> Ordered ladder. Each task has acceptance criteria (AC) and doc refs.
> Mark done items with `[x]` and move status into STATE.md. Do not skip stages.

## Stages

> **Re-plan 2026-12-13.** Model optimization is deferred — see
> `docs/decisions/ADR-019-defer-asr-optimization.md`. Stages 2–4 are
> functionally complete; their remaining acceptance criteria moved to Stage 7
> (ASR language UI) and Stage 8 (eval set, packaging). The active ladder is
> **5 → 8**, in that order.

- [x] **Stage 1 — design + lean repo** (done 2026-12-13)
- [x] **Stage 2 — TTS: Kokoro English + Cilla Lite Persian** (core done)
- [x] **Stage 3 — ASR: Whisper default, tinyasr fallback** (core done)
- [x] **Stage 4 — optimize + clean the voice path** (cleanup done)
- [x] **Stage 5 — focus store + day tools** (done 2026-12-13)
- [ ] **Stage 6 — agent context, toolsets, confirmation** (current)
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
- Bundling and the ≤900 ms first-audio check moved to Stage 8.

## Stage 3 — ASR: Whisper default, tinyasr fallback

- [x] Whisper sidecar (`app/sidecars/stt-whisper`, faster-whisper,
      large-v3-turbo, CUDA int8_float16, CPU fallback).
- [x] `WhisperEngine` is the default; `HINATA_STT=tinyasr` keeps the 60M CPU
      fallback. Shared `SidecarStt` protocol.
- [x] Config: `HINATA_WHISPER_SCRIPT/MODEL`, `HINATA_WHISPER_DEVICE/COMPUTE`,
      `HINATA_STT_LANG`, `HINATA_STT_BEAM` (default 5).
- [x] Real smoke: English **614 ms**, Persian **283 ms**; app-warm **527 ms**;
      “Kokoro” correct (tinyasr heard “Kakoro”).
- [x] Delete `e2e/stt-bench.mjs`; `e2e/run.mjs` uses the Whisper sidecar.
- [x] Size/specialization decided: **deferred** — ADR-019. Keep turbo; the
      20/20 transcription AC moves to Stage 8; language UI moves to Stage 7.
- [x] Research recorded: `docs/research/asr-size-en-fa.md` (parameter
      breakdown, smaller-model evidence, Theta, time budget).

## Stage 4 — optimize + clean the voice path

- [x] One `warm` contract; shared sidecar engine; one timeout policy.
- [x] Kill hung sidecars on timeout (caller-triggered child kill).
- [x] `playLoop` timeout + `audio.play()` rejection handling (no stuck orb).
- [x] `cargo clippy -D warnings` clean; `cargo build --release` green.
- Temp-WAV reuse and stale-doc cleanup moved to Stage 8 (not worth a pass
  before the UI work).

## Stage 5 — focus store + day tools

- [x] `focus_sessions` table: one active session, task link, minutes,
      distractions, end summary. One-active is enforced by a partial unique
      index, so a restart or double-tap cannot create two.
- [x] Store: `start_focus` / `active_focus` / `log_distraction` / `end_focus`
      (optional linked-task completion); rejects a second session or an
      unknown task id with a readable message.
- [x] `DaySnapshot` query: open/overdue tasks, today's events, next 3 alarms,
      active focus, 5 recent notes; `render()` for prompt and panel.
- [x] Focus tools (`start_focus`, `focus_status`, `log_distraction`,
      `end_focus`) attached as their own toolset; day tools stay separate.
- [x] IPC: `day_snapshot`, `focus_start`, `focus_status`, `focus_distraction`,
      `focus_end`.
- [x] Tests: start → distract ×2 → end; one-active; reopen keeps state;
      unknown task; linked-task completion; snapshot overdue/render.
      → AC met: round-trip + restart persistence (39 Rust tests green).

## Stage 6 — agent context, toolsets, confirmation

- [ ] Intent router (`DayQuery`, `DayWrite`, `Focus`, `Chat`, `Destructive`).
- [ ] DayQuery pre-fetches snapshot; writes force tools; destructive actions
      use a Rust-owned pending confirmation.
- [ ] Prompt: answer in the user’s language; no web; no invented data.
      → AC: 40 EN + 40 FA eval ≥ 90% correct; no unsafe delete.

## Stage 7 — global hotkey + day/focus UI

- [ ] Tauri global shortcut; in-app PTT fallback; Wayland caveat.
- [ ] HUD, day panel, focus strip, text input.
- [ ] ASR language control in the UI (`en`/`fa`/`auto`); show detected
      language. Ride-along: `beam_size=1`, `hotwords` for Kokoro/Cilla/Hinata
      and day/focus words.
      → AC: invoke from another app; day panel updates from voice; timer runs;
      a wrong-language turn is fixable from the UI.

## Stage 8 — EN/FA e2e + packaging

- [ ] Real eval set: 200 self-recorded EN+FA utterances with references
      (casual speech included). Baseline turbo before any change.
      → AC: 20/20 EN + 20/20 FA commands transcribe; ASR p50 recorded.
- [ ] Command matrix: add/list/complete task, remember/recall, alarm, day
      query, focus; English + Persian.
- [ ] First-audio median ≤ 2.5 s; packaged app launches; models download.
- [ ] Fix the release-mode black window (dev build needs WebKit flags on this
      NVIDIA/Wayland box) — a packaged build must render.
- [ ] Bundling: Cilla `.venv`/`model/` and Kokoros env paths.
      → AC: EN and FA replies are audible; first audio ≤ 900 ms; no orphaned
      sidecars; missing Cilla model gives a clear error.
- [ ] Cleanup: reuse temp WAV paths, remove stale docs, release size check.
      → AC: no warnings; no orphaned children; stuck-audio regression test.
