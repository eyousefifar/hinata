#!/usr/bin/env bash
# Install faster-whisper + audio deps. The model downloads on first run.
set -euo pipefail
cd "$(dirname "$0")"
uv venv .venv
uv pip install --python .venv/bin/python faster-whisper soundfile scipy
echo "ready: .venv/bin/python transcribe_whisper.py --serve --model large-v3-turbo"
