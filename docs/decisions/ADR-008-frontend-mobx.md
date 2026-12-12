# ADR-008 — Frontend state: MobX entities per ball-monorepo law

Date: 2026-10-25. Status: accepted.

## Context

App.tsx held 7 useStates + 17 useRef in five entangled clusters (turn/session,
mirror-refs, TTS pipeline, media, timings) with a hand-rolled transaction
protocol (session snapshots threaded through every callback) and a 120 ms
polling interval where a condition wait belonged. The user's own
ball-monorepo codifies the cure: MobX 6 + mobx-react-lite, one entity class
per slice, usecases for I/O, chrome components props-only.

## Decision

- `mobx` + `mobx-react-lite` (currently MobX 7); `enforceActions: "always"`.
- `stores/session.entity.ts` (phase/sessionId/live-turn/timings),
  `stores/history.entity.ts` (turns + recent-8 context window),
  `stores/tts.entity.ts` (pending/ready/current/playing — the producer/
  consumer pipeline as state).
- `usecases/` own all invoke calls; `components/` are props-only; App.tsx is
  an ~80-line observer.
- Barge-in is `sessionStore.bumpSession()`; turn commit is one atomic action
  (`finalizeTurn` + history commit) — eliminates the doubled-render class.
- Bun unit tests instantiate fresh entities, never singletons.

## Consequences

- Mirror refs and callback threading are gone; async loops read stores live.
- `when(() => ttsStore.drained)` replaced the polling loop.
- rig 0.45 + `LlamaCppOptions::chat_template_kwarg("enable_thinking", false)`
  fixed empty agent answers discovered during this pass (reasoning consumed
  the whole token budget — the same failure previously fixed for the plain
  engine, now also covered in the agent path).
