# ADR-019 — Defer ASR model optimization; ship the app

Date: 2026-12-13. Status: **accepted** (user decision). Relates to ADR-014,
ADR-016.

## Context

ASR is working: Whisper `large-v3-turbo` at 614 ms English / 283 ms Persian
on the 3080, 527 ms in the app selftest, transcript quality materially better
than tinyasr. It costs 1618 MB of disk and 1042 MiB of VRAM.

The size question was researched in `docs/research/asr-size-en-fa.md`:

- ~78 % of the 809 M parameters are the 32-layer encoder, so decoder-side
  distillation (the Distil-Whisper trick) buys almost nothing.
- There is no good smaller multilingual Whisper. `whisper-small` (244 M)
  misses Persian on our own clips, and published Persian WER is 25.8 % for
  a small fine-tune versus 18.7 % for vanilla turbo.
- Theta (weight-space VAE) cannot reduce parameter count; it reconstructs
  the same tensor shapes and is lossy.
- The genuine levers are: runtime knobs (free), GGUF quantization
  (1618 → 536 MB, ~0.1 WER), vocabulary pruning (−8 %), encoder pruning
  (−39 %), and full distillation into a small student.

The honest cost of the small-model path on this hardware (RTX 3080 Laptop
8 GB, 16 cores, 31 GB RAM):

| Target | GPU wall-clock | Active work | Elapsed | Confidence |
|---|---|---|---|---|
| Runtime knobs + quant + bilingual fine-tune | ~20–28 h | 15–20 h | 3–5 days | high (strictly better) |
| Pruned ~450 M custom EN+FA model | ~55–70 h | 35–45 h | 3–4 weeks | 60–70 % (may lose to turbo) |

The app, meanwhile, is incomplete where it matters for daily use: no focus
sessions, no day dashboard, no global hotkey, no text input, and the release
build opens a black window. Those gaps are user-visible every day; a 1 GB
VRAM saving is not.

## Decision

1. **Do not start ASR model optimization now.** No pruning, no distillation,
   no custom training, no Theta experiments.
2. **Keep Whisper `large-v3-turbo` + tinyasr CPU fallback** as shipped
   (ADR-014).
3. **Spend the time on the app**: focus sessions and day tools, agent
   context/confirmation, global hotkey and day/focus UI, EN/FA e2e, and
   packaging (Stages 5–8).
4. **Cheap ASR work is still allowed** because it is hours, not weeks:
   `beam_size=1`, `hotwords` for names (Kokoro, Cilla, Hinata, focus/task
   words), a locked language when the UI knows it, and `without_timestamps`
   only if it stops hallucinations. These ride along with Stage 7's UI work.
5. **Record the eval set as Stage 8 work**, not model work: 200 real EN/FA
   utterances with references. It is required to judge any future model and
   costs ~90 minutes.

## Revisit triggers

Re-open the model question only when one of these is true:

- ASR VRAM blocks the LLM or TTS on an 8 GB card in normal use, not just
  during training.
- Real-utterance accuracy is the top user complaint *after* the eval set
  exists and the app is complete.
- A multilingual distilled Whisper appears that is genuinely good at
  Persian at ≤500 M.
- Training becomes free: a ≥24 GB GPU is available for a weekend.

If revisited, the order is already decided: (1) GGUF Q5_K_M for VRAM,
(2) bilingual EN+FA fine-tune of turbo at the same size, (3) encoder pruning
with recovery, (4) vocabulary pruning. Never Theta as a compressor.

## Consequences

- Accepted for now: 1618 MB disk, 1042 MiB VRAM, ~19 % Persian WER on generic
  benchmarks, and errors on casual Persian from the real mic.
- Mitigations that do not need training: hotwords, greedy decoding, VAD, and
  the tinyasr CPU fallback when VRAM is tight.
- The app gets the next few weeks of effort instead of the model. The voice
  path is good enough; the product around it is not.
- If a future model build happens, the bilingual fine-tune is the teacher and
  prerequisite anyway, so nothing here is wasted.
