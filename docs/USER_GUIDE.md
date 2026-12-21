# Glaze user guide

Glaze is a procedural PBR material studio. You build a tileable material as a node graph in a `.glaze` project, validate it, render seamless maps, inspect lit previews, manage a local material library and run batch exports. It comes as a CLI (`glaze`), an MCP server (`glaze-mcp` / `glaze mcp`) and a native editor (`glaze-app`).

## 1. Install

Release archives on the Releases page contain `glaze`, `glaze-mcp`, `glaze-app`, docs, examples, plugins and (Linux) a `.deb` package.

| Platform | Archive | Notes |
|---|---|---|
| Linux x86_64 | `glaze-v1.3.0-linux-x86_64.tar.gz` | Extract and run `./glaze`. Contains `glaze_1.3.0_amd64.deb` for `sudo apt install ./glaze_1.3.0_amd64.deb` (package build checked, install not tested in CI). Needs glibc 2.35+ for CLI/MCP and 2.39+ for the editor; wgpu software Vulkan (`mesa-vulkan-drivers`, `libvulkan1`) for lit previews. |
| macOS arm64 | `glaze-v1.3.0-macos-arm64.tar.gz` | Built in CI, not launched on macOS here. Unsigned. |
| Windows x86_64 | `glaze-v1.3.0-windows-x86_64.zip` | Built in CI with the static C runtime (`+crt-static`), not launched on Windows here. No installer; unzip and run. Unsigned. |

From source: install a stable Rust toolchain, then `cargo build --release -p glaze-cli -p glaze-mcp -p glaze-app` (or `cargo test --workspace --locked`). There is no server and no account; everything runs locally.

## 2. Core concepts

- **Project (`.glaze`)** — UTF-8 JSON at format version 3. Contains nodes, typed connections, an optional layer stack and optional saved groups. See [FORMAT.md](FORMAT.md).
- **Node graph** — sources (generators, noise, gradients) feed masks, filters, blend and post nodes ending in `material` or `pbr_*` output markers. Ports are `gray` or `color`; gray may feed color, color may not feed gray.
- **Layer stack** — each layer references its own `material` node and blends over the base material with a mode, opacity and optional mask.
- **Groups** — reusable subgraphs with exposed ports and parameters. See [GROUPS.md](GROUPS.md).
- **Plugins** — declarative JSON node specs in a plugins folder. No native code is loaded. See [PLUGINS.md](PLUGINS.md).
- **Maps** — basecolour, height, normal, roughness, metallic, AO and ORM; 8- or 16-bit; OpenGL or DirectX normals. See [EXPORT.md](EXPORT.md).

## 3. First material

```sh
glaze presets                                  # list 26 built-in presets
glaze presets --write my-presets               # write them as editable .glaze files
glaze new --preset marble --out marble.glaze   # start from a preset
glaze info marble.glaze                        # metadata, validation status
glaze validate marble.glaze                    # strict check, every problem listed
glaze render marble.glaze --out out/marble --size 1024 --preview-size 768
```

`render` writes the seven maps, `manifest.json`, `preview_tiled.png` and `preview_lit.png` (lit preview uses wgpu; software Vulkan works headlessly). Use `--no-previews` to skip the lit preview, `--bit-depth 16` for data maps, `--normal directx` for DirectX normals. `glaze tile-check <file>` checks seamless edges.

Built-in presets cover seven families: metal, stone, wood, fabric, ground, paint and stylised. Every preset has real lit/tiled/graph renders in `examples/renders/` and a library entry tagged with its family.

## 4. Authoring

```sh
glaze nodes                                    # browse/search the node library
glaze nodes --markdown                         # full generated node reference
glaze graph marble.glaze --format png --output graph.png
glaze layer list marble.glaze
glaze layer add marble.glaze --material paint_material --mode overlay
glaze groups list marble.glaze
glaze plugins list
```

The editor `glaze-app` offers a node canvas, inspector, live lit/tiled previews, export dialog, Layers, Groups, Plugins, Library and Batch panels. Headless environments can run it under Xvfb with Mesa llvmpipe; the editor is not verified on hardware GPUs or on macOS/Windows here.

### Editor appearance and the Primer UI

The editor uses the GitHub Primer design system in native Rust/egui (see [DESIGN.md](DESIGN.md) for tokens, components, Octicons and verification). Appearance has three modes:

- **System** (default) follows the operating system light/dark setting.
- **Light** and **Dark** override the system and are saved to `glaze/settings.json` (`GLAZE_SETTINGS_PATH` overrides the path).

Open **Settings** with the gear icon in the toolbar (or `glaze-app --view settings`) to pick System, Light or Dark and see the resolved theme and palette swatches. The sun/moon icon in the toolbar toggles between light and dark quickly. `glaze-app --theme system|light|dark` overrides the mode for one run without saving it. Every icon is a real Octicon from `@primer/octicons`; there are no typed icon glyphs or emoji.

Step-by-step lessons: [TUTORIALS.md](TUTORIALS.md).

## 5. Export for engines

```sh
glaze export examples/materials/engine_trim.glaze --out out/trim --target gltf --format png16 --material
glaze export marble.glaze --out out/unity --target unity --format png8
glaze export marble.glaze --out out/unreal --target unreal --format png16
```

Targets: `generic`, `unity`, `unreal`, `gltf`, `usd`. Formats: `png8`, `png16`, `exr-half`, `exr-float`, `tiff8`, `tiff16`. Full naming, packing and colour-space rules are in [EXPORT.md](EXPORT.md). Glaze does not open Unity, Unreal or USD tools; exported files are checked by tests and parsers only.

## 6. Library, ratings and packs

```sh
glaze library scan examples/library                           # index presets, projects, groups
glaze library list --query brick --json
glaze library rate preset:marble --stars 5 --favourite
glaze library list --favourite --min-stars 4
glaze library thumbnails --size 128
glaze library pack-export preset:brick_wall preset:marble --out pack/
glaze library pack-import pack/ --into imported-materials/
glaze library watch examples/library --interval-ms 2000
```

The library cache (default `.glaze-library/`, or `GLAZE_LIBRARY_DIR` / `--library`) stores the index, thumbnails and `ratings.json`; source `.glaze` files are never modified. Packs contain a `pack.json`, `.glaze` projects and cached thumbnails and are portable between projects. In the editor Library panel, star buttons (1–5, Clear), Add favourite, Favourites only and Min stars set and filter ratings; Add to pack / Export pack... and Import pack... manage packs; the Watch folder toggle rescans when `.glaze` files change. `glaze library watch` does the same polling from the CLI. See [LIBRARY.md](LIBRARY.md).

### Preset packs and nested groups in the editor

- **Packs tab** (`glaze-app --view packs`): shows the library folder, **Install starter pack**, **Install folder...**, **Save graph...**, Refresh and one card per installed pack. Material presets have an **Open** button that loads the material as the current project; group presets have an **Insert** button that adds the saved group and its exposed parameters to the current graph as a group instance (one undo step); node presets have an **Apply** button that is enabled when the selected node has the matching node type and writes the preset parameters with one undo step. **Remove** deletes the pack folder. The starter pack includes a group preset with a preview thumbnail, and extra packs live in `examples/packs/metals` and `examples/packs/groups`. See [PACKS.md](PACKS.md) and `docs/PACKS.md`.
- **Nested groups and flatten**: open a group from the Groups panel or by double-clicking it; inside that view, double-click a nested group instance to go one level deeper. The breadcrumb/back action leaves one level at a time. **Flatten** in the Groups panel bakes an instance (nested groups included) into plain nodes and keeps the rendered maps identical; the CLI equivalent is `glaze groups flatten`.

### Shape nodes, autosave and history in the editor

- **Curve shape, Flood Fill, Flood Fill Random and Tile Generator** are in the generator palette. Select a `shape_curve` node and drag the control points in the **Bezier viewport** in the inspector to edit its shapes; the threshold cuts the summed shapes. Flood Fill takes a color input and fills regions from seed points; Flood Fill Random adds jittered seeds and colour variation. Tile Generator has `offset_variation` beside rotation and scale variation.
- **Autosave and recovery.** While unsaved changes exist, Glaze writes `recovery.glaze` about every 1.5 seconds. If the app closes unexpectedly, the next launch opens the **History** panel with a warning notice and **Recover graph** / **Discard recovery** buttons. A normal save clears the recovery file.
- **Recent graphs and history depth.** The History panel (sync icon in the toolbar, or `--view history`) lists the last 12 opened or saved graphs and shows undo/redo counts with Undo and Redo buttons. The status bar shows `History: N undo / M redo` and `Preview cache: cached/total nodes`. History covers node, connection, parameter, layer and group edits (200 steps); it is not saved between sessions.
- **Incremental previews.** The live preview reuses cached node outputs, so editing one branch does not recompute unrelated branches. Preview textures are cached by project key, so panning or zooming does not evaluate. See [EVALUATION.md](EVALUATION.md) for the API and measured benchmark.

## 7. Batch farm

```sh
glaze batch validate examples/batch/jobs.json
glaze batch run examples/batch/jobs.json --jobs 2 --progress --logs batch-logs
glaze batch run examples/batch/jobs.json --jobs 2 --resume --no-logs
```

Each job has a stable `id`; `--resume` reuses an `ok` job from `batch-report.json` when its output files still exist with the same sizes. Per-job logs go to `<job file dir>/batch-logs/` by default or `--logs <dir>` (`--no-logs` disables). `--progress` prints `[start i/n]` and `[done i/n]` lines. `batch-report.json` records status, timings, byte sizes and per-file hashes. A single job (`--jobs 1`) evaluates independent graph nodes on available CPU threads (`GLAZE_EVAL_THREADS=N`, `1` forces serial); with `--jobs N` above 1 each job uses one thread. The editor Batch panel uses its Workers value, shows per-job statuses and a live progress bar, and exposes `Resume finished jobs`, `Write per-job logs` and a Log folder field (empty = `batch-logs/` next to the job file). Outputs at 2048 px and above use memory-aware streaming evaluation automatically (`GLAZE_EVAL_STREAMING=1` forces it, `0` disables). See [BATCH.md](BATCH.md).

## 8. Format migration

```sh
glaze migrate examples/migrations/brick_wall_v1.glaze --out upgraded.glaze --json
```

v1 and v2 files load losslessly and upgrade to v3 on save. See [MIGRATION.md](MIGRATION.md) and the guarantee in [FORMAT.md](FORMAT.md).

## 9. Performance and benchmarks

```sh
scripts/benchmark.sh           # writes benchmarks/latest.json
scripts/benchmark.sh --check   # CI regression gate against benchmarks/baseline.json
scripts/benchmark.sh --4k      # writes benchmarks/4k.json
```

Measured numbers, the benchmark VM name and hardware/software labels are in [BENCHMARKS.md](BENCHMARKS.md) and [PERFORMANCE.md](PERFORMANCE.md). Glaze has no comparison numbers against other tools.

## 10. Scripting and MCP

`glaze mcp` serves 42 tools over stdio; `glaze mcp-docs` prints the reference in [MCP.md](MCP.md). Packs have seven MCP tools (`glaze_list_packs`, `glaze_install_pack`, `glaze_export_pack`, `glaze_remove_pack`, `glaze_apply_node_preset`, `glaze_insert_group_preset`, `glaze_pack_material`) and flattening has `glaze_flatten_group`. Rust library entry points are in [API.md](API.md).

For a headless or remote machine, `glaze worker run <jobs.json> --report <path> --json` runs one job file and writes the stable atomic report; exit `0` means every job is ok, `2` means failed/cancelled jobs, `1` means usage or validation errors. It does not provide a queue or leasing. See [BATCH.md](BATCH.md).

## 11. Troubleshooting

- `E_RENDER: no wgpu adapter found` — lit previews need Vulkan (Linux), DX12 (Windows) or Metal (macOS). Install `libvulkan1` and `mesa-vulkan-drivers` on Linux; CPU evaluation, `render --no-previews` maps and exports still work.
- `E_VERSION` — the project is newer than the running Glaze build; upgrade Glaze.
- Batch leaves `ok` jobs skipped — that is `--resume` or the editor **Resume finished jobs** checkbox (off by default); delete `batch-report.json` to force reruns.
- Plugin node unknown — install the plugin spec with `glaze plugins install <file>` or point `GLAZE_PLUGINS_DIR` at the folder.
- Editor on headless Linux — run under `xvfb-run -a` and set `XDG_RUNTIME_DIR` to a writable directory.

## 12. Known limits in v1.5.0

- No hardware GPU was available on the build VM. Lit previews and editor screenshots (including the light and dark Primer captures) were run with Mesa llvmpipe (software Vulkan); no hardware GPU performance or correctness claim is made.
- macOS and Windows builds are built by CI but not launched on those systems. All release binaries are unsigned.
- The Primer UI is a native port of Primer tokens and the components the editor uses; Primer React is not embedded. Mona Sans is not bundled (the Primer system font stack with egui fallbacks is used, so glyph shapes vary slightly by OS), and native OS file dialogs do not follow Primer colours. See [DESIGN.md](DESIGN.md).
- Parallel evaluation helps independent graph branches. A serial chain (for example `enamel_paint` at 4K) and layer blending stay serial; an optional GPU compute path with CPU fallback is still open. See the "After v1.3.0" list in [ROADMAP.md](ROADMAP.md).
- `glaze worker run` is a single job-file worker with an atomic report and stable exit codes; it has no queue server, leasing, heartbeat or network protocol. Packs hold material projects and node presets only, with no remote registry or plugin specs. Flattening a layer stack into one material and free-form editing inside group definitions remain open.
- Streaming evaluation still keeps the seven final maps at full resolution. A measured 4K `brick_wall` run with streaming completed on VM `kfmwklmh6q` (15 GiB visible RAM) in 31.88 s evaluation with peak RSS about 4.6 GiB; see [PERFORMANCE.md](PERFORMANCE.md). Older whole-graph numbers use the six-node `enamel_paint` preset (see [BENCHMARKS.md](BENCHMARKS.md)).
- Export interchange targets are validated by tests and parsers, not inside Unity, Unreal Engine or USD tools.

## v1.5.0 limits

- The incremental cache is in-process, whole-output, bounded at 2048 entries and not used by the streaming evaluator at 2048 px and above. The measured 5.18x speedup is one uniform-value edit on a 50-node graph at 512 px on VM `m9cf4vpg13`; other edit shapes gain less.
- Shape curves do not wrap across tile edges automatically; crossing shapes need anchor points on both edges.
- Undo history is a 200-step snapshot stack and is not saved between sessions. The recovery file overwrites the previous autosave; it is not a version history.
- No hardware GPU was available; editor panels were captured under Xvfb with llvmpipe. macOS and Windows binaries are CI-built and unsigned.
