# Hinata — TODO

> Ordered ladder. Each task has acceptance criteria (AC) and doc refs.
> Mark done items with `[x]` and move status into STATE.md. Do not skip stages.

## Stages

- [x] **Stage 1 — lean day-assistant repo** (done 2026-12-13)
- [ ] **Stage 2 — day dashboard** (current)
- [ ] Stage 3 — day-data editing
- [ ] Stage 4 — daily brief
- [ ] Stage 5 — Persian voice
- [ ] Stage 6 — voice polish + packaging

---

## Stage 1 — lean day-assistant repo

- [x] Rewrite `GOAL.md` around the day/data assistant; drop the three-device
      network, PWA, protocol, server, and coding-agent scope.
- [x] Delete superseded docs: `docs/protocol.md`,
      `docs/devices/iphone-pwa.md`, `docs/llm-and-agents.md`,
      `docs/review-2026-10-25.md`; replace with `docs/agent.md`.
- [x] Delete superseded ADRs: 002 (LAN transport), 003 (Qwen3.5),
      005 (model lineup), 007 (rig + SearXNG). Record the supersession in
      ADR-013.
- [x] Remove the web-search module: `web_search`, `fetch_page`, SearXNG
      config, and `agent/text.rs`. Day tools + `current_time` remain.
- [x] Delete the retired `kokoro-onnx` sidecar (`app/sidecars/tts/`) and its
      engine branch; MLX Kokoro + `say` remain.
- [x] Rewrite `README.md`, `AGENTS.md`, `STATE.md`, `TODO.md`,
      `docs/architecture.md`, `docs/voice.md`, `docs/testing.md`.
      → AC met: `cargo test` green, `bun test` green, docs reference only
      files that exist.

## Stage 2 — day dashboard

- [ ] Add a read-only `day_snapshot` command (tasks due/open, today's events,
      armed alarms, recent memories) backed by `AssistantStore`.
- [ ] Add a "day" view to the app: one scannable list, grouped by
      task / event / alarm / memory; timings hidden by default.
- [ ] Toggle between the day view and the live conversation without losing
      state (or show the day panel above the flow on wide windows).
- [ ] Empty/loading/offline states: sixpath down still shows local day data.
      → AC: launch shows today's data; "add a task: buy milk" by voice shows
      the new task without restarting; no day data means a clean empty state.

## Stage 3 — day-data editing

- [ ] Commands: `task_update`, `task_delete`, `event_update`,
      `event_delete`, `alarm_cancel`, `memory_forget`.
- [ ] UI affordances for complete / edit / delete / cancel; confirm destructive
      actions.
- [ ] Agent tools mirror the same operations (no direct SQL from the UI).
      → AC: create → edit → complete → delete round-trips for tasks, events,
      alarms, and memories; restart preserves the result.

## Stage 4 — daily brief

- [ ] On first interaction of the day (or explicit "what's today?"), build a
      brief from the store: overdue tasks, today's events, next alarm, recent
      memories.
- [ ] Speak the brief in one or two sentences; never invent items that are
      not in the snapshot.
      → AC: a seeded day with 2 overdue tasks, 1 event, and 1 alarm produces a
      brief naming exactly those; empty day says nothing is scheduled.

## Stage 5 — Persian voice

- [ ] Choose the engine with a measured comparison: `tinyasr en-fa`
      (60M int4, ~29 MB, Persian WER 5.87/14.29 FLEURS/CV) vs Whisper
      large-v3-turbo (2.17 s STT — over the current budget).
- [ ] Add a language field to `SttEngine` / `stt_final`; route English and
      Persian; keep the model warm.
- [ ] Make the WER harness Unicode-safe and add 20 Persian mic utterances.
      → AC: 20/20 Persian utterances transcribed under the latency budget,
      with a recorded WER baseline in STATE.md.

## Stage 6 — voice polish + packaging

- [ ] `playLoop` timeout + `audio.play()` rejection handling (no stuck orb).
- [ ] Push-to-talk hold (or a documented decision to keep toggle).
- [ ] Barge-in ≤ 200 ms human check.
- [ ] Real-mic 10-utterance English check; record WER/latency.
- [ ] Text input fallback alongside the mic.
- [ ] Bundled `.app` relaunch, TCC mic grant, release size check.
