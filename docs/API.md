# Glaze API reference

Glaze is a Rust workspace with five crates. This page lists the stable public entry points used by the CLI, MCP server and editor. The node reference is generated in [NODES.md](NODES.md); the MCP tool reference is generated in [MCP.md](MCP.md). `scripts/check-docs.sh` runs in CI and checks that the symbols below exist in this file and that required docs and links are valid.

## Workspace crates

| Crate | Role | Key modules |
|---|---|---|
| `glaze-core` | Project model, validation, migration, evaluation, layers, groups, plugins, export, library, packs and batch. No GPU. | `graph`, `eval`, `export`, `library`, `packs`, `groups`, `batch`, `presets` |
| `glaze-render` | wgpu lit preview renderer (hardware or software adapter) and preview PNG writing. | `render_lit_preview`, `write_preview_png` |
| `glaze-cli` | The `glaze` binary and all subcommands. | `main` |
| `glaze-mcp` | JSON-RPC stdio MCP server with 43 tools. | `serve_stdio`, `handle_line`, `call_tool`, `tool_definitions`, `tools_markdown` |
| `glaze-app` | Native editor (wgpu + egui). | binary `glaze-app` |

## Quick start (Rust)

```rust
use glaze_core::eval::evaluate;
use glaze_core::export::{export_map_set, NormalConvention};
use glaze_core::graph::{load_validated, save_project};

let project = load_validated("examples/materials/marble.glaze")?;
let evaluation = evaluate(&project, Some(512))?;        // seven RGBA maps
let manifest = export_map_set(
    &evaluation.material,
    &project.name,
    1,
    "out/marble",
    8,
    NormalConvention::OpenGl,
)?;
println!("{} files", manifest.files.len());
```

Add `glaze-core = "1.1"` and `glaze-render = "1.1"` as path or git dependencies for this workspace. Formats and semantics are documented in [FORMAT.md](FORMAT.md).

## Core functions (`glaze-core`)

### Graph and format

| Function | Purpose |
|---|---|
| `graph::load_project(path)` | Parse a `.glaze` file (v1, v2 or v3) without validation. |
| `graph::load_validated(path)` | Parse and validate; returns every structured error (`node`, `port`, `param`). |
| `graph::parse_project_str(text)` | Parse project JSON in memory and run in-memory migration to v3. |
| `graph::migrate_project_str(text) -> Result<(Project, u32)>` | Losslessly migrate v1/v2 to v3 and return the source version. |
| `graph::save_project(path, &project)` | Write canonical v3 JSON (atomic replace). |
| `graph::project_to_json(&project)` | Serialise canonical v3 JSON with stable ordering. |
| `Project::validate()` / `validate_project` | Strict validation of nodes, ports, parameters, layers, groups and output markers. |
| `groups::flatten_group(&mut project, node_id)` | Bake one group instance, including nested group instances, into plain nodes, prune unreferenced definitions, validate and return the new plain node ids. `open_group_node` in the editor resolves nested views. |

### Evaluation and export

| Function | Purpose |
|---|---|
| `eval::evaluate(&project, resolution) -> Result<Evaluation>` | Deterministic CPU evaluation of the whole graph (layers, groups and plugins expanded first) into basecolour, height, normal, roughness, metallic, AO and ORM. Independent nodes run in parallel waves on up to `default_eval_threads()` CPU threads. |
| `eval::evaluate_with_threads(&project, resolution, threads)` | Same with an explicit CPU thread count (`1` = serial); outputs and node order are bit-identical for every thread count. |
| `eval::default_eval_threads()` | Available CPU threads, overridden by `GLAZE_EVAL_THREADS` (`1` forces serial). |
| `eval::compute_normal(height, strength)` | Tangent-space normal map from a height field (OpenGL convention; DirectX flips green at export). |
| `export::export_target(...)` | Engine interchange export for `generic`, `unity`, `unreal`, `gltf` and `usd` with 8/16-bit PNG, EXR or TIFF and colour-space rules. See [EXPORT.md](EXPORT.md). |
| `export::export_map_set(...)` | Legacy seven-map PNG set plus `manifest.json` and previews. |
| `export::NormalConvention` | `OpenGl` or `DirectX`. |
| `presets::PRESETS`, `presets::load_preset(id)`, `presets::preset_family(id)` | The 26 built-in presets and their seven family tags. |

### Library

| Function | Purpose |
|---|---|
| `library::scan_library(source_dir, library_dir) -> Result<LibraryIndex>` | Recursively index presets, projects and saved groups; merge ratings; never edits source files. |
| `library::load_library_index(library_dir)` | Reload a cached index. |
| `library::search_library(&index, query, tag, category, preset, group_source)` | Deterministic search and filters. |
| `library::rate_entry(library_dir, id, stars, favourite)` | Set 0..=5 stars and/or favourite in the library's `ratings.json`. |
| `library::refresh_thumbnails(library_dir, &index, size)` | Render and cache real base-colour thumbnails, keyed by source hash. |
| `library::export_library_entry(&index, id, out_dir)` | Export one preset/project/group as a valid `.glaze`. |
| `library::export_library_pack(library_dir, &index, ids, out_dir)` | Write a portable pack (`pack.json`, projects, thumbnails). |
| `library::import_library_pack(pack_dir, into_dir)` | Validate and copy a pack's projects into a materials folder. |
| `library::source_snapshot(source_dir)` | Deterministic hash of `.glaze` paths, sizes and modification times for watch folders. |
| `library::find_entry(&index, id)`, `library::load_entry_project(entry)` | Look up entries and load their projects. |

### Batch

| Function | Purpose |
|---|---|
| `batch::validate_batch_file(path)` | Validate job JSON, paths, ids, targets, formats, sizes and maps without rendering. |
| `batch::run_batch_file(jobs_path, workers, cancel)` | Run jobs with `workers` parallel jobs; writes `batch-report.json`. |
| `batch::run_batch_file_with_options(jobs_path, workers, cancel, &BatchRunOptions)` | Same with `resume`, `log_dir`, per-job `progress` callbacks (`BatchProgress::Started` / `Finished`) and `report_path` to write the report somewhere other than `batch-report.json` next to the job file. Resume reads the previous report from `report_path` when set. |
| `batch::default_log_dir(jobs_path)` | Default per-job log folder (`batch-logs/` next to the job file); shared by CLI and editor. |
| `batch::write_text_atomic(path, text)` | Write a text file through a temp file in the same folder and rename, so readers never see a partial report. |
| `batch::load_batch_report(jobs_path)` | Read the default report (`BatchJobResult` includes `resumed`). |

### Packs

| Function | Purpose |
|---|---|
| `packs::parse_manifest_text(text)` | Parse and validate a strict `glaze-pack` v1 `pack.json` manifest. |
| `packs::validate_pack_dir(dir)` | Validate the manifest, every material project and thumbnail path, and every node preset against the active registry. |
| `packs::verify_pack_folder(dir) -> Result<PackVerifyReport>` | Full pre-install safety check without changing files: manifest schema, path escape, file types/UTF-8/images, size/count limits (8 MiB file, 64 MiB total, 512 files) and duplicate ids across all entries. `PackVerifyReport { valid, pack_id, name, files, total_bytes, checks, errors }`; `install_pack` calls it first and refuses with the reasons. |
| `packs::install_pack(dir, library_dir)` | Validate and atomically copy a pack folder to `<library>/packs/<id>/`, replacing an existing copy with that id. |
| `packs::install_bundled_pack(library_dir)` | Install the embedded `packs/starter/` pack (`marble`, `copper_patina`, `fine_value_noise`, `shallow_bricks`). |
| `packs::list_packs(library_dir)`, `packs::find_pack(library_dir, id)` | Deterministic list of installed packs and lookup by id. |
| `packs::remove_pack(library_dir, id)` | Delete `<library>/packs/<id>/` and return the removed pack summary. |
| `packs::material_project(pack, material_id)` | Load and validate a material preset as a `Project`. |
| `packs::apply_node_preset(project, pack, preset_id, node_id)` | Replace one node's parameters with a node preset after checking node type and parameter specs, then validate the project. |
| `packs::insert_group_preset(project, pack, preset_id, position)` | Insert a group preset and its needed group definitions into a project, reusing identical definitions, add a group instance and validate. |
| `packs::export_pack_from_project(project, out_dir, id, name, description, group, thumbnail)` | Save a graph or one saved group as a new pack folder (`pack.json`, project, optional copied thumbnail) and validate it. |
| `packs::packs_root(library_dir)`, `packs::pack_entries(pack)` | `<library>/packs` path helper and display lines for installed entries. |

### Evaluation (`glaze_core::eval`)

| Function | Purpose |
|---|---|
| `evaluate(project, resolution)`, `evaluate_with_threads(project, resolution, threads)` | Parallel deterministic wave evaluation; every node output is retained. |
| `evaluate_streaming(project, resolution)`, `evaluate_streaming_with_threads(...)` | Memory-aware evaluation: releases each intermediate output after its last consumer wave; maps are bit-identical to `evaluate`. |
| `evaluate_auto(project, resolution)`, `evaluate_auto_with_threads(...)` | Chooses streaming at 2048 px and above (or `GLAZE_EVAL_STREAMING=1`; `0` disables). Used by CLI, batch, MCP and editor export. |
| `streaming_for_resolution(resolution)`, `STREAMING_RESOLUTION_THRESHOLD` | Mode-selection helper and the 2048 px threshold. |

## Renderer (`glaze-render`)

| Function | Purpose |
|---|---|
| `render_lit_preview(&material, convention, width, height)` | wgpu lit preview; adapter may be hardware or software (`RenderInfo::is_software`). |
| `write_preview_png(path, &material, convention, width, height)` | Write `preview_lit.png` and return its info. |

## MCP server (`glaze-mcp`)

`glaze mcp` runs `serve_stdio()`. Internally `handle_line(line)` and `call_tool(name, args)` process JSON-RPC requests; `tool_definitions()` and `tools_markdown()` expose the 42 tools. The full tool list, parameters and examples are generated in [MCP.md](MCP.md).

## Stability and limits

- The public functions above are the supported integration surface for Glaze 1.x. The `.glaze` v3 compatibility guarantee is in [FORMAT.md](FORMAT.md).
- Evaluation is deterministic. Independent graph nodes run in parallel waves on CPU threads; a serial chain and layer blending stay serial. `--jobs N` (N > 1) uses one evaluation thread per job. Output renders at 2048 px and above use memory-aware streaming evaluation. There is no GPU compute path for map generation in v1.3.0.
- Library, batch and migration are CPU-only. Only lit previews use wgpu.
- Public items not listed here may change without notice; crate semver is 1.x (current release 1.3.0).

## Incremental evaluation and workspace state (v1.5.0)

- `glaze_core::eval::IncrementalEvaluator::evaluate(&mut self, &Project, Option<usize>)`
  returns an `Evaluation` and reuses cached node outputs whose content keys did not
  change. `stats()` returns `EvalStats { evaluated, cached, total }`. `new()`,
  `with_capacity(n)` and `clear()` manage the in-memory cache. The cache key covers
  resolution, project seed, node id, node type, all parameters and upstream keys.
  See [EVALUATION.md](EVALUATION.md).
- `glaze_core::eval::EvalStats` reports per-pass counts.
- `glaze_app::workspace` provides crash recovery and recent graphs:
  `write_recovery(dir, project, original_path)`, `recovery_info(dir)`,
  `load_recovery(dir)`, `clear_recovery(dir)`, `load_recent(dir)`,
  `remember_recent(dir, path, name)`, `forget_recent(dir, path)` and
  `default_state_dir()`. Files are `recovery.glaze`, `recovery.json` and
  `recent.json`.
- `glaze_app::Editor::undo_depth()` and `redo_depth()` expose the history depth
  shown in the status bar and History panel.
- New built-in nodes: `shape_curve`, `flood_fill`, `flood_fill_random`; the tile
  generator gains `offset_variation`. Library count: 77 built-in nodes.
- `glaze eval <file> [--incremental] [--repeat N] [--size N] [--json]` and the MCP
  tool `glaze_eval_incremental` expose the evaluator cache from the CLI and MCP.

## Channels, 3D preview and presets (v1.6.0)

- `glaze_core::eval::Evaluation.channels: Vec<ChannelInfo>` lists the five resolved
  channels (`CHANNEL_NAMES = ["basecolor", "roughness", "metallic", "height", "normal"]`)
  in canonical order. `ChannelInfo { name, source, explicit }` records where each
  channel came from. Channel nodes override the material node per channel in node
  order; a graph with only Channel nodes starts from neutral defaults; when height is
  explicit and normal is not, the normal is generated from the final height.
- `glaze_core::export::export_channel_set(&MaterialMaps, name, out_dir, packed, bit_depth, NormalConvention) -> Result<ChannelExportReport>`
  writes seven PNGs plus `channels.json`, or one stored `<name>_channels.zip` with
  CRC32 when `packed` is true. Reports list `ChannelFile { channel, file, channels, color_space, size }`.
- `glaze_core::export::ExportPreset::{Unity, Unreal, Gltf}` with `parse`, `as_str`,
  `normal_convention` and `notes`;
  `export_preset(&MaterialMaps, name, ExportPreset, out_dir) -> Result<PresetReport>`
  writes sRGB base colour, the preset's normal convention and packed ORM (R=AO,
  G=roughness, B=metallic) plus `preset.json`; `preset_file_names(name, preset)` lists
  the expected names. Reports are `PresetReport { preset, material, resolution,
  normal_convention, files, notes, memory_path }` and `PresetFile { file, role,
  channels, color_space, size }`.
- `glaze_render::render_mesh_preview(&MaterialMaps, NormalConvention, Preview3dSettings, width, height) -> Result<Preview>`
  rasterises a `PreviewMesh::{Sphere, Plane, Cube}` with a wgpu PBR pipeline (GGX,
  normal mapping, AO, ACES) under `PreviewEnvironment::{Studio, Outdoor}` and a light
  from `Preview3dSettings { mesh, environment, light_yaw, light_pitch }`.
  `write_mesh_preview_png(path, maps, convention, settings, width, height)` writes a
  PNG. `Preview` and `RenderInfo` are the existing preview types.
- `glaze_render::PreviewMesh::parse` / `as_str` and
  `PreviewEnvironment::parse` / `as_str` accept the CLI names `sphere`, `plane`,
  `cube`, `studio` and `outdoor`.
- New built-in nodes: `slope_blur`, `non_uniform_blur`, `quantize`,
  `custom_function` and `channel` (82 built-in nodes). MCP tools:
  `glaze_export_channels`, `glaze_export_preset`, `glaze_render_3d` (46 tools total).
- `glaze_app::AppView::{Preview3d, Channels}` drive the new screenshot/editor views;
  `glaze_app::export::{run_preset_export, run_channel_export}` back the export dialog
  preset and channel-set buttons.

## v1.7.0 additions

- `glaze_core::animation`: `Animation { duration, fps, looped, tracks }`, `AnimationTrack { node, param, keys }`, `Keyframe { time, value, interpolation }`, `INTERPOLATIONS`, `DEFAULT_DURATION`, `DEFAULT_FPS`, `sample_track`, `apply_animation`, `evaluate_animated`, `animated_value`; validation runs through `Project::validate_with_registry`.
- `glaze_core::builtin_library`: `BUILTIN_LIBRARY_ID`, `MIN_BUILTIN_MATERIALS`, `BuiltinMaterial`, `builtin_library_dir`, `builtin_pack_dir`, `builtin_materials`, `search_builtin`, `load_builtin_project`, `export_builtin_project`, `validate_builtin_pack`.
- `glaze_core::batch`: `parse_batch_str`, `load_batch_file`, the `workers`/`description` manifest fields, `preset`, `channels`, `resolution` and folder `project` expansion.
- `glaze_render::mesh`: `export_mesh_obj`, `export_mesh_gltf`, `MeshExportReport`; `Preview3dSettings` fields `displacement_strength`, `displacement_midlevel`, `mesh_density`.
- `glaze_mcp`: `TOOL_COUNT` is 50; new tools `glaze_export_mesh`, `glaze_animate`, `glaze_library`, `glaze_batch`.

See [ANIMATION.md](ANIMATION.md), [LIBRARY.md](LIBRARY.md), [BATCH.md](BATCH.md) and [EXPORT.md](EXPORT.md).

## v1.8.0 additions

- `glaze_core::reuse`: `ReusePreset`, `PresetKind::{Material, Graph}`, `PresetSummary`, `ApplyReport`, `validate_preset`, `extract_material_preset`, `extract_graph_preset`, `apply_preset`, `preset_slug`, `resolve_reuse_dir`, `parse_preset_str`, `preset_to_json`, `load_preset_file`, `save_preset`, `list_presets`, `find_preset`, `remove_preset`, `import_preset`, `export_preset_file`, `apply_preset_to_file`. The file format is `glaze-preset` v1 with extension `.glazepreset`.
- `glaze_core::nodes`: new built-in nodes `curve_gradient`, `shape_path`, `spline_warp`; `tile_sampler` extended with `repeat_x`/`repeat_y` up to 16 and `stagger` (91 built-in nodes).
- `glaze_core::eval`: spline helpers `spline_polyline`, `wrapped_segments`, `point_along_polyline`, `nearest_on_polyline`; evaluation arms for the three new nodes and the staggered `tile_sampler`.
- `glaze_core::color::sample_curve`: shared piecewise curve sampling used by `curve_gradient` and the editor curve panel.
- `glaze_mcp`: `TOOL_COUNT` is 56; new tools `glaze_list_reuse_presets`, `glaze_save_reuse_preset`, `glaze_apply_reuse_preset`, `glaze_export_reuse_preset`, `glaze_import_reuse_preset`, `glaze_remove_reuse_preset`.
- `glaze_app::AppView::{Curves, Presets}` drive the new editor views (`--view curves`, `--view presets`); `show_2d_maps` and `maps_tiled` control the 2D map grid shown beside the 3D preview.

See [REUSE.md](REUSE.md) and [NODES.md](NODES.md).

## v1.9.0 additions

- `glaze_core::eval::EvalDevice::{Auto, Cpu, Gpu}` with `parse(&str)`, `as_str()` and `Default` (`Auto`); environment override `GLAZE_EVAL_DEVICE`. `Evaluation` and `evaluate_auto` are unchanged; the CPU eval module also exposes `gaussian_kernel` for the AO blur.
- `glaze_render::compute`: `evaluate_project(project, resolution, device) -> Result<DeviceEvaluation>`, `DeviceEvaluation { evaluation, backend, eval_seconds }`, `EvaluationBackend { requested, used, adapter, backend, device_type, driver, driver_info, software, fallback_reason }` with `adapter_summary()` and `to_json()`, `gpu_unsupported_reason(project, resolution) -> Option<String>`, `shader_source()`, `GPU_NODE_TYPES` and `GPU_MAX_RESOLUTION` (2048). All are re-exported from `glaze_render`. The GPU path covers `uniform`, `fbm`, `ridged`, `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`, `brightness_contrast`, `threshold`, `blend_gray`, `blend`, `ambient_occlusion` and `material`; unsupported graphs, layers, groups, extra channel nodes and resolutions above 2048 px fall back to the CPU with a reason. Tolerance of the GPU-vs-CPU test: float <= 1e-5, 8-bit <= 1/255.
- `glaze_core::layers`: `flatten_layer_stack(project) -> Result<FlattenLayersReport>` and `FlattenLayersReport { layer_count, active_layers, node_id, nodes_before, nodes_after, connections_before, connections_after, stack_bytes, animation_cleared }`. New built-in node `baked_material` (92 built-in nodes) with the `stack` text parameter (4,000,000 character limit); `glaze_core::nodes::is_material_node_type` covers both `material` and `baked_material` (also used by `graph`, `groups`, `plugins` and evaluation).
- `glaze_mcp`: `TOOL_COUNT` is 58; new tools `glaze_flatten_layers` and `glaze_eval_device`; `glaze_render` accepts `device` (`auto|cpu|gpu`) and returns a `device` object.
- CLI: `--device auto|cpu|gpu` on `glaze eval` and `glaze render` (rejected with `--incremental`), `glaze layer flatten <file> [--out FILE] [--json]` (28 top-level commands).
- `glaze_app`: `UiSettings.eval_device` (saved in the settings JSON as `eval_device`), `Editor::flatten_layers() -> Result<FlattenLayersReport>` (one undo step), and `glaze_app::export::ExportSettings.eval_device`. The preview, 3D preview, mesh export and map export honour the setting.

See [releases/v1.9.0.md](releases/v1.9.0.md), [EVALUATION.md](EVALUATION.md) and [NODES.md](NODES.md).


## v2.0.0 additions

### Packs (`glaze_core::packs`)

- `PACK_VERSION = 2`, `SUPPORTED_PACK_VERSIONS = [1, 2]`, `PACK_STATE_FILE =
  "pack-state.json"`. `PackManifest.plugins: Vec<PackPlugin>` (`id`, `name`,
  `description`, `spec`), `InstalledPack.enabled`, `InstalledPack.plugins`.
- `install_pack(pack_dir, library_dir) -> Result<InstalledPack>` validates the manifest,
  presets, plugin specs, relative paths and plugin/node id conflicts against other
  installed packs before copying anything.
- `list_packs`, `find_pack`, `remove_pack`, `set_pack_enabled(library_dir, id, enabled)`,
  `enabled_pack_plugin_specs(library_dir)`, `pack_entries`.
- `plugins::reload_active_plugins_for_library(library_dir)` reloads the active registry
  from the default plugin folder plus every enabled pack spec;
  `plugins::reload_active_plugins()` uses `GLAZE_LIBRARY_DIR` or `.glaze-library`.

### Groups (`glaze_core::groups`)

- `create_group_in_definition(project, parent_group_id, selected, name)` groups nodes
  inside a definition and forwards the parent's exposed ports/parameters to the new
  inner instance.
- `rename_group(project, group_id, name, description)`,
  `expose_port(project, group_id, is_input, node, port, name)`,
  `unexpose_port(project, group_id, is_input, exposed_name)`,
  `reorder_exposed_ports(project, group_id, is_input, exposed_name, new_index)`,
  `dissolve_group(project, group_id) -> Result<Vec<String>>`.
- `CURRENT_VERSION = 4`: nested exposed parameters may target nested group instances and
  are forwarded by group expansion.

### Queue (`glaze_core::queue`)

- `QUEUE_FORMAT = "glaze-queue"`, `QUEUE_VERSION = 1`, `QUEUE_STATE_FORMAT =
  "glaze-queue-state"`. Types `QueueFile`, `QueueJob`, `QueueJobRecord`, `QueueState`,
  `QueueRunSummary` (with `exit_code()`), `QueueStatus`, `QueueProgress`.
- `parse_queue_str(text)`, `load_queue_file(queue_file)`, `default_state_path(queue_file)`,
  `load_queue_state(state_file)`, `queue_status(queue_file, state_override)`.
- `glaze_core::queue_dist`: `run_queue_on_listener(listener, queue_file, state_override, resume, cancel, progress) -> Result<QueueRunSummary>`, `run_queue_distributed_local(queue_file, state_override, resume, cancel, progress, workers) -> Result<QueueRunSummary>`, `run_worker(coordinator, worker_id)`, `run_worker_with_drop(coordinator, worker_id, drop_after_tasks)` and `run_worker_stream(stream, worker_id, drop_after_tasks)`. TCP line-delimited JSON protocol with a worker registry, 2x2 pixel tile tasks (`TILES_PER_JOB = 4`, `TILE_COLS = 2`, `TILE_ROWS = 2`), tile requeue on worker disconnect and state-file resume. `QueueRunSummary` and `QueueState`/`QueueStatus` add `workers`, `tiles_total`, `tiles_done` and `requeues`.
- `run_queue_file(queue_file, state_override, resume, cancel: Option<Arc<AtomicBool>>,
  progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>) -> Result<QueueRunSummary>`.
  Jobs run sequentially through `batch::execute_job`; state is written atomically after
  every job; `resume` reuses intact `ok` jobs and marks them `resumed`.


### v2.1.0 additions

- New built-in generator nodes (96 built-in total): `bezier_curve` (cubic Bezier stroke mask from `p0`..`p3`, `thickness`, `softness`, `samples`), `curve_spline` (smooth stroke through 2-8 points), `path_gradient` (`points`, `mode` along/distance/x/y, `phase`, `repeat`, `samples`) and `path_scatter` (`points`, `shape` circle/square/diamond/star, `count`, `size`, `softness`, `jitter`, `rotation`, `start`, `seed`, `samples`). All are registered in the Generator category after `shape_path`.
- `glaze_core::packs::verify_pack_folder(dir)` and `PackVerifyReport`; constants `PACK_MAX_FILE_BYTES = 8 MiB`, `PACK_MAX_TOTAL_BYTES = 64 MiB`, `PACK_MAX_FILES = 512`.
- `glaze_core::queue_dist` distributed coordinator/worker API (see Queue above) and `QueueProgress::{WorkerJoined, TileStarted, TileFinished}` events.
- MCP `glaze_verify_pack` and the optional `workers` argument on `glaze_queue_run` (64 tools total).

### v2.2.0 additions

- New built-in nodes (116 built-in total, 55 generators): `graph_iterate` (text parameter embeds a serialized `.glaze` subgraph; runs up to 32 iterations, feeds the previous result back through `graph_input`, 2 MB text guard, nesting depth guard 8), `graph_input` (the subgraph feedback input), `scatter_shape` (scatter deterministic shapes over the filled area of an input shape/mask), the twelve shape primitives `shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal`, `shape_heart` (Generator), `mesh_ao` (Post; horizon-sampled ambient occlusion from the tile-wrapped height-field mesh), `pixel_script` (Generator; safe per-pixel script interpreter) and volumetric generators `volume_noise`, `volume_sphere`, `volume_fog`.
- `glaze_core::script`: `SCRIPT_API` (human-readable API reference), `SCRIPT_MAX_CHARS = 4096`, `SCRIPT_MAX_DEPTH = 48`, `SCRIPT_MAX_STEPS = 512`, `SCRIPT_MAX_LOOP = 256`; compile/evaluate entry points used by `pixel_script`. API: inputs `in_a`, `in_b`; builtins `u,v,x,y,size,pi,tau`; functions `sin cos tan asin acos atan atan2 abs sqrt floor ceil round fract frac log exp sign min max pow step smoothstep clamp mix lerp hypot sample_a(dx,dy) sample_b(dx,dy)`; syntax `let`, assignment, `if`/`else`, `while`, `return`, `//` and `#` comments. Syntax errors are validation errors on parameter `script`; runtime errors (unknown name, bad call, division by zero, limits) are evaluation errors attached to the node and parameter `script`. The result clamps to 0..1.
- `glaze_core::queue_dist::QueueSecurity { secret, tls_cert, tls_key, tls_ca, tls_server_name, auth_token, retry_attempts, retry_base_ms }` (v2.4.0 adds the last three fields; default `auth_token: None`, `retry_attempts: 5`, `retry_base_ms: 100`); `generate_self_signed_cert(out_dir, host)` writes `cert.pem`/`key.pem`; `run_queue_on_listener_with_security`, `run_queue_distributed_local_with_security` and `run_worker_with_options` accept the security options while existing functions keep the plain, no-auth defaults.
- MCP `glaze_queue_run` adds optional `secret`, `tls_cert`, `tls_key`, `tls_ca`, `tls_server_name` (64 tools unchanged). New CLI `glaze queue cert --out DIR [--host NAME]` and queue security flags. New editor views `script`, `volume` and `iterate`; screenshots in `assets/screenshots/{script,volume,iterate}-{dark,light}.png`.
- Tests: `crates/glaze-core/tests/v220_nodes.rs`, `crates/glaze-core/tests/v220_queue_security.rs`, `crates/glaze-cli/tests/v220_security.rs`, `crates/glaze-mcp/tests/v220_queue_security.rs` and UI smoke tests in `crates/glaze-app/tests/ui_smoke.rs`.

## v2.3.0 additions

- **Mesh AO (`glaze_core::mesh_bake`)**: `parse_obj`, `load_obj`, `ImportedMesh`, `bake_mesh_ao`, `bake_mesh_ao_with_stats`, `MeshAoStats` (Serializable), `validate_ao_params`, `compute_vertex_ao`. The `mesh_ao` node accepts `mode` (`height_field` fast mode or `mesh`), `mesh_path`, `distance`, `bias` and `samples` (4..256). FBX is not imported.
- **Imported mesh viewport (`glaze_render`)**: `render_imported_mesh_preview`, `write_imported_mesh_preview_png` draw an imported mesh with its baked AO map; maps are `render_imported_mesh_preview` inputs.
- **Exports (`glaze_core::export`)**: `PresetReport` now records `engine`, `normal_flips_green`, `packing`, `manifest` and optional `mesh`; `PresetMeshInfo` and `attach_preset_mesh` write the displaced OBJ mesh entry into `preset.json` after `export_mesh_obj`. `ExportPreset` exposes `packing` and `flips_green`.
- **Filters (`glaze_core::nodes`/`eval`)**: `auto_levels`, `flood_fill_random_grayscale`, `value_processor`, `splatter_circular`; `distance` outputs `out` and `angle`.
- **Queue**: `Job.priority` (-100..100), heartbeat/stale-worker timeout via `GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS` (default 5000 ms), `queue::drain_queue_file` and `queue_dist::drain_queue_distributed_local` finish remaining jobs and stop workers. Queue files, state and job inputs/outputs at rest are not encrypted.
- **MCP**: eight `glaze_filter_*` tools, `glaze_bake_mesh_ao`, `glaze_queue_drain`, plus optional mesh/stale-timeout arguments on `glaze_export_preset` and `glaze_queue_run`.

## v2.4.0 additions

- **Texture-set bake (`glaze_core::bake`)**: `BAKE_SIZES = [256, 512, 1024, 2048]`, `BAKE_MAPS = ["basecolor", "normal", "roughness", "metalness", "ao"]`, `EXR_TILE_SIZE = 64`, `BakePreset::{Draft, Game, Hero, Film}` (`parse`, `from_size`, `size`, `label`, `ALL`), `BakeFormat::{Png, Exr, Both}` (`parse`), `BakeRequest { preset, size, format, normal_convention }` with `resolve(preset, size, format, normal)`, `bake_project`, `bake_file`, `bake_file_names`, `BakeReport`, `BakeFile`, `BakeMapInfo`. `BakeReport` includes `files` (real bytes, width, height, channels, bit depth, FNV-1a hash, tiled flag, format), `total_bytes`, `manifest_bytes`, `output_bytes`, `eval_ms`, `encode_ms`, `total_ms`, `exr_tiled` and `exr_tile_size`. EXR output uses the `exr` crate default `FAST_LOSSLESS` encoding (half-float, 64x64 tile blocks, RLE).
- **Queue hardening (`glaze_core::queue_dist`)**: `QueueSecurity.auth_token`, `QueueSecurity.retry_attempts` (default 5), `QueueSecurity.retry_base_ms` (default 100), `retry_backoff_delay(attempt, base_ms)` (exponential, capped at 2000 ms), `WorkerMsg::Hello.auth_token`, refusal reason `invalid auth token`, worker reconnect with backoff and resume after restart. `run_queue_distributed_local_with_security` and `drain_queue_distributed_local` take `&QueueSecurity`.
- **Batch**: `BatchJob` fields `bake: Option<bool>`, `bake_preset: Option<String>`, `bake_format: Option<String>`, plus `BatchJob::is_bake()` and `BatchJob::bake_request()`.
- **MCP**: new `glaze_bake_texture_set` tool (75 tools total); `glaze_queue_run` and `glaze_queue_drain` accept `auth_token`, `retry_attempts` and `retry_base_ms`.
- **CI guard**: `scripts/capture-shot.sh <out.png> <cmd...>` (`CAPTURE_SHOT_ATTEMPTS`, `CAPTURE_SHOT_RETRY_DELAY`) and `scripts/test_capture_guard.sh`.

## v2.5.0 API additions

- **Image input:** `glaze_core::image_input::{load_image_file, evaluate_image_node, linear_gray_from_rgba, alpha_from_rgba, LoadedImage, ImageColorSpace, ImageWrap, MAX_IMAGE_EDGE}`; `LoadedImage` carries the raw RGBA `Image`, `width`, `height`, `format`, `bit_depth`, `sample_type`, `channels`, `has_alpha`. Built-in nodes `image` (`color`, `gray`, `alpha` outputs; `path`, `color_space`, `wrap` params) and `channel_split` (`in` input; `r`, `g`, `b`, `a` outputs).
- **Channel pack:** `glaze_core::channel_pack::{ChannelPack, ChannelSource, ChannelPackResult, PackedChannelInfo, render_channel_pack, render_channel_pack_with_overrides, render_project_channel_pack, encode_channel_pack_png, describe_channels, quantize, CHANNEL_PACK_CHANNELS, CHANNEL_PACK_MAPS}`. `Project.channel_pack: Option<ChannelPack>` is serialized in format v5; `MaterialMaps.packed: Option<Image>` holds the rendered pack during evaluation and is exported as the `packed` map by `export_target`.
- **Bake to mesh UVs:** `glaze_core::mesh_uv_bake::{bake_mesh_uv, bake_mesh_uv_with_paths, validate_mesh_bake_params, MeshUvBakeRequest, MeshUvBakeReport, MeshUvBakeOutput, MeshUvBakeFile, MESH_BAKE_MAPS, MESH_BAKE_SIZES}`. The module reuses `mesh_bake::{ImportedMesh, load_obj, parse_obj}` and `eval::MaterialMaps`.
- **Import:** `glaze_core::interchange::import_material` now creates `image` nodes for recorded texture paths and a `channel_split` node for packed ORM, then wires the material inputs and saves format v5.
- **MCP:** new tools `glaze_set_image_path`, `glaze_render_channel_pack`, `glaze_set_channel_pack` and `glaze_bake_mesh_uv` (79 tools in v2.5.0; 82 in v2.6.0).


## v2.6.0 API additions

- **Plugin packs and registry (`glaze_core::packs`):** `PackManifest.pack_version:
  Option<String>`, `InstalledPack.version`, `InstalledPack.source`, `PackState.sources`
  and `PackState.versions`; `pack_registry(library_dir) -> Result<PackRegistry>` with
  `PackRegistry { library_dir, plugins_dir, pack_count, packs, skipped }`,
  `PackRegistryEntry`, `PackRegistryPlugin`, `PackSkippedPlugin`;
  `export_installed_pack(library_dir, id, out_dir) -> Result<PackExportReport>` with
  `PackExportReport`; `canonical_manifest_json(manifest)` and `sort_manifest(manifest)`.
- **Plugins (`glaze_core::plugins`):** `load_registry_for_library(plugins_dir,
  library_dir) -> PluginRegistry` builds the registry from the plugins folder plus the
  enabled pack specs without changing the active registry.
- **Image portability (`glaze_core::image_input`, `graph`, `eval`):**
  `resolve_image_path(project_base, raw)`, `relativize_image_path(project_file, raw)`,
  `ImageDecodeCache { decodes, hits }`, `SharedImageCache`, `new_image_cache()`,
  `load_image_cached(project_base, raw, cache)`, `image_decode_counters()`,
  `reset_image_decode_counters()`, `Project.base_dir: Option<PathBuf>` (runtime-only,
  `#[serde(skip)]`), `evaluate_with_image_stats(project, resolution) -> Result<(Evaluation, u64, u64)>`.
- **CLI:** `glaze plugins pack-import <pack-dir>`, `glaze plugins pack-export <id>
  <out-dir>`, `glaze plugins pack-list`, all with `--library <dir>` and `--json`;
  `glaze eval --json` passes add `image_decodes` and `image_cache_hits`.
- **MCP:** new tools `glaze_plugin_pack_import`, `glaze_plugin_pack_export` and
  `glaze_plugin_pack_list` (82 tools total).
- **Editor:** `AppView::Plugins` (Plugins panel) shows the Plugin packs registry section
  with import/export/reload actions; `AppView::ImageInput` resolves project-relative
  paths and reports the resolved path.


## v2.7.0 API additions

- **Memory-aware evaluation (`glaze_core::eval`):** `Evaluation.memory: MemoryReport` carries
  `mode` (`streaming+tiled`, `standard` or `gpu-compute`), `streaming`, `tiled_output`,
  `intermediates_released`, `outputs_retained`, `outputs_total`, `material_map_bytes` and
  `peak_rss_kb` (Linux `/proc/self/status` `VmHWM`, `None` elsewhere).
  `MemoryReport::gpu_compute(outputs_retained, material_map_bytes)`,
  `process_peak_rss_kb() -> Option<u64>`, `material_map_bytes(&MaterialMaps) -> u64` and
  `Image::byte_len() -> u64`. In streaming mode the evaluator moves material and layer
  node outputs out of the output map (`resolve_material_node_take`) instead of cloning
  them and clears any remaining pinned outputs before returning; maps stay bit-identical.
- **Tiled preview output (`glaze_core::export`):**
  `write_tiled_preview_png(path, base_color) -> Result<()>` writes the 2x2 tiled 8-bit RGB
  preview row by row through a streaming PNG writer instead of building an 8192x8192 f32
  image. `export_map_set` uses it for `preview_tiled.png`; `encode_png` reads colour
  buffers directly without `to_rgba()` and `export_map_set` skips the normal-map clone
  for the OpenGL convention.
- **CLI:** `glaze render`, `glaze export`, `glaze preset` and `glaze eval` print or emit
  the memory report (`glaze eval --json` adds top-level `memory`; `render`/`export`/
  `preset` print `Memory: <mode> ... peak process RSS`; `export --json` and `preset
  --json` add `memory`). `glaze batch` MCP `glaze_batch` accepts `resume`, `log_dir` and
  `report_path`.
- **Editor:** `glaze-app --batch-resume` and `glaze-app --batch-log-dir <DIR>` set the
  Batch panel initial state for tests/screenshots; the Batch panel can browse a job file
  and log folder, reset the log folder to the default, validates that the log folder is
  not a file, and shows the resolved log folder and resume plan. The Settings panel has
  a Memory-aware evaluation section with the live process peak RSS on Linux.


## v2.8.0 API additions

- **Row-streamed final maps (`glaze_core::stream_maps`):** `StreamedMaps { width, height,
  base, layers, extra_outputs, channel_pack, prebuilt }` with `resolution()`,
  `is_row_streamed()`, `map_row(key, y) -> Result<MapRow>` and
  `packed_row(y, bit_depth) -> Result<MapRow>`; `StreamedLayer` (`new`, `from_source`),
  `MapRow { color, pixels }`; `StreamedSource::{Memory, Spilled}`,
  `SpillSession::new()`, `SpillSession::spill_material(maps, tag)`, `SpilledMaps`,
  `SpillDir`. Spilled material rows live in a temporary folder that is deleted when the
  last plan is dropped.
- **Streamed evaluation and export (`glaze_core::eval`, `glaze_core::export`):**
  `evaluate_streamed_maps(project, resolution)`,
  `evaluate_streamed_maps_with_threads(project, resolution, threads)`,
  `StreamedEvaluation { resolution, maps, channels, order, memory }`,
  `MemoryReport.streamed_maps`; `export_streamed_map_set`,
  `export_streamed_map_set_selected`, `write_streamed_packed_png`,
  `write_tiled_preview_streamed_png`, `write_row_stream`, `write_row_stream_mode`.
  `MemoryReport.peak_rss_kb` is now a real high-water value on Linux, macOS and Windows
  (`process_peak_rss_kb`).
- **On-disk image cache (`glaze_core::image_cache`, `glaze_core::image_input`):**
  `ImageCacheConfig { dir, max_bytes }` with `from_env`, `default_image_cache_dir`,
  `default_image_cache_max_bytes`, `load_cached_image`, `store_cached_image`,
  `prune_to_cap`, `image_cache_info`, `image_cache_info_for`, `clear_image_cache`,
  `clear_image_cache_for`, `cached_image_bytes`, `ImageCacheInfo`, `ImageCacheCleared`,
  `Sha256`, `sha256_file_hex`; `load_image_cached` now checks and fills the disk cache;
  `image_disk_cache_counters() -> (hits, misses, hit_ns, miss_ns)` and
  `reset_image_disk_cache_counters()`.
- **CLI:** `glaze cache info|clear [--json]`; `glaze render` uses the streamed plan;
  `glaze eval --json` adds `image_disk_cache`.
- **MCP:** new `glaze_cache` tool (`action`: `info` default or `clear`; 83 tools total).
- **Editor:** Settings panel adds an Image decode cache section (entries, used MiB, folder
  ready badge, current size and cap, Clear cache action). Queue panel adds Log folder
  text/Browse/Default, resolved Logs line, resume plan caption and a Resume ok jobs
  toggle; `glaze-app --queue-resume` and `--queue-log-dir <DIR>` set the initial state.

## v2.9.0 API additions

- **Streamed batch, queue and export:** `glaze_core::interchange::{can_stream_target, export_target_streamed}`
  write generic PNG 8/16-bit targets row by row from `StreamedMaps`; `glaze_core::export::export_preset_streamed`
  writes Unity/Unreal/glTF presets from streamed rows; `StreamedMaps::materialize()` backs fallback targets.
  `batch::execute_job` routes CPU jobs at 2048 px and above through streamed evaluation; the distributed queue
  coordinator runs those jobs through the streamed path instead of assembling tile maps. `BatchJobResult` and
  `QueueJobRecord` add `peak_rss_kb: Option<u64>`, `memory: Option<MemoryReport>` and `log: Option<String>`.
- **Queue log files:** `batch::write_job_log(log_dir, id, text) -> Result<PathBuf>`;
  `queue::{QueueRunOptions, run_queue_file_with_options, queue_log_dir, set_queue_log_dir_override}`,
  `GLAZE_QUEUE_LOG_DIR`; every queue job gets a `<safe id>.log` file in the resolved folder (default
  `batch-logs/` next to the queue file) with the batch log content class, and `log` names the path in reports,
  state and status. MCP `glaze_queue_run` and `glaze_queue_drain` accept `log_dir`.
- **Spill control:** `stream_maps::{set_spill_dir_override, spill_root, check_spill_dir, last_spill_stats,
  SpillDir, SpillSession::spill_totals}`; precedence is explicit override, `GLAZE_SPILL_DIR`, then the system
  temp folder. `SpillDir::drop` removes the run's `glaze-stream-<pid>-<stamp>` subfolder on drop and every error
  path; `check_spill_dir` refuses a path that is a file. `MemoryReport` adds `spill_bytes_written` and
  `peak_spill_bytes` (serde default 0), carried by `glaze eval --json`, `glaze export --json`, batch/queue reports
  and the editor Settings panel (`UiSettings.spill_dir`).
- **CLI:** global `--spill-dir DIR`; `glaze queue run|drain --queue-log-dir DIR`.
- **Editor:** `glaze-app --spill-dir <DIR>` and `--settings-spill`; Settings **Spill folder** card with Browse,
  Default, active root, directory-check danger notice and written/peak spill badges; Queue summary shows each
  job's log path and memory line.

## v3.0.0 API additions

- **Thread control (`glaze_core::eval`):** `set_threads_override(Option<usize>)` and `threads_override()`;
  `default_eval_threads()` now resolves explicit override, then `GLAZE_THREADS`, then legacy
  `GLAZE_EVAL_THREADS`, then available CPU parallelism. `EvalStats` adds `cache_hits`, `cache_misses`,
  `cache_hit_ms` and `cache_store_ms`. Independent graph branches evaluate on a thread pool inside one job and
  merge in deterministic wave/id order; spill files use the existing `SpillSession`.
- **On-disk incremental cache (`glaze_core::eval_cache`):** `IncrementalCacheConfig { dir, max_bytes, enabled }`
  with `from_env` (`GLAZE_INCREMENTAL_CACHE_DIR`, `GLAZE_INCREMENTAL_CACHE_MAX_MB`,
  `GLAZE_INCREMENTAL_CACHE=0`), `begin_run`, `end_run`, `lookup`, `store`, `last_stats`,
  `incremental_cache_info`, `incremental_cache_info_for`, `clear_incremental_cache`,
  `clear_incremental_cache_for`, `IncrementalCacheInfo`, `IncrementalCacheCleared`, `CacheRunStats`.
  Entries are content-keyed by the node graph hash, parameters, resolution, seed and mode, size-capped
  oldest-first, and verified when read. `MemoryReport` adds `threads_used`, `cache_hits`, `cache_misses`,
  `cache_hit_ms` and `cache_store_ms` (serde default 0).
- **Reports:** batch (`BatchJobResult.memory`), queue (`QueueJobRecord.memory`), `glaze eval --json` (`memory` and
  `passes[]`) and MCP `glaze_eval_incremental` carry the new fields. CLI `--threads N`, `glaze-app --threads N`
  and `--settings-threads`; `glaze cache info|clear` manage both caches.
- **MCP:** every tool schema accepts the optional `threads` argument; the call wrapper applies it to that call
  only and restores the previous override. `glaze_eval_incremental` reports `threads_used` and per-pass cache
  hit/miss counts and timings.
- **Editor:** `UiSettings.threads` (0 = Default), thread picker in Settings, incremental cache size, Clear cache
  and last hit/miss readout; Batch and Queue panels show threads used and cache reuse per job.


## v3.2.0 API additions

- **Prompt-to-graph engine (`glaze_core::design`):** `design(text, seed, variants) -> Result<DesignResult>`,
  `design_variant(text, seed, index) -> Result<DesignVariant>`, `parse_prompt(text) -> Result<ParsedPrompt>`,
  `recipe(id) -> Option<&'static Recipe>`, `recipe_json()`, `variant_file_name(number)`, `closest_starter()`,
  and the constants `RECIPES`, `NOISE_FAMILIES` and types `Recipe`, `Finish`, `ParsedPrompt`, `DesignVariant`,
  `DesignResult`, `DesignSummary`, `VariantSummary`. The same public items are re-exported from the crate root.
  `design` validates every generated variant strictly, returns variants that differ by seed, noise family and
  wear amount, and records a stated closest-match fallback for unknown prompts. No network or API key is used.
- **CLI:** `glaze design <PROMPT> [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]` writes
  `variant-N.glaze` files, `design.json` and optional per-variant CPU map sets; `glaze-app --bench-design-json`
  reports the prompt-to-inserted-graph median/mean/min/max timings.
- **MCP:** `glaze_design` and `glaze_list_design_recipes` (server tool count 88).
- **Editor:** `AppView::Design` (`--view design`), Design panel state with prompt, seed, variant count, worker
  thumbnails and empty/loading/error/done/fallback states; `AppOptions.design_prompt` and
  `AppOptions.design_state` support screenshots and smoke tests.

## v3.3.0 API additions

- **Recipes (`glaze_core`):** `RecipeSpec`, `KeywordSlots`, `TemplateNode`, `TemplateConnection`, `TemplateGraph`, `RecipeIssue`, `RecipeCatalog`, `BindingContext`, `parse_recipe_str`, `parse_recipe_value`, `validate_recipe`, `validate_recipe_file`, `load_recipe_catalog`, `load_custom_recipes`, `recipes_dir`, `install_recipe_file`, `remove_recipe`, `export_recipe_spec`, `build_spec_project`, `spec_json`, `RECIPE_FORMAT`, `RECIPE_VERSION`, `RECIPES_DIR`.
- **Design (`glaze_core`):** `builtin_recipe_spec`, `catalog_json` (extended catalog), `BlendInfo` (new fields on `ParsedPrompt`: `user_supplied`, `blend`, `blend_note`), `run_design_batch`, `DesignBatchReport`, `BatchPromptReport`, `BatchVariantReport`, `BatchFileHash`, `save_variant_to_library` and `SavedDesignVariant` in `glaze_core::library`.
- **CLI:** top-level `glaze recipes list|validate|install|remove|export` and `glaze design --file <prompts.txt> --out DIR [--variants N] [--render] [--json]` (39 top-level commands).
- **MCP:** `glaze_list_design_recipes` now returns the full catalog with user-supplied recipes and skipped files; new `glaze_validate_design_recipe` and `glaze_install_design_recipe` (server tool count 90).
- **Editor:** Design panel tabs Generate / Compare / Queue / Recipes, 1024 px lit compare previews, save-to-library with 0–5 stars and `--design-state browser|compare|queue|saved` automation states.

## v3.4.0 recipe save, round trip and recipe pack symbols

`glaze_core::recipe_spec` adds:

- `SaveRecipeInput { id: Option<String>, name: Option<String>, summary: Option<String>, keywords: Vec<String> }` — input for saving a graph as a recipe; `name: None` uses the project name and `Some("")` is refused.
- `RecipeParams { base_scale, seed, scale, wear, resolution }` — the optional `params` block stored in saved recipe specs (`Default`: 6.0, 1, 1.0, 0.25, 1024).
- `TemplateLayer` and `TemplateGraph { nodes, connections, layers }` — layers stored in a saved graph template.
- `project_to_recipe_spec(project, input) -> Result<RecipeSpec>` — validate a project and snapshot its nodes, links, layers and params as a `glaze-recipe` v1 spec.
- `save_project_as_recipe(project, input, dir) -> Result<(RecipeSpec, PathBuf)>` — validate and write `<dir>/<id>.json`; an empty graph, empty explicit name, shadowing/duplicate id or invalid graph returns a plain error and writes nothing.
- `build_recipe_round_trip(spec) -> Result<Project>` — rebuild a project from a saved spec using its `params` block.
- `RecipePackManifest { format, version, name, description, recipes: Vec<RecipePackEntry> }`, `RecipePackEntry { file, id, name }`, `RecipePackReport { pack, name, count, recipes, path, dir }`.
- `export_recipe_pack(files, out, name) -> Result<RecipePackReport>` — validate recipe JSON files and write a deterministic stored-only zip with `pack.json` and `recipes/<id>.json`.
- `read_recipe_pack(path) -> Result<(RecipePackManifest, Vec<(RecipePackEntry, RecipeSpec)>)>` — strictly read and validate a pack; errors name `pack.json` or the failing zip entry.
- `install_recipe_pack(path, dir) -> Result<RecipePackReport>` — validate a whole pack, then write `<dir>/<id>.json` for every recipe; nothing is written on failure.

`glaze_core::design` adds `BlendLayerInfo { recipe_id, recipe_name, keyword, user_supplied }`; `BlendInfo` now also carries `layers: Vec<BlendLayerInfo>` and `material_count` while keeping the legacy first-layer fields. `ParsedPrompt.blend` is populated for 2-4 materials and `ParsedPrompt.blend_note` carries the plain fallback reason.

`glaze_core::export` adds crate-visible `zip_read_stored` for strict stored-entry zip reading with CRC verification.

CLI: `glaze recipes save`, `glaze recipes pack`, `glaze recipes unpack`. MCP: `glaze_export_recipe_pack`, `glaze_install_recipe_pack` (92 tools).

## v3.5.0 recipe variations, seam proof and export preset symbols

- `glaze_core::recipe_spec`: `RecipeVariations`, `VariationRange`, `variation_seed`, `variation_params`, `build_recipe_variation`, `load_recipe_source`, `run_recipe_variations`, `RecipeVariationChange`, `RecipeVariationFile`, `RecipeVariationOutput`, `RecipeVariationsReport`. `RecipeSpec.variations` is optional, strict and omitted from JSON when `None`.
- `glaze_core::tile`: `SEAM_DIFF_THRESHOLD` (0.06), `seam_check_images`, `seam_check_maps`, `seam_check_selected`, `SeamReport`, `SeamOverall`, `SeamMapReport`.
- `glaze_core::export_preset`: `NamedExportPreset`, `validate_export_preset`, `validate_export_presets`, `list_export_presets`, `find_export_preset`, `save_export_preset`, `remove_export_preset`, `apply_export_preset`, `ExportPresetApplyReport`; all re-exported from the crate root with `NamedExportPreset`.
- `.glaze` format: `CURRENT_VERSION = 6`; `Project.export_presets: Vec<NamedExportPreset>`; v1-v5 migrate losslessly in memory and validation rejects presets on version < 6.
- `glaze_mcp`: `TOOL_COUNT` is 98; new tools `glaze_recipe_variations`, `glaze_check_seam`, `glaze_list_export_presets`, `glaze_save_export_preset`, `glaze_apply_export_preset`, `glaze_remove_export_preset`.
- CLI: 41 top-level commands, including `glaze check seam` and `glaze export-preset`, plus `glaze recipes vary`.

## v3.6.0 curve validation and graph tool symbols

- `glaze_core::color`: `parse_curve(text) -> Result<Vec<[f32; 2]>>` and `parse_point(text) -> Result<[f32; 2]>`. Both are strict: unsorted x, duplicate x, fewer than two curve points, malformed values and values outside 0..1 return a validation error naming the failing 0-based index. `sample_curve` is unchanged.
- `glaze_core::nodes`: `CurveParamKind` (`Curve`, `Path`, `BezierHandle`), `curve_param_kind(node_type, param)`, `node_curve_params(node_type)`. `validate_text_param(node_type, param, text)` now applies the strict curve rules; the node registry also exposes `bezier_curve`, `spline`, `curve_spline`, `path_gradient`, `path_scatter`, `spline_warp`, `shape_path`, `curve_remap`, `value_processor` and `curve_gradient` parameters through this metadata.
- `glaze_core::graphops`: `tidy_project(&mut Project) -> Result<TidyReport>`, `unused_nodes(&Project) -> Result<UnusedReport>`, `collapse_nodes(&mut Project, &[String], name) -> Result<CollapseReport>`, `is_output_node_type(node_type)`; re-exported from the crate root with `TidyReport`, `UnusedReport`, `UnusedNode` and `CollapseReport`. Constants `TIDY_NODE_W` (220), `TIDY_NODE_H` (90), `TIDY_GAP_X` (60), `TIDY_GAP_Y` (40), `TIDY_MARGIN` (40).
- `glaze_app::Editor`: `set_param`, `set_param_live` and `validate_param_value` validate curve, path and Bezier-handle parameters strictly; `tidy_graph() -> Result<TidyReport>`, `unused_graph_nodes() -> Result<UnusedReport>` and `collapse_nodes_to_group(&[String], name) -> Result<CreateGroupResult>` each record one undo step.
- `glaze_mcp`: `TOOL_COUNT` is 101; new tools `glaze_graph_tidy`, `glaze_graph_unused`, `glaze_graph_collapse`.
- CLI: `glaze graph tidy PROJECT [--in-place|--out FILE] [--json]`, `glaze graph unused PROJECT [--json]`, `glaze graph collapse PROJECT --nodes ID,ID --name NAME [--json]`.

## v3.7.0 node preview, levels editor and histogram symbols

- **Histograms (`glaze_core::histogram`, re-exported from the crate root):** `MapHistogram { map, bins, bin_edges, pixels, min, max, mean, median }`, `HistogramReport { size, maps, reports }`, `histogram_image(image, map, bins) -> Result<MapHistogram>`, `map_histogram(project, map, bins) -> Result<MapHistogram>`, `map_histograms(project, maps, bins) -> Result<HistogramReport>`, `histogram_report(project, maps, bins) -> Result<HistogramReport>`, `material_map_image(map_set, map) -> Result<Image>`, `image_percentile(image, percentile) -> Option<f32>`, `auto_levels_points(image, low_percentile, high_percentile) -> Option<(f32, f32)>`, `validate_histogram_bins(bins) -> Result<usize>`, `HISTOGRAM_DEFAULT_BINS` (32) and `HISTOGRAM_MAX_BINS` (1024). Grayscale maps sample the channel, colour maps sample Rec. 709 luma, values clamp to 0..1, bins are equal-width and the median is exact from sorted samples.
- **CLI:** top-level `glaze histogram PROJECT --map LIST --bins N [--json]` (42 top-level commands). `crates/glaze-cli/tests/v370_features.rs` checks known-image bins, stats and byte-identical JSON output.
- **MCP:** `glaze_map_histogram` takes `project`, optional `path`, optional `map` (name or list) and optional `bins`; `TOOL_COUNT` is 102.
- **Editor (`glaze_app`):** `node_previews::{CanvasPreviewMode, NodePreviewWorker, CanvasPreviews, NodePreviewStatus}`, `levels::{LevelsKind, LevelsState, levels_kind, upstream_signature, gamma_encode, gamma_decode}`, `AppOptions.canvas_preview`, `preview_state`, `levels_state`, `preview_map`; `CanvasPreviews` reuses an `IncrementalEvaluator` across warm runs and drops stale job ids. `glaze-app` flags `--canvas-preview`, `--preview-state`, `--levels-state`, `--preview-map`. UI smoke `window_shows_v370_node_previews_levels_editor_and_histograms` covers previews, states, levels editor, geometry and histogram fields.

## v3.8.0 layer stack flatten and free-form group symbols

- `glaze_core::layers::flatten_stack(project) -> Result<FlattenStackReport>` merges the whole layer/blend stack into plain wired nodes (one `layer_blend` per active layer, `normal_from_height` helpers when needed, one final `material`), prunes unused layer nodes, expands groups, clears layers/animation and validates strictly. Refuses projects with no layers, `baked_material` layers or invalid graphs without mutation.
- `glaze_core::layers::FlattenStackReport { material_node_id, new_node_ids, blend_node_ids, layer_count, active_layers, nodes_before, nodes_after, connections_before, connections_after, nodes_pruned, groups_expanded, animation_cleared }`.
- `glaze_core::layers::blend_layer_maps(base, top, mode, opacity, mask)` shares the live layer composition math; the built-in Operation node `layer_blend` wraps it with inputs `base_*`, `top_*` (color, height, normal, roughness, metallic, ao), optional `mask`, params `mode` (`normal, add, multiply, overlay, screen, max, min, height`) and `opacity`, and outputs `base_color, height, normal, roughness, metallic, ao`.
- Legacy `flatten_layer_stack`, `FlattenLayersReport` and `baked_material` are unchanged.
- `glaze_core::groups::is_forbidden_group_member(node_type)` is public; `glaze_core::groups::delete_node_in_group(project, group_id, node_id)` removes a definition node and cleans exposed ports/params and recursive parent references; rejects deleting the last node.
- `glaze_app::Editor::flatten_stack()` performs the plain-node flatten as one undo step, selects the final material and stores `last_flatten_report()`. `add_node` refuses forbidden terminal/group member types inside group view; `remove_node` inside group view routes to `delete_node_in_group` as one undo step; `move_node`, `connect`, `disconnect`, `add_node` and `remove_node` edit the open group definition through `apply_view`.


## v3.9.0 node profiler symbols

- **New module `glaze_core::profile` (re-exported from the crate root):** `NodeProfile { node_id, node_type, order, wave, wave_size, evaluated, cached, time_ms, share_percent, inputs }`; `Hotspot { rank, node_id, node_type, time_ms, share_percent, suggestion }`; `MapHash { map, sha256 }`; `ProfileReport { project, resolution, threads, graph_total_ms, node_total_ms, parallel_share_percent, parallel_waves, max_parallelism, total_nodes, evaluated_nodes, cached_nodes, cache_hits, cache_hit_ms, cache_store_ms, nodes, hotspots, suggestions, map_hashes }`.
- **Functions:** `profile_project(project, resolution) -> Result<ProfileReport>`, `profile_project_with_threads(project, resolution, threads) -> Result<ProfileReport>`, `profile_project_with_evaluation(project, resolution) -> Result<(Evaluation, ProfileReport)>`, `profile_project_with_evaluation_and_threads(project, resolution, top, threads) -> Result<(Evaluation, ProfileReport)>`, `map_sample_sha256(image) -> String`, `evaluation_map_hashes(evaluation) -> Vec<MapHash>`, `validate_map_keys(keys) -> Result<()>` and `select_map_hashes(report, keys) -> Result<()>`.
- The evaluator wave loop accepts an optional internal timing collector and records wall time around each node's own node code; node code, wiring, order and output buffers are unchanged. Cached nodes report `evaluated=false`, `cached=true`, `time_ms=0` and count in `cache_hits`/`cached_nodes`. `parallel_share_percent` is `clamp((1 - graph_total_ms / node_total_ms) * 100, 0, 100)` when more than one thread is used and node total exceeds graph total, else 0. `parallel_waves` counts multi-node waves that ran with more than one thread (0 for one thread); `max_parallelism` is capped by the thread count. `share_percent` is each evaluated node's share of summed evaluated node time. Hotspot suggestions use only measured node/input times and direct graph connections: own work for nodes without inputs, a heavy node fed by a cheap input, look upstream when evaluated inputs add at least half of node time, cache notes and a single-node-wave note. See [PROFILING.md](PROFILING.md).
- **Byte identity:** core tests in `crates/glaze-core/tests/v390_features.rs` compare raw map hashes and real PNG bytes with and without profiling at 64 and 512 px for `painted_metal`, `engine_trim` and `layered_stone_wall`; all maps stay byte-identical.
- **CLI and MCP:** `glaze profile PROJECT [--size N] [--map M] [--top N] [--json]` (44 top-level commands) and MCP `glaze_profile_graph` with `path`, optional `size`, `map` and `top` (default 8; 104 tools). The JSON root is the report object plus `path`.
- **Editor (`glaze_app`):** `AppView::Profiler` (`--view profiler`), `AppOptions.profile_state` (`--profile-state empty|working|error|done|sorted`), background worker profiling, sortable per-node table, share bars, hot-node highlighting, empty/working/error/done states and keyboard shortcuts. UI smoke `window_shows_v390_profiler_panel_in_all_states_and_themes` covers all states in both themes at 1440x900 and the panel at 1280x800.
