# Changelog

All notable changes to Glaze are documented here. The format follows Keep a Changelog and the project uses semantic versioning. The release workflow publishes the section for the tagged version as the GitHub release body.

## [2.1.0] - 2026-12-22

- **Distributed render queue.** `glaze queue run <file> --workers N [--listen ADDR]` starts a coordinator on a TCP socket and N local `glaze queue worker` processes; `glaze queue worker --coordinator ADDR [--id NAME]` joins from another terminal or machine. Jobs split into 2x2 pixel tiles (16 tiles for the four-job example), the coordinator keeps a worker registry, a dropped worker returns its unfinished tile to the queue (`requeues` count), and state written per job resumes after a full stop. Summary/state/status add `workers`, `tiles_total`, `tiles_done`, `requeues`; MCP `glaze_queue_run` accepts optional `workers`.
- **Curve and path node gaps closed.** New generator nodes after `shape_path`: `bezier_curve` (p0-p3 cubic Bezier stroke), `curve_spline` (smooth stroke through up to 8 points), `path_gradient` (along/distance/x/y gradient) and `path_scatter` (deterministic shape scatter along a path). Node count is 96; `docs/NODES.md` marks the curve/path gaps closed and lists the larger open gaps honestly.
- **Pack safety verification.** `verify_pack_folder` checks manifest schema, path escape (absolute, `..`, backslashes, drive colons, `%` tricks, symlinks), UTF-8 text and image signatures, oversized/binary files (8 MiB file, 64 MiB pack, 512 files) and duplicate ids across materials, node presets, groups and plugins before install; refusal names the reasons and changes nothing. `glaze packs verify <dir> [--json]`, MCP `glaze_verify_pack` (64 tools), editor Packs panel verified/refused badges and Verify button.
- **Benchmark harness with peak memory.** `scripts/bench_v210.sh` / `scripts/bench_v210.py` measures wall time and peak RSS in a fresh helper process, writes `benchmarks/v210.json` and prints a Markdown table naming VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, llvmpipe, no hardware GPU). 4-job set at 128 px: 1 worker median 98.280 ms, 2 workers median 89.279 ms, sequential 69.099 ms, resume 3.735 ms, pack verify 5.220 ms, peak RSS 18.8 MB.
- **UI.** Queue panel adds Workers control (1-8), worker badges, tile progress and requeue count; Packs panel adds verification state and Verify button (`check-circle-16`, `alert-16`). Primer tokens light/dark, Octicon SVGs only, above the fold at 900 px; new screenshots `packs-verify-{dark,light}.png` and `queue-workers-{dark,light}.png`; showcase renders refreshed.
- **Docs and version.** Version 2.1.0 everywhere; README, CHANGELOG, ROADMAP, BENCHMARKS, PERFORMANCE, CLI, API, DECISIONS, USER_GUIDE, PLUGINS, PACKS, BATCH, PROGRESS, regenerated NODES.md (96 nodes) and MCP.md (64 tools), new `docs/releases/v2.1.0.md`.

## [2.0.0] - 2026-12-22

Cross-project plugin packs, free-form nested group editing with `.glaze` format v4, and a resumable render queue.

- **Cross-project plugin packs.** Pack manifest `glaze-pack` v2 (`PACK_VERSION = 2`, accepts versions 1 and 2) adds `plugins: [{ id, name, description, spec }]` beside materials, group presets and node presets, so one folder carries material `.glaze` projects, group presets, node presets and declarative plugin specs together. `glaze_core::packs`: `set_pack_enabled`, `enabled_pack_plugin_specs`, `plugins::reload_active_plugins_for_library`; enabled/disabled state lives in `<library>/pack-state.json` (`{"disabled":[...]}`), disabled packs stay installed but their plugin specs do not load, and enabling or installing a pack reloads the registry from the default plugin folder plus every enabled pack spec. Installation validates the manifest, every preset, every plugin spec and plugin id/node id conflicts with other installed packs before changing anything; bad or conflicting packs fail with a clear reason and leave the library untouched. CLI `glaze packs install|list|enable|disable|remove` (30 top-level commands; the v1.4.0 `glaze pack` commands still work). MCP `glaze_enable_pack`, `glaze_disable_pack` (63 tools total). Editor Packs panel shows enabled/disabled badges, Enable/Disable buttons (`play-16`/`stop-16`), a **Plugin specs** section per pack (`plug-16`) and reloads the plugin registry on install, enable, disable and remove. The bundled starter pack (`packs/starter`) is now a v2 pack with a `starter_tiles` plugin spec (`plugin_starter_tiles`); new example `examples/packs/studio/` carries two materials, one group preset, one node preset and the `studio_tiles` plugin spec.
- **Free-form group editing and `.glaze` format v4.** Format version `CURRENT_VERSION = 4`; exposed group parameters may target nested group instances and are forwarded during expansion, while v1, v2 and v3 files load losslessly and save as v4. New core operations `groups::create_group_in_definition` (group nodes inside a definition and forward the parent's exposed ports and parameters to the new inner instance), `rename_group`, `expose_port`, `unexpose_port`, `reorder_exposed_ports` and `dissolve_group` (flatten every instance of a group, prune unused definitions, validate, and roll back on error). Editor nested view routes create, delete, move, connect, disconnect, parameter edits, grouping and undo/redo into the open group definition, with value-live drags; the Groups panel adds a nested editing banner with **Back** (`chevron-left-16`), group rename, **Dissolve** (`trash-16`), per-port reorder buttons (`chevron-up-16`/`chevron-down-16`) and expose/unexpose controls. CLI `glaze groups rename|expose|unexpose|reorder|dissolve`; MCP `glaze_edit_group` with actions `rename|expose|unexpose|reorder|dissolve`. Grouped projects save and reopen with byte-equal group definitions, nodes and connections.
- **Resumable batch render queue.** New `glaze_core::queue` module with strict `glaze-queue` v1 queue files (jobs carry `document`, `out`, `target`, `format`, `size`, `maps`, `material`; unknown fields, bad targets/formats/maps/sizes and missing documents are rejected) and `glaze-queue-state` state files (`<stem>.state.json`) written atomically after every job. `run_queue_file` runs jobs sequentially through the existing batch job executor with start/done progress events, a shared cancel flag (the current job finishes, the rest are marked `cancelled`) and resume mode that reuses `ok` jobs whose recorded output files still exist with the same size. Real summary: per-job status, wall ms, export ms, output bytes and files, totals, resumed count, and `exit_code()` (0 all ok, 2 any failed/cancelled/pending; CLI usage/validation errors exit 1). CLI `glaze queue run <file> [--resume] [--progress] [--state FILE] [--json]` and `glaze queue status <file> [--json]`; MCP `glaze_queue_run`, `glaze_queue_status`. Editor **Queue** toolbar tab and `--view queue` panel (also `--queue-file <FILE>` and `GLAZE_QUEUE_FILE`): queue file field, Resume checkbox, Load/Start/Stop with real Octicons, progress bar, job table with status badges, summary card with per-job times and byte counts, and an error notice. Example queue `examples/queue/jobs.json` (four 128 px jobs, 314,195 bytes of output).
- **UI quality.** Every new control uses Primer tokens and existing Primer components (`badge`, `notice`, `card`, `progress_bar`, `thin_rule`, icon buttons) in light and dark modes with built-in Octicon SVGs only (`list-unordered-16`, `plug-16`, `play-16`, `stop-16`, `trash-16`, `chevron-up-16`, `chevron-down-16`, `chevron-left-16`, `workflow-16`); no typed glyphs or emoji. The Packs, Queue and Groups windows stay inside 1440x900 with their key controls and first content above the fold; all three were captured and inspected in dark and light.
- **Docs, examples, tests, screenshots and benchmark.** New [releases/v2.0.0.md](releases/v2.0.0.md), regenerated NODES (92 nodes) and MCP (63 tools), updated README, PACKS, GROUPS, BATCH, FORMAT, MIGRATION, CLI, API, DECISIONS, PLUGINS, USER_GUIDE, BENCHMARKS, PERFORMANCE, PROGRESS, ROADMAP and docs index. Fresh dark and light Primer screenshots `packs-plugins-*`, `queue-*`, `groups-nested-*` under `assets/screenshots/` and refreshed showcase renders. Measured numbers in `benchmarks/v200.json` from host `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, software Vulkan llvmpipe, no hardware GPU): queue run 4 jobs at 128 px median 71.221 ms (3 runs, 314,195 bytes output), resume median 2.259 ms (4 jobs reused), pack install median 4.591 ms, group rename median 1.598 ms, group dissolve median 1.875 ms. Tests: `crates/glaze-core/tests/v200_features.rs`, `crates/glaze-cli/tests/v200_cli.rs`, MCP stdio test and editor UI smoke test cover packs install/list/enable/disable/remove, bad/conflicting pack rejection with no change, plugin loading when enabled, nested group create/rename/expose/reorder/unexpose/dissolve, lossless v4 save/reopen, queue run/stop/resume/status, and the new panels.

## [1.9.0] - 2026-12-22

Optional GPU compute path for material evaluation and flattening a layer stack into one material.

- **Optional GPU compute path.** New wgpu compute module `glaze_render::compute` (`crates/glaze-render/src/compute.rs`) with WGSL kernels for 14 built-in node types (`uniform`, `fbm`, `ridged`, `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`, `brightness_contrast`, `threshold`, `blend_gray`, `blend`, `ambient_occlusion`, `material`, plus an internal `blur` kernel for AO) and read-back of the material node's seven maps. GPU-supported presets: `enamel_paint`, `marble`, `velvet` and the example `examples/materials/animated_ceramic.glaze`; other graphs, layers, resolutions above 2048 px and extra channel nodes fall back to the CPU with a reason. `EvalDevice { Auto, Cpu, Gpu }` in `glaze_core::eval` (`GLAZE_EVAL_DEVICE` env); `Auto` needs a non-software adapter and falls back to CPU otherwise; explicit `Gpu` accepts a software adapter and labels it `software: true`. Factory `glaze_render::evaluate_project(project, resolution, device) -> DeviceEvaluation { evaluation, backend, eval_seconds }`; `EvaluationBackend` records requested/used device, adapter, backend, device type, driver, software flag and fallback reason. Comparison test `crates/glaze-render/tests/v190_compute.rs`: naga validation of every kernel, GPU vs CPU on four presets at 96/192 px with written tolerance float <= 1e-5 and 8-bit <= 1/255 (observed 1.19e-7 and 0/255), fallback and CPU-only checks. CLI `--device auto|cpu|gpu` on `eval` and `render` (`--incremental` rejects `gpu`), `device` object in JSON output; MCP `glaze_eval_device` and a `device` argument on `glaze_render` (58 tools). Editor Settings **Evaluation** section with Auto/CPU/GPU Primer tabs and Octicons (`sync-16`, `cpu-16`, `project-16`), saved as `eval_device`; preview, 3D preview, mesh export and map export use the chosen device and the preview footer names the evaluator that ran.
- **Layer-stack flatten.** New built-in node `baked_material` (PBR, 92nd node, seven outputs, no inputs; `stack` text parameter holds the serialized `.glaze` project of the stack, limit 4,000,000 characters, empty stack renders neutral grey, nested depth guard 8). `glaze_core::layers::flatten_layer_stack(project) -> FlattenLayersReport` replaces the stack with one `baked_material` node (id of the base material), clears layers, connections, groups and animation, validates and re-evaluates the embedded stack so rendered maps are byte-identical to the live stack. CLI `glaze layer flatten <file> [--out FILE] [--json]` (28 top-level commands); MCP `glaze_flatten_layers`; editor Layers panel **Flatten** button (`container-16`) in one undo step. Tests compare all seven maps byte-for-byte at 64, 128 and 256 px for the four layered presets, an added masked layer and a tiny stack; editor undo/redo and CLI PNG byte tests.
- **Docs, examples, tests, screenshots and benchmark.** New [releases/v1.9.0.md](releases/v1.9.0.md), regenerated NODES (92 nodes) and MCP (58 tools), updated README, CLI, API, EVALUATION, PERFORMANCE, BENCHMARKS, DECISIONS, DESIGN, USER_GUIDE, PROGRESS, ROADMAP with ticked rows, fresh dark and light Primer screenshots (`settings-evaluation-*`, `layers-flatten-*`) and measured CPU-vs-GPU numbers in `benchmarks/v190.json` (software Vulkan llvmpipe: GPU path slower than CPU on the same host; no hardware GPU claim).

## [1.8.0] - 2026-12-22

- **Curve and path nodes.** `curve_gradient` (generator) samples a piecewise curve for a gradient with angle, repeat, phase and mirror/repeat modes. `spline_warp` (operation) bends an image along a Catmull-Rom spline path with strength, radius and sample count. `shape_path` (generator) places circles, squares, diamonds, triangles or rings along a spline path with count, size, softness, jitter, rotation, start offset and seed. Node count is 91.
- **Tile sampler.** `tile_sampler` repeats an image up to 16 times per axis with offsets, a new row `stagger` parameter, per-tile variation, rotation and flipping. Example in `examples/nodes/tile_sampler.glaze`.
- **Reusable material and graph presets.** New `glaze_core::reuse` module and `glaze-preset` v1 `.glazepreset` format (strict JSON, built-in nodes only). Save a material (graph, layers and animation) or a graph branch (selected node plus full upstream closure) and apply it to another project with replace or insert semantics. CLI `glaze reuse save|list|show|apply|export|import|remove` (27 top-level commands); six MCP tools (56 total); editor **Presets** panel and `--view presets`; bundled `examples/presets/` and `examples/materials/curve_paths.glaze`.
- **Editable curve editor.** New **Curves** centre tab and `--view curves` with a pointer-editable curve (drag points, add, remove), Linear/Ease/S-Curve/Invert presets, reset, and path editing for `spline_warp` and `shape_path`, driven by the shared curve sampling in `glaze_core::color::sample_curve`.
- **2D map preview beside the 3D preview.** The 3D preview centre tab now shows a 2D grid of the seven exported maps (basecolor, height, normal, roughness, metallic, AO, ORM) next to the 3D render, with a show/hide toggle and 1x1/2x2 tiling toggle.
- **Docs, examples, tests and benchmark.** New [REUSE.md](REUSE.md), [releases/v1.8.0.md](releases/v1.8.0.md), node demos for the new nodes, regenerated NODES and MCP references, updated CLI/API/USER_GUIDE/EXPORT/PARITY/PROGRESS/BENCHMARKS/PERFORMANCE/DESIGN/ROADMAP/README, fresh dark and light Primer screenshots (curve editor, map set preview, presets) and a measured benchmark in `benchmarks/v180.json`.

## [1.7.0] - 2026-12-21

Real height displacement in the 3D preview with OBJ/glTF mesh export, animated materials with a timeline and `glaze animate`, a built-in 26-material library, TOML batch manifests with presets, and six new parity nodes.

### Added

- **Displaced 3D preview.** `Preview3dSettings` gains `displacement_strength` (0..=2, default 0), `displacement_midlevel` (0..=1, default 0.5) and `mesh_density` (8..=160, default 32). The sphere, plane and cube meshes are built at the requested density and displaced along their normals from the height channel around the midlevel. The wgpu PBR shader keeps normal mapping, AO, roughness and metallic working on the displaced surface. The 3D preview tab has Strength, Midlevel and Mesh density controls with a Reset action, keeps the background `glaze-preview3d` worker, and adds **Export OBJ** and **Export glTF** buttons. CLI `glaze preview3d --displacement S --midlevel M --density D`, and MCP `glaze_render_3d` accepts the same three fields.
- **Displaced mesh export.** New `glaze_render::mesh` module with `export_mesh_obj` and `export_mesh_gltf`, also re-exported from `glaze_render`. OBJ writes `<Name>.obj`, `<Name>.mtl`, `basecolor.png`, `normal.png` and `orm.png`; glTF 2.0 writes `<Name>.gltf`, `<Name>.bin` and the same maps with an embedded PBR material (baseColorTexture, normalTexture, metallicRoughnessTexture and occlusionTexture sharing `orm.png`). glTF normals are converted to the OpenGL convention. Geometry is upright model space; the plane lies in XY facing +Z; UVs cover 0..2. `MeshExportReport` records format, mesh, vertices, triangles, files and whether displacement was applied. CLI `glaze mesh <file> --out DIR [--format obj|gltf|both] [--mesh sphere|plane|cube] [--displacement S] [--midlevel M] [--density D] [--name NAME] [--size N] [--json]`, and MCP `glaze_export_mesh`.
- **Animated materials.** New `glaze_core::animation` module (`Animation`, `AnimationTrack`, `Keyframe`, `INTERPOLATIONS`, `apply_animation`, `evaluate_animated`, `animated_value`, `sample_track`). The project stores an optional `animation` object (`duration`, `fps`, `looped`, `tracks`) with keyframes holding `time`, numeric or numeric-array `value` and `linear`, `ease` or `hold` interpolation. Validation checks nodes, parameter names, types, key times, duplicates and interpolation, and the `.glaze` format stays v3 (projects without animation are unchanged). The editor has a **Timeline** centre tab (also `--view timeline`) with Play/Pause/Stop, loop range, duration, FPS, a draggable scrub bar with keyframe ticks, per-key time/value/interpolation editing, add/remove key, remove track, an add-track node/parameter picker and a Seed demo action. The 3D preview plays the animation in real time on its background worker (`apply_animation` at the current time). CLI `glaze animate <file> --out DIR [--format png|mp4|gif|all] [--fps N] [--frames N] [--preview-size N] [--mesh ...] [--env ...] [--light-yaw DEG] [--light-pitch DEG] [--displacement S] [--midlevel M] [--density D] [--normal ...] [--size N] [--json]` writes a PNG sequence under `frames/`, an H.264 MP4 through ffmpeg and a looping palette GIF. MCP `glaze_animate`. New example `examples/materials/animated_ceramic.glaze` and [ANIMATION.md](ANIMATION.md).
- **Built-in material library.** New `glaze_core::builtin_library` module and `packs/material-library/` pack with **26 finished materials** in eight categories: metals (5), wood (3), stone (6), fabric (3), terrain (3), glass (2), ceramic (2), organic (2). Every material is a full editable `.glaze` graph with a name, category, short description and search tags in `pack.json`. `BUILTIN_LIBRARY_ID`, `MIN_BUILTIN_MATERIALS`, `builtin_materials`, `search_builtin(query, category)`, `load_builtin_project(id)`, `export_builtin_project(id, out)` and `validate_builtin_pack()`. The editor Library panel now opens on a **Built-in** tab with search, category chips, tags, descriptions and **Open** (loads the graph as an editable project) and **Export .glaze** actions; the earlier folder library is the **Folder** tab. CLI `glaze library builtin [--query TEXT] [--category CAT] [--id ID --out DIR] [--json]`, and MCP `glaze_library`.
- **Batch manifests with presets and TOML.** `glaze batch run` accepts JSON or TOML manifests with top-level `workers` and `description`, and per-job `preset` (unity, unreal, gltf), `channels` (alias of `maps`), `resolution` (alias of `size`) and folder `project` entries that expand to one job per `.glaze` file. Preset jobs write the engine preset set. Validation covers the new fields and conflicting aliases. New `parse_batch_str` and `load_batch_file` plus `run_batch_file_with_options` support; `examples/batch/jobs.toml` is a worked TOML manifest. MCP `glaze_batch` runs or validates a manifest. Parallel workers, resume, per-job logs, progress callbacks and the `batch-report.json` report are unchanged.
- **Node parity pass.** Six new built-in nodes (88 total): `spline` and `polygon` generators, `fx_map` operation, and `normal_to_height`, `thickness` and `bent_normals` PBR utilities. The parity table and the generated node reference are updated; remaining gaps are listed honestly.
- **CLI and MCP.** New CLI commands `glaze animate`, `glaze mesh` and `glaze library builtin`, extended `glaze preview3d`, and new batch manifest support. New MCP tools `glaze_export_mesh`, `glaze_animate`, `glaze_library` and `glaze_batch` (50 tools total). Regenerated `docs/NODES.md` (88 nodes) and `docs/MCP.md` (50 tools).
- **Docs, screenshots and tests.** New [ANIMATION.md](ANIMATION.md), [releases/v1.7.0.md](releases/v1.7.0.md), built-in library documentation in [LIBRARY.md](LIBRARY.md), mesh export in [EXPORT.md](EXPORT.md), manifest changes in [BATCH.md](BATCH.md), updated README, ROADMAP, PROGRESS, PARITY, CLI, API, USER_GUIDE, BENCHMARKS and PERFORMANCE. New tests cover the six parity nodes, built-in library metadata/loading/export, TOML/preset/folder batch manifests, mesh export and animation sampling. Fresh Primer dark and light screenshots `timeline-dark.png`, `timeline-light.png`, `material-library-dark.png`, `material-library-light.png`, `displaced-preview-dark.png` and `displaced-preview-light.png` are committed under `assets/screenshots/`.

### Measured

- **Machine and driver:** GitHub Actions Ubuntu runner `ip-10-0-130-65` (Intel(R) Xeon(R) 6975P-C, 4 logical CPUs, Linux-7.0.0-1021-aws-x86_64-with-glibc2.43, wgpu adapter `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware GPU), measured 2026-12-21T17:34:35Z in a release build.
- Displaced 3D preview (`examples/materials/brick_wall.glaze`, plane mesh, displacement 0.08, midlevel 0.5, density 64, 256 px maps to a 512 px PNG, studio environment), 3 runs: 3.3023 s, 0.1147 s, 0.1165 s; **median 0.1165 s** = 0.0436 s CPU evaluation + 0.0726 s wgpu render (the first run includes wgpu adapter/device initialisation).
- Reference 3D preview (`examples/materials/engine_trim.glaze`, sphere mesh, no displacement, 256 px maps to a 768 px PNG), 2 runs: 0.1622 s, 0.1618 s; median 0.1620 s.
- Animation, PNG frames only (`glaze animate`, 12 frames at 24 fps over 4.0 s, 384 px): **0.787 s total** = 0.2252 s evaluation + 0.5603 s render; 0.0656 s per frame; PNG sequence under frames/.
- Animation, PNG + MP4 + GIF (all 24 frames at 24 fps, 384 px, ffmpeg): **1.8098 s total** = 0.4450 s evaluation + 1.1330 s render; 0.0754 s per frame; MP4 12,955 B, GIF 309,363 B, 2 files.
- Displaced mesh export (`examples/materials/engine_trim.glaze`, sphere mesh, displacement 0.08, midlevel 0.5, density 48, 512 px maps, OBJ and glTF in one run): 0.3571 s; 4,753 vertices and 9,216 triangles per file; 7 files, 2,097,540 B.
- Batch (TOML, 4 materials, unity preset, 512 px, basecolor/normal/orm, 2 workers): 0.7932 s wall; 4/4 jobs ok, 0 failed; 4,603,306 B output.
- Limits: one graph per measurement on one shared CI runner; CPU evaluation does not use the GPU and wgpu renders on this runner used llvmpipe on the CPU. Numbers vary between runs; the committed artifact is [`benchmarks/v170.json`](../benchmarks/v170.json).

### Known limits

- No hardware GPU was available: 3D previews, animation frames and screenshots ran with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner. macOS and Windows builds are CI-built and unsigned.
- Displacement subdivides the preview mesh on the CPU at the chosen density (8..=160 segments per side), so the highest densities and the animation frame loop cost more on a software rasteriser. There is no GPU tessellation stage and no displacement on the 2D lit preview.
- Mesh export writes textures at the evaluated map resolution and does not bake a new normal map from the displaced geometry; the exported normal map is the material's normal map.
- Animation interpolates numeric parameters; bool, enum and text use `hold`, and the editor timeline edits numeric scalar keys (array values are read from JSON).
- Animation MP4/GIF output needs `ffmpeg` on `PATH`; `--format png` does not.
- Built-in materials find the pack from the working directory, the source tree or folders above the executable. Keep the archive's `packs/material-library/` folder next to the binaries.
- Still open from earlier releases: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue, flattening a layer stack into one material, free-form group editing and a licensed Mona Sans bundle.

## [1.6.0] - 2026-12-21

Multi-channel graphs, a real wgpu 3D PBR preview, one-click Unity/Unreal/glTF presets and a Substance Designer parity pass.

### Added

- **Multi-channel graphs.** New `channel` node writes one input image into a named output channel (`basecolor`, `roughness`, `metallic`, `height`, `normal`). `Evaluation.channels` resolves the five channels in canonical order with the source of each; Channel nodes override the material node per channel in node order, and a graph made only of Channel nodes starts from neutral defaults. When height is written and no normal channel is set, the normal is generated from the final height. The inspector has a **Channels panel** with a thumbnail, source label and `Channel node` badge per channel (click a row to show it in the 2x2 tiled preview). `glaze channels <file> --out DIR [--packed] [--bit-depth 8|16] [--normal opengl|directx] [--size N] [--json]` and MCP `glaze_export_channels` export base colour, roughness, metallic, height, normal, AO and ORM as separate PNGs with `channels.json`, or as one stored `<name>_channels.zip` with CRC32. 2D preview and PNG map export are unchanged. New `--view channels`.
- **Real 3D PBR preview.** `glaze_render::render_mesh_preview` rasterises the channel set on a sphere, plane or cube with wgpu, a depth buffer and a metallic-roughness PBR shader: GGX specular, Lambert diffuse, tangent-space normal mapping, roughness, metallic, AO, ACES tonemapping, a studio environment (key, fill, rim and softbox reflections) and an outdoor environment (sky dome, horizon haze, ground, sun). The editor has a **3D preview** centre tab with mesh and environment selectors, a draggable light (yaw/pitch), reset-light action and adapter readout; rendering runs on a background worker thread with a latest-job slot, so edits and light drags never stall the UI. CLI `glaze preview3d <file> --out PNG [--mesh sphere|plane|cube] [--env studio|outdoor] [--light-yaw DEG] [--light-pitch DEG] [--preview-size N] [--normal ...] [--size N] [--json]`, MCP `glaze_render_3d`, and new `--view preview3d`. The existing 2D lit preview and thumbnail path are kept.
- **One-click export presets.** `glaze_core::export::export_preset` and `glaze preset <file> --out DIR --preset unity|unreal|gltf [--size 1024|2048|4096] [--name NAME] [--json]` write base colour (sRGB RGB), normal (OpenGL for Unity/glTF, DirectX for Unreal) and packed ORM (linear RGB: R=AO, G=roughness, B=metallic) plus `preset.json` with file roles, colour spaces, normal convention and memory path. Unity writes `T_<Name>_BaseColor/Normal/ORM.png`; Unreal writes `T_<Name>_BC/N/ORM.png`; glTF writes `<name>_baseColor/normal/orm.png`. The export dialog has one-click Unity/Unreal/glTF buttons for 1024, 2048 and 4096, writing to `<destination>/<preset>/`, plus a channel-set export button (loose or packed ZIP). Sizes of 2048 and 4096 use the existing streaming evaluator (`evaluate_auto`) that releases intermediates; 4096 stays a normal synchronous export and needs several GiB for heavy presets. MCP `glaze_export_preset`.
- **Node parity pass against Substance Designer.** Five new built-ins (82 total): `slope_blur` (directional or gradient-following slope smear with radius, samples, direction, strength), `non_uniform_blur` (disc blur whose radius varies per pixel from an optional mask, with min radius), `quantize` (discrete steps with ordered 4x4 Bayer dither), `custom_function` (per-pixel scalar expression over `x`, `y` (input A/B), `u`, `v`, `pi` with `+ - * / % ^`, unary minus, `sin cos tan abs sqrt floor ceil frac log exp min max pow step smoothstep clamp`), and `channel`. Already present and documented as delivered: `curve`, `warp`/`warp_color`, `histogram_scan`, `normal_from_height`, `map_splitter`. Remaining gaps (for example flood-fill variants beyond the existing pair, spline/polygon/arc tooling beyond the current shape set, FX-Map-style iterators, dedicated PBR utilities and pixel-processor scripting) are listed in the node reference and parity matrix.
- **CLI and MCP.** New `glaze channels`, `glaze preset` and `glaze preview3d` commands; MCP tools `glaze_export_channels`, `glaze_export_preset` and `glaze_render_3d` (46 tools total). `glaze nodes` lists 82 built-in nodes.
- **Docs, screenshots and tests.** New [PROGRESS.md](PROGRESS.md) and [releases/v1.6.0.md](releases/v1.6.0.md); updated README, ROADMAP, PARITY, EXPORT, CLI, API, EVALUATION, PERFORMANCE, BENCHMARKS, USER_GUIDE; regenerated NODES and MCP references; fresh dark and light Primer screenshots `editor-preview3d-dark.png`, `editor-preview3d-light.png`, `editor-channels-dark.png` and `editor-channels-light.png`; new `crates/glaze-core/tests/v160_features.rs` plus renderer WGSL validation and async 3D preview tests.

### Measured

- 3D preview and 4096 preset export, measured by `scripts/bench_v160.sh` on the GitHub Actions Ubuntu runner `ip-10-0-139-54` (Intel Xeon 6975P-C, 4 logical CPUs, Linux 7.0.0-1021-aws x86_64, wgpu adapter `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware GPU): `engine_trim` sphere/studio preview at 256 px maps and 768 px image, 3 runs, median **159.8 ms** total (75.1 ms evaluation + 80.9 ms render), first run 3.598 s including adapter/device init; `engine_trim` Unity preset at 4096 px, 1 run, **56.96 s** total (55.63 s streaming evaluation + 1.33 s export), 4 files, 33,763,925 bytes, memory path `streaming evaluation (intermediates released)`. Committed in `benchmarks/preview3d-v1.6.0.json`; method and limits in docs/BENCHMARKS.md. Single graph and single runner; not a hardware GPU claim.

### Known limits

- No hardware GPU was available: 3D previews were rendered with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner. macOS and Windows builds are CI-built and unsigned.
- The 3D preview evaluates the channel set at 256 px and renders to a 420x420 texture; it has no ray-traced shadows, screen-space reflections or image-based HDRI maps. Studio and outdoor environments are procedural.
- Channel-set packed ZIPs are stored (no deflate); engine presets write PNG textures and `preset.json`, not Unity/Unreal material assets and no glTF mesh. 4096 presets use streaming evaluation but still hold the seven final maps in memory.
- `custom_function` is scalar per pixel and samples only its two inputs at the current pixel; it has no loops, texture lookups, derivatives or vector/matrix types.
- Still open from earlier releases: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue, flattening a layer stack into one material, free-form group editing, and an optional licensed Mona Sans bundle.

## [1.5.0] - 2026-12-21

Shape nodes for Designer-style workflows, incremental evaluation and editing safety.

### Added

- **Curve shape node (`shape_curve`).** Sums closed cubic bezier shapes and thresholds the sum. Parameters: `shapes` (closed anchor loops, shapes separated by `|`, anchors `x,y` separated by `;`), `threshold` and `softness`. The inspector has a Bezier viewport with draggable control points; each drag is one undo step.
- **Flood Fill (`flood_fill`) and Flood Fill Random (`flood_fill_random`).** Region growth from fixed or random seeds inside a colour tolerance, with fill colour, opacity, seed position jitter, two-colour mixing, brightness variation and seed control. Both output `color` and `mask`.
- **Tile Generator offset.** New `offset_variation` parameter adds per-tile random position offset beside rotation and scale variation; default 0 keeps existing output unchanged.
- **Incremental evaluation.** `IncrementalEvaluator` in `glaze-core::eval` caches whole node outputs by content key (resolution, seed, id, type, parameters, upstream keys) and reuses them across edits. Editor previews use it and the status bar shows cached node counts.
- **CLI and MCP.** `glaze eval <file> [--incremental] [--repeat N] [--size N] [--json]`; MCP tool `glaze_eval_incremental` (43 tools total).
- **Editing safety.** Autosave recovery files (`recovery.glaze`, `recovery.json`) written atomically about every 1.5 seconds while dirty; recovery on next launch via the History panel; Recent graphs list (last 12 files); visible undo/redo depth in the status bar and History panel. New `--view history`.
- **Tests and docs.** `v150_features.rs` covers new nodes, golden images, incremental cache correctness and cache bounds; app tests cover workspace recovery/recent state and undo history across node, connection, parameter and group edits. New [EVALUATION.md](EVALUATION.md); regenerated NODES and MCP references.

### Measured

- `scripts/bench_incremental.sh 512 7`, VM `m9cf4vpg13` (Intel Xeon E-2386G, 4 CPU threads, release build), 50-node graph, one uniform value edited: 2 nodes recomputed, 48 cached; median 141.59 ms full vs 27.35 ms incremental (5.18x). Committed in `benchmarks/incremental-v1.5.0.json`. This is one graph on one VM.

### Known limits

- Incremental evaluation is in-process, whole-output (not tiled), not persisted and not used by streaming 2048 px+ evaluation.
- No hardware GPU was available; screenshots use Xvfb with llvmpipe. macOS and Windows binaries are CI-built and unsigned.
- Open items: GPU compute path, cross-project plugin packs, distributed render queue, flattening a layer stack into one material, free-form group definition editing, licensed Mona Sans bundle.

## [1.4.0] - 2026-12-20

Nested group enter/leave and flatten, on-disk material and node preset packs with an editor panel, and a documented headless batch worker.

### Added

- **Flatten groups without changing output.** `glaze_core::groups::flatten_group` bakes one group instance, including nested group instances, into plain built-in/plugin nodes, prunes unreferenced definitions, validates and returns the new ids. `Editor::open_group_node` resolves group instances inside the current nested view so nested groups can be entered and left; `Editor::flatten_group_node` records one undo step. CLI `glaze groups flatten <file> [--node ID ...] [--out FILE] [--json]`; MCP `glaze_flatten_group`. Tests compare every map before and after flatten and against fully expanded graphs.
- **On-disk packs (`glaze-pack` v1).** `glaze_core::packs` validates pack folders (`pack.json`, material `.glaze` projects, group preset projects, optional preview thumbnails), installs them under `<library>/packs/<id>/`, lists, finds and removes them, loads material presets, applies node presets strictly by node type and parameter spec, inserts group presets into a graph (keeping exposed parameters), and exports a graph or one saved group as a new pack with an optional thumbnail (`export_pack_from_project`). Bundled starter pack (`packs/starter/`, embedded in the binary) has `marble` and `copper_patina` materials, the `stone_base` group preset with thumbnail, and `fine_value_noise` and `shallow_bricks` node presets; two more example packs ship in `examples/packs/metals` and `examples/packs/groups`. CLI `glaze pack list|install|install-starter|export|remove|apply|insert|material`; MCP adds `glaze_list_packs`, `glaze_install_pack`, `glaze_export_pack`, `glaze_remove_pack`, `glaze_apply_node_preset`, `glaze_insert_group_preset`, `glaze_pack_material` (42 tools total); editor Packs panel (`--view packs`) with install starter/folder, save current graph as pack, open material, insert group preset, apply node preset, remove and refresh.
- **Headless worker.** `BatchRunOptions.report_path` and atomic report writes (`batch::write_text_atomic`), resume from the custom report path, and CLI `glaze worker run <jobs.json> [--jobs N] [--resume] [--progress] [--logs DIR | --no-logs] [--report PATH] [--worker-id ID] [--json]` with stable exit codes (`0` all ok, `2` any failed/cancelled, `1` usage or validation). Documented honestly as a single job-file worker without a queue, leasing or network protocol.
- **Docs, screenshots and tests.** New [PACKS.md](PACKS.md); updated [GROUPS.md](GROUPS.md), [BATCH.md](BATCH.md), [CLI.md](CLI.md), [API.md](API.md), [USER_GUIDE.md](USER_GUIDE.md), [ROADMAP.md](ROADMAP.md), README, generated [MCP.md](MCP.md), `editor-packs.png` and updated `editor-groups.png`. New `crates/glaze-core/tests/v140_features.rs`; workspace suite covers flatten identity, nested group view, packs and worker report/resume.

### Changed

- Version bumped to 1.4.0 across the workspace, CLI, MCP server and editor.

### Known limits

- `glaze worker run` does not implement a distributed queue, job leasing, heartbeats, a network API or authentication; farms move job files, outputs and reports themselves.
- Packs contain material projects and node presets only, with no plugin specs, remote registry or dependency resolution. Node presets replace one node's parameters and must match its node type.
- Flattening a layer stack into one material and free-form editing inside group definitions remain open. No new hardware-GPU or speed claim is made.

## [1.3.0] - 2026-12-20

Low-memory 4K evaluation, editor Batch resume/log controls and self-contained GLB export.

### Added

- **Memory-aware streaming evaluation.** `glaze_core::eval::evaluate_streaming` and `evaluate_streaming_with_threads` release each intermediate node output after its last consumer wave. Terminal outputs and the nodes read by the material and layer stack stay available; material maps are bit-identical to `evaluate`. `evaluate_auto` / `evaluate_auto_with_threads` choose streaming at 2048 px and above (override with `GLAZE_EVAL_STREAMING=1` or `0`). Wired into `glaze render`, `glaze export`, `glaze preview`, `glaze tile-check`, legacy batch jobs, MCP evaluation (`evaluate_at`) and the editor Export dialog. A 4K `brick_wall` render completed on VM `kfmwklmh6q` (15 GiB visible RAM) with peak RSS about 4.6 GiB and 31.88 s evaluation; the measured result is in [PERFORMANCE.md](PERFORMANCE.md).
- **Editor Batch resume and log controls.** The Batch panel adds `Resume finished jobs` and `Write per-job logs` checkboxes and an editable Log folder (empty uses `batch-logs/` next to the job file), passed to `BatchRunOptions` as `resume` and `log_dir`. Controls lock during a run, and the finished report shows where logs were written. `batch::default_log_dir` is the shared default for the CLI and editor.
- **GLB export with embedded textures and swatch mesh.** `glaze export --target gltf --glb` (MCP `glaze_export_interchange` with `glb: true`, editor Export dialog toggle when the target is glTF) writes `<name>.glb`: glTF 2.0 binary container with embedded PNG textures, one material swatch quad (positions, normals, UVs, indices, accessors, buffer views) and base colour, normal and ORM wired to the material. PNG8/PNG16 only. The file is listed in `manifest.json` and batch reports.
- **Tests.** New `crates/glaze-core/tests/v130_features.rs` covers streaming vs full evaluation on every preset, intermediate release, automatic mode selection, GLB container parsing and manifest listing, and the non-PNG rejection path.

### Changed

- Version bumped to 1.3.0 across the workspace, CLI, MCP server and editor.
- CLI `export --glb`, MCP export schema/target listing, and docs ([ROADMAP.md](ROADMAP.md), [EXPORT.md](EXPORT.md), [BATCH.md](BATCH.md), [API.md](API.md), [PERFORMANCE.md](PERFORMANCE.md), [USER_GUIDE.md](USER_GUIDE.md), README) describe the new behaviour.

### Known limits

- No hardware GPU was available; lit previews remain on wgpu with CPU or software Vulkan fallback. No new hardware-GPU claim or timing is made.
- Streaming evaluation still materialises the final seven maps at full resolution, so memory scales with the maps plus the live wave rather than the whole graph; layer blending and the material resolve stay serial.
- GLB export embeds PNG maps only and its swatch is a single quad, not a subdivided preview mesh. macOS and Windows binaries remain CI-built and unsigned.

## [1.2.0] - 2026-12-20

GitHub Primer UI — the editor adopts GitHub Primer as its single design standard.

### Added

- **Primer theme module.** `crates/glaze-app/src/primer.rs` carries real `@primer/primitives` 11.10.1 tokens: light and dark functional colour roles (foreground, background, border, accent, success, attention, danger, controls, and derived canvas roles), the 12/14/16/20/32/40px type scale, the 4px spacing scale, 3/6/12px radii, 28/32/40px control heights and Primer's system font stack with egui fallbacks. `ThemeMode` (`System`, `Light`, `Dark`) resolves the active `PrimerTheme`; `UiSettings` persists to `glaze/settings.json` (`GLAZE_SETTINGS_PATH` override).
- **Primer component set in native egui.** Buttons (default, primary, danger, invisible, small, icon), underline tabs, toggle switch, checkbox, text input, badges, notices (info/success/warning/danger), cards, list buttons, thin rules, progress bars and a dialog frame. Every panel is restyled: two-row toolbar, node canvas chrome (inset grid, tinted headers, category stripes, selected/error borders, muted wires), Layers, parameter inspector, project settings, error list, Library, Batch, Groups, Plugins, Export interchange dialog, Settings window and status bar.
- **Real Octicons only.** 63 `@primer/octicons` 19.44.0 16px SVGs (with the Octicons licence) are committed in `crates/glaze-app/assets/octicons/`; white 64px PNG rasters are embedded in `primer_icons.rs` and tinted at draw time. All icon buttons, list controls, rating stars, favourite hearts, notices and panel headers use Octicons; typed glyph and emoji icon buttons are removed.
- **Light, dark and system appearance.** System follows the OS theme by default; Light and Dark override and save. A quick toolbar sun/moon icon toggles light/dark; Settings has System/Light/Dark tabs and palette swatches. New CLI flags `--theme system|light|dark` and `--view settings`. Both palettes are contrast-checked by token tests.
- **Real light and dark screenshots.** `editor-light.png` and `editor-dark.png` are captured from the real window under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner, inspected, and added to `examples/renders/` and the Showcase inventory (15 editor screenshots).
- **Docs and tests.** New [DESIGN.md](DESIGN.md) (Primer sources, tokens, components, Octicons pipeline, appearance, verification, limits). README, docs index, [USER_GUIDE.md](USER_GUIDE.md), [ROADMAP.md](ROADMAP.md) and CI docs checks updated. Unit tests cover token values, theme parsing/resolution, type/spacing/radius scales, embedded Octicons and checkbox/toggle behaviour; UI smoke tests cover light/dark screenshots and the Settings view. Workspace suite: 155 tests.

### Changed

- Workspace version bumped to 1.2.0. `.glaze` format stays v3; CLI commands and the 34 MCP tools are unchanged apart from `glaze-app --theme` / `--view settings`; no new runtime crate dependency was added.
- The editor's visual language is GitHub Primer in both modes: components, spacing, radii, type and colour roles follow Primer rather than the previous custom dark palette.
- Showcase workflow artifact is `glaze-showcase-v1.2.0` and its inventory requires 15 editor screenshots.

### Verification

- Light and dark screenshots were rendered by the native `glaze-app` window under Xvfb with Mesa llvmpipe (software Vulkan) and inspected; both modes are legible and correct in the captured frames.
- No new performance timing was measured for v1.2.0 and no speed claim is made. Existing measured numbers from v1.1.0 (VM `358t8yl4um`, software Vulkan only) are unchanged and remain in [BENCHMARKS.md](BENCHMARKS.md) and [PERFORMANCE.md](PERFORMANCE.md).

### Known limits

- No hardware GPU was available; UI screenshots and tests ran only under Xvfb on Linux with Mesa llvmpipe. macOS and Windows builds are built by CI but were not launched here. All binaries are unsigned.
- Primer React is not embedded; the theme is a native port of Primer tokens and the components the editor uses. Mona Sans is not bundled (platform UI fonts with egui fallback are used, so glyph shapes vary slightly by OS). Native OS file dialogs do not follow Primer colours.
- Still open after v1.2.0: optional GPU compute path with CPU fallback, cross-project plugin packs/registry, remote/headless render workers, memory-aware tiling for heavy presets at 4K, and editor Batch controls for resume/log folders. See [ROADMAP.md](ROADMAP.md).
- Export targets are validated by tests and parsers, not opened in real Unity, Unreal Engine or USD tools.

## [1.1.0] - 2026-12-20

Editor workflow and parallel evaluation — first 1.x follow-up release.

### Added

- **Multi-threaded evaluation inside one job.** `eval::evaluate` evaluates independent graph nodes in parallel waves with up to `std::thread::available_parallelism()` CPU threads; `GLAZE_EVAL_THREADS=N` sets the count (`1` forces serial) and `eval::evaluate_with_threads(project, resolution, threads)` exposes it. Outputs and node order stay bit-identical to serial evaluation. `glaze batch run --jobs 1` uses the parallel evaluator; with `--jobs N` (N > 1) each job uses one thread so workers do not oversubscribe.
- **Editor Library panel: ratings, favourites and packs.** Each entry shows its rating and favourite state; star buttons 1–5 and Clear set `stars`, Add favourite toggles the favourite flag, and Favourites only / Min stars filter the grid. Add to pack / Remove from pack builds a selection; Export pack... writes a portable pack (`pack.json`, `.glaze` projects, thumbnails); Import pack... imports into a chosen folder and rescans. Ratings stay in `<library>/ratings.json`; source files are never modified.
- **Watch folders.** The Library panel has a Watch folder checkbox (default on): it hashes `.glaze` paths, sizes and modification times every 1.5 s and rescans in the background worker when files change. CLI `glaze library watch <dir> [--library DIR] [--interval-ms N] [--once] [--size N] [--json]` scans and polls, printing a line on initial scan and each rescan. Core adds `library::source_snapshot(source_dir)` and the panel embeds this check.
- **Editor Batch panel: worker count and live progress.** The panel uses its Workers value (1–8) instead of a fixed single worker and consumes `BatchRunOptions` progress callbacks to update job statuses and show a live progress bar with finished count, percentage and running job id.
- **Docs and tests.** New `v110_features` and `v110_cli` suites cover serial/parallel bit equality for every preset and four presets at 2/4/8 threads, watch snapshot add/modify/remove and ignored files, `watch --once` and a live rescan. Workspace suite: 150 tests. [ROADMAP.md](ROADMAP.md), [LIBRARY.md](LIBRARY.md), [BATCH.md](BATCH.md), [CLI.md](CLI.md), [USER_GUIDE.md](USER_GUIDE.md), [API.md](API.md), [PERFORMANCE.md](PERFORMANCE.md), [BENCHMARKS.md](BENCHMARKS.md), [PARITY.md](PARITY.md) and README updated for 1.1.0.

### Changed

- Workspace version bumped to 1.1.0. `.glaze` format stays v3; all v1/v2/v3 compatibility guarantees are unchanged.
- `glaze library list` and the editor Library panel show ratings and favourites. CLI library commands keep their existing flags; `library watch` is a new subcommand.
- Batch farm worker behaviour: a single job uses the parallel evaluator on available CPU threads; multiple workers keep one thread per job. Per-job output hashes stay identical.
- The Release workflow rewrites bare Markdown links in release notes to `docs/...` so release pages no longer link to missing root-level docs. The v1.0.0 release body was corrected through the GitHub integration.

### Measured in v1.1.0

- Benchmark VM `358t8yl4um` (observed 4 vCPU Intel Xeon E-2386G, 7.8 GiB RAM, no GPU, llvmpipe software rasteriser for lit previews), release `glaze` 1.1.0, `glaze render --no-previews`, three runs per thread count (single run for 4K):
- `brick_wall` 1024 px: 1,300–1,380 ms CPU evaluation with `GLAZE_EVAL_THREADS=1` (median 1,310 ms), 920–1,060 ms with 4 threads (median 960 ms).
- `engine_trim` 1024 px: 3,380–3,650 ms with 1 thread (median 3,640 ms), 1,860–1,930 ms with 4 threads (median 1,890 ms).
- `enamel_paint` 4096 px: 28,810 ms CPU evaluation / 32,369 ms wall with 1 thread and 28,800 ms / 32,388 ms with 4 threads; this six-node graph is mostly a serial chain, so parallel waves do not shorten it.
- No speed comparison with another tool is made. Different runs on a shared VM vary; quote only these measured values as this release's numbers.

### Known limits

- No hardware GPU was available. Lit previews and editor screenshots ran only under Xvfb on Linux with Mesa llvmpipe (software Vulkan); hardware GPU behaviour and performance are not verified.
- macOS and Windows builds are built by CI but were not launched here. All release binaries are unsigned. The Linux `.deb` is built and metadata-checked, not installed in this environment.
- Parallel evaluation helps independent graph branches; serial chains and layer blending stay serial. At 4096 px heavier presets still hit the 7.8 GiB VM memory limit.
- Still open after v1.1.0: optional GPU compute path with CPU fallback, cross-project plugin packs/registry, remote/headless render workers, memory-aware tiling for heavy presets at 4K, and editor Batch controls for resume/log folders. See [ROADMAP.md](ROADMAP.md).
- Export targets are validated by tests and parsers, not opened in real Unity, Unreal Engine or USD tools.

## [1.0.0] - 2026-12-19

Parity with the big tools — the final roadmap milestone.

### Added

- **Stable `.glaze` format v3 and published compatibility guarantee.** [FORMAT.md](FORMAT.md) publishes the full v3 schema, validation rules, map/export manifests, versioning policy and a written 1.x compatibility guarantee. `glaze migrate <file> --out <path>|--in-place [--json]` and `glaze_core::graph::migrate_project_str` upgrade v1 and v2 projects losslessly to v3 and validate before writing. Fixtures in `examples/migrations/` (`brick_wall_v1.glaze`, `brick_wall_v3.glaze`, `painted_metal_v2.glaze`, `painted_metal_v3.glaze`) and tests prove v1/v2 migration produces byte-identical maps, v3 canonical output is stable and newer versions fail with `E_VERSION`. New [MIGRATION.md](MIGRATION.md).
- **Curated library: 26 presets across seven families.** Twelve new presets — `brushed_steel`, `cast_iron`, `copper_patina`, `sandstone`, `marble`, `oak_parquet`, `burlap`, `velvet`, `asphalt`, `mossy_ground`, `enamel_paint`, `comic_ink` — cover metal, stone, wood, fabric, ground, paint and stylised surfaces. Each has real lit, tiled and graph renders and a map set in `examples/renders/`, and a library entry tagged with its family via `preset_family()` / `PRESET_FAMILIES`.
- **Library ratings, favourites and portable packs.** `LibraryEntry` gains `stars` (0..=5) and `favourite`; ratings live in `<library>/ratings.json` and never modify source projects. `glaze library rate <id> [--stars N] [--favourite] [--unfavourite]`, `--favourite`/`--min-stars` list filters, `glaze library pack-export <ids>... --out <dir>` and `glaze library pack-import <pack> --into <dir>` ship in core and CLI. Packs carry `pack.json`, `.glaze` projects and cached thumbnails; import validates paths, projects and collisions.
- **Resumable batch, per-job logs and progress.** `glaze batch run --resume` reuses matching `ok` jobs by id from `batch-report.json` when recorded outputs still exist with the same sizes and marks them `resumed: true` (omitted otherwise). `--logs <dir>` writes one log per job (default `batch-logs/` next to the job file); `--no-logs` disables. `--progress` prints `[start i/n]`/`[done i/n]`; core exposes `BatchRunOptions` and `BatchProgress`.
- **Public benchmark suite and measured 4K target.** `scripts/benchmark.sh` writes `benchmarks/latest.json`, `--check` compares CPU evaluation with `benchmarks/baseline.json` (2.5x upper bound, used by the new CI `benchmark` job), and `--4k` records `benchmarks/4k.json`. Results are labelled hardware GPU vs software rasteriser. New [BENCHMARKS.md](BENCHMARKS.md); PERFORMANCE updated.
- **Complete documentation set.** New [USER_GUIDE.md](USER_GUIDE.md), [API.md](API.md), [MIGRATION.md](MIGRATION.md), [TUTORIALS.md](TUTORIALS.md) (four tutorials), [PARITY.md](PARITY.md) with a published-docs-only feature matrix and site-ready HTML table, [BENCHMARKS.md](BENCHMARKS.md), and the [docs index](README.md). `scripts/check-docs.sh` runs in CI to check required files, local links, tutorial count and API coverage; generated [NODES.md](NODES.md) and [MCP.md](MCP.md) are diffed against the binary.
- **Release packaging.** Linux archive adds `glaze_1.0.0_amd64.deb` (inspected in CI with `dpkg-deb --info`; install not tested); Windows build uses the static C runtime (`+crt-static`); archives include `examples/migrations/`. Release asset count stays 9 with `.sha256` files and `SHA256SUMS.txt`.
- **Tests.** The workspace suite has 143 passing tests (135 in v0.7.0). New `v100_format`, `v100_features` and `v100_cli` suites cover lossless v1/v2 migration and map hash equality, v3 stability, future-version rejection, 26 presets across seven families, ratings, packs with thumbnails, batch resume/logs/progress and the CLI flows. Existing preset-count expectations update to 26; v0.7.0 output hashes remain unchanged.
- **Showcase:** adds real lit/tiled/graph renders and map sets for all twelve new presets (118 top-level PNGs), updated Showcase workflow inventory and artifact name `glaze-showcase-v1.0.0`. Showcase stays upload-only.

### Measured in v1.0.0

- Benchmark VM `358t8yl4um`: Ubuntu 24.04.5 LTS, observed 4 vCPU Intel Xeon E-2386G @ 3.50 GHz, 7.8 GiB RAM, no GPU, wgpu adapter `llvmpipe` (software rasteriser, Vulkan, CPU).
- CPU evaluation / 128 px lit preview (single runs): `brick_wall` 512 px 337 ms / 45 ms, 1024 px 966 ms / 98 ms; `engine_trim` 512 px 451 ms / 38 ms, 1024 px 2,485 ms / 104 ms.
- 4K target, `enamel_paint` (6 nodes) at 4096x4096, seven maps plus 2x2 tiled preview (~85 MB): 16.40 s CPU evaluation, 20,171 ms total wall time. `brick_wall` (21 nodes) at 4096 was killed by OOM on this 7.8 GiB VM and is not reported as a completed run. No speed comparison with another tool is made.

### Known limits

- No hardware GPU was available on the VM. Lit previews and editor screenshots ran only under Xvfb on Linux with Mesa llvmpipe (software Vulkan); hardware GPU behaviour and performance are not verified.
- macOS and Windows builds are built by CI but were not launched here. All release binaries are unsigned. The Linux `.deb` is built and metadata-checked, not installed in this environment.
- Multi-threaded evaluation inside one job and a GPU compute path for map generation did **not** ship; each job evaluates on one CPU thread and `--jobs N` parallelises independent jobs. The 4K render target is measured on a six-node preset; heavier presets can exceed the 7.8 GiB VM memory.
- Watch folders, cross-project plugin packs, remote/headless render workers, editor UI for ratings/packs and a live per-job progress bar in the editor Batch panel did **not** ship. They are listed under "After v1.0.0" in [ROADMAP.md](ROADMAP.md).
- Export targets are validated by tests and parsers, not opened in real Unity, Unreal Engine or USD tools. No nested-group editor editing beyond the top-level Groups panel, no native dynamic-library plugins, no editor flatten layer stack.

## [0.7.0] - 2026-12-19

Library browser and batch farm.

### Added

- **Material library in core and editor.** `glaze_core::library` scans all fourteen built-in presets, every `.glaze` project under a chosen folder recursively and every saved group, reading plain metadata without modifying source files. Entries have deterministic IDs and ordering, plain metadata (name, description, kind, source, file, preset, group id/source, category, tags, source hash, node/group counts, resolution), and skipped files are listed with reasons. Search and filters cover name/description/tags/preset/group source plus tag, category, preset and group-source filters. Thumbnails are real base-colour renders at a small size (default 128 px), cached under the library folder (default `.glaze-library/`, `GLAZE_LIBRARY_DIR` or `--library`), reused when the source hash matches and regenerated when the source file changes. Saved groups render through a real preview project that embeds and instantiates the group. `export_library_entry` writes a valid `.glaze` for any preset, project or saved group and copies its thumbnail. The editor **Library** panel shows a thumbnail grid with search, filters, details preview, Open project, New from preset and Insert group (undoable, copies nested group dependencies), with scanning and thumbnail rendering in a background worker thread so the canvas is never blocked. Real screenshot `editor-library.png`.
- **Batch farm in core and editor.** Strict JSON job file schema (`jobs` array; each job has `project`, `out`, `target`, `format`, `size`, optional unique `id`, optional `maps` and optional `material`; unknown fields rejected; relative paths resolve against the job file folder). `glaze batch validate <jobs.json>` checks JSON shape, ids, project existence/validity, output path conflicts, targets, formats, sizes and maps without rendering or creating files. `glaze batch run <jobs.json> [--jobs N]` runs every job with up to N independent jobs in parallel (default 1; each job evaluates single-threaded), prints per-job status, wall time, export time, file count and output bytes, continues after failing jobs, writes `batch-report.json` next to the job file with per-job status (`ok`/`failed`/`cancelled`), timings, sizes and sorted per-file FNV-1a 64 hashes, and exits non-zero if any job failed. Cancellation marks unstarted jobs `cancelled` and still writes a valid partial report. Results and output hashes are deterministic and input-ordered for `--jobs 1` and `--jobs N`. The legacy op-based `glaze batch <jobs.json>` remains. The editor **Batch** panel loads a job file, shows the queue with status, has Start/Stop in a background worker, and shows the finished or partial report. Real screenshot `editor-batch.png`.
- **CLI:** `glaze library scan <dir>|list|thumbnails|export <id> --out <dir>` (with `--library`, search/filter flags, `--size`, `--json`) and `glaze batch run <jobs.json> [--jobs N]` / `glaze batch validate <jobs.json>`. `scan` prints counts by source and every skipped file with its reason; all commands print what they did and exit non-zero on errors. Existing commands stay.
- **MCP:** four library tools (`glaze_scan_library`, `glaze_list_library`, `glaze_get_library_entry`, `glaze_create_project_from_library`; 34 tools total) with regenerated [MCP.md](MCP.md) and stdio tests.
- **Demo data:** `examples/library/` contains four `.glaze` projects generated from built-in presets at resolution 256 (`brick_sample`, `painted_metal_sample`, `wood_sample`, `terrain_sample`) with a README stating they are generated, plus `scripts/build-library-examples.sh`. `examples/batch/jobs.json` is a real three-job worked example. Presets stay at fourteen.
- **Tests:** workspace suite extends beyond v0.6.0's 119 tests with library scan metadata, recursive scan, malformed/future-version skip reasons, deterministic ordering, search/filter checks, source-file hash immutability under scan and thumbnail refresh, thumbnail cache reuse and invalidation after source edit, library export for preset/project/group entries; batch validation errors, unknown fields, a run with one deliberately failing job (other jobs run, report marks failure, exit non-zero), identical per-job output hashes for `--jobs 1` and `--jobs 2`, cancellation partial report, CLI library/batch tests and MCP library stdio tests. UI smoke adds a Library/Batch window test. v0.6.0 `brick_wall`/`painted_metal` render hashes and `engine_trim` glTF png16 map hashes remain byte-identical (the glTF/manifest generator string is normalised to the v0.6.0 baseline).
- **Docs:** new [LIBRARY.md](LIBRARY.md) and [BATCH.md](BATCH.md) (schema, full worked example, validation, report format, measured parallel timings and limits); updated [CLI.md](CLI.md), regenerated [MCP.md](MCP.md) and [NODES.md](NODES.md), README Library and Batch sections, ROADMAP (v0.7.0 shipped, v1.0.0 next) and this changelog.
- **Showcase:** adds real screenshots `editor-library.png` and `editor-batch.png` and real library example renders under `examples/renders/library/`; keeps existing preset, node and editor renders. Showcase stays upload-only.

### Measured batch timings

On the benchmark VM `358t8yl4um` (Ubuntu 24.04.5 LTS, 4 vCPU Intel Xeon E-2386G @ 3.50 GHz, 7.8 GiB RAM), release build, 4 independent glTF png16 512 px jobs with all seven maps and material, median of 3 runs: 1,374 ms with `--jobs 1`, 782 ms with `--jobs 2`, 550 ms with `--jobs 4`, with identical per-job output hashes. This is an internal parallel measurement only; no comparison with another tool is claimed.

## [0.6.0] - 2026-12-19

Extensible nodes and plugins.

### Added

- **Node groups in core and `.glaze` format v3.** A group is a saved subgraph definition (`id`, `name`, optional `description`, `inputs`, `outputs`, `params`, `nodes`, `connections`) stored in the top-level `groups` array. A `type: "group"` node references it through `nodes[].group` and exposes one input/output pin per exposed port; group nodes may contain other group nodes (nested groups, acyclic) and exposed parameters override direct internal built-in/plugin node parameters on each instance. Creation from a selection wraps boundary connections into exposed ports, editing exposed ports is supported, and ungrouping splices the internal nodes back. Terminal material/output-marker/`map_splitter` nodes and layer materials cannot be grouped. Group expansion is deterministic: free internal node ids are kept so one group instance evaluates bit-identically to the ungrouped graph, and colliding ids receive a stable hash-derived id. New preset `terrain_material` reuses one `stone_base` group twice (`lower_stone`, `upper_stone`) with different `rows`, `gap`, `variation` and `tone` values, blended by a gradient mask: fourteen presets in total.
- **Lossless format migration to v3.** Version 1 and version 2 `.glaze` files load with empty `groups` and no group fields, keep every existing node, parameter, position, connection and layer, and are written as version 3 on save. Newer versions still fail with `E_VERSION` before field parsing. Groups in a file older than version 3 are rejected.
- **Declarative JSON plugins (no native code).** A plugin is a signed-off plain JSON spec in the plugins folder (`GLAZE_PLUGINS_DIR` overrides the default `plugins/`), with format `glaze-plugin`, version 1, plugin id and one or more node specs: node id, display name, category, description, typed `inputs`, typed `params` (float/int/bool/enum with ranges, defaults and enum variants), and a template `graph` of built-in nodes with internal connections, input bindings and outputs. Numeric template parameters may use a small documented arithmetic expression form (`+ - * / %`, parentheses, unary signs, float/int/bool parameter references, and `min`, `max`, `clamp`, `abs`, `floor`, `ceil`, `round`, `sin`, `cos`, `sqrt`, `pow`). There is no code execution and no dynamic-library loading. Strict validation rejects unknown fields at any level, built-in node id shadowing, reserved/duplicate ids, unknown categories, invalid ranges/defaults/types, unknown template node types, terminal material/output nodes in templates, invalid connections/typing/cycles, bad expressions/functions/params/division by zero, duplicate or missing input bindings, optional inputs bound to required template inputs, and missing outputs. A bad plugin is reported with its file path and reason and skipped; it never crashes the app or affects unrelated evaluation. Plugin nodes expand deterministically into built-in template nodes before the existing CPU evaluator runs.
- **Example plugin** [`plugins/plugin_checker_tile.json`](../plugins/plugin_checker_tile.json): plugin `cudic_checker_tile`, node `plugin_checker_tile` (category `generator`), four typed parameters (`cells` int 2..=16 default 6, `gap` float 0..=0.3 default 0.06, `bevel` float 0.01..=0.25 default 0.06, `variation` float 0..=0.8 default 0.25), no inputs, outputs `height` and `mask` from a built-in `tiles` template node driven by expressions.
- **CLI:** `glaze plugins list|validate <path>|install <path>|remove <id>|example --out <dir>` and `glaze groups list [<in.glaze>]|create <in.glaze> --select <ids> --name <name> [--out <path>]|expand <in.glaze> [--out <path>]`. Commands print what they did and exit non-zero on invalid specs/projects. `glaze nodes` lists installed plugin nodes in their category marked plugin-supplied, including JSON/full listings; plugin-supplied nodes are documented in the updated node reference. The active plugin registry is loaded from the plugins folder at startup.
- **MCP:** tools to list installed plugins, validate a plugin spec, create a group from a node set and expand a group, with regenerated [MCP.md](MCP.md), stdio coverage and updated tool count.
- **Editor:** Groups panel to select nodes, create a group, edit exposed ports and ungroup; group nodes draw as a single node with their exposed ports on the canvas and open into a nested view of the group's internal nodes/connections. Plugins panel lists installed plugins and nodes, shows validation errors from bad spec files and reloads the plugins folder. Real screenshots `editor-groups.png` and `editor-plugins.png`.
- **Tests:** workspace suite extends beyond v0.5.0's 102 tests with group round trip, nested groups, ungrouping, exposed port/parameter editing, v2-to-v3 lossless migration and v2 preset compatibility, plugin spec validation and malformed-spec rejection (unknown fields, built-in shadowing, bad expressions, out-of-range defaults, bad plugin folder skipping), deterministic plugin output (the same map rendered twice byte-identically and changes when a plugin parameter changes), grouped `terrain_material` evaluation/expansion, and unchanged v0.5.0 outputs: `glaze render` map PNGs for `brick_wall` and `painted_metal` stay byte-identical, `engine_trim` export map PNGs stay byte-identical for the same inputs, and its glTF/manifest text is identical after normalising the generator version string (hash checks). Existing 6 UI smoke tests remain and add coverage for the new panels.
- **Docs:** new [PLUGINS.md](PLUGINS.md) (full schema, worked example, expressions, validation/rejection, limits) and [GROUPS.md](GROUPS.md) (creation, exposed ports, nesting, ungrouping, expansion, `terrain_material`, limits); updated FORMAT (v3), NODES (plugin-supplied node section), CLI, generated MCP, README (Extend section, 14 presets), ROADMAP and CHANGELOG.
- **Showcase:** adds `terrain_material` renders/map set and real screenshots `editor-groups.png` and `editor-plugins.png`; all existing renders are kept. The showcase workflow stays upload-only.

### Changed

- Workspace version bumped to 0.6.0. `.glaze` files are now saved as format version 3; v1/v2 files remain readable and migrate losslessly. No new external crate dependencies.
- `glaze presets` lists fourteen presets; `glaze nodes` resolves built-in and installed plugin nodes through the active registry. Editor validation and canvas hit/draw code understand group and plugin node ports.
- Group and plugin nodes are expanded before the existing deterministic topological evaluator; node math for existing node types is unchanged, so v0.5.0 render map PNGs remain byte-identical and v0.5.0 export map PNGs remain byte-identical (glTF/manifest text changes only in the `glaze 0.5.0` → `glaze 0.6.0` generator string).

### Known limits

- **No hardware GPU was available.** The editor was run and screenshotted only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). wgpu hardware Vulkan, macOS Metal and Windows DX12 runs were not verified on real hardware.
- **macOS and Windows binaries are built, not launched.** The release workflow builds the macOS arm64 and Windows x86_64 archives; binaries were not run on those operating systems. Release binaries are unsigned (no code signing or notarisation). Linux glibc floors: `glaze`/`glaze-mcp` need glibc 2.35+, `glaze-app` needs glibc 2.39 as published.
- **Evaluation and expansion are single-threaded.** Group expansion, plugin expansion, evaluation, layer blending and PNG encoding run on one CPU thread; no parallel evaluation or speed win is claimed. Existing performance notes remain in [PERFORMANCE.md](PERFORMANCE.md).
- **No native dynamic-library plugins.** Glaze deliberately does not load `.so`/`.dylib`/`.dll` files or run arbitrary code. Plugin specs are JSON data restricted to composing built-in nodes and numeric parameter expressions; there are no loops, conditionals, strings, colours or custom per-pixel shaders in expressions. Non-numeric template parameters must be literals, plugin `enum` parameters are not usable in expressions, and plugin templates cannot contain `material`, `pbr_*` output markers or `map_splitter`.
- **Plugin validation is a schema/declarative boundary, not a process sandbox for native code (there is none).** Plugins can still compose expensive built-in nodes; there are no per-plugin resource quotas beyond normal project resolution/evaluator limits. Plugins are folder-local: no registry, remote install, project-embedded plugin definitions or automatic sync. Running editors reload only through the Plugins panel/Reload or restart.
- **Group scope.** Groups cannot contain terminal material/output nodes or layer materials; exposed parameters target direct internal built-in/plugin nodes, not nested groups; groups cannot cross project files or contain cycles; there are no group-local transforms, comments or frames. The editor nested view is for inspection/selection; create, exposed-port editing and ungroup live in the Groups panel at top level.
- **Not shipped from the original v0.6.0 roadmap sketch:** a native Rust node API for external crates registered at runtime, a shader-style per-pixel expression language compiled to the CPU evaluator (replaced by declarative built-in templates plus parameter expressions), and plugin-specific resource quotas. These are stated v0.7.0 items/limits rather than half-built features.
- Existing v0.5.0 limits still apply: layer stacks blend at render time with no flatten/merge-down, editor previews at up to 256 px (lit 320 px), synchronous UI preview refresh, sequential batch mode, no thumbnails in project files, preset renders are showcase output rather than golden fixtures, and export interchange targets were not opened in real Unity/Unreal/USD tools. The showcase workflow does not commit renders back to main.

## [0.5.0] - 2026-12-19

Export interchange.

### Added

- Interchange image export in `glaze-core::interchange`: PNG 8-bit and 16-bit, OpenEXR half (`float16`) and float (`float32`) via the `exr` crate, and uncompressed TIFF 8/16-bit via the `tiff` crate, for every map. EXR data maps are single-channel `Y`; colour maps are `R,G,B`; the Unity mask map is `RGBA`. Pixel bytes are deterministic for equal inputs (pinned by tests for every format).
- Per-map colour-space conversion on export: `--color-space auto` (default) writes base colour and AO as sRGB and height/normal/roughness/metallic/ORM linear; `--color-space linear` and `srgb` force the encoding. Conversion uses the standard piecewise sRGB curve and is covered by value and round-trip tests. The legacy `glaze render` path is unchanged and its 8-bit PNG output is pinned byte-identical to v0.4.0 for `brick_wall` and `painted_metal`.
- `glaze export --target generic|unity|unreal|gltf|usd --format png8|png16|exr-half|exr-float|tiff8|tiff16 --color-space auto|linear|srgb --size N --maps ... --material --normal opengl|directx --json` and `glaze import` (material description to a valid starter `.glaze` project). Targets write `manifest.json` (`format: "glaze-export"`, version 1) with files, channels, bit depths, colour spaces, normal convention, fingerprints and documented assumptions.
  - **Unity:** `T_<Name>_BaseColor`, `_Normal` (OpenGL), `_Height`, `_ORM`, packed RGBA `_MaskMap` (HDRP layout R=metallic, G=AO, B=detail mask 0, A=smoothness = 1−roughness), optional individual `_Roughness`/`_Metallic`/`_AO`. Height is separate because Unity mask maps have no height channel.
  - **Unreal:** `T_<Name>_BC`, `_N` (DirectX green-down), `_ORM` (R=AO, G=roughness, B=metallic), `_H`, optional individual maps. No `.uasset` or material instance.
  - **glTF:** `<name>_baseColor`, `_normal` (OpenGL), `_orm` (R=occlusion, G=roughness, B=metallic), `_height`, optional individual maps, and with `--material` a glTF 2.0 JSON material description (`<name>.gltf`) with textures/images/samplers, one material, an empty node and `extras.glaze` notes; no mesh.
  - **USD:** `<name>.usda` ASCII `UsdPreviewSurface` material referencing the exported textures relative to the folder (base colour sRGB; normal/ORM raw; ORM channels feed occlusion/roughness/metallic; height texture unconnected because UsdPreviewSurface has no height input); no geometry.
  - **Generic:** canonical map names in the chosen format with `--normal`.
- Material interchange: `read_material_description` parses Glaze-generated glTF JSON and USDA; `glaze import` creates a starter project (neutral starter graph, format v2) preserving the imported name, texture references and factors in its description. Round trips of the material document are tested for glTF and USD; Glaze has no image-texture node, so imported textures are not wired into the graph.
- Editor Export interchange panel: destination, target, format, colour space, map size, normal convention, material checkbox, map checkboxes, previews and a live **Files to write** list computed from the same naming rules as the CLI (tests compare planned names with written files for every target). Real screenshots `editor-export.png` (Brick Wall) and `editor-export-panel.png` (Engine Trim).
- Four new MCP tools in the `glaze_` style: `glaze_list_export_targets`, `glaze_export_interchange`, `glaze_read_material`, `glaze_import_material` (26 tools total), with regenerated `docs/MCP.md`, stdio/lib tests and CLI/MCP docs.
- New export-oriented preset `engine_trim`: a layered stack (brushed alloy base with map splitter, chipped burnt-orange paint layer masked by edge wear, multiply cavity grime) and post chain; validates, tiles seamlessly and is exported and checked against all five targets. Thirteen presets in total.
- Tests (102 passed on the benchmark VM, all without a GPU): colour-space conversion values; EXR read-back of every map with correct channel count and sample type for half and float; Unity mask packing and Unreal ORM/normal-green packing and names; glTF material JSON parsing, USD parsing and material import round trips; deterministic exported bytes for every format; planned file names matching written files for every target; unchanged v0.4.0 8-bit PNG hashes for two presets; CLI export/import and MCP interchange tests. Existing UI smoke tests updated for v0.5.0.
- Docs: new [EXPORT.md](EXPORT.md); README, CLI, generated MCP and NODES, FORMAT, PERFORMANCE (measured v0.5.0 export timings on the same VM, Mesa llvmpipe software Vulkan/CPU, `engine_trim` 512 px), DECISIONS (D28–D32), ROADMAP and CHANGELOG updated.
- Showcase: `engine_trim` preset renders and map set plus `editor-export-panel.png`: 39 preset renders, 27 node renders, 9 editor screenshots, 13 map sets (75 top-level PNGs). The existing 71 renders and 12 map sets remain; the showcase workflow stays upload-only.

### Changed

- Workspace version bumped to 0.5.0. `.glaze` project format stays version 2 (no file-format change). New dependencies: `exr` 1.74 and `tiff` 0.11.
- Editor Export dialog is now the Export interchange panel and uses the target export path; `ExportSettings` carries target/format/colour space/material instead of a bit-depth field. Export panel default target is Unity, format png8, colour space auto, material on, previews on.
- `glaze mcp`/`glaze mcp-docs` expose 26 tools; `glaze presets` lists 13 presets. CI runs the workspace tests on Linux, macOS and Windows and the editor smoke; the showcase workflow stays upload-only and its inventory checks pass with the added render and screenshot.

### Known limits

- **Not verified in real Unity, Unreal Engine or USD tools.** The target files are written by Glaze with documented assumptions and checked with independent image/JSON readers and Glaze's own material parser; no Unity, Unreal or USD application was available in this environment, so engine import and visual compatibility are not claimed. Set import settings (sRGB/linear, normal convention, roles) by hand.
- Not shipped from the original v0.5.0 roadmap sketch: optional GLB material preview with embedded textures and a mesh, and a channel packing editor for custom packed maps. Both move forward.
- No decals, baked lighting, shader graph generation, Unreal material instance/`.uasset`, FBX/OBJ, mesh/GLB, texture import automation, general third-party glTF/GLB/USD import, or texture decoding on import. `glaze import` creates a starter graph with metadata, not a texture-driven graph. No ICC profiles are embedded in PNG/TIFF/EXR.
- Colour-space default difference: legacy `glaze render` still writes linear AO (`ao.png`), while interchange `auto` encodes standalone AO as sRGB and keeps AO linear inside ORM and the Unity mask map. Use `glaze export` for engine-bound maps.
- The editor was verified only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU); no hardware GPU was available and there was no real macOS or Windows run. Release binaries are unsigned; `glaze`/`glaze-mcp` need glibc 2.35+, `glaze-app` needs glibc 2.39 as published (for example Ubuntu 24.04).
- Evaluation and export remain single-threaded. Export timings were measured only for `engine_trim` at 512 px in single warmed-up runs on the same 2 vCPU software-Vulkan VM; no hardware GPU or engine-import timings are claimed. No 1024/2048/4096 px interchange export benchmark was run.
- New preset and showcase renders are demonstration output, not golden fixtures; llvmpipe lit previews may differ in the last bit between runs. The showcase workflow does not commit renders back to main.
- Other v0.4.0 limits still apply: layer stacks blend at render time with no flatten/merge-down, editor previews at up to 256 px (lit 320 px), synchronous UI preview refresh, sequential batch mode (and no batch op for the new interchange targets), node count unchanged at 74.

## [0.4.0] - 2026-12-19

Post-processing and material layers.

### Added

- Material layers as first-class `.glaze` data in a new format version 2. `layers` holds an ordered stack of layers; each layer has an `id`, optional `name`, a `material` reference to its own `material` node (whose upstream nodes are the layer graph), blend `mode`, `opacity` 0..1, `muted`, `solo` and an optional gray-output `mask` (`{from_node, from_port}`). The base material is the `material` node no layer references. Layers blend bottom to top across base colour, height, normal, roughness, metallic and AO; normals are mixed as decoded vectors and renormalised, ORM is repacked from the blended maps. Blend modes: `normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min` and `height` (per-pixel height difference weight, then normal mix). A separate normal-based blend mode was omitted because normals are blended as vectors in every mode (documented in `docs/DECISIONS.md` D22, `docs/FORMAT.md` and README).
- Format v1 to v2 migration: v1 files load unchanged with an empty layer stack, evaluate the same and are saved as v2 on the next save; v1 files declaring layers fail validation; newer versions still return `E_VERSION`. Layer validation checks ids, names, modes, opacity, unique layer material nodes, exactly one base material and gray-only masks.
- Eight new finishing nodes in a new `post` category (`NodeCategory::Post`): `post_levels` (levels, gamma, contrast), `box_blur` (wrapping separable box blur), `finish_sharpen` (thresholded unsharp mask), `normal_from_height` (OpenGL normal with optional detail height), `ao_from_height` (wrapped-blur cavity AO), `color_grade` (temperature, tint, saturation, contrast, lift, gain), `tonemap` (exposure plus Reinhard, ACES or filmic) and `map_splitter` (base colour, height and optional roughness/metallic/AO to the canonical `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao` and `orm` outputs). Node count is now 74 in eight categories. Every new output is tested for determinism and seamless tiling and has an example and a demo project in `examples/nodes/`.
- Editor layers panel: add, select (selects the layer's material node), rename, reorder (`^`/`v`), mute (`M`), solo (`S`) and delete; blend mode, opacity and mask controls; a blend preview scope (composite, base only, base plus first N layers); post nodes in the node palette and inspector. New automation views `--view layers` and `--view post`, plus UI smoke test coverage and real editor screenshots `editor-layers.png` and `editor-post.png`.
- Three new layered presets: `painted_metal` (41 nodes, 52 connections, 2 layers, post nodes), `layered_stone_wall` (27 nodes, 37 connections, a lapped second stone layer blended in `height` mode with edge wear) and `laminated_floor` (38 nodes, 46 connections, 2 lacquer/sheen layers with box blur and post nodes). Twelve presets in total.
- CLI `glaze layer list|add|remove|reorder|set` (mask as `node.port` or `none`; mute/solo/name/mode/opacity; starter layer graph creation; exclusive-node pruning on remove), `glaze nodes --category post` and layer details in `glaze info` and `info --json`.
- MCP layer tools `glaze_list_layers`, `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer` (22 tools total), layer fields in `info`/`edit_result`, regenerated `docs/MCP.md` and stdio tests.
- Tests for layer evaluation and ordering, opacity, masks, mute/solo, all eight blend modes including height weight, format v1 to v2 migration and validation, layer helpers, post node existence and every post output's determinism and tiling, and the three layered presets. Workspace test count is now 90.
- Documentation: regenerated `docs/NODES.md` (74 nodes) and `docs/MCP.md` (22 tools); updated README, `docs/CLI.md`, `docs/FORMAT.md` (v2 and migration), `docs/DECISIONS.md` (D21–D27), `docs/PERFORMANCE.md` (measured v0.4.0 software Vulkan/CPU timings on the same VM), ROADMAP (v0.4.0 shipped, v0.5.0 Export interchange next) and CHANGELOG.
- Showcase: 12 preset map sets and lit/tiled/graph renders, 27 node demo renders and 8 editor screenshots (71 top-level PNGs), rebuilt by `scripts/build-showcase.sh` and the showcase workflow.

### Changed

- Workspace version bumped to 0.4.0. `.glaze` files are written as format version 2; v1 files remain readable.
- `glaze nodes`, MCP tool schemas and the graph legend know the `post` category; `glaze presets`, docs and tests reflect twelve presets and 74 nodes.
- Showcase workflow inventory checks 71 top-level PNGs, 12 presets, 27 node demos and 8 editor screenshots and uploads `glaze-showcase-v0.4.0`. The workflow no longer commits renders back to main: llvmpipe lit previews and editor screenshots can differ between CI runs, which caused repeated churn; renders are committed from a local or CI build.
- CI docs checks expect the v0.4.0 roadmap heading and changelog section (and the v0.5.0 Export interchange heading); the editor smoke job also captures the layers and post screenshots. `release.yml` defaults to `v0.4.0`.
- `cargo fmt --all` was applied workspace-wide and clippy passes with `-D warnings`; a few legacy lints are allowed at crate/test scope. This reformatted several pre-existing files.

### Known limits

- The editor was verified only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; macOS and Windows binaries are built by the release workflow but were not launched on those operating systems.
- Release binaries are unsigned (no code signing or notarisation).
- Linux glibc: in the published v0.4.0 Linux archive, `glaze` and `glaze-mcp` have `GLIBC_2.35` as their highest symbol version and need glibc 2.35 or newer, while `glaze-app` links glibc symbols up to `GLIBC_2.39` and needs glibc 2.39 as published (for example Ubuntu 24.04).
- Evaluation and layer blending are single-threaded. Layer stacks evaluate the base and every active layer graph and blend at render time; there is no merge-down/flatten, no embedded per-layer subgraph and no separate normal-based blend mode. Layer reorder in the editor uses buttons, not drag and drop.
- Not shipped from the original v0.4 roadmap sketch: graph groups, comments, frames and reusable subgraphs; preview environment presets; thumbnail sprite export. These move to later milestones.
- New preset renders and node demo renders are showcase output, not golden fixtures; lit previews on llvmpipe may differ in the last bit between runs.
- No hardware GPU frame time, no macOS or Windows timing and no 4096 px benchmark were measured; `docs/PERFORMANCE.md` records single warmed-up runs on the software Vulkan VM for the three new presets and editor views.
- Other v0.3.0 limits still apply: editor previews at up to 256 px (lit 320 px), synchronous UI-thread preview refresh, no EXR/GLB export, sequential batch mode.
- The demo/preset files for v0.3.0 and v0.4.0 are shipped `.glaze` JSON; the `make_presets` example still regenerates only the original six presets.

## [0.3.0] - 2026-12-19

Masks, generators and scattering.

### Added

- Nine dedicated mask nodes in a new `mask` category (`NodeCategory::Mask`): `curve_remap`, `histogram_scan`, `distance` (periodic jump-flooding distance to a threshold boundary), `slope`, `cavity`, `curvature`, `edge_wear`, `position_mask` and `gradient_mask`. Each outputs a seamless gray mask for blend weights and normal-map height inputs.
- Ten new pattern and shape nodes: `tile_generator` (per-tile colour, rotation and scale), `scatter_points`, `scatter_splines`, `splatter`, `starburst`, `pavement`, `brick_variants`, plus multi-channel shape nodes `rounded_polygon` (fill and edge), `arcs` (fill and edge) and `rings` (all, even and odd rings). Node count is now 66 in seven categories.
- Three new presets built with the new nodes: `worn_pavement` (pavement, edge wear, cavity, curve remap, gradient mask), `terrazzo_tiles` (tile generator, scatter points, fBm speckle) and `deco_starburst` (starburst, gradient mask). Nine presets in total.
- Example snippets for every new node: shown in `docs/NODES.md`, returned as `example` in `glaze nodes --json` / MCP `glaze_get_node`, and printed by `glaze nodes <id> --full`.
- Demo projects for all 19 new nodes in `examples/nodes/`; the showcase script renders each to `examples/renders/node_<id>.png`.
- Showcase renders for the three new presets and two new editor screenshots showing masks (`editor-masks.png`, `editor-scatter.png`), rebuilt by `scripts/build-showcase.sh` and the showcase workflow.
- Tests for the new nodes (focused behaviour, channels, determinism across every node output, tiling of every output), CLI coverage of the `mask` category and new presets, and an MCP stdio test that adds, connects, tile-checks and exports a project with new mask and scatter nodes. Workspace test count is now 78.
- Documentation: `docs/NODES.md` regenerated with every new node, ports, parameters and examples; `docs/CLI.md`, `docs/DECISIONS.md` (D17–D20), `docs/PERFORMANCE.md` (v0.3.0 software Vulkan/CPU timings) and `README.md` updated.

### Changed

- Workspace version bumped to 0.3.0. The `.glaze` format stays version 1; no format change.
- CLI and MCP category filters accept `mask`; graph illustrations and the editor palette colour the new category.
- Showcase workflow inventory checks nine presets, 19 node demo renders and six editor screenshots, commits under "Build showcase renders for v0.3.0" and uploads `glaze-showcase-v0.3.0`.
- CI docs checks expect the v0.3.0 roadmap heading and changelog section; the editor smoke job also captures the mask and scatter screenshots.

### Fixed

- `docs/ROADMAP.md` keeps the v0.2.0 heading as a single line `## v0.2.0 - Interactive editor` so `release.yml` reads it correctly.

### Known limits

- The editor was verified only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; those binaries are built by the release workflow but were not launched on real macOS or Windows machines.
- Release binaries are unsigned (no code signing or notarisation).
- Linux glibc: in the published v0.3.0 Linux archive, `glaze` and `glaze-mcp` need glibc 2.35 or newer, while `glaze-app` links glibc symbols up to `GLIBC_2.39` and needs glibc 2.39 as published (for example Ubuntu 24.04).
- Evaluation is single-threaded. The new mask nodes (`distance` jump flooding, `histogram_scan`, and the per-pixel scatter/pavement/brick loops) are CPU work; see `docs/PERFORMANCE.md` for measured software Vulkan/CPU timings.
- New preset renders and node demo renders are showcase output, not golden fixtures; lit previews on llvmpipe may differ in the last bit between runs.
- No hardware GPU frame time, no macOS or Windows timing and no 4096 px benchmark were measured; no benchmark is claimed beyond the recorded single runs on the software Vulkan VM.
- Other v0.2.0 limits still apply: editor previews at up to 256 px (lit 320 px), synchronous UI-thread preview refresh, no blend layers or post-processing stack, no EXR/GLB export, sequential batch mode.

## [0.2.0] - 2026-12-19

### Added

- Native interactive editor window `glaze-app` (Rust, egui 0.29 on eframe's wgpu renderer; no web wrapper, no Python) for Linux, macOS and Windows.
- Node canvas: pan (drag empty space or middle mouse), zoom (scroll wheel), node placement (drag nodes; positions are saved in the `position` field of `.glaze` files), adding nodes from the searchable palette, selection, connection editing (drag from an output to an input, drag a connected input to re-route it, right-click an input or use the inspector to disconnect) and type compatibility checks.
- Per-node parameter inspector: float sliders, integers, booleans, enums, colours and text, with reset-to-default, label editing, delete node and a list of input connections.
- Live lit preview (wgpu PBR shader) and 2x2 tiled preview (any of the seven maps, OpenGL or DirectX normals) inside the window; both refresh when the graph or a parameter changes. The editor evaluates previews at up to 256 px and shows the wgpu adapter with a software-rasteriser note.
- Undo/redo wired to the editor document model (add/remove node, connect/disconnect, parameter edits, node moves, project settings); dirty tracking (`*` in the title bar and toolbar); New from the starter graph or any preset; Open, Save and Save As with native file dialogs (`rfd`); shortcuts Ctrl+Z, Ctrl+Shift+Z / Ctrl+Y, Ctrl+S, Ctrl+O, Ctrl+E and Delete.
- Export dialog matching the CLI options: map size (64-4096), map selection (basecolor, height, normal, roughness, metallic, ao, orm), 8/16-bit data maps, OpenGL/DirectX normals, tiled and lit previews with preview size, and an output folder browser. It shows the exported file list, adapter note and errors.
- Error list linked to nodes and ports: `GlazeError` now carries optional structured `node`, `port` and `param` fields, filled by graph validation and evaluation. The editor lists each error with a Locate button that selects the node, centres the canvas and highlights the port in red.
- `glaze-app` command line options for automation and screenshots: `--open`, `--preset`, `--view open|edit|export|errors`, `--screenshot`, `--size WxH`, `--frames N`, `--version`.
- Tests: editor model tests (now also error linking, node moves, snapshot coalescing, unique ids, project replacement), canvas transform/layout/hit-test unit tests, export runner tests, and window/UI smoke tests (`crates/glaze-app/tests/ui_smoke.rs`) that open the real window, load a graph, build a graph, edit a parameter, render frames and capture real screenshots under Xvfb with llvmpipe.
- Showcase: real editor screenshots `editor-open.png`, `editor-node-edit.png`, `editor-export.png` and `editor-errors.png` in `examples/renders/`, rebuilt by `scripts/build-showcase.sh` and the showcase workflow under Xvfb.
- CI: new Linux `editor-ui-smoke` job that installs Xvfb, `x11-xkb-utils` (xkbcomp) and Mesa llvmpipe, then runs the window smoke tests and captures screenshots with the app.
- Release archives now bundle `glaze-app` (and `glaze-app.exe` on Windows) alongside `glaze` and `glaze-mcp`, and the archive smoke test runs `glaze-app --version`.

### Changed

- Workspace version bumped to 0.2.0.
- `glaze-render` upgraded from wgpu 0.20 to wgpu 22 so it shares one wgpu version with the editor's egui-wgpu 0.29 (two wgpu versions caused duplicate linker symbols). The preview shader and offscreen render behavior are unchanged.
- `glaze-core` export gained `export_map_set_selected` for the editor's map selection; `export_map_set` calls it with all maps and previews, so CLI output is unchanged.
- README, CLI, DECISIONS, PERFORMANCE, ROADMAP and CHANGELOG updated for v0.2.0.

### Fixed

- Corrected the overstated Linux binary note from the v0.1.0 report: the published `glaze` v0.1.0 Linux binary does not require GLIBC 2.39. `readelf --version-info` and `objdump -T` show its highest symbol version is `GLIBC_2.35`, and it ran on Debian 12 (glibc 2.36). It is built on Ubuntu 24.04 (glibc 2.39) but does not need that glibc at runtime; the `glaze` and `glaze-mcp` Linux binaries need a glibc-based x86_64 distribution with glibc 2.35 or newer.

### Known limits

- The editor was verified only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; those editor binaries are built by the release workflow but were not launched on real macOS or Windows machines.
- Release binaries are unsigned (no code signing or notarisation).
- Linux glibc for the editor binary: in the published v0.2.0 Linux archive, `glaze` and `glaze-mcp` top out at `GLIBC_2.35`, but `glaze-app` links glibc symbols up to `GLIBC_2.39` (checked with `objdump -T` on the published archive), so `glaze-app` as published needs glibc 2.39 (for example Ubuntu 24.04). It was not rebuilt against an older glibc.
- Editor previews evaluate at up to 256 px and the lit preview at 320 px for responsiveness. Final exports use the chosen size (up to 4096 px).
- Editor preview evaluation and lit rendering run synchronously on the UI thread, and evaluation is still single-threaded; large graphs can lag on this VM.
- Other v0.1.0 limits still apply: 47 node types with no mask/scatter/layer stack, CPU evaluation, no EXR/GLB, sequential batch mode.

## [0.1.0] - 2026-12-19

### Added

- Workspace with five crates: `glaze-core` (graph, nodes, evaluation, export, tiling, graph drawing, presets), `glaze-render` (wgpu offscreen PBR preview), `glaze-cli` (`glaze` binary), `glaze-mcp` (MCP server library and `glaze-mcp` binary) and `glaze-app` (editor document model with selection, edits and undo/redo).
- `.glaze` format v1: versioned JSON project files with strict validation, stable error codes (`E_IO`, `E_PARSE`, `E_VERSION`, `E_FORMAT`, `E_VALIDATION`, `E_EVALUATION`, `E_RENDER`, `E_USAGE`, `E_NOT_FOUND`), clear node/port/parameter messages, cycle detection and an upgrade message for newer versions.
- Typed gray/color node graph with 47 documented, tileable node types:
  - generators (17): uniform, gradient, radial, shape, bricks, tiles, hex, checker, perlin, simplex, value_noise, voronoi, fbm, ridged, turbulence, clouds, wave
  - filters (6): blur, directional_blur, sharpen, high_pass, emboss, edge_detect
  - adjustments (7): levels, brightness_contrast, invert, threshold, curve, gradient_map, posterize
  - operations (7): blend, blend_gray, warp, warp_color, directional_warp, tile_sampler, transform
  - colour (2): hsv, color_ramp
  - PBR/output (8): material, pbr_base_color, pbr_height, pbr_normal, pbr_roughness, pbr_metallic, pbr_ao, ambient_occlusion
- Deterministic evaluation: periodic hash noise, fixed topological order, per-node seed derivation, no wall clock or threading in evaluation. A golden FNV-1a 64 fingerprint test guards the core graph.
- Seamless tiling checks comparing wrap-seam pixel jumps with interior neighbour jumps; enforced in tests for every node output and every preset, and available as `glaze tile-check`.
- PBR map export: 8-bit sRGB base colour, 8/16-bit linear data maps (height, roughness, metallic, AO grayscale; normal and packed ORM RGB), OpenGL and DirectX normal conventions, 2×2 tiled preview, manifest with PNG fingerprints.
- `material` output node gathering base colour, height, optional normal (auto-generated from height when unconnected), roughness, metallic and AO, and emitting packed ORM; `pbr_*` marker nodes supported as a fallback.
- wgpu offscreen lit preview shader (GGX specular, three lights, procedural studio environment, ACES tone mapping, 2×2 tiling) with software-adapter detection and note.
- CLI commands: `new`, `info`, `validate`, `graph` (text, DOT, Mermaid, SVG, PNG), `nodes` (search, category, full, JSON, Markdown reference), `render`, `preview` (lit or 2×2 tiled map), `tile-check`, `batch` (JSON job file with render/export/preview/tile-check/graph ops), `mcp`, `mcp-docs`, `presets`, `bench`.
- MCP server over stdio JSON-RPC 2.0 (protocol `2024-11-05`) with 17 stateless tools: node listing and lookup, preset listing, project create/read/info/update/validate, node add/remove, parameter set, connect/disconnect, single-map render, lit preview, tile check and full map-set export.
- Six built-in presets in `examples/materials/`: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`, each with its own graph, PBR maps and tiling test coverage.
- Showcase assets in `examples/renders/` (lit preview, 2×2 tiled preview and node graph per preset, plus six full map sets), rebuilt by `scripts/build-showcase.sh`.
- Documentation: README, CLI reference, MCP reference (generated), format and map-set spec, node reference (generated), roadmap to v1.0.0, performance notes with VM benchmark numbers, design decisions.
- GitHub Actions workflows: CI (format/check/tests on Linux, macOS and Windows; headless llvmpipe preview smoke check on Linux), release on `v*` tags building Linux x86_64, macOS arm64 and Windows x86_64 archives plus source archive, per-asset SHA-256 files and `SHA256SUMS.txt`, with an archive smoke test, and a showcase workflow rebuilding the renders and publishing artifacts.

### Known limits

- No graphical editor window in this release; `glaze-app` is the tested document model only (editor shell planned for v0.2.0).
- wgpu previews were verified only on Mesa llvmpipe (software Vulkan, CPU) on the Linux benchmark VM; no hardware GPU was available.
- macOS and Windows binaries are built in CI on those platforms but were not smoke-run on physical Mac or Windows machines in this release.
- Presets are procedural approximations with a stylised look, not scans.
- Evaluation and batch jobs are single-threaded and sequential; 2048 px maps are slow.
- Node library is 47 nodes; masks/scatter, material layers, post-processing, interchange formats (USD/glTF/EXR), plugins and a library/farm are later milestones.

[0.6.0]: https://github.com/opencodepers/glaze/releases/tag/v0.6.0
[0.5.0]: https://github.com/opencodepers/glaze/releases/tag/v0.5.0
[0.4.0]: https://github.com/opencodepers/glaze/releases/tag/v0.4.0
[0.3.0]: https://github.com/opencodepers/glaze/releases/tag/v0.3.0
[0.2.0]: https://github.com/opencodepers/glaze/releases/tag/v0.2.0
[0.1.0]: https://github.com/opencodepers/glaze/releases/tag/v0.1.0
