# ADR-006 — Model serving: pinned CUDA llama.cpp server + Empero Qwen3.8-9B distil; Ollama dropped

Date: 2026-10-24. Status: accepted. Supersedes the serving-runtime and
model picks in ADR-005 and ADR-003 (both deleted by ADR-013; this file is the
surviving model decision); user-directed.

> Update 2026-12-13 (ADR-013): the model server remains. `hinata-server`,
> LAN delivery, and `omp` are removed; the Mac talks to this endpoint through
> a loopback tunnel.

## Context

- User direction: run "the optimized llama" (llama.cpp server) on sixpath,
  not Ollama; chat model should be the Empero distil ("empero ai distil") or
  similar; drop tmux (not needed); no sudo required — sixpath is a
  user-controlled VM.
- sixpath already hosts a complete, tuned deployment at
  `~/Apps/empero-ai-qwen3.8`: pinned `ghcr.io/ggml-org/llama.cpp:server-cuda`
  image via Docker Compose (`restart: unless-stopped`, Docker enabled at
  boot ⇒ survives reboot with **no sudo**), model
  `models/Qwen3.8-9B-Q4_K_M.gguf` (Empero Qwen3.8-9B distil, 5.78 GB —
  inside the ≤ 6 GB hard cap), plus a tuned `.runtime.env` and tuner
  scripts.
- Ollama 0.30.10 also ran there (system install). Measured head-to-head for
  the voice role: llama.cpp server first token **0.03–0.05 s** warm (prompt
  cache) and **86–90 tok/s** on the distil, vs qwen3.5:4b 98.8 tok/s but
  with Ollama's model-load/queueing behavior and default thinking dumps.
  The distil separates reasoning into `reasoning_content` — chat text stays
  clean for TTS with no `think:false` flag needed.

## Decision

- **Model server:** the Compose stack in `~/Apps/empero-ai-qwen3.8`
  (pinned CUDA llama.cpp, `--jinja`, `--reasoning-format deepseek`,
  flash-attn, full GPU offload, Q8_0 KV, 16,384 ctx, parallel 1,
  `--cache-prompt`).
- **Host port: 8091** (`LLAMA_PORT` in `.runtime.env`) — 8080 was taken by
  an unrelated `companyos-envoy` container.
- **Chat + day-tool routing:** `qwen3.8-9b-distill-q4km` at
  `http://127.0.0.1:8091/v1` (OpenAI-compatible). TTS reads only
  `message.content`; reasoning is never spoken.
- **`omp`: removed** by ADR-013. The endpoint is still available if a coding
  agent ever returns, but it is not part of this app.
- **Ollama: not used.** Daemon stopped; its two pulled models (llama3.1:8b,
  qwen3.5:4b ≈ 8.8 GB blobs) remain in `~/.ollama/models` on disk and can
  be deleted to reclaim space. The system `ollama.service` stays disabled
  (inactive since before Stage 0).
- **tmux: dropped** from the plan entirely (user decision).

## Consequences

- VRAM ledger (measured): chat 5,844 MiB + Memory V1 embedding service
  (`~/Apps/empero-ai-qwen3-embedding-0.6b`, 932 MiB) ≈ 5,967 MiB used,
  ≥ 768 MiB kept free by the deployment's own policy. No Ollama models
  may be loaded concurrently — they would not fit.
- The server is loopback-only (`127.0.0.1:8091`); the Mac reaches it through
  the SSH tunnel `:18091`. There is no `hinata-server` process (ADR-013).
- Reasoning tokens consume the 8,192 default output budget; voice-path
  calls should cap `max_tokens` (≈ 300–500) and rely on
  `reasoning_format: deepseek` parsing server-side.
- Reboot resilience is delegated to Docker (`restart: unless-stopped`) —
  verify by rebooting sixpath and reconnecting the tunnel.
