# Hinata — Current State

> Update this file at the end of every work session. Keep it short and factual.
> Format: status per component, then "known broken", then "next".

Last updated: 2026-12-13 (focus sessions + day snapshot shipped; Whisper
large-v3-turbo ASR default, tinyasr CPU fallback; Kokoro EN + Cilla FA;
**model optimization deferred — app first**)

## Component status

| Component | Status | Notes |
|---|---|---|
| Planning docs | **current** | `GOAL.md`, `STATE.md`, `TODO.md`, `docs/architecture.md`, `docs/agent.md`, `docs/voice.md`, `docs/testing.md`, `docs/architecture/layers.md`, active ADRs |
| Mac app (`app/`) | **voice-first capsule** | Tauri 2 + React 19 + MobX 7 + Vite; 320×520 frameless; one text flow; CSS orb; PTT is click-to-toggle; App.tsx invoke-free; bun store tests 12/12 |
| ASR (current) | **Whisper large-v3-turbo; working** | `app/sidecars/stt-whisper`; faster-whisper CUDA int8_float16, CPU fallback; JSON lines; tinyasr `HINATA_STT=tinyasr` fallback |
| ASR language | **`HINATA_STT_LANG`** | `en`, `fa`, or `auto`; `HINATA_STT_BEAM` default 5 |
| ASR model size | **deferred** | 1618 MB disk / 1042 MiB VRAM; keep turbo (ADR-019). Research + time budget in `docs/research/asr-size-en-fa.md` |
| TTS English | **Kokoro MLX / Kokoros HTTP** | macOS: MLX sidecar; Linux: persistent `koko openai` on `:18093` via `KokoroHttpEngine`; `say` fallback |
| TTS Persian | **Cilla Lite sidecar; working** | `app/sidecars/tts-cilla`; 100M, 24 kHz, voice prompt, CC BY-NC; gated model installed locally; warm JSON-line Python server |
| TTS router | **script-based** | Persian script → Cilla; Latin → Kokoro; both warmed at launch |
| Day store | **working, local SQLite** | tasks, events, memories, alarms; 9 rig tools; 20 s alarm scheduler; DB at `~/Library/Application Support/com.hinata.mac/hinata.db` |
| Focus sessions | **working** | one active session (DB partial unique index), optional task link, planned minutes, distractions, note; `end_focus` can complete the linked task; 4 rig tools |
| Day snapshot | **working (query)** | open/overdue tasks, today's events, next 3 alarms, active focus, 5 recent notes; `day_snapshot` IPC; `render()` for prompt/panel |
| Agent | **rig + day tools + focus tools + current_time** | forced tool choice on routed turns (ADR-011); keyword router picks the day or focus toolset; `HINATA_AGENT=0` fallback |
| Day view / focus strip | **not built** | Data is available through IPC (`day_snapshot`, `focus_*`); UI is Stage 7 |
| Global hotkey | **not built** | Target: Tauri global shortcut; Wayland caveat |
| Web search | **removed** | SearXNG / `web_search` / `fetch_page` deleted |
| LLM server (sixpath) | **running** | pinned CUDA llama.cpp, Empero Qwen3.8-9B distil, loopback `:8091`; app uses `:18091`; ADR-006 |
| Tests | **Rust 39 + bun 12; live Whisper selftest passed** | `cargo test`; `bun test`; app selftest **4359 ms** with Whisper (STT 527 + chat 1378 + TTS 1610 + seed 841) |
| Packaging | **release `.app` builds** | 5.25 MB release binary; Cilla/Kokoros sidecars need bundling notes |

## Accepted stack (2026-12-13)

- **ADR-014** — ASR: **Whisper large-v3-turbo** default; tinyasr CPU
  fallback; no Telegram model exists; Whisper/tinyasr licenses documented.
- **ADR-015** — TTS: **Kokoro English** (MLX Mac / Kokoros Linux) +
  **Cilla Lite Persian** (CC BY-NC, warm Python sidecar). Piper/tiny-ava are
  not the current stack.
- **ADR-016** — active assistant: global hotkey/PTT, no wake word, no
  proactive speech; user-set alarms/timers only.
- **ADR-017** — focus sessions + intent/tool surface; day queries use a
  pre-fetched snapshot, writes use forced tools, destructive actions confirm.
- **ADR-019** — ASR model optimization **deferred**; keep turbo, put the next
  weeks into the app. Revisit only if VRAM blocks normal use or accuracy is
  still the top complaint after the real eval set exists.
- **ADR-018** — bake-off protocol kept for future engine changes (superseded
  for this stack).

## Measured / verified (2026-12-13)

- **App launched (Linux/X11):** dev build UI renders; WebKitGTK needs
  `WEBKIT_DISABLE_DMABUF_RENDERER=1` on this NVIDIA/Wayland box. The release
  binary still opens a black window — use the dev build until packaging is
  fixed.
- **Live selftest (Whisper):** TTS seed 841 ms → STT 527 ms → chat first
  sentence 1378 ms (first token 855 ms) → TTS 1610 ms; **TOTAL 4359 ms**.
  STT returned `"Hello, this is a Hinata self-test."`
- **Whisper large-v3-turbo:** 2.9 s English **614 ms**, 3.8 s Persian
  **283 ms** on the 3080 with llama.cpp resident; app-warm STT 527 ms. It
  correctly heard “Kokoro” (tinyasr heard “Kakoro”). Model load ~3 s; ~1 GB
  VRAM; MIT.
- **tinyasr fallback (`HINATA_STT=tinyasr`):** 60M, 29 MiB; warm 50/42 ms;
  GPL-3.0. Kept only for CPU / CUDA-OOM cases.
- **ASR size study:** checkpoint 1618 MB on disk, 1042 MiB VRAM, encoder is
  ~78 % of the 809 M params. `whisper-small`/`medium` break Persian on our
  own clips; published FA WER is 6.9 % for a Persian turbo fine-tune vs
  18.7 % vanilla turbo vs 25.8 % for `whisper-small-persian`. Q4_K_M GGUF is
  536 MB at ~0.1 WER cost. Theta cannot reduce parameter count. Details:
  `docs/research/asr-size-en-fa.md`.
- **Microphone permission (Linux):** the speak button failed with
  `NotAllowedError`; fixed with Tauri `on_permission_request` allowing
  `PermissionKind::Microphone` (WebKitGTK). A dev probe recorded 2.3 s
  (`rms=0.3568`, peak 1.0); ASR returned empty on the silence. The button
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
4. **No real-mic WER** yet. One 17 s casual Persian clip was transcribed by
   all three Whisper sizes: turbo is coherent but imperfect, medium/small are
   noise. The 200-utterance eval set is Stage 8 work.
5. **Port 8091 is occupied by an unrelated Ball static server** on this
   machine; llama.cpp was run on **8092** for the live test. The app default
   remains `:18091` for the Mac tunnel.
6. **`playLoop` timeout fixed**, but no regression test for a rejected
   `audio.play()` yet.
7. **No day view or global hotkey.** Focus sessions and the day snapshot now
   exist in the store and over IPC; the UI and hotkey are Stage 7.
8. **Release build opens a black window** on this NVIDIA/Wayland box; the dev
   build needs `WEBKIT_DISABLE_DMABUF_RENDERER=1`. Must be fixed before the
   app is usable daily (Stage 8).

## Next

App-first, per ADR-019:

1. **Stage 6** — intent router (`DayQuery`/`DayWrite`/`Focus`/`Chat`/
   `Destructive`), pre-fetched day snapshot in the prompt, Rust-owned
   confirmation, and the missing CRUD tools (update/delete/forget/cancel).
2. **Stage 7** — global hotkey, day panel, focus strip, text input, ASR
   language control + `hotwords`/greedy ride-alongs.
3. **Stage 8** — 200-utterance EN/FA eval set, command matrix, release black
   window, bundling, first-audio ≤ 900 ms.
