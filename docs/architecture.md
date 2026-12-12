# Architecture

One Mac app, one local database, one model endpoint. Everything else was
removed in the lean pass (ADR-013).

```mermaid
flowchart LR
    subgraph MAC["Mac M4 — Hinata.app"]
        MIC["Mic capture<br/>16 kHz mono"] --> STT["parakeet-server<br/>(warm, Metal)"]
        STT --> AG["rig agent<br/>+ day tools"]
        AG --> DB[("SQLite<br/>tasks · events<br/>memories · alarms")]
        AG --> TTS["Kokoro MLX<br/>(warm sidecar)"]
        TTS --> SPK["Speaker"]
        DB --> UI["Day view /<br/>conversation"]
    end
    AG <-->|OpenAI-compatible<br/>streaming| LLM["llama.cpp<br/>Qwen3.8-9B distil<br/>sixpath :8091"]
```

## Components

| Component | Where | Responsibility |
|---|---|---|
| Capture | `app/src/core/capture.ts` | 16 kHz mono int16; AudioWorklet; NS/AGC off |
| STT | `app/src-tauri/src/stt.rs` | Warm parakeet-server; partial + final PCM; English-only |
| Agent | `app/src-tauri/src/agent/` | rig tool loop; day tools + `current_time` |
| Day store | `app/src-tauri/src/assistant.rs` | SQLite tasks/events/memories/alarms |
| TTS | `app/src-tauri/src/tts.rs` | Kokoro MLX sidecar; `say` fallback |
| Chat | `app/src-tauri/src/chat.rs` | Streaming client; sentence splitter |
| UI | `app/src/` | Stores/usecases/components, one text flow, orb |

The frontend layering law is [architecture/layers.md](architecture/layers.md).

## Contracts

- `SttEngine`: WAV/PCM in, transcript out. No language parameter yet; Persian
  needs one.
- `TtsEngine`: sentence in, WAV out.
- `ChatEngine`: history + user text in, `Delta`/`Sentence`/`ToolStarted`/
  `ToolResult`/`Done` events out.
- Day tools: typed args → `AssistantStore` on the blocking pool; the model
  never gets raw SQL.
- Local DB: `~/Library/Application Support/com.hinata.mac/hinata.db`.

## Latency budget (≤ 2.5 s median end-of-speech → first spoken word)

| Stage | Budget | Notes |
|---|---|---|
| Audio frame → STT partial | 150 ms | 16 kHz mono, 40 ms worklet frames |
| STT final | 150–300 ms | parakeet TDT 1.1B q8, Metal |
| LLM first token | 50–500 ms | distil on the 3080, 0.03–0.05 s warm |
| First sentence complete | +500 ms | ~20 tok/s decode is enough |
| TTS first audio | 200–400 ms | Kokoro per-sentence, streams |
| Transport + playback | 150 ms | loopback/WSS-LAN not used; local playback |

## Failure isolation

- **sixpath down:** the app opens, the day view works from SQLite, chat
  returns a clean offline error.
- **Sidecar crash:** supervised processes; one turn fails, the next respawns.
- **Barge-in:** session token moves; the LLM stream is cancelled and the TTS
  queue stops.

## Design rules

1. **Local data first.** The day store is the source of truth; the model is a
   reader/writer through tools.
2. **Streaming voice.** Partial transcripts, token deltas, per-sentence audio.
3. **Engines behind traits.** Tests use fakes; e2e uses real engines.
4. **One model endpoint.** sixpath llama.cpp; no server process, no PWA, no
   discovery/pairing.
5. **Small app.** Models download on setup; no Electron; no heavy frameworks.
