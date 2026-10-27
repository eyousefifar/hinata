# Hinata — Goal Anchor

> AGENTS READ THIS FILE FIRST. Every session starts here. If work drifts from
> this file, stop and fix the drift. Update STATE.md and TODO.md as you work.

## Mission

A small, open, personal AI network. You talk; it works.

- You speak on the iPhone or the Mac.
- The Mac (M4) turns speech into text and text into speech.
- The Linux box `sixpath` (16 cores, 32 GB, RTX 3080 8 GB) thinks, remembers,
  and runs coding agents.
- Conversations, memory, and tasks live on `sixpath` and survive the Mac
  going to sleep.

This is NOT another chatbot. It is a voice front-end to an agent that does
work: coding (via oh-my-pi), system access, memory, and long-running tasks.

## Device roles

| Device | Role | Runs |
|---|---|---|
| iPhone | Mic, speaker, simple controls, approvals | PWA (Safari, home-screen) |
| Mac (M4 Air) | Audio gateway: STT + TTS, control panel | Tauri app `hinata.app` |
| sixpath (Linux) | Brain: LLM, memory, agent coordinator, tasks | `hinata-server` (Bun) |
| oh-my-pi (`omp`) | Coding specialist, shell/system access | CLI on sixpath, spawned by server |

## Hard constraints (do not violate)

1. **8 GB VRAM on sixpath.** LLM weights at Q4 ≤ 6 GB, leaving room for KV
   cache. No fp16 9B+ models.
2. **M4 Mac, 16 GB unified memory.** parakeet.cpp (STT, ~0.6 GB) + Kokoro
   together ≤ 3 GB.
3. **LAN-only transport (ADR-002).** mkcert self-signed HTTPS/WSS, single
   origin served by the Mac. No cloud in the voice path.
4. **iOS Safari rules.** Mic needs HTTPS + user gesture. No background
   listening. Push-to-talk is the v1 interaction.
5. **English-first.** Models and tuning target English.
6. **Discovery never grants access (ADR in protocol.md).** Pairing via PIN,
   cert fingerprint pinning, per-device revocation.
7. **Latency budget:** ≤ 2.5 s median from end-of-speech to first spoken
   word. Streaming at every stage. Barge-in must work.
8. **Small app.** Tauri binary + sidecars; no Electron, no heavy frameworks.

## Success criteria

1. Hold-to-talk on iPhone → answer spoken back on iPhone, ≤ 2.5 s median.
2. Same on the Mac without the phone.
3. "Continue the task on windscribe-rs" makes `omp` do real work on sixpath,
   with progress events and an approval gate before destructive actions.
4. Mac and sixpath auto-discover and auto-connect after reboot, no manual steps.
5. Memory: facts said once are retrievable next session ("what stack do I use?").
6. Full unit + integration + e2e suites pass on macOS and Linux.

## Non-goals (v1)

- No cloud LLM in the voice path (cloud only as optional `omp` provider later).
- No speech-to-speech model (revisit as an experiment; pipeline is the base).
- No multi-user support, no Android, no Windows.
- No hands-free wake word in v1 (VAD comes after push-to-talk is solid).
- No Netlify hosting in v1 (single origin from the Mac; mirror optional).

## Current stage

See [STATE.md](STATE.md). The stage ladder lives in
[TODO.md](TODO.md#stages): 0 scaffold → 1 Mac voice loop → 2 server →
3 protocol → 4 iPhone PWA → 5 hardening.
