# AGENTS.md

Working in this repo? Read these, in order, before touching anything:

1. `GOAL.md` — mission, hard constraints, success criteria, non-goals.
   If your planned change conflicts with this file, stop and reconcile.
2. `STATE.md` — current component status. Update it when you finish work.
3. `TODO.md` — the stage ladder. Work top-down; every task has acceptance
   criteria; do not mark done without meeting them.
4. `docs/decisions/ADR-013-day-assistant-pivot.md`,
   `ADR-014-asr-whisper.md`, `ADR-015-tts-kokoro-cilla.md`,
   `ADR-016-active-assistant.md`, `ADR-017-focus-and-tools.md`,
   `ADR-018-voice-bakeoff.md`, `ADR-019-defer-asr-optimization.md`.
5. `docs/architecture.md`, `docs/agent.md`, `docs/voice.md`,
   `docs/testing.md`, `docs/architecture/layers.md`.

Rules of the house:
- Latency budget (≤ 2.5 s median) and the 8 GB VRAM cap are hard limits.
- **Active, not proactive:** no wake word, no always-on mic, no unsolicited
  speech. User-set alarms/focus timers only.
- Day data is local SQLite; no cloud sync. Do not add a server/PWA/protocol
  back without a new ADR.
- Engines are traits; tests use fakes unless the task says "real".
- Docs are kept in sync with code in the same change. Delete stale docs rather
  than leaving them to rot.
- sixpath is reachable: `ssh sixpath@192.168.254.13` (passwordless).

Current non-goals: iPhone PWA, `hinata-server`, LAN discovery/pairing/WSS,
`omp`/coding-agent delegation, wake word, web search, shell/system control,
Windows, cloud LLM in the voice path.
