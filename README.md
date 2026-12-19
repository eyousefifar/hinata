<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/readme/dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/readme/light.svg">
    <img alt="Hinata — A private, active voice assistant for your day, tasks, and focus." src="docs/assets/readme/dark.svg" width="100%">
  </picture>
</p>

**A private, active voice assistant for your day, your tasks, and your focus.** You invoke it — global hotkey or push-to-talk — it listens, acts, and answers. It knows your tasks, events, alarms, and saved facts, runs focus blocks, and helps you choose what to work on.

It does **not** listen in the background, does **not** use a wake word, and does **not** interrupt with unsolicited suggestions. Local-first: no cloud in the voice or data path.

## What it does

- **Voice in, voice out.** English and Persian. Whisper `large-v3-turbo` via faster-whisper (CUDA; tinyasr CPU fallback), Kokoro for English TTS (MLX on macOS, Kokoros on Linux), and Cilla Lite for Persian TTS.
- **A real day store.** Tasks, events, memories, alarms, and focus sessions in local SQLite. One active focus session at a time, optionally tied to a task; ending focus can complete the task.
- **Intent routing, not a chat toy.** A deterministic router picks the toolset: `DayQuery` uses a pre-fetched day snapshot with zero tool calls; writes use forced tools; destructive actions ask first.
- **Invoked, never ambient.** No background listening, no proactive speech. Alarms and timers fire only because you set them.
- **A local brain.** Any OpenAI-compatible `llama-server` endpoint (default Qwen3.8-9B distil over loopback); set `HINATA_CHAT_URL` and `HINATA_CHAT_MODEL`.

## Status

Active build. The voice stack runs end to end: whisper/tinyasr ASR → intent router → day/focus tools or chat → Kokoro/Cilla TTS, backed by the SQLite day store. Focus sessions and the day snapshot query are shipped.

Remaining: the day panel and focus strip UI, global hotkey wiring, and live end-to-end verification on the desktop. Details and exact state live in [`STATE.md`](STATE.md); work order in [`TODO.md`](TODO.md).

## Stack

- **App:** Tauri 2 (Rust) + React 19 + TypeScript + MobX 7 + Vite.
- **Rust core:** `app/src-tauri` — ASR/TTS/chat engines, rig agent with day + focus tools, SQLite store, intent router.
- **Sidecars:** `app/sidecars/stt-whisper`, `stt-tinyasr`, `tts-mlx` (Kokoro), `tts-cilla` (Persian).
- **Data:** local SQLite — nothing leaves the machine.

## Run

```bash
# one-time speech setup
bash app/sidecars/stt-whisper/setup.sh     # Whisper ASR (downloads model on first run)
bash app/sidecars/stt-tinyasr/setup.sh     # optional CPU fallback
bash app/sidecars/tts-cilla/setup.sh       # Cilla Lite Persian TTS (gated model)

cd app
bun install
bun tauri dev                              # develop
bun tauri build                            # release .app / Linux bundle
```

The app needs an OpenAI-compatible chat endpoint. Default: `http://127.0.0.1:18091/v1` (for example an SSH tunnel to a llama.cpp box on `:8091`). Override with `HINATA_CHAT_URL` and `HINATA_CHAT_MODEL`; the day store opens without a chat endpoint.

Useful switches: `HINATA_STT=whisper|tinyasr`, `HINATA_STT_LANG=en|fa|auto`, `HINATA_AGENT=0` for plain chat without tools, `HINATA_TTS=say` for a simple system voice. On Linux/NVIDIA, WebKitGTK may render a black window; launch with `WEBKIT_DISABLE_DMABUF_RENDERER=1` (and optionally `WEBKIT_DISABLE_COMPOSITING_MODE=1`).

## Read next

1. [`GOAL.md`](GOAL.md) — mission, constraints, success criteria, non-goals
2. [`STATE.md`](STATE.md) — what exists right now
3. [`TODO.md`](TODO.md) — the stage ladder
4. [`docs/architecture.md`](docs/architecture.md) — components and latency budget
5. [`docs/agent.md`](docs/agent.md) — intent routing, tools, focus sessions
6. [`docs/voice.md`](docs/voice.md) — ASR/TTS matrix, English + Persian
7. [`docs/testing.md`](docs/testing.md) — test strategy
8. [`docs/decisions/`](docs/decisions/) — active ADRs (013–019 cover the day-assistant pivot and engine choices)

## License

MIT. See [`LICENSE`](LICENSE).

Third-party models keep their own terms: the optional Cilla Lite Persian TTS model is CC BY-NC 4.0, gated, and not bundled in this repository. Kokoro, Whisper, and tinyasr follow their respective licenses.
