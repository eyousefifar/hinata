# Whisper sidecar

Primary ASR for Hinata: **Whisper large-v3-turbo** via `faster-whisper`,
English + Persian, warm JSON-line sidecar.

## Setup

```bash
cd app/sidecars/stt-whisper
bash setup.sh
```

First run downloads the model (~1.6 GB) from Hugging Face. CUDA uses
`int8_float16`; if that fails it falls back to CPU `int8`.

## Run

```bash
.venv/bin/python transcribe_whisper.py --serve --model large-v3-turbo
```

```json
{"id":1,"wav":"/tmp/a.wav","langs":"en,fa","beam":5}
{"id":1,"ok":true,"text":"...","lang":"fa","ms":283}
```

`langs` can be `en`, `fa`, or `en,fa`/`auto` (Whisper language ID). WAV may be
any sample rate; the sidecar resamples to 16 kHz.

## Measured (RTX 3080 Laptop, llama.cpp resident)

- English 2.9 s clip: **614 ms**
- Persian 3.8 s clip: **283 ms**
- Model load: ~3 s warm
- Correctly heard “Kokoro”; tinyasr heard “Kakoro”.
