#!/usr/bin/env bash
# Capture steps for the Showcase workflow (v1.7 to v2.7 UI screenshots, renders).
set -euo pipefail

# --- Capture 3D preview and Channels panel screenshots ---
(
  set -euo pipefail
  SHOT() { name="$1"; view="$2"; theme="$3"; xvfb-run -a -s "-screen 0 1280x800x24" ./target/release/glaze-app --preset engine_trim --view "$view" --theme "$theme" --size 1280x800 --screenshot "examples/renders/${name}.png"; }
  SHOT editor-preview3d-dark preview3d dark
  SHOT editor-preview3d-light preview3d light
  SHOT editor-channels-dark channels dark
  SHOT editor-channels-light channels light
  for n in editor-preview3d-dark editor-preview3d-light editor-channels-dark editor-channels-light; do test -s "examples/renders/${n}.png"; done
)

# --- Capture v1.7.0 Primer dark and light screenshots (timeline, material library, displaced preview) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT17() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT17 "timeline-${theme}" --open examples/materials/animated_ceramic.glaze --view timeline --theme "$theme"
    SHOT17 "material-library-${theme}" --preset brick_wall --view library --theme "$theme"
    SHOT17 "displaced-preview-${theme}" --open examples/materials/brick_wall.glaze --view preview3d --theme "$theme"
  done
  ls -l assets/screenshots
)

# --- Capture v1.8.0 Primer dark and light screenshots (curve editor, 2D map set, presets) ---
(
  set -euo pipefail
  export GLAZE_REUSE_DIR="$RUNNER_TEMP/glaze-reuse"
  mkdir -p "$GLAZE_REUSE_DIR"
  for f in examples/presets/*.glazepreset; do
    ./target/release/glaze reuse import "$f"
  done
  ./target/release/glaze reuse list
  SHOT18() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT18 "curve-editor-${theme}" --open examples/materials/curve_paths.glaze --view curves --theme "$theme"
    SHOT18 "map-set-preview-${theme}" --open examples/materials/curve_paths.glaze --view preview3d --theme "$theme"
    SHOT18 "presets-${theme}" --open examples/materials/curve_paths.glaze --view presets --theme "$theme"
  done
  ls -l assets/screenshots
)

# --- Capture v1.9.0 Primer dark and light screenshots (evaluation setting, Layers flatten) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT19() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT19 "settings-evaluation-${theme}" --preset marble --view settings --theme "$theme"
    SHOT19 "layers-flatten-${theme}" --preset painted_metal --view layers --theme "$theme"
  done
  ls -l assets/screenshots
)

# --- Capture v2.0.0 Primer dark and light screenshots (packs plugins, render queue, nested groups) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  ./target/release/glaze queue run examples/queue/jobs.json
  LIB20="$RUNNER_TEMP/glaze-lib20"
  rm -rf "$LIB20"
  GLAZE_LIBRARY_DIR="$LIB20" ./target/release/glaze packs install examples/packs/studio
  SHOT20() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT20 "packs-plugins-${theme}" --preset brick_wall --view packs --library-dir "$LIB20" --theme "$theme"
    SHOT20 "queue-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --theme "$theme"
    SHOT20 "groups-nested-${theme}" --preset terrain_material --view groups --theme "$theme"
  done
  rm -rf examples/queue/out examples/queue/jobs.state.json "$LIB20"
  ls -l assets/screenshots
)

# --- Capture v2.1.0 Primer dark and light screenshots (pack verify, queue workers) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  ./target/release/glaze queue run examples/queue/jobs.json --workers 2 --json
  LIB21="$RUNNER_TEMP/glaze-lib21"
  rm -rf "$LIB21"
  GLAZE_LIBRARY_DIR="$LIB21" ./target/release/glaze packs install examples/packs/studio
  SHOT21() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT21 "packs-verify-${theme}" --preset brick_wall --view packs --library-dir "$LIB21" --theme "$theme"
    SHOT21 "queue-workers-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --theme "$theme"
  done
  rm -rf examples/queue/out examples/queue/jobs.state.json "$LIB21"
  ls -l assets/screenshots
)

# --- Capture v2.2.0 Primer dark and light screenshots (scripting, volume, iteration) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT22() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT22 "script-${theme}" --open examples/materials/v220_scripted_cells.glaze --view script --theme "${theme}"
    SHOT22 "volume-${theme}" --open examples/materials/v220_volumetric.glaze --view volume --theme "${theme}" --frames 200
    SHOT22 "iterate-${theme}" --open examples/materials/v220_scripted_cells.glaze --view iterate --theme "${theme}"
  done
  ls -l assets/screenshots
)

# --- Capture v2.4.0 Primer dark and light screenshots (bake panel, queue auth) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT24() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT24 "bake-${theme}" --preset brick_wall --view bake --theme "${theme}"
    SHOT24 "queue-auth-${theme}" --preset brick_wall --view queue --theme "${theme}"
  done
  ls -l assets/screenshots
)

# --- Capture v2.5.0 Primer dark and light screenshots (image input, channel pack, bake to mesh) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT25() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    SHOT25 "image-${theme}" --open examples/materials/v250_image_input.glaze --view image --theme "${theme}"
    SHOT25 "channel-pack-${theme}" --open examples/materials/v250_channel_pack.glaze --view channel-pack --theme "${theme}"
    SHOT25 "meshbake-${theme}" --preset brick_wall --view meshbake --theme "${theme}"
  done
  ls -l assets/screenshots
)

# --- Capture v2.6.0 Primer dark and light screenshots (plugin pack registry, relative image paths) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT26() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  LIB26=$(mktemp -d)
  ./target/release/glaze plugins pack-import examples/packs/studio --library "$LIB26" > /dev/null
  for theme in dark light; do
    SHOT26 "plugins-packs-${theme}" --preset painted_metal --view plugins --library-dir "$LIB26" --theme "${theme}"
    SHOT26 "image-relative-${theme}" --open examples/materials/v260_image_relative.glaze --view image --theme "${theme}"
  done
  rm -rf "$LIB26"
  ls -l assets/screenshots
)

# --- Capture v2.7.0 Primer dark and light screenshots (batch resume and log folder, image help, memory settings) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT27() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  rm -rf target/showcase-batch-logs
  for theme in dark light; do
    SHOT27 "batch-resume-${theme}" --preset brick_wall --view batch --batch-resume --batch-log-dir target/showcase-batch-logs --theme "${theme}"
    SHOT27 "image-help-${theme}" --open examples/materials/v260_image_relative.glaze --view image --theme "${theme}"
    SHOT27 "settings-memory-${theme}" --preset painted_metal --view settings --theme "${theme}"
  done
  ls -l assets/screenshots
)

# --- Capture v2.8.0 Primer dark and light screenshots (settings image cache, queue resume plan and log folder) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-image-cache
  SHOT28() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  rm -rf target/showcase-image-cache target/showcase-queue-logs examples/queue/out examples/queue/jobs.state.json
  mkdir -p target/showcase-image-cache
  GLAZE_IMAGE_CACHE_DIR="$PWD/target/showcase-image-cache" \
    ./target/release/glaze eval examples/materials/v260_image_relative.glaze --size 64 --json >/dev/null
  ./target/release/glaze queue run examples/queue/jobs.json --json >/dev/null
  cp examples/queue/jobs.state.json target/showcase-queue.state.json
  export GLAZE_IMAGE_CACHE_DIR="$PWD/target/showcase-image-cache"
  for theme in dark light; do
    SHOT28 "settings-cache-${theme}" --preset painted_metal --view settings --settings-cache --theme "${theme}"
    cp target/showcase-queue.state.json examples/queue/jobs.state.json
    SHOT28 "queue-resume-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --queue-resume --queue-log-dir target/showcase-queue-logs --theme "${theme}"
    rm -f examples/queue/jobs.state.json
    SHOT28 "queue-resume-default-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --queue-resume --theme "${theme}"
  done
  rm -rf examples/queue/out examples/queue/jobs.state.json target/showcase-queue.state.json target/showcase-queue-logs target/showcase-image-cache
  ls -l assets/screenshots
)

# --- Capture v2.9.0 Primer dark and light screenshots (spill folder settings, real queue logs) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v290-spill target/showcase-v290-queue-logs
  SHOT29() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  rm -rf target/showcase-v290-spill target/showcase-v290-queue-logs examples/queue/out examples/queue/jobs.state.json examples/queue/batch-logs target/showcase-v290-settings.json
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v290-settings.json"
  ./target/release/glaze queue run examples/queue/jobs.json --queue-log-dir target/showcase-v290-queue-logs --json >/dev/null
  cp examples/queue/jobs.state.json target/showcase-v290-custom.state.json
  for theme in dark light; do
    SHOT29 "settings-spill-${theme}" --preset painted_metal --view settings --settings-spill --spill-dir target/showcase-v290-spill --theme "${theme}"
    cp target/showcase-v290-custom.state.json examples/queue/jobs.state.json
    SHOT29 "queue-logs-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --queue-resume --queue-summary --queue-log-dir target/showcase-v290-queue-logs --theme "${theme}"
    rm -f examples/queue/jobs.state.json
    ./target/release/glaze queue run examples/queue/jobs.json --json >/dev/null
    SHOT29 "queue-logs-default-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --queue-resume --queue-summary --theme "${theme}"
    rm -f examples/queue/jobs.state.json
  done
  rm -rf examples/queue/out examples/queue/jobs.state.json examples/queue/batch-logs target/showcase-v290-custom.state.json target/showcase-v290-queue-logs target/showcase-v290-spill target/showcase-v290-settings.json
  ls -l assets/screenshots
)

# --- Capture v3.0.0 Primer dark and light screenshots (threads picker, incremental cache, batch/queue reuse) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v300-cache target/showcase-v300-spill target/showcase-v300-batch-logs target/showcase-v300-queue-logs
  SHOT30() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  rm -rf target/showcase-v300-cache target/showcase-v300-spill target/showcase-v300-batch-logs target/showcase-v300-queue-logs target/showcase-v300-batch-out target/showcase-v300-queue-out examples/queue/out examples/queue/jobs.state.json examples/queue/batch-logs target/showcase-v300-settings.json target/showcase-v300-painted.glaze target/showcase-v300-batch.json
  export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v300-cache"
  export GLAZE_INCREMENTAL_CACHE_MAX_MB=128
  export GLAZE_SPILL_DIR="$PWD/target/showcase-v300-spill"
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v300-settings.json"
  ./target/release/glaze new target/showcase-v300-painted.glaze --preset painted_metal --force >/dev/null
  ./target/release/glaze eval target/showcase-v300-painted.glaze --size 256 --device cpu --threads 2 --json >/dev/null
  python3 - <<'PY'
import json, pathlib
root = pathlib.Path.cwd()
jobs = []
for jid, project, target, fmt, maps in [
    ('brick_gltf_v300', 'brick_wall.glaze', 'gltf', 'png16', ['basecolor','height','normal','roughness','metallic','ao','orm']),
    ('painted_unity_v300', 'painted_metal.glaze', 'unity', 'png8', ['basecolor','normal','orm','height']),
    ('engine_usd_v300', 'engine_trim.glaze', 'usd', 'png8', ['basecolor','height','normal','roughness','metallic','ao']),
]:
    jobs.append({'id': jid, 'project': str(root / 'examples/materials' / project), 'out': str(root / 'target/showcase-v300-batch-out' / jid), 'target': target, 'format': fmt, 'size': 64, 'maps': maps, 'material': True})
(root / 'target/showcase-v300-batch.json').write_text(json.dumps({'jobs': jobs}, indent=2))
PY
  ./target/release/glaze batch run target/showcase-v300-batch.json --threads 2 --logs target/showcase-v300-batch-logs >/dev/null
  ./target/release/glaze batch run target/showcase-v300-batch.json --threads 2 --logs target/showcase-v300-batch-logs >/dev/null
  ./target/release/glaze queue run examples/queue/jobs.json --threads 2 --queue-log-dir target/showcase-v300-queue-logs --json >/dev/null
  ./target/release/glaze queue run examples/queue/jobs.json --threads 2 --queue-log-dir target/showcase-v300-queue-logs --json >/dev/null
  for theme in dark light; do
    SHOT30 "settings-threads-${theme}" --preset painted_metal --view settings --settings-threads --threads 2 --spill-dir target/showcase-v300-spill --theme "${theme}"
    SHOT30 "batch-threads-${theme}" --preset brick_wall --view batch --jobs-file target/showcase-v300-batch.json --batch-log-dir target/showcase-v300-batch-logs --threads 2 --theme "${theme}"
    SHOT30 "queue-threads-${theme}" --preset brick_wall --view queue --queue-file examples/queue/jobs.json --queue-resume --queue-summary --queue-log-dir target/showcase-v300-queue-logs --threads 2 --theme "${theme}"
  done
  rm -rf target/showcase-v300-cache target/showcase-v300-spill target/showcase-v300-batch-logs target/showcase-v300-queue-logs target/showcase-v300-batch-out target/showcase-v300-queue-out target/showcase-v300-batch.json target/showcase-v300-batch-report.json target/batch-report.json examples/queue/out examples/queue/jobs.state.json examples/queue/batch-logs target/showcase-v300-settings.json target/showcase-v300-painted.glaze target/batch-logs
  ls -l assets/screenshots
)

# --- Capture v3.1.0 Primer dark and light screenshots (cache inspector, live render progress, ladder preview) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v310-cache
  SHOT31() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v310-cache"
  export GLAZE_INCREMENTAL_CACHE_MAX_MB=512
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v310-settings.json"
  for theme in dark light; do
    rm -rf target/showcase-v310-cache target/showcase-v310-settings.json
    ./target/release/glaze eval examples/materials/painted_metal.glaze --size 2048 --device cpu --threads 2 --json >/dev/null
    ./target/release/glaze eval examples/materials/engine_trim.glaze --size 256 --device cpu --threads 2 --json >/dev/null
    GLAZE_BENCH_WARM=1 ./target/release/glaze-app --preset painted_metal --bench-ladder-json >/dev/null
    SHOT31 "editor-render-progress-${theme}" --preset painted_metal --view render --threads 2 --theme "${theme}"
    SHOT31 "editor-ladder-${theme}" --preset painted_metal --view ladder --threads 2 --theme "${theme}"
    SHOT31 "cache-inspector-${theme}" --preset painted_metal --view cache --theme "${theme}"
  done
  rm -rf target/showcase-v310-cache target/showcase-v310-settings.json
  ls -l assets/screenshots
)

# --- Capture v3.2.0 Primer dark and light screenshots (Design panel states) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v320-cache
  SHOT32() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v320-cache"
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v320-settings.json"
  for theme in dark light; do
    rm -rf target/showcase-v320-cache target/showcase-v320-settings.json
    SHOT32 "design-empty-${theme}" --preset brick_wall --view design --design-state empty --theme "${theme}"
    SHOT32 "design-loading-${theme}" --preset brick_wall --view design --design-state loading --design-prompt "rusty iron plate" --theme "${theme}"
    SHOT32 "design-error-${theme}" --preset brick_wall --view design --design-state error --theme "${theme}"
    SHOT32 "design-done-${theme}" --preset brick_wall --view design --design-state done --design-prompt "rusty iron plate" --theme "${theme}"
    SHOT32 "design-fallback-${theme}" --preset brick_wall --view design --design-state fallback --theme "${theme}"
    SHOT32 "design-inserted-${theme}" --preset brick_wall --view design --design-state inserted --design-prompt "wet slate roof" --theme "${theme}"
  done
  rm -rf target/showcase-v320-cache target/showcase-v320-settings.json
  ls -l assets/screenshots
)

# --- Capture v3.3.0 Primer dark and light screenshots (Design panel tabs) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v330-cache
  SHOT33() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v330-cache"
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v330-settings.json"
  for theme in dark light; do
    rm -rf target/showcase-v330-cache target/showcase-v330-settings.json target/showcase-v330-library
    SHOT33 "design-browser-${theme}" --preset brick_wall --view design --design-state browser --theme "${theme}" --frames 12
    SHOT33 "design-compare-${theme}" --preset brick_wall --view design --design-state compare --design-prompt "rusty iron with brass rivets" --theme "${theme}" --frames 20
    SHOT33 "design-queue-${theme}" --preset brick_wall --view design --design-state queue --design-prompt "rusty iron plate|blorptastic surface|wet moss|worn brass" --theme "${theme}" --frames 20
    SHOT33 "design-saved-${theme}" --preset brick_wall --view design --design-state saved --design-prompt "rusty iron with brass rivets" --theme "${theme}" --library-dir "$PWD/target/showcase-v330-library" --frames 20
  done
  rm -rf target/showcase-v330-cache target/showcase-v330-settings.json target/showcase-v330-library
  ls -l assets/screenshots
)

# --- Capture v3.4.0 Primer dark and light screenshots (Blend panel and Save as recipe) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots target/showcase-v340-cache
  SHOT34() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v340-cache"
  export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v340-settings.json"
  for theme in dark light; do
    rm -rf target/showcase-v340-cache target/showcase-v340-settings.json "target/showcase-v340-recipes-${theme}"
    mkdir -p "target/showcase-v340-recipes-${theme}"
    export GLAZE_RECIPES_DIR="$PWD/target/showcase-v340-recipes-${theme}"
    SHOT34 "blend-three-${theme}" --preset brick_wall --view design --design-state blend --design-prompt "rusty iron with brass rivets and worn leather" --theme "${theme}" --frames 20
    SHOT34 "blend-four-${theme}" --preset brick_wall --view design --design-state blend --design-prompt "rusty iron with brass rivets, wet slate and copper trim" --theme "${theme}" --frames 20
    SHOT34 "blend-empty-${theme}" --preset brick_wall --view design --design-state blend-empty --theme "${theme}" --frames 12
    SHOT34 "blend-loading-${theme}" --preset brick_wall --view design --design-state blend-loading --theme "${theme}" --frames 12
    SHOT34 "blend-error-${theme}" --preset brick_wall --view design --design-state blend-error --theme "${theme}" --frames 12
    SHOT34 "blend-fallback-${theme}" --preset brick_wall --view design --design-state blend-fallback --theme "${theme}" --frames 20
    SHOT34 "save-recipe-${theme}" --preset brick_wall --view design --design-state save-recipe --theme "${theme}" --frames 20
  done
  rm -rf target/showcase-v340-cache target/showcase-v340-settings.json target/showcase-v340-recipes-dark target/showcase-v340-recipes-light
  unset GLAZE_RECIPES_DIR
  ls -l assets/screenshots
)

# --- Capture v3.5.0 Primer dark and light screenshots (variations, seam proof, export presets) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT35() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    export GLAZE_RECIPE_VARIATIONS_DIR="$PWD/target/showcase-v350-variations-${theme}"
    export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v350-cache-${theme}"
    export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v350-settings-${theme}.json"
    rm -rf "$GLAZE_RECIPE_VARIATIONS_DIR" "$GLAZE_INCREMENTAL_CACHE_DIR" "$GLAZE_SETTINGS_PATH" "target/showcase-v350-library-${theme}"
    SHOT35 "variations-empty-${theme}" --preset brick_wall --view design --design-state variations-empty --theme "${theme}" --frames 20
    SHOT35 "variations-working-${theme}" --preset brick_wall --view design --design-state variations-working --theme "${theme}" --frames 20
    SHOT35 "variations-error-${theme}" --preset brick_wall --view design --design-state variations-error --theme "${theme}" --frames 20
    SHOT35 "variations-done-${theme}" --preset brick_wall --view design --design-state variations-done --theme "${theme}" --frames 24
    SHOT35 "variations-saved-${theme}" --preset brick_wall --view design --design-state variations-saved --theme "${theme}" --library-dir "$PWD/target/showcase-v350-library-${theme}" --frames 24
    SHOT35 "seam-pass-${theme}" --preset deco_starburst --view open --seam-state details --theme "${theme}" --frames 20
    SHOT35 "seam-fail-${theme}" --preset deco_starburst --view open --seam-state fail-details --theme "${theme}" --frames 20
    SHOT35 "export-presets-${theme}" --preset brick_wall --view export --export-state presets --theme "${theme}" --frames 16
    SHOT35 "preset-save-${theme}" --preset brick_wall --view export --export-state preset-save --theme "${theme}" --frames 16
    SHOT35 "preset-saved-${theme}" --preset brick_wall --view export --export-state preset-saved --theme "${theme}" --frames 16
  done
  rm -rf target/showcase-v350-variations-dark target/showcase-v350-variations-light target/showcase-v350-cache-dark target/showcase-v350-cache-light target/showcase-v350-settings-dark.json target/showcase-v350-settings-light.json target/showcase-v350-library-dark target/showcase-v350-library-light
  unset GLAZE_RECIPE_VARIATIONS_DIR GLAZE_INCREMENTAL_CACHE_DIR GLAZE_SETTINGS_PATH
  ls -l assets/screenshots
)

# --- Capture v3.6.0 Primer dark and light screenshots (curve editor, graph tools) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT36() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v360-cache-${theme}"
    export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v360-settings-${theme}.json"
    rm -rf "$GLAZE_INCREMENTAL_CACHE_DIR" "$GLAZE_SETTINGS_PATH"
    SHOT36 "curve-default-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --curve-state default --frames 16
    SHOT36 "curve-edited-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --curve-state edited --frames 16
    SHOT36 "curve-empty-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --curve-state empty --frames 16
    SHOT36 "curve-invalid-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --curve-state invalid --frames 16
    SHOT36 "curve-out-of-range-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --curve-state out-of-range --frames 16
    SHOT36 "graph-tidy-confirm-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --graph-state tidy-confirm --frames 16
    SHOT36 "graph-tidy-done-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --graph-state tidy-done --frames 16
    SHOT36 "graph-unused-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --graph-state unused --frames 16
    SHOT36 "graph-collapse-confirm-${theme}" --open examples/nodes/curve_gradient.glaze --view edit --theme "${theme}" --graph-state collapse-confirm --frames 16
  done
  rm -rf target/showcase-v360-cache-dark target/showcase-v360-cache-light target/showcase-v360-settings-dark.json target/showcase-v360-settings-light.json
  unset GLAZE_INCREMENTAL_CACHE_DIR GLAZE_SETTINGS_PATH
  ls -l assets/screenshots
)

# --- Capture v3.7.0 Primer dark and light screenshots (node previews, levels editor, map histogram) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT37() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v370-cache-${theme}"
    export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v370-settings-${theme}.json"
    rm -rf "$GLAZE_INCREMENTAL_CACHE_DIR" "$GLAZE_SETTINGS_PATH"
    SHOT37 "v370-previews-${theme}" --open examples/materials/painted_metal.glaze --view edit --canvas-preview 96 --theme "${theme}" --frames 20
    SHOT37 "v370-levels-${theme}" --open examples/nodes/post_levels.glaze --view edit --levels-state edited --preview-map height --theme "${theme}" --frames 20
    SHOT37 "v370-histogram-${theme}" --preset brick_wall --view open --preview-map height --theme "${theme}" --frames 20
  done
  rm -rf target/showcase-v370-cache-dark target/showcase-v370-cache-light target/showcase-v370-settings-dark.json target/showcase-v370-settings-light.json
  unset GLAZE_INCREMENTAL_CACHE_DIR GLAZE_SETTINGS_PATH
  ls -l assets/screenshots
)

# --- Capture v3.8.0 Primer dark and light screenshots (flatten stack before/after/refused, group editing) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT38() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v380-cache-${theme}"
    export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v380-settings-${theme}.json"
    rm -rf "$GLAZE_INCREMENTAL_CACHE_DIR" "$GLAZE_SETTINGS_PATH"
    SHOT38 "v380-flatten-before-${theme}" --open examples/materials/painted_metal.glaze --view layers --layers-state before --theme "${theme}" --frames 20
    SHOT38 "v380-flatten-after-${theme}" --open examples/materials/painted_metal.glaze --view layers --layers-state after --theme "${theme}" --frames 20
    SHOT38 "v380-flatten-refused-${theme}" --open examples/materials/painted_metal.glaze --view layers --layers-state refused --theme "${theme}" --frames 20
    SHOT38 "v380-group-edit-${theme}" --open examples/materials/terrain_material.glaze --view groups --group-state editing --canvas-preview off --theme "${theme}" --frames 20
  done
  rm -rf target/showcase-v380-cache-dark target/showcase-v380-cache-light target/showcase-v380-settings-dark.json target/showcase-v380-settings-light.json
  unset GLAZE_INCREMENTAL_CACHE_DIR GLAZE_SETTINGS_PATH
  ls -l assets/screenshots
)

# --- Capture v3.9.0 Primer dark and light screenshots (node profiler: done, sorted, empty, working, error) ---
(
  set -euo pipefail
  mkdir -p assets/screenshots
  SHOT39() {
    name="$1"; shift
    xvfb-run -a -s "-screen 0 1440x900x24" \
      bash scripts/capture-shot.sh "assets/screenshots/${name}.png" \
      ./target/release/glaze-app "$@" \
        --size 1440x900 --screenshot "assets/screenshots/${name}.png"
    test -s "assets/screenshots/${name}.png"
  }
  for theme in dark light; do
    export GLAZE_INCREMENTAL_CACHE_DIR="$PWD/target/showcase-v390-cache-${theme}"
    export GLAZE_SETTINGS_PATH="$PWD/target/showcase-v390-settings-${theme}.json"
    for state in done sorted empty working error; do
      rm -rf "$GLAZE_INCREMENTAL_CACHE_DIR" "$GLAZE_SETTINGS_PATH"
      SHOT39 "v390-profiler-${state}-${theme}" --open examples/materials/painted_metal.glaze --view profiler --profile-state "$state" --theme "${theme}" --frames 20
    done
  done
  rm -rf target/showcase-v390-cache-dark target/showcase-v390-cache-light target/showcase-v390-settings-dark.json target/showcase-v390-settings-light.json
  unset GLAZE_INCREMENTAL_CACHE_DIR GLAZE_SETTINGS_PATH
  ls -l assets/screenshots
)

# --- Render the animation example to PNG, MP4 and looping GIF ---
(
  set -euo pipefail
  ./target/release/glaze animate examples/materials/animated_ceramic.glaze \
    --out examples/renders/animation --format all --frames 24 --preview-size 384 --size 256 --json > animation.json
  cat animation.json
  test -s examples/renders/animation/frames/frame_0000.png
  test -s examples/renders/animation/frames/frame_0023.png
)

