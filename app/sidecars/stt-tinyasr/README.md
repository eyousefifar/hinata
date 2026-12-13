# tinyasr sidecar

English + Persian speech-to-text for Hinata. tinyasr is **GPL-3.0-or-later**;
the models are GPL too. This sidecar pins upstream rev
`70ba462fabf7683f1da0252f8223a94396aca4f6`.

## Setup

```bash
cd app/sidecars/stt-tinyasr
bash setup.sh
```

Downloads `models/en-fa.tzf.gz` + `models/silero_vad.onnx.gz` into the repo
root `models/` (git-ignored) and builds
`target/release/tinyasr-sidecar`.

## Protocol

```json
{"id":1,"wav":"/tmp/utterance.wav","langs":"en,fa","beam":4}
{"id":1,"ok":true,"text":"...","lang":"fa","ms":50}
```

WAV must be 16 kHz mono PCM16. `langs` may be `en`, `fa`, or `en,fa`; `beam`
1 = greedy, 4 = default.

## Config

`HINATA_STT_BIN`, `HINATA_STT_MODEL`, `HINATA_STT_VAD`,
`HINATA_STT_LANG` (`en`/`fa`/`auto`), `HINATA_STT_BEAM`.
