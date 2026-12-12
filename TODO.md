# Hinata — TODO

> Ordered ladder. Each task has acceptance criteria (AC) and doc refs.
> Mark done items with `[x]` and move status into STATE.md. Do not skip stages.

## Stages

- [x] **Stage 1 — design + lean repo** (done 2026-12-13)
- [ ] **Stage 2 — voice bake-off (ASR + TTS)** (current)
- [ ] Stage 3 — ASR engine + language routing
- [ ] Stage 4 — TTS adapter/router (winner from bake-off)
- [ ] Stage 5 — focus store + day tools
- [ ] Stage 6 — agent context, toolsets, confirmation
- [ ] Stage 7 — global hotkey + day/focus UI
- [ ] Stage 8 — EN/FA e2e + packaging

---

## Stage 1 — design + lean repo

- [x] Pivot to a private, active day/focus assistant (ADR-013/016).
- [x] Choose tinyasr en-fa as the primary EN+FA ASR candidate (ADR-014).
- [x] Split TTS by language: Kokoro English, Piper Persian (ADR-015).
- [x] Add bake-off candidates: tiny-ava (bilingual ONNX), cilla-mini/lite,
      chatterbox-farsi, nemotron-asr-streaming-farsi; define the measurement
      protocol (ADR-018).
- [x] Define focus sessions and the intent/tool surface (ADR-017).
- [x] Delete superseded docs/modules: server/PWA/protocol/coding, web
      search, Kokoro ONNX, opener plugin, default assets.
- [x] Delete superseded ADRs 002/003/004/005/007/010/012; surviving rules
      live in `docs/architecture.md` and ADR-014/015/017.
- [x] Rewrite GOAL/STATE/TODO/README/AGENTS and the design docs.
- [x] Verify `cargo test`, `bun test`, `bun run build`.

## Stage 2 — voice bake-off (ASR + TTS)

### ASR

- [ ] Build tinyasr's C API on the Mac (Rust/Cargo, no Python).
- [ ] Download `en-fa.tzf.gz` + `silero_vad.onnx.gz`; pin checksums;
      record the GPL-3.0 notice.
- [ ] Record 20 English + 20 Persian mic utterances at 16 kHz; store the
      transcripts and the exact clip set under `e2e/fixtures/voice/`.
- [ ] Add `e2e/asr-bench.mjs`: WER/CER + p50/p95 latency for tinyasr,
      Parakeet, `nemotron-asr-streaming-farsi`, Whisper large-v3-turbo.
- [ ] Compare on the same clips; record model size, memory, streaming, and
      license.
- [ ] Decide: tinyasr-only, or dual-engine (Parakeet/tinyasr English +
      tinyasr/Nemotron Persian). Record in ADR-014/STATE.
      → AC: WER/latency table in `e2e/results/voice-bakeoff.md`; go/no-go
      recorded; no hand-waving.

### TTS

- [ ] Accept access for gated models (`cilla-mini`, `cilla-lite`, `cilla`,
      `chatterbox-farsi`) and record licenses.
- [ ] Add `e2e/tts-bench.mjs`: 20 EN + 20 FA + 10 mixed sentences → WAV →
      strong ASR WER/CER + first-audio/RTF.
- [ ] Test **tiny-ava v2** first (ONNX CPU / WebView); then Kokoro, Piper
      `fa_IR`, cilla-mini, cilla-lite, cilla, chatterbox-farsi, MMS.
- [ ] Blind listening: naturalness, ezafe, names, numbers, code-switching.
- [ ] Decide: tiny-ava single engine, or Kokoro EN + best FA. Record in
      ADR-015/018/STATE.
      → AC: full table + winner/losers in `e2e/results/voice-bakeoff.md`;
      license note for every winner.

## Stage 3 — ASR engine + language routing

- [ ] Replace the batch `SttEngine` with a streaming trait:
      `start(config)`, `push(pcm) -> events`, `finish() -> events`.
- [ ] Implement the bake-off winner behind the trait (tinyasr native C API on
      a worker thread; or Nemotron/Transformers via a sidecar if it wins).
- [ ] Locked language by default (en or fa); `start_lang` set from the UI.
      Auto mode passes `en,fa` and shows the detected language.
- [ ] Keep Parakeet behind a feature/`HINATA_STT=parakeet` only if Stage 2
      says English needs it.
- [ ] Partial transcripts update the HUD; final commits once.
      → AC: 20/20 English and 20/20 Persian commands transcribe; ASR stage
      ≤ 400 ms p50; no duplicate commits; language switch works in auto mode.

## Stage 4 — TTS adapter/router (winner from bake-off)

- [ ] `TtsEngine` gains `language`; add `TtsRouter` only if the winner is
      language-specific. If tiny-ava wins, one adapter, no router.
- [ ] If tiny-ava wins: ONNX Runtime in Rust or the WebView (ORT Web/WASM),
      Persian G2P tiny + English lexicon; 3 voices; no Python/MLX sidecar.
- [ ] Otherwise: English Kokoro MLX (Mac) / Kokoros CUDA (Linux); Persian
      winner (Cilla/Piper); `say`/Piper CPU fallbacks.
- [ ] Per-sentence routing only when there are two engines; sentence N+1
      synthesizes while N plays; warm at launch.
      → AC: EN and FA replies are audible and intelligible; first audio
      ≤ 700 ms p50; no language mix-up in 20 replies; barge-in stops the
      engine(s); no orphaned sidecar.

## Stage 5 — focus store + day tools

- [ ] Add `focus_sessions`: id, task_id?, started_at, ended_at?,
      planned_minutes, status (active|done|cancelled), distractions, note.
- [ ] Store methods: start, status, log_distraction, end, cancel; one active
      session; task link optional; indexes.
- [ ] Day snapshot query: open/overdue tasks, today's events, next alarms,
      active focus, recent memories.
- [ ] Add focus tools: `start_focus`, `focus_status`, `end_focus`,
      `log_distraction`.
- [ ] Add missing day tools: `update_task`, `delete_task`, `update_event`,
      `delete_event`, `cancel_alarm`, `forget`.
      → AC: seed a day, start a 25-minute focus on a task, log two
      distractions, end it; snapshot and summary are correct; restart keeps
      the session/tasks.

## Stage 6 — agent context, toolsets, confirmation

- [ ] Intent router: `DayQuery`, `DayWrite`, `Focus`, `Chat`, `Destructive`;
      table-driven tests; no LLM call for routing.
- [ ] DayQuery pre-fetches the snapshot into the prompt; no tool round for
      “what’s today?”.
- [ ] DayWrite/Focus attach only the relevant 3–6 tools and force
      `tool_choice: Required`.
- [ ] Destructive actions: Rust-owned pending action; the first call returns
      “confirm delete …”, the next user turn “yes” executes; anything else
      cancels.
- [ ] Prompt: reply in the user’s language, one or two spoken sentences, no
      ids, no web, never claim an action without a tool result.
- [ ] Tool-call eval set: 40 EN + 40 FA utterances with expected
      intent/tool/args; log intent, toolset, tool calls, latency.
      → AC: ≥ 90% correct tool/args on the eval; no unsafe delete without
      confirmation; “what’s today?” ≤ 2.0 s warm.

## Stage 7 — global hotkey + day/focus UI

- [ ] Tauri global shortcut (`Cmd+Shift+Space` Mac, `Ctrl+Alt+Space` Linux);
      Wayland portal caveat documented; in-app PTT fallback.
- [ ] HUD: partial transcript, answer, phase; hold-to-talk (or documented
      toggle) with barge-in.
- [ ] Day panel: tasks (open/overdue), events, alarms, memories; complete,
      delete, reschedule.
- [ ] Focus strip: current task, elapsed/remaining, distraction count,
      start/end buttons.
- [ ] Text input fallback alongside the mic.
      → AC: invoke from another app, speak, get an answer without focusing
      Hinata; day panel updates from a voice-added task; focus strip counts
      down; no background mic when idle.

## Stage 8 — EN/FA e2e + packaging

- [ ] Extend `e2e/run.mjs` to a command matrix: add/list/complete task,
      remember/recall, set alarm, day query, start/end focus — English and
      Persian.
- [ ] Assert first-audio median ≤ 2.5 s; fail the run otherwise.
- [ ] Bundled `.app`/Linux package with sidecars; model download/checksum;
      GPL notices for tinyasr; release size check.
- [ ] Real-mic 10-utterance check; barge-in ≤ 200 ms; `playLoop` timeout.
      → AC: 20/20 EN and 20/20 FA runs pass; packaged app launches and
      grants the mic once; no orphaned sidecars.
