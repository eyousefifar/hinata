# ADR-003 — Chat LLM: Qwen3.5-9B Q4_K_M on sixpath's 8 GB RTX 3080

Date: 2026-10-24. Status: accepted.

## Context

Constraint: 8 GB VRAM, English-first, must do instruction following + tool
calls reliably, run via Ollama (already installed).

## Candidates (late-2026 research)

| Model | Q4 size | Verdict |
|---|---|---|
| **Qwen3.5-9B Q4_K_M** | ~5.5 GB | consensus winner for 8 GB; ~54–58 tok/s class on similar cards; marginally more reliable function calling than Llama |
| Llama 3.1 8B Instruct Q4_K_M | ~4.9 GB | lighter fallback, proven, weaker tool calling |
| Mistral 7B Q4 | ~4.4 GB | fine, but behind both above in 2026 evals |
| 12–14B class (Gemma 3 12B etc.) | ≥ 8 GB Q4 | no KV headroom on 8 GB — excluded |

Sources: atomic.chat 8GB guide; localllm.in 8GB VRAM post; TrueFoundry
vLLM benchmark (Qwen3-8B zero-error reliability); premai.io Qwen-vs-Llama
tool-calling comparison. Exact model tag to confirm at Stage 0 pull time.

## Decision

Qwen3.5-9B, Q4_K_M, ctx 8192, flash attention, full GPU offload. Fallback:
Llama 3.1 8B (one config line). Re-evaluate only if a clearly better ≤ 6 GB
English model appears.

## Consequences

- ~0.8–1.2 GB KV headroom → context ≤ 8k tokens; long transcripts must be
  summarized by the server, not stuffed raw.
- One Ollama instance serves both chat and omp's coding calls; OLLAMA_NUM_PARALLEL=1
  to protect VRAM — chat and coding tasks queue, which is acceptable for one user.
