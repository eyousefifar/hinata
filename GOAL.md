# Hinata — Goal Anchor

> Read this first. If work drifts from this file, stop and fix the drift.
> Update STATE.md and TODO.md as you work.

## Mission

A private, local-first assistant for **my day and my data**.

I talk (or type); it keeps my tasks, events, memories, and alarms, and helps me
decide what to do next. Voice is the primary interface; **the data is the
product**.

- **Mac (M4)** — the app: voice in/out, the local SQLite day store, the UI.
- **sixpath** — the local llama.cpp model server (the only remote dependency).
- No cloud in the voice or data path.

This is not a general chatbot and not a coding agent. It is the thing that
knows what is on my plate and helps me get through it.

## What it does

1. “What’s on my plate today?” → tasks, events, and alarms for the day.
2. “Add a task…”, “remind me…”, “remember…”, “when is…?” → writes/reads the
   local day store.
3. Speaks the answer back; the same data is visible in the app.
4. Works offline for existing data; model calls fail cleanly when sixpath is
   down.

## Hard constraints (do not violate)

1. **Local-first data.** Tasks, events, memories, and alarms live in SQLite on
   the Mac. No cloud sync.
2. **8 GB VRAM on sixpath.** LLM weights at Q4 ≤ 6 GB, leaving room for KV
   cache.
3. **Mac 16 GB unified memory.** Voice sidecars together ≤ 3 GB.
4. **Latency budget:** ≤ 2.5 s median from end-of-speech to first spoken word.
   Streaming at every stage.
5. **Voice-first.** Push-to-talk is the v1 voice interaction; a text input is
   the required fallback before v1 ships.
6. **English now; Persian next.** The current Parakeet STT path is
   English-only — a known gap, not a done feature. See `docs/voice.md`.
7. **Small app.** Tauri + sidecars; no Electron, no server, no PWA.

## Success criteria (v1)

1. “What’s today?” by voice returns the correct task/event/alarm summary in
   ≤ 2.5 s median.
2. Add/complete a task, add an event, remember a fact, and set an alarm by
   voice; all survive restart.
3. The app shows a day view: tasks, events, alarms, memories.
4. sixpath down → the app still opens and shows local day data; the voice
   answer says it is offline.
5. Rust unit/integration, bun store tests, and the voice e2e pass.
6. Persian speech works end-to-end (second milestone).

## Non-goals (v1)

- iPhone PWA, `hinata-server`, LAN discovery, pairing, WSS.
- `omp` / coding-agent delegation.
- Wake word or hands-free listening (PTT only).
- Web search (removed in the lean pass; may return as an explicit tool).
- Multi-user, Android, Windows, cloud LLM in the voice path.
- Linux voice deployment.

## Current stage

See [STATE.md](STATE.md). The ladder lives in [TODO.md](TODO.md):
lean → day dashboard → day editing → daily brief → Persian voice → polish.
