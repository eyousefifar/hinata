# Voice — STT and TTS on the Mac

All speech runs on the M4. Only the LLM call leaves the Mac. English-first;
Persian is the required second language and is **not implemented yet**.

## STT — parakeet.cpp

[mudler/parakeet.cpp](https://github.com/mudler/parakeet.cpp): GGML port of
NVIDIA Parakeet. Faster and smaller than whisper.cpp, Metal acceleration on
Apple Silicon. Weights from `mudler/parakeet-cpp-gguf`.

- **Default model:** Parakeet TDT **1.1B q8_0** (accuracy upgrade after
  missed words on 0.6B). 0.6B v2 remains available
  (`models/tdt-0.6b-v2-q8_0.gguf`, ~2× faster) via `HINATA_STT_MODEL`.
- **English-only.** The Parakeet TDT weights have no Persian. Parakeet v3 is
  also not a fix: its 25 languages are European and do not include Persian.
- **Input:** 16 kHz mono PCM. The Tauri app captures 16 kHz int16 directly.
  Capture constraints: `echoCancellation: true`, **noiseSuppression and
  autoGainControl OFF** — NS/AGC distort speech before the ASR sees it.
- **Serving:** a warm `parakeet-server` child on loopback `:18092` (model
  resident, one HTTP round trip per turn). The spawn-per-utterance CLI is
  still available with `HINATA_STT=cli`. Paths are overridable with
  `HINATA_STT_CLI` / `HINATA_STT_SERVER` / `HINATA_STT_MODEL`.
- **Partials:** the UI re-posts the growing buffer every 800 ms while
  speaking; the final utterance is one raw-PCM invoke.
- **Measured:** e2e median **1099 ms**, 20/20; STT step 327–430 ms. 1.1B q8
  scored **0.0% WER** on `say`-synthesized clips; 0.6B 7.0%. `--beam-size` is
  broken (277% WER — never use). Real-mic WER is still a human check.

## TTS — Kokoro-82M on MLX

- `app/sidecars/tts-mlx/` (mlx-audio) with Kokoro-82M **bf16** on the M4 GPU,
  voice `af_heart`, persistent serve process.
- Warm synth **287–628 ms/sentence**; warm e2e **median 900 ms**
  end-of-speech → first audio, 20/20. First generation costs 4–12 s (graph
  compile + voice fetch); the startup warm chain absorbs it.
- `HINATA_TTS=say` selects the macOS `say` fallback (compact voices sound
  robotic; Premium would be better). The retired Kokoro ONNX CPU path was
  2872 ms and was deleted in the lean pass.
- Streaming: LLM deltas accumulate; a sentence splitter releases sentences;
  sentence N+1 synthesizes while N plays; each sentence's WAV plays as a Blob
  URL. Barge-in stops synthesis, cancels the LLM stream, and clears the queue.

## Capture and playback rules

- Mac → speaker: 24 kHz PCM WAV → Blob URL playback.
- Barge-in: session token → stop TTS, cancel chat, drop the playback queue.
  Target ≤ 200 ms to silence.
- Push-to-talk is the v1 interaction; the mic is held only while recording.
- VAD/hands-free is a non-goal for v1.

## Persian (next)

The model is the blocker, not the mic. Options measured/researched:

| Option | Size | Persian WER | Latency | Notes |
|---|---|---|---|---|
| `tinyasr en-fa` | 60M int4, ~29 MB | **5.87% FLEURS / 14.29% CV** (beam 4) | WASM/native CPU; needs measurement | GPL-3.0; streaming + VAD; `start_lang` required |
| Whisper large-v3-turbo | ~1.6 GB | not measured here | **2.17 s STT** | multilingual; already over the 2.5 s budget alone |

Do not switch until a 20-utterance Persian mic set is recorded and the
latency + WER are in STATE.md. Adding a language needs a field in
`SttEngine` / `stt_final` and a warm engine per language (or one multilingual
engine with a prompt).
