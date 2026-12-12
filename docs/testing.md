# Testing

Every change lands with green tests. Voice is tested with fakes first, real
engines in e2e; the day store is tested against in-memory SQLite; the agent is
tested with a fake ChatEngine and a table-driven intent router.

## Principles

1. Engines (`SttEngine`, `TtsEngine`, `ChatEngine`) are traits. Every test that
   does not say “real” uses fakes (`app/src-tauri/src/fakes.rs`).
2. The day store is tested directly with `AssistantStore::in_memory()`.
3. The intent router is a table: every phrase has an expected route/toolset.
4. Destructive actions are tested as state: no delete without a pending action
   + explicit yes.
5. Latency budgets from `docs/architecture.md` are asserted in e2e, not
   eyeballed.
6. No server/PWA/protocol test layers — those components were removed.

## Layers

| Layer | Tool | Scope |
|---|---|---|
| Unit (Rust) | `cargo test` | store CRUD, focus one-active rule, alarm fire/repeat, snapshot, intent table, confirmation, tool-arg validation, wav, splitter, command registry, fakes |
| Unit (frontend) | `bun test` | MobX entities: session, day, focus, tts, history |
| ASR bench | `bun e2e/asr-bench.mjs` (planned) | 20 EN + 20 FA mic clips → WER + p50/p95 ASR latency; tinyasr vs Parakeet |
| Voice e2e | `bun e2e/run.mjs 20 [--kokoro]` | real engines: WAV → ASR → LLM on sixpath → TTS → first audio; transcript + non-silent audio + median ≤ 2.5 s |
| Agent eval | `bun e2e/agent-eval.mjs` (planned) | 40 EN + 40 FA utterances; expected intent/tool/args; ≥ 90% |
| Manual | checklist | global hotkey, real mic, barge-in, bundled app, Wayland |

## Commands

```bash
cd app/src-tauri && cargo test
cd app && bun test
cd app && bun run build
bun e2e/asr-bench.mjs
bun e2e/run.mjs 20 --kokoro
bun e2e/agent-eval.mjs
```

Live agent tests are `#[ignore]` and need the `:18091` tunnel; they are not
part of the default suite.

## ASR gate (Stage 2)

- Same 40 clips for every engine; store transcripts + WAVs under
  `e2e/fixtures/voice/`.
- Engines: tinyasr `en-fa`, Parakeet TDT 1.1B (English baseline),
  `nemotron-asr-streaming-farsi` (Persian specialist), Whisper large-v3-turbo
  (accuracy ceiling/scorer).
- Report WER/CER separately for English and Persian, p50/p95 latency, model
  size, memory, streaming/partials, and license.
- **Go/no-go:** tinyasr English WER ≤ 10% and Persian ≤ 18% on the mic set;
  ASR p50 ≤ 400 ms. If English fails, keep Parakeet/tinyasr for English and
  route Persian to tinyasr/Nemotron. If Nemotron wins conversational Persian
  and still meets latency, use it as the Persian specialist.
- Results go in `e2e/results/voice-bakeoff.md`; the winner and losers are
  recorded in STATE + ADR-014.

## TTS bake-off

- Same 20 EN + 20 FA + 10 mixed sentences for every engine; generate WAVs and
  score with a strong ASR (Whisper large-v3 or Nemotron) + blind listening.
- Engines: **tiny-ava v2** (test first), Kokoro-82M, Piper `fa_IR`,
  cilla-mini, cilla-lite, cilla (if access), chatterbox-farsi (GPU ceiling),
  MMS-TTS-fas (baseline).
- Metrics: FA CER/WER, EN WER, naturalness 1–5, ezafe/name/number/code-switch
  checks, first-audio latency, RTF, model size, license, integration.
- **Decision:** if tiny-ava passes both language gates, use it as the single
  TTS engine and delete the Kokoro/Piper split. Otherwise Kokoro EN + best FA.
  If the best FA is non-commercial, use it for personal builds and keep
  tiny-ava/Piper as the distributable fallback.
- Results go in `e2e/results/voice-bakeoff.md`; winners/losers recorded in
  STATE + ADR-015/018.

## TTS checks

- English and Persian sentences each synthesize audible, intelligible audio.
- Script routing: Latin → English engine, Persian → Piper; 20 mixed replies.
- First-audio p50: Piper ≤ 700 ms; Kokoro ≤ 900 ms.
- Barge-in stops both engines; no orphaned sidecar after quit.

## Agent checks

- “What’s today?” uses the pre-fetched snapshot, no tool round, ≤ 2.0 s warm.
- Add/complete/update/delete task; add/update/delete event; remember/recall/
  forget; set/cancel alarm; start/status/end focus; log distraction.
- Delete without confirmation never writes; “yes” executes once; “no”
  cancels.
- Ambiguous request asks one clarifying question, no tool call.
- No web answer claims; no invented tasks.

## Manual checks

- [ ] Global hotkey works from another app (Mac; Linux X11; Wayland caveat).
- [ ] Bundled `.app`/Linux package grants the mic once.
- [ ] 10 real English + 10 real Persian utterances: sanity + latency.
- [ ] Barge-in silences within ~200 ms.
- [ ] LLM endpoint down: app opens, day panel works, voice says offline.
- [ ] Add a task by voice; it survives restart.
- [ ] Focus timer fires; no other autonomous speech.
