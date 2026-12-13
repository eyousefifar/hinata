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
| Tests | **Rust 30 + bun 12; live selftest passed** | `cargo test`; `bun test`; app selftest **2474–3171 ms** (TTS seed 594–748 + STT 86–109 + chat 1032–1039 + TTS 584–1449) |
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

- **App launched (Linux/X11):** dev build UI renders; WebKitGTK needs
  `WEBKIT_DISABLE_DMABUF_RENDERER=1` on this NVIDIA/Wayland box. The release
  binary still opens a black window — use the dev build until packaging is
  fixed.
- **Live selftest:** TTS seed 594–748 ms → STT 86–109 ms → chat first sentence
  1032–1039 ms (first token 673–729 ms) → TTS 584–1449 ms;
  **TOTAL 2474–3171 ms** (varies with the first sentence length). STT returned
  `"Hello, this is a Hinata self-test."` on every run.
- **tinyasr sidecar:** loads `en-fa` (langs `en`, `fa`); cold request
  (process + model load + transcribe) **380 ms** English / **374 ms** Persian;
  warm short-clip transcription **50 ms / 42 ms**. Model ~28.7 MiB gzip;
  GPL-3.0. Sidecar now resamples 24 kHz TTS WAVs to 16 kHz.
- **Microphone permission (Linux):** the speak button failed with
  `NotAllowedError`; fixed with Tauri `on_permission_request` allowing
  `PermissionKind::Microphone` (WebKitGTK). A dev probe recorded 2.3 s
  (`rms=0.3568`, peak 1.0); tinyasr returned empty on the silence. The button
  path is now unblocked.
- **TTS router real smoke:** Kokoro English + Cilla Persian both produced
  non-trivial WAVs through the app's `TtsRouter`; Cilla loaded the gated model
  and returned a 3.8 s Persian WAV. Cilla 100M, 24 kHz, CC BY-NC.
- **Kokoros:** `koko openai` served a WAV over HTTP on `:18093`; the response
  needed `response_format: "wav"` (default was MP3) and RIFF size fixing.
- **Kokoro MLX (English, earlier):** 287–628 ms/sentence; e2e median 900 ms.
- **Chat LLM (sixpath):** first token 0.03–0.05 s warm, 86–90 tok/s;
  chat + embedding ≈ 5,967 MiB of 8,192. Model `qwen3.8-9b-distill-q4km`.
- **App release binary:** 5.25 MB.

## Known broken / pending

1. **Cilla is not bundled.** `model/` and `.venv/` are git-ignored; setup uses
   `~/hf_access_token`. A missing model/venv gives a clean error but breaks
   Persian TTS.
2. **Kokoros env is machine-specific.** `HINATA_KOKO_ENV/BIN/CWD` default to
   `~/Apps/hinata-voice/...`; bundle/launch notes are pending.
3. **ASR is batch-per-request**, not native streaming partials: partials
   re-post the growing buffer every 800 ms. Works, but not the final latency
   shape.
4. **No real-mic WER** for English/Persian yet; the live selftest and mic
   probe used TTS audio / silence.
5. **Port 8091 is occupied by an unrelated Ball static server** on this
   machine; llama.cpp was run on **8092** for the live test. The app default
   remains `:18091` for the Mac tunnel.
6. **`playLoop` timeout fixed**, but no regression test for a rejected
   `audio.play()` yet.
7. **No focus sessions, day view, or global hotkey.**

## Next

1. Set the app's chat endpoint for this machine (`HINATA_CHAT_URL=…
   :8092/v1`) or free `:8091`; keep llama.cpp running.
2. Real-mic English and Persian turns; check barge-in.
3. Then focus store/tools and the day/focus UI.
