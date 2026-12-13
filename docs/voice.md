# Voice — ASR and TTS

Chosen stack: **Whisper large-v3-turbo for speech in** (tinyasr CPU
fallback), **Kokoro for English out**, **Cilla Lite for Persian out**. All
runtime speech is local; only the LLM call leaves the machine.

**Telegram has no public ASR model.** Its in-app transcription is a closed
service. “TDT” in tinyasr means Token-and-Duration Transducer, not Telegram.

## ASR — Whisper large-v3-turbo (default)

- **Model:** Whisper `large-v3-turbo` via `faster-whisper`; multilingual
  English + Persian, MIT. CUDA `int8_float16` on the RTX 3080; automatic CPU
  `int8` fallback if CUDA fails.
- **Sidecar:** `app/sidecars/stt-whisper/transcribe_whisper.py`; warm Python
  process, JSON lines `{id,wav,langs,beam}` →
  `{ok,text,lang,ms}`. Resamples any WAV to 16 kHz.
- **App engine:** `WhisperEngine` spawns the venv Python + script once;
  partials/final share the path.
- **Language:** `HINATA_STT_LANG=en|fa|auto` (default auto). Whisper language
  ID handles auto; locked languages are passed through.
- **Beam:** `HINATA_STT_BEAM` (default 5).
- **Measured (RTX 3080, llama.cpp resident):** 2.9 s English **614 ms**,
  3.8 s Persian **283 ms**; app selftest (2.9 s TTS seed) **527 ms** warm.
  Model load ~3 s; VRAM ~1 GB.
- **Quality:** correctly heard “Kokoro” where tinyasr heard “Kakoro”;
  Persian transcript exact on the smoke clip.
- **Fallback:** `HINATA_STT=tinyasr` uses the 60M CPU model
  (`models/en-fa.tzf.gz` + `silero_vad.onnx.gz`; GPL-3.0). It is not
  Telegram either. It is smaller/slower-accuracy, useful if CUDA OOMs.

Parakeet and Nemotron are not part of the runtime. They remain possible
future accuracy experiments only with a new ADR.

### Size and specialization

Whisper `large-v3-turbo` is 809 M — ~78 % of that is the 32-layer encoder,
~8 % token embeddings. There is no good smaller multilingual substitute:
`whisper-small` (244 M) misses Persian badly, and its Persian fine-tunes sit
at 19–48 % WER. Shrinking options, the Theta weight-editing question, and the
recommendation (same-size bilingual fine-tune first, GGUF quant for VRAM,
encoder pruning only later) are in
[`docs/research/asr-size-en-fa.md`](research/asr-size-en-fa.md).

## TTS — Kokoro English + Cilla Lite Persian

### English — Kokoro-82M

- **macOS:** MLX bf16 sidecar (`app/sidecars/tts-mlx/`) — 287–628 ms/sentence,
  900 ms e2e measured.
- **Linux:** persistent **Kokoros** OpenAI server on `127.0.0.1:18093`
  (`koko openai`); the Rust `KokoroHttpEngine` starts it and POSTs one
  sentence per request. It needs `HINATA_KOKO_ENV` /
  `HINATA_KOKO_BIN` / `HINATA_KOKO_CWD` if the deployment is not at the default
  `~/Apps/hinata-voice/...`.
- **Fallback:** `HINATA_TTS_EN=say` on macOS.
- Kokoro is 82M, 24 kHz, Apache-2.0. It has **no Persian voice**.

### Persian — Cilla Lite

- **Model:** `mehdi-hf/cilla-lite` — 100M, 24 kHz, Persian, voice cloning
  from a short prompt, 1.88× realtime on one x86 thread.
- **Sidecar:** `app/sidecars/tts-cilla/speak_cilla.py`; warm Python process;
  same JSON-line protocol as Kokoro. It loads `model/config.yaml` + a voice
  prompt once and synthesizes one sentence per request.
- **Setup:** `bash app/sidecars/tts-cilla/setup.sh`; uses
  `~/hf_access_token` or `HINATA_HF_TOKEN_FILE`. The repo is gated. `model/`
  and `.venv/` are git-ignored.
- **License:** CC BY-NC 4.0 — free for personal/non-commercial use; a paid
  license is required for commercial distribution. Do not ship the weights.
- **Limitations:** Persian only; Latin words are dropped by its front-end.
  The LLM is instructed to answer in Persian script.
- **Measured:** the 2-sentence Persian smoke test produced 3.8 s of audio;
  first request pays the model load, then warm synthesis.

### Routing

`TtsRouter` picks per sentence by script: Persian/Arabic script → Cilla;
Latin → Kokoro. A few Latin technical terms inside a Persian sentence stay
with Cilla until they dominate. Both engines are warmed at startup.

## Capture and playback

- 16 kHz mono int16 capture; `echoCancellation: true`,
  **noiseSuppression/autoGainControl OFF**.
- Playback: 24 kHz WAV (Kokoro/Cilla) → Blob URL.
- Barge-in: stop synthesis, cancel the LLM stream, clear the queue; target
  ≤ 200 ms.
- No wake word; VAD only inside a user-invoked utterance.

## Configuration

| Env | Default | Meaning |
|---|---|---|
| `HINATA_STT` | `whisper` | `whisper` or `tinyasr` |
| `HINATA_WHISPER_SCRIPT` | `app/sidecars/stt-whisper/transcribe_whisper.py` | Whisper sidecar |
| `HINATA_WHISPER_MODEL` | `large-v3-turbo` | Whisper model |
| `HINATA_WHISPER_DEVICE` | `cuda` | `cuda` or `cpu` |
| `HINATA_WHISPER_COMPUTE` | `int8_float16` | CTranslate2 compute type |
| `HINATA_STT_BIN` | `app/sidecars/stt-tinyasr/target/release/tinyasr-sidecar` | tinyasr fallback |
| `HINATA_STT_MODEL` | `models/en-fa.tzf.gz` | tinyasr model |
| `HINATA_STT_VAD` | `models/silero_vad.onnx.gz` | tinyasr VAD |
| `HINATA_STT_LANG` | `auto` | `en`, `fa`, or `auto` |
| `HINATA_STT_BEAM` | `5` | 1 = greedy |
| `HINATA_TTS_EN` | OS default | `kokoro-mlx`, `kokoro-http`, `say` |
| `HINATA_KOKO_PORT` | `18093` | Kokoros server port |
| `HINATA_CILLA_SCRIPT` | `app/sidecars/tts-cilla/speak_cilla.py` | Cilla sidecar |
| `HINATA_CILLA_VOICE` | `prompts/voice1.wav` | Voice prompt (relative to `model/`) |
| `HINATA_HF_TOKEN_FILE` | `~/hf_access_token` | Gated model token |

## Model files and licenses

- Whisper large-v3-turbo: downloaded/cached by faster-whisper (~1.6 GB);
  MIT.
- tinyasr: `models/en-fa.tzf.gz` (SHA-256
  `026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411`),
  `models/silero_vad.onnx.gz` (SHA-256
  `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13`);
  GPL-3.0; fallback only.
- Kokoro: MLX/ONNX weights + `voices-v1.0.bin`; Apache-2.0.
- Cilla Lite: `model.safetensors` + `config.yaml` + tokenizer + voice prompts;
  CC BY-NC 4.0; gated.
- Models are downloaded/cached, never committed.

## Sources

- Whisper / faster-whisper: https://github.com/SYSTRAN/faster-whisper
- Whisper model: https://huggingface.co/openai/whisper-large-v3-turbo
- tinyasr: https://github.com/dkaraush/tinyasr
- Kokoro-82M: https://huggingface.co/hexgrad/Kokoro-82M
- Kokoros: https://github.com/lucasjinreal/Kokoros
- Cilla Lite: https://huggingface.co/mehdi-hf/cilla-lite
- Cilla Mini: https://huggingface.co/mehdi-hf/cilla-mini
- tiny-ava (future permissive fallback): https://huggingface.co/mehdi-hf/tiny-ava
