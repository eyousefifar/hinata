# Hinata

A private, **active** voice assistant for my day, my tasks, and my focus.

I invoke it (global hotkey or push-to-talk); it listens, acts, and answers. It
knows my tasks, events, alarms, and saved facts, runs focus blocks, and helps
me choose what to work on. It does **not** listen in the background or
interrupt me with unsolicited suggestions.

- **Platforms:** macOS (M4) and Linux.
- **Day data:** tasks, events, memories, alarms, focus sessions — local SQLite.
- **ASR:** Whisper `large-v3-turbo` via faster-whisper (English + Persian,
  CUDA; CPU/tinyasr fallback).
- **TTS:** Kokoro for English (MLX on Mac / Kokoros CUDA on Linux) + **Cilla
  Lite** for Persian (100M, 24 kHz, CC BY-NC, warm Python sidecar).
- **Brain:** Qwen3.8-9B distil on `sixpath` (llama.cpp) over a loopback
  tunnel, or a local llama.cpp.
- **Out of scope:** iPhone PWA, server/protocol, coding agents, wake word,
  web search.

Local-first, no cloud in the voice or data path.

## Stack

- Tauri 2 (Rust) + React 19 + TypeScript + MobX 7 + Vite
- Rust: `app/src-tauri` — ASR/TTS/chat engines, rig agent, SQLite day/focus
  store, intent router
- Sidecars: `app/sidecars/tts-mlx` (Kokoro MLX), `app/sidecars/tts-cilla`
  (Cilla Lite), `app/sidecars/stt-tinyasr` (ASR); Linux Kokoros via `koko
  openai`.
- e2e: `e2e/` (voice loop, ASR/agent benchmarks planned)

## Run

```bash
# one-time speech setup
bash app/sidecars/stt-whisper/setup.sh       # Whisper (downloads model on first run)
bash app/sidecars/stt-tinyasr/setup.sh       # optional CPU fallback
bash app/sidecars/tts-cilla/setup.sh         # Cilla Lite venv + gated model

cd app
bun install
bun tauri dev          # dev
bun tauri build        # release .app / Linux bundle
```

The app needs an OpenAI-compatible model endpoint for chat. Default:
`127.0.0.1:18091` (SSH tunnel to sixpath `:8091`). Day data opens without it.
Linux English TTS uses the Kokoros binary at
`~/Apps/hinata-voice/Kokoros/target/release/koko` by default;
`HINATA_KOKO_ENV/BIN/CWD` override it.

On Linux/NVIDIA, WebKitGTK can render a black window; launch with
`WEBKIT_DISABLE_DMABUF_RENDERER=1` (and optionally
`WEBKIT_DISABLE_COMPOSITING_MODE=1`). The app was verified with both.

## Read in this order

1. [GOAL.md](GOAL.md) — mission, constraints, success criteria, non-goals.
2. [STATE.md](STATE.md) — what exists right now.
3. [TODO.md](TODO.md) — the stage ladder; work top-down.
4. [docs/architecture.md](docs/architecture.md) — components + latency budget.
5. [docs/agent.md](docs/agent.md) — intent routing, tools, focus sessions.
6. [docs/voice.md](docs/voice.md) — ASR/TTS matrix, English + Persian.
7. [docs/testing.md](docs/testing.md) — test strategy.
8. [docs/decisions/](docs/decisions/) — active ADRs (013–018 cover the design
   and engine choices).

## Status

The voice stack now runs **tinyasr `en-fa` + Kokoro English + Cilla Lite
Persian**, with the day store. The remaining work is the focus/day UI, global
hotkey, and end-to-end verification. See [STATE.md](STATE.md).
