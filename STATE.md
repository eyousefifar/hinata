# Hinata — Current State

> Update this file at the end of every work session. Keep it short and factual.
> Format: status per component, then "known broken", then "next".

Last updated: 2026-12-13 (lean day-assistant pivot — ADR-013; superseded
network/PWA/coding/web-search scope deleted, voice-first loop and local day
store kept)

## Component status

| Component | Status | Notes |
|---|---|---|
| Planning docs | **lean** | `GOAL.md`, `STATE.md`, `TODO.md`, `docs/architecture.md`, `docs/agent.md`, `docs/voice.md`, `docs/testing.md`, `docs/architecture/layers.md`, active ADRs only |
| Mac app (`app/`) | **voice-first capsule; working** | Tauri 2 + React 19 + MobX 7 + Vite; 320×520 frameless translucent capsule; one text flow; CSS orb; PTT is click-to-toggle; App.tsx invoke-free (usecases own IPC); bun store tests 12/12 |
| STT (Mac) | **warm parakeet-server; English-only** | TDT 1.1B q8 default, 0.6B fallback via `HINATA_STT_MODEL`; e2e median 1099 ms; live partials re-post the growing buffer every 800 ms; NS/AGC disabled in capture |
| TTS (Mac) | **Kokoro MLX default; `say` fallback** | `app/sidecars/tts-mlx/`; warm synth 287–628 ms/sentence; e2e median 900 ms end-of-speech → first audio, 20/20 |
| Day store | **working, local SQLite** | `app/src-tauri/src/assistant.rs`: tasks, events, memories, alarms; 9 rig tools; 20 s alarm scheduler speaks proactively; DB at `~/Library/Application Support/com.hinata.mac/hinata.db` |
| Agent | **rig + day tools + current_time** | `agent/`; forced tool choice on day-ish turns (ADR-011); prompt v2; ThinkFilter; duplicate-sentence guard; `HINATA_AGENT=0` falls back to plain chat |
| Web search | **removed (2026-12-13)** | SearXNG dependency and `web_search` / `fetch_page` tools deleted in the lean pass |
| LLM server (sixpath) | **running** | pinned CUDA llama.cpp in Docker, Empero Qwen3.8-9B distil, loopback `:8091`; app uses tunnel `:18091`; ADR-006 |
| UI day view | **not built** | Day data is reachable only through voice/agent tools; no task/event/alarm dashboard yet |
| Text input | **not built** | Voice-first v1; text fallback is a TODO |
| Persian ASR | **not supported** | Parakeet TDT is English-only; candidate engines and WER notes in `docs/voice.md` |
| Tests | **Rust 30+, bun store 12/12, e2e voice** | `cargo test` in `app/src-tauri`; `bun test` in `app`; `bun e2e/run.mjs 20 [--kokoro]`; `bun e2e/stt-bench.mjs` |
| Packaging | **release `.app` builds** | 5.25 MB release binary; dmg step fails under automation, the `.app` is fine |

## Measured baselines (do not re-derive)

- **STT (Mac M4, Metal):** 1.1B q8 default; e2e median **1099 ms**, 20/20;
  STT step 327–430 ms. 0.6B v2 fallback: 900 ms e2e, 7.0% WER.
  1.1B q8 greedy: **0.0% WER** on `say`-synthesized clips; f16 no gain;
  `--beam-size` is broken (277% WER — never use).
- **TTS:** Kokoro-82M MLX bf16 on the M4 GPU, voice `af_heart`,
  **287–628 ms/sentence**; warm e2e **median 900 ms** end-of-speech →
  first audio, 20/20. Kokoro ONNX CPU was 2872 ms — retired and deleted.
- **Chat LLM (sixpath, llama.cpp CUDA):** first token **0.03–0.05 s** warm,
  **86–90 tok/s**; chat + embedding ≈ **5,967 MiB** of 8,192 MiB. Endpoint
  `http://127.0.0.1:8091/v1`, model id `qwen3.8-9b-distill-q4km`.
- **In-app selftest** (`HINATA_SELFTEST=1`): STT 314–528 ms, chat first
  token 58–88 ms, first sentence 336–440 ms, TTS synth 385–564 ms,
  **TOTAL 1141–1430 ms** (budget 2500).
- **App release binary:** 5.25 MB (AC < 15 MB, models excluded).

## Known broken / pending

1. **Real-mic STT quality is a human check** — synthetic `say` clips score
   0.0% WER; the real capture chain still needs a 10-utterance mic pass.
   Diagnostics are in `/tmp/hinata-app.log` and `last-utterance.wav` in the
   app data dir.
2. **Barge-in ≤ 200 ms is manual** — code is done (session-token cancel +
   `chat_cancel`); the stop-feel check is pending.
3. **Persian is not implemented.** Parakeet is English-only. Do not claim
   English + Persian until an engine is measured.
4. **No day dashboard.** Tasks/events/alarms/memories exist in SQLite but are
   only visible through the conversation; the UI has no day view yet.
5. **No text input.** The app is voice-only; text fallback is a TODO.
6. **Playback can hang** if `audio.play()` rejects: `playLoop` has no timeout
   and swallows the rejection (`app/src/usecases/tts.ts`). Fix with the voice
   polish pass.
7. **`printf`/TCC setup** — the dev binary has its mic request attributed to
   the terminal; run the bundled `.app` and grant the mic once.
8. **sixpath dependency** — app needs the `:18091` tunnel to sixpath for
   chat; local day data still opens without it.

## Verified facts (do not re-derive)

- `ssh sixpath@192.168.254.13` works passwordless from the Mac; Docker stack
  auto-starts; model server lifecycle via
  `~/Apps/empero-ai-qwen3.8/scripts/service.sh {up|down|status|health|logs}`.
- sixpath: 16 cores, 31 GB RAM, RTX 3080 Laptop 8 GB; port 8080 is taken by
  `companyos-envoy`, the model server uses 8091.
- parakeet.cpp: Metal flag is `-DPARAKEET_GGML_METAL=ON`; CLI is
  subcommand-based (`transcribe|vad|bench|…`); needs
  `git submodule update --init --recursive`.
- Empero distil: reasoning arrives in `reasoning_content`; the voice path
  needs `chat_template_kwargs {enable_thinking:false}` and capped
  `max_tokens`; `reasoning_budget:0` and `/no_think` do not work.

## Next

The lean pass is done. Next is [TODO.md](TODO.md) Stage 2: a day dashboard
(tasks, events, alarms, memories) over the existing SQLite store, then text
fallback and day-data editing. Persian voice is Stage 5.
