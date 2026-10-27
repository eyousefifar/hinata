#!/usr/bin/env python3
"""Kokoro TTS sidecar: 24 kHz PCM WAV out.

Two modes:
  --serve            long-running; one JSON line per request on stdin:
                       {"id": N, "text": "...", "out": "/path.wav"}
                     answers one line per request: {"id": N, "ok": true}
  (default)          one-shot: --text + --out
"""
import argparse, json, sys, time
from pathlib import Path

_HERE = str(Path(__file__).resolve().parent)

def make_kokoro(model, voices):
    from kokoro_onnx import Kokoro
    return Kokoro(model, voices)

def synth(kokoro, text, out, voice, speed):
    import soundfile as sf
    samples, sample_rate = kokoro.create(text, voice=voice, speed=speed, lang="en-us")
    sf.write(out, samples, sample_rate)
    return len(samples), sample_rate

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--text")
    ap.add_argument("--out")
    ap.add_argument("--voice", default="af_heart")
    ap.add_argument("--speed", type=float, default=1.0)
    ap.add_argument("--model", default=f"{_HERE}/kokoro-v1.0.int8.onnx")
    ap.add_argument("--voices", default=f"{_HERE}/voices.bin")
    ap.add_argument("--serve", action="store_true")
    args = ap.parse_args()

    t0 = time.time()
    kokoro = make_kokoro(args.model, args.voices)
    load_s = time.time() - t0

    if not args.serve:
        t1 = time.time()
        n, rate = synth(kokoro, args.text, args.out, args.voice, args.speed)
        print(f"load={load_s:.2f}s synth={time.time()-t1:.2f}s rate={rate} samples={n}", file=sys.stderr)
        return

    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        req = json.loads(line)
        try:
            t1 = time.time()
            synth(kokoro, req["text"], req["out"], args.voice, args.speed)
            print(json.dumps({"id": req["id"], "ok": True, "synth_s": round(time.time()-t1, 2)}), flush=True)
        except Exception as e:  # noqa: BLE001 - report to host, keep serving
            print(json.dumps({"id": req["id"], "ok": False, "error": str(e)}), flush=True)

if __name__ == "__main__":
    main()
