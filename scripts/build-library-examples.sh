#!/usr/bin/env bash
# Regenerate examples/library from built-in presets. The .glaze files are generated
# demo data, not hand-authored materials. Run from the repository root after a build.
set -euo pipefail
BIN="${GLAZE_BIN:-./target/release/glaze}"
OUT="${1:-examples/library}"
mkdir -p "$OUT"
"$BIN" new "$OUT/brick_sample.glaze" --preset brick_wall --resolution 256
"$BIN" new "$OUT/painted_metal_sample.glaze" --preset painted_metal --resolution 256
"$BIN" new "$OUT/wood_sample.glaze" --preset wood_planks --resolution 256
"$BIN" new "$OUT/terrain_sample.glaze" --preset terrain_material --resolution 256
echo "Wrote 4 generated library example projects in $OUT"
