# AGENTS.md

Working in this repo? Read these, in order, before touching anything:

1. `GOAL.md` — mission, hard constraints, success criteria, non-goals.
   If your planned change conflicts with this file, stop and reconcile.
2. `STATE.md` — current component status. Update it when you finish work.
3. `TODO.md` — the stage ladder. Work top-down; every task has acceptance
   criteria; do not mark done without meeting them.
4. Design decisions live in `docs/decisions/ADR-*.md`. Write a new ADR when
   you overrule one; never edit an accepted ADR silently.

Rules of the house:
- Latency budget (≤ 2.5 s median) and the 8 GB VRAM cap are hard limits.
- Engines are traits; tests use fakes unless the task says "real".
- Docs are kept in sync with code in the same change.
- sixpath is reachable: `ssh sixpath@192.168.254.13` (passwordless).
