# ADR-009 — Wake word (REVERTED) + local day-management agent

Date: 2026-10-25. Status: **wake word section REVERTED** (three architectures
failed to capture live speech — see "Revert" below); day-management section
accepted.

## Wake word

Compared openWakeWord (needs custom model training), Picovoice Porcupine
(access-key, cloud signup — against the LAN-only ethos) and sherpa-onnx KWS
(fixed keyword models). Chosen: **parakeet.cpp's realtime EOU 120M f16**
(~267 MB) streamed from a Rust-owned mic capture (cpal), gated on the phrase
"hinata" — zero training, any phrase, reuses the vendored stack, doubles as
an end-of-utterance detector.

Measured: idle CPU ≈ 0 % (stdin-blocked); the streaming model renders
sentence-initial "hinata" as **"canada"** and mid-sentence as **"henida"** —
the gate matches both (first-3-words for "canada", substring for the rest).
The q4_k EOU GGUF fails to load in this parakeet.cpp build (tensor blob) —
f16 only, do not re-try q4_k.

## Day management

- **Mac-local SQLite** (`assistant.rs`, rusqlite bundled) — works offline,
  private; Stage 2 adds sixpath sync (GOAL's durability goal). Tables:
  tasks, events, memories, alarms.
- **Nine rig tools** over the store: add/list/complete tasks, add/list
  events, remember/recall, set/list alarms. Recall is LIKE+fuzzy — semantic
  embeddings arrive with Stage 2.
- SYSTEM preamble carries the current local date so "tomorrow at 3" resolves.
- Intent router keywords extended (task/todo/reminder/calendar/alarm/…).

## Proactive voice

A 20 s scheduler thread fires due alarms (repeats reschedule past
occurrences) and emits `assistant_due` → the frontend speaks through the
normal TTS pipeline. Alarms fire while the app runs; missed ones surface as
overdue in list output. Verified live (inserted alarm → fired in one tick).

## Consequences

- Mic is live whenever the app runs (opt-out: `HINATA_WAKE=0`). The
  streaming model sometimes mishears the name — the gate trades a little
  precision for recall; phrase-initial "canada" utterances will wake her.
- False-wake risk accepted for v1; a two-stage confirmation (short agent
  prompt "did they address me?") is the upgrade path.
- All assistant data is device-local until Stage 2 sync exists.


## Revert (2026-10-25, same day)

The phrase-gate wake word never captured live speech. Evidence trail:
1. cpal input stream built and played OK on macOS but the audio callback
   never fired (0.04 s CPU over an hour) — replaced.
2. Pivoted to the proven webview mic path feeding the streaming child over
   IPC. Verified the child is alive and stdin-streaming works standalone
   (file piped to `--input -` produces `[stream]`/`[stream:final]` lines),
   but through the app the child produced **zero output lines** while the
   user was speaking.
3. Confounders ruled out: complete model file (byte-exact), stdin mode
   verified working, gate variants extended from measured mishearings
   ("canada" phrase-initial, "henida" mid-sentence).

Per the user's call, the feature is removed (module, commands, UI, models).
If revisited: the streaming stdin child behaves differently under
incremental WAV framing than with a complete file — a next attempt should
start from parakeet-server-side streaming (or an OpenAI-compatible partials
endpoint) instead of piping WAV bytes.
