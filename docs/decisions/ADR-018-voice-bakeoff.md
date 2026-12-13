# ADR-018 — Voice bake-off protocol: measure, then choose

Date: 2026-12-13. Status: **superseded by the user decision** (Kokoro English +
Cilla Lite Persian; tinyasr ASR; Parakeet removed). Kept as the reusable
measurement protocol for future engine changes.

> Decision update: the stack is chosen. Do not re-open the bake-off unless a
> measured regression appears or a new engine is proposed.

## Context

We now have several credible ASR and TTS candidates for English + Persian.
Published numbers are not comparable: different test sets, normalization,
look-ahead, beam width, and hardware. The choice must be made on the same
clips, the same machine, and the same scoring code.

New candidates (2026-12-13):

- **TTS:** `mehdi-hf/tiny-ava` v2 (8.2M, bilingual EN+FA, 34 MB ONNX, CC BY
  4.0), `mehdi-hf/cilla-mini` (18M, Persian, CC BY-NC), `mehdi-hf/cilla-lite`
  (100M, Persian, CC BY-NC), `mehdi-hf/cilla` (326M, gated), and
  `mehdi-hf/chatterbox-farsi` (536M T3, GPU, non-commercial).
- **ASR:** `mehdi-hf/nemotron-asr-streaming-farsi` (0.6B, Persian-only,
  streaming, OpenMDW 1.1).

## Decision

Run a single bake-off before committing the voice stack. Do not rewrite the
runtime until the results are in `e2e/results/voice-bakeoff.md` and recorded in
STATE/ADR-014/ADR-015.

## Corpus

### ASR

- **40 personal mic clips:** 20 English + 20 Persian, 3–15 s, 16 kHz mono,
  quiet room and one noisy condition. Content: day/task/focus commands,
  names, numbers, dates, code-switching terms.
- **Reference sets:** 100 FLEURS fa, 100 FLEURS en, 100 Common Voice fa (or
  the full published test split if time allows). Use the same normalization:
  ZWNJ → space, punctuation removed, Arabic forms folded, numbers spelled out.
- Store clips + references under `e2e/fixtures/voice/`.

### TTS

- **20 English + 20 Persian sentences** plus **10 mixed FA+EN** sentences.
  Include names, numbers, dates, ezafe, technical terms, long noun phrases,
  and short greetings.
- Evaluate synthesized audio with a strong ASR (Whisper large-v3 or Nemotron)
  and with blind human listening (1–5).
- Store texts + generated WAVs under `e2e/fixtures/tts/`; do not commit large
  WAVs unless small and licensed.

## Metrics

### ASR

| Metric | Weight | Gate |
|---|---|---|
| English WER on mic set | 25% | ≤ 10% |
| Persian WER on mic set | 30% | ≤ 18% |
| p50 / p95 ASR latency | 20% | p50 ≤ 400 ms |
| Memory / model size | 10% | ≤ 1 GB; Mac + Linux CPU |
| Streaming + partials + VAD | 10% | required |
| License + integration | 5% | acceptable for use/distribution |

Also record CER, RTF, whether it runs on CPU without Python, and the exact
look-ahead/beam used.

### TTS

| Metric | Weight | Gate |
|---|---|---|
| Persian intelligibility (CER/WER via ASR) | 25% | CER ≤ 5% |
| English intelligibility (WER via ASR) | 15% | WER ≤ 8% |
| Blind naturalness / pronunciation (1–5) | 20% | ≥ 3.5 |
| First-audio latency + RTF | 20% | first audio ≤ 700 ms; ≥ 5× RT CPU |
| Size / memory | 10% | ≤ 300 MB preferred |
| License + integration | 10% | permissive or acceptable |

Also check ezafe, names, numbers, code-switching, and whether long text must
be chunked.

## Candidates

### ASR

| Candidate | Size | Languages | Streaming | License | Why test |
|---|---|---|---|---|---|
| tinyasr `en-fa` | 60M, ~29 MB | en, fa | yes + VAD | GPL-3.0 | smallest bilingual; primary |
| Parakeet TDT 1.1B | ~1.2 GB | en | partials via server | CC-BY-4.0 | English accuracy baseline |
| nemotron-asr-streaming-farsi | 0.6B | fa | yes, 0.32/1.12 s | OpenMDW 1.1 | Persian specialist; conversational |
| Whisper large-v3-turbo | ~1.6 GB | many | chunked | MIT | accuracy ceiling / TTS scorer |
| Whisper small/medium | 0.2–0.8 GB | many | chunked | MIT | latency/accuracy fallback |

### TTS

| Candidate | Size | Languages | Runtime | License | Why test |
|---|---|---|---|---|---|
| Kokoro-82M | 82M | 9, **no fa** | MLX / Kokoros CUDA | Apache-2.0 | English baseline |
| Piper `fa_IR` | ~20–60 MB/voice | fa (+en) | CPU CLI/ONNX | MIT + voice license | current Persian plan |
| **tiny-ava v2** | **8.2M, 34 MB** | **en + fa** | ONNX CPU/WebView | **CC BY 4.0** | one bilingual engine; huge simplification |
| cilla-mini | 18M generation | fa | ONNX/Pocket/Phonon/WASM | CC BY-NC | better Persian, tiny, fast |
| cilla-lite | 100M | fa | Pocket/Python | CC BY-NC | higher Persian quality |
| cilla (326M) | 326M | fa | Pocket/Python | CC BY-NC | quality ceiling (gated) |
| chatterbox-farsi | 536M T3 | fa | PyTorch/CUDA | custom NC | quality ceiling; GPU only |
| MMS-TTS-fas | 36M | fa | PyTorch | CC BY-NC | baseline only |

## Decision rules

1. **ASR:** if tinyasr passes both English and Persian gates, use one engine.
   If English fails, keep Parakeet (or tinyasr) for English and route Persian
   to tinyasr/Nemotron. If Nemotron is clearly better on conversational
   Persian and still meets latency, use it as the Persian specialist.
2. **TTS:** test **tiny-ava first**. If it passes both language gates, use it
   as the single TTS engine and delete the Kokoro/Piper split. If Persian is
   weak, use Kokoro for English + the best Persian engine (cilla-mini/lite >
   tiny-ava > Piper). If the best Persian engine is non-commercial, use it for
   personal builds and keep tiny-ava/Piper as the distributable fallback.
3. **Tie-breakers:** permissive license > non-commercial; fewer runtimes >
   <1 WER point; CPU > GPU; smaller model > larger; no Python > Python.
4. **No silent switch:** record the winner and the losing numbers in
   STATE + ADR-014/015; update the runtime and docs in one change.

## Acceptance

- `e2e/results/voice-bakeoff.md` contains the full table, commands, hardware,
  and the chosen winners.
- The winning engines pass the gates; losers are named with their numbers.
- The runtime keeps the `SttEngine`/`TtsEngine` traits, so a future swap is
  still one adapter.
