# Glaze

**Glaze is a procedural PBR material studio.** You author tileable materials as a node graph in a plain, versioned `.glaze` file. Generators, noise, filters, masks and colour nodes feed PBR output nodes; Glaze validates the graph, evaluates it deterministically to a full map set (base colour, height, normal, roughness, metallic, ambient occlusion, packed ORM), checks that every map tiles seamlessly, and renders a lit PBR preview with wgpu.

It is a native Rust application for Linux, macOS and Windows. There is no web wrapper and no Python. The same engine ships in three front ends:

- **`glaze`** — the command line tool for authoring, validating, editing layer stacks, rendering, batch jobs and benchmarks.
- **`glaze mcp`** — a built-in Model Context Protocol server (stdio, JSON-RPC 2.0) with 34 tools, so an AI assistant can build, layer, group, extend, search the library, render and export materials directly.
- **`glaze-app`** — the native interactive editor window (egui on the wgpu renderer): node canvas with group nodes and nested group view, Groups, Plugins, Library and Batch panels, layers panel with blend preview, parameter inspector, live lit and 2x2 tiled previews, export interchange panel, file dialogs and an error list linked to nodes and ports.

Glaze v0.7.0 is the library browser and batch farm release. It adds a **material library** that scans built-in presets, project folders recursively and saved groups, caches real rendered thumbnails under `.glaze-library/`, supports search and filters, and has a responsive editor Library panel plus CLI and MCP tools. It also adds a **batch farm** with strict job files, validation, parallel `--jobs N` export workers, per-job timings, output sizes and hashes, `batch-report.json`, and an editor Batch panel with Start/Stop and partial reports on stop. It keeps all fourteen presets, groups, declarative plugins, the editor, and v0.5/v0.6 output stability. Read [Limits](#limits), [docs/LIBRARY.md](docs/LIBRARY.md), [docs/BATCH.md](docs/BATCH.md), [docs/GROUPS.md](docs/GROUPS.md), [docs/PLUGINS.md](docs/PLUGINS.md) and [docs/EXPORT.md](docs/EXPORT.md) before you rely on it.

## Showcase

All renders below are built from the fourteen shipped presets, the node demo projects and the editor by `scripts/build-showcase.sh`. They were rendered on the benchmark VM with Mesa llvmpipe (software Vulkan); no hardware GPU was used. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

| Brick Wall | Wood Planks | Rusted Metal |
|---|---|---|
| ![Brick Wall lit preview](examples/renders/brick_wall_lit.png) | ![Wood Planks lit preview](examples/renders/wood_planks_lit.png) | ![Rusted Metal lit preview](examples/renders/rusted_metal_lit.png) |

| Concrete | Fabric Weave | Cobblestone |
|---|---|---|
| ![Concrete lit preview](examples/renders/concrete_lit.png) | ![Fabric Weave lit preview](examples/renders/fabric_weave_lit.png) | ![Cobblestone lit preview](examples/renders/cobblestone_lit.png) |

| Worn Pavement | Terrazzo Tiles | Deco Starburst |
|---|---|---|
| ![Worn Pavement lit preview](examples/renders/worn_pavement_lit.png) | ![Terrazzo Tiles lit preview](examples/renders/terrazzo_tiles_lit.png) | ![Deco Starburst lit preview](examples/renders/deco_starburst_lit.png) |

| Painted Metal (2 layers) | Layered Stone Wall (height blend) | Laminated Floor (2 layers) |
|---|---|---|
| ![Painted Metal lit preview](examples/renders/painted_metal_lit.png) | ![Layered Stone Wall lit preview](examples/renders/layered_stone_wall_lit.png) | ![Laminated Floor lit preview](examples/renders/laminated_floor_lit.png) |

| Engine Trim (export preset) | Terrain Material (group used twice) | |
|---|---|---|
| ![Engine Trim lit preview](examples/renders/engine_trim_lit.png) | ![Terrain Material lit preview](examples/renders/terrain_material_lit.png) | |

Each preset has a map set, a 2×2 tiled preview and a node graph drawing in `examples/renders/`:

- `examples/renders/<preset>_lit.png` — lit PBR preview (768×768, wgpu shader, 2×2 tiled maps)
- `examples/renders/<preset>_tiled.png` — 2×2 tiled base colour (1024×1024)
- `examples/renders/<preset>_graph.png` — node graph illustration
- `examples/renders/<preset>/` — the full 512×512 map set, manifest and previews
- `examples/renders/node_<id>.png` — 2×2 tiled preview of the demo project for each of the 27 nodes in `examples/nodes/` (19 from v0.3.0 plus 8 v0.4.0 post nodes)

![Painted Metal 2x2 tiled base colour](examples/renders/painted_metal_tiled.png)

![Layered Stone Wall node graph](examples/renders/layered_stone_wall_graph.png)

### Editor screenshots

These are real frames captured by the `glaze-app` window under Xvfb with Mesa llvmpipe (software Vulkan on Linux; no hardware GPU and no real macOS or Windows run). They are rebuilt by `scripts/build-showcase.sh` and the showcase workflow.

| Editor open | Node edit |
|---|---|
| ![Editor open with Brick Wall](examples/renders/editor-open.png) | ![Editor with an edited node](examples/renders/editor-node-edit.png) |

| Export interchange panel (Brick Wall) | Export interchange panel (Engine Trim) |
|---|---|
| ![Export interchange panel on Brick Wall](examples/renders/editor-export.png) | ![Export interchange panel on Engine Trim](examples/renders/editor-export-panel.png) |

| Error list linked to a node and port | Masks in the editor |
|---|---|
| ![Editor error list](examples/renders/editor-errors.png) | ![Editor with mask nodes](examples/renders/editor-masks.png) |

| Scatter and tiles in the editor | Layers panel and blend preview |
|---|---|
| ![Editor with tile and scatter nodes](examples/renders/editor-scatter.png) | ![Editor layers panel on Painted Metal](examples/renders/editor-layers.png) |

| Post node in the inspector | Groups panel |
|---|---|
| ![Editor post node on Painted Metal](examples/renders/editor-post.png) | ![Editor Groups panel](examples/renders/editor-groups.png) |

| Plugins panel | Library panel |
|---|---|
| ![Editor Plugins panel](examples/renders/editor-plugins.png) | ![Editor Library panel with real rendered thumbnails](examples/renders/editor-library.png) |

| Batch panel with queue and report | Library example renders |
|---|---|
| ![Editor Batch panel](examples/renders/editor-batch.png) | ![Library example brick render](examples/renders/library/brick_sample.png) |

The generated library example materials are in `examples/library/`; real rendered previews of those four projects are in `examples/renders/library/`.

## Install

Prebuilt archives are attached to the [GitHub release](https://github.com/opencodepers/glaze/releases):

| Platform | Archive |
|---|---|
| Linux x86_64 | `glaze-v0.7.0-linux-x86_64.tar.gz` |
| macOS arm64 | `glaze-v0.7.0-macos-arm64.tar.gz` |
| Windows x86_64 | `glaze-v0.7.0-windows-x86_64.zip` |

Each archive contains `glaze`, `glaze-mcp` and `glaze-app` (`.exe` on Windows), the fourteen example `.glaze` materials, the README, the docs and the MIT licence. Verify with `sha256sum -c <asset>.sha256` or `SHA256SUMS.txt`.

The Linux `glaze` and `glaze-mcp` binaries are built on Ubuntu 24.04 but need only glibc 2.35 or newer at runtime (highest symbol version `GLIBC_2.35`, checked with `objdump -T` on the published binaries). The published `glaze-app` Linux binary links glibc symbols up to `GLIBC_2.39` and needs glibc 2.39 as published (for example Ubuntu 24.04). Release binaries are unsigned.

From source (Rust stable, tested with rustc 1.100.1):

```bash
git clone https://github.com/opencodepers/glaze
cd glaze
cargo build --release --workspace
# binaries: target/release/glaze, target/release/glaze-mcp and target/release/glaze-app
```

Lit previews and the editor window need a working wgpu backend (Vulkan, Metal or DX12) and a display. Map evaluation, layer blending, export, tiling checks and tiled previews are CPU only.

## Quickstart

```bash
# Explore the fourteen built-in materials
glaze presets
glaze presets --write my_materials

# Create a new project from a preset or the starter graph
glaze new demo.glaze --preset painted_metal
glaze validate demo.glaze
glaze info demo.glaze

# Browse the built-in node library plus installed plugin nodes (74 built-in types)
glaze nodes
glaze nodes tonemap --full
glaze nodes plugin_checker_tile --full
glaze nodes --category post
glaze nodes --category mask

# Declarative plugins (no native code; plugins/ or GLAZE_PLUGINS_DIR)
glaze plugins list
glaze plugins validate plugins/plugin_checker_tile.json
glaze plugins example --out my_plugins
glaze plugins install my_plugins/plugin_checker_tile.json
glaze plugins remove cudic_checker_tile

# Node groups: list, create from a selection, expand
glaze groups list examples/materials/terrain_material.glaze
glaze groups create examples/materials/brick_wall.glaze --select brick_raw,bricks --name "Brick Shape" --out out/brick_grouped.glaze
glaze groups expand out/brick_grouped.glaze --out out/brick_flat.glaze

# Edit a material layer stack from the CLI
glaze layer list demo.glaze
glaze layer add demo.glaze dust --name "Dust" --mode overlay --opacity 0.4 --mask paint_mask.out
glaze layer set demo.glaze dust --mask none --muted true
glaze layer reorder demo.glaze dust 0
glaze layer remove demo.glaze dust
glaze validate demo.glaze

# Check seamless tiling of all maps
glaze tile-check demo.glaze --size 512

# Render the legacy full map set, manifest, 2x2 tiled preview and lit preview
glaze render demo.glaze --out out/painted --size 1024 --bit-depth 16 --normal opengl

# Interchange export: engine targets, 16-bit PNG / EXR / TIFF and material files
glaze export examples/materials/engine_trim.glaze --out out/engine_unity --target unity --format png8 --size 512
glaze export examples/materials/engine_trim.glaze --out out/engine_gltf --target gltf --format png16 --material
glaze export examples/materials/engine_trim.glaze --out out/engine_exr --format exr-float --color-space linear
glaze import out/engine_gltf/Engine_Trim.gltf --out out/engine_starter.glaze

# Quick previews
glaze preview demo.glaze --out out/painted_lit.png --mode lit --preview-size 768
glaze preview demo.glaze --out out/painted_height_tiled.png --mode tiled --map height --size 512

# Draw the graph
glaze graph demo.glaze --format png --output out/graph.png
glaze graph demo.glaze --format mermaid

# Library: scan, list/search, generate real thumbnails and export an entry
glaze library scan examples/library
glaze library list --query brick
glaze library list --category group
glaze library thumbnails --size 128
glaze library export preset:brick_wall --out out/library

# Batch farm: validate and run a job file with parallel workers
glaze batch validate examples/batch/jobs.json
glaze batch run examples/batch/jobs.json --jobs 2

# Open the native interactive editor
glaze-app
glaze-app --open examples/materials/painted_metal.glaze
glaze-app --preset painted_metal --view layers
glaze-app --preset terrain_material --view groups
glaze-app --view plugins
glaze-app --preset brick_wall --view library
glaze-app --preset brick_wall --view batch
```

In the editor: pan by dragging empty canvas or the middle mouse button, zoom with the scroll wheel, drag nodes to place them, drag from an output port to an input port to connect, drag a connected input to re-route, right-click an input to disconnect, add nodes from the palette, edit parameters in the inspector, watch the live lit and 2x2 tiled previews refresh, undo/redo with Ctrl+Z / Ctrl+Shift+Z, save with Ctrl+S, and open the Export interchange panel with Export... (or Ctrl+E). The **Groups** panel lets you select nodes, create a named group from the selection, edit exposed ports, open a group node into a nested view, and ungroup; group nodes draw as a single node with their exposed ports on the canvas. The **Plugins** panel lists installed plugins and nodes, shows validation errors from bad spec files, and reloads the plugins folder. The **Library** panel shows a searchable, filterable grid of real rendered thumbnails and can open a project, start from a preset or insert a saved group into the open graph; scanning and thumbnail rendering run in a background worker so the canvas stays responsive. The **Batch** panel loads a job file, shows the queue with status, starts and stops the batch run in a background worker, and shows the finished or partial `batch-report.json`. The **Layers** panel on the left lists the layer stack and lets you add a layer, select one (the canvas selects its material node), rename it, change blend mode, opacity and mask, toggle mute (`M`) and solo (`S`), reorder it with `^`/`v`, delete it, and choose a blend preview scope (composite, base only, or base plus the first N layers). The error list at the bottom links each validation or evaluation error to its node and port with a Locate button.

`glaze-app --preset painted_metal --view layers --size 1280x800 --screenshot editor.png` runs the same window non-interactively for smoke tests and screenshots (on headless Linux wrap it in `xvfb-run -a -s "-screen 0 1280x800x24"`).

`glaze render` keeps the v0.4.0 behaviour and bytes: `basecolor.png` (8-bit sRGB RGB), `height.png`, `roughness.png`, `metallic.png`, `ao.png` (linear grayscale, 8 or 16 bit), `normal.png` and `orm.png` (linear RGB, 8 or 16 bit), `preview_tiled.png` (2×2 base colour), `manifest.json` (file list, fingerprints, conventions), and `preview_lit.png` unless `--no-previews` is given. ORM packs R = AO, G = roughness, B = metallic. Normal maps use the OpenGL convention by default; `--normal directx` flips green. `glaze export` is the new interchange path (see [docs/EXPORT.md](docs/EXPORT.md)) and writes the target's files and export manifest without previews.

## Library and Batch

- **Material library (new in v0.7.0):** `glaze library scan <dir>` indexes all fourteen built-in presets, every `.glaze` project under `<dir>` recursively and every saved group, reading plain metadata without modifying source files. `glaze library list` searches and filters by name, tag, category, preset and group source; `glaze library thumbnails` generates real base-colour renders at a small size into `.glaze-library/` and regenerates them when a source file changes; `glaze library export <id> --out <dir>` writes a valid project for any entry. MCP adds scan, list/search, get-entry and create-project tools (34 tools total). The editor Library panel has a thumbnail grid, search, filters, preview and open/new/insert actions. See [docs/LIBRARY.md](docs/LIBRARY.md).
- **Batch farm (new in v0.7.0):** `glaze batch run <jobs.json> [--jobs N]` exports jobs from a strict JSON job file (`project`, `out`, `target`, `format`, `size`, `maps`, optional `id` and `material`). `glaze batch validate <jobs.json>` checks paths, targets, formats, sizes, maps and project validity without rendering. Runs print per-job wall time, export time, file count and output bytes, continue after failing jobs, write `batch-report.json` next to the job file with statuses, timings, sizes and per-file FNV-1a hashes, and exit non-zero if any job failed. `--jobs N` runs independent jobs in parallel; each job evaluates single-threaded. On the 4-vCPU benchmark VM, 4 jobs at 512 px measured a median 1,374 ms with 1 worker, 782 ms with 2 workers and 550 ms with 4 workers, with identical per-job output hashes. The editor Batch panel loads a job file, shows the queue, Start/Stop and the finished report; stopping leaves a valid partial report. See [docs/BATCH.md](docs/BATCH.md).

## Extend

Glaze can be extended without recompiling.

- **Node groups** wrap a selection into a named subgraph saved in the `.glaze` file (format v3). Choose which internal ports are exposed (`inputs`/`outputs`), optionally expose internal built-in/plugin parameters (`params`) and override them per instance, nest groups inside groups, and ungroup to splice the nodes back. Group nodes draw as one node with their exposed ports and open into a nested view in the editor. Groups expand deterministically before evaluation; a single group keeps its internal node ids (preserving seeds) so it evaluates bit-identically to the ungrouped graph. Terminal material/output nodes and layer materials cannot be grouped. See [docs/GROUPS.md](docs/GROUPS.md) and the `terrain_material` preset, which reuses one `stone_base` group twice with different row, gap, variation and colour-ramp parameters.
- **Declarative plugins** are plain JSON specs in `plugins/` (or `GLAZE_PLUGINS_DIR`) that define new node types (id, category, display name, description, typed parameters with ranges/defaults, input/output bindings) by composing built-in nodes into a template graph with a small documented arithmetic expression form for numeric parameters. Strict validation rejects unknown fields, built-in node id shadowing, duplicates, bad ranges/types, bad expressions, cycles, missing bindings and terminal template nodes; a bad plugin is reported and skipped, never crashes. There is no native code, no dynamic-library loading and no arbitrary code execution. The example [`plugins/plugin_checker_tile.json`](plugins/plugin_checker_tile.json) defines `plugin_checker_tile` with four parameters. See [docs/PLUGINS.md](docs/PLUGINS.md).
- **CLI and MCP:** `glaze plugins list|validate|install|remove|example`, `glaze groups list|create|expand`, and `glaze nodes` lists plugin nodes in their category marked plugin-supplied ([docs/CLI.md](docs/CLI.md)). MCP adds tools to list plugins, validate a spec, create a group from a node set and expand a group (34 tools total including v0.7.0 library tools; regenerated [docs/MCP.md](docs/MCP.md)). The editor has a Groups panel and a Plugins panel with reload. See the real screenshots `editor-groups.png` and `editor-plugins.png`.
- **Limits to know:** plugins are declarative only (`float`/`int`/`bool`/`enum` parameters, numeric expressions, built-in template nodes only; no `material`, `pbr_*` or `map_splitter` in templates); groups cannot contain layer materials or terminal nodes and cannot cross project files; plugins are folder-local (no registry/remote install). There is no hardware GPU in this environment (editor only under Xvfb + Mesa llvmpipe), macOS/Windows binaries are built but not launched, binaries are unsigned, and evaluation/expansion are single-threaded.

## Features in v0.7.0

- **Material library:** recursive preset/project/group scan, skipped-file reasons, deterministic order, search and filters by name/tag/category/preset/group source, real rendered thumbnails cached by content hash, export to a valid `.glaze`, CLI/MCP support and editor Library panel with background workers. `examples/library/` ships four generated example projects and a README; showcase adds their real renders.
- **Batch farm:** strict job file schema, validation without rendering, parallel `--jobs N` workers, per-job wall/export timings and output sizes, per-file hashes, `batch-report.json`, failure continuation with non-zero exit, cancellation partial reports, CLI `batch run`/`batch validate`, legacy batch preserved, editor Batch panel with Start/Stop and real screenshot `editor-batch.png`. `examples/batch/jobs.json` is a real worked example.
- **Tests:** 135 workspace tests (up from 119 in v0.6.0), covering library metadata and skip reasons, thumbnail invalidation, deterministic order, source file immutability, batch validation errors, failing-job continuation, parallel hash equality, cancellation partial reports and unchanged v0.6.0 output hashes.
- **Showcase:** keeps every existing render and adds real screenshots `editor-library.png` and `editor-batch.png` plus library example renders under `examples/renders/library/`.

## Features in v0.6.0

- **Node groups and format v3 (new in v0.6.0):** saved subgraphs in `.glaze` `groups` with exposed inputs/outputs and exposed parameters, nested groups, create from selection, edit exposed ports and ungroup, canonical group nodes on the canvas with a nested view. v1/v2 files load losslessly and save as v3. The new `terrain_material` preset reuses the `stone_base` group twice with different parameters; fourteen presets total.
- **Declarative plugins (new in v0.6.0):** JSON specs in `plugins/` define plugin nodes from built-in templates and numeric parameter expressions. Strict validation and clear messages; bad specs reported and skipped. Example `plugin_checker_tile` plugin with four parameters and deterministic output. `glaze plugins list|validate|install|remove|example`; plugin nodes appear in `glaze nodes` marked plugin-supplied; MCP plugin tools; editor Plugins panel with reload.
- **Groups CLI/MCP/editor (new in v0.6.0):** `glaze groups list|create|expand`; MCP group create/expand tools; editor Groups panel and group node nested view. See the showcase screenshots `editor-groups.png` and `editor-plugins.png`.
## Features in v0.5.0

- **Image export upgrade:** `glaze export --format png8|png16|exr-half|exr-float|tiff8|tiff16` writes PNG 8/16-bit, OpenEXR half and float, and TIFF 8/16-bit for every map, with deterministic bytes. `--color-space auto|linear|srgb` applies per-map conversion on the way out; `auto` encodes basecolour and AO as sRGB and leaves height, normal, roughness, metallic and ORM linear. The legacy `glaze render` 8-bit PNG path is byte-identical to v0.4.0 for two pinned presets.
- **Engine targets:** `glaze export --target generic|unity|unreal|gltf|usd --out DIR [--maps ...] [--material]`. Unity: `T_<Name>_BaseColor`, `_Normal` (OpenGL), `_Height`, `_ORM` and a packed `_MaskMap` (HDRP layout R=metallic, G=AO, B=detail mask 0, A=smoothness). Unreal: `T_<Name>_BC`, `_N` (DirectX), `_ORM` (R=AO, G=roughness, B=metallic), `_H` and optional individual maps. glTF: `<name>_baseColor`, `_normal`, `_orm`, `_height` plus an optional `<name>.gltf` glTF 2.0 material description. USD: `<name>.usda` ASCII `UsdPreviewSurface` referencing the exported textures. Generic: canonical map names. Every target writes `manifest.json` (`format: "glaze-export"`) with files, colour spaces, normal convention, fingerprints and documented assumptions. See [docs/EXPORT.md](docs/EXPORT.md).
- **Material interchange and `glaze import`:** glTF material JSON and USD USDA descriptions are read back with a tested parser (`glaze import <FILE> --out <PROJECT>`), creating a valid starter `.glaze` project that keeps the imported name, texture references and factors in its description. Round trips of the material document, glTF JSON parsing and USD parsing are tested. Glaze has no image-texture node yet, so imported textures are not wired into the graph.
- **CLI:** `glaze export` (target, format, colour space, size, maps, material, normal, json) and `glaze import` (material description to starter project, name, json); all previous commands including `render` keep working.
- **MCP:** four new tools in the `glaze_` style: `glaze_list_export_targets`, `glaze_export_interchange`, `glaze_read_material` and `glaze_import_material` (30 tools total in v0.6.0 after the plugin/group tools), with regenerated `docs/MCP.md` and tests.
- **Editor Export interchange panel:** destination, target, format, colour space, map size, normal convention, material checkbox, map checkboxes, previews and a live preview of the file names it will write. The panel uses the same target export path as the CLI. Real screenshots `editor-export.png` and `editor-export-panel.png`.
- **`engine_trim` preset (new in v0.5.0):** a layered material (brushed alloy base with map splitter, chipped burnt-orange paint layer masked by edge wear, multiply cavity grime) with a post chain, built for game-engine export and checked in every target.
- **Material layers (format v2):** a layer stack stored in `.glaze` as `layers`. Each layer references a `material` node; the nodes upstream of that material are the layer graph. The layer that no layer references is the base material. Each layer has an id, name, blend mode (`normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min`, `height`), opacity 0..1, optional mute/solo and optional gray-output blend mask `{from_node, from_port}`. Layers blend in stack order across all seven maps: colour and data channels per mode with opacity × mask, normals mixed as decoded vectors and renormalised, ORM repacked at the end. `height` derives its weight from the layer height difference (`0.5 + (layer_height − base_height) × 2`, clamped) and then mixes normally.
- **Format migration:** format v1 files open with an empty layer stack and empty groups, and format v2 files open with empty groups; both keep all existing data and are saved as format version 3 on the next save (lossless). v1 files that declare layers and files older than v3 that declare groups are rejected; newer versions still report `E_VERSION` before field parsing. See [docs/FORMAT.md](docs/FORMAT.md).
- **Post-processing and finishing nodes (`post` category, 8 nodes):** `post_levels` (levels, gamma and contrast), `box_blur` (wrapping separable box blur), `finish_sharpen` (thresholded unsharp mask), `normal_from_height` (OpenGL-convention normal with optional detail height), `ao_from_height` (wrapped-blur cavity AO), `color_grade` (temperature, tint, saturation, contrast, lift, gain), `tonemap` (exposure plus Reinhard, ACES or filmic curve) and `map_splitter` (base colour + height + optional roughness/metallic/AO to the canonical seven-map set: basecolor, height, normal, roughness, metallic, ao, orm). Existing nodes such as `curve_remap`, `levels`, `blur`, `sharpen`, `hsv`, `pbr_normal` and `ambient_occlusion` remain available for finishing chains. Every new output is tiled and tested.
- **Three new layered presets (new in v0.4.0):** `painted_metal` (brushed steel base with map splitter, chipped teal paint layer masked by edge wear, and multiply cavity grime), `layered_stone_wall` (edge-worn flagstone base with a lapped smaller-stone layer blended in `height` mode through a band mask) and `laminated_floor` (plank and grain base with box-blurred lacquer and sheen overlay layers).
- **Editor layers panel:** add, select, rename, reorder, mute, solo and delete layers; edit blend mode, opacity and mask; layer blend preview scope; post nodes appear in the palette and work in the node editor and inspector. Layer graphs are edited on the same canvas by selecting the layer (its material node and upstream graph are ordinary nodes).
- **CLI and MCP:** `glaze layer list|add|remove|reorder|set` edits layer stacks; MCP has `glaze_list_layers`, `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer` (five layer tools added in v0.4.0; the v0.6.0 total is 30 tools). Post nodes work through the existing node, connect and parameter tools.
- **Native interactive editor (`glaze-app`):** egui 0.29 on eframe's wgpu renderer, no web wrapper and no Python. Node canvas with pan/zoom, node placement and selection, connection editing, group nodes with exposed ports and nested group view, and a searchable node palette; Groups and Plugins panels; per-node parameter inspector; live lit preview and 2x2 tiled preview (all seven maps, OpenGL/DirectX normals) that refresh when the graph or a parameter changes; undo/redo, dirty tracking, new from starter or preset; native open/save file dialogs; Export interchange panel with target, format, colour space, map size, maps, destination, material, previews and file-name preview; error list linked to nodes and ports. Supported on Linux, macOS and Windows.
- **Workspace crates:** `glaze-core` (graph, groups, plugins, layers, node library, evaluation, export, tiling, graph drawing), `glaze-render` (wgpu 22 lit preview and thumbnails), `glaze-cli` (binary `glaze`), `glaze-mcp` (library and binary `glaze-mcp`), `glaze-app` (editor document model plus the native editor binary).
- **`.glaze` project format:** versioned JSON (`"format": "glaze"`, `"version": 3`), saving groups and layer stacks in one file with lossless v1/v2 migration, strict validation with stable error codes, helpful node/port/parameter messages and a clear "upgrade Glaze" message for newer files. See [docs/FORMAT.md](docs/FORMAT.md).
- **Typed graph:** `gray` and `color` ports, cycle detection, missing input and type mismatch checks. A `gray` output can feed a `color` input (replicated); a `color` output cannot feed a `gray` input.
- **74 built-in node types** in eight categories (plus installed plugin-supplied nodes in their declared categories):
  - generators (27): uniform, gradient, radial, shape, bricks, tiles, hex, checker, perlin, simplex, value_noise, voronoi, fbm, ridged, turbulence, clouds, wave, tile_generator, scatter_points, scatter_splines, splatter, starburst, pavement, brick_variants, rounded_polygon, arcs, rings
  - masks (9): curve_remap, histogram_scan, distance, slope, cavity, curvature, edge_wear, position_mask, gradient_mask
  - filters (6): blur, directional_blur, sharpen, high_pass, emboss, edge_detect
  - adjustments (7): levels, brightness_contrast, invert, threshold, curve, gradient_map, posterize
  - operations (7): blend, blend_gray, warp, warp_color, directional_warp, tile_sampler, transform
  - colour (2): hsv, color_ramp
  - post (8): post_levels, box_blur, finish_sharpen, normal_from_height, ao_from_height, color_grade, tonemap, map_splitter
  - PBR / output (8): material, pbr_base_color, pbr_height, pbr_normal, pbr_roughness, pbr_metallic, pbr_ao, ambient_occlusion
  Full parameter and port reference: [docs/NODES.md](docs/NODES.md) (generated by `scripts/gen-nodes-doc.sh`).
- **Seamless tiling everywhere:** periodic hash noise, wrapping generators and wrapped filters/samplers. `glaze tile-check` compares the worst wrap-seam pixel jump with the worst interior neighbour jump for all seven maps; it is used in the test suite for every node type, every preset and every new post output.
- **Deterministic evaluation:** the same project, seed and resolution give bit-identical buffers. A golden FNV-1a 64 fingerprint is asserted in tests; evaluation does not depend on node insertion order.
- **Material node:** gathers base colour, height, roughness, metallic and ambient occlusion, auto-generates a normal map from height when no normal input is wired (OpenGL convention), and outputs the packed ORM channels. Marker nodes (`pbr_*`) are supported as a fallback output style for projects without layers.
- **wgpu lit preview:** an offscreen PBR shader (GGX specular, three lights, procedural studio environment, ACES tone mapping) renders the 2×2 tiled maps at any preview size, with a software-adapter note when wgpu picks llvmpipe.
- **CLI:** `new`, `info`, `validate`, `graph`, `nodes`, `plugins`, `groups`, `library`, `layer`, `render`, `export`, `import`, `preview`, `tile-check`, `batch run|validate` (and legacy `batch`), `mcp`, `mcp-docs`, `presets`, `bench`. See [docs/CLI.md](docs/CLI.md).
- **MCP server:** 34 tools over newline-delimited JSON-RPC 2.0 (protocol `2024-11-05`), stateless and file-path based. See [docs/MCP.md](docs/MCP.md).
- **Fourteen presets** in `examples/materials/`: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`, `worn_pavement`, `terrazzo_tiles`, `deco_starburst`, `painted_metal`, `engine_trim`, `layered_stone_wall`, `laminated_floor`, `terrain_material`.
- **Showcase:** 42 preset PNG renders, 27 node demo renders, 13 real editor screenshots plus four library example renders and fourteen full map sets in `examples/renders/` (82 top-level PNGs plus the library example folder), rebuilt by `scripts/build-showcase.sh`. The showcase workflow stays upload-only and never commits renders back to main.

## Repository layout

```
crates/
  glaze-core/    graph, groups, layers, nodes, plugins, library, batch, eval, image, noise, color, tile, export, graphviz, presets
  glaze-render/  wgpu offscreen lit preview shader and PNG writer
  glaze-cli/     the `glaze` binary
  glaze-mcp/     MCP server library and `glaze-mcp` binary
  glaze-app/     editor document model and native editor binary (egui + wgpu)
docs/            CLI, MCP, FORMAT, EXPORT, GROUPS, PLUGINS, LIBRARY, BATCH, NODES, CHANGELOG, ROADMAP, PERFORMANCE, DECISIONS
plugins/         example declarative plugin spec (plugin_checker_tile.json)
examples/
  materials/     fourteen preset .glaze projects
  library/       four generated example projects for the library and their README
  batch/         example jobs.json for the batch farm
  nodes/         one demo .glaze project per new v0.3.0 and v0.4.0 node (27 files)
  renders/       showcase renders and map sets
scripts/         build-showcase.sh, build-library-examples.sh, gen-nodes-doc.sh, bench.sh
.github/workflows/  ci.yml, release.yml, showcase.yml
```

## Testing

```bash
cargo test --workspace
```

The suite covers noise periodicity and math, image wrapping, blend math, graph validation and version handling, a golden fingerprint, all 74 node types (evaluation, determinism and seamless tiling of every output), focused tests for the v0.3.0 mask/generator/shape nodes, v0.4.0 layer evaluation, every blend mode, mask/mute/solo, format v1 to v2 migration, layer editing helpers, determinism and tiling for every new post node output, all fourteen presets (validation, evaluation, tiling, distinct fingerprints), PNG bit-depth and normal-convention layout, CLI commands against the real binary (including layer commands), the MCP stdio protocol and layer tools, the editor document model (selection, layer edits, group edits, undo/redo, error linking to nodes/ports/params, node moves), canvas transforms/layout/hit tests and the export runner. v0.5.0 adds colour-space conversion values, EXR read-back of every map with channel count and sample type for half and float, Unity and Unreal channel packing, glTF and USD material parsing and material round trips through `glaze import`, determinism of exported bytes for every format, planned file names matching written files for every target, and unchanged v0.4.0 8-bit PNG hashes for two presets. v0.6.0 adds group round trip, nested groups, ungrouping, exposed port/parameter checks, v2-to-v3 lossless migration, plugin spec validation and malformed-spec rejection (including bad-plugin folder skipping), deterministic plugin rendering (same map twice byte-identically), the grouped `terrain_material` preset, and hash checks that v0.5.0 `brick_wall`/`painted_metal` render map PNGs and `engine_trim` export map PNGs stay byte-identical (its glTF/manifest text changes only in the generator version string). All of these run without a GPU.

v0.7.0 adds library scan metadata and skip reasons, deterministic entry ordering, source-file immutability under scan and thumbnail refresh, thumbnail cache reuse and invalidation, library export for preset/project/group entries, batch validation errors, a batch run with one deliberately failing job (other jobs still run, report marks failure, exit non-zero), identical per-job output hashes for `--jobs 1` and `--jobs 2`, cancellation partial reports, and keeps the v0.6.0 render/export hash checks (the engine_trim glTF/manifest generator-version string is normalised to the v0.6.0 baseline).

The window and UI smoke tests in `crates/glaze-app/tests/ui_smoke.rs` open the real editor window, load a preset, build a graph, edit a parameter, open the layers panel, Groups panel, Plugins panel, Library panel and Batch panel and a post node, render frames and capture real screenshots. They run in the Linux CI `editor-ui-smoke` job under Xvfb with Mesa llvmpipe (software Vulkan) and skip themselves when no display is available:

```bash
xvfb-run -a -s "-screen 0 1280x800x24" \
  cargo test -p glaze-app --test ui_smoke --locked -- --nocapture --test-threads=1
```

Lit previews are also exercised by the `showcase` workflow on Mesa llvmpipe and by the benchmark run recorded in `docs/PERFORMANCE.md`.

## Limits

These are the real limits of v0.7.0. Do not assume more.

- **Editor verified only under Xvfb with software Vulkan.** The editor was run and screenshotted only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; the macOS and Windows editor binaries are built by the release workflow but were not launched on those operating systems. Release binaries are unsigned.
- **Editor previews are interactive quality.** The editor evaluates previews at up to 256 px and renders the lit preview at 320 px so edits stay responsive on the VM; final output comes from the export dialog or CLI at full size. Preview evaluation and lit rendering run synchronously on the UI thread, so large graphs can lag. Library scanning/thumbnail rendering and Batch runs use background worker threads; the UI polls their results without blocking the canvas.
- **Editor workflow scope.** The editor has a Groups panel (select nodes, create a group, edit exposed ports, ungroup; group nodes draw as one node with exposed ports and open into a nested view) and a Plugins panel (installed plugins, validation errors, reload), but the nested group view is for inspection/selection and group creation/port editing/ungrouping happen at top level. There are no comments, frames, copy/paste, auto-layout or general multi-select beyond grouping yet; node positions are stored in `.glaze` `position` fields (auto-layout is used for nodes without one). Text fields edit in place; drags coalesce into one undo step. Layer reorder uses `^`/`v` buttons, not drag and drop.
- **Group and plugin scope.** Groups cannot contain `material`, `pbr_*` output markers, `map_splitter` or layer materials; exposed parameters target direct internal built-in/plugin nodes, not nested groups; groups cannot cross project files or contain cycles; there are no group-local transforms. Plugins are declarative JSON only: no native dynamic libraries and no arbitrary code execution; templates use built-in nodes only (no plugin-in-plugin or groups); expressions cover numeric parameters only (no loops, conditionals, strings, colours or per-pixel shaders); plugin `enum` parameters cannot drive expressions; plugins are folder-local with no registry/remote install or per-plugin resource quotas. Bad specs are reported and skipped. The editor reloads plugins only through the Plugins panel/reload or restart.
- **Layer design scope.** A layer is a reference to a `material` node in the project graph; all layer nodes share one canvas and one graph, and a layer cannot hold a separate embedded subgraph or an arbitrary single node. Blend modes are `normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min` and `height`. There is no separate normal-based blend mode: normals are mixed as decoded vectors and renormalised for every mode. There is no merge-down or flatten command; layers evaluate at render time.
- **Post-processing scope.** Finishing nodes run per-node on the CPU. Some post ideas (for example local dodge/burn or resolution-dependent grain) are not included. The preview shader's tone mapping is separate from the `tonemap` node.
- **Preview shader, not a DCC renderer.** The lit preview is a compact GGX studio shader for judging materials. It is not a path tracer and does not match Substance Designer, Unreal, Unity or Blender lighting.
- **CPU evaluation, single-threaded per job.** Evaluation, layer blending, filtering, tiling checks and PNG encoding run on one CPU thread per job. There is no GPU evaluation and no parallel evaluation inside one project; batch `--jobs N` runs independent jobs at the same time. 2048 px maps work but are slow; see [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Presets are procedural approximations.** The fourteen materials read clearly as brick, timber, corroded steel, concrete, twill cloth, cobbles, worn flagstones, terrazzo tiles, deco starbursts, painted metal, engine trim, layered stone, a laminated floor and grouped terrain stone, and they tile, but they are stylised procedural patterns, not scans. They will not fool a look-dev artist at close range.
- **Node library scope.** 74 built-in nodes cover generators, masks, filters, adjustments, operations, colour, post-processing and PBR output, and declarative plugins can add template-composed nodes without recompiling. There are no parallax/height-blend nodes and no native dynamic-library nodes. The v0.7.0 library and batch farm are local-only; remote/distributed workers and library packs remain v1.0.0 work.
- **No hardware GPU was available to test.** wgpu was exercised only on Mesa llvmpipe (software Vulkan, CPU) on the Linux benchmark VM. Hardware Vulkan, macOS Metal and Windows DX12 runs are built by CI/release workflows but were not run on real hardware in this release. The macOS and Windows archives are cross-compiled in GitHub Actions and the binaries were not run on those operating systems (the archive smoke test extracts them and runs `--version` on Linux only).
- **Format v3 is intentionally small.** Textures are square, power-of-two is not enforced (any 64–4096 px), and groups are saved subgraphs inside one file; there are no comments, frames, metadata blocks or embedded previews. v1/v2 files load losslessly and upgrade on save to v3. Plugin node types are supplied by local specs, not embedded in the project.
- **Determinism is within one build.** Evaluation uses f32 math and deterministic ordering. Same binary and inputs give bit-identical results. Different CPUs, compilers or future Glaze versions may differ in the last bit of a float; the format version and changelog will mark deliberate node-math changes.
- **Batch farm scope.** `glaze batch run --jobs N` runs independent interchange export jobs in parallel on one machine; each job evaluates single-threaded. There is no distributed/remote worker, job dependency graph, retry policy, watch folder, progress bar per job, per-job log file or resume-by-id. The legacy op-based `glaze batch` runner stays sequential. The editor Batch panel loads one job file, shows queue status and Start/Stop, and shows the finished or partial report. Measured parallel timings are on one 4-vCPU VM only; no speedup is claimed on other hardware.
- **Export interchange scope and verification.** Export targets are written by Glaze with documented naming, packing and colour-space assumptions, but **they were not opened in real Unity, Unreal Engine or USD tools** on this VM; only Glaze's own parser and independent image/JSON readers were used. No decals, baked lighting, shader graph generation, Unreal material instance/`.uasset`, FBX/OBJ, GLB/mesh, channel-packing editor, texture import-setting automation or general third-party glTF/USD import is implemented. `glaze import` creates a starter project with the imported name/texture references in its description; it does not rebuild a texture-driven node graph. PNG/TIFF/EXR files do not embed ICC profiles. See [docs/EXPORT.md](docs/EXPORT.md) for the full list.
- **Library scope.** The library caches thumbnails and plain metadata locally under `.glaze-library/`; thumbnails are not embedded in `.glaze` files, and there are no favourites, star ratings, library/plugin packs, remote catalogues or folder watching. Thumbnail rendering is bounded by the chosen size (default 128 px) and one background worker in the editor; scanning never modifies source files. See [docs/LIBRARY.md](docs/LIBRARY.md).
- **No GLB export, no embedded thumbnails.**
- **Single-threaded evaluation and expansion.** Group/plugin expansion and evaluation run on one CPU thread per job; no parallel evaluation inside one project is implemented and no speed comparison with other tools is claimed. Batch parallelism runs independent jobs at the same time.
- **Linux glibc floor.** The `glaze` and `glaze-mcp` Linux binaries need glibc 2.35 or newer; the `glaze-app` Linux binary links glibc symbols up to `GLIBC_2.39` and needs glibc 2.39 as published (for example Ubuntu 24.04).

## Documentation

- [docs/CLI.md](docs/CLI.md) — every command and option with examples
- [docs/MCP.md](docs/MCP.md) — MCP tools, protocol details, client config (generated by `glaze mcp-docs`)
- [docs/FORMAT.md](docs/FORMAT.md) — `.glaze` format v3, groups, layers and map-set layout
- [docs/GROUPS.md](docs/GROUPS.md) — node groups: creation, exposed ports, nesting, ungrouping, expansion and limits
- [docs/PLUGINS.md](docs/PLUGINS.md) — declarative plugin schema, expressions, validation, worked example and limits
- [docs/LIBRARY.md](docs/LIBRARY.md) — material library scan, metadata, search, thumbnails, export and limits
- [docs/BATCH.md](docs/BATCH.md) — batch job schema, validation, parallel workers, report format, measured timings and limits
- [docs/EXPORT.md](docs/EXPORT.md) — export formats, colour space, engine targets, packing, material files and limits
- [docs/NODES.md](docs/NODES.md) — node reference (generated)
- [docs/CHANGELOG.md](docs/CHANGELOG.md) — release notes
- [docs/ROADMAP.md](docs/ROADMAP.md) — milestones to v1.0.0
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) — benchmark VM and measured numbers
- [docs/DECISIONS.md](docs/DECISIONS.md) — design decisions and why

## License

MIT © 2026 Cudic. See [LICENSE](LICENSE).
