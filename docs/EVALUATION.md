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
