# Hinata — TODO

> Ordered ladder. Each task has acceptance criteria (AC) and doc refs.
> Mark done items with `[x]` and move status into STATE.md. Do not skip stages.

## Stages

- [ ] **Stage 1 — Mac voice loop (vertical slice)** (current)
- [x] Stage 0 — scaffold + machines
- [ ] Stage 2 — hinata-server on sixpath
- [ ] Stage 3 — protocol: discovery, pairing, WSS
- [ ] Stage 4 — iPhone PWA
- [ ] Stage 5 — hardening, hands-free, CI

---

## Stage 0 — scaffold + machines

- [x] Create repo folder + GOAL/STATE/TODO + docs + ADRs
- [x] Mac tooling: `brew install bun mkcert ffmpeg cmake`;
      build [parakeet.cpp](https://github.com/mudler/parakeet.cpp) with
      Metal (`cmake -B build -DPARAKEET_GGML_METAL=ON` — plain GGML_METAL
      is overwritten), download Parakeet TDT 0.6B v2 GGUF from
      mudler/parakeet-cpp-gguf (q8_0, 0.9 GB); `mkcert -install` CA created
      (system-trust step pending interactive sudo)
      → AC met: `parakeet-cli transcribe -m model.gguf sample.wav` prints
      "Hello Hinada, this is a test of the speech recognition system."
      in 0.29 s wall on M4 Metal.
- [x] sixpath tooling (over ssh): omp installed (v18.12.6,
      `~/.local/bin`); serving stack = **pinned CUDA llama.cpp via Docker
      Compose** at `~/Apps/empero-ai-qwen3.8` with the Empero
      **Qwen3.8-9B distil Q4_K_M** (5.78 GB ≤ 6 GB cap) — user-directed,
      see ADR-006; tmux **dropped** (user decision, not needed)
      → AC met: `/health` 200 on loopback :8091; `omp --version` prints.
- [x] Wire omp to the local model server: provider in
      `~/.omp/agent/models.yml` (verified schema: object models + `api:`
      field; baseUrl `http://127.0.0.1:8091/v1`) — see
      [llm-and-agents.md](docs/llm-and-agents.md#oh-my-pi-omp--coding--system-access)
      → AC met: `omp --mode rpc` accepted prompt NDJSON and streamed
      `message_update` deltas over SSH from the Mac.
- [x] Record measured baseline in STATE.md
      → STT 0.29 s/3.6 s utterance (Metal); llama-server first token
      0.03–0.05 s, 86–90 tok/s (chat + embedding ≈ 5.97 GB VRAM);
      omp first delta 2.4–4.3 s (task path only).

## Stage 1 — Mac voice loop

Build in `app/` (Tauri 2 + React/TS, Cupertino design system). Details:
[voice.md](docs/voice.md), [architecture.md](docs/architecture.md#latency-budget).

- [x] Tauri scaffold, window, minimal UI, dark/light
      → AC met: `bun tauri dev` runs (`app/`, window "Hinata"); release
      binary size checked in STATE.md.
- [ ] Push-to-talk capture (hold Space/button): 16 kHz mono int16 capture
      (voice.md) → code done (AudioWorklet → WAV → temp file); **root cause
      of the tap TypeError fixed** (`NSMicrophoneUsageDescription` via
      `src-tauri/Info.plist` — WKWebView hides `mediaDevices` without it);
      probe confirms the API exists; first real PTT + permission grant
      still needs a human tap.
- [x] parakeet.cpp sidecar (Rust command, dev paths), Parakeet TDT 0.6B v2,
      text out → AC: e2e transcribes 20/20 say-synthesized questions
      (160–440 ms incl. process spawn); "hello hinata" ×10 mic check pending.
- [x] Chat call to sixpath model server (OpenAI-compatible, streaming via
      SSH tunnel :18091 → sixpath :8091; `chat_template_kwargs
      enable_thinking:false` required or the distil reasons before speaking)
      → AC: streamed deltas + per-sentence events (e2e drives the same endpoint).
- [x] Kokoro TTS (uv python sidecar, kokoro-onnx int8, persistent process)
      + `say` fallback engine (default; voice.md bootstrap) — engine picked
      by `HINATA_TTS=say|kokoro`
      → AC: spoken reply; numbers in STATE.md.
- [ ] Barge-in: ESC / tap stops TTS + cancels stream → code done
      (session-token cancel + `chat_cancel`); **manual ≤ 200 ms
      check pending**.
- [x] Review pass 2026-10-25 ([docs/review-2026-10-25.md](docs/review-2026-10-25.md)):
      PTT pointer-capture bug fixed; conversation history (context window +
      persisted + clear); orb UI + warm-dusk theme (pure CSS); leaks fixed
      (utterance WAVs, Audio queue, orphaned sidecar); shared HTTP client;
      markdown stripped before TTS. e2e after: 20/20, median 1184 ms — PASS.
- [x] E2E: `bun e2e/run.mjs 20 [--kokoro]` — end-of-speech → first audio
      over the real engines → AC met with `say`: **median 900 ms, max
      1243 ms (20/20 runs)**, budget ≤ 2500 ms.

## Stage 2 — hinata-server

Bun + TS in `server/`, systemd user service on sixpath. Details:
[architecture.md](docs/architecture.md), [llm-and-agents.md](docs/llm-and-agents.md).

- [ ] HTTP+WSS server skeleton (single origin later behind Mac? No: server has
      own TLS via same mkcert CA; Mac proxies audio, server serves agent API)
- [ ] Conversation gateway → llama.cpp server streaming
- [ ] Memory: SQLite + sqlite-vec, `MemoryStore` trait
      (write/search/list/delete) → AC: round-trip search hit in top-3.
- [ ] omp delegation: `task.create` spawns `omp --mode rpc`, streams
      task events; approval gate before write/destructive ops
      → AC: "make a TODO file in /tmp/hinata-test" creates it; approval
      required for `rm`.
- [ ] Task queue + persistence; tasks outlive clients
      → AC: kill Mac app mid-task; task completes; events replay on reconnect.
- [ ] vitest unit + integration (fake LLM/omp behind interfaces)
      → AC: suite green.

## Stage 3 — protocol

Spec: [protocol.md](docs/protocol.md). Rust core in `app/` + reuse in server.

- [ ] UDP multicast discovery announce/listen (LocalSend-style JSON,
      own group+port; fingerprint = SHA-256 of TLS cert)
- [ ] Fallback: HTTP register sweep of /24 when multicast silent
- [ ] Pairing: 6-digit PIN → cert fingerprint pinning → device registry,
      revocation UI
- [ ] WSS event stream: session/audio/text/task/approval events, binary
      Opus frames, resume tokens
- [ ] Auto-connect paired devices on announce; reconnect with backoff
      → **Milestone M1 AC: Mac and sixpath discover, pair once, then
      auto-connect after reboot and stream text both ways.**

## Stage 4 — iPhone PWA

Details: [iphone-pwa.md](docs/devices/iphone-pwa.md).

- [ ] Serve `web/` build from the Mac origin (HTTPS, mkcert)
- [ ] mkcert root CA profile install guide + QR connect flow
- [ ] AudioWorklet capture (Opus), push-to-talk hold button
- [ ] Chunked playback of TTS audio; partial transcript display
- [ ] Task list + approval cards
- [ ] PWA manifest + home-screen install
- [ ] Playwright suite for PWA (desktop-browser stand-in)
- [ ] Real-iPhone manual matrix (see testing.md) → AC: success criterion 1 of GOAL.md

## Stage 5 — hardening

- [ ] silero-VAD hands-free mode (behind setting; push-to-talk stays default)
- [ ] Wake word (optional experiment)
- [ ] Auto-reconnect chaos tests (sleep/wake Mac, bounce sixpath)
- [ ] CI: GitHub Actions matrix macos-14 + ubuntu-latest (unit + integration
      + protocol e2e with fake engines)
- [ ] Packaging: signed/notarized-ish mac build (ad-hoc ok for personal),
      `.app` + sidecars bundled
- [ ] Docs pass: README quickstart from scratch on both machines
