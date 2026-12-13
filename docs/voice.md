# Voice — ASR and TTS

Chosen stack: **tinyasr `en-fa` for speech in**, **Kokoro for English out**,
**Cilla Lite for Persian out**. All runtime speech is local; only the LLM call
leaves the machine.

## ASR — tinyasr `en-fa`

[dkaraush/tinyasr](https://github.com/dkaraush/tinyasr) is an independent
**GPL-3.0-or-later** project. It is **not Telegram**: the models are custom
Zipformer2/Zapformer **TDT** (Token-and-Duration Transducer) int4 `.tzf`
files, trained primarily on YODAS v3, with Silero VAD. “TDT” is not
“Telegram”.

- **Model:** `models/en-fa.tzf.gz` — 60M params, ~28.7 MiB gzip, ~46 MB
  loaded. VAD: `models/silero_vad.onnx.gz`. Batch per request (partials
  re-post the growing buffer); the model's VAD splits sentences internally.
- **Languages:** English + Persian in one model; language switching.
- **Sidecar:** `app/sidecars/stt-tinyasr/` — a warm Rust binary using the
  tinyasr API. It loads the model once and answers JSON lines:
  `{"id", "wav", "langs", "beam"}` → `{"ok","text","lang","ms"}`.
- **App engine:** `TinyAsrEngine` spawns it once; partials re-post the growing
  buffer, the final utterance is one request. Model + VAD are gunzipped by the
  sidecar.
- **Language:** `HINATA_STT_LANG=en|fa|auto` (default `auto` = `en,fa`).
  Lock one language for speed/accuracy; auto passes both and lets tinyasr pick.
  Locked language also fixes the “starts in the wrong language” integration
  bug.
- **Beam:** `HINATA_STT_BEAM` (default 4; 1 = greedy).
- **Measured on sixpath CPU** (short clips): English 50 ms, Persian 42 ms
  after model load. Model load is a one-time startup cost.
- **License:** GPL-3.0-or-later for the library and models. Fine for private
  use; distribution requires source/notice compliance.
- **Models:** downloaded on setup; never committed. SHA-256 in
  `docs/decisions/ADR-014-asr-tinyasr-en-fa.md`.

Parakeet, Whisper, and Nemotron are not part of the runtime. They remain
possible future accuracy upgrades only with a new ADR.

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
| `HINATA_STT_BIN` | `app/sidecars/stt-tinyasr/target/release/tinyasr-sidecar` | ASR sidecar |
| `HINATA_STT_MODEL` | `models/en-fa.tzf.gz` | ASR model |
| `HINATA_STT_VAD` | `models/silero_vad.onnx.gz` | VAD |
| `HINATA_STT_LANG` | `auto` | `en`, `fa`, or `auto` (en,fa) |
| `HINATA_STT_BEAM` | `4` | 1 = greedy |
| `HINATA_TTS_EN` | OS default | `kokoro-mlx`, `kokoro-http`, `say` |
| `HINATA_KOKO_PORT` | `18093` | Kokoros server port |
| `HINATA_CILLA_SCRIPT` | `app/sidecars/tts-cilla/speak_cilla.py` | Cilla sidecar |
| `HINATA_CILLA_VOICE` | `prompts/voice1.wav` | Voice prompt (relative to `model/`) |
| `HINATA_HF_TOKEN_FILE` | `~/hf_access_token` | Gated model token |

## Model files and licenses

- tinyasr: `models/en-fa.tzf.gz` (SHA-256
  `026ec5da9f9eede7619f2c18e1fe2766a389dd6368f998572d2edc7cb9e36411`),
  `models/silero_vad.onnx.gz` (SHA-256
  `4f4fd094f7d05a852d037c5c190c91fd2c0b87047f4f788da63ad7322e7fbc13`);
  GPL-3.0.
- Kokoro: MLX/ONNX weights + `voices-v1.0.bin`; Apache-2.0.
- Cilla Lite: `model.safetensors` + `config.yaml` + tokenizer + voice prompts;
  CC BY-NC 4.0; gated.
- Models are downloaded/cached, never committed.

## Sources

- tinyasr: https://github.com/dkaraush/tinyasr
- Kokoro-82M: https://huggingface.co/hexgrad/Kokoro-82M
- Kokoros: https://github.com/lucasjinreal/Kokoros
- Cilla Lite: https://huggingface.co/mehdi-hf/cilla-lite
- Cilla Mini: https://huggingface.co/mehdi-hf/cilla-mini
- tiny-ava (future permissive fallback): https://huggingface.co/mehdi-hf/tiny-ava
