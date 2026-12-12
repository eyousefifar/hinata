# ADR-014 — ASR: tinyasr `en-fa` primary, Parakeet optional English mode

Date: 2026-12-13. Status: **provisional** (design); winner decided by the
ADR-018 bake-off. Supersedes ADR-004.

## Context

The app must understand **English and Persian** on the same machine. The
current Parakeet TDT 1.1B q8 engine is English-only; Parakeet v3 does not add
Persian (its 25 languages are European). Whisper large-v3-turbo is
multilingual but its measured STT latency was **2.17 s**, which consumes the
whole 2.5 s turn budget.

[dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) provides an `en-fa`
model: 60M int4, ~28.7 MiB gzip (~46 MB loaded), streaming, Silero VAD,
partial/commit events, and language switching. Persian WER from the README:
**5.87% FLEURS / 14.29% Common Voice** (beam 4). English WER on this model is
not published.

**Provenance check:** tinyasr is an independent **GPL-3.0-or-later** project.
It is **not Telegram**: the models are custom Zipformer2/Zapformer TDT
(Token-and-Duration Transducer) int4 `.tzf` files, trained primarily on YODAS
v3, with Silero VAD. The models are in the repository's `models/` directory
and can be downloaded. “TDT” is not “Telegram”.

**Bake-off addition:** `mehdi-hf/nemotron-asr-streaming-farsi` (0.6B,
Persian-only, 8.81% FLEURS / 19.12% CV, 0.32/1.12 s look-ahead) is the main
Persian specialist to test against tinyasr. It is heavier and needs
Transformers/NeMo, but it is trained on 1,181 h of conversational Persian.
See ADR-018.

## Decision

1. **Primary ASR = tinyasr `en-fa`**, behind the `SttEngine` trait, running
   natively on CPU (Mac and Linux). One warm session; streaming push;
   partial/commit events; Silero VAD.
2. **Locked language by default.** The UI selects English or Persian; pass one
   language and set `start_lang`. **Auto** mode passes `en,fa` with the last
   language as `start_lang` and shows the detected language. This avoids the
   2× multi-language cost and the “starts in the wrong language” bug.
3. **Parakeet stays as an optional English-only backend** (`HINATA_STT=parakeet`)
   until the benchmark gate passes. Do not ship two default engines.
4. **Benchmark gate:** 20 English + 20 Persian real-mic utterances; record WER
   and p50/p95 latency. If tinyasr English WER is unacceptable for commands,
   keep Parakeet for English and route Persian to tinyasr. If Persian WER is
   above ~18%, try Whisper/another engine before shipping.
5. **Language is part of the engine contract**; `stt_final` takes a language
   (or auto), not a hidden global.
6. Models are downloaded/cached with pinned SHA-256; no models in git.

## Why

- One 29 MB model replaces a ~1.2 GB English model and covers both languages.
- Streaming + VAD matches push-to-talk and end-of-turn without a separate VAD
  child.
- CPU inference leaves the Mac GPU/8 GB sixpath GPU free for TTS/LLM.
- GPL is acceptable for a private personal app; distribution changes the
  obligation, which is documented.

## Consequences

- GPL-3.0-or-later applies to the library and models. Shipping a binary
  requires source/notice compliance. Personal use is unaffected.
- English accuracy is unknown until measured. The optional Parakeet path is
  the fallback, not a second default.
- Multi-language auto mode costs ~2× per full-context pass; locked language
  is the default.
- The batch `parakeet-server` and its 1.1B model can be deleted if the gate
  passes; until then they remain behind the trait.
