# Agent and model

The agent is a tool loop over the local day store. It is not a coding agent,
a multi-device coordinator, or a web-search assistant (ADR-013).

## Model server

Pinned CUDA llama.cpp on `sixpath`, Empero **Qwen3.8-9B distil Q4_K_M**.
Deployment lives at `~/Apps/empero-ai-qwen3.8` (Docker Compose,
`restart: unless-stopped`). The Mac reaches it over an SSH tunnel:
`127.0.0.1:18091` → `sixpath:8091`.

Measured on the RTX 3080 8 GB (2026-10-24):

| Item | Measured |
|---|---|
| First token (warm, prompt-cached) | **0.03–0.05 s** |
| Generation | **86–90 tok/s** |
| VRAM: chat + embedding | ≈ 5,967 MiB of 8,192 MiB |
| Endpoint | `http://127.0.0.1:8091/v1` (loopback only) |
| Model ID | `qwen3.8-9b-distill-q4km` |

- `chat_template_kwargs {enable_thinking:false}` is required; otherwise the
  distil burns the token budget on `reasoning_content` before answering.
  `reasoning_budget:0` and `/no_think` do **not** work on this deployment.
- Cap `max_tokens` (≈ 500) on the voice path.
- Lifecycle: `bash ~/Apps/empero-ai-qwen3.8/scripts/service.sh
  {up|down|status|health|logs}`.
- Ollama is not used.

## Agent loop

`app/src-tauri/src/agent/` uses **rig 0.45** to run a multi-turn tool loop
against the llama.cpp server. The stream is bridged into the voice pipeline:
text deltas feed the sentence splitter; tool calls surface as UI chips and
never as speech.

- **Intent router:** tool schemas cost ~350 prompt tokens (~800 ms first
  token on the 8 GB card), so tools attach only when the utterance plausibly
  needs them. Day/time words bias toward recall; false positives cost
  latency, false negatives cost a retry.
- **Forced tool choice:** on routed turns, `tool_choice: Required` (ADR-011).
  The distil otherwise narrates "I've set an alarm…" without calling the
  tool. Prompt v2 tells it to answer from the tool result and never read
  back ids.
- **One prompt source:** `prompt.rs` owns every model-facing word; both the
  agent and the plain chat engine share the spoken-style rules.
- **Fallback:** `HINATA_AGENT=0` (or a rig init failure) uses the plain
  streaming chat client.

## Day tools

All tools are typed, validated, and executed against `AssistantStore` on the
blocking pool. The model never gets raw SQL.

| Tool | Args | Effect |
|---|---|---|
| `add_task` | title, notes?, due_at?, priority? | Insert a task |
| `list_tasks` | open_only? (default true) | List tasks |
| `complete_task` | id | Mark done |
| `add_event` | title, starts_at, ends_at?, location? | Insert an event |
| `list_events` | day_offset?, days? | List events in a range |
| `remember` | fact | Save a lasting fact |
| `recall` | query | Fuzzy recall (LIKE, newest first) |
| `set_alarm` | fire_at, message, repeat? | Arm an alarm |
| `list_alarms` | armed_only? | List alarms |
| `current_time` | — | Local date/time |

Alarms are fired by a 20 s scheduler in the Tauri setup hook; due messages
are emitted as `assistant_due` and spoken proactively.

## Prompt rules

- Replies are spoken aloud: one or two short sentences, plain text, no
  markdown, no lists, no emoji.
- Tasks, events, alarms, and saved facts must go through their tools; never
  claim an action worked without a tool result.
- No web access in v1. If the answer needs current information, say so.
- The date is interpolated by `agent_preamble`; never leave `{}` placeholders
  in model-facing text.
- No web search in v1. If it returns, it comes back as an explicit tool with
  its own ADR.
