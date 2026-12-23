#!/usr/bin/env bash
# One-command v2.6.0 benchmark harness (wall time and peak RSS on the current VM).
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/bench_v260.py "$@"
