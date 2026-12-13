# Testing

Every change lands with green tests. Voice is tested with fakes first, real
engines in smoke/e2e; the day store is tested against in-memory SQLite.

## Principles

1. Engines (`SttEngine`, `TtsEngine`, `ChatEngine`) are traits. Every test that
   does not say “real” uses fakes (`app/src-tauri/src/fakes.rs`).
2. The day store is tested directly with `AssistantStore::in_memory()`.
3. The intent router is a table: every phrase has an expected route/toolset.
4. Destructive actions are state: no delete without a pending action + yes.
5. No server/PWA/protocol test layers — those components were removed.

## Layers

| Layer | Tool | Scope |
|---|---|---|
| Unit (Rust) | `cargo test` | TTS sidecar/router, STT sidecar stub, day store, alarms, prompt, wav, splitter, command registry, fakes |
| Unit (frontend) | `bun test` | MobX entities: session, history, tts |
| Voice smoke | real sidecars | Whisper on English/Persian WAVs; Cilla Persian WAV; Kokoros English HTTP |
| Voice e2e | `bun e2e/run.mjs 20 [--kokoro]` | synthetic WAV → Whisper → LLM on sixpath → TTS → first audio; median ≤ 2.5 s |
| Agent eval (planned) | `bun e2e/agent-eval.mjs` | 40 EN + 40 FA utterances; expected intent/tool/args; ≥ 90% |

## Commands

```bash
cd app/src-tauri && cargo test
cd app && bun test
cd app && bun run build
HINATA_SELFTEST=1 HINATA_CHAT_URL=http://127.0.0.1:8092/v1 \
  GDK_BACKEND=x11 WEBKIT_DISABLE_DMABUF_RENDERER=1 \
  bun tauri dev
bun e2e/run.mjs 20 --kokoro
```

Live agent tests are `#[ignore]` and need the `:18091` tunnel; they are not
part of the default suite.

## Real voice smoke

```bash
# ASR — Whisper (any sample rate; resampled)
printf '{"id":1,"wav":"/tmp/en.wav","langs":"en","beam":5}\n' | \
  app/sidecars/stt-whisper/.venv/bin/python \
  app/sidecars/stt-whisper/transcribe_whisper.py --serve --model large-v3-turbo

# tinyasr fallback
printf '{"id":1,"wav":"/tmp/en.wav","langs":"en","beam":4}\n' | \
  app/sidecars/stt-tinyasr/target/release/tinyasr-sidecar \
  --model models/en-fa.tzf.gz --vad models/silero_vad.onnx.gz

# Cilla
cd app/sidecars/tts-cilla
printf '{"id":1,"text":"سلام، این یک آزمایش است.","out":"/tmp/fa.wav"}\n' | \
  .venv/bin/python speak_cilla.py --serve --voice prompts/voice1.wav

# Kokoros (Linux)
# . ~/Apps/hinata-voice/koko-env.sh && koko openai --ip 127.0.0.1 --port 18093
# curl -X POST .../v1/audio/speech -d '{"input":"Hello","voice":"af_heart"}'
```

## Manual checks

- [ ] Global hotkey works from another app (Mac; Linux X11; Wayland caveat).
- [ ] Bundled `.app`/Linux package grants the mic once.
- [ ] 10 real English + 10 real Persian utterances: sanity + latency.
- [ ] Barge-in silences within ~200 ms.
- [ ] LLM endpoint down: app opens, day panel works, voice says offline.
- [ ] Add a task by voice; it survives restart.
- [ ] Focus timer fires; no other autonomous speech.
