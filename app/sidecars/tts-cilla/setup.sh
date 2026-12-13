#!/usr/bin/env bash
# Install the Cilla Lite runtime and download the gated model once.
# Token: HINATA_HF_TOKEN_FILE (default ~/hf_access_token) or HF_TOKEN.
set -euo pipefail
cd "$(dirname "$0")"

TOKEN_FILE="${HINATA_HF_TOKEN_FILE:-$HOME/hf_access_token}"
if [[ -z "${HF_TOKEN:-}" && -f "$TOKEN_FILE" ]]; then
  export HF_TOKEN="$(cat "$TOKEN_FILE")"
fi
if [[ -z "${HF_TOKEN:-}" ]]; then
  echo "No HF token. Set HF_TOKEN or HINATA_HF_TOKEN_FILE, and accept the model terms." >&2
  exit 1
fi

uv venv .venv
uv pip install --python .venv/bin/python \
  "pocket-tts @ git+https://github.com/mallahyari/pocket-tts@main" \
  numpy scipy huggingface_hub

.venv/bin/python - <<'PY'
from pathlib import Path
from huggingface_hub import hf_hub_download
repo = "mehdi-hf/cilla-lite"
out = Path("model")
out.mkdir(exist_ok=True)
for name in [
    "speak_fa.py",
    "normalize_fa.py",
    "config.yaml",
    "tokenizer.model",
    "model.safetensors",
    "prompts/voice1.wav",
    "prompts/voice2.wav",
]:
    print("fetch", name)
    hf_hub_download(repo, name, local_dir=str(out))
PY

echo "Cilla Lite ready in $(pwd)/model"
echo "Run: .venv/bin/python speak_cilla.py --serve --voice prompts/voice1.wav"
