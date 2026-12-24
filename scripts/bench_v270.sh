#!/usr/bin/env bash
# One-command v2.7.0 benchmark harness (4096 px timings, peak RSS and single-pass
# versus tiled/streaming equality on the current VM).
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/bench_v270.py "$@"
