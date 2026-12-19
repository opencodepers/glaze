#!/usr/bin/env bash
# Benchmark evaluation and wgpu lit preview on the current machine.
# All numbers are single runs on whatever adapter wgpu picks. If the adapter is
# llvmpipe, the numbers are software rasteriser (CPU) numbers, not hardware GPU numbers.
set -euo pipefail
cd "$(dirname "$0")/.."

SIZES="${SIZES:-512,1024}"
PREVIEW_SIZE="${PREVIEW_SIZE:-768}"
BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli
fi

"$BIN" bench --size "$SIZES" --preview-size "$PREVIEW_SIZE" "$@"
