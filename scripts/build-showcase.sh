#!/usr/bin/env bash
# Rebuild every showcase asset in examples/renders/ from the six built-in presets.
#
# Outputs per preset (under examples/renders/):
#   <preset>_lit.png     lit PBR preview (wgpu shader over the 2x2 tiled maps)
#   <preset>_tiled.png   2x2 tiled base colour
#   <preset>_graph.png   node graph illustration
#   <preset>/            full map set (7 PNG maps, previews and manifest.json)
#
# Environment:
#   MAP_SIZE=512      map resolution
#   PREVIEW_SIZE=768  lit preview size
#   GLAZE_BIN=...     path to the glaze binary (default target/release/glaze)
#   VK_ICD_FILENAMES / VK_DRIVER_FILES: set these on headless machines using
#     Mesa llvmpipe (see docs/PERFORMANCE.md). The lit previews need a Vulkan or
#     other wgpu adapter; on the benchmark VM that adapter is llvmpipe (CPU).
set -euo pipefail
cd "$(dirname "$0")/.."

MAP_SIZE="${MAP_SIZE:-512}"
PREVIEW_SIZE="${PREVIEW_SIZE:-768}"
BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli
fi

mkdir -p examples/renders
count=0
for id in brick_wall wood_planks rusted_metal concrete fabric_weave cobblestone; do
  project="examples/materials/${id}.glaze"
  out="examples/renders/${id}"
  echo "== ${id} (maps ${MAP_SIZE}px, lit preview ${PREVIEW_SIZE}px)"
  rm -rf "$out"
  "$BIN" render "$project" \
    --out "$out" \
    --size "$MAP_SIZE" \
    --bit-depth 8 \
    --normal opengl \
    --preview-size "$PREVIEW_SIZE"
  cp "$out/preview_lit.png" "examples/renders/${id}_lit.png"
  cp "$out/preview_tiled.png" "examples/renders/${id}_tiled.png"
  "$BIN" graph "$project" --format png --output "examples/renders/${id}_graph.png"
  count=$((count + 3))
done

echo "Showcase built: ${count} top-level PNG renders plus 6 map sets in examples/renders/."
