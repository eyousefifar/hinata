# ADR-012: One turn pipeline, supervised sidecars, one error boundary

Date: 2026-10-27
Status: accepted
Supersedes: nothing (organizes what ADR-006/007/010 left implicit)

## Context

The 2026-10-27 architecture pass (see STATE.md) root-caused the recurring
bug classes rather than patching symptoms:

- **Fix-it-twice**: the two chat engines (`LlamaChatEngine`,
  `RigAgentEngine`) each carried their own retry loop, spoken-style prompt,
  and `enable_thinking` workaround, with different failure contracts (one
  returned `Err`, the other converted errors to `ChatEvent::Error` and
  returned `Ok`). The agent preamble also carried a literal
  `Today is {}.` placeholder to the model. Every fix historically landed in
  one engine first.
- **Locks across long waits**: `KokoroEngine` held its mutex across the
  entire synthesis (a hung sidecar froze every caller forever);
  `ServerStt` held its mutex across up to 15 s of cold start.
- **Silent failures**: commands did their own `map_err(to_string)` at every
  call site, `stt_partial` swallowed everything, the frontend dropped
  `chat` invoke rejections, and `/tmp/hinata-app.log` showed five real-mic
  recordings with zero chat turns and no way to tell where the pipeline
  died.
- **Frontend stall**: `playLoop` held `ttsStore.playing` for its whole life
  but exited on `drained` (which requires `!playing`) — after the last
  sentence the capsule stuck in "speaking", `when(drained)` never fired,
  and history never saved.

## Decisions

1. **`pipeline::run_turn` is the one turn skeleton.** Both engines
   delegate: log start, retry transport blips while nothing has been
   spoken (250 ms, 1 s), emit `ChatEvent::Error` *and* return `Err` on
   final failure, emit `Done` exactly once and never on barge-in.
2. **`prompt.rs` owns every model-facing word.** One spoken-style prompt,
   one `enable_thinking` policy, the date interpolated in one place.
3. **Sidecars are supervised, not mutex-guarded.** The kokoro child lives
   on an owner thread fed by a channel (locks guard only the O(µs) send;
   one synthesis at a time remains the GPU contract; callers get bounded
   waits). The parakeet server start runs outside the lock under a
   claim/ready/wait scheme; health is the real `GET /health` (the server
   binds only after the model loads, so 200 = ready).
4. **`AppError` is the single IPC boundary error.** Libraries speak
   `anyhow`; commands map failures through `AppError` exactly once — the
   log gets the full chain tagged by subsystem, the webview a clean
   message. Turn boundaries all log (stt final/partial, chat invoke,
   engine turn start).
5. **Module layout is the law's map**: `wav`/`http`/`stt`/`tts`/`chat`/
   `pipeline`/`prompt`/`agent/{mod,tools,text,filters}`/`assistant`/
   `commands`/`config`/`logging`, `lib.rs` wiring-only. The nine store
   tools collapse through `store_tool!`; the model-facing surface stays
   explicit per tool.
6. **Window level is normal** — `alwaysOnTop` was removed from
   tauri.conf.json; it was never an ADR'd decision. The capsule is a
   regular window; PTT (space/click) requires focus.
7. **playLoop exits on `settled`** (queues + synthesis empty, on-air
   element irrelevant); `drained` (settled && !playing) remains the turn
   commit signal. Regression-tested in `tts.entity.test.ts`.

## Consequences

- Fix-it-twice is structurally impossible for the turn contract; the
  pipeline tests (`pipeline::tests`) pin retry/no-retry-after-speech/
  barge-in semantics.
- A hung sidecar degrades the voice path to a bounded, logged error
  instead of an eternal freeze.
- The registry test walks every `.rs` file under `src/`, so the
  twice-shipped "command not registered" bug class stays dead no matter
  where commands live.
- Known trade-off: a kokoro sidecar that hangs mid-synthesis still wedges
  its owner thread; callers get their timeout error, and the next launch's
  sidecar sweep clears the process. Accepted — the alternative (full
  non-blocking pipe supervision) is not worth the complexity for a
  single-user app.
