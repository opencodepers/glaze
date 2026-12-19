#!/usr/bin/env bash
# Rebuild every showcase asset in examples/renders/ from the fourteen built-in presets,
# the new-node demo projects in examples/nodes/ and the native editor.
#
# Outputs per preset (under examples/renders/):
#   <preset>_lit.png     lit PBR preview (wgpu shader over the 2x2 tiled maps)
#   <preset>_tiled.png   2x2 tiled base colour
#   <preset>_graph.png   node graph illustration
#   <preset>/            full map set (7 PNG maps, previews and manifest.json)
#
# Node demo renders (one .glaze per new v0.3.0 node under examples/nodes/):
#   node_<id>.png         2x2 tiled preview of that node's demo project
#
# Editor screenshots (real frames captured by the native glaze-app window):
#   editor-open.png       brick_wall loaded in the editor
#   editor-node-edit.png  a node added, connected and its parameter edited
#   editor-export.png     the export interchange panel over the graph (Brick Wall)
#   editor-export-panel.png  the export interchange panel on Engine Trim
#   editor-errors.png     error list linked to material.roughness
#   editor-masks.png      worn_pavement open, with the mask nodes visible
#   editor-scatter.png    terrazzo_tiles open, with tile/scatter nodes visible
#   editor-layers.png     painted_metal open with the layer stack visible
#   editor-post.png       painted_metal open with post nodes visible
#   editor-groups.png     terrain_material open with the Groups panel and group nodes
#   editor-plugins.png    the Plugins panel with the installed example plugin
#
# Environment:
#   MAP_SIZE=512      map resolution
#   PREVIEW_SIZE=768  lit preview size
#   GLAZE_BIN=...     path to the glaze binary (default target/release/glaze)
#   GLAZE_APP_BIN=... path to the glaze-app binary (default target/release/glaze-app)
#   DISPLAY=...       existing X display for the editor; when unset the editor runs
#                     through xvfb-run (needed on headless CI machines)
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
for id in brick_wall wood_planks rusted_metal concrete fabric_weave cobblestone worn_pavement terrazzo_tiles deco_starburst painted_metal engine_trim layered_stone_wall laminated_floor terrain_material; do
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

# Renders for every demo node project (v0.3.0 mask/generator/shape nodes and v0.4.0 post nodes).
for project in examples/nodes/*.glaze; do
  id="$(basename "$project" .glaze)"
  echo "== node ${id}"
  "$BIN" preview "$project" \
    --out "examples/renders/node_${id}.png" \
    --mode tiled \
    --map basecolor \
    --size 512
  count=$((count + 1))
done

echo "Showcase built: ${count} preset/node top-level PNG renders plus 14 map sets in examples/renders/ (11 editor screenshots follow)."

# Editor screenshots from the native glaze-app window (wgpu + egui). On headless
# Linux these run under Xvfb with the Mesa llvmpipe software Vulkan adapter.
APP_BIN="${GLAZE_APP_BIN:-target/release/glaze-app}"
if [ ! -x "$APP_BIN" ]; then
  cargo build --release -p glaze-app
fi
if [ -n "${DISPLAY:-}" ]; then
  EDITOR_RUN=("$APP_BIN")
elif command -v xvfb-run >/dev/null 2>&1; then
  EDITOR_RUN=(xvfb-run -a -s "-screen 0 1280x800x24" "$APP_BIN")
else
  echo "No DISPLAY and no xvfb-run: skipping editor screenshots." >&2
  exit 1
fi
echo "== editor screenshots (glaze-app under ${DISPLAY:-Xvfb})"
for spec in \
  "editor-open:brick_wall:open" \
  "editor-node-edit:brick_wall:edit" \
  "editor-export:brick_wall:export" \
  "editor-export-panel:engine_trim:export" \
  "editor-errors:starter:errors" \
  "editor-masks:worn_pavement:open" \
  "editor-scatter:terrazzo_tiles:open" \
  "editor-layers:painted_metal:layers" \
  "editor-post:painted_metal:post" \
  "editor-groups:terrain_material:groups" \
  "editor-plugins:terrain_material:plugins"; do
  IFS=: read -r name preset view <<< "$spec"
  echo "-- ${name}.png (preset ${preset}, view ${view})"
  "${EDITOR_RUN[@]}" --preset "$preset" --view "$view" \
    --size 1280x800 --screenshot "examples/renders/${name}.png"
  test -s "examples/renders/${name}.png"
done
echo "Editor screenshots built: editor-open.png, editor-node-edit.png, editor-export.png, editor-export-panel.png, editor-errors.png, editor-masks.png, editor-scatter.png, editor-layers.png, editor-post.png, editor-groups.png, editor-plugins.png"
