#!/usr/bin/env python3
"""Kokoro-82M (bf16) on the M4 GPU via MLX. Same serve protocol as speak.py.

stdin line:  {"id": N, "text": "...", "out": "/path.wav"}
stdout line: {"id": N, "ok": true}
Warm synth ≈ 0.44 s for a 5.5 s sentence (24 kHz mono). Voice: af_heart.
"""
import argparse, json, sys, time
import numpy as np
import soundfile as sf

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--voice", default="af_heart")
    ap.add_argument("--speed", type=float, default=1.0)
    ap.add_argument("--model", default="mlx-community/Kokoro-82M-bf16")
    ap.add_argument("--out")
    ap.add_argument("--serve", action="store_true")
    args = ap.parse_args()

    from mlx_audio.tts.utils import load_model
    t0 = time.time()
    model = load_model(args.model)
    load_s = time.time() - t0

    def synth(text, out):
        # Write chunks as the model yields them — no full-audio concatenate
        # copy, half the peak memory. Same file format: PCM_16 WAV @ 24 kHz.
        for attempt in (1, 2, 3, 4):
            wrote = False
            with sf.SoundFile(out, "w", samplerate=24000, channels=1, subtype="PCM_16") as f:
                for res in model.generate(text=text, voice=args.voice, speed=args.speed,
                                          lang_code="a", verbose=False):
                    a = np.asarray(res.audio) if hasattr(res, "audio") else np.asarray(res)
                    f.write(a)
                    wrote = True
            if wrote:
                return
            time.sleep(1.0)  # mlx occasionally yields zero chunks while the GPU settles
        raise RuntimeError("empty synthesis after 4 attempts")

    if not args.serve:
        synth(args.text or "", args.out)
        return

    # One dummy request warms graph compile + voice fetch (~6-12 s one-time);
    # the Rust side fires this at app startup so real speech is fast.
    for line in sys.stdin:
        line = line.strip()
        if not line:
            continue
        req = json.loads(line)
        try:
            t1 = time.time()
            synth(req["text"], req["out"])
            print(json.dumps({"id": req["id"], "ok": True,
                              "synth_s": round(time.time() - t1, 2),
                              "load_s": round(load_s, 2)}), flush=True)
        except Exception as e:  # noqa: BLE001 - report to host, keep serving
            print(json.dumps({"id": req["id"], "ok": False, "error": str(e)}), flush=True)

if __name__ == "__main__":
    main()
