# Hinata — Current State

> Update this file at the end of every work session. Keep it short and factual.
> Format: status per component, then "known broken", then "next".

Last updated: 2026-12-13 (design pass: active focus assistant, tinyasr EN+FA,
Kokoro-English/Piper-Persian TTS, cross-platform Mac+Linux; ADR-014…017)

## Component status

| Component | Status | Notes |
|---|---|---|
| Planning docs | **design complete** | `GOAL.md`, `STATE.md`, `TODO.md`, `docs/architecture.md`, `docs/agent.md`, `docs/voice.md`, `docs/testing.md`, `docs/architecture/layers.md`, active ADRs |
| Mac app (`app/`) | **voice-first capsule; working** | Tauri 2 + React 19 + MobX 7 + Vite; 320×520 frameless; one text flow; CSS orb; PTT is click-to-toggle; App.tsx invoke-free; bun store tests 12/12 |
| STT (current) | **Parakeet TDT 1.1B q8; English-only** | warm `parakeet-server`; e2e median 1099 ms; 0.6B fallback; partials re-post the growing buffer every 800 ms; NS/AGC off |
| STT (target) | **tinyasr en-fa; not implemented** | 60M int4, ~29 MB, streaming + VAD + EN/FA; GPL-3.0; locked-language default, auto mode optional; benchmark gate in TODO |
| TTS (current) | **Kokoro-82M MLX; working** | `sidecars/tts-mlx/`; warm 287–628 ms/sentence; e2e median 900 ms; `say` fallback; English only |
| TTS (target) | **bake-off: tiny-ava / Cilla / Piper** | Kokoro has **no Persian**; test tiny-ava (bilingual, CC BY 4.0) first, then Cilla (Persian, CC BY-NC); Piper is the permissive fallback; Linux English Kokoros/CUDA |
| Day store | **working, local SQLite** | tasks, events, memories, alarms; 9 rig tools; 20 s alarm scheduler; DB at `~/Library/Application Support/com.hinata.mac/hinata.db` |
| Focus sessions | **not implemented** | Design: one active session, task link, planned minutes, distraction count, end summary |
| Agent (current) | **rig + day tools + current_time** | forced tool choice on routed turns (ADR-011); keyword intent router; `HINATA_AGENT=0` fallback |
| Agent (target) | **intent → prefetch/context/toolset** | day queries pre-fetch a snapshot; writes force a tool; destructive actions use a Rust-owned pending confirmation; see `docs/agent.md` |
| Day view / focus strip | **not built** | Day data is reachable only through voice; no dashboard or timer UI |
| Global hotkey | **not built** | Target: Tauri global shortcut; Wayland caveat; in-app PTT fallback |
| Web search | **removed** | SearXNG / `web_search` / `fetch_page` deleted in the lean pass |
| LLM server (sixpath) | **running** | pinned CUDA llama.cpp, Empero Qwen3.8-9B distil, loopback `:8091`; app uses `:18091`; ADR-006 |
| Tests | **Rust 27 + bun 12 + voice e2e** | `cargo test`; `bun test`; `bun e2e/run.mjs 20 [--kokoro]`; `bun e2e/stt-bench.mjs` (Parakeet) |
| Packaging | **release `.app` builds** | 5.25 MB release binary; dmg step fails under automation |

## Design decisions (2026-12-13)

- **ADR-013** — lean day/data scope; no server/PWA/protocol/coding agent.
- **ADR-014** — ASR: `tinyasr en-fa` primary; Parakeet optional English
  accuracy mode until the benchmark gate; tinyasr is GPL-3.0 and is **not**
  Telegram.
- **ADR-015** — provisional TTS split: Kokoro for English (MLX on Mac,
  Kokoros/Crane CUDA on Linux); Piper `fa_IR` for Persian. tiny-ava/Cilla may
  replace this after ADR-018.
- **ADR-016** — active assistant: global hotkey/PTT, no wake word, no
  proactive speech; user-set alarms/timers only.
- **ADR-017** — focus sessions + intent/tool surface; day queries use a
  pre-fetched snapshot, writes use forced tools, destructive actions confirm.
- **ADR-018** — voice bake-off protocol: same clips/machine for ASR and TTS;
  tiny-ava, Cilla, Chatterbox, Nemotron added as candidates; winners decided
  by measurement, not published numbers.

## Voice bake-off (planned, ADR-018)

No winner yet. Same clips/machine for every candidate; results go in
`e2e/results/voice-bakeoff.md`.

| Track | Candidates | Preliminary read |
|---|---|---|
| ASR | tinyasr en-fa, Parakeet 1.1B, nemotron-asr-streaming-farsi, Whisper large-v3-turbo | tinyasr is the smallest bilingual and has the best published FA numbers; Nemotron is the conversational-Persian challenger |
| TTS | **tiny-ava v2**, Kokoro, Piper fa, cilla-mini, cilla-lite, cilla, chatterbox-farsi, MMS | test tiny-ava first: if it passes, one bilingual ONNX engine replaces the Kokoro+Piper split; otherwise Kokoro EN + best FA (Cilla Lite > Cilla Mini > tiny-ava > Piper) |

License flags: tinyasr **GPL-3.0**; tiny-ava **CC BY 4.0**; Cilla/Chatterbox
**non-commercial**; Nemotron **OpenMDW 1.1**; Kokoro **Apache-2.0**; Piper
MIT + per-voice.

## Measured baselines (do not re-derive)

- **Parakeet 1.1B q8 (current English):** e2e median **1099 ms**, 20/20;
  STT step 327–430 ms; 0.0% WER on `say` clips; 0.6B 7.0%; `--beam-size`
  broken (277% WER). Real-mic WER is still a human check.
- **Kokoro MLX (English):** **287–628 ms/sentence**; e2e median **900 ms**;
  20/20. Kokoro ONNX CPU was 2872 ms — retired/deleted.
- **Kokoro languages:** 9 languages, **no Persian** (VOICES.md). Persian
  needs Piper/other.
- **tinyasr en-fa (README):** 60M int4, 28.7 MiB gzip; Persian WER
  **5.87% FLEURS / 14.29% CV** (beam 4), 7.23 / 15.98 greedy. English WER on
  this model is not published — benchmark before switching.
- **Chat LLM (sixpath):** first token **0.03–0.05 s** warm, **86–90 tok/s**;
  chat + embedding ≈ **5,967 MiB** of 8,192. Model `qwen3.8-9b-distill-q4km`.
- **App release binary:** 5.25 MB.

## Known broken / pending

1. **Persian is not implemented.** Current Parakeet is English-only. Do not
   claim EN+FA until tinyasr (or another Persian engine) is wired and
   measured.
2. **No focus sessions, day view, or global hotkey.** The current UI is the
   voice capsule only.
3. **Real-mic STT quality is a human check** — synthetic clips are not enough.
4. **Barge-in ≤ 200 ms is manual.**
5. **`playLoop` can hang** if `audio.play()` rejects: no timeout, swallowed
   rejection (`app/src/usecases/tts.ts`).
6. **TCC/permission** — dev binary mic attribution; run the bundled app.
7. **sixpath dependency** — chat needs the `:18091` tunnel; day data opens
   without it.

## Next

Run the voice bake-off (TODO Stage 2): build tinyasr's C API, record 20 English
+ 20 Persian mic utterances, and test tinyasr / Parakeet / Nemotron / Whisper
on the same clips. In parallel, test tiny-ava first on the TTS side, then
Kokoro / Piper / Cilla / Chatterbox. Record winners in
`e2e/results/voice-bakeoff.md` and STATE/ADR-014/015. Only then rewrite the
runtime.
