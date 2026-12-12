# ADR-009 — Local day-management store + proactive alarms

Date: 2026-10-25. Status: accepted. Wake word section reverted the same day.
Condensed 2026-12-13 (ADR-013): the Stage 2 sync/embeddings plan is cancelled;
the store is device-local by design.

## Wake word (reverted)

Three architectures failed to capture live speech: a cpal input stream built
but its callback never fired; the webview-mic path fed a streaming child that
produced zero output lines in-app; gate variants from measured mishearings
("canada" phrase-initial, "henida" mid-sentence) did not fix it. The module,
commands, UI, and models were removed.

- **Do not retry** without a server-side streaming partials endpoint.
- Push-to-talk stays the v1 interaction.

## Day management

- **Device-local SQLite** (`assistant.rs`, rusqlite bundled) — works offline,
  private; no sync (ADR-013). Tables: tasks, events, memories, alarms; focus
  sessions are added by ADR-017.
- **Nine rig tools** over the store: add/list/complete tasks, add/list
  events, remember/recall, set/list alarms. Recall is LIKE+fuzzy; no
  semantic embeddings.
- The agent preamble carries the current local date so "tomorrow at 3"
  resolves.
- Intent-router keywords cover task/todo/reminder/calendar/agenda/alarm.

## Proactive voice

A 20 s scheduler thread fires due alarms (repeats reschedule past
occurrences) and emits `assistant_due`; the frontend speaks through the
normal TTS pipeline. Alarms fire while the app runs; missed ones surface as
overdue in list output. Verified live (inserted alarm → fired in one tick).

## Consequences

- All assistant data is device-local by design.
- The model must use tools for writes; a spoken "I set it" without a tool
  result is a bug (ADR-011).
- No wake word, no hands-free listening, no cross-device sync.
