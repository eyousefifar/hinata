# Voice — ASR and TTS

Two languages, two problems: **English + Persian speech in**, **English +
Persian speech out**. All runtime speech is local; only the LLM call leaves the
machine.

> **Status: bake-off, not final.** The design below is the current plan; the
> winner is decided by the ADR-018 test matrix. New candidates — `tiny-ava`
> (bilingual EN+FA TTS), `cilla-mini`/`cilla-lite` (Persian TTS), and
> `nemotron-asr-streaming-farsi` — must be measured before the runtime is
> rewritten.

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
| **nemotron-asr-streaming-farsi** | fa | 0.6B | 8.81/19.12 WER (1.12 s look-ahead) | no | yes, 0.32/1.12 s | OpenMDW 1.1; Persian specialist; conversational training |
| Parakeet TDT 1.1B q8 | en | ~1.2 GB | no | best measured here | server partials | keep as optional English mode if tinyasr English fails |
| Parakeet TDT 0.6B v3 | 25 EU | ~0.6 GB | **no** | 4.85% FLEURS | batch | not a Persian fix |
| Whisper large-v3-turbo | multilingual | ~1.6 GB | yes | good | chunked | **2.17 s STT measured** — over budget alone |
| Whisper small/medium | multilingual | 0.2–0.8 GB | yes | weaker | chunked | possible accuracy/latency trade |
| Vosk fa | fa | small | yes | no | yes | low accuracy, no English |
| MMS / Seamless | many | large | yes | yes | no | heavy, not real-time |

**Provisional choice:** tinyasr `en-fa` primary; Parakeet stays behind the
trait as an optional English accuracy mode until the benchmark says otherwise.
Nemotron is the Persian specialist challenger. Do not combine two engines by
default — it doubles model management and latency. ADR-018 decides.

## TTS — current split and bake-off candidates

Kokoro is excellent for English, but **Kokoro-82M has no Persian voice**. Its
v1.0 VOICES.md lists American/British English, Japanese, Mandarin, Spanish,
French, Hindi, Italian, and Brazilian Portuguese. There is no Persian TTS in
Kokoro; do not try to force it. The current split (Kokoro EN + Piper FA) is
provisional; tiny-ava and Cilla may replace it.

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

### Bake-off: tiny-ava and Cilla (Persian TTS)

These are the new challengers. Details in ADR-018; test them before committing.

| Model | Size | Languages | Runtime | Quality evidence | License | Verdict |
|---|---|---|---|---|---|---|
| **tiny-ava v2** | 8.2M, 34.4 MB ONNX | **EN + FA (code-switching)** | ONNX CPU / WebView; 34× RT 1 thread | FA CER 5.79–7.48%, WER 32–40%; EN CER 2.78%, WER 10.58% | **CC BY 4.0** | test first; one engine could replace Kokoro+Piper |
| cilla-mini | 18.2M generation, 107 MB file | FA | Pocket/Phonon/WASM; 3.79× CPU, 12–23× M1 | FA WER 10.4%, CER 3.9%, similar 0.953 | CC BY-NC 4.0 | best tiny Persian quality; non-commercial |
| cilla-lite | 100M | FA | Pocket/Python; 1.88× CPU | FA WER 6.7%, CER 2.2%, similar 0.951 | CC BY-NC 4.0 | higher quality; non-commercial |
| cilla | 326M | FA | Pocket/Python | gated; sibling of lite | CC BY-NC 4.0 | quality ceiling; gated |
| chatterbox-farsi | 536M T3, 2.1 GB | FA | PyTorch/CUDA | FA WER 12.5/16.9%, CER 3.7/5.5%; ezafe 39/40 | custom NC | GPU-only ceiling; not for CPU |

- **tiny-ava** is the strategically important one: 8.2M, bilingual, permissive,
  CPU-only, and small enough to run in the WebView via ONNX Runtime Web. If its
  Persian is acceptable on listening, it collapses the TTS stack to one engine
  and removes MLX/Kokoros/Piper sidecars.
- **Cilla** is Persian-only but has better measured intelligibility (Cilla Lite
  CER 2.2%, Cilla Mini 3.9%) and voice cloning. Non-commercial license; good for
  a personal build, not for distribution without a paid license.
- **Chatterbox Farsi** is the quality ceiling (ezafe 39/40) but GPU-heavy and
  non-commercial. Test only on the 3080; not a default.



**Preliminary ranking (to be confirmed by ADR-018):**

- **ASR:** tinyasr `en-fa` first (smallest bilingual, best published FA
  numbers); Nemotron is the challenger for conversational/noisy Persian.
- **TTS architecture fit:** tiny-ava (one bilingual ONNX engine) > Cilla Lite >
  Cilla Mini > Piper.
- **TTS Persian quality (published):** Chatterbox Farsi / Cilla Lite >
  Cilla Mini > tiny-ava > Piper.
- **TTS English:** Kokoro > tiny-ava > Piper.
- **License fit:** tiny-ava (CC BY 4.0) > Piper (MIT + voice) > Cilla /
  Chatterbox (non-commercial).

The likely outcome: **tiny-ava as the single engine if listening passes; else
Kokoro EN + Cilla Lite FA for a personal build, with tiny-ava/Piper as the
distributable fallback.** Test before committing.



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
- If **tiny-ava** wins, there is no routing: one bilingual engine handles both
  scripts and code-switching. This is the lean target.
- Otherwise: Persian script → Persian engine (Cilla/Piper); Latin script →
  English engine (Kokoro/Kokoros/Piper English). Mixed sentence uses the
  dominant script.
- The LLM is instructed to answer in the user's language, so most replies are
  single-language sentences.
- Voice profiles: Kokoro `af_heart`; tiny-ava Parisa/Mana/Maya; Cilla prompt
  voice; Piper `gyro`/`amir`. Choose after listening.

## Capture and playback

- 16 kHz mono int16 capture; `echoCancellation: true`,
  **noiseSuppression/autoGainControl OFF** (raw-ish audio is what ASR expects).
- Playback: 24 kHz (Kokoro, tiny-ava, Cilla) / 22.05 kHz (Piper) WAV → Blob
  URL.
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
- tiny-ava (bilingual EN+FA TTS): https://huggingface.co/mehdi-hf/tiny-ava
- tiny-ava code/demo: https://github.com/mallahyari/tiny-ava
- cilla-lite: https://huggingface.co/mehdi-hf/cilla-lite
- cilla-mini: https://huggingface.co/mehdi-hf/cilla-mini
- cilla (326M): https://huggingface.co/mehdi-hf/cilla
- chatterbox-farsi: https://huggingface.co/mehdi-hf/chatterbox-farsi
- nemotron-asr-streaming-farsi: https://huggingface.co/mehdi-hf/nemotron-asr-streaming-farsi
- Persian G2P tiny: https://huggingface.co/mehdi-hf/persian-g2p-tiny

## Model files and licenses

- tinyasr: `models/en-fa.tzf.gz` (SHA-256
  `026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411`),
  `models/silero_vad.onnx.gz` (SHA-256
  `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13`);
  optional `tinylid.bin.gz` (language ID) and `tinypar.tpar.gz` (paragraphs).
  GPL-3.0; keep the NOTICE/source offer.
- Kokoro: MLX/ONNX weights + `voices-v1.0.bin`; Apache-2.0.
- Piper: voice `.onnx` + `.json`; MIT runtime, per-voice license.
- tiny-ava v2: `onnx/tiny-ava-v2.onnx` 34.4 MB (SHA-256
  `ee49d4f51882cd7acbcd28ce7ace570e47897018d03db410b6b883bcc818bed2`),
  `onnx/tiny-ava-v2.json`, Persian G2P tiny (8.4 MB int8) + English lexicon;
  **CC BY 4.0**, code Apache-2.0; attribution required.
- Cilla Mini/Lite/Cilla: Pocket TTS safetensors + prompts; **CC BY-NC 4.0**
  (commercial license available); gated repos — accept terms before download.
- Nemotron ASR Farsi: 0.6B `.nemo` / Transformers weights; **OpenMDW 1.1**;
  derivative of `nvidia/nemotron-3.5-asr-streaming-0.6b`.
- Models are downloaded/cached, never committed.
