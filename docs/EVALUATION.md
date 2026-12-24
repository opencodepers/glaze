# Shape nodes, incremental evaluation and preview caching

Glaze v1.5.0 adds three Designer-style shape nodes, per-tile offset on the tile
generator, an incremental evaluator that reuses cached node outputs, and a preview
cache in the editor. This page documents the parameters, formats, API, measured
results and limits.

## New and updated nodes (v1.5.0)

All four node types are in the built-in generator category, appear in `glaze nodes`,
`glaze nodes --markdown`, the editor palette, the inspector, CLI graphs and the MCP
node tools. The generated [NODES.md](NODES.md) reference has the full port and
parameter tables.

### `shape_curve` - Curve shape node

Sums one or more closed cubic bezier shapes and thresholds the sum into a grayscale
mask. This is the shape-drawing workflow Designer users expect: draw closed curves
from control points, add their coverage, then cut with a threshold.

- Output: `out` (gray) - thresholded mask, 1 inside the summed shapes.
- `shapes` (text) - shapes separated by `|`; each shape is a closed loop of anchor
  points `x,y` separated by `;`. Anchors are joined by smooth cubic bezier segments
  (Catmull-Rom style tangents). Example: `0.24,0.5;0.24,0.28;0.52,0.28;0.52,0.5`.
  A shape needs at least three anchors. Values are clamped to the unit tile.
- `threshold` (0..4, default 0.5) - sum level where the mask switches on. Overlapping
  shapes add up, so a threshold of 1.5 keeps only overlap areas.
- `softness` (0..0.5, default 0.02) - half-width of the smooth threshold transition;
  0 gives a hard step.

**Viewport control points.** Select a `shape_curve` node in the editor. The inspector
shows a Bezier viewport under the parameters. It draws each flattened curve and its
anchor points over a 4x4 guide. Drag any point to edit the `shapes` text live; the
drag is one undo step. The `shapes` text field stays editable for exact values.

### `flood_fill`

Grows connected regions from fixed seed points and fills each region with one colour.

- Input: `in` (color) - source image.
- Outputs: `color` (filled image), `mask` (gray, 1 where a seed filled the pixel).
- `seeds` (text) - `x,y` pairs separated by `;`, in tile coordinates.
- `tolerance` (0..1, default 0.12) - maximum per-channel difference from the seed
  colour. Region growth uses 4-connected neighbours within this tolerance.
- `color` (default `#b8503a`) - fill colour.
- `opacity` (0..1, default 0.85) - blend between source and fill colour.

### `flood_fill_random`

Same region growth, with random seed placement and per-region colour variation.

- Input: `in` (color). Outputs: `color` and `mask`.
- `count` (1..64, default 8) - number of seeds on a jittered grid.
- `jitter` (0..1, default 0.8) - seed position variation inside each grid cell.
- `tolerance` (0..1, default 0.12).
- `color_a`, `color_b` - colours mixed per region.
- `variation` (0..1, default 0.35) - per-region blend and brightness variation.
- `opacity` (0..1, default 0.85).
- `seed` - controls seed positions and colours.

### `tile_generator` additions

The existing tile generator already had per-tile colour, random rotation, random
scale reduction, gaps, rounded corners and a seed. v1.5.0 adds `offset_variation`
(0..0.5, default 0.0), the maximum random per-tile position offset as a fraction of
the cell. Default is 0, so existing projects render exactly as before. Rotation,
scale and offset are independent per tile and wrap on the tile grid.

### Golden-image tests

`crates/glaze-core/tests/v150_features.rs` pins 64 px PNG golden images in
`crates/glaze-core/tests/golden/v150/` for `shape_curve`, `flood_fill`,
`flood_fill_random` and `tile_generator` with offset, rotation and scale variation.
Recreate them after an intentional change with `UPDATE_GOLDEN=1 cargo test -p
glaze-core --test v150_features`. The same file tests threshold overlap, control
point edits, seed and count behaviour, and the tile offset/rotation/scale changes.

## Incremental evaluation

`glaze_core::eval::IncrementalEvaluator` keeps node outputs in memory across edits.

```rust
use glaze_core::eval::IncrementalEvaluator;

let mut inc = IncrementalEvaluator::new();
let first = inc.evaluate(&project, Some(512))?;   // cold: computed = total
let second = inc.evaluate(&edited, Some(512))?;   // warm: only changed nodes and dependants
let stats = inc.stats();                          // { evaluated, cached, total }
```

**Cache keys.** Every node gets an FNV-1a 64 key built from the output size, project
seed, node id, node type, all compiled parameter values and the keys of every
connected input port. The key is computed for all nodes in topological order before
any work runs. A node whose key is in the cache skips its node code and clones its
cached outputs. A changed parameter or connection changes only that node's key and
the keys of nodes downstream of it; unrelated branches keep their keys and stay
cached. A resolution or seed change invalidates every key.

**Scope.** Keys cover expanded groups and plugins because the evaluator hashes the
expanded graph. Layers are applied after node resolution, so layer edits reuse all
node outputs and only re-blend the final maps. The cache holds whole node output
images; it does not split a node into tiles. Entries are bounded (default 2048 node
output sets, least recently used first; `with_capacity` changes the bound). Cached
results are bit-identical to `evaluate` at the same size.

**Where it runs.** The editor preview uses the incremental evaluator, so editing one
branch does not recompute unrelated branches. Preview textures are keyed by the
project and map, so panning or zooming the graph never triggers evaluation or texture
rebuilds. The status bar shows `Preview cache: N/M nodes cached`.

**CLI and MCP.** `glaze eval <file> [--incremental] [--repeat N] [--size N] [--json]`
evaluates a project and reports evaluated and cached node counts per pass. The MCP
tool `glaze_eval_incremental` returns the same statistics. `scripts/bench_incremental.sh`
runs the fixed benchmark below.

**Limits.** Streaming evaluation (`evaluate_streaming`, used at 2048 px and above)
does not use this cache because it drops intermediates by design. Parallel waves are
still used for nodes that must recompute in one pass. The cache lives in process
memory and is not persisted between sessions.

## Measured benchmark

Committed result: [`benchmarks/incremental-v1.5.0.json`](../benchmarks/incremental-v1.5.0.json).
Reproduce with `scripts/bench_incremental.sh 512 7`.

- Machine: VM `m9cf4vpg13`, Intel Xeon E-2386G at 3.50 GHz, 4 CPU threads, no GPU
  used for this test.
- Release build (`opt-level = 3`, thin LTO), Glaze 1.5.0, 2026-12-21.
- Graph: 50 nodes, twelve noise/blur/levels branches merged by a blend chain into the
  material, plus two uniform nodes. Resolution 512 px. One uniform roughness value is
  edited, so 2 nodes recompute and 48 reuse cached outputs.
- Method: 7 runs; each run measures a full `evaluate` on the edited graph and an
  incremental pass after one warm pass on the original graph. Median reported.

| Metric | Value |
|---|---:|
| Full evaluation, median | 141.59 ms |
| Incremental evaluation, median | 27.35 ms |
| Reused nodes | 48 of 50 |
| Speedup on this graph and VM | 5.18x |

This is one graph on one VM. Graphs with a different shape of change (long serial
chains, large changed branches, or large images held in memory) gain less. The
incremental pass still clones cached images into the result map, which is why it is
not two orders of magnitude faster. No timing is claimed for hardware other than
this VM.

## Editor safety features (v1.5.0)

- **Autosave and recovery.** While unsaved changes exist, the editor writes
  `recovery.glaze` and `recovery.json` about every 1.5 seconds (atomic temp file
  then rename) in the Glaze state folder (`GLAZE_STATE_DIR` overrides it). On the
  next launch, History opens with a Primer warning notice and **Recover graph** /
  **Discard recovery** actions. A successful save or explicit discard clears the
  recovery files.
- **Recent graphs.** The last 12 opened or saved `.glaze` paths live in
  `recent.json` in the same folder and appear in the History panel with Open and
  Remove controls. Missing or corrupt state files are ignored.
- **Undo history depth.** The status bar shows `History: N undo / M redo`, and the
  History panel shows both counts with Undo and Redo buttons. History covers node,
  connection, parameter, layer and group edits (200-step limit).

## Channels, 3D preview and new nodes (v1.6.0)

### Channel resolution

`Evaluation.channels` contains five entries in canonical order: base colour,
roughness, metallic, height and normal. Each `ChannelInfo` records `source` and an
`explicit` flag. Resolution runs in three steps:

1. Pick the base map set. A `material` node supplies it. If there is no `material`
   node but there are `channel` nodes, the base is neutral: base colour 0.5 grey,
   roughness 0.5, metallic 0, height 0.5, AO 1 and a flat generated normal. Legacy
   `pbr_*` output markers still work when no Channel node is present.
2. Apply `channel` nodes in project order. Each reads its `in` image and writes its
   `channel` parameter (`basecolor`, `roughness`, `metallic`, `height`, `normal`).
   The last node for a channel wins and marks that channel `explicit`.
3. If height was explicitly written and normal was not, regenerate the normal from
   the final height (strength 4). Repack ORM from AO, roughness and metallic.

Streaming evaluation pins the upstream node feeding each `channel` node so the
channel inputs survive until resolution. Layer stacks blend over the base material
and are reported as `layers over base material` in the channel list (normal stays
as resolved).

### 3D preview worker

The editor keeps one background thread (`glaze-preview3d`) with a mutex/condvar job
slot and a single result slot. On each frame `poll_preview3d` takes a finished result
whose key matches the current project (layers truncated by the preview scope),
normal convention, mesh, environment and rounded light yaw/pitch, uploads it as an
`egui` texture and then queues at most one latest job if the key changed. A slow
render is superseded by the newest job instead of queueing up. The worker evaluates
the project at 256 px and calls `render_mesh_preview` at 420x420. A drag changes the
key immediately, so the previous texture stays visible until the new render arrives;
the UI never waits on the worker.

The renderer opens a wgpu adapter and device per render, uploads base colour (sRGB),
normal, roughness, metallic and AO textures with repeat sampling, draws the mesh with
a depth buffer and reads back an sRGB target. The WGSL module is parsed and validated
by a unit test through naga; the GPU path itself is exercised on CI with llvmpipe.

### New node semantics

- `slope_blur`: Sobel gradient at each pixel. `direction=slope` walks along the
gradient unit vector scaled by `clamp(gradient_magnitude * strength * 8, 0.05, 1)`;
`horizontal` and `vertical` use fixed axes. Averages `samples` evenly spaced taps over
`+-radius` pixels evaluated at 512 px and scaled to the render size.
- `non_uniform_blur`: golden-angle disc of `samples` taps plus the centre pixel. Mask
  value `m` (0 when unconnected) scales the radius by
  `min_radius + (1 - min_radius) * m`.
- `quantize`: adds an ordered 4x4 Bayer offset scaled by `dither` before rounding to
  `steps` levels.
- `custom_function`: parses the expression once per node evaluation. Variables: `x`
  (input `in`), `y` (input `b`, 0.5 when unconnected), `u`, `v` (pixel centre over
  resolution), `pi`. Grammar: `+ - * / %`, unary `+/-`, right-associative `^`, and
  calls `sin cos tan abs sqrt floor ceil frac log exp min max pow step smoothstep
  clamp`. Non-finite results clamp to 0; invalid expressions fail evaluation with a
  `custom function:` message.

### Benchmark method (v1.6.0)

`scripts/bench_v160.sh` builds the release CLI, runs `glaze preview3d` on
`examples/materials/engine_trim.glaze` three times at map size 256 and preview size
768 (sphere, studio, default light) and runs `glaze preset ... --preset unity --size
4096` once, reading the measured eval and render/export seconds from the command's
`--json` output. It records the CPU model and logical CPU count from the runner and
the wgpu adapter name from the preview JSON. The committed result is
`benchmarks/preview3d-v1.6.0.json`; its numbers and machine are quoted in
[BENCHMARKS.md](BENCHMARKS.md) and the release notes. It is one preset on one CI
runner with a software Vulkan rasteriser; it is not a hardware GPU claim.

## Optional GPU compute path (v1.9.0)

`glaze_render::compute` evaluates GPU-supported graphs with wgpu compute pipelines and
WGSL kernels and reads back the material node's seven maps. `glaze_render::evaluate_project(project, resolution, device)` returns a `DeviceEvaluation` with the `Evaluation`,
an `EvaluationBackend` record and wall-clock `eval_seconds`; it wraps the CPU path for
`EvalDevice::Cpu`, for unsupported graphs and when no suitable adapter exists.

- **Supported graph:** only nodes with WGSL kernels (`uniform`, `fbm`, `ridged`,
  `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`, `brightness_contrast`,
  `threshold`, `blend_gray`, `blend`, `ambient_occlusion`, `material`, plus an internal AO
  `blur` kernel), resolution up to 2048 px, no layer stack, no group instances, no extra
  `channel` nodes and no connected `material.normal` input. Supported today:
  `enamel_paint`, `marble`, `velvet`, `examples/materials/animated_ceramic.glaze`.
  `gpu_unsupported_reason(project, resolution)` returns the stated reason otherwise.
- **Device policy:** `Auto` uses the GPU path only for a non-software wgpu adapter and a
  supported graph; `Cpu` always evaluates on the CPU; `Gpu` prefers the GPU path, accepts
  a software adapter (llvmpipe) and labels it `software: true`. Any fallback records its
  reason in `EvaluationBackend.fallback_reason`. `GLAZE_EVAL_DEVICE=auto|cpu|gpu` sets
  the CLI default.
- **Tolerance and test:** `crates/glaze-render/tests/v190_compute.rs` validates every
  WGSL kernel with naga and compares GPU against CPU on the four supported graphs at 96
  and 192 px. Written tolerance: **max absolute float difference <= 1e-5** and **max
  8-bit difference <= 1/255**. Observed on Mesa llvmpipe (LLVM 17.0.6): max float
  difference 1.19e-7 and max 8-bit difference 0/255 for all maps at both sizes. The test
  also checks CPU fallback reasons for `brick_wall` and `painted_metal` and CPU-only mode.
- **Measured:** `scripts/bench_v190.sh` measured CPU and GPU (Mesa llvmpipe, software
  Vulkan) on host `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs) at 1024 and 2048 px for
  `enamel_paint`, `marble`, `velvet` and `animated_ceramic`, 2 runs each. The software GPU
  path was slower than the CPU path in every cell (1.36x to 1.79x the CPU median). See
  [BENCHMARKS.md](BENCHMARKS.md) and `benchmarks/v190.json`. Hardware GPU speed is not
  measured in this release, which is why `Auto` stays on the CPU path without a hardware
  adapter.
- **Incremental evaluation:** the incremental cache remains CPU-only; `glaze eval
  --incremental --device gpu` is rejected with a usage error.

## v2.7.0: memory-aware streaming and tiled output at 4096 px

`evaluate_auto` selects the streaming path at 2048 px and above (`GLAZE_EVAL_STREAMING=1`
forces it, `0` keeps the single pass). v2.7.0 lowers the retained-memory cost of that
path and reports it:

- Node outputs are still released after their last consumer. In streaming mode the base
  material node and each layer material node are now **moved** out of the output map
  (`resolve_material_node_take`) instead of cloned, and any pinned outputs left after
  layer blending and channel packing are cleared before export. Projects with channel
  nodes, output markers or an enabled channel pack keep the clone path.
- `export_map_set` writes the 2x2 tiled base-colour preview (`preview_tiled.png`) row by
  row with `write_tiled_preview_png` through a streaming PNG writer. The 8192x8192 f32
  tiled image and the full RGB byte buffer are never allocated; the decoded pixels equal
  direct tiled encoding and the PNG bytes are identical between single-pass and streaming
  renders because both use the same writer. OpenGL normal export no longer clones the
  normal map, and colour PNG encoding reads RGBA samples directly.
- Every `Evaluation` carries `memory: MemoryReport`: `mode` (`streaming+tiled`,
  `standard` or `gpu-compute`), `streaming`, `tiled_output`, `intermediates_released`,
  `outputs_retained`, `outputs_total`, `material_map_bytes` (sum of final f32 map
  buffers) and `peak_rss_kb` (Linux process high-water RSS `VmHWM`, `None` elsewhere).
  `glaze render`, `glaze export`, `glaze preset` print it, `glaze eval --json` adds a
  top-level `memory` object, `export --json` and `preset --json` include it, and the
  editor Settings panel shows the streamed/tiled policy and the live process peak RSS.
- The maps are bit-identical to `evaluate` (single pass). `crates/glaze-core/tests/
  v270_features.rs` compares SHA-256 of every exported map and of `preview_tiled.png` at
  512 px for the heavy presets, at 4096 px for brick_wall where the single pass fits, and
  pins SHA-256 of all seven maps for painted_metal, engine_trim and laminated_floor at
  4096 px in the release `heavy_4096` test. Measured timings and peak RSS are in
  [PERFORMANCE.md](PERFORMANCE.md); no hardware GPU was used.


## v2.8.0: row-streamed final map output, image decode cache and cross-platform peak RSS

- **Final maps never materialise as whole f32 buffers.** `evaluate_streamed_maps` /
  `evaluate_streamed_maps_with_threads` return a `StreamedEvaluation` whose `maps`
  (`StreamedMaps`) composes each canonical map (`basecolor`, `height`, `normal`,
  `roughness`, `metallic`, `ao`, `orm`) and the custom `packed` map one scanline at a
  time from a row generator (`map_row`, `packed_row`). For a plain material + layer stack
  each material subgraph is evaluated on its own; its seven material node outputs are
  spilled to temporary row files (`SpillSession`) and released before the next subgraph
  starts, so only one material subgraph is live in RAM. Final maps and the packed map
  are encoded directly from rows by the streamed PNG writers; final `MaterialMaps`
  buffers are never built. The temporary row folder is removed when the plan is dropped.
- **Output bytes stay identical.** The row blend and ORM/pack quantisation equations are
  the same operations as `layers::blend_layer_into` and `channel_pack::render_channel_pack`.
  The row PNG writer emits the same fdeflate stream, filter choice, zlib header and
  single IDAT as the one-shot encoder (and `png::StreamWriter` chunked mode for the
  tiled preview), so every map SHA-256 and `preview_tiled.png` equals the v2.7.0
  output. `crates/glaze-core/tests/v280_features.rs` checks byte equality across presets,
  conventions, bit depths and channel packs, and the `heavy_4096` test pins every map
  SHA-256 against the v2.7.0 values. `glaze render` uses the streamed plan automatically
  at 2048 px and above (`GLAZE_EVAL_STREAMING=0` keeps the legacy path).
- **On-disk image decode cache.** Image nodes now cache decoded RGBA f32 pixels under a
  content-hash key (SHA-256 of the source file) in a size-capped cache folder. Defaults:
  platform cache folder `glaze/image-cache`, cap 512 MiB; `GLAZE_IMAGE_CACHE_DIR` and
  `GLAZE_IMAGE_CACHE_MAX_MB` override them (`0` disables the disk cache). Entries are
  evicted oldest-mtime first when the cap is exceeded, corrupt entries are removed and
  re-decoded, and the cache is user-clearable. `glaze cache info|clear`, MCP
  `glaze_cache`, and the editor Settings panel (entries, used MiB, folder state, Clear
  cache) expose it. `glaze eval --json` adds top-level `image_disk_cache` with measured
  `hits`, `misses`, `hit_ms` and `miss_ms`.
- **Cross-platform `MemoryReport.peak_rss_kb`.** `peak_rss_kb` is the process high-water
  RSS: Linux reads `VmHWM` from `/proc/self/status` (falling back to `getrusage` when
  `/proc` is unavailable); macOS reports `getrusage(RUSAGE_SELF).ru_maxrss` converted from
  bytes to KiB; Windows reports `K32GetProcessMemoryInfo(GetCurrentProcess()).PeakWorkingSetSize`
  converted from bytes to KiB. It is `null` only on platforms where the OS gives no
  value. It is a process-wide high-water mark, not a per-evaluation counter.

## v3.0.0: parallel branches, disk incremental re-render and thread control

- **Parallel inside one job.** Ready nodes of a wave evaluate on up to the configured CPU thread pool inside one
  job, not only whole jobs in parallel. Results merge in deterministic wave/id order, so every map and the
  packed map are byte-identical to serial evaluation (`--threads 1`). Spill files from the streamed path go
  into the existing `SpillSession` folder and are removed with the evaluation on drop and on error.
- **Disk incremental re-render.** An on-disk content-hash cache stores evaluated node output sets keyed by the
  node graph hash (node id, type, parameters and upstream keys), resolution, project seed and evaluation mode
  (`standard` or `stream`). Re-rendering after a small parameter edit loads unchanged branches from disk and
  re-evaluates only the edited branch and its descendants. Raw `f32` samples are stored, so cached output is
  byte-identical to a fresh render. The cache is size-capped (default 1024 MiB, oldest entries pruned first),
  corrupt entries are dropped, and it is user-clearable with `glaze cache clear` or Settings **Clear cache**.
  `GLAZE_INCREMENTAL_CACHE_DIR`, `GLAZE_INCREMENTAL_CACHE_MAX_MB` and `GLAZE_INCREMENTAL_CACHE=0` configure it.
  Image nodes also fold their resolved canonical path and file content SHA-256 into the key; keys are salted
  with the engine version and key scheme, and feedback subgraphs (`graph_iterate`) bypass the disk cache so
  each iteration reads the real previous result.
- **Thread control.** `--threads N` (CLI and `glaze-app`), `GLAZE_THREADS`, an optional MCP `threads` argument,
  and the Settings thread picker with **Default**. Precedence is explicit flag/argument, then `GLAZE_THREADS`,
  then legacy `GLAZE_EVAL_THREADS`, then available CPU parallelism. Reports carry the real `threads_used`.
- **Reporting.** `MemoryReport` adds `threads_used`, `cache_hits`, `cache_misses`, `cache_hit_ms` and
  `cache_store_ms`; `glaze eval --json` reports them in `memory` and in every `passes[]` row; batch and queue
  reports carry them per job; MCP `glaze_eval_incremental` reports them per pass; the editor Settings panel
  shows the incremental cache size, Clear cache, last hit/miss readout and thread count.
- **Measured benchmark.** `scripts/bench_v300.py` writes `benchmarks/v300.json` on the named VM. See
  [BENCHMARKS.md](BENCHMARKS.md) for the measured serial vs parallel and incremental rerun tables; all timings
  are CPU only and no hardware GPU claim is made.

## v2.9.0: streamed batch, queue and export, spill control and memory reporting

- CPU work at 2048 px and above now uses the row-streamed plan in batch jobs, queue jobs (sequential and
  distributed coordinator, including the editor Queue panel), `glaze export` and MCP `glaze_export_interchange`.
  Generic PNG 8/16-bit maps and Unity/Unreal/glTF presets are written straight from streamed rows; other
  targets/formats materialise after streamed evaluation.
- The spill root is configurable (`--spill-dir`, `GLAZE_SPILL_DIR`, editor Settings field; default system temp).
  `check_spill_dir` refuses a path that is a file. Each run creates `glaze-stream-<pid>-<stamp>` and removes only
  that subfolder on drop and every error path.
- `MemoryReport.spill_bytes_written` and `MemoryReport.peak_spill_bytes` report spill totals; `last_spill_stats`
  feeds the editor Settings card. `glaze eval --json` at 2048 px and above on CPU uses the streamed evaluator and
  includes both fields. Batch and queue reports embed the per-job `MemoryReport` and `peak_rss_kb`, and every
  queue/batch job log repeats the measured values.

## v3.1.0: live editor evaluation, ladder and namespaced cache

- `glaze_core::eval::with_eval_control` installs a cancel token and an `EvalProgress` callback on the evaluating thread. Cancel checks run before waves and in the worker loop, and a cancel returns `evaluation cancelled`; progress reports waves done/total, phase and elapsed time.
- `glaze-app` runs a 128 px Preview worker (no debounce) and a Refine worker at the picked project resolution (180 ms debounce) on background threads. Each stage has one pending slot; a newer edit cancels the running job and replaces the pending job, and job ids drop stale results. The Refine worker reuses the shared incremental cache for untouched branches.
- The shared on-disk cache is namespaced per project under `namespaces/<project-slug>-<hash8>/` with `meta.json` and a per-namespace cap; see [CACHE.md](CACHE.md) for the key, cap, pruning and exclusions.
- `MemoryReport` cache hits/misses/timings are reported by the live panel and export worker. The headless `--bench-ui-json` and `--bench-ladder-json` modes drive the real update loop and live workers for `benchmarks/v310.json`; measured numbers are in [BENCHMARKS.md](BENCHMARKS.md).


## v3.2.0: prompt-to-graph evaluation

The prompt-to-graph engine is CPU-only and deterministic: it parses the prompt, builds a graph from the built-in recipe library, validates every variant strictly with the normal graph validator, and returns projects that render through the same evaluator as any other `.glaze` file. The editor Design panel evaluates a 160 px base-colour swatch per variant on CPU for its thumbnails; full renders go through the normal map and preview pipeline. No network or model evaluation is involved. See [PROMPTS.md](PROMPTS.md).
