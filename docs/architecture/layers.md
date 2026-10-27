# Hinata frontend architecture — law

Learned from ball-monorepo (entities/usecases/chrome) and gh CLI (thin entry,
internal modules). This file is binding; violations fail review.

## Layers

| Layer | Directory | May import | Must never |
|---|---|---|---|
| entry | `main.tsx` | mobx-config, App | contain logic |
| screen | `App.tsx` | stores, components | fetch, hold refs to media |
| components | `components/*.tsx` | props only | import stores, invoke, fetch |
| usecases | `usecases/*.ts` | stores, tauri invoke, core | import components |
| stores | `stores/*.entity.ts` | mobx only | do I/O, import invoke, import React |
| core | `core/*` | — | import stores or usecases |

## MobX law

- `configure({ enforceActions: "always" })` in `core/mobx-config.ts` — every
  mutation is an entity method or `runInAction` in a usecase.
- One entity class per slice (`*.entity.ts`), module singleton, no root store.
- Entities are pure data: no I/O, no navigation, no React. Every entity has
  `reset()`.
- Async is a status union, not booleans: `idle | recording | thinking |
  speaking` on the session; queue state on the TTS entity.
- Barge-in invalidation: monotonic `sessionId`; async loops snapshot it and
  stop when it moves. `when(() => ttsStore.drained)` replaces polling.

## Banned

- A root store object.
- `fetch`/`invoke` inside components or entities (usecases only).
- Store imports inside `components/` (props + callbacks only).
- `src/theme/` (tokens live in App.css custom properties).
- Mirror refs for observable state (`phaseRef`, `replyRef`…) — MobX reads are
  live; refs are only for non-observable resources (audio contexts, timers).

## Naming

- Stores: `<slice>.entity.ts`, class `<Slice>Entity`, singleton `<slice>Store`.
- Usecases: verb-first files (`start-recording.ts`, `send-turn.ts`), one
  exported function each.
- Components: presentational, PascalCase, suffixed by role when needed.
