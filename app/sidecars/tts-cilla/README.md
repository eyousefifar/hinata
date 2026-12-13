# Cilla Lite sidecar

Persian TTS for Hinata. Cilla Lite is **CC BY-NC 4.0** (personal use; a paid
license is required for commercial distribution). The model repo is gated.

## Setup

```bash
cd app/sidecars/tts-cilla
bash setup.sh          # uses ~/hf_access_token or HINATA_HF_TOKEN_FILE
```

It installs the `pocket-tts` fork + numpy/scipy/huggingface_hub and downloads
the code/config/tokenizer/prompts/weights into `model/` (git-ignored).

## Run

```bash
.venv/bin/python speak_cilla.py --serve --voice prompts/voice1.wav
```

The Rust app starts it automatically and sends one JSON line per sentence:

```json
{"id":1,"text":"سلام، حال شما چطور است؟","out":"/tmp/fa.wav"}
```

## Notes

- The model speaks Persian only; Latin words are dropped by its front-end.
  The LLM is instructed to answer in Persian script.
- Do not commit `model/` or `.venv/`.
