#!/usr/bin/env bash
# One-command v2.8.0 benchmark harness: 4096 px streamed map output peak RSS and
# wall time against the v2.7.0 baseline, plus image decode cache hit/miss timings.
set -euo pipefail
cd "$(dirname "$0")/.."
exec python3 scripts/bench_v280.py "$@"
