# Glaze

**Glaze v2.9.0 "Streamed batch and queue, real queue logs and spill control"** — a procedural PBR material studio for game and film surfaces. Build tileable materials as a node graph in a `.glaze` project, validate them, render seamless maps, inspect lit previews on real 3D meshes, bake texture sets into mesh UV layouts, manage a local material library and run a resumable or distributed export queue. One engine, three front ends: a CLI (`glaze`, 37 top-level commands), a native editor (`glaze-app`) and an MCP server for AI/tool clients (83 tools). The native editor follows the GitHub Primer design standard in light and dark modes. v2.9.0 routes batch farm jobs, render queue workers and `glaze export` through the v2.8.0 streamed map path at 2048 px and above on CPU, so a 4096 px heavy preset completes without building whole final f32 map buffers and every exported map stays byte-identical to v2.8.0 (SHA-256 pinned). Queue runs now write one real log file per job into the log folder (`--queue-log-dir`, default `batch-logs/`, Queue panel Browse/Default), and the report names the log path plus measured peak RSS and a per-job `MemoryReport`. The streamed spill directory is configurable (`--spill-dir`, `GLAZE_SPILL_DIR`, editor Settings field with Browse and Default), refuses a path that is a file, is cleaned on drop and every error path, and reports spill bytes written and peak spill size in `MemoryReport`, `glaze eval --json`, batch/queue reports and Settings. v2.8.0 streamed final map output and added the image decode cache, real cross-platform peak RSS and Queue panel resume; earlier releases are unchanged.
v2.9.0 benchmark on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 15988 MiB RAM, no hardware GPU), release build, CPU timings only: batch painted_metal 4096 px seven maps: median wall 178,801.8 ms, peak RSS 2826.3 MB, spill written 3072.0 MB, all seven map SHA-256 values match the v2.8.0 output; queue painted_metal 4096 px basecolor: median wall 207,578.3 ms, peak RSS 2825.8 MB, spill 3072.0 MB, basecolor SHA-256 matches; export painted_metal 2048 px basecolor with custom spill: median wall 28,605.9 ms, peak RSS 810.0 MB, spill 768.0 MB, zero spill residue; example queue 128 px four jobs with `--queue-log-dir`: median wall 103.9 ms over 3 runs, peak RSS 23.1 MB, four log files written each run. JSON is committed in `benchmarks/v290.json`; see `docs/BENCHMARKS.md`.

Everything runs locally. There is no server, no account and no telemetry.

## Download

Get the 9 assets from the Releases page for `v2.9.0`:

| Asset | What it is |
|---|---|
| `glaze-v2.9.0-linux-x86_64.tar.gz` | Linux x86_64 archive: `glaze`, `glaze-mcp`, `glaze-app`, docs, examples, plugins and `glaze_2.9.0_amd64.deb`. |
| `glaze-v2.9.0-macos-arm64.tar.gz` | macOS arm64 archive (built in CI, not launched here). |
| `glaze-v2.9.0-windows-x86_64.zip` | Windows x86_64 zip with static C runtime (built in CI, not launched here). |
| `*.sha256` | One checksum per archive. |
| `glaze-v2.9.0-source.tar.gz` | Source archive of the tag. |
| `SHA256SUMS.txt` | Combined checksums for every asset. |

Quick start on Linux:

```sh
tar -xzf glaze-v2.9.0-linux-x86_64.tar.gz
cd glaze-v2.9.0-linux-x86_64
./glaze --version                 # glaze 2.9.0
./glaze presets                   # 26 built-in materials
./glaze render examples/materials/marble.glaze --out out/marble --size 1024 --preview-size 768
./glaze preview3d examples/materials/engine_trim.glaze --out trim3d.png --mesh sphere --env studio
./glaze preset examples/materials/engine_trim.glaze --preset unity --size 1024 --out out/trim_unity
./glaze reuse apply "Curve Paths Tile" examples/materials/enamel_paint.glaze --out out/reused.glaze
./glaze bake examples/materials/enamel_paint.glaze --out out/enamel_bake --preset game --json
```

Optional Debian package (inside the Linux archive): `sudo apt install ./glaze_2.9.0_amd64.deb` (package structure and metadata are checked in CI; installation is not tested here). From source: `cargo build --release -p glaze-cli -p glaze-mcp -p glaze-app --locked` with a stable Rust toolchain.

## What you can do

- **Author** — 122 built-in tileable nodes (unchanged in v2.9.0) in eight categories (generators, masks, filters, shapes, scatter, materials, post, output), typed gray/color ports, layers with blend modes and masks, reusable groups, and declarative JSON plugins. No native code loads. v1.6.0 added `slope_blur`, `non_uniform_blur`, `quantize`, `custom_function` and the `channel` output node; v1.7.0 added `spline`, `polygon`, `fx_map`, `normal_to_height`, `thickness` and `bent_normals`; v1.8.0 added `curve_gradient`, `spline_warp`, `shape_path` and an extended `tile_sampler`; v1.9.0 added `baked_material`; v2.1.0 added `bezier_curve`, `curve_spline`, `path_gradient` and `path_scatter`; v2.2.0 adds `graph_iterate`/`graph_input`, `scatter_shape`, twelve shape primitives (`shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal`, `shape_heart`), `mesh_ao`, `pixel_script` and `volume_noise`/`volume_sphere`/`volume_fog`; v2.3.0 adds `auto_levels`, `flood_fill_random_grayscale`, `value_processor`, `splatter_circular`, a distance `angle` output and `mesh_ao` `mode=mesh` with `mesh_path`/`distance`/`bias`; v2.5.0 adds the `image` input node and `channel_split`; v2.6.0, v2.7.0 and v2.8.0 add no new node types.
- **Streamed batch, queue and export (v2.9.0)** — batch jobs, queue workers (sequential, distributed coordinator and the editor Queue panel) and `glaze export` / MCP `glaze_export_interchange` use the streamed plan at 2048 px and above on CPU. Generic PNG maps and engine presets stream rows straight to PNG; other targets materialise only after streamed evaluation. Every map stays byte-identical to v2.8.0; `batch-report.json` and the queue report add measured `peak_rss_kb`, a per-job `MemoryReport` and the log path.
- **Real queue log files (v2.9.0)** — queue runs write one `<id>.log` per job in the resolved log folder (`batch-logs/` next to the queue file, `--queue-log-dir`, `GLAZE_QUEUE_LOG_DIR`, or the Queue panel field with Browse/Default). Logs use the batch log content class; reports, state and status name each job's `log`.
- **Spill control (v2.9.0)** — `--spill-dir DIR`, `GLAZE_SPILL_DIR` and the Settings **Spill folder** field (Browse, Default) choose where streamed rows spill. A file path is refused; each run's `glaze-stream-*` subfolder is removed on drop and every error path. `MemoryReport`, `glaze eval --json`, batch/queue reports and Settings show `spill_bytes_written` and `peak_spill_bytes`.
- **Benchmark harness v2.9.0** — `scripts/bench_v290.sh` / `python3 scripts/bench_v290.py` writes `benchmarks/v290.json` (streamed batch/queue/export timings, peak RSS, spill bytes, queue logs and SHA-256 pins).
- **Fully streamed map output (v2.8.0)** — CPU renders at 2048 px and above use `evaluate_streamed_maps`: each material subgraph is evaluated alone, its seven material outputs spill to temporary row files, and `StreamedMaps` composes every canonical and packed row on demand. The streamed PNG writers encode rows straight from the generator without whole final f32 map buffers. Output remains byte-identical to v2.7.0 (every map SHA-256 pinned in `heavy_4096`), while 4096 px peak RSS falls to 2825.6 MB for painted_metal, well below the v2.7.0 5001.9 MB. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Big maps on small machines and memory report (v2.7.0)** — `evaluate_auto` streams at 2048 px and above (`GLAZE_EVAL_STREAMING=1` forces it, `0` keeps the single pass). In streaming mode material and layer outputs are moved out of the output map instead of cloned and pinned outputs are cleared before export; `preview_tiled.png` is a true 2x2 tiled preview streamed row by row, the OpenGL normal clone is skipped and colour PNG encoding reads samples directly. `Evaluation.memory: MemoryReport` (mode, streaming/tiled flags, intermediates released, outputs retained, final map bytes, Linux process peak RSS) is printed by `glaze render`/`export`/`preset`, emitted by `glaze eval --json` and shown in the editor Settings panel. Heaviest presets at 4096 px render with about 5.0 GiB peak RSS; maps are byte-identical to the single pass (SHA-256 of every map and preview in tests and benchmark). Measured numbers are in [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **On-disk image decode cache and queue resume (v2.8.0)** — image nodes reuse decoded pixels from a content-hash keyed cache folder (default 512 MiB, `GLAZE_IMAGE_CACHE_DIR`, `GLAZE_IMAGE_CACHE_MAX_MB=0` disables). `glaze cache info|clear`, MCP `glaze_cache` and the editor Settings panel (entries, used MiB, folder ready badge, current size and cap, Clear cache) report and clear it. `glaze eval --json` adds measured `image_disk_cache` hits/misses and timings. The Queue panel now shows whether a resume plan exists, the resolved log folder (with Browse/Default) and a Resume toggle, matching Batch; `--queue-resume` and `--queue-log-dir` set it. `MemoryReport.peak_rss_kb` is a real high-water value on Linux (`VmHWM`), macOS (`getrusage`) and Windows (`PeakWorkingSetSize`).
- **Benchmark harness v2.8.0** — `scripts/bench_v280.sh` / `python3 scripts/bench_v280.py` writes `benchmarks/v280.json` (4096 px streamed peak RSS and wall time against v2.7.0, image cache cold miss vs warm hit).

- **Optional GPU compute path (v1.9.0)** — material evaluation can run on wgpu compute pipelines with WGSL kernels for 14 built-in node types (`uniform`, `fbm`, `ridged`, `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`, `brightness_contrast`, `threshold`, `blend_gray`, `blend`, `ambient_occlusion`, `material`). Supported graphs today: `enamel_paint`, `marble`, `velvet`, `examples/materials/animated_ceramic.glaze`, up to 2048 px. The CPU path is the default and the fallback: `Auto` uses the GPU path only for a hardware (non-software) adapter and a supported graph, `Cpu` always uses the CPU, and `Gpu` prefers the GPU path while accepting and labelling a software adapter. Every fallback states its reason. GPU maps match CPU maps with a written tolerance (max float difference <= 1e-5, max 8-bit difference <= 1/255; a test compares four presets at 96 and 192 px). Switch it with `glaze eval`/`glaze render --device auto|cpu|gpu` or `GLAZE_EVAL_DEVICE`, MCP `glaze_eval_device`, or the editor **Settings -> Evaluation** control. **Measured honestly:** on the only adapter available for this release (Mesa llvmpipe, software Vulkan, no GPU hardware) the GPU path was slower than the CPU path (1.36x to 1.79x on host `p025s2ywg0`); no hardware GPU timing is claimed. See [docs/releases/v1.9.0.md](docs/releases/v1.9.0.md) and [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
- **Layer-stack flatten (v1.9.0)** — bake the whole layer stack (base material plus every layer with its mask, opacity, mute/solo state and blend mode) into one `baked_material` node whose rendered maps are byte-identical to the live stack, in one undo step in the editor. One command (`glaze layer flatten`), one MCP tool (`glaze_flatten_layers`) and one **Flatten** button in the editor Layers panel. The embedded stack is stored in the node's `stack` parameter and guarded at 4,000,000 characters.
- **Cross-project plugin packs and plugin registry (v2.0.0, registry and portable export in v2.6.0)** — a `glaze-pack` v2 folder carries material presets, group presets, node presets and declarative plugin specs together. `glaze packs install|list|enable|disable|remove` plus `glaze plugins pack-import <folder> | pack-export <id> <out> | pack-list`; MCP `glaze_enable_pack`/`glaze_disable_pack` and `glaze_plugin_pack_import`/`glaze_plugin_pack_export`/`glaze_plugin_pack_list`; the editor Packs panel and the Plugins panel Plugin packs section. `pack.json` takes an optional `pack_version`; the registry reports each installed pack's version and source (`bundled` or install/export folder) and each plugin spec's loaded or skipped state with the reason. Export writes deterministic sorted pack files; import and export run strict validation (unknown fields, bad ranges, duplicate ids, built-in shadowing) and report skip reasons. Enabled state lives in `<library>/pack-state.json`. The bundled starter pack ships a `starter_tiles` plugin; `examples/packs/studio/` is a full cross-project example.
- **Free-form group editing and format v4 (v2.0.0)** — enter a group and edit it as a nested graph: add, delete, move and connect nodes, edit parameters, group nodes inside the definition, rename the group, expose/unexpose/reorder ports, and dissolve the definition into plain nodes. `.glaze` format v4 adds nested exposed-parameter forwarding and migrates v1-v3 files losslessly. CLI `glaze groups rename|expose|unexpose|reorder|dissolve` and MCP `glaze_edit_group`.
- **Resumable render queue (v2.0.0)** — a strict `glaze-queue` v1 file of jobs (document, size, maps, target) runs headlessly with progress and cancel, writes state atomically after each job (`<stem>.state.json`), resumes without repeating intact `ok` jobs, and reports a real per-job summary with supervisor exit codes. CLI `glaze queue run|status`, MCP `glaze_queue_run`/`glaze_queue_status`, the editor Queue panel and `examples/queue/jobs.json`.
- **Distributed render queue (v2.1.0)** — `glaze queue run <file> --workers N [--listen ADDR]` starts a coordinator and N local worker processes over a TCP socket; `glaze queue worker --coordinator ADDR` joins from another machine or terminal. Each job splits into 2x2 pixel tiles, the coordinator keeps a worker registry, a dropped worker returns its tile to the queue, and state written per job resumes after a full stop. MCP `glaze_queue_run` accepts `workers`; the editor Queue panel shows worker badges, tile progress, requeues and a Workers control.
- **Curve and path nodes (v2.1.0)** — `bezier_curve` (cubic Bezier stroke with p0-p3 handles), `curve_spline` (smooth stroke through up to eight points), `path_gradient` (gradient along a path) and `path_scatter` (deterministic shape scatter along a path); node count is 96 and the curve/path gaps in `docs/NODES.md` are closed.
- **Pack safety verification (v2.1.0)** — every pack is verified before install: strict manifest schema, paths that cannot escape the pack folder, oversized or binary files, allowed image signatures and duplicate ids across all entries; refusal names the reasons and changes nothing. `glaze packs verify <dir> [--json]`, MCP `glaze_verify_pack`, and verified/refused badges plus a Verify button in the editor Packs panel.
- **Benchmark harness with peak memory (v2.1.0)** — `scripts/bench_v210.sh` (or `python3 scripts/bench_v210.py`) runs sequential, 1-worker and 2-worker queue, resume and pack verify, reports wall time and peak RSS per run, writes `benchmarks/v210.json` and prints a docs table naming the VM and CPU count.
- **Real 3D mesh AO (v2.3.0)** — the OBJ importer and BVH ray-traced AO baker in `glaze_core::mesh_bake` read Wavefront OBJ geometry (`v`, `vt`, `vn`, `f`) and trace deterministic hemisphere rays per vertex with configurable `samples` (4..256), `distance` and `bias`. `mesh_ao` adds `mode=mesh` with `mesh_path`, `distance` and `bias` while `mode=height_field` stays the default fast path. `glaze mesh-ao <mesh.obj> --out <png>` and MCP `glaze_bake_mesh_ao` return bake statistics; the Mesh AO panel (`--view meshao`) previews the AO map and renders the imported mesh with baked AO in the 3D viewport. FBX is not supported. Example: `examples/materials/v230_mesh_bake.glaze` and `examples/meshes/v230_notched_block.obj`.
- **Designer filter nodes (v2.3.0)** — `auto_levels`, `histogram_scan`, `distance` (outputs `out` and `angle`), `flood_fill`, `flood_fill_random_grayscale`, `warp`, `value_processor` (separate editable curves for R, G, B and A) and `splatter_circular` (Generator). Built-in count is 120 nodes (56 generators). The Filters panel (`--view filters`) shows a live preview and parameter editor per filter; each filter has an MCP tool (`glaze_filter_auto_levels`, `glaze_filter_histogram_scan`, `glaze_filter_distance`, `glaze_filter_flood_fill`, `glaze_filter_flood_fill_random_grayscale`, `glaze_filter_warp`, `glaze_filter_value_processor`, `glaze_filter_splatter_circular`). Example: `examples/materials/v230_filters.glaze`.
- **Game-engine presets and displaced mesh (v2.3.0)** — Unreal writes `T_<Name>_BC.png`, `T_<Name>_N.png` (DirectX, green flipped) and `T_<Name>_ORM.png`; Unity writes `T_<Name>_BaseColor.png`, `T_<Name>_Normal.png` (OpenGL), `T_<Name>_MetallicSmoothness.png` (R=metallic, G=AO, B=detail 0.5, A=1-roughness; URP R/A and HDRP MaskMap) and `T_<Name>_AO.png`; glTF writes `<name>_baseColor.png`, `<name>_normal.png` and `<name>_orm.png`. Each writes `preset.json` (engine, flip, packing, files) and exports the displaced OBJ + MTL mesh next to the maps by default (`--no-mesh`/`mesh=false` skips it).
- **Queue hardening (v2.3.0)** — job `priority` (-100..100) is scheduled highest first; workers send heartbeats and stale workers are detected with `GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS` (default 5000 ms, `--stale-timeout-ms`); `glaze queue drain` / MCP `glaze_queue_drain` finish the queue and stop workers. Queue files, state and job inputs/outputs at rest are not encrypted; plain TCP including the shared secret remains unencrypted.
- **Filters, Mesh AO, Export presets and Queue panels (v2.3.0)** — `--view filters` and `--view meshao` join the Primer light/dark editor with Octicon SVGs only and no typed glyphs or emoji, key content above the fold at 1440x900; Export shows preset files, packing, green flip, manifest and displaced-mesh toggle; Queue shows priority, heartbeat timeout, stopped workers and Drain. New screenshots `filters-{dark,light}.png`, `meshao-{dark,light}.png`, `export-presets-{dark,light}.png`, `queue-hardening-{dark,light}.png`.
- **Texture-set bake (v2.4.0)** — `glaze_core::bake` bakes `basecolor`, `normal`, `roughness`, `metalness` and `ao` from any material graph at 256, 512, 1024 and 2048 px (presets Draft, Game, Hero, Film) as lossless 8-bit PNG and half-float EXR in 64x64 tile blocks (RLE, `FAST_LOSSLESS`), with OpenGL or DirectX normals and a `bake.json` manifest of real byte sizes, FNV-1a hashes and measured `eval_ms`/`encode_ms`/`total_ms`. CLI `glaze bake`, MCP `glaze_bake_texture_set`, batch fields `bake`/`bake_preset`/`bake_format`, and the editor **Bake** panel.
- **Queue hardening (v2.4.0)** — auth token in `QueueSecurity` (constant-time compare, `invalid auth token` refusal), retry with exponential backoff (default 5 attempts, 100 ms base, capped at 2000 ms), worker reconnect after socket loss, and resume after coordinator restart. CLI `--auth-token`, `--retry-attempts`, `--retry-base-ms` (with `GLAZE_QUEUE_*` env fallbacks), MCP arguments, and Queue panel fields. Queue data at rest and plain-TCP traffic remain unencrypted.
- **CI capture guard (v2.4.0)** — `scripts/capture-shot.sh` wraps every CI screenshot command, retries after a SIGSEGV or invalid output, validates the PNG signature and caps attempts; `scripts/test_capture_guard.sh` tests it and the docs job runs it. The intermittent Xvfb/llvmpipe startup or teardown crash is guarded, not claimed fixed.
- **Bake and Queue auth panels (v2.4.0)** — `--view bake` shows presets, format, normal convention, basecolor preview, per-map byte table and evaluation/encode/total time; the Queue panel adds shared secret, auth token, retry and backoff fields with badges. Primer tokens light/dark, Octicon SVGs only, no typed glyphs or emoji.
- **Graph iteration and scatter-over-shape (v2.2.0)** — `graph_iterate` embeds a serialized `.glaze` subgraph in its text parameter, runs it up to 32 times and feeds the previous result back through the `graph_input` node inside that subgraph (nesting depth guard 8, embedded text limit 2 MB). `scatter_shape` distributes shapes over the filled area of an input shape or mask with count, seed, size, rotation, jitter and softness. Both are ordinary nodes, so they work in the editor, CLI batch and MCP through normal evaluation. Example: `examples/materials/v220_scripted_cells.glaze`.
- **Complete shape library (v2.2.0)** — twelve new tileable Generator primitives join the existing shape nodes in the same tab and order: `shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal` and `shape_heart`.
- **Mesh ambient occlusion (v2.2.0)** — `mesh_ao` (Post) bakes horizon-sampled ambient occlusion from the tile-wrapped height-field mesh with radius, strength and sample controls. It works on the height field of a material, not on arbitrary imported 3D mesh files.
- **Pixel scripting (v2.2.0)** — `pixel_script` runs a short safe script once per pixel. The documented API has inputs `in_a`/`in_b`, builtins `u,v,x,y,size,pi,tau`, math functions and wrapped neighbour lookups `sample_a(dx,dy)`/`sample_b(dx,dy)`, with `let`, assignment, `if`/`else`, `while`, `return` and comments. Limits: 4096 characters, nesting 48, 512 statements and 256 loop iterations per pixel. Syntax errors are validation errors on the `script` parameter; runtime errors attach to the node and parameter. Errors show in the node canvas (red `ERROR` badge), inspector banner, Script panel and linked error list; the result clamps to 0..1. See `glaze_core::script::SCRIPT_API` and [docs/API.md](docs/API.md).
- **3D and volumetric nodes (v2.2.0)** — `volume_noise`, `volume_sphere` and `volume_fog` are deterministic, tileable generators that sample 3D fields and feed normal material graphs and the displaced 3D preview. The Volume panel (`--view volume`) previews `examples/materials/v220_volumetric.glaze` in the viewport.
- **Queue shared secret and optional TLS (v2.2.0)** — `glaze queue run` and `glaze queue worker` accept `--secret` (or `GLAZE_QUEUE_SECRET`); a wrong or missing secret is refused before any task is sent, using a constant-time compare. Optional TLS uses `--tls-cert`/`--tls-key` on the coordinator and `--tls-ca` (plus optional `--tls-server-name`) on workers, with pure-Rust rustls 0.23 and a `glaze queue cert --out DIR [--host NAME]` helper. With TLS on, credentials, task JSON and tile pixel payloads are encrypted in transit; with TLS off, everything including the shared secret is plain TCP. Queue state and output files at rest are not encrypted, and there is no worker authorization beyond the shared secret, certificate rotation/revocation or client certificates.
- **Script, Volume and Iterate panels (v2.2.0)** — `--view script` edits the script with its API reference and linked errors, `--view volume` previews volumetric and mesh AO nodes in the 3D viewport, and `--view iterate` shows the embedded subgraph editor for `graph_iterate`. Primer tokens light/dark, Octicon SVGs only, no typed glyphs or emoji, key controls above the fold at 1440x900; new screenshots `assets/screenshots/script-{dark,light}.png`, `volume-{dark,light}.png` and `iterate-{dark,light}.png`.
- **Benchmark harness with peak memory (v2.2.0)** — `scripts/bench_v220.sh` (or `python3 scripts/bench_v220.py`) measures the sequential, 1-worker, 2-worker, TLS+secret and resume queue, pack verify, and 256 px renders of the two v2.2.0 example materials, reports wall time and peak RSS per run, writes `benchmarks/v220.json` and prints a table naming the VM and CPU count.
- **Multi-channel and export** — graphs write named base colour, roughness, metallic, height and normal channels; the Channels panel shows each with a thumbnail and source, and a missing normal is generated from height. Export a channel set as separate PNGs with `channels.json` or one packed `<name>_channels.zip`. Seven PBR maps (basecolour, height, normal, roughness, metallic, AO, ORM) at 64–4096 px, 8/16-bit PNG, EXR half/float, TIFF 8/16, OpenGL or DirectX normals, engine interchange targets `generic`, `unity`, `unreal`, `gltf`, `usd`, and one-click **Unity, Unreal and glTF presets** at 1024/2048/4096 that write sRGB base colour, the engine's normal convention and packed ORM (R=AO, G=roughness, B=metallic) plus `preset.json`. Evaluation at 2048 px and above uses memory-aware streaming (`evaluate_streaming`/`evaluate_auto`) and stays bit-identical to full evaluation.
- **Curve and path nodes (v1.8.0)** — `curve_gradient` samples an editable curve for gradients, `spline_warp` bends an image along a spline with strength and radius, and `shape_path` places shapes along a spline. Open **Curves** in the centre tab bar (or `--view curves`) for a pointer-editable curve editor with linear, ease, S-curve and invert presets, plus the curve and path parameters. Example material: `examples/materials/curve_paths.glaze`; node demos: `examples/nodes/curve_gradient.glaze`, `spline_warp.glaze`, `shape_path.glaze` and `tile_sampler.glaze`. See [docs/NODES.md](docs/NODES.md).
- **Tile sampler (v1.8.0)** — `tile_sampler` repeats an image with repeat counts up to 16, offsets, row stagger, per-tile variation, rotation and flipping, so patterns repeat and offset without leaving the graph.
- **Reusable presets (v1.8.0)** — save any material (graph, layers and animation) or a graph branch (the selected node with all upstream nodes) to a portable `glaze-preset` v1 `.glazepreset` file and apply it to another document from the editor **Presets** panel or `glaze reuse save|list|show|apply|export|import|remove`; six MCP tools. Bundled examples in `examples/presets/`. See [docs/REUSE.md](docs/REUSE.md).
- **2D map preview (v1.8.0)** — the centre 3D preview shows the seven exported maps (basecolor, height, normal, roughness, metallic, AO, ORM) in a 2D grid next to the 3D render, with a show/hide toggle and 1x1/2x2 tiling toggle.
- **3D preview** — a real wgpu-rasterised mesh preview (sphere, plane, cube) with a PBR shader: GGX specular, tangent-space normal mapping, roughness, metallic, AO, ACES tonemapping, a studio or outdoor procedural environment and a draggable light. It runs on a background worker thread so the editor does not stall as the graph changes; open it from the **3D preview** centre tab or `--view preview3d`.
- **Displacement and mesh export (v1.7.0)** — the height channel displaces the dense preview mesh with Strength, Midlevel and Mesh density controls. **Export OBJ** and **Export glTF** write the displaced mesh with its material and maps; the same is available from `glaze mesh` and MCP `glaze_export_mesh`. See [docs/EXPORT.md](docs/EXPORT.md).
- **Animated materials (v1.7.0)** — the **Timeline** tab keyframes numeric node parameters with linear, ease or hold interpolation, a loop range, play/pause and scrubbing; the 3D preview plays in real time. `glaze animate` renders a PNG sequence, an MP4 through ffmpeg and a looping GIF; MCP `glaze_animate`. See [docs/ANIMATION.md](docs/ANIMATION.md).
- **Built-in material library (v1.7.0)** — 26 finished editable materials across metals, wood, stone, fabric, terrain, glass, ceramic and organic, with descriptions, tags, search and category filters in the Library panel; `glaze library builtin` and MCP `glaze_library`.
- **Batch manifests (v1.7.0)** — `glaze batch run` accepts JSON or TOML manifests with per-entry `preset`, `channels`, `resolution`, folder expansion, parallel workers and a report; `examples/batch/jobs.toml` and MCP `glaze_batch`.
- **Edit** — native `glaze-app` window (wgpu + egui) styled with the GitHub Primer design system: Primer tokens (light and dark colour roles, type scale, 4px spacing, radii, control heights), Primer components across every panel, dialog and menu, and real `@primer/octicons` icons with no typed glyphs or emoji. The node canvas, 3D preview, Channels panel, inspector, live lit/tiled previews, export dialog, errors list, Layers (with the v1.9.0 **Flatten** action), Groups (with nested graph editing controls), Plugins, Packs (enable/disable and plugin specs), Library, Batch, Queue (job table, progress and summary), and Settings (with the v1.9.0 **Evaluation** Auto/CPU/GPU setting) views all follow the active palette. Appearance follows the system by default; light/dark can be chosen in Settings or with the toolbar toggle, and `glaze-app --theme light|dark|system` overrides it for one run. The Library panel has Octicon star ratings, favourites, pack export/import and a watch-folder toggle; the Batch panel has worker count, a live progress bar, resume and per-job log-folder controls. Real screenshots in both modes are in `examples/renders/`. See [docs/DESIGN.md](docs/DESIGN.md).
- **Library and packs** — scan presets, projects and saved groups; search and filter; render and cache real thumbnails; rate 0–5 stars and favourite entries; export entries or portable packs; import packs into another folder; watch a folder and rescan on change (`glaze library watch`). Source files are never modified. **Preset packs** (`glaze-pack` v1) install material, group and node presets under `<library>/packs/<id>/`: `glaze pack list|install|install-starter|export|remove|apply|insert|material`, MCP pack tools, a bundled starter pack, two more example packs under `examples/packs/` and an editor Packs panel that opens materials, inserts group presets into the current graph, saves the current graph as a pack and applies node presets to the selected node. Packs can carry a preview thumbnail. See [docs/PACKS.md](docs/PACKS.md).
- **Groups** — create, edit exposed ports/parameters, enter and leave nested group views level by level, and **flatten** a group instance (including nested groups) into plain nodes with byte-identical rendered maps (`glaze groups flatten`, MCP `glaze_flatten_group`, Groups panel Flatten button).
- **Batch and headless worker** — validate and run strict JSON job files with `--jobs N` parallel workers, `--resume` by job id, per-job log files (`--logs` / `--no-logs`), `--progress` lines and a deterministic `batch-report.json`; `glaze worker run` runs one job file headlessly with an atomic report at `--report`, a stable `--json` summary and farm exit codes (`0` all ok, `2` failed/cancelled, `1` usage/validation). It is not a queue server and claims no leasing or network protocol with per-file hashes. One job evaluates independent graph nodes on available CPU threads; `GLAZE_EVAL_THREADS=1` forces serial.
- **Migrate and integrate** — stable `.glaze` v4 spec with lossless v1/v2/v3 migration (`glaze migrate`), 30 top-level CLI commands and 64 MCP tools over stdio.

## Curated materials (26 presets, 7 families)

| Family | Presets |
|---|---|
| Metal | `brushed_steel`, `cast_iron`, `copper_patina`, `rusted_metal`, `painted_metal`, `engine_trim` |
| Stone | `brick_wall`, `cobblestone`, `worn_pavement`, `terrazzo_tiles`, `layered_stone_wall`, `terrain_material`, `sandstone`, `marble` |
| Wood | `wood_planks`, `laminated_floor`, `oak_parquet` |
| Fabric | `fabric_weave`, `burlap`, `velvet` |
| Ground | `concrete`, `asphalt`, `mossy_ground` |
| Paint | `enamel_paint` |
| Stylised | `deco_starburst`, `comic_ink` |

Every preset has real lit, tiled and graph renders plus a map set under [`examples/renders/`](examples/renders/), and appears in the library index tagged with its family. `glaze presets --write <dir>` writes all 26 `.glaze` files for editing.

## Quick commands

```sh
# Create, inspect, validate, draw the graph
glaze new --preset marble --out marble.glaze
glaze info marble.glaze && glaze validate marble.glaze
glaze graph marble.glaze --format png --output marble_graph.png

# Render maps and export for an engine
glaze render marble.glaze --out out/marble --size 1024 --preview-size 768
glaze export examples/materials/engine_trim.glaze --out out/trim --target gltf --format png16 --material

# v1.8.0: reusable presets, curve editor views and the curve_paths example
glaze reuse save examples/materials/curve_paths.glaze --node material --name "Curve Paths Tile" --out examples/presets/curve_paths_material.glazepreset
glaze reuse list
glaze reuse apply "Curve Paths Tile" examples/materials/enamel_paint.glaze --out out/reused.glaze
glaze reuse export "Tiled Ramp Branch" --out out/tiled_branch.glazepreset
glaze-app --open examples/materials/curve_paths.glaze --view curves      # curve editor panel
glaze-app --open examples/materials/curve_paths.glaze --view preview3d   # 2D map set beside 3D preview
glaze-app --open examples/materials/curve_paths.glaze --view presets     # Presets panel

# v1.7.0: displaced preview, mesh export, animation, built-in library and TOML batch
glaze preview3d examples/materials/brick_wall.glaze --out out/displaced.png --mesh plane --displacement 0.08 --density 64
glaze mesh examples/materials/engine_trim.glaze --out out/mesh --format both --displacement 0.08 --density 48
glaze animate examples/materials/animated_ceramic.glaze --out out/anim --format all
glaze library builtin --query steel
glaze batch run examples/batch/jobs.toml --jobs 2

# v1.6.0: channel set, 3D preview and one-click presets
glaze channels examples/materials/engine_trim.glaze --out out/trim_channels --packed
glaze preview3d examples/materials/engine_trim.glaze --out out/trim3d.png --mesh sphere --env studio
glaze preset examples/materials/engine_trim.glaze --preset unity --size 2048 --out out/trim_unity
glaze preset examples/materials/engine_trim.glaze --preset unreal --size 1024 --out out/trim_unreal
glaze preset examples/materials/engine_trim.glaze --preset gltf --size 1024 --out out/trim_gltf

# Layers and groups
glaze layer list examples/materials/painted_metal.glaze
glaze groups list examples/materials/terrain_material.glaze

# Plugins
glaze plugins example --out plugins/
glaze plugins validate plugins/plugin_checker_tile.json
glaze plugins install plugins/plugin_checker_tile.json

# Library: scan, rate, pack
glaze library scan examples/library
glaze library rate preset:marble --stars 5 --favourite
glaze library list --favourite --min-stars 4
glaze library thumbnails --size 128
glaze library pack-export preset:marble preset:brick_wall --out pack/
glaze library pack-import pack/ --into imported/
glaze library watch examples/library --interval-ms 2000   # rescan when .glaze files change

# Batch: validate, run, resume, logs, progress
glaze batch validate examples/batch/jobs.json
glaze batch run examples/batch/jobs.json --jobs 2 --progress --logs batch-logs
glaze batch run examples/batch/jobs.json --jobs 2 --resume --no-logs
glaze worker run examples/batch/jobs.json --jobs 2 --report out/farm-report.json --json

# v2.0.0: packs, nested group editing and the render queue

```bash
# Install, list, disable, enable and remove a cross-project pack
glaze packs install examples/packs/studio --library .glaze-library --json
glaze packs list --library .glaze-library
glaze packs disable studio --library .glaze-library
glaze packs enable studio --library .glaze-library
glaze packs remove studio --library .glaze-library

# Edit a group definition inside its nested graph
glaze groups rename examples/materials/terrain_material.glaze stone_base --name "Stone Base"
glaze groups expose examples/materials/terrain_material.glaze stone_base --node bricks --port gap --name extra_gap
glaze groups reorder examples/materials/terrain_material.glaze stone_base --name rows --index 2
glaze groups unexpose examples/materials/terrain_material.glaze stone_base --name extra_gap
glaze groups dissolve examples/materials/terrain_material.glaze stone_base --out flat.glaze

# Run, stop/resume and inspect a render queue
glaze queue run examples/queue/jobs.json --progress
glaze queue run examples/queue/jobs.json --resume
glaze queue run examples/queue/jobs.json --workers 2 --json
glaze queue worker --coordinator 127.0.0.1:47800 --id remote-1
glaze packs verify examples/packs/studio --json
glaze queue status examples/queue/jobs.json --json

# v2.2.0: iteration, shapes, pixel scripting, volumes and queue security
glaze-app --open examples/materials/v220_scripted_cells.glaze --view script
glaze-app --open examples/materials/v220_scripted_cells.glaze --view iterate
glaze-app --open examples/materials/v220_volumetric.glaze --view volume
glaze render examples/materials/v220_scripted_cells.glaze --out out/scripted --size 512
glaze render examples/materials/v220_volumetric.glaze --out out/volumetric --size 512
glaze queue cert --out out/queue-cert --host localhost
glaze queue run examples/queue/jobs.json --workers 2 --secret "$GLAZE_QUEUE_SECRET" --tls-cert out/queue-cert/cert.pem --tls-key out/queue-cert/key.pem --tls-ca out/queue-cert/cert.pem --json
glaze queue worker --coordinator 127.0.0.1:47800 --id remote-1 --secret "$GLAZE_QUEUE_SECRET" --tls-ca out/queue-cert/cert.pem

# v1.9.0: evaluation device and layer-stack flatten
glaze eval examples/materials/marble.glaze --size 1024 --device gpu --json
glaze layer flatten examples/materials/painted_metal.glaze --out painted_flat.glaze --json

# Packs and group flatten
glaze pack install-starter
glaze pack install examples/packs/metals
glaze pack list
glaze pack material starter/marble --out marble_pack.glaze
glaze pack export examples/materials/marble.glaze --out my_pack/ --thumbnail examples/renders/marble_tiled.png
glaze pack insert groups/stone_base your_graph.glaze --out your_graph_with_group.glaze
glaze groups flatten examples/materials/terrain_material.glaze --out terrain_flat.glaze --json

# Migrate old projects
glaze migrate examples/migrations/brick_wall_v1.glaze --out brick_v3.glaze --json

# Benchmarks (CPU evaluation; lit preview uses wgpu / llvmpipe here)
scripts/benchmark.sh           # writes benchmarks/latest.json
scripts/benchmark.sh --check   # CI regression gate against the committed baseline
scripts/benchmark.sh --4k      # writes benchmarks/4k.json
```

Run `glaze --help` or `glaze <command> --help` for all flags. Full CLI reference: [docs/CLI.md](docs/CLI.md).

## Documentation

Start at the [docs index](docs/README.md).

| Document | Contents |
|---|---|
| [User guide](docs/USER_GUIDE.md) | Install, concepts, authoring, editor appearance, export, library, batch, benchmarks and troubleshooting. |
| [Design standard](docs/DESIGN.md) | GitHub Primer token sources, components, Octicons pipeline, light/dark/system appearance and verification. |
| [Tutorials](docs/TUTORIALS.md) | Four step-by-step lessons: first material; layers and export; groups, plugins and library; migration and resumable batch. |
| [Format spec](docs/FORMAT.md) | Stable `.glaze` v4 schema, map/export manifests, versioning policy and compatibility guarantee. |
| [Migration guide](docs/MIGRATION.md) | v1/v2/v3/v4 differences, `glaze migrate`, fixtures and lossless proof. |
| [Node reference](docs/NODES.md) | Generated reference for all 122 built-in nodes and plugin-supplied nodes, with remaining Designer gaps. |
| [API reference](docs/API.md) | Rust crates, core functions, renderer and MCP server. |
| [CLI reference](docs/CLI.md) | Every top-level command and flag. |
| [Library](docs/LIBRARY.md) | Scanning, thumbnails, search, ratings, favourites and portable library packs. |
| [Preset packs](docs/PACKS.md) | `glaze-pack` v1 manifest, bundled starter pack, install/list/remove/apply, CLI/MCP and the editor Packs panel. |
| [Batch farm](docs/BATCH.md) | Job schema, validation, workers, resume, logs, progress, report and `glaze worker run`. |
| [Export interchange](docs/EXPORT.md) | Unity, Unreal, glTF, USD and generic layouts. |
| [Groups](docs/GROUPS.md) and [Plugins](docs/PLUGINS.md) | Saved subgraphs, nested views, flatten and declarative JSON plugins. |
| [Shape nodes and incremental evaluation](docs/EVALUATION.md) | Curve shape, Flood Fill, Flood Fill Random, tile offset, incremental cache and measured benchmark. |
| [Animated materials](docs/ANIMATION.md) and [built-in library](docs/LIBRARY.md) | Timeline keyframes, interpolation, playback, PNG/MP4/GIF output and the 26-material library. |
| [Progress](docs/PROGRESS.md) and [v2.2.0 release notes](docs/releases/v2.2.0.md) | Shipped v2.2.0 status, verification steps and open items; release notes with measured numbers. |
| [Reusable presets](docs/REUSE.md) | `glaze-preset` v1 format, `glaze reuse`, MCP tools and the editor Presets panel. |
| [MCP tools](docs/MCP.md) | Generated reference for the 64 MCP tools. |
| [Parity matrix](docs/PARITY.md) | Feature comparison from published docs only, plus a site-ready table. |
| [Benchmarks](docs/BENCHMARKS.md) and [Performance](docs/PERFORMANCE.md) | Public suite, committed baseline, CI gate, measured 4K target and limits. |
| [Roadmap](docs/ROADMAP.md) and [Changelog](docs/CHANGELOG.md) | Milestones through v2.2.0 and open follow-up items. |

## Release verification and measured numbers

The workspace suite covers the engine, CLI, MCP server and editor, with 122 built-in nodes and 82 MCP tools. Editor screenshots in light and dark mode were captured from the real `glaze-app` window under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner; v1.7.0 added `assets/screenshots/timeline-dark.png`, `timeline-light.png`, `material-library-dark.png`, `material-library-light.png`, `displaced-preview-dark.png` and `displaced-preview-light.png`; v1.8.0 adds `assets/screenshots/curve-editor-dark.png`, `curve-editor-light.png`, `map-set-preview-dark.png`, `map-set-preview-light.png`, `presets-dark.png` and `presets-light.png`; v2.1.0 adds `assets/screenshots/packs-verify-dark.png`, `packs-verify-light.png`, `queue-workers-dark.png` and `queue-workers-light.png`; v2.2.0 adds `assets/screenshots/script-{dark,light}.png`, `volume-{dark,light}.png` and `iterate-{dark,light}.png`. v2.3.0 adds `assets/screenshots/filters-{dark,light}.png`, `meshao-{dark,light}.png`, `export-presets-{dark,light}.png` and `queue-hardening-{dark,light}.png`. v2.5.0 adds `assets/screenshots/image-{dark,light}.png`, `channel-pack-{dark,light}.png` and `meshbake-{dark,light}.png` at 1440x900. v2.6.0 adds `assets/screenshots/plugins-packs-{dark,light}.png` and `image-relative-{dark,light}.png` at 1440x900. v2.3.0 benchmark on VM `goooxv2034` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, no hardware GPU, llvmpipe software Vulkan), release build, 3 runs per case: `mesh_ao_bake_64` median 115.341 ms (peak RSS 19.0 MB; 105 vertices, 128 triangles, 64 samples, 47,695 B); `mesh_ao_bake_256` 108.042 ms (19.0 MB, 47,643 B); `render_v230_filters` 256 px CPU all seven maps 85.995 ms (36.4 MB, 9 files, 391,851 B); `render_v230_mesh_bake` 150.505 ms (29.4 MB, 9 files, 311,903 B); `preset_unreal_mesh_256` 177.196 ms (22.8 MB, 3 maps + mesh, 9 files, 1,034,421 B); `preset_unity_mesh_256` 177.375 ms (22.7 MB, 4 maps + mesh, 10 files, 1,058,546 B); `preset_gltf_mesh_256` 198.553 ms (22.4 MB, 3 maps + mesh, 9 files, 1,034,826 B); `queue_priority_sequential` 90.116 ms (19.0 MB, 4 ok); `queue_drain_2_workers` 247.269 ms (28.8 MB, 4 ok, 2 workers stopped, 16/16 tiles, 5000 ms stale timeout). All numbers are wall-clock on this VM only; the first mesh AO run includes cold file cache and no speed claim is made. v2.2.0 benchmark on VM `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, no hardware GPU, llvmpipe software Vulkan), release build, 3 runs per case: queue sequential median 57.321 ms (peak RSS 18.9 MB), 1 worker 106.301 ms (19.0 MB), 2 workers 86.529 ms (18.9 MB), TLS+secret 2 workers 139.686 ms (18.9 MB), resume 3.335 ms, pack verify 4.749 ms; `v220_scripted_cells.glaze` 256 px CPU all seven maps median 188.551 ms (45.0 MB peak RSS), `v220_volumetric.glaze` median 331.183 ms (30.3 MB). Committed in [`benchmarks/v220.json`](benchmarks/v220.json); see [docs/BENCHMARKS.md](docs/BENCHMARKS.md).

v1.9.0 adds `assets/screenshots/settings-evaluation-dark.png`, `settings-evaluation-light.png`, `layers-flatten-dark.png` and `layers-flatten-light.png`. Committed benchmark results live in [`benchmarks/`](benchmarks/) and are explained in [docs/BENCHMARKS.md](docs/BENCHMARKS.md). Earlier numbers were measured on VM `358t8yl4um` (observed 4 vCPU Intel Xeon E-2386G, 7.8 GiB RAM, no GPU, wgpu adapter llvmpipe = **software rasteriser**) in the v1.1.0 release build and carried unchanged into v1.2.0/v1.3.0 (`glaze render --no-previews`, three runs per thread count; 4K is one run):

- `brick_wall` 1024 px CPU evaluation: 1,300–1,380 ms with 1 thread (median 1,310 ms), 920–1,060 ms with 4 threads (median 960 ms).
- `engine_trim` 1024 px CPU evaluation: 3,380–3,650 ms with 1 thread (median 3,640 ms), 1,860–1,930 ms with 4 threads (median 1,890 ms).
- `enamel_paint` 4096 px (6 nodes, mostly a serial chain): 28,810 ms CPU evaluation / 32,369 ms wall with 1 thread; 28,800 ms / 32,388 ms with 4 threads. `brick_wall` (21 nodes) at 4096 was killed by OOM on this 7.8 GiB VM in v1.0.0 and was not retried there.
- v1.3.0 streaming run on VM `kfmwklmh6q` (observed 4 vCPU AMD Ryzen 7 3800X, 15 GiB visible RAM, no GPU), release build, `glaze render examples/materials/brick_wall.glaze --out /tmp/bw4k --size 4096 --no-previews`: completed in **31.88 s CPU evaluation / 35,420 ms wall**, peak RSS **about 4.6 GiB** (polled `/proc/<pid>/status` `VmHWM` every 50 ms). Single run; not a head-to-head against full evaluation.
- v1.5.0 incremental evaluation on VM `m9cf4vpg13` (Intel Xeon E-2386G, 4 CPU threads, release build), fixed 50-node graph at 512 px, editing one uniform roughness value: median of 7 runs was **141.59 ms** for full evaluation against **27.35 ms** for the incremental pass (48 of 50 nodes reused, 2 recomputed), **5.18x** on this graph and VM. Reproduce with `scripts/bench_incremental.sh 512 7`; see [docs/EVALUATION.md](docs/EVALUATION.md). This is one graph on one VM, not a general claim.
- v1.6.0 3D preview and 4096 preset export (GitHub Actions Ubuntu runner `ip-10-0-139-54`, Intel Xeon 6975P-C, 4 logical CPUs, Linux 7.0.0-1021-aws x86_64, Mesa llvmpipe LLVM 22.1.2 software Vulkan): `engine_trim` sphere/studio 3D preview at 256 px maps and 768 px image, 3 runs: median **159.8 ms** total (75.1 ms evaluation + 80.9 ms wgpu render; first run 3.60 s includes adapter init). `engine_trim` Unity preset at 4096 px, 1 run: **56.96 s** total (55.63 s streaming evaluation + 1.33 s export), 4 files / 33,763,925 bytes. Committed in [`benchmarks/preview3d-v1.6.0.json`](benchmarks/preview3d-v1.6.0.json); method and limits in [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
- v1.8.0 measured numbers are recorded below and in [`benchmarks/v180.json`](benchmarks/v180.json). See [docs/BENCHMARKS.md](docs/BENCHMARKS.md) for the table and limits.
  - v1.8.0 (GitHub Actions Ubuntu runner `runnervmee2he`, AMD EPYC 7763, 4 logical CPUs, Linux-7.0.0-1024-azure-x86_64-with-glibc2.43, CPU only — no wgpu device), measured 2026-12-22T04:26:47Z in a release build: curve/path example material `examples/materials/curve_paths.glaze` (13 nodes: `curve_gradient`, `spline_warp`, `shape_path`, `tile_sampler`) at 512 px, 3 runs: 755.45 ms, 737.41 ms, 738.45 ms, **median 738.45 ms (0.7384 s)**. 2D exported map set at 256 px (seven maps, 9 files, 972,937 B), 3 runs: 0.2025 s, 0.2235 s, 0.2024 s wall, **median 0.2025 s**. Reusable preset save (`Curve Paths Tile`, 5,192 B), 3 runs: 0.0030 s, 0.0030 s, 0.0034 s, **median 0.0030 s**; apply (replace `enamel_paint.glaze`, 13 nodes, 15 connections), 3 runs: 0.0030 s, 0.0032 s, 0.0029 s, **median 0.0030 s**. Committed in `benchmarks/v180.json`; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md).
- v1.9.0 CPU against GPU on the same machine: `scripts/bench_v190.sh`, host `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, Linux 7.0.0-38-generic x86_64), wgpu adapter `llvmpipe (LLVM 17.0.6, 256 bits) (Vulkan, Cpu)` — a **software rasteriser**, no GPU hardware — measured 2026-12-22T05:29:48Z, release build, 2 runs per cell of `glaze eval --device cpu|gpu`. Medians in ms (CPU vs software GPU): `enamel_paint` 610.78 vs 1071.06 at 1024, 4032.92 vs 5475.42 at 2048; `marble` 635.31 vs 954.45, 3880.46 vs 5615.94; `velvet` 757.62 vs 1277.05, 4146.15 vs 5761.57; `animated_ceramic` 512.13 vs 915.56, 2564.07 vs 3901.89. The software GPU path is 1.36x to 1.79x slower than the CPU path on this host, so CPU stays the default; no hardware GPU speed is claimed. GPU vs CPU maps: max float difference 1.19e-7, max 8-bit difference 0/255 (tolerance 1e-5 and 1/255). Committed in [`benchmarks/v190.json`](benchmarks/v190.json).
- v2.5.0 on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, no hardware GPU, llvmpipe software Vulkan), release build, 3 runs for 1024 px rows and 2 runs for 2048 px rows, committed in `benchmarks/v250.json`: `image_eval_1024` median 287.392 ms (peak RSS 246.0 MB, eval 260.6 ms); `image_eval_2048` median 1,204.985 ms (699.5 MB, eval 1,119.7 ms); `channel_pack_render_1024` median 1,446.173 ms (442.0 MB, 16-bit RGBA PNG 4,327,642 B); `bake_mesh_1024` median 1,873.882 ms (570.4 MB, 43.45% coverage, 455,625 covered px, 23,720 dilated px, raster 636.9 ms, encode 119.1 ms); `bake_mesh_2048` median 10,471.025 ms (1,449.9 MB, 43.65% coverage, 1,830,609 covered px, 47,224 dilated px, raster 2,536.0 ms, encode 839.2 ms).
- No speed comparison with any other tool is made. Different runs on a shared VM vary; quote only these measured values as this release's numbers.

## Known limits (stated honestly)

- **No hardware GPU** was available. Lit previews, 3D previews and editor screenshots (including light and dark Primer captures) ran only under Xvfb on Linux with Mesa llvmpipe (software Vulkan). Hardware GPU behaviour and performance are not verified. The 3D preview evaluates at 256 px and renders at 420x420; lighting environments are procedural with no shadows, SSR or HDRI maps; packed channel ZIPs are stored; presets write PNG textures and `preset.json`, not engine material assets.
- **Primer UI limits:** the editor uses a native Rust/egui port of Primer tokens and the components it needs; Primer React is not embedded. Mona Sans is not bundled (platform UI fonts with egui fallbacks are used, so glyph shapes vary slightly by OS), and native OS file dialogs do not follow Primer colours.
- **macOS and Windows builds were not launched here.** They are built by CI and all binaries are **unsigned**. The Linux `.deb` is built and metadata-checked, not installed in this environment.
- **v1.7.0 measured numbers** — GitHub Actions Ubuntu runner `ip-10-0-130-65` (Intel(R) Xeon(R) 6975P-C, 4 logical CPUs, Linux-7.0.0-1021-aws-x86_64-with-glibc2.43, wgpu adapter `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware GPU), measured 2026-12-21T17:34:35Z in a release build. Displaced 3D preview (`examples/materials/brick_wall.glaze`, plane mesh, displacement 0.08, midlevel 0.5, density 64, 256 px maps to a 512 px PNG, studio environment), 3 runs: 3.3023 s, 0.1147 s, 0.1165 s; **median 0.1165 s** = 0.0436 s CPU evaluation + 0.0726 s wgpu render (the first run includes wgpu adapter/device initialisation). Reference 3D preview (`examples/materials/engine_trim.glaze`, sphere mesh, no displacement, 256 px maps to a 768 px PNG), 2 runs: 0.1622 s, 0.1618 s; median 0.1620 s. Animation, PNG frames only (`glaze animate`, 12 frames at 24 fps over 4.0 s, 384 px): **0.787 s total** = 0.2252 s evaluation + 0.5603 s render; 0.0656 s per frame; PNG sequence under frames/. Animation, PNG + MP4 + GIF (all 24 frames at 24 fps, 384 px, ffmpeg): **1.8098 s total** = 0.4450 s evaluation + 1.1330 s render; 0.0754 s per frame; MP4 12,955 B, GIF 309,363 B, 2 files. Displaced mesh export (`examples/materials/engine_trim.glaze`, sphere mesh, displacement 0.08, midlevel 0.5, density 48, 512 px maps, OBJ and glTF in one run): 0.3571 s; 4,753 vertices and 9,216 triangles per file; 7 files, 2,097,540 B. Batch (TOML, 4 materials, unity preset, 512 px, basecolor/normal/orm, 2 workers): 0.7932 s wall; 4/4 jobs ok, 0 failed; 4,603,306 B output. Committed in benchmarks/v170.json; one graph per measurement on one shared runner, wgpu rendering on llvmpipe (software Vulkan on the CPU).
- **v1.8.0 limits** — the curve editor edits the `curve` parameter of `curve_gradient` (and any node with an X/Y point-list `curve` parameter) as points with line segments; the spline resampling happens in the node evaluator and uses Catmull-Rom interpolation. A reusable preset can contain built-in nodes only (no group or plugin nodes), and a preset keeps no project name, resolution or preview settings. `glaze reuse` stores one flat folder of presets with no tags, search or remote registry; it is separate from preset packs.
- **v1.9.0 limits** — the GPU compute path covers 14 node types, four GPU-supported graphs (`enamel_paint`, `marble`, `velvet`, `animated_ceramic`) and up to 2048 px; layer stacks are always evaluated on the CPU (including inside `baked_material`), and `Auto` never selects a software adapter. No hardware GPU was available, so the measured GPU rows are software Vulkan (llvmpipe) and slower than the CPU path; hardware GPU speed and behaviour are not verified. A flattened project embeds the full stack JSON (limit 4,000,000 characters), so it is larger than the live stack, and there is no un-flatten command (the embedded stack can be read from the `stack` parameter); flattening clears animation tracks that pointed at replaced nodes.
- **Still open in v2.2.0** (see [docs/ROADMAP.md](docs/ROADMAP.md)): `.sbs`/`.sbsar` import; ambient occlusion for arbitrary imported 3D mesh files beyond the height-field mesh AO of `mesh_ao`; an optional licensed Mona Sans bundle; no hardware GPU verification; macOS/Windows builds are CI-built and unsigned. Queue limits: no priority, heartbeat reconnection, certificate rotation or revocation and no TLS client certificates; queue state and output files at rest are not encrypted, and plain-TCP mode (no TLS) sends everything including the shared secret in clear text. No hardware GPU was available: all v2.2.0 numbers come from the software Vulkan VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, llvmpipe on CPU); hardware GPU timing and behaviour remain unverified.
- **v2.5.0 limits** — bake writes the five standard PBR maps from the evaluated material; there is no cage, high-to-low projection or UV unwrap, and FBX / `.sbs` / `.sbsar` import stays unsupported. Queue files, state and job inputs/outputs at rest are not encrypted, and plain TCP sends the shared secret and auth token unencrypted; there is no certificate rotation/revocation, TLS client certificates or role-based authorization beyond the shared secret and auth token. No hardware GPU was available, so all measured bake timings are CPU timings on the named VM and no hardware-GPU claim is made. macOS and Windows archives are CI-built and unsigned, and real desktop dialogs and native macOS/Windows windows were not run here. The CI capture guard makes screenshot steps reliable and tested but does not remove the underlying intermittent Xvfb/llvmpipe crash.
- **Format v4** is the current format under the compatibility guarantee in [docs/FORMAT.md](docs/FORMAT.md); v1, v2 and v3 are read losslessly and never written.

## Repository layout

- `crates/` — `glaze-core`, `glaze-render`, `glaze-cli`, `glaze-mcp`, `glaze-app`.
- `examples/materials/` — 26 preset `.glaze` projects plus the v1.8.0 `curve_paths.glaze` example; `examples/presets/` — three reusable `.glazepreset` examples; `examples/library/` — 4 generated sample projects; `examples/batch/jobs.json` and `jobs.toml`; `examples/materials/animated_ceramic.glaze`; `packs/material-library/` — the built-in 26-material library; `assets/screenshots/` — v1.7.0-v2.2.0 dark/light screenshots; `examples/packs/studio/` and `examples/queue/jobs.json` — v2.0.0 cross-project pack and queue examples; `examples/migrations/` — v1/v2/v3 fixtures; `examples/renders/` — real lit/tiled/graph renders, node demos, map sets, library renders and editor screenshots in light and dark mode (including the v1.6.0 3D preview and Channels captures, the v1.8.0 curve editor, map set and presets captures, and the `curve_paths` renders).
- `plugins/` — example declarative plugin; `benchmarks/` — committed baseline, latest run and 4K result; `scripts/` — showcase, docs, library and benchmark helpers; `docs/` — documentation set.
- `.github/workflows/` — `ci.yml`, `release.yml` and `showcase.yml` (upload-only showcase).

## License

See [LICENSE](LICENSE). Built by Cudic.
- **Image input node (v2.5.0)** — new `image` node loads PNG (8/16-bit), TIFF (8/16-bit) and EXR (half/float) files from disk with `color_space=srgb|linear`, `wrap=tile|clamp`, `color`/`gray`/`alpha` outputs, clear errors for missing files and a neutral placeholder for an empty path. Built-in node count is 122 (new `image` and `channel_split`). The Image panel (`--view image`) previews the file and edits the parameters; MCP `glaze_set_image_path` sets or clears the path. Example: `examples/materials/v250_image_input.glaze` with `examples/textures/v250_pattern.png`.
- **Channel pack (v2.5.0)** — saved top-level `channel_pack` in `.glaze` format v5: up to four sources (canonical maps or `node:port` graph outputs) into R/G/B/A, per-channel invert, 8 or 16 bits. Enabled packs render during evaluation, show in the Channel Pack panel (`--view channel-pack`) and export through every existing export target as the `packed` map. CLI `glaze channel-pack`; MCP `glaze_render_channel_pack` and `glaze_set_channel_pack`. Example: `examples/materials/v250_channel_pack.glaze`.
- **Bake to mesh UVs (v2.5.0)** — `glaze_core::mesh_uv_bake` rasterises an OBJ mesh UV layout and bakes `basecolor`, `normal`, `roughness`, `metalness` and `ao` with padding, UV island dilation, per-face tangent normals and measured coverage in `mesh-bake.json`; an optional low-poly cage OBJ adds simple high-to-low projection with a ray offset. CLI `glaze bake-mesh`, MCP `glaze_bake_mesh_uv` and the Bake to Mesh panel (`--view meshbake`) with coverage report. FBX is not supported.
- **Import wiring (v2.5.0)** — `glaze import` resolves recorded texture references into `image` nodes (and unpacks ORM through `channel_split`), so an imported material validates and evaluates instead of being an inert starter graph.
- **Format v5 and migration (v2.5.0)** — `CURRENT_VERSION = 5`; v1-v4 files load losslessly and save as v5 (still v5 in v2.6.0; no new serialized fields).
- **Layer stack flatten proof (v2.6.0)** — `glaze layer flatten`, MCP `glaze_flatten_layers` and the editor Layers panel Flatten action bake a live stack into one `baked_material` node; tests and the benchmark compare rendered maps and exported PNG files byte for byte before and after flatten.
- **Portable image node paths and decode cache (v2.6.0)** — relative image paths resolve against the project file first with a working-directory fallback, save keeps paths relative (absolute paths inside the project folder are rewritten losslessly and paths outside stay absolute), one decode cache is shared by every image node per evaluation run (`glaze eval --json` reports `image_decodes` and `image_cache_hits`), and a missing file fails with an error naming the node, raw path and resolved path. Example: `examples/materials/v260_image_relative.glaze`.
