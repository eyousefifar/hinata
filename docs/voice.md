# Voice — STT and TTS on the Mac

All speech runs on the M4. LAN only. English-first.
A Linux (sixpath CUDA) deployment of both engines lives at the bottom.

## STT — parakeet.cpp (decided; ADR-004)

[mudler/parakeet.cpp](https://github.com/mudler/parakeet.cpp): GGML port of
NVIDIA Parakeet. Faster and smaller than whisper.cpp, identical accuracy to
NeMo, Metal acceleration on Apple Silicon. Prebuilt GGUF weights:
`mudler/parakeet-cpp-gguf` (Hugging Face).

- Model: **Parakeet TDT 1.1B q8_0** (accuracy upgrade after user reports of
  missed words on 0.6B; measured 2026-10-25: e2e median 1099 ms, STT step
  327–430 ms on M4 Metal). 0.6B v2 remains available
  (`models/tdt-0.6b-v2-q8_0.gguf`, ~2× faster, slightly less accurate) —
  pick via `HINATA_STT_MODEL`.
- Input: 16 kHz mono PCM. The Tauri app captures 16 kHz mono int16 directly.
  Capture constraints: `echoCancellation: true`, **noiseSuppression and
  autoGainControl OFF** — NS/AGC distort speech before the ASR sees it.
- Drive: sidecar binary `parakeet-cli transcribe --model … --input …`;
  paths overridable with `HINATA_STT_CLI` / `HINATA_STT_MODEL` (used for
  the Linux CUDA build). Batch-per-utterance fits push-to-talk.
- Budget: 5 s utterance in ≤ 250 ms was the 0.6B stretch goal; 1.1B trades
  ~200 ms for accuracy — real-mic accuracy check pending (human).

## TTS — Kokoro-82M (ONNX)

- Runtime: python sidecar (`uv`-managed) with `kokoro-onnx`; model ~330 MB
  int8 + voices bin. 24 kHz output PCM.
- Why a python sidecar: Kokoro needs espeak/misaki phonemization; the ONNX
  python path is maintained and quick to wire. Rust `ort` port is a later
  optimization, behind the same `TtsEngine` trait.
- Streaming: LLM deltas accumulate; a sentence splitter (regex on `.!?\n`
  with min length 40 chars) releases sentences to TTS; each sentence's PCM
  goes out as binary frames and plays immediately. First audio target
  ≤ 400 ms after first sentence end.
- Voice: default `af_heart`; configurable in settings.
- Fallback engine: `say` (macOS) for bootstrap demos before Kokoro lands.

## Capture and playback rules

- iPhone → Mac: raw PCM16 16 kHz frames over WSS in v1 (LAN bandwidth is
  free; 256 kbps is nothing). Opus encoding is a v2 optimization.
- Mac → iPhone: 24 kHz PCM frames, played via WebAudio buffer scheduling.
- Barge-in: `barrier` event → stop TTS synthesis subprocess, cancel LLM
  stream, client drops its playback queue. Target ≤ 200 ms to silence.
- Echo: Mac speaker path uses its own mic only for Mac-native sessions;
  iPhone sessions are acoustically separate (phone mic, phone speaker), so
  no AEC needed in v1. Revisit if Mac speakerphone mode is added.
- VAD (Stage 5): silero-vad ONNX in the Mac app turns held-PTT into
  auto end-of-utterance. Push-to-talk stays the default.

## Linux (sixpath RTX 3080) — same engines, CUDA

Deployed 2026-10-25 at `~/Apps/hinata-voice/`. No torch anywhere.

- **TTS = [Kokoros](https://github.com/lucasjinreal/Kokoros) (Rust, `ort`
  + CUDA EP + `espeak-rs` G2P)** — chosen after studying
  remsky/Kokoro-FastAPI (GPU path is torch-based → rejected) and Kokoros.
  - `koko stream`: stdin lines → WAV on stdout, persistent process,
    CUDA-resident. **5 sentences generated in ≈0.3 s of GPU time**
    (3.28 s wall total incl. load + sleep) — order-of-magnitude headroom.
  - `koko openai`: same binary serves an OpenAI-compatible HTTP endpoint
    (`/audio/speech`) — the shape hinata-server (Stage 2) will call.
  - Environment: `source ~/Apps/hinata-voice/koko-env.sh` (sets `KOKO`
    and `LD_LIBRARY_PATH` for ort CUDA libs + pip-wheel cuDNN/cuBLAS +
    userland-extracted libpcaudio/libsonic — no sudo used anywhere).
  - Dead ends measured, do not revisit: kokoro-onnx on CoreML EP (crash),
    on CUDA EP via python (segfault), int8 on CUDA (ConvInteger
    unimplemented). Python ORT path is retired; Rust only on Linux.
- **STT = parakeet.cpp `-DGGML_CUDA=ON`** (same CLI as Mac):
  3.6 s utterance in **0.62 s wall incl. per-run load** on the 3080
  (0.6B q8; process-spawned — a persistent wiring can go lower).
  Model + build at `~/Apps/hinata-voice/parakeet.cpp`.
- VRAM ledger on the 8 GB card: llama.cpp distil 5.85 GB + embeddings
  ~0.9 GB + Kokoro CUDA ~0.6 GB ≈ 7.4 GB — voice and LLM coexist; run
  STT on the Mac (its job anyway) to stay safe.
- Building kokoros from source (bindgen needs libclang): `pip install
  libclang` into any venv + `LIBCLANG_PATH=<venv …/clang/native>
  BINDGEN_EXTRA_CLANG_ARGS="-I$(gcc -print-file-name=include) -I/usr/include"
  RUSTFLAGS="-L <userlibs dir>" cargo build --release -p koko
  --features kokoros/cuda`. libpcaudio/libsonic extracted from Ubuntu
  .debs (`apt-get download`, `dpkg -x`) with `.so` symlinks added.
