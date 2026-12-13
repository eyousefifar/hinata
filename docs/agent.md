# Agent and tools

The agent is a small, deterministic router plus a rig tool loop over the local
day store. It is **active**: it acts when invoked. It is **not proactive**: no
wake word, no background listening, no unsolicited advice. User-set alarms and
focus timers are the only things allowed to speak on their own.

## Model server

Pinned CUDA llama.cpp, Empero **Qwen3.8-9B distil Q4_K_M**, on `sixpath`
(loopback `:8091`; the Mac reaches it through `:18091`). A local llama.cpp is a
valid alternative for a Linux-only machine; the endpoint is configurable.

| Item | Measured |
|---|---|
| First token (warm) | **0.03–0.05 s** |
| Generation | **86–90 tok/s** |
| VRAM (chat + embedding) | ≈ 5,967 MiB of 8,192 |
| Model id | `qwen3.8-9b-distill-q4km` |

- `chat_template_kwargs {enable_thinking:false}` is required; otherwise the
  distil burns the budget on `reasoning_content`.
- Cap `max_tokens` (≈ 500) on the voice path.
- `HINATA_AGENT=0` falls back to plain streaming chat.

## Active vs proactive

| Allowed | Not allowed |
|---|---|
| Respond to hotkey/PTT | Wake word / always-on mic |
| Answer “what’s today?” on request | Automatic morning brief on launch |
| Start/end a focus session the user asked for | “You’ve been distracted” nudges on its own |
| Fire a user-set alarm/timer | Suggest tasks or interrupt with ideas |

A focus timer is an explicit user action; it may speak when it expires. That is
still user-scheduled, not proactive.

## Intent router (deterministic, no LLM)

The router runs in Rust before the model. It picks one route and one toolset;
false positives cost latency, so keep the rules narrow and table-tested.

| Route | Triggers (examples) | What the agent gets |
|---|---|---|
| `DayQuery` | “what’s today/next”, “my day”, “my plate”, “list tasks/events”, “what time” | Pre-fetched `day_snapshot` in the prompt; `current_time`; read tools only if a follow-up needs them |
| `DayWrite` | add/update/complete/delete task, add/update/delete event, remember/forget, set/cancel alarm | Write tools for that noun + forced tool choice |
| `Focus` | “start focus”, “25 minutes on X”, “I’m distracted”, “what am I working on”, “end focus” | Focus tools + active-session context |
| `Chat` | everything else | No tools; plain streaming reply |
| `Destructive` | delete/forget/cancel | `PendingAction`; confirm before executing |

- `DayQuery` deliberately **does not** use a tool round: the snapshot is cheap
  to fetch and puts the answer in one LLM pass.
- `DayWrite`/`Focus` force `tool_choice: Required` for the distil (ADR-011).
- The router is a Rust table of phrases/verbs; tests assert every phrase maps
  to the expected route.

## Tools (target surface)

All tools are typed, validated in Rust, and executed against the store on the
blocking pool. The model never gets raw SQL.

### Day

Implemented today: `current_time`, `add_task`, `list_tasks`, `complete_task`,
`add_event`, `list_events`, `remember`, `recall`, `set_alarm`, `list_alarms`.
The remaining rows are the Stage 6 surface (they need the intent router and
the confirmation protocol below).

| Tool | Args | Notes |
|---|---|---|
| `add_task` | title, notes?, due_at?, priority? | due_at validated |
| `update_task` | id, title?, notes?, due_at?, priority?, status? | id from a prior list |
| `complete_task` | id | marks done + completed_at |
| `delete_task` | id | destructive → confirmation |
| `list_tasks` | open_only? | read |
| `add_event` | title, starts_at, ends_at?, location? | starts_at validated |
| `update_event` | id, … | |
| `delete_event` | id | confirmation |
| `list_events` | day_offset?, days? | read |
| `remember` | fact | |
| `recall` | query | LIKE, newest first |
| `forget` | id | confirmation |
| `set_alarm` | fire_at, message, repeat? | |
| `list_alarms` | armed_only? | read |
| `cancel_alarm` | id | confirmation |
| `current_time` | — | local date/time |

### Focus

| Tool | Args | Notes |
|---|---|---|
| `start_focus` | label?, task_id?, planned_minutes? | one active session; default 25 min; an unknown task id is rejected |
| `focus_status` | — | label, elapsed/remaining, distractions |
| `log_distraction` | — | increments the count; no speech unless asked |
| `end_focus` | note?, complete_task? | optionally completes the linked task; summary: minutes + distractions |

Focus tools attach on their own: a focus utterance gets these four and none
of the day tools, so the schema stays small (ADR-017's router seed).

### Context, not a tool

`day_snapshot` is a store query used by:
- the UI day panel (`day_snapshot` IPC command);
- the `DayQuery` prompt context;
- the focus strip.

It returns open/overdue tasks, today's events, the next 3 alarms, the active
focus session, and the 5 most recent memories; `DaySnapshot::render()` is the
prompt/panel text. It is not exposed as a model tool by default; exposing it
invites a needless tool round.

## Confirmation protocol (destructive)

Rust owns the pending action. The model cannot self-confirm.

1. User: “delete the dentist task.”
2. Router: `Destructive`; model calls `delete_task {id}`.
3. Rust sees no pending confirmation → returns
   `needs_confirmation: "Delete “call dentist”?"` and stores `PendingAction`.
4. User: “yes” / “confirm” → Rust executes the stored action and returns the
   result. Anything else cancels.

The same pattern applies to `delete_event`, `cancel_alarm`, and `forget`.
Complete/update are not destructive.

## Prompt rules

- You are Hinata, a private, active assistant for the user’s day, tasks, and
  focus.
- Reply in the user’s language (English or Persian); one or two short spoken
  sentences; plain text; no markdown/lists/emoji.
- Day context is provided. Never invent tasks, events, or alarms.
- Writes go through tools; never claim an action without a tool result.
- Do not read ids back unless the user asks; use titles.
- No web access; say so if the answer needs current internet information.
- If the request is ambiguous, ask one short clarifying question instead of
  guessing.

The preamble carries: local date/time, selected language, active focus session
(if any), and the `day_snapshot` for `DayQuery`.

## Tool-call reliability

- Keep each route’s toolset to 3–6 tools; schemas cost prompt tokens and
  latency.
- Force tool choice on write/focus routes; the distil narrates instead of
  calling when left to itself (ADR-011).
- Validate every arg in Rust: dates, ids, ranges, empty strings.
- Return compact, speech-friendly results; errors are structured and
  apologize cleanly.
- Max 4 model turns; no nested agents.
- Log: route, toolset, tool calls/args/results, first-token and total ms.
- Eval set: 40 EN + 40 FA utterances with expected intent/tool/args; target
  ≥ 90% correct. Run after every prompt/tool change.

## Code layout (target)

```
src-tauri/src/
  store/        tasks.rs events.rs memories.rs alarms.rs focus.rs snapshot.rs
  agent/
    intent.rs   route + toolsets + tests
    mod.rs      rig loop, streaming, cancellation
    prompt.rs   every model-facing word
    tools/      day.rs focus.rs memory.rs
    confirm.rs  PendingAction
  stt/          trait + tinyasr sidecar
  tts/          trait, kokoro_mlx, kokoros, cilla, say, router
  chat/         client, sse, splitter
  commands.rs   IPC surface
  config.rs     endpoints, model paths, language/voice defaults
  lib.rs        wiring only
```

## Tests

- Store unit tests: CRUD, one active focus, alarm fire/repeat, snapshot.
- Router table tests: every phrase → expected route/toolset.
- Confirmation tests: no delete without pending + yes; cancel path.
- Fake `ChatEngine` that emits a tool call → the loop executes it.
- Live `add_task` (ignored by default; needs `:18091`).
- Tool-arg validation tests.
- EN/FA eval set (40 + 40) with a recorded pass rate.

## What is deliberately absent

- Shell/system control, coding agents, `omp` delegation.
- Web search and page fetch.
- Wake word, VAD-triggered capture, proactive suggestions.
- Cross-device sync, server, PWA, protocol.
