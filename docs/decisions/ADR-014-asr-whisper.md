# ADR-014 — ASR: Whisper large-v3-turbo (default), tinyasr fallback

Date: 2026-12-13. Status: **accepted** (user decision after tinyasr quality
was judged insufficient). Supersedes ADR-004.

## Context

The 60M tinyasr `en-fa` model was fast but not accurate enough on real use:
it misheard names (“Kokoro” → “Kakoro”) and produced poor Persian results on
some mic audio. **Telegram publishes no ASR model**; its in-app transcription
is a closed service. “TDT” in tinyasr means Token-and-Duration Transducer,
not Telegram.

Whisper large-v3-turbo is a multilingual open model that covers English and
Persian. On the RTX 3080, with llama.cpp already resident, `faster-whisper`
(`int8_float16`) measured:

| Clip | Latency | Transcript |
|---|---|---|
| 2.9 s English | **614 ms** | “Hello from the persistent Kokoro server.” |
| 3.8 s Persian | **283 ms** | “سلام، این یک آزمایش است. امروز چه کاری باید انجام دهم؟” |

The app selftest (2.9 s TTS seed) measured **527 ms** for STT with the model
warm. Model load is ~3 s.

## Decision

1. **Default ASR = Whisper large-v3-turbo** through a warm
   `faster-whisper` sidecar (`app/sidecars/stt-whisper`). CUDA
   `int8_float16`; automatic CPU `int8` fallback if CUDA fails.
2. **tinyasr remains as the CPU fallback** (`HINATA_STT=tinyasr`) — 60M,
   29 MB, GPL-3.0. It is no longer the default.
3. **Protocol is shared:** JSON lines `{id,wav,langs,beam}` →
   `{ok,text,lang,ms}`; `SttEngine` is unchanged.
4. **Language:** `HINATA_STT_LANG=en|fa|auto` (default auto). Whisper
   language ID handles auto; locked languages are passed through.
5. **Models:** Whisper downloads on first run (~1.6 GB, MIT); tinyasr models
   are GPL-3.0. No model weights in git.
6. No Telegram model is used or available.

## Consequences

- ASR accuracy improves substantially (names, Persian), at ~0.3–0.6 s GPU
  per short clip.
- Whisper needs ~1 GB VRAM; the 3080 has ~1.4 GB free next to llama.cpp.
  If llama.cpp grows, CUDA may OOM; the sidecar falls back to CPU `int8`
  (slower), or use `HINATA_STT=tinyasr`.
- Whisper `large-v3-turbo` is MIT; faster-whisper is MIT. tinyasr stays
  GPL-3.0.
- The 2.5 s end-to-end budget now depends mostly on LLM/TTS, not ASR.
