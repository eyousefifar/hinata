#!/usr/bin/env python3
"""Warm Whisper sidecar (English + Persian).

JSON lines in:  {"id":1,"wav":"/tmp/a.wav","langs":"en,fa","beam":5}
JSON lines out: {"id":1,"ok":true,"text":"...","lang":"fa","ms":283}

Run:
  .venv/bin/python transcribe_whisper.py --serve --model large-v3-turbo
"""
import argparse
import json
import os
import sys
import time

import numpy as np
import soundfile as sf
from scipy.signal import resample_poly


def log(msg: str) -> None:
    print(msg, file=sys.stderr, flush=True)


def load_audio(path: str) -> np.ndarray:
    audio, sr = sf.read(path, dtype="float32", always_2d=False)
    if audio.ndim > 1:
        audio = audio.mean(axis=1)
    if sr != 16_000:
        audio = resample_poly(audio, 16_000, sr).astype(np.float32)
    return audio


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--serve", action="store_true", required=True)
    ap.add_argument("--model", default="large-v3-turbo")
    ap.add_argument("--device", default=os.environ.get("HINATA_WHISPER_DEVICE", "cuda"))
    ap.add_argument("--compute", default=os.environ.get("HINATA_WHISPER_COMPUTE", "int8_float16"))
    args = ap.parse_args()

    from faster_whisper import WhisperModel

    t0 = time.time()
    try:
        model = WhisperModel(args.model, device=args.device, compute_type=args.compute)
        log(f"whisper {args.model} on {args.device}/{args.compute} in {time.time()-t0:.1f}s")
    except Exception as e:
        log(f"whisper {args.device} failed ({e}); falling back to cpu/int8")
        model = WhisperModel(args.model, device="cpu", compute_type="int8")
        log(f"whisper {args.model} on cpu/int8 in {time.time()-t0:.1f}s")

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        req_id = None
        try:
            req = json.loads(line)
            req_id = req.get("id")
            audio = load_audio(str(req["wav"]))
            langs = str(req.get("langs", "en,fa")).lower()
            language = None if "auto" in langs or "," in langs or not langs else langs
            beam = int(req.get("beam", 5))
            t = time.time()
            segments, info = model.transcribe(
                audio,
                language=language,
                beam_size=max(1, beam),
                vad_filter=True,
                condition_on_previous_text=False,
            )
            text = " ".join(s.text.strip() for s in segments).strip()
            print(
                json.dumps(
                    {
                        "id": req_id,
                        "ok": True,
                        "text": text,
                        "lang": info.language,
                        "ms": round((time.time() - t) * 1000),
                    }
                ),
                flush=True,
            )
        except Exception as e:
            log(f"whisper request failed: {e}")
            print(json.dumps({"id": req_id, "ok": False, "error": str(e)}), flush=True)


if __name__ == "__main__":
    main()
