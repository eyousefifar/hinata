# Voice — ASR and TTS

Two languages, two problems: **English + Persian speech in**, **English +
Persian speech out**. All runtime speech is local; only the LLM call leaves the
machine.

## ASR — tinyasr `en-fa` (primary candidate)

[dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) is an independent
**GPL-3.0-or-later** project. It is **not Telegram**: the models are custom
Zipformer2/Zapformer **TDT** (Token-and-Duration Transducer) int4 `.tzf`
files, trained primarily on YODAS v3 (CC-licensed YouTube audio), with Silero
VAD. The models live in the repo's `models/` directory and can be downloaded;
they are not a Telegram model set.

- **Model:** `en-fa.tzf` — 60M params, ~28.7 MiB gzip, int4; ~46 MB loaded.
- **Languages:** English + Persian in one model, with language switching.
- **Streaming:** partial/commit/end-of-turn events; built-in Silero VAD.
- **API:** `langs` (comma list), `start_lang`, `beam`, `low_cpu`.
  Several languages make every full-context pass run in each language
  (roughly 2× cost); streaming text is greedy.
- **Latency:** CPU; must be measured on the M4 and the Linux box.
- **License:** GPL-3.0-or-later for the library **and** the models. Fine for a
  private/personal app; distribution triggers source obligations.

Persian quality from the project's README (beam 4 / greedy):

| Test set | WER |
|---|---|
| FLEURS Persian | **5.87% / 7.23%** |
| Common Voice Persian | **14.29% / 15.98%** |

English quality on `en-fa` is not published. That is the benchmark gate: run
20 English + 20 Persian mic utterances before making it the only engine.

### Language strategy

- **Locked language by default** (English or Persian from the UI): pass one
  language, set `start_lang`, avoid the 2× multi-language decode.
- **Auto mode** (optional): pass `en,fa`, `start_lang` = last language, show
  the detected language. Accept the extra cost.
- This fixes the common integration bug where a Persian selection started in
  the model's first language (English) and never locked.

### Alternatives

| Engine | Languages | Size | Persian | English | Streaming | Notes |
|---|---|---|---|---|---|---|
| **tinyasr en-fa** | en, fa | 60M int4, ~29 MB | 5.87/14.29 WER | unbenchmarked | yes + VAD | GPL-3.0; primary candidate |
| Parakeet TDT 1.1B q8 | en | ~1.2 GB | no | best measured here | server partials | keep as optional English mode if tinyasr English fails |
| Parakeet TDT 0.6B v3 | 25 EU | ~0.6 GB | **no** | 4.85% FLEURS | batch | not a Persian fix |
| Whisper large-v3-turbo | multilingual | ~1.6 GB | yes | good | chunked | **2.17 s STT measured** — over budget alone |
| Whisper small/medium | multilingual | 0.2–0.8 GB | yes | weaker | chunked | possible accuracy/latency trade |
| Vosk fa | fa | small | yes | no | yes | low accuracy, no English |
| MMS / Seamless | many | large | yes | yes | no | heavy, not real-time |

**Decision:** tinyasr `en-fa` primary; Parakeet stays behind the trait as an
optional English accuracy mode until the benchmark says otherwise. Do not
combine two engines by default — it doubles model management and latency.

## TTS — English Kokoro, Persian Piper

Kokoro is excellent for English, but **Kokoro-82M has no Persian voice**. Its
v1.0 VOICES.md lists American/British English, Japanese, Mandarin, Spanish,
French, Hindi, Italian, and Brazilian Portuguese. There is no Persian TTS in
Kokoro; do not try to force it.

### English — Kokoro-82M

| Platform | Runtime | Notes |
|---|---|---|
| macOS M4 | **MLX bf16** (`sidecars/tts-mlx`) | current default; 287–628 ms/sentence; 900 ms e2e |
| Linux + NVIDIA | **Kokoros / Crane (Rust, CUDA)** | `koko stream` persistent sidecar; 5 sentences ≈ 0.3 s GPU measured |
| Linux CPU-only | **Piper English** | Kokoro ONNX CPU was 2.3–2.9 s/sentence — over budget |
| macOS fallback | `say` | emergency only; compact voices sound robotic |

- Kokoro is 82M, Apache-2.0, 24 kHz. Styles/TTS architecture: StyleTTS 2 +
  ISTFTNet.
- **Best Linux implementation:** Kokoros (Rust + `ort` CUDA) or its successor
  Crane; both are Apache-licensed Rust/Candle/ONNX runtimes. Kokoros is the
  leaner sidecar for a Tauri app; Crane is the broader framework. Start with
  Kokoros because the Linux box already has a measured CUDA deployment.
- `sherpa-onnx` (Rust + Tauri bindings) can run Kokoro/Piper on CPU and is a
  good unified fallback, but Kokoros CUDA is faster for English and Piper is
  simpler for Persian. Do not add sherpa-onnx unless the sidecar count becomes
  a maintenance problem.

### Persian — Piper `fa_IR`

- **Piper** (VITS, MIT runtime) has Persian voices:
  `fa_IR-amir-medium`, `fa_IR-ganji-medium`, `fa_IR-ganji_adabi-medium`,
  `fa_IR-gyro-medium`, `fa_IR-reza_ibrahim-medium` (22.05 kHz,
  espeak-ng `fa`). Check each voice's model-card license before shipping.
- CPU, small (~20–60 MB per voice), fast enough for sentence streaming; one
  persistent sidecar on Mac and Linux.
- This is the “tiny ASR equivalent” for Persian TTS: small, local, CPU, fast.
- **MMS-TTS-fas** (36M VITS) is an alternative but **CC-BY-NC 4.0**
  (non-commercial) and generally more robotic. Not the default.

### Routing

- Sentence splitter releases one sentence at a time.
- Script detection per sentence: Persian script → Piper `fa_IR`; Latin script
  → English engine (Kokoro/Kokoros/Piper English).
- Mixed sentence: use the dominant script; technical English terms inside a
  Persian sentence are pronounced by the Persian voice. Acceptable for v1.
- The LLM is instructed to answer in the user's language, so most replies are
  single-language sentences.
- Voice profiles: English `af_heart`; Persian choose after a listen test
  (`gyro` vs `amir`).

## Capture and playback

- 16 kHz mono int16 capture; `echoCancellation: true`,
  **noiseSuppression/autoGainControl OFF** (raw-ish audio is what ASR expects).
- Playback: 24 kHz Kokoro / 22.05 kHz Piper WAV → Blob URL.
- Barge-in: stop both TTS engines, cancel the LLM stream, clear the queue;
  target ≤ 200 ms.
- No wake word; VAD only inside a user-invoked utterance.

## Sources

- tinyasr engine + models: https://github.com/dkaraush/tinyasr
- Kokoro-82M model card / voices: https://huggingface.co/hexgrad/Kokoro-82M
- Kokoro voice list (languages): https://huggingface.co/hexgrad/Kokoro-82M/blob/main/VOICES.md
- Kokoros (Rust/CUDA Kokoro): https://github.com/lucasjinreal/Kokoros
- Crane (Rust/Candle runtime, Kokoro TTS): https://github.com/lucasjinreal/Crane
- Piper voices (Persian `fa_IR`): https://github.com/rhasspy/piper/blob/master/VOICES.md
- MMS-TTS Persian: https://huggingface.co/facebook/mms-tts-fas
- Parakeet TDT 0.6B v3 languages: https://huggingface.co/nvidia/parakeet-tdt-0.6b-v3
- sherpa-onnx (unified fallback): https://github.com/k2-fsa/sherpa-onnx

## Model files and licenses

- tinyasr: `models/en-fa.tzf.gz` (SHA-256
  `026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411`),
  `models/silero_vad.onnx.gz` (SHA-256
  `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13`);
  optional `tinylid.bin.gz` (language ID) and `tinypar.tpar.gz` (paragraphs).
  GPL-3.0; keep the NOTICE/source offer.
- Kokoro: MLX/ONNX weights + `voices-v1.0.bin`; Apache-2.0.
- Piper: voice `.onnx` + `.json`; MIT runtime, per-voice license.
- Models are downloaded/cached, never committed.
