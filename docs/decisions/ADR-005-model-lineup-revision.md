# ADR-005 — Model lineup revision: qwen3.5:4b chat, GLM (cloud) for omp, llama3.1:8b local fallback

Date: 2026-10-24. Status: accepted. Overrules the primary in
[ADR-003](ADR-003-llm-qwen35-9b.md) via its own fallback clause; ADR-003 is
left untouched.

## Context

Stage 0 pull-time measurement (2026-10-24) contradicted ADR-003's assumed
sizes:

- `qwen3.5:9b-q4_K_M` is **6.6 GB** on Ollama (not ~5.5 GB). GOAL.md hard
  constraint 1 caps Q4 weights at ≤ 6 GB to leave KV headroom on the 8 GB
  card; 6.6 GB + KV + CUDA overhead does not fit. Rejected.
- User direction (2026-10-24): chat should use the newest Qwen that fits;
  `omp` (coding / system access) should run with GLM.
- GLM-5.x is cloud-only on Ollama (756B class). The only local GLM that fits
  is `glm4:9b` (2024 gen, weaker agentic coding than a 2026 8B class model).
  GOAL non-goals permit cloud strictly as the optional `omp` provider — and
  omp tasks are background work outside the voice path, so ADR-002's
  LAN-only voice path is untouched.

## Decision

| Role | Model | Where | Measured |
|---|---|---|---|
| Chat + routing | **qwen3.5:4b** Q4 (~3.9 GB) | sixpath Ollama | 98.8 tok/s warm, 3.1 GB VRAM resident |
| omp (coding/system) primary | **GLM via Z.ai API** (glm-5.3-flash class) | cloud, omp provider only | pending API key from user |
| omp offline fallback | **llama3.1:8b-instruct-q4_K_M** (~4.9 GB) | sixpath Ollama | 76.6 tok/s warm |
| STT | Parakeet TDT 0.6B v2 q8_0 (0.9 GB) | Mac, parakeet.cpp + Metal | 3.6 s utterance → 0.29 s wall incl. load |

- One 8 GB card serves one model at a time; chat is latency-critical so it
  stays resident, omp loads on task start and must be released after idle
  (`keep_alive=0` for task models) — swap cost measured in Stage 2.
- `think` disabled for chat calls (qwen3.5 defaults to thinking; measured
  215-token think blocks otherwise — fatal for the 2.5 s budget).
- If Zhipu ships a ≤ 6 GB Q4 GLM/Qwen 8–9B with strong agentic coding,
  re-evaluate; chat/omp might then share one resident local model.

## Consequences

- GLM via API needs a user-supplied key; until then omp runs on
  llama3.1:8b locally (works today, weaker coding).
- Chat and omp models swap VRAM: a task start may evict the chat model
  (~seconds); server must pre-warm before expecting sub-2.5 s chat.
- KV headroom is now generous: ≤ 3.9 GB weights leaves ~3.5 GB for KV —
  context can exceed ADR-003's 8k if needed (verify empirically in Stage 2).
