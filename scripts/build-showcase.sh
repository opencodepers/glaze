#!/usr/bin/env bash
# Rebuild the complete showcase in examples/renders from the real Glaze binaries.
# Preset/node/library renders need no GPU. Editor screenshots come from the real
# glaze-app window under Xvfb with Mesa llvmpipe (software Vulkan) or an existing DISPLAY.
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
for id in brick_wall wood_planks rusted_metal concrete fabric_weave cobblestone worn_pavement terrazzo_tiles deco_starburst painted_metal engine_trim layered_stone_wall terrain_material laminated_floor brushed_steel cast_iron copper_patina sandstone marble oak_parquet burlap velvet asphalt mossy_ground enamel_paint comic_ink; do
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

# v1.8.0 example material (not one of the 26 built-in presets): curve, path and tile nodes.
for id in curve_paths; do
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

# v2.2.0 example materials (iteration/scatter/scripting and 3D/volumetric/mesh AO).
for id in v220_scripted_cells v220_volumetric; do
  render_material "$id"
done

# v2.3.0 example materials (Designer filters and OBJ mesh AO bake).
for id in v230_filters v230_mesh_bake; do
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

# Library example renders. The library cache is prewarmed with real base-colour
# renders so the editor Library screenshot can load cached thumbnails at once.
LIB_SOURCE="$PWD/examples/library"
LIB_CACHE="${TMPDIR:-/tmp}/glaze-showcase-library-$$"
rm -rf "$LIB_CACHE"
echo "== library examples and thumbnail cache"
"$BIN" library scan "$LIB_SOURCE" --library "$LIB_CACHE"
"$BIN" library thumbnails --library "$LIB_CACHE" --size 128
rm -rf examples/renders/library
mkdir -p examples/renders/library
for project in examples/library/*.glaze; do
  stem="$(basename "$project" .glaze)"
  echo "== library ${stem}"
  "$BIN" preview "$project" \
    --out "examples/renders/library/${stem}.png" \
    --mode tiled \
    --map basecolor \
    --size 512
  count=$((count + 1))
done

echo "Showcase built: ${count} preset/node/library top-level PNG renders plus 26 map sets in examples/renders/ (18 editor screenshots follow)."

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

# Produce a real batch report so the Batch panel screenshot shows real finished statuses.
if [ -f examples/batch/jobs.json ]; then
  echo "== batch example jobs"
  "$BIN" batch run examples/batch/jobs.json --jobs 2
fi
export GLAZE_LIBRARY_SOURCE="$LIB_SOURCE"
export GLAZE_LIBRARY_DIR="$LIB_CACHE"
export GLAZE_BATCH_FILE="$PWD/examples/batch/jobs.json"
# Seed an isolated state folder so the History screenshot shows a real recovery
# notice and real recent graph entries without touching the user's own state.
STATE_DIR="$(mktemp -d)"
cp examples/materials/brick_wall.glaze "$STATE_DIR/recovery.glaze"
printf '{"original_path":null,"name":"Brick Wall (unsaved)","saved_at":1797811200}' > "$STATE_DIR/recovery.json"
printf '[{"path":"%s/examples/materials/brick_wall.glaze","name":"Brick Wall","opened_at":1797811200},{"path":"%s/examples/materials/marble.glaze","name":"Marble","opened_at":1797811000}]' "$PWD" "$PWD" > "$STATE_DIR/recent.json"
export GLAZE_STATE_DIR="$STATE_DIR"

echo "== editor screenshots (glaze-app under ${DISPLAY:-Xvfb})"
for spec in \
  "editor-open:brick_wall:open:" \
  "editor-light:brick_wall:open:light" \
  "editor-dark:brick_wall:open:dark" \
  "editor-node-edit:brick_wall:edit:" \
  "editor-export:brick_wall:export:" \
  "editor-export-panel:engine_trim:export:" \
  "editor-errors:starter:errors:" \
  "editor-masks:worn_pavement:open:" \
  "editor-scatter:terrazzo_tiles:open:" \
  "editor-layers:painted_metal:layers:" \
  "editor-post:painted_metal:post:" \
  "editor-groups:terrain_material:groups:" \
  "editor-plugins:terrain_material:plugins:" \
  "editor-library:brick_wall:library:" \
  "editor-batch:brick_wall:batch:" \
  "editor-packs:brick_wall:packs:" \
  "editor-shape:brick_wall:shape:" \
  "editor-history:brick_wall:history:" \
  "editor-preview3d-dark:engine_trim:preview3d:dark" \
  "editor-preview3d-light:engine_trim:preview3d:light" \
  "editor-channels-dark:engine_trim:channels:dark" \
  "editor-channels-light:engine_trim:channels:light"; do
  IFS=: read -r name preset view theme <<< "$spec"
  echo "-- ${name}.png (preset ${preset}, view ${view}${theme:+, theme ${theme}})"
  if [ -n "$theme" ]; then
    "${EDITOR_RUN[@]}" --preset "$preset" --view "$view" --theme "$theme" \
      --size 1280x800 --screenshot "examples/renders/${name}.png"
  else
    "${EDITOR_RUN[@]}" --preset "$preset" --view "$view" \
      --size 1280x800 --screenshot "examples/renders/${name}.png"
  fi
  test -s "examples/renders/${name}.png"
done

# Keep the generated batch report and outputs out of the repository tree.
rm -f examples/batch/batch-report.json
rm -rf batch-out examples/batch/batch-logs "$LIB_CACHE" "$STATE_DIR"
echo "Editor screenshots built: editor-open.png, editor-light.png, editor-dark.png, editor-node-edit.png, editor-export.png, editor-export-panel.png, editor-errors.png, editor-masks.png, editor-scatter.png, editor-layers.png, editor-post.png, editor-groups.png, editor-plugins.png, editor-library.png, editor-batch.png, editor-packs.png, editor-shape.png, editor-history.png, editor-preview3d-dark.png, editor-preview3d-light.png, editor-channels-dark.png, editor-channels-light.png"
