#!/usr/bin/env bash
# Regenerate docs/NODES.md from the node registry in glaze-core.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli
fi

mkdir -p docs
"$BIN" nodes --markdown > docs/NODES.md
echo "wrote docs/NODES.md ($(grep -c '^### ' docs/NODES.md) node sections)"
