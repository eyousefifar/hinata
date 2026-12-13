# Architecture

A private, active voice assistant for the day. One Tauri app (Mac or Linux),
one local SQLite store, one model endpoint. It reacts when invoked; it does not
listen in the background.

```mermaid
flowchart TB
    subgraph APP["Hinata.app — Mac / Linux"]
        HK["Global hotkey / PTT"] --> MIC["Mic capture<br/>16 kHz mono"]
        MIC --> ASR["ASR sidecar<br/>Whisper large-v3-turbo<br/>(tinyasr fallback)"]
        ASR --> INTENT["Intent router<br/>DayQuery · DayWrite<br/>Focus · Chat · Destructive"]
        INTENT --> CTX["Day snapshot<br/>(pre-fetched for queries)"]
        INTENT --> AGENT["rig agent<br/>tool subsets"]
        AGENT --> DB[("SQLite<br/>tasks · events · memories<br/>alarms · focus")]
        AGENT --> TTSR["TTS router<br/>script/language"]
        TTSR --> EN["Kokoro<br/>MLX / Kokoros CUDA"]
        TTSR --> FA["Cilla Lite<br/>(Persian)"]
        EN --> SPK["Speaker"]
        FA --> SPK
        DB --> UI["Day panel · focus strip<br/>HUD"]
    end
    AGENT <-->|streaming| LLM["llama.cpp<br/>Qwen3.8-9B distil<br/>sixpath :8091"]
```

## Product loop

1. **Invoke** — global hotkey or PTT; no wake word, no always-on mic.
2. **Hear** — streaming ASR with partials; final on release/end-of-turn.
3. **Route** — deterministic intent router picks a context/toolset.
4. **Act** — day query answers from a pre-fetched snapshot; writes call typed
   tools; destructive actions require confirmation.
5. **Speak** — sentence splitter → language router → TTS → playback.
6. **Remember** — every write lands in SQLite; the day panel reflects it.

## Platform matrix

| Layer | macOS (M4) | Linux (x86_64) |
|---|---|---|
| ASR | Whisper large-v3-turbo, CUDA (tinyasr CPU fallback) | Whisper large-v3-turbo, CUDA (tinyasr CPU fallback) |
| TTS English | Kokoro-82M MLX (`tts-mlx` sidecar) | Kokoros Rust CUDA via HTTP (`:18093`) |
| TTS Persian | Cilla Lite (`tts-cilla` sidecar) | Cilla Lite (`tts-cilla` sidecar) |
| LLM | sixpath llama.cpp via tunnel (or local) | local llama.cpp or sixpath |
| UI | Tauri 2 + React | Tauri 2 + React |
| Hotkey | Cmd+Shift+Space | Ctrl+Alt+Space (X11; Wayland portal caveat) |
| Audio | CoreAudio via WebView | PipeWire/PulseAudio via WebView |

The audio engine is deliberately **not** a single cross-platform runtime:
Kokoro MLX is the fastest Mac option, Kokoros CUDA is the fastest Linux option,
and Cilla Lite is the Persian engine. They sit behind one `TtsEngine` trait;
the rest of the app does not know which one is running.

> **Stack decision:** Whisper ASR, Kokoro English + Cilla Lite Persian.
> Parakeet/Piper/tiny-ava are not in the runtime; tinyasr is the CPU fallback.

## Components

| Component | Where | Responsibility |
|---|---|---|
| Capture | `app/src/core/capture.ts` | 16 kHz mono int16; AudioWorklet; NS/AGC off |
| ASR | `src-tauri/src/stt.rs` | warm Whisper sidecar; tinyasr CPU fallback |
| Intent | `src-tauri/src/agent/intent.rs` | deterministic route → toolset/context |
| Agent | `src-tauri/src/agent/` | rig loop, prompt, tools, pending confirmation |
| Day store | `src-tauri/src/assistant.rs` | tasks, events, memories, alarms, focus |
| TTS | `src-tauri/src/tts.rs` | trait + Kokoro MLX/Kokoros, Cilla Lite, `say`, router |
| Chat | `src-tauri/src/chat/` | streaming client + sentence splitter |
| UI | `app/src/` | HUD, day panel, focus strip; stores/usecases/components |

The frontend layering law is [architecture/layers.md](architecture/layers.md).

## Data model (local SQLite)

| Table | Columns |
|---|---|
| `tasks` | id, title, notes, due_at, priority, status, created_at, completed_at |
| `events` | id, title, starts_at, ends_at, location, notes |
| `memories` | id, content, created_at |
| `alarms` | id, fire_at, message, repeat, status, created_at |
| `focus_sessions` | id, task_id?, started_at, ended_at?, planned_minutes, status, distractions, note |

- One active focus session at a time.
- `day_snapshot(date)` returns open/overdue tasks, today's events, armed
  alarms, active focus, and recent memories — used by both the UI and the
  agent context.
- No sync, no vectors, no server. Backups = copy one file.

## Voice pipeline

- **ASR:** Whisper large-v3-turbo via faster-whisper (CUDA int8_float16,
  ~1 GB, MIT); tinyasr `en-fa` CPU fallback. Batch per request; partials
  re-post the growing buffer.
- **TTS:** sentence-level. Persian-script sentences → Cilla Lite; Latin →
  Kokoro. Mixed sentences use the dominant script.
- **Barge-in:** session token moves; stop both TTS engines, cancel the LLM
  stream, drop the playback queue.
- **No wake word.** No VAD-driven always-on capture. VAD is only used inside a
  user-invoked utterance.

## Agent loop

- **DayQuery** (what’s today, what’s next, list tasks): the Rust layer
  pre-fetches `day_snapshot` and puts it in the prompt. No tool round; one LLM
  pass; fast.
- **DayWrite** (add/update/complete/delete): attach the relevant write tools
  and force `tool_choice: Required`. Execute, then confirm in one sentence.
- **Focus** (start/end/status/distraction): focus tools + snapshot context.
- **Chat**: no tools; plain streaming answer.
- **Destructive**: Rust-owned `PendingAction`. The first call returns
  “confirm delete …”; only an explicit “yes/confirm” on the next turn executes.
  The model cannot set `confirm: true` by itself.

The model never gets raw SQL, shell, or web access. Tool args are validated in
Rust; dates are computed/validated in Rust, not trusted from the model.

## Latency budget (≤ 2.5 s median end-of-speech → first spoken word)

| Stage | Target | Notes |
|---|---|---|
| ASR final (Whisper) | 200–600 ms | GPU, ~1 GB model; tinyasr fallback 50–400 ms |
| Intent + snapshot | < 20 ms | deterministic; local SQLite |
| LLM first token | 50–500 ms | distil on the 3080, warm |
| Tool round (writes only) | +100–300 ms | one extra model pass |
| First sentence | +500 ms | ~20 tok/s is enough |
| TTS first audio | 200–900 ms Kokoro / Cilla | sentence-streamed |

Day queries skip the tool round, so the median should stay under ~2 s.

## Failure isolation

- **LLM down:** app opens; day panel works; voice answer says it is offline.
- **TTS engine crash:** one sentence fails; the router/sidecar respawns next
  turn; UI shows a clear error.
- **ASR engine crash:** one turn fails; the engine is respawned/reloaded; the
  user can retry.
- **Barge-in:** cancels the LLM stream and stops both TTS engines.

## Implementation rules

1. Engines are traits; tests use fakes; e2e uses real engines.
2. One turn pipeline and one prompt source; one error boundary at the IPC
   edge.
3. Sidecars are supervised; no lock held across a synthesis/wait.
4. Model-facing words live in `prompt.rs`; no placeholders leak.
5. Tool writes are logged with intent + args + result; destructive actions
   are confirmed by Rust state, not model memory.
6. Docs and code change together; stale docs are deleted.

## Design references

- ASR: [ADR-014](decisions/ADR-014-asr-whisper.md)
- TTS: [ADR-015](decisions/ADR-015-tts-kokoro-cilla.md)
- Interaction: [ADR-016](decisions/ADR-016-active-assistant.md)
- Focus/tools: [ADR-017](decisions/ADR-017-focus-and-tools.md)
- Day store: [ADR-001](decisions/ADR-001-memory-sqlite.md)
- LLM: [ADR-006](decisions/ADR-006-llama-cpp-server-empero.md)
