# ADR-001 — Day data in local SQLite

Date: 2026-10-24. Status: accepted; scope narrowed by ADR-013 (2026-12-13).

## Context

The original draft proposed PostgreSQL + pgvector and a server-side
`MemoryStore` for a multi-device system. That system was never built. The app
is single-user and runs on one Mac; the data that matters is the day:
tasks, events, memories, alarms.

## Decision

- **SQLite** (`hinata.db`) on the Mac, through `AssistantStore` in
  `app/src-tauri/src/assistant.rs`.
- Tables: `tasks`, `events`, `memories`, `alarms`. RFC-3339 local timestamps.
- **No vectors, no sync, no server.** Recall is a LIKE query over saved
  facts; semantic search is not planned for v1.
- The model reaches the store only through typed rig tools; the UI uses
  commands over the same store.

## Why not Postgres / sqlite-vec (v1)

- One local file, zero services, trivial backup.
- Personal-scale data (thousands of rows) is instant without an index.
- If semantic recall is ever needed, it can be added behind the store
  without changing the tools.

## Consequences

- Backups = copy one file.
- Recall is literal/fuzzy, not semantic; a fact must share a word with the
  query to surface.
- No cross-device sync by design (ADR-013). The Mac is the only writer.
- If pgvector/embeddings return, they need a new ADR and a measured reason.
