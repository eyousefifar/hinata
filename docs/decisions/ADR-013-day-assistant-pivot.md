# ADR-013 — Lean day/data assistant: local DB, Mac + Linux

Date: 2026-12-13. Status: accepted (user decision).

> Update 2026-12-13 (design pass): the target is now an **active** focus/day
> assistant on Mac + Linux. See ADR-014 (tinyasr EN+FA), ADR-015
> (Kokoro English + Cilla Lite Persian), ADR-016 (no wake word / no proactive
> speech), ADR-017 (focus sessions + intent/tool surface), ADR-018 (voice
> bake-off). ADR-004, ADR-010, and ADR-012 were deleted; their surviving rules
> are in `docs/architecture.md`.

## Context

The original goal was a three-device personal AI network: an iPhone PWA, a
`hinata-server` on sixpath, LAN discovery/pairing/WSS, an `omp` coding agent,
and a voice loop on the Mac. Only the Mac voice loop and the local day store
were built. The user's actual need is narrower: **an assistant to their data
that helps with their day and tasks.**

The wider vision produced docs and ADRs for stages that never started, plus a
web-search/SearXNG dependency that is not part of "my data". The repo should
be as small as the working product.

## Decision

1. **Keep the voice-first Mac app.** STT, TTS, the turn pipeline, the SQLite
   day store, the rig agent, and the day tools stay.
2. **Keep the local day store as the product.** Tasks, events, memories, and
   alarms are the data; the model reads/writes them through tools.
3. **Keep sixpath only as the llama.cpp model endpoint.** No server process,
   no PWA, no discovery/pairing/WSS, no `omp`, no coding-agent delegation.
4. **Remove web search.** Delete `web_search`, `fetch_page`, the SearXNG
   config/endpoint, and the HTML-to-text helper. Day tools + `current_time`
   remain. Web search can return later as an explicit tool with a new ADR.
5. **Delete the retired `kokoro-onnx` sidecar** and its engine branch. Keep
   MLX Kokoro + the `say` fallback.
6. **Delete superseded docs/ADRs outright.** Git history is the archive. No
   `docs/archive/` tree.
7. **Voice-first, text fallback.** PTT stays; a text input is a later task,
   not a scope change.

## Deleted by this ADR

| Path | Why |
|---|---|
| `docs/protocol.md` | Discovery/pairing/WSS — never started, out of scope |
| `docs/devices/iphone-pwa.md` | iPhone PWA — never started, out of scope |
| `docs/llm-and-agents.md` | Replaced by `docs/agent.md` (no server/omp) |
| `docs/review-2026-10-25.md` | Historical review; decisions live in the ADRs |
| `docs/decisions/ADR-002-transport-mkcert-lan.md` | LAN transport for the PWA/server, removed |
| `docs/decisions/ADR-003-llm-qwen35-9b.md` | Superseded by ADR-006 |
| `docs/decisions/ADR-005-model-lineup-revision.md` | Superseded by ADR-006 |
| `docs/decisions/ADR-007-agent-rig-searxng.md` | Web search removed; rig usage moved to `docs/agent.md` |
| `docs/decisions/ADR-004-stt-parakeet-cpp.md` | Superseded by ADR-014 (tinyasr EN+FA) |
| `docs/decisions/ADR-010-sidecars-not-embedded.md` | Sidecar rules moved to `docs/architecture.md` |
| `docs/decisions/ADR-012-turn-pipeline-supervised-sidecars.md` | Turn-pipeline rules moved to `docs/architecture.md` |
| `app/sidecars/tts/` | Retired Kokoro ONNX CPU path (2872 ms, over budget) |
| `app/src-tauri/src/agent/text.rs` | Only used by `fetch_page` |
| `web_search` / `fetch_page` tools | Not "my data"; remove the SearXNG dependency |

## Remaining architecture

`GOAL.md`, `STATE.md`, `TODO.md`, `docs/architecture.md`,
`docs/architecture/layers.md`, `docs/agent.md`, `docs/voice.md`,
`docs/testing.md`, and ADRs 001, 006, 008, 009, 011, 013, 014, 015, 016, 017, 018.

## Consequences

- Fewer moving parts: one app, one local DB, one model endpoint.
- The day view and text input are now the obvious next work; the old stage
  ladder (server → protocol → PWA → hardening) is gone.
- English and Persian voice paths work; the stack is tinyasr + Kokoro +
  Cilla Lite (ADR-014/015).
- Web-search questions will now get a plain "I can't search" answer instead of
  a tool call. Add search back only with a measured reason.
- GPL note if tinyasr is later chosen for Persian: its models and library are
  GPL-3.0-or-later. This repo is personal/private; distribution changes the
  obligation.
