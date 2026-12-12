# ADR-011 — Forced tool choice on routed turns + system prompt v2

Date: 2026-10-26. Status: accepted. Overrides the old ADR-007 routing rule
(ADR-007 was deleted by ADR-013). The tool set is now chosen per intent; see
ADR-017.

## Context

User-reported: "set an alarm" produced a spoken confirmation and nothing
saved. Evidence chain: history.json held the model's "Let me set an alarm…"
announcement; the assistant DB was never written; replaying the exact
request against the pinned llama-server (Qwen3.8-9B distil, thinking off as
the voice path requires) reproduced it — **5/5 runs returned `tool_calls:
null`** with the model narrating the action and inventing an item id
("alarm ID 1001"), while the same model emitted clean tool calls with a
minimal prompt (2/2). The old prompt's "otherwise answer directly" and
"say the item id when you create one" actively taught the failure.

## Decision

- **`tool_choice: Required` whenever the intent router attaches tools**
  (`wants_tools`). rig 0.45 supports it end to end on the llamacpp dialect
  (`AgentBuilder::tool_choice` → request spec → wire; `supports_tools`).
  Live-verified 2/2 with clean ISO-8601 arguments, then 3/3 through the
  engine (`live_tool_round::adds_task_via_tool`, task written to the
  store). Cost: keyword false-positives now force *some* tool call —
  usually a harmless list query.
- **System prompt v2**: tool-forward ("call the tool, then answer from its
  result — never claim an action worked without a tool result"); drops the
  id read-back line and the "answer directly" clause; keeps the spoken-reply
  rules. The plain-chat engine's prompt is aligned.
- **Streaming hardening for the forced path**: a `ThinkFilter` strips
  `<think>…</think>` blocks and stray think tags from content deltas (the
  distil leaked `</think>` into speech text), and consecutive duplicate
  sentences are emitted once (the distil occasionally loops and re-streams
  a sentence; each copy used to reach the TTS queue).
- **`fire_due_alarms` compares instants, not strings**: stored `fire_at`
  values carry arbitrary UTC offsets (the model wrote `Z` stamps), and a
  lexical compare fired hours off. Unparseable entries are skipped and
  logged. Regression test: `utc_stamped_alarms_fire_by_instant_not_lexical`.

## Consequences

- Tool turns now always emit a tool call; the model's pre-call narration
  ("I'll add that task for you") still streams and is spoken, which reads
  naturally.
- The old behavior can be restored per-turn by removing the single
  `.tool_choice(...)` call in `RigAgentEngine::stream`.
- The acceptance test (`cargo test --lib live_tool_round -- --ignored`)
  needs only the 18091 tunnel.
