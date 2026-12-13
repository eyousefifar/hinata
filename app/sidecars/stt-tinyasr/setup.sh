#!/usr/bin/env bash
# Download the tinyasr en-fa model + VAD and build the sidecar.
set -euo pipefail
cd "$(dirname "$0")"

ROOT="$(cd ../../.. && pwd)"
mkdir -p "$ROOT/models"
for f in en-fa.tzf.gz silero_vad.onnx.gz; do
  if [[ ! -f "$ROOT/models/$f" ]]; then
    echo "download $f"
    curl -fL "https://raw.githubusercontent.com/dkaraush/tinyasr/main/models/$f" \
      -o "$ROOT/models/$f"
  fi
done

cargo build --release
echo "ready: $(pwd)/target/release/tinyasr-sidecar"
echo "models: $ROOT/models/en-fa.tzf.gz $ROOT/models/silero_vad.onnx.gz"
