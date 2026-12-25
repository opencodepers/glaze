#!/usr/bin/env bash
set -euo pipefail

  set -euo pipefail
  test -s examples/renders/curve_paths_lit.png
  test -s examples/renders/curve_paths_tiled.png
  test -s examples/renders/curve_paths_graph.png
  test -s examples/renders/curve_paths/basecolor.png
  for n in curve_gradient shape_path spline_warp tile_sampler; do
    test -s "examples/renders/node_${n}.png"
  done
  ls examples/renders/*.png | wc -l
  n=$(ls examples/renders/*.png | wc -l)
  test "$n" -ge 132
  for name in editor-open editor-light editor-dark editor-node-edit editor-export editor-export-panel editor-errors editor-masks editor-scatter editor-layers editor-post editor-groups editor-plugins editor-library editor-batch editor-shape editor-history editor-preview3d-dark editor-preview3d-light editor-channels-dark editor-channels-light; do
    test -s "examples/renders/${name}.png"
  done
  for f in examples/renders/library/brick_sample.png examples/renders/library/painted_metal_sample.png examples/renders/library/wood_sample.png examples/renders/library/terrain_sample.png; do
    test -s "$f"
  done
  for name in timeline-dark timeline-light material-library-dark material-library-light displaced-preview-dark displaced-preview-light curve-editor-dark curve-editor-light map-set-preview-dark map-set-preview-light presets-dark presets-light settings-evaluation-dark settings-evaluation-light layers-flatten-dark layers-flatten-light packs-plugins-dark packs-plugins-light queue-dark queue-light groups-nested-dark groups-nested-light packs-verify-dark packs-verify-light queue-workers-dark queue-workers-light script-dark script-light volume-dark volume-light iterate-dark iterate-light bake-dark bake-light queue-auth-dark queue-auth-light image-dark image-light channel-pack-dark channel-pack-light meshbake-dark meshbake-light plugins-packs-dark plugins-packs-light image-relative-dark image-relative-light batch-resume-dark batch-resume-light image-help-dark image-help-light settings-memory-dark settings-memory-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in settings-cache-dark settings-cache-light queue-resume-dark queue-resume-light queue-resume-default-dark queue-resume-default-light settings-spill-dark settings-spill-light queue-logs-dark queue-logs-light queue-logs-default-dark queue-logs-default-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in settings-threads-dark settings-threads-light batch-threads-dark batch-threads-light queue-threads-dark queue-threads-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in cache-inspector-dark cache-inspector-light editor-render-progress-dark editor-render-progress-light editor-ladder-dark editor-ladder-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in design-empty-dark design-empty-light design-loading-dark design-loading-light design-error-dark design-error-light design-done-dark design-done-light design-fallback-dark design-fallback-light design-inserted-dark design-inserted-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in design-browser-dark design-browser-light design-compare-dark design-compare-light design-queue-dark design-queue-light design-saved-dark design-saved-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in blend-three-dark blend-three-light blend-four-dark blend-four-light blend-empty-dark blend-empty-light blend-loading-dark blend-loading-light blend-error-dark blend-error-light blend-fallback-dark blend-fallback-light save-recipe-dark save-recipe-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in variations-empty-dark variations-empty-light variations-working-dark variations-working-light variations-error-dark variations-error-light variations-done-dark variations-done-light variations-saved-dark variations-saved-light seam-pass-dark seam-pass-light seam-fail-dark seam-fail-light export-presets-dark export-presets-light preset-save-dark preset-save-light preset-saved-dark preset-saved-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in curve-default-dark curve-default-light curve-edited-dark curve-edited-light curve-empty-dark curve-empty-light curve-invalid-dark curve-invalid-light curve-out-of-range-dark curve-out-of-range-light graph-tidy-confirm-dark graph-tidy-confirm-light graph-tidy-done-dark graph-tidy-done-light graph-unused-dark graph-unused-light graph-collapse-confirm-dark graph-collapse-confirm-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in v370-previews-dark v370-previews-light v370-levels-dark v370-levels-light v370-histogram-dark v370-histogram-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in v380-flatten-before-dark v380-flatten-before-light v380-flatten-after-dark v380-flatten-after-light v380-flatten-refused-dark v380-flatten-refused-light v380-group-edit-dark v380-group-edit-light; do
    test -s "assets/screenshots/${name}.png"
  done
  for name in v390-profiler-done-dark v390-profiler-done-light v390-profiler-sorted-dark v390-profiler-sorted-light v390-profiler-empty-dark v390-profiler-empty-light v390-profiler-working-dark v390-profiler-working-light v390-profiler-error-dark v390-profiler-error-light; do
    test -s "assets/screenshots/${name}.png"
  done
