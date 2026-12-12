# Hinata

A private, **active** voice assistant for my day, my tasks, and my focus.

I invoke it (global hotkey or push-to-talk); it listens, acts, and answers. It
knows my tasks, events, alarms, and saved facts, runs focus blocks, and helps
me choose what to work on. It does **not** listen in the background or
interrupt me with unsolicited suggestions.

- **Platforms:** macOS (M4) and Linux.
- **Day data:** tasks, events, memories, alarms, focus sessions — local SQLite.
- **ASR:** tinyasr `en-fa` (English + Persian, 60M int4, ~29 MB, GPL-3.0);
  Nemotron Persian streaming is the challenger.
- **TTS:** Kokoro for English (MLX on Mac / Kokoros CUDA on Linux) + Piper
  `fa_IR` for Persian. **Bake-off:** tiny-ava (bilingual ONNX, CC BY 4.0) and
  Cilla (Persian, CC BY-NC) may replace this split.
- **Brain:** Qwen3.8-9B distil on `sixpath` (llama.cpp) over a loopback
  tunnel, or a local llama.cpp.
- **Out of scope:** iPhone PWA, server/protocol, coding agents, wake word,
  web search.

Local-first, no cloud in the voice or data path.

## Stack

- Tauri 2 (Rust) + React 19 + TypeScript + MobX 7 + Vite
- Rust: `app/src-tauri` — ASR/TTS/chat engines, rig agent, SQLite day/focus
  store, intent router
- Sidecars: `app/sidecars/tts-mlx` (Kokoro MLX), Piper `fa_IR`, Kokoros on
  Linux
- e2e: `e2e/` (voice loop, ASR WER, agent eval)

## Run

```bash
cd app
bun install
bun tauri dev          # dev
bun tauri build        # release .app / Linux bundle
```

The app needs an OpenAI-compatible model endpoint for chat. Default:
`127.0.0.1:18091` (SSH tunnel to sixpath `:8091`). Day data opens without it.

## Read in this order

1. [GOAL.md](GOAL.md) — mission, constraints, success criteria, non-goals.
2. [STATE.md](STATE.md) — what exists right now.
3. [TODO.md](TODO.md) — the stage ladder; work top-down.
4. [docs/architecture.md](docs/architecture.md) — components + latency budget.
5. [docs/agent.md](docs/agent.md) — intent routing, tools, focus sessions.
6. [docs/voice.md](docs/voice.md) — ASR/TTS matrix, English + Persian.
7. [docs/testing.md](docs/testing.md) — test strategy.
8. [docs/decisions/](docs/decisions/) — active ADRs (013–017 are the design
   pass).

## Status

The Mac voice loop and day store work (English Parakeet + Kokoro MLX). The
design pass replaces ASR with tinyasr `en-fa`, adds Piper Persian TTS, focus
sessions, a day/focus UI, and a global hotkey. The current code still runs the
old engines until TODO Stage 2/3. See [STATE.md](STATE.md).
