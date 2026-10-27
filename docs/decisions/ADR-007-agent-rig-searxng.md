# ADR-007 — Agent layer: rig-core driving llama.cpp, web search via SearXNG

Date: 2026-10-25. Status: accepted.

## Context

The local Empero distil needed tools (web search first) like omp has — but
inside the voice loop, where omp itself is disqualified (2.4 s startup,
~2k-token system prompt). Research covered: llama-server's built-in
`--tools` (file/shell only, unsandboxed — rejected), ready-made agent
products (Goose — would own the loop, taking streaming/latency control away),
and Rust agent libraries.

Verified live before deciding: the distil emits clean OpenAI `tool_calls`
through llama-server (`--jinja`, `enable_thinking:false`).

## Decision

- **rig 0.45** (facade crate; 3.79M downloads on rig-core, updated weekly)
  drives the loop: `AgentBuilder` + native `llamacpp` provider + multi-turn
  streaming. Embedded in `app/src-tauri/src/agent.rs` behind the existing
  `ChatEngine` trait — the voice pipeline keeps sentence-splitting for TTS,
  barge-in cancellation, and speak-only-final-answer.
- **Tools (v1)**: `web_search` (SearXNG, self-hosted Docker on sixpath
  :8888, keyless JSON), `fetch_page` (GET + tag-strip, 8 KB cap),
  `current_time`. MCP comes later via `rig-rmcp` when community tools are
  wanted — the trait boundary is rig's, so it is additive.
- **Guards**: `max_turns(4)`, `max_tokens(500)`, 10–12 s tool timeouts.
  Tool activity reaches the UI as chips (`tool_started`/`tool_result`
  events); it is never spoken.
- **Routing**: none — `tool_choice` is the model's call; ordinary chat
  answers directly with no added latency (verified: plain e2e unchanged).
- Engine selection: `HINATA_AGENT=0` falls back to the plain
  `LlamaChatEngine`; rig init failure also falls back (logged).

## Measured

- Agent turn with one search: **3.15 s total, first token 2.99 s**
  (live test `cargo test --lib live -- --ignored`): searched, read results,
  answered "The latest stable Rust version is 1.99.1." — outside the 2.5 s
  voice budget by design (agent turns are allowed to be slower; plain chat
  stays at ~1 s).
- Unit tests: html-to-text, sentence splitter, tool-spec uniqueness.
- Pitfalls hit and fixed: SearXNG returns `{"results": [...]}` not an
  array; rig's `completion::Completion` lives at `rig::operation::Completion`;
  the facade crate is `rig`, agents are in `rig-agent`.

## Consequences

- The Mac app's chat now runs through rig when the tunnels are up;
  `HINATA_SEARCH_URL` (default `http://127.0.0.1:18088`) must be tunnelled
  alongside the model server.
- rig is pre-1.0 with breaking changes — pin `rig = "0.45"` and re-read the
  changelog before bumps.
- The voice latency budget formally gains an "agent turns may exceed it"
  exception; the spoken first sentence target still applies to the final
  answer, not to tool turns.
