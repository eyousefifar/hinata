# ADR-015 — TTS: Kokoro for English, Piper for Persian, per-platform runtimes

Date: 2026-12-13. Status: **provisional** (design); winner decided by the
ADR-018 bake-off.

> Bake-off update: `mehdi-hf/tiny-ava` v2 (8.2M, 34 MB ONNX, **bilingual
> EN+FA**, 34× realtime CPU, **CC BY 4.0**) may replace the Kokoro + Piper
> split entirely. `cilla-mini`/`cilla-lite` (Persian, CC BY-NC) are the
> quality upgrade path. Test tiny-ava first.

## Context

Kokoro-82M is the current default and sounds good, but its v1.0 voices cover
nine languages: American/British English, Japanese, Mandarin, Spanish, French,
Hindi, Italian, and Brazilian Portuguese. **There is no Persian voice in
Kokoro.** The app must speak Persian as well as English.

MLX is Apple-only. On Linux, the current MLX sidecar cannot run. Kokoro ONNX
on CPU was measured at 2.3–2.9 s/sentence on the M4 — over the budget. The
Linux box has an RTX 3080; Kokoros (Rust + `ort` CUDA) measured ~0.3 s GPU
time for five sentences.

Persian options:

- **Piper** `fa_IR` voices (VITS, 22.05 kHz, espeak-ng `fa`), ~20–60 MB per
  voice, CPU, fast. Five voices: amir, ganji, ganji_adabi, gyro,
  reza_ibrahim.
- **MMS-TTS-fas** (36M VITS): Persian, but CC-BY-NC 4.0 (non-commercial) and
  more robotic.
- XTTS/F5/Kokoro: no reliable Persian support in the small local path.

## Decision

1. **English TTS = Kokoro-82M.**
   - macOS: MLX bf16 sidecar (`sidecars/tts-mlx`) — current default.
   - Linux + NVIDIA: **Kokoros / Crane** Rust CUDA sidecar (`koko stream` or
     OpenAI-compatible endpoint). Kokoros is the leaner choice; Crane is the
     broader fallback.
   - CPU-only Linux: Piper English voice.
   - macOS emergency: `say`.
2. **Persian TTS = Piper `fa_IR`** on both platforms. Listen-test `gyro` and
   `amir`; pick one default and expose a voice setting. Verify each voice's
   model-card license before distribution.
3. **TTS router by sentence script**: Persian script → Piper fa; Latin →
   English engine. Mixed sentence uses the dominant script. The LLM is told to
   answer in the user's language, so most sentences are single-language.
4. **No Kokoro ONNX CPU** — too slow. **No MMS by default** — non-commercial.
5. **Do not add `sherpa-onnx` yet.** It is a credible unified Rust/Tauri
   runtime for Piper/Kokoro on CPU, but Kokoros CUDA is faster for English and
   Piper CLI is simpler for Persian. Revisit only if sidecar count becomes the
   maintenance problem.

## Consequences

- Two TTS engines and two voice profiles; the router hides this from the
  agent.
- Sidecars: MLX (Mac English) or Kokoros (Linux English) + Piper (Persian) +
  `say` (Mac fallback). All warm at launch; sentence N+1 synthesizes while N
  plays.
- Per-voice licenses must be checked; models are downloaded/cached, not
  committed.
- English and Persian voices will not sound like the same person; accepted for
  v1. A future multilingual TTS can replace both behind the trait.
- First-audio targets: Piper ≤ 700 ms, Kokoro ≤ 900 ms; measure per platform.
