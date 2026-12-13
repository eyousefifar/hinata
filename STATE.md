# Hinata — Current State

> Update this file at the end of every work session. Keep it short and factual.
> Format: status per component, then "known broken", then "next".

Last updated: 2026-12-13 (implementation pass: tinyasr ASR, Kokoro EN +
Cilla Lite FA, Parakeet removed; ADR-014/015 accepted)

## Component status

| Component | Status | Notes |
|---|---|---|
| Planning docs | **current** | `GOAL.md`, `STATE.md`, `TODO.md`, `docs/architecture.md`, `docs/agent.md`, `docs/voice.md`, `docs/testing.md`, `docs/architecture/layers.md`, active ADRs |
| Mac app (`app/`) | **voice-first capsule** | Tauri 2 + React 19 + MobX 7 + Vite; 320×520 frameless; one text flow; CSS orb; PTT is click-to-toggle; App.tsx invoke-free; bun store tests 12/12 |
| ASR (current) | **tinyasr `en-fa` sidecar; working** | `app/sidecars/stt-tinyasr`; warm Rust binary, model+VAD loaded once, JSON lines; partials/final use it; Parakeet code/config removed |
| ASR language | **`HINATA_STT_LANG`** | `en`, `fa`, or `auto` (default `en,fa`); `HINATA_STT_BEAM` default 4 |
| TTS English | **Kokoro MLX / Kokoros HTTP** | macOS: MLX sidecar; Linux: persistent `koko openai` on `:18093` via `KokoroHttpEngine`; `say` fallback |
| TTS Persian | **Cilla Lite sidecar; working** | `app/sidecars/tts-cilla`; 100M, 24 kHz, voice prompt, CC BY-NC; gated model installed locally; warm JSON-line Python server |
| TTS router | **script-based** | Persian script → Cilla; Latin → Kokoro; both warmed at launch |
| Day store | **working, local SQLite** | tasks, events, memories, alarms; 9 rig tools; 20 s alarm scheduler; DB at `~/Library/Application Support/com.hinata.mac/hinata.db` |
| Focus sessions | **not implemented** | Design: one active session, task link, planned minutes, distraction count, end summary |
| Agent | **rig + day tools + current_time** | forced tool choice on routed turns (ADR-011); keyword intent router; `HINATA_AGENT=0` fallback; focus/tool target in ADR-017 |
| Day view / focus strip | **not built** | Day data is reachable only through voice |
| Global hotkey | **not built** | Target: Tauri global shortcut; Wayland caveat |
| Web search | **removed** | SearXNG / `web_search` / `fetch_page` deleted |
| LLM server (sixpath) | **running** | pinned CUDA llama.cpp, Empero Qwen3.8-9B distil, loopback `:8091`; app uses `:18091`; ADR-006 |
| Tests | **Rust 29 + bun 12; real smoke passed** | `cargo test`; `bun test`; real `TtsRouter` (Kokoro English + Cilla Persian) passed; real tinyasr English/Persian passed |
| Packaging | **release `.app` builds** | 5.25 MB release binary; Cilla/Kokoros sidecars need bundling notes |

## Accepted stack (2026-12-13)

- **ADR-014** — ASR: **tinyasr `en-fa`**; **Parakeet removed**; GPL-3.0;
  not Telegram.
- **ADR-015** — TTS: **Kokoro English** (MLX Mac / Kokoros Linux) +
  **Cilla Lite Persian** (CC BY-NC, warm Python sidecar). Piper/tiny-ava are
  not the current stack.
- **ADR-016** — active assistant: global hotkey/PTT, no wake word, no
  proactive speech; user-set alarms/timers only.
- **ADR-017** — focus sessions + intent/tool surface; day queries use a
  pre-fetched snapshot, writes use forced tools, destructive actions confirm.
- **ADR-018** — bake-off protocol kept for future engine changes (superseded
  for this stack).

## Measured / verified (2026-12-13)

- **tinyasr sidecar:** loads `en-fa` (langs `en`, `fa`); cold request
  (process + model load + transcribe) **380 ms** English / **374 ms** Persian;
  warm short-clip transcription **50 ms / 42 ms**. Model ~28.7 MiB gzip;
  GPL-3.0.
- **TTS router real smoke:** Kokoro English + Cilla Persian both produced
  non-trivial WAVs through the app's `TtsRouter`; Cilla loaded the gated model
  and returned a 3.8 s Persian WAV. Cilla 100M, 24 kHz, CC BY-NC.
- **Kokoros:** `koko openai` served a short English WAV over HTTP on `:18093`.
- **Kokoro MLX (English, earlier):** 287–628 ms/sentence; e2e median 900 ms.
- **Chat LLM (sixpath):** first token 0.03–0.05 s warm, 86–90 tok/s;
  chat + embedding ≈ 5,967 MiB of 8,192. Model `qwen3.8-9b-distill-q4km`.
- **App release binary:** 5.25 MB.

## Known broken / pending

1. **App end-to-end not rerun after the stack swap.** `cargo test` is green
   (29 pass), but the real app has not yet warmed Kokoro + Cilla + tinyasr and
   spoken a turn.
2. **Cilla is not bundled.** `model/` and `.venv/` are git-ignored; setup uses
   `~/hf_access_token`. A missing model/venv gives a clean error but breaks
   Persian TTS.
3. **Kokoros env is machine-specific.** `HINATA_KOKO_ENV/BIN/CWD` default to
   `~/Apps/hinata-voice/...`; bundle/launch notes are pending.
4. **ASR is batch-per-request**, not native streaming partials: partials
   re-post the growing buffer every 800 ms. Works, but not the final latency
   shape.
5. **No real-mic WER** for English/Persian yet; the smoke clips are TTS-made.
6. **Parakeet is gone**, but historical mentions remain in ADR-013/014 and
   the bake-off template. Active config/code/e2e no longer use it.
7. **`playLoop` can hang** if `audio.play()` rejects; no timeout.
8. **No focus sessions, day view, or global hotkey.**

## Next

1. Run the real app: warm both TTS engines + tinyasr, speak one English and
   one Persian turn, check barge-in and logs.
2. Then optimize: one warm contract, timeout kills, `playLoop` timeout.
3. Then focus store/tools and the day/focus UI.
