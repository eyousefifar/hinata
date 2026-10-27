# Architecture

Hinata is three processes and one protocol. Each part is replaceable; the
protocol is the contract.

```mermaid
flowchart TB
    subgraph PHONE["iPhone — PWA"]
        MIC["Mic capture (Opus)"] --- PTT["Push-to-talk"]
        SPK["Playback"] --- UI["Task + approval UI"]
    end

    subgraph MAC["Mac M4 — Tauri app"]
        CAP["Audio in/out"]
        STT["parakeet.cpp (sidecar)"]
        TTS["Kokoro (sidecar)"]
        PANEL["Control panel + origin server (HTTPS)"]
    end

    subgraph SIX["sixpath — hinata-server (Bun)"]
        GW["Conversation gateway"]
        MEM["Memory (SQLite + sqlite-vec)"]
        AG["Agent coordinator + task queue"]
        OMP["oh-my-pi (omp --mode rpc)"]
        LLM["llama.cpp server: Qwen3.8 distil"]
    end

    PHONE <-->|WSS audio + events| MAC
    MAC <-->|WSS agent events| GW
    GW --> LLM
    GW <--> MEM
    GW --> AG
    AG --> OMP
```

## Component contracts

| Edge | Contract |
|---|---|
| iPhone ↔ Mac | hinata protocol over WSS (audio in, audio out, events). See protocol.md |
| Mac ↔ server | same protocol; the Mac is just another client plus a TTS/STT engine |
| server ↔ model server | OpenAI-compatible `/v1/chat/completions`, streaming |
| server ↔ omp | NDJSON over stdio (`omp --mode rpc`); one omp process per task |
| server ↔ memory | `MemoryStore` trait (SQLite impl now, Postgres later if ever) |

## Design rules

1. **Streaming everywhere.** Partial transcripts, token deltas, per-sentence
   audio. Nothing waits for "done".
2. **The Mac is not special.** It is an audio gateway. Server runs tasks with
   no client attached; events replay on reconnect.
3. **Discovery never grants access.** Announce tells where; pairing grants
   what (protocol.md).
4. **Engines behind traits.** STT, TTS, LLM, Agent are interfaces with fake
   implementations for tests.
5. **Small binaries.** Models are downloaded on setup, never committed.

## Latency budget (target: ≤ 2.5 s end-of-speech → first spoken word)

| Stage | Budget | Notes |
|---|---|---|
| Audio frame to STT partial | 150 ms | 24 kHz mono, 100 ms frames |
| STT final (short utterance) | 150–300 ms | parakeet.cpp TDT 1.1B q8_0 (default since 2026-10-25), Metal on M4 |
| LLM first token | 50–500 ms | Qwen3.8 distil on 3080, measured 0.03–0.05 s warm |
| First sentence complete | +500 ms | ~20 tok/s decode is enough |
| TTS first audio chunk | 200–400 ms | Kokoro per-sentence, streams |
| Transport + playback | 150 ms | WSS LAN, Opus |
| **Total median** | **≤ 2.5 s** | measured in Stage 1 e2e |

Barge-in: client sends `audio.barrier` → server cancels LLM stream and omp
task subprocess → Mac/iPhone stop playback within 200 ms.

## Failure isolation

- Mac asleep: tasks on sixpath continue; events buffer; replay on reconnect.
- sixpath down: Mac shows offline; no local fallback LLM in v1 (accepted).
- Network flap: WSS resume tokens; audio streams re-sync via sequence numbers.
- omp crash: task marked failed, partial output preserved, stderr captured.
