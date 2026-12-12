# Voice bake-off results

Method: [ADR-018](../../docs/decisions/ADR-018-voice-bakeoff.md).
Fill this in only with **measured** numbers from the same machine/clips.

- Date:
- Commit:
- Machine: (Mac M4 / sixpath RTX 3080 / other)
- ASR hardware: (CPU / Metal / CUDA)
- TTS hardware: (CPU / Metal / CUDA)
- Normalization: ZWNJ → space, punctuation removed, Arabic forms folded,
  numbers spelled out.
- Repetitions: 5 warm runs; report median and p95.

## ASR

| Engine | Size | Langs | EN WER | FA WER | FA CER | p50 ms | p95 ms | Memory | Streaming | License | Notes |
|---|---|---|---|---|---|---|---|---|---|---|---|
| tinyasr en-fa | 60M | en, fa | | | | | | | yes | GPL-3.0 | |
| Parakeet TDT 1.1B | ~1.2 GB | en | | — | — | | | | partials | CC-BY-4.0 | English baseline |
| nemotron-asr-streaming-farsi | 0.6B | fa | — | | | | | | 0.32/1.12 s | OpenMDW 1.1 | Persian specialist |
| Whisper large-v3-turbo | ~1.6 GB | many | | | | | | | chunked | MIT | ceiling/scorer |

## TTS

| Engine | Size | EN WER | FA CER | Listening 1–5 | First audio ms | RTF | License | Notes |
|---|---|---|---|---|---|---|---|---|
| tiny-ava v2 | 8.2M / 34 MB | | | | | | CC BY 4.0 | test first |
| Kokoro-82M | 82M | | — | | | | Apache-2.0 | English |
| Piper fa_IR | ~20–60 MB | — | | | | | MIT + voice | Persian |
| cilla-mini | 18M | — | | | | | CC BY-NC | Persian |
| cilla-lite | 100M | — | | | | | CC BY-NC | Persian |
| cilla | 326M | — | | | | | CC BY-NC | gated |
| chatterbox-farsi | 536M | — | | | | | custom NC | GPU ceiling |
| MMS-TTS-fas | 36M | — | | | | | CC BY-NC | baseline |

## Listening notes

- Ezafe:
- Names / numbers:
- Code-switching:
- Long sentences:

## Decision

- ASR winner:
- TTS winner:
- Losers / why:
- Fallbacks kept:
- License action:
- Date recorded in STATE/ADR-014/015:
