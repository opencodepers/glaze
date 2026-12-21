#!/usr/bin/env bash
# Measure full evaluation against incremental evaluation on one fixed graph.
# Usage: scripts/bench_incremental.sh [size] [runs]
set -euo pipefail
cd "$(dirname "$0")/.."
SIZE="${1:-512}"
RUNS="${2:-7}"
mkdir -p benchmarks
cargo run --quiet --release -p glaze-cli --example bench_incremental -- --size "$SIZE" --runs "$RUNS" | tee "benchmarks/incremental-v1.5.0.json"
