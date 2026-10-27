# Hinata

A small, open, personal AI network. You talk; it works.

- **iPhone** (PWA): your mic and speaker.
- **Mac** (Tauri app): speech in/out — parakeet.cpp STT + Kokoro TTS.
- **sixpath** (Linux, Bun server): Qwen3.5-9B via Ollama, memory
  (SQLite + sqlite-vec), oh-my-pi for coding and system work.

LAN-only, local-first, no cloud in the voice path.

## Read in this order

1. [GOAL.md](GOAL.md) — the anchor. Mission, constraints, success criteria.
2. [STATE.md](STATE.md) — what exists right now.
3. [TODO.md](TODO.md) — the stage ladder; work top-down.
4. [docs/architecture.md](docs/architecture.md) — components + latency budget.
5. [docs/protocol.md](docs/protocol.md) — discovery, pairing, event schema.
6. [docs/llm-and-agents.md](docs/llm-and-agents.md) — Ollama + oh-my-pi.
7. [docs/voice.md](docs/voice.md) — STT/TTS on the Mac.
8. [docs/devices/iphone-pwa.md](docs/devices/iphone-pwa.md) — PWA + iOS rules.
9. [docs/testing.md](docs/testing.md) — test strategy.
10. [docs/decisions/](docs/decisions/) — ADRs 001–004.

## Status

Planning complete; Stage 0 (tooling installs) not started. See STATE.md.
