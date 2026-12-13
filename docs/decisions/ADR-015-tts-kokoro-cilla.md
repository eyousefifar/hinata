# ADR-015 — TTS: Kokoro English + Cilla Lite Persian

Date: 2026-12-13. Status: **accepted** (user decision). Supersedes the
Kokoro/Piper provisional split.

## Context

Kokoro-82M is the English default and sounds good, but its v1.0 voices cover
nine languages and **there is no Persian voice**. MLX is Apple-only; Linux
needs a different Kokoro runtime. Cilla Lite is a 100M Persian TTS with voice
cloning, 24 kHz, 1.88× realtime on one x86 CPU thread. The user has access to
the gated model and chose it for Persian.

## Decision

1. **English TTS = Kokoro-82M.**
   - macOS: MLX bf16 sidecar (`sidecars/tts-mlx`).
   - Linux: persistent **Kokoros** OpenAI server (`koko openai`) on
     `127.0.0.1:18093`, driven by `KokoroHttpEngine`.
   - macOS emergency: `say`.
   - No Kokoro ONNX CPU (2.3–2.9 s/sentence — over budget).
2. **Persian TTS = Cilla Lite** (`mehdi-hf/cilla-lite`) via a warm Python
   sidecar (`sidecars/tts-cilla`). It loads `config.yaml` + a voice prompt
   once and synthesizes one sentence per JSON line. Setup:
   `bash app/sidecars/tts-cilla/setup.sh`.
3. **TTS router by sentence script:** Persian script → Cilla; Latin → Kokoro.
   A few Latin terms inside a Persian sentence stay with Cilla.
4. **Licensing:** Cilla Lite is **CC BY-NC 4.0**; personal use only unless a
   commercial license is purchased. Kokoro is Apache-2.0. Models are not
   committed.
5. **Piper is not part of the runtime.** `tiny-ava` remains a future
   permissive fallback if Cilla's license/quality becomes a problem.

## Consequences

- Two TTS engines and two voice profiles; the router hides this from the
  agent.
- Sidecars: MLX (Mac English) or Kokoros (Linux English) + Cilla (Persian) +
  `say` (Mac fallback). Both are warmed at launch.
- Cilla's front-end drops Latin words; the LLM is instructed to answer in
  Persian script.
- The app reports a clear error if Cilla's model/venv is missing; English
  still works.
- First-audio targets: Kokoro ≤ 900 ms; Cilla measured 3.8 s of Persian audio
  from a warm sidecar — measure first-audio per machine.
- A future permissive multilingual TTS (tiny-ava) can replace both behind the
  trait.
