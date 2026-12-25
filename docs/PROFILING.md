# Node profiler (v3.9.0)

Glaze v3.9.0 adds a node profiler that measures every node with the real CPU evaluator. It reports wall time per node, cache hits versus nodes actually evaluated, graph total, parallel share and a deterministic node order, plus a hotspot list with plain suggestion lines built only from measured times and graph connections. The same report is available in the CLI, the MCP server and the editor **Profiler** panel.

Profiling does not change a single rendered byte. The evaluator runs the same node code, inputs, wave order and output buffers; it only records timestamps around each node. Tests compare map hashes and real PNG bytes with and without profiling at 64 and 512 px for `painted_metal`, `engine_trim` and `layered_stone_wall`.

## CLI

```sh
glaze profile PROJECT [--size N] [--map M] [--top N] [--json]
```

- `PROJECT` is a `.glaze` file or preset name. The input file is never modified.
- `--size N` overrides the output resolution for the profile run. The resolution must be 64..=4096.
- `--map M` selects which rendered map samples are hashed: one key or a comma-separated list from `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm` and `packed`. The default hashes all seven canonical maps. A key that is not produced by the project is an error; at least one key is required.
- `--top N` sets the number of hotspot rows, default 8 (1..=100).
- `--json` prints one JSON object: the report fields plus `path`.
- Without `--json`, the command prints graph totals, map hashes, hotspots with suggestions, and the node table in deterministic evaluation order.

Example:

```sh
glaze profile examples/materials/painted_metal.glaze --size 128 --top 8 --json
```

The JSON report keeps the deterministic evaluation order regardless of how the editor table is sorted. Reruns with the same project, resolution, map selection and cache state are identical apart from measured timings; map hashes stay pinned.

## MCP

`glaze_profile_graph` takes the same arguments:

- `path` (required): project file.
- `size`: optional resolution 64..=4096.
- `map`: optional map key or comma-separated list; default all seven canonical maps.
- `top`: optional hotspot count, default 8.

It returns the same report object with `path`. See [MCP.md](MCP.md) for the generated tool reference.

## Report fields

| Field | Meaning |
|---|---|
| `project` | Project name. |
| `resolution` | Output resolution in pixels. |
| `threads` | CPU threads used by the evaluator. |
| `graph_total_ms` | Wall time of the whole evaluation. |
| `node_total_ms` | Sum of evaluated per-node wall times. |
| `parallel_share_percent` | `clamp((1 - graph_total_ms / node_total_ms) * 100, 0, 100)` when more than one thread ran and `node_total_ms > graph_total_ms`; otherwise 0. |
| `parallel_waves` | Number of multi-node waves that ran with more than one thread; 0 with one thread. |
| `max_parallelism` | Largest wave size capped by the thread count; 1 for a serial run with nodes. |
| `total_nodes`, `evaluated_nodes`, `cached_nodes`, `cache_hits` | Node counts. `cache_hits` equals `cached_nodes`. |
| `cache_hit_ms`, `cache_store_ms` | Time spent loading cached node outputs and storing outputs. |
| `nodes` | Per-node rows in deterministic evaluation order. |
| `hotspots` | Top nodes by measured time, with rank, node id, type, time, share and a suggestion line. |
| `suggestions` | Suggestion lines in the same order as `hotspots`. |
| `map_hashes` | SHA-256 of raw samples for each selected map. |

Each row in `nodes` has `node_id`, `node_type`, `order` (zero-based position in deterministic order), `wave`, `wave_size`, `evaluated`, `cached`, `time_ms`, `share_percent` and `inputs` (sorted unique direct input node ids).

- A node that ran its own code has `evaluated=true`, `cached=false` and its measured time.
- A cache hit has `cached=true`, `evaluated=false`, `time_ms=0` and `share_percent=0`.
- `share_percent` is the node's share of the summed evaluated node time. The shares add up to 100 across evaluated nodes (subject to rounding).
- A node with no evaluated inputs has share 0.

## Hotspot suggestions

Suggestion lines never invent advice. They use only the measured node and input times and direct graph connections:

- No evaluated nodes: "All nodes came from cache in this pass; no node code ran."
- A node with no graph inputs reports its own measured work.
- A node with a cheap direct evaluated input (at most 10% of the node's time) reports a heavy node fed by a cheap input, and names cached inputs when present.
- A node whose evaluated inputs add at least 50% of its share says to look upstream.
- A node whose direct inputs are cached reports the cache situation.
- A single-node wave with share at least 20% adds that it runs alone in its wave.

## Editor Profiler panel

Open the **Profiler** tab in the toolbar or start with `--view profiler` (aliases `profile`, `node-profiler`).

- **Resolution** picker: 64, 128, 256 or 512 px (default 128).
- **Run profile** runs the profiling evaluation on a background thread with the real CPU evaluator. The project is not edited or saved.
- States: **empty** (no profile yet), **working** (evaluator running with a Primer info banner and progress bar), **error** (Primer danger banner with the real error, for example a resolution outside the allowed range, and **Try again**), and **done** (metrics, hotspots and table).
- Summary cards: graph total, parallel share, node total, evaluated count, and cache hits with loading time. Map hashes and run context appear below.
- **Hotspots** card shows the top two hotspots with rank, node id, type, time, share and the suggestion line; the full list is in the CLI and MCP report.
- **Per-node timings** table has seven columns: `#`, Node, Type, Wave, Time ms, Share and State. Click a column header or press `1`-`7` to sort; clicking the active column toggles the direction. Share uses Primer ProgressBar-style bars; hot nodes use attention tokens and a left strip; cached nodes show a neutral badge and zero time.
- Keyboard: `R` runs the profile, `1`-`7` sort columns, `Up`/`Down` selects rows, `Esc` closes the panel; header buttons are normal egui buttons with keyboard focus.
- The panel uses Primer tokens and components, Octicons SVG only, with no typed glyphs or emoji, and fits 1440x900 and 1280x800 in light and dark.
- For screenshots and smoke tests: `--profile-state empty|working|error|done|sorted`. `done` and `sorted` run a real profile at 256 px and 4 threads; `error` triggers a real out-of-range error.

Ten new 1440x900 screenshots show both themes:

- [done dark](../assets/screenshots/v390-profiler-done-dark.png), [done light](../assets/screenshots/v390-profiler-done-light.png)
- [sorted dark](../assets/screenshots/v390-profiler-sorted-dark.png), [sorted light](../assets/screenshots/v390-profiler-sorted-light.png)
- [empty dark](../assets/screenshots/v390-profiler-empty-dark.png), [empty light](../assets/screenshots/v390-profiler-empty-light.png)
- [working dark](../assets/screenshots/v390-profiler-working-dark.png), [working light](../assets/screenshots/v390-profiler-working-light.png)
- [error dark](../assets/screenshots/v390-profiler-error-dark.png), [error light](../assets/screenshots/v390-profiler-error-light.png)

## API

The public module is `glaze_core::profile`; see [API.md](API.md) for every symbol. The main entry points are `profile_project`, `profile_project_with_threads`, `profile_project_with_evaluation` and `profile_project_with_evaluation_and_threads`, with `select_map_hashes` and `validate_map_keys` for map selection. `map_sample_sha256` hashes raw image samples and `evaluation_map_hashes` collects canonical map hashes from an evaluation.

## Benchmarks and tests

`benchmarks/v390.json` records real CPU numbers measured on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16371860 kB RAM, no hardware GPU). No GPU numbers are recorded and no claims are made about other tools. At 512 px with 4 threads, median graph wall time was 425.391 ms for `painted_metal`, 529.979 ms for `engine_trim` and 376.782 ms for `layered_stone_wall`, with parallel shares 46.58%, 46.6% and 45.33%. All profiled maps were byte-identical at 64 and 512 px. See [BENCHMARKS.md](BENCHMARKS.md) for the full table.

Tests:

- `crates/glaze-core/tests/v390_features.rs`: byte identity with and without profiling at 64 and 512 px; deterministic order; timings, share, parallel share and hotspots; top N; cache hits on a warm run with zero cached node time; map selection and validation.
- `crates/glaze-cli/tests/v390_features.rs`: stable JSON reruns apart from timings, map selection, unknown map errors, human output and untouched input file.
- `crates/glaze-mcp/tests/v390_features.rs`: tool schema, report contents, stable reruns, map validation and map hash match with a normal evaluation.
- `crates/glaze-app/tests/ui_smoke.rs`: five panel states in both themes at 1440x900 and both themes at 1280x800.

## Limits

- Profiling measures the CPU evaluator only. The GPU compute path and GPU timings are out of scope.
- Timing values are wall-clock measurements from one run and vary with CPU load and scheduler; structure, order, counts and map hashes stay deterministic.
- The editor shows the top two hotspots; the full `--top` list is in the CLI and MCP report.
- Suggestion lines describe measured time and direct connections; they do not estimate the speed-up of a change.
