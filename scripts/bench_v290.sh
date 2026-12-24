#!/usr/bin/env bash
# One-command v2.9.0 benchmark harness: streamed batch, queue and export at
# 2048/4096 px with peak RSS, spill bytes, queue log files and SHA-256 pins.
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/bench_v290.py "$@"
