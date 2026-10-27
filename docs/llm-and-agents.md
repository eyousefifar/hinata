# LLM and agents

## Model server — pinned CUDA llama.cpp (sixpath), Empero Qwen3.8-9B distil

Revised 2026-10-24 twice: ADR-005 (Qwen pick after size measurement), then
[ADR-006](decisions/ADR-006-llama-cpp-server-empero.md) (user-directed):
serve via llama.cpp CUDA, not Ollama; chat = Empero Qwen3.8-9B distil.
Deployment lives at `~/Apps/empero-ai-qwen3.8` (Docker Compose,
`restart: unless-stopped` — survives reboot without sudo).

Measured on the RTX 3080 8 GB (2026-10-24):

| Item | Measured |
|---|---|
| First token (warm, prompt-cached) | **0.03–0.05 s** |
| Generation | **86–90 tok/s** |
| VRAM: chat + Memory V1 embedding | ≈ 5,967 MiB of 8,192 MiB |
| Endpoint | `http://127.0.0.1:8091/v1` (loopback only) |
| Model ID | `qwen3.8-9b-distill-q4km` |

- Reasoning is returned separately in `message.reasoning_content`;
  `message.content` is clean for TTS — no `think:false` needed.
- Cap `max_tokens` (≈ 300–500) on voice-path calls: the distil reasons
  first and the default budget is 8,192.
- Port is 8091 because unrelated `companyos-envoy` owns 8080.
- Lifecycle: `bash ~/Apps/empero-ai-qwen3.8/scripts/service.sh
  {up|down|status|health|logs}`.
- Ollama is **not used** (daemon stopped; system service disabled; ~8.8 GB
  of pulled blobs remain in `~/.ollama/models`, safe to delete).

## oh-my-pi (`omp`) — coding + system access

Runs on sixpath. The server spawns it per task; it is never exposed raw.

- Install: `curl -fsSL https://omp.sh/install | sh` (installs to `~/.local/bin`;
  non-interactive shells need `export PATH=$HOME/.local/bin:$PATH`).
- Provider (v1): the local llama.cpp server — same endpoint as chat.
  GLM via Z.ai API stays a future secondary provider (ADR-005) pending a
  key. Working `~/.omp/agent/models.yml` (schema verified: models are
  **objects**, `api` is required at provider level):

```yaml
providers:
  llama-server:
    name: llama-server
    api: openai-completions
    baseUrl: http://127.0.0.1:8091/v1
    apiKey: optional-local
    models:
      - id: qwen3.8-9b-distill-q4km
        name: Qwen3.8 9B Distill (llama.cpp CUDA)
```

- Headless drive verified 2026-10-24 (`omp --mode rpc`, NDJSON stdio, v18.12.6):
  - Send `{"type":"prompt","message":"..."}` as one line, **keep stdin open**
    for the whole turn — omp exits when stdin closes mid-turn.
  - Run under `stdbuf -oL` when redirecting stdout to a file (full buffering
    otherwise hides events until exit).
  - Event order observed: `ready` → `available_commands_update` →
    `response`(ack) → `agent_start` → `turn_start` → `message_start` →
    `message_update`* (streamed deltas, coarse ~3/burst) → `message_end` →
    `turn_end` → … → `agent_end` → `prompt_result` → `session_settled`.
  - Measured over SSH from the Mac (llama3.1:8b via Ollama, then
    qwen3.8 distil via llama-server): ready 0.0 s, agent_start 0.20 s,
    first content delta **2.41 s** (Ollama) / **4.29 s** (distil — extra
    time is its reasoning phase before answer text), trivial prompt fully
    done 4.7–5.1 s. This is omp startup + ~2k-token system prompt (+ model
    reasoning) — **chat must never go through omp** (confirms the fast-path
    rule below); the raw server answers with first token in 0.05 s.
- Sessions: persist on disk; `--resume` continues a task across server
  restarts. Memory features (retain/recall) exist but hinata's own
  MemoryStore is the source of truth for cross-session facts.

## Agent coordinator rules (server side)

1. Chat-grade utterances → direct llama.cpp completion (fast path, no omp).
2. Work-grade requests ("continue X", "fix Y", anything mentioning a repo or
   file) → `task.create` → one `omp` process per task in the project dir.
3. Approvals: omp's permission prompt maps to `approval.request`. Default
   gate for write/delete/network ops; `approval: "auto"` only for explicit
   sandbox paths (e.g. `/tmp/hinata-sandbox`).
4. One omp per task, cwd = allowlisted project dir, no sudo in PATH.
5. Task events stream to all connected clients; state persists in SQLite so
   tasks outlive clients and server restarts.

## Model roles summary

| Role | Model | Where |
|---|---|---|
| Chat + task routing | qwen3.8-9b-distill-q4km (llama.cpp CUDA) | sixpath, loopback :8091 |
| Coding agent | omp → llama-server provider (local); GLM API later (ADR-005) | sixpath |
| STT | Parakeet TDT 0.6B v2 q8_0 (parakeet.cpp, Metal) | Mac |
| TTS | Kokoro-82M ONNX | Mac |
| Embeddings (Memory V1) | empero-ai-qwen3-embedding-0.6b | sixpath (shares GPU, ~932 MiB) |
| Cloud specialist | GLM via omp provider only, pending key — never the voice path | — |
