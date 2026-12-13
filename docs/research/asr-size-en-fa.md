# Can Whisper be made smaller for English + Persian only?

Research note, 2026-12-13. Question: Whisper `large-v3-turbo` works but
is big. Is there a smaller model that still handles only EN + FA — and can
[Theta](https://weightspacelabs.ai/theta/) get us there by editing weights?

**Short answer:** Theta cannot shrink a model, and there is no smaller
off-the-shelf Whisper that is good at both languages. There are four real
levers, and only one of them (quantized GGUF) is cheap. For this app the
best move is *not* a smaller model — it is a same-size bilingual fine-tune.

---

## 1. What "large" actually costs here

Measured on sixpath (RTX 3080 8 GB, llama.cpp resident):

| Cost | Value |
|---|---|
| Checkpoint on disk (`model.bin`, fp16) | **1618 MB** |
| VRAM loaded (`int8_float16`) | **1042 MiB** |
| Model load | ~2.6 s CPU / ~3 s GPU |
| Short-clip latency (GPU) | 614 ms EN (2.9 s clip), 283 ms FA (3.8 s) |
| App selftest STT | 527 ms |

Whisper always pads input to a 30 s window, so **encoder cost is constant
whether the utterance is 2 s or 28 s**. That matters below: the encoder is
also where almost all the parameters are.

## 2. Where the parameters are (large-v3-turbo, 809 M)

From `config.json` (`d_model=1280, encoder_layers=32, decoder_layers=4,
ffn=5120, vocab=51866`):

| Part | Params | Share |
|---|---|---|
| Encoder (32 layers) | ~629 M | **~78 %** |
| Decoder (4 layers) | ~105 M | ~13 % |
| Token embedding (+ tied lm_head) | ~66 M | ~8 % |

Consequences:

- **Decoder distillation buys almost nothing here.** Distil-Whisper cuts
  32 decoder layers down to 2 — turbo already ships with 4. Copying that
  trick on turbo would remove ~78 M (10 %) and lose the timestamp ability.
- **The only lever that matters is the encoder.** Halving encoder depth
  removes ~315 M (~39 % of the model).
- **Vocabulary pruning is a speed lever, not a size lever.** Keeping only
  EN + FA tokens lands around 20–30 k of 51,866; that saves 56–82 M
  (7–9 %) but shrinks the per-token lm_head matmul about 2×, which is the
  expensive part of decoding.

## 3. Evidence: smaller vanilla Whisper breaks Persian

Same clips, `int8` on CPU, `vad_filter`, greedy or beam as noted. TTS clips
are clean; `real-mic` is a 17 s casual Persian recording from the app.

| Model | English TTS | Persian TTS | Persian real-mic |
|---|---|---|---|
| **large-v3-turbo** | exact | exact | coherent, punctuation, some errors |
| medium | exact | “سلام، این یک آزمایش هست. **امبوز چه کاری باید اندامده هم؟**” | mostly noise |
| small | exact | “سلام، این یک **ازمایش از، این بوز** چه کاری **بایاد انجام ده هم**” | noise |

Published WER on Persian FLEURS (300-clip subset, from the `givia` card):

| Model | Params | FLEURS FA WER |
|---|---|---|
| `givia/whisper-large-v3-turbo-persian` (fine-tune) | 809 M | **6.9 %** |
| `openai/whisper-large-v3-turbo` (vanilla) | 809 M | 18.7 % |
| `openai/whisper-large-v3` | 1550 M | 17.3 % |
| `AmirMohseni/whisper-small-persian` | 244 M | 25.8 % |

`whisper-small` Persian fine-tunes report 19–48 % WER depending on the
test set (read 19.4, radio 26.2, spontaneous 38.5, Common Voice 47.6 on
`shenasa/whisper-small-persian-colloquial`). That is well below what the
app needs for commands and names.

**So the size cliff is real:** turbo is 809 M and good; the next size down
is 244 M and materially worse. There is no 400 M multilingual Whisper.

Two other facts worth keeping:

- **Beam search is not worth it.** `givia` measures 0.2–0.3 WER from beam
  search and notes beam prefers long repeated phrases on silence. On our
  clips beam=5 changed nothing for turbo but made `small` hallucinate a
  19.8 s decode on the noisy clip versus 2.1 s with `beam=1` +
  `without_timestamps`.
- **Fine-tuning beats resizing.** Same 809 M model, +260 h of Persian:
  18.7 % → 6.9 % FLEURS. That is a bigger quality jump than any size
  reduction could buy, and it costs one GPU-day.

## 4. Theta: why weight editing does not make models smaller

Theta is a conditional VAE over weight tokens: 256 weights per token,
128-d latent (2× compression), decoded back to weights. It is impressive
for what it does — embedding models, denoising/refining weights, and
optimizing in latent space — but it is not a compressor for deployment:

1. **The decoder reconstructs the same tensor shapes.** There is no
   mechanism to emit fewer layers or a narrower `d_model`. A round trip
   gives you the same 809 M architecture back, so runtime cost is
   unchanged. The 2× is storage in the latent, not inference.
2. **It is lossy, and ASR is sensitive.** Their ImageNet ResNet-50 goes
   76.3 % → 60.4 % after decode, 67.4 % after 10 latent refinement steps;
   median reconstruction R² across 50 k models is 0.87. Weight noise at
   that level would wreck WER; you would have to fine-tune anyway.
3. **Distilling large → small is listed as future work.** The conclusion
   names “distilling a large model into a small or specialized one on the
   fly” as potential, not a released capability.
4. **Cost on this machine is practical but pointless.** 809 M weights =
   3.16 M weight tokens; their own note puts a full encode at ~10^16 FLOPs,
   “under a minute on one H100” — call it 10–30 min on a 3080 per pass,
   with a 3 B decoder that barely fits in 8 GB. And the output is still
   809 M.

Where Theta *could* matter later: latent-space fine-tuning (train by
moving through latents instead of weights). Their measured speedup over
Adam is 1.2–1.5× on tiny networks, unproven at 809 M on ASR. Not a
shortcut for us today.

## 5. The four levers that are real

| # | Lever | Size change | Effort | Risk |
|---|---|---|---|---|
| 0 | Runtime knobs (`beam_size=1`, language lock, `hotwords`, VAD) | none | hours | none — do now |
| 1 | **GGUF Q5_K_M / Q4_K_M** via whisper.cpp / transcribe.cpp | 1618 → **620 / 536 MB** on disk, lower VRAM | 1–2 days | ~0.1 WER (published) |
| 2 | Vocabulary prune to EN+FA (~25 k tokens) | −56…82 M (−7…−9 %), ~2× faster lm_head | 2–3 days + short fine-tune | medium (token remap) |
| 3 | **Encoder layer prune 32 → 16 + recovery fine-tune** | −315 M (~−39 %); 32 → 12 gives ~−47 % | 1–2 weeks + GPU | medium-high |
| 4 | 2 + 3 combined | ~410–480 M (−40…−50 %) | weeks | high |
| 5 | Distil into `whisper-small`/`medium` student | −70 % | 3–6 weeks + rented GPU | high — small’s FA capacity |

Notes:

- Lever 1 is the only "smaller today" option, and quantizations are
  essentially free in accuracy: `Q4_K_M` is within 0.2 mean WER of F16 in
  the publisher's own table. CPU throughput is ~8× real time.
- Lever 3 is the one that actually attacks the 78 %. Pruning depth without
  a recovery fine-tune is not usable; budget the fine-tune as part of the
  work, not after it.
- Lever 5 sounds best on paper and is worst in practice: the student has to
  learn Persian from scratch at 244 M, and existing 244 M Persian
  fine-tunes already sit at 19–48 % WER.

## 6. Recommendation for Hinata

1. **Do not build a smaller model to save ~1 GB.** Weeks of GPU time to
   land *behind* the current accuracy, against a 2.5 s end-to-end budget
   where ASR is 0.3–0.6 s.
2. **Keep turbo; fix the quality at the same size.** A bilingual EN+FA
   fine-tune of turbo (mix ~500 h: Common Voice FA, Neyshekar, FLEURS,
   YODAS2-fa, Mana-TTS, plus LibriSpeech / People's Speech EN, plus the
   user's own recordings and TTS pairs from Cilla/Kokoro) is the change
   that actually fixes the casual-Persian failures. It is also the
   prerequisite for any pruning: prune a specialized model, not a generic
   one.
3. **If VRAM is the pinch, quantize instead of distilling.** A
   `Q5_K_M` GGUF at 620 MB is a 1 GB saving with ~0.1 WER. Keep the
   `faster-whisper` path as the default and add GGUF as the low-VRAM
   profile.
4. **Only then consider encoder pruning**, 32 → 16 layers, with a
   recovery/distillation fine-tune on the same EN+FA mix. That is the only
   route to a genuine ~480 M model that is not worse than what we have.
5. **Ignore Theta for this.** Revisit it for weight-space fine-tuning
   research, not for shrinking.

Training is feasible on this box with llama.cpp stopped (8-bit AdamW,
bf16 autocast, gradient checkpointing, batch 2–4) — the `givia` fine-tune
was done on a single 12 GB 3060 in ~13 h for 260 h of audio, two epochs.
Otherwise rent a 24–48 GB GPU for a day.

## 7. Time budget on this machine (documented for the decision)

Hardware: RTX 3080 **Laptop** 8 GB, 16 cores, 31 GB RAM (~4 GB free in normal
use). The 8 GB is the real constraint: an 809 M fine-tune needs bf16 weights
+ 8-bit AdamW + gradient checkpointing ≈ 4.8 GB of state, leaving room for a
batch of 1–2 with gradient accumulation. llama.cpp (5.85 GB) and the Docker
RAM must be stopped. Laptop thermals add ~15 % to sustained runs.

| Target | GPU wall-clock | Active work | Elapsed |
|---|---|---|---|
| Runtime knobs only | — | 2–3 h | same day |
| Eval set, 200 real EN/FA utterances | — | 1–2 h | day 1 |
| Bilingual EN+FA turbo fine-tune, 500 h, 2 epochs | 20–28 h | 8–12 h | 2–4 days |
| GGUF Q5/Q4 profile + integration | ~1 h | 4–6 h | +1 day |
| Pseudo-label 500 h with the tuned turbo | 8–12 h | 1–2 h | +1 day |
| Encoder 32→16 + vocab prune student, **2–3 attempts** | 12–16 h each | 15–20 h | +1.5–2 weeks |
| CT2 conversion, integration, eval | ~1 h | 4–6 h | +2 days |

Totals: **3–5 days** for "better than today" (fine-tune + quant + knobs);
**3–4 weeks** for a genuinely smaller ~450 M model, with 60–70 % confidence it
matches turbo on real commands. A rented 24 GB GPU cuts the GPU wall-clock
roughly in half for ~$25–40.

**Decision: deferred** — see `docs/decisions/ADR-019-defer-asr-optimization.md`.
The app is incomplete where it matters daily; the model is good enough.

## Sources

- Theta: https://weightspacelabs.ai/theta/ · https://github.com/weightspacelabs/theta
- Distil-Whisper: https://huggingface.co/distil-whisper/distil-large-v3
- Persian turbo fine-tune + WER tables: https://huggingface.co/givia/whisper-large-v3-turbo-persian
- Quantization table: https://huggingface.co/givia/whisper-large-v3-turbo-persian-gguf
- Small Persian fine-tunes: https://huggingface.co/AmirMohseni/whisper-small-persian ·
  https://huggingface.co/shenasa/whisper-small-persian-colloquial
- Model config: https://huggingface.co/openai/whisper-large-v3-turbo
