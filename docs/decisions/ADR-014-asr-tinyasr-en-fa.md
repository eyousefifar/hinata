# ADR-014 — ASR: tinyasr `en-fa` (Parakeet removed)

Date: 2026-12-13. Status: **accepted** (user decision). Supersedes ADR-004.

> Update 2026-12-13: user decision — **tinyasr is the ASR engine; Parakeet is
> removed.** The bake-off remains useful for later accuracy work, but it is no
> longer a blocker. Measured on sixpath CPU after model load: English 50 ms,
> Persian 42 ms for short clips.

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

1. **ASR = tinyasr `en-fa`**, behind the `SttEngine` trait, running natively
   on CPU (Mac and Linux) through a warm sidecar. Model + Silero VAD loaded
   once; JSON-line requests.
2. **Language via `HINATA_STT_LANG`** (`en`, `fa`, `auto`); default `auto`
   passes `en,fa` and lets tinyasr pick. Lock one language for speed/accuracy.
3. **Parakeet is removed** from the code, config, docs, and e2e. No optional
   second ASR engine ships.
4. **Quality gate remains a future task:** 20 English + 20 Persian real-mic
   utterances; record WER and p50/p95 latency. If the numbers regress, revisit
   with a new ADR (Whisper/Nemotron are not wired).
5. **Language is part of the engine contract**; callers can lock or auto.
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
- English accuracy is acceptable for commands in the smoke test; the full
  mic-set WER is still a future measurement.
- Auto mode costs ~2× per full-context pass; lock one language when possible.
- Parakeet code/config/e2e are deleted; `e2e/run.mjs` now drives the tinyasr
  sidecar.
