# ADR-004 — STT: parakeet.cpp (Parakeet TDT 0.6B v2), not whisper.cpp

Date: 2026-10-24. Status: accepted (user decision, research confirms).

## Context

English-first STT on the M4, driven per-utterance by push-to-talk.

## Decision

[mudler/parakeet.cpp](https://github.com/mudler/parakeet.cpp) — GGML port of
NVIDIA Parakeet TDT 0.6B v2 (English), int8 GGUF (~0.6 GB), Metal backend.

## Why

- Much faster than whisper.cpp at equal-or-better English accuracy
  (matches NeMo output; community RTFx reports are an order of magnitude
  above whisper-class models).
- Small: ~0.6 GB vs ~1.5 GB for large-v3-turbo — fits the M4 budget with
  Kokoro alongside.
- No python; plain sidecar binary; reads self-contained GGUF.
- Batch-per-utterance matches push-to-talk; no streaming ASR needed in v1.

## Consequences

- English-only in v1 (v2 GGUF). Multilingual later = Parakeet v3 GGUF or a
  whisper.cpp secondary behind the same `SttEngine` trait.
- Build from source with CMake (`-DGGML_METAL=ON`); pin a release tag in
  Stage 0 and record the commit in STATE.md.
