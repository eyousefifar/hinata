# ADR-004 — STT: parakeet.cpp (English), not whisper.cpp

Date: 2026-10-24. Status: accepted (user decision, research confirms).
Model default updated 2026-12-13: TDT 1.1B q8; 0.6B stays as the fallback.

## Context

English-first STT on the M4, driven per-utterance by push-to-talk.

## Decision

[mudler/parakeet.cpp](https://github.com/mudler/parakeet.cpp) — GGML port of
NVIDIA Parakeet TDT, **1.1B q8_0 default** (0.6B v2 q8 fallback), Metal
backend.

## Why

- Much faster than whisper.cpp at equal-or-better English accuracy
  (matches NeMo output; community RTFx reports are an order of magnitude
  above whisper-class models).
- Small: ~0.6 GB vs ~1.5 GB for large-v3-turbo — fits the M4 budget with
  Kokoro alongside.
- No python; plain sidecar binary; reads self-contained GGUF.
- Batch-per-utterance matches push-to-talk; no streaming ASR needed in v1.

## Consequences

- English-only. **Parakeet v3 is not a Persian fix**: its 25 languages are
  European and do not include Persian. Persian needs a different engine
  (see `docs/voice.md`), not a Parakeet upgrade.
- Build from source with CMake (`-DGGML_METAL=ON`); pin a release tag and
  record the commit in STATE.md.
