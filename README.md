# Hinata

A private, local-first assistant for my day and my data.

I talk; it keeps my tasks, events, memories, and alarms, and helps me decide
what to do next. The Mac app owns the voice loop and the local SQLite store.
A llama.cpp server on `sixpath` is the only remote dependency.

- **iPhone / server / protocol / coding agent:** out of scope (ADR-013).
- **Day data:** tasks, events, memories, alarms — local SQLite on the Mac.
- **Voice:** parakeet.cpp STT + Kokoro TTS on the M4.
- **Brain:** Qwen3.8-9B distil on `sixpath` over a loopback tunnel.

LAN-only, local-first, no cloud in the voice or data path.

## Stack

- Tauri 2 (Rust) + React 19 + TypeScript + MobX 7 + Vite
- Rust: `app/src-tauri` — STT/TTS/chat engines, rig agent, SQLite day store
- Python sidecar: `app/sidecars/tts-mlx` (Kokoro-82M on MLX)
- e2e: `e2e/` (voice loop + STT WER harness)

## Run

```bash
cd app
bun install
bun tauri dev          # dev
bun tauri build        # release .app
```

The app needs the model endpoint on `127.0.0.1:18091` (SSH tunnel to sixpath
`:8091`) for chat. Day data opens without it.

## Read in this order

1. [GOAL.md](GOAL.md) — mission, constraints, success criteria, non-goals.
2. [STATE.md](STATE.md) — what exists right now.
3. [TODO.md](TODO.md) — the stage ladder; work top-down.
4. [docs/architecture.md](docs/architecture.md) — components + latency budget.
5. [docs/agent.md](docs/agent.md) — local model + day tools.
6. [docs/voice.md](docs/voice.md) — STT/TTS on the Mac.
7. [docs/testing.md](docs/testing.md) — test strategy.
8. [docs/decisions/](docs/decisions/) — active ADRs.

## Status

Stage 1 (voice loop) is built and benchmarked; the lean pass removed the
unbuilt network/PWA/coding scope. Next: the day dashboard. See
[STATE.md](STATE.md).
