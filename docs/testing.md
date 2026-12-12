# Testing

Every change lands with green tests. The voice loop is tested with fakes
first, real engines in e2e; the day store is tested against in-memory SQLite.

## Principles

1. Engines (`SttEngine`, `TtsEngine`, `ChatEngine`) are traits. Every test
   that does not say "real" uses fakes (`app/src-tauri/src/fakes.rs`).
2. The day store is tested directly with `AssistantStore::in_memory()`.
3. Latency budgets from `docs/architecture.md` are asserted in e2e, not
   eyeballed.
4. No server/PWA/protocol test layers — those components were removed.

## Layers

| Layer | Tool | Scope |
|---|---|---|
| Unit (Rust) | `cargo test` | day store round-trips, alarm firing, prompt, wav, splitter, sidecar stubs, command registry, fakes |
| Unit (frontend) | `bun test` | MobX entities: session, history, TTS queue |
| E2E voice | `bun e2e/run.mjs 20 [--kokoro]` | real engines: synthetic WAV → parakeet → llama.cpp on sixpath → Kokoro → first audio; asserts transcript + non-silent audio + median ≤ 2.5 s over 20 runs |
| STT quality | `bun e2e/stt-bench.mjs` | model matrix on `say`-synthesized English clips; WER + latency |
| Manual | checklist | real mic, barge-in feel, bundled `.app` TCC |

## Commands

```bash
cd app/src-tauri && cargo test
cd app && bun test
cd app && bun run build
bun e2e/run.mjs 20 --kokoro
bun e2e/stt-bench.mjs
```

Live agent tests are `#[ignore]` and need the `:18091` tunnel; they are not
part of the default suite.

## Manual checks

- [ ] Bundled `.app` (not the dev binary) opens and grants the mic once.
- [ ] 10 real English utterances: transcript sanity + latency.
- [ ] Barge-in during a reply silences within ~200 ms.
- [ ] sixpath down: app opens, day data shows, chat fails cleanly.
- [ ] Add a task by voice; it survives restart.
- [ ] Persian: not yet applicable (English-only model).
