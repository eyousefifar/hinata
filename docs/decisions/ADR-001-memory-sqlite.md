# ADR-001 — Memory: SQLite + sqlite-vec for v1

Date: 2026-10-24. Status: accepted.

## Context

The source doc proposed PostgreSQL + pgvector. Hinata is single-user,
single-box, always-on. The server already needs SQLite-grade persistence
(tasks, device registry, sessions).

## Decision

SQLite with `sqlite-vec` (vector extension) behind a `MemoryStore` trait.
Categories per source doc: profile, projects, decisions, tasks, history,
artifacts — structured columns + a vector column for semantic search.

## Why not Postgres (v1)

- One less service to run, back up, and secure on sixpath.
- Zero-config start; fits the "small app" goal.
- The trait keeps the swap cheap if scale ever demands pgvector/HNSW.

## Consequences

- Vector search at personal scale (thousands of rows) is instant.
- Backups = copy one file; add litestream later if paranoid.
- If pgvector is ever needed, only the `MemoryStore` impl changes.
