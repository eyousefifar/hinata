#!/usr/bin/env bash
# Build the tinyasr sidecar. Requires network for the pinned git dependency.
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release
echo "built $(pwd)/target/release/tinyasr-sidecar"
