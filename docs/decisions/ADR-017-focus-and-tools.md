# ADR-017 — Focus sessions, intent routing, and a safe tool surface

Date: 2026-12-13. Status: accepted (design).

## Context

The current agent attaches nine day tools to any utterance that matches a
keyword list and forces `tool_choice: Required` (ADR-011). That fixed the
distil’s “narrate instead of call” bug, but it has limits:

- A day query costs an extra tool round; “what’s today?” should be one pass.
- Every routed turn carries a broad tool surface; schemas cost tokens and
  latency.
- There is no focus state, no task edit/delete, and no confirmation for
  destructive actions.
- “Active, not proactive” needs explicit focus sessions, not background
  suggestions.

## Decision

1. **Add `focus_sessions`:** one active session at a time; optional task link;
   planned minutes; status; distraction count; note. Start/status/distraction/
   end operations live in the store and are exposed as focus tools and UI
   commands.
2. **Add a day snapshot query** (open/overdue tasks, today’s events, next
   alarms, active focus, recent memories). The UI and the agent both use it.
3. **Intent router before the model.** Deterministic routes: `DayQuery`,
   `DayWrite`, `Focus`, `Chat`, `Destructive`. Each route selects a small
   toolset (3–6 tools) and whether to force tool choice.
4. **DayQuery pre-fetches the snapshot into the prompt**, no tool round. This
   keeps “what’s today?” under ~2 s and avoids a needless model/tool loop.
5. **DayWrite/Focus force `tool_choice: Required`** for the relevant tools
   (ADR-011 remains the reason).
6. **Destructive actions use a Rust-owned `PendingAction`.** The first call
   returns “confirm delete …”; only an explicit yes on the next user turn
   executes. The model cannot self-confirm.
7. **Tool args are validated in Rust** (dates, ids, ranges, non-empty). The
   model never gets raw SQL, shell, or web.
8. **Eval set**: 40 English + 40 Persian utterances with expected
   intent/tool/args; target ≥ 90% correct. Log route, toolset, calls, latency.

## Tool surface

- Day: add/update/complete/delete task; add/update/delete/list event;
  remember/recall/forget; set/list/cancel alarm; current_time.
- Focus: start/status/log_distraction/end.
- `day_snapshot` is a query, not a model tool; inject it for `DayQuery`.

## Consequences

- More store methods and UI commands, but a much smaller per-turn tool surface.
- Confirmation is stateful; tests must cover “no without pending”, “yes
  executes once”, and “anything else cancels”.
- The intent router is table-driven; a miss is a fast follow-up fix, not a
  prompt regression.
- Focus sessions make the assistant useful for actual work without making it
  proactive.
