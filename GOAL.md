# Hinata — Goal Anchor

> Read this first. If work drifts from this file, stop and fix the drift.
> Update STATE.md and TODO.md as you work.

## Mission

A private, **active** voice assistant for my day, my tasks, and my focus.

I invoke it (global hotkey or push-to-talk); it listens, acts, and answers. It
knows my tasks, events, alarms, and saved facts, helps me choose what to work
on, runs focus blocks, and keeps me organized. It does **not** listen in the
background, wake on a word, or interrupt me with unsolicited suggestions.

- **Mac (M4)** and **Linux** — the app: voice in/out, local SQLite day store,
  day/focus UI.
- **sixpath** — the local llama.cpp model server (or a local llama.cpp on the
  same machine; the endpoint is configurable).
- No cloud in the voice or data path.

It is not a general chatbot and not a coding agent. It is the thing that knows
what is on my plate and helps me get through it.

## What it does

1. “What’s on my plate today?” → tasks, events, alarms, active focus.
2. “Add a task…”, “remind me…”, “remember…”, “when is…?” → writes/reads the
   local day store.
3. “Start a 25-minute focus on X”, “I’m distracted”, “what next?” → focus
   session state, a short nudge, and a next-action recommendation.
4. Speaks the answer back; the same data is visible in the app.
5. Works offline for existing data; model calls fail cleanly when the LLM
   endpoint is down.

## Hard constraints (do not violate)

1. **Active, not proactive.** No wake word, no always-on mic, no unsolicited
   speech. User-invoked commands and user-set alarms/focus timers only.
2. **Local-first data.** Tasks, events, memories, alarms, and focus sessions
   live in SQLite on the machine. No cloud sync.
3. **Languages: English + Persian.** tinyasr `en-fa` for input; Kokoro
   English + Cilla Lite Persian for output. Treat both as measured features.
4. **Latency:** ≤ 2.5 s median from end-of-speech to first spoken word.
5. **8 GB VRAM on sixpath.** LLM weights at Q4 ≤ 6 GB. On a local Linux GPU,
   the same cap applies.
6. **Mac 16 GB unified memory.** Voice engines together ≤ 3 GB.
7. **Small app.** Tauri + a small number of sidecars; no Electron, no server,
   no PWA.

## Success criteria (v1)

1. Global hotkey (or PTT) → speak → answer in ≤ 2.5 s median, in English and
   Persian.
2. “What’s today?” returns the correct task/event/alarm/focus summary in one
   turn.
3. Add/complete/update a task, add an event, remember a fact, set an alarm,
   and start/end a focus session by voice; all survive restart.
4. The app shows a day view and a focus strip: tasks, events, alarms, current
   focus, remaining time, distraction count.
5. Destructive voice actions require an explicit confirmation.
6. No background listening; no autonomous speech; user-set timers still fire.
7. Rust unit/integration, bun store tests, and EN/FA voice e2e pass.

## Non-goals (v1)

- Wake word, hands-free listening, proactive coaching/notifications.
- Web search, coding agents, shell/system control, `omp`.
- iPhone PWA, `hinata-server`, LAN discovery/pairing/WSS.
- Multi-user, Android, Windows.
- Cloud LLM in the voice path.
- A single voice that switches mid-sentence between English and Persian;
  sentence-level language routing is enough.

## Current stage

See [STATE.md](STATE.md). The ladder lives in [TODO.md](TODO.md):
design → ASR/TTS settled (model sizing deferred, ADR-019) → focus
store/tools → agent context → global hotkey/day UI → e2e.
