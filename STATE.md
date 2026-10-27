# Hinata — Current State

> Update this file at the end of every work session. Keep it short and factual.
> Format: status per component, then "known broken", then "next".

Last updated: 2026-10-27 (architecture optimization pass — ADR-012: one turn pipeline, supervised sidecars, one error boundary; window level normalized; playLoop drain deadlock fixed)

## Component status

| Component | Status | Notes |
|---|---|---|
| Planning docs (`docs/*`, ADRs) | **done** | ADR-005 (model sizes), ADR-006 (llama.cpp + distil) |
| Mac tooling (bun, mkcert, ffmpeg, cmake) | **installed** | brew, 2026-10-24 |
| parakeet.cpp STT on Mac | **built + verified** | Metal ON (`-DPARAKEET_GGML_METAL=ON`); models `tdt-1.1b-q8_0` (default) + `tdt-0.6b-v2-q8_0` in `models/` |
| STT serving | **warm parakeet-server child (loopback :18092)** — 0.35 s/turn, no per-turn model load; live partials re-post the growing buffer every 800 ms while speaking; double-render fixed (live block clears on commit); partials were silently dead until 2026-10-25 late fix — stt_partial was never registered in generate_handler (now guarded by a registry test that failed immediately on a dead leftover command); drag needs core:window:allow-start-dragging capability; hudWindow vibrancy paints a SQUARE layer — removed, glass is pure CSS over a transparent window; startup warmups SERIALIZED (tts → stt) after concurrent GPU warm made Kokoro return empty synthesis |
| STT model | **TDT 1.1B q8 greedy = verified optimal** | WER harness (`e2e/stt-bench.mjs`): 1.1b-q8 **0.0%** @516ms; f16 0.0% @686ms (no gain); tdt_ctc 0.0% @451ms; 0.6b 7.0%; **`--beam-size` broken (277% WER — never use)**; whisper-large-v3-turbo-mlx 2.8% @2170ms (fails budget, venv kept at `app/sidecars/stt-whisper/`). Real-mic quality issue suspected in CAPTURE chain — instrumentation live (`[capture]` rate, `[audio]` rms/peak, `last-utterance.wav` in app data dir) |
| STT model | **TDT 1.1B q8 default** (accuracy upgrade) | e2e median **1099 ms**, 20/20 (0.6B: 900 ms, keep as `HINATA_STT_MODEL` fallback); capture NS/AGC disabled |
| Linux voice engines | **koko (Rust Kokoros) CUDA + parakeet CUDA deployed** | `~/Apps/hinata-voice/` on sixpath, no torch, no sudo; see docs/voice.md "Linux" section |
| Linux TTS measured | **koko stream CUDA: 5 sentences ≈ 0.3 s GPU time** | OpenAI endpoint (`koko openai`) ready for Stage 2; launcher `koko-env.sh` |
| Kokoro TTS on Mac | **DEFAULT ENGINE — MLX on M4 GPU** | `sidecars/tts-mlx/` (mlx-audio, Kokoro-82M **bf16**, voice `af_heart`, persistent serve process); warm synth **287–628 ms/sentence**; warmup thread at app launch absorbs ~7 s one-time compile. `HINATA_TTS=say` → say fallback; `HINATA_TTS=kokoro-onnx` → old CPU int8 (measured too slow: 2872 ms median e2e) |
| TTS streaming | **sentence-streaming + prefetch** | sentence N+1 synthesizes while N plays; e2e (Kokoro MLX): **median 900 ms end-of-speech → first audio, 20/20 runs** |
| Mac app (`app/`) | **MobX refactor (ADR-008) + capsule UI + rig agent** | stores/usecases/chrome per ball law (docs/architecture/layers.md); App.tsx invoke-free after 2026-10-27 (usecases own the IPC); bun store tests 12/12; selftest 2.0s; voice e2e median 1162 ms 20/20 | 320×520 frameless translucent capsule (normal window level — always-on-top was never an ADR'd decision and was removed 2026-10-27 per user request); single unboxed text flow (no cards); intent router attaches tools only on tool-ish utterances (e2e median **996 ms**, 20/20 — fastest yet); TTS launch race hardened; PTT = click-to-toggle |
| Rust core structure (2026-10-27, ADR-012) | **module split + one turn pipeline** | `pipeline::run_turn` = the single turn skeleton (retry-while-silent 250ms/1s, Error event + Err, Done once, never on barge-in) for BOTH engines; `prompt.rs` owns every model-facing word (fixed a literal `Today is {}.` placeholder leaking into the agent preamble); sidecars supervised (kokoro owner thread + channel — no lock across synthesis, 120s caller bound; parakeet claim/ready/wait — spawn+health-wait outside the lock, real GET /health, 60s bound); `AppError` = one IPC boundary error, all turn boundaries logged; modules wav/http/stt/tts/chat/pipeline/prompt/agent/{tools,text,filters}/commands/config/logging, lib.rs wiring-only; 9 store tools via `store_tool!`; playLoop drain deadlock fixed (settled vs drained, regression-tested); registry test walks all of src/; cargo 30+ tests green (SSE table, splitter, wav, pipeline, sidecar stubs, fakes), clippy -D warnings clean |
| Model server (sixpath) | **running + benchmarked** | pinned CUDA llama.cpp in Docker, Empero Qwen3.8-9B distil, loopback :8091 — ADR-006 |
| omp on sixpath | **installed + rpc verified** | v18.12.6, provider `llama-server` → :8091 |
| Assistant day-management | **SQLite + 9 agent tools + alarms + wake word (ADR-009)** | `assistant.rs` (tasks/events/memories/alarms, local SQLite) + rig tools; 20 s alarm scheduler speaks proactively (verified live); wake word ATTEMPTED AND REVERTED (ADR-009: three architectures failed to capture live speech; streaming EOU child produced zero output via IPC feed) — revisit only with server-side streaming partials |
| Agent layer | **rig 0.45 + SearXNG deployed (ADR-007); forced tool choice + prompt v2 (ADR-011, 2026-10-26)** | `app/src-tauri/src/agent.rs`: web_search/fetch_page/current_time + 9 day tools. Day-management bug root-caused and fixed: the distil narrated actions ("I've set an alarm… ID 1001" — hallucinated) without emitting tool_calls (5/5 failures with the old prompt, thinking off); now `tool_choice: Required` on routed turns (3/3 live, `live_tool_round::adds_task_via_tool`), system prompt v2 (tool-forward, no id read-back), ThinkFilter strips leaked think tags from speech, duplicate sentences emitted once, `fire_due_alarms` compares instants not strings (Z-stamped stamps fired hours off — regression-tested). Live test needs only the 18091 tunnel; `HINATA_AGENT=0` falls back |
| Audio hot path | **raw binary IPC + off-main-thread commands (2026-10-25, ADR-010; second sweep same day)** | capture worklet converts to int16 per chunk and transfers; partials/final post raw PCM via binary invoke (was: `Array.from` JSON ≈ 1.5 MB string per 800 ms partial); `stt_final` = one IPC crossing (merged old write_last_utt+transcribe; diagnostic wav saved on its own thread); `tts_speak` returns raw WAV bytes → Blob URL playback (was: base64 + data-URL; URL revoked on finish/barge-in); all blocking commands async + `spawn_blocking` (were: main-thread, verified via tauri-macros); shared reqwest clients (blocking + async, keep-alive); SSE parsed on bytes with zero per-line allocs + dead full-text accumulator removed; chat events sent by move (no per-token clone); `post_wav` takes the owned buffer (one less full-WAV memcpy per call); splitter scan-offset (no per-token rescan); tokio runtime pinned to 2 workers; `current_time` uses chrono (no `date` fork); app_log keeps an open BufWriter; kokoro sidecar writes chunks incrementally (no full-audio concatenate, serve-protocol verified); history IPC bounded to last 100 turns; engines stay warm sidecars, not embedded (ADR-010); **selftest now opt-in: `HINATA_SELFTEST=1`**. Deliberately untouched: SQLite indexes (tiny tables), per-turn rig agent build (~µs vs 700 ms turns), CSS orb animations (presence-first UI), e2e harnesses (measurement semantics) |
| hinata-server (sixpath) | not started | Stage 2 |
| Protocol (discovery/pairing/WSS) | spec only (docs/protocol.md) | Stage 3 |
| iPhone PWA (`web/`) | not started | Stage 4 |
| mkcert CA | CA created; system trust pending (optional, one interactive sudo) | Stage 4 |
| Tests (unit/integration/e2e) | not started | per-stage from Stage 1 |
| CI (mac + linux matrix) | not started | Stage 5 |

## Measured baselines (2026-10-24, do not re-derive)

- **STT (Mac M4, Metal)**: 3.59 s utterance → transcript in **0.29 s wall
  including model load** (`parakeet-cli transcribe --model … --input …`).
  Transcript: "Hello Hinada, this is a test…" (synthesized `say` voice;
  proper noun slightly off — retest with real mic in Stage 1).
- **Chat LLM (sixpath, llama.cpp CUDA server, Empero Qwen3.8-9B distil
  Q4_K_M)**: first token **0.03–0.05 s** warm (prompt cache),
  **86–90 tok/s**, VRAM chat + Memory V1 embedding ≈ **5,967 MiB** of
  8,192. Endpoint `http://127.0.0.1:8091/v1`, model id
  `qwen3.8-9b-distill-q4km`. Reasoning arrives separately in
  `message.reasoning_content`; `message.content` is TTS-clean.
- **omp rpc over SSH from Mac** (distil via llama-server): agent_start
  0.20 s → first content delta **4.29 s** → done **4.71 s** (2.41 s when
  served via Ollama+llama3.1 earlier). Overhead = omp startup + ~2k-token
  system prompt + distil reasoning phase ⇒ **chat must bypass omp**; raw
  server first token is 0.05 s. Event schema: `ready → response(ack) →
  agent_start → turn_start → message_start → message_update* → message_end
  → turn_end → agent_end → prompt_result → session_settled`.
- **TTS deep-dive (2026-10-25)**: Kokoro-82M is the quality winner; the
  runtime was the problem. Measured on the M4: onnx int8 CPU 2.3–2.9
  s/sentence (fails budget); onnx **CoreML EP crashes** (dynamic-shape TopK);
  **MLX bf16 on GPU: 0.44 s for a 5.5 s sentence (~12× realtime)** — beats
  `say` while sounding dramatically more natural. `af_heart` = flagship
  female voice. Gotchas: mlx_audio prints stray lines to **stdout** (both
  e2e and the Rust engine must match responses by request id); first
  generation costs 4–12 s (graph compile + voice fetch) → warmed at app
  startup. `say` stays as bootstrap fallback (voice.md).
- **E2E voice loop (Mac, `bun e2e/run.mjs 20 [--kokoro]`)** — end-of-speech →
  first audio over real engines (WAV→parakeet→chat→TTS):
  - **Kokoro MLX (current default): median 900 ms, p10 615 ms, 20/20 PASS**;
    per-sentence synth 287–628 ms. (Max 8.7 s = run #1 one-time warmup,
    absorbed by the app's startup warmup thread in real use.)
  - `say` engine (previous default): median 900 ms, p10 750 ms, max 1243 ms,
    20/20 PASS. Compact voices sound robotic (user rejected); a Premium
    voice download would improve it, but Kokoro MLX already wins.
  - Kokoro onnx-int8-CPU (retired): median 2872 ms — failed the budget.
- **App release binary**: 5.25 MB (AC < 15 MB, models excluded).
- **Distil reasoning quirk**: without `chat_template_kwargs
  {enable_thinking:false}` the model burns its whole token budget on
  `reasoning_content` before any spoken content; `reasoning_budget:0` and
  `/no_think` do NOT work on this deployment — only chat_template_kwargs.
- For reference (now-retired Ollama path): qwen3.5:4b 98.8 tok/s,
  llama3.1:8b 76.6 tok/s.

## Known broken / pending (user actions only, none block Stage 2)

0. **Relaunch the .app to pick up the 2026-10-27 architecture build** — quit
   and reopen `src-tauri/target/release/bundle/macos/hinata.app` (rebuild
   first: `bun tauri build`; the dmg step fails under automation, the `.app`
   is fine). This build carries the user-visible fixes: the capsule is a
   **normal window** (alwaysOnTop removed — it goes behind other apps), the
   **playLoop drain deadlock** is fixed (replies no longer stick the orb in
   "speaking"; turns commit and history saves), and every turn boundary now
   logs to /tmp/hinata-app.log (stt final/partial, chat invoke, engine turn
   start) so a dead turn is diagnosable. Give the mic one tap after relaunch
   (PTT + partials; needs the usual TCC tap).

1. **In-app mic test needs a human tap** — two root causes found and fixed:
   (a) TypeError: WKWebView hides `navigator.mediaDevices` without
   `NSMicrophoneUsageDescription` → added `app/src-tauri/Info.plist`;
   (b) "NotAllowedError": the **dev** binary (`target/debug/hinata`, bare
   unsigned) has its mic request TCC-attributed to the launching terminal —
   wry grants WebKit-level permission, but macOS TCC denies. Fix = run the
   real bundle: `bun tauri build` (dmg step fails under automation; the
   `.app` in `src-tauri/target/release/bundle/macos/` is fine) and
   `open hinata.app`; `tccutil reset Microphone com.hinata.mac` clears
   stale denials. Bundled app verified: selftest TOTAL 1556 ms.
2. **mkcert system trust on Mac** — CA created; one interactive sudo,
   optional until Stage 4.
3. **GLM API key for omp** — deferred; omp uses the local distil today.
4. **Disk reclaim (optional)**: ~8.8 GB of now-unused Ollama blobs in
   `~/.ollama/models` on sixpath.
5. Kokoro does not meet the voice budget on CPU (measured) — quality
   tuning is a later optimization, not a breakage.

## Verified facts (do not re-derive)

### In-app self-test (added `selftest` + `log_line` Tauri commands, app writes /tmp/hinata-app.log)

Backend pipeline inside the real app (dev build): STT 314–528 ms,
chat first token 58–88 ms, first sentence 336–440 ms, TTS synth 385–564 ms,
**TOTAL 1141–1430 ms** (budget 2500). TTS in selftest writes to file only —
no audio on startup.

## Verified facts (do not re-derive)

- `ssh sixpath@192.168.254.13` works passwordless from the Mac; sudo needs
  a password, but nothing requires it anymore (Docker stack auto-starts;
  ollama system service already disabled/inactive).
- sixpath is a user-controlled VM (Pop!_OS 24.04), 16 cores, 31 GB RAM,
  RTX 3080 Laptop 8 GB, Python 3.12, Docker + Compose v5.6 working; unrelated `companyos-*` containers run there — **port 8080
  is taken by companyos-envoy; the model server uses 8091**.
- Model server: `~/Apps/empero-ai-qwen3.8` (compose pinned image
  `ghcr.io/ggml-org/llama.cpp:server-cuda`, model
  `models/Qwen3.8-9B-Q4_K_M.gguf` 5.78 GB, `restart: unless-stopped` ⇒
  survives reboot; lifecycle via `scripts/service.sh {up|down|status|…}`;
  knobs in `.runtime.env`, incl. `LLAMA_PORT=8091`).
- `~/Apps/empero-ai-qwen3-embedding-0.6b` = Memory V1 embedding model,
  already GPU-resident (~932 MiB) — reuse for Stage 2 MemoryStore.
- Mac: Apple M4 (16 GB), brew + bun + ffmpeg + cmake + mkcert installed,
  parakeet.cpp built at `parakeet.cpp/` (build/examples/cli/parakeet-cli).
- parakeet.cpp gotchas: needs `git submodule update --init --recursive`;
  Metal flag is **`-DPARAKEET_GGML_METAL=ON`** (plain GGML_METAL is FORCE-
  overwritten); CLI is subcommand-based (`transcribe|vad|bench|…`).
- omp models.yml schema: `models` entries must be **objects** (`- id: …`),
  `api:` required at provider level; `--model llama-server/<id>` selects.
- omp rpc: stdin must stay open for the whole turn; wrap in `stdbuf -oL`
  when piping to a file; `--no-session` for ephemeral runs.
- Empero distil reasoning: ~200 reasoning tokens precede even short answers
  (`reasoning_content`); cap `max_tokens` on the voice path.

## Next

Stage 1 is built and machine-verified end to end; the two outstanding ACs
are human checks (mic PTT quality, barge-in feel). Stage 2 of
[TODO.md](TODO.md): hinata-server on sixpath (Bun, HTTP+WSS, MemoryStore
with the empero embedding model already on the GPU, omp task delegation,
persistence).
