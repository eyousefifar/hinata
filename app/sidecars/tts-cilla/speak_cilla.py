#!/usr/bin/env python3
"""Warm JSON-line server for Cilla Lite (Persian TTS).

Protocol (one JSON object per line):
  {"id": 1, "text": "سلام", "out": "/tmp/out.wav"}
  -> {"id": 1, "ok": true}

Run:
  .venv/bin/python speak_cilla.py --serve --voice prompts/voice1.wav
"""

import argparse
import json
import os
import sys
from pathlib import Path

HERE = Path(__file__).resolve().parent
MODEL_DIR = Path(os.environ.get("HINATA_CILLA_MODEL_DIR", HERE / "model"))
sys.path.insert(0, str(MODEL_DIR))

# The gated repo needs a token for the first download. Keep it out of argv/logs.
if not os.environ.get("HF_TOKEN"):
    token_file = Path(os.environ.get("HINATA_HF_TOKEN_FILE", "~/hf_access_token")).expanduser()
    if token_file.is_file():
        os.environ["HF_TOKEN"] = token_file.read_text(encoding="utf-8").strip()


def log(msg: str) -> None:
    print(msg, file=sys.stderr, flush=True)


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serve", action="store_true", required=True)
    ap.add_argument("--voice", default="prompts/voice1.wav")
    ap.add_argument("--model-dir", default=str(MODEL_DIR))
    args = ap.parse_args()

    model_dir = Path(args.model_dir)
    config = model_dir / "config.yaml"
    voice = Path(args.voice)
    if not voice.is_absolute():
        voice = model_dir / voice
    if not config.is_file():
        raise SystemExit(f"missing {config}; run setup.sh first")
    if not voice.is_file():
        raise SystemExit(f"missing voice prompt {voice}")

    log(f"loading Cilla Lite: {model_dir}")
    import numpy as np
    import torch
    from pocket_tts import TTSModel
    from scipy.io import wavfile

    from speak_fa import speak

    torch.set_num_threads(max(1, min(8, os.cpu_count() or 4)))
    model = TTSModel.load_model(config=str(config), temp=0.3, eos_threshold=-2.0)
    state = model.get_state_for_audio_prompt(str(voice))
    log("cilla ready")

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        req_id = None
        try:
            req = json.loads(line)
            req_id = req.get("id")
            text = str(req.get("text", ""))
            out = str(req.get("out", ""))
            if not text.strip() or not out:
                raise ValueError("empty text/out")
            wav, sr = speak(model, state, text)
            wavfile.write(out, sr, (np.clip(wav, -1.0, 1.0) * 32767).astype(np.int16))
            print(json.dumps({"id": req_id, "ok": True}), flush=True)
        except Exception as e:  # report, keep the server alive
            log(f"cilla request failed: {e}")
            print(json.dumps({"id": req_id, "ok": False, "error": str(e)}), flush=True)


if __name__ == "__main__":
    main()
