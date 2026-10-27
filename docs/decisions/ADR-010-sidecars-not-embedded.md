# ADR-010 — Audio engines stay warm sidecars, not embedded libraries

Date: 2026-10-25. Status: accepted.

## Context

Optimization pass (2026-10-25) asked: can the app avoid child processes by
embedding the engines directly? The voice path runs three engines:

- **STT** — parakeet.cpp. Today a warm `parakeet-server` child (loopback
  :18092, model resident, one HTTP round trip per turn, live partials).
- **TTS** — Kokoro-82M. Today the `speak_mlx.py` Python sidecar (MLX on the
  M4 GPU, model resident, one JSON line per sentence).
- **Clock** — `current_time` tool spawned a `date` child per tool call.

Embedding options considered: parakeet.cpp has no official Rust binding
(a C++ FFI shim + build coupling to `parakeet.cpp/` would be ours to
maintain); Kokoro has no Rust MLX binding at all (the ONNX/CPU path was
measured 6–10× too slow and retired — STATE.md); kokoro-onnx CoreML EP
crashes on dynamic shapes.

## Decision

- **Keep both GPU sidecars warm.** They are architecturally already
  "embedded": spawned and supervised by the app, model resident, zero
  per-turn spawn cost. What a true in-process embedding would add is only
  the loss of crash isolation (a decode fault currently kills a respawenable
  child, not the app) — for no measurable per-turn win on the warm path.
- **Replace the `date` child** with `chrono` (`CurrentTimeTool`) — a fork
  per tool call with no upside.
- Spend the optimization effort on the paths that actually paid: raw binary
  IPC for audio (no JSON arrays / base64 / data-URLs), off-main-thread
  commands, shared HTTP clients, per-chunk PCM conversion.

## Consequences

- `parakeet-server` and `speak_mlx.py` remain lifecycle-managed children
  (killed on drop, `pkill` hygiene at startup). Revisit embedding only if
  partial latency ever demands in-process incremental decode (parakeet
  realtime EOU as a partials source is the cheaper experiment first).
- The app process depends on Python/uv only through the TTS sidecar venv;
  no new native build deps.
