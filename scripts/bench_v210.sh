#!/usr/bin/env bash
# One-command v2.1.0 benchmark harness (wall time and peak RSS on the current VM).
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/bench_v210.py "$@"
