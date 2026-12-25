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

- **Project (`.glaze`)** — UTF-8 JSON at format version 6. Contains nodes, typed connections, an optional layer stack and optional saved groups. See [FORMAT.md](FORMAT.md).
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

v1, v2, v3 and v4 files load losslessly and upgrade to v5 on save. See [MIGRATION.md](MIGRATION.md) and the guarantee in [FORMAT.md](FORMAT.md).

## 9. Performance and benchmarks

```sh
scripts/benchmark.sh           # writes benchmarks/latest.json
scripts/benchmark.sh --check   # CI regression gate against benchmarks/baseline.json
scripts/benchmark.sh --4k      # writes benchmarks/4k.json
```

Measured numbers, the benchmark VM name and hardware/software labels are in [BENCHMARKS.md](BENCHMARKS.md) and [PERFORMANCE.md](PERFORMANCE.md). Glaze has no comparison numbers against other tools.

## 10. Scripting and MCP

`glaze mcp` serves 103 tools over stdio; `glaze mcp-docs` prints the reference in [MCP.md](MCP.md). Packs have seven MCP tools (`glaze_list_packs`, `glaze_install_pack`, `glaze_export_pack`, `glaze_remove_pack`, `glaze_apply_node_preset`, `glaze_insert_group_preset`, `glaze_pack_material`) and flattening has `glaze_flatten_group`. Rust library entry points are in [API.md](API.md).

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
- `glaze worker run` is a single job-file worker with an atomic report and stable exit codes; it has no queue server, leasing, heartbeat or network protocol. Packs hold material projects and node presets only, with no remote registry or plugin specs. Flattening a layer stack into plain nodes and free-form editing inside group definitions are available from v3.8.0 (see [LAYERS.md](LAYERS.md)).
- Streaming evaluation still keeps the seven final maps at full resolution. A measured 4K `brick_wall` run with streaming completed on VM `kfmwklmh6q` (15 GiB visible RAM) in 31.88 s evaluation with peak RSS about 4.6 GiB; see [PERFORMANCE.md](PERFORMANCE.md). Older whole-graph numbers use the six-node `enamel_paint` preset (see [BENCHMARKS.md](BENCHMARKS.md)).
- Export interchange targets are validated by tests and parsers, not inside Unity, Unreal Engine or USD tools.

## 13. Channels, 3D preview and engine presets (v1.6.0)

### Multi-channel graphs

The right inspector starts with the **Channels** panel. It lists Base colour,
Roughness, Metallic, Height and Normal, each with a thumbnail, its source
(`material node 'material'`, `channel node 'ch_rough'` or `generated from height`)
and a `Channel node` badge when a Channel node wrote it. Click a row to show that
channel in the 2x2 tiled preview.

To write a channel, add the **Channel** node from the palette (PBR and output
category), connect an image to `in` and choose the channel parameter. Channel nodes
override the material node in node order. A graph of Channel nodes without a material
node starts from neutral defaults. If height is written and normal is not, the normal
is generated from the final height automatically. Use `normal_from_height` explicitly
when you want to control the strength as a separate node.

Export the channel set from the Export dialog (**Export channels**, optionally **One
packed ZIP**) or `glaze channels <file> --out DIR [--packed]`. The loose form writes
seven PNGs plus `channels.json`; the packed form writes `<Name>_channels.zip`.

### 3D preview

Click the **3D preview** tab above the centre area (or launch with `--view
preview3d`). Choose Sphere, Plane or Cube and Studio or Outdoor. Drag anywhere in
the viewport to move the light around the model; the badge under the viewport shows
live yaw and pitch. **Reset light** returns to yaw -35, pitch 40. Rendering happens on
a background thread, so the node graph and editor remain responsive while the preview
updates. The normal convention follows the Live preview control (OpenGL or DirectX).

### One-click presets

In the Export dialog, the **Engine presets** rows have 1024, 2048 and 4096 buttons
for Unity, Unreal and glTF. Clicking one evaluates the graph at that size and writes
to `<destination>/<preset>/`:

| Preset | Files | Normal | ORM packing |
|---|---|---|---|
| Unity | `T_<Name>_BaseColor.png`, `T_<Name>_Normal.png`, `T_<Name>_ORM.png`, `preset.json` | OpenGL | R=AO, G=roughness, B=metallic |
| Unreal | `T_<Name>_BC.png`, `T_<Name>_N.png`, `T_<Name>_ORM.png`, `preset.json` | DirectX | R=AO, G=roughness, B=metallic |
| glTF | `<name>_baseColor.png`, `<name>_normal.png`, `<name>_orm.png`, `preset.json` | OpenGL | R=occlusion, G=roughness, B=metallic |

Base colour is sRGB RGB; normal and ORM are linear. Imports: Unity BaseColor sRGB,
Normal as Normal Map, ORM linear; Unreal BC sRGB on, N as Normal Map, ORM sRGB off
with R/G/B as Occlusion/Roughness/Metallic; glTF uses `occlusionTexture` (R) and
`metallicRoughnessTexture` (G/B). The presets do not create engine material assets
or meshes. The same exports are available from `glaze preset` and MCP
`glaze_export_preset`.

Presets at 2048 and 4096 use streaming evaluation, which releases intermediate node
outputs, but the seven final maps still live in memory; allow several GiB for heavy
presets at 4096. Packed channel ZIPs are stored without compression.

## v1.5.0 limits

- The incremental cache is in-process, whole-output, bounded at 2048 entries and not used by the streaming evaluator at 2048 px and above. The measured 5.18x speedup is one uniform-value edit on a 50-node graph at 512 px on VM `m9cf4vpg13`; other edit shapes gain less.
- Shape curves do not wrap across tile edges automatically; crossing shapes need anchor points on both edges.
- Undo history is a 200-step snapshot stack and is not saved between sessions. The recovery file overwrites the previous autosave; it is not a version history.
- No hardware GPU was available; editor panels were captured under Xvfb with llvmpipe. macOS and Windows binaries are CI-built and unsigned.

## 14. v1.6.0 limits

- No hardware GPU was available. The 3D preview and screenshots ran with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner; hardware GPU behaviour and timing are not verified.
- The editor 3D preview evaluates at 256 px and renders at 420 x 420, scaled to the viewport. Lighting is procedural (studio or outdoor); there are no ray-traced shadows, screen-space reflections or HDRI maps, and mesh/light settings are not saved into the `.glaze` file.
- Packed channel ZIPs are stored, not compressed. Engine presets write PNG textures and `preset.json`; they do not create engine material assets or meshes. 4096 presets use streaming evaluation but still hold the seven final maps in memory.
- `custom_function` evaluates one scalar expression per pixel over its two inputs; it has no loops, neighbour sampling, texture lookups, derivatives or vector/matrix values. Invalid expressions fail evaluation and appear in the error list.
- `slope_blur` and `non_uniform_blur` are sampled blurs (samples parameter), not iterative solvers; `quantize` uses an ordered 4x4 Bayer matrix.

## 15. Displacement, timeline animation, built-in library and TOML batch (v1.7.0)

### Displaced preview and mesh export

In the **3D preview** tab, the DISPLACEMENT row has **Strength** (0 disables, 0.08 is the
preview demo default), **Midlevel** (height value that maps to the undisplaced mesh) and
**Mesh density** (8..=160 subdivisions). **Reset** returns to strength 0, midlevel 0.5
and density 32. The preview worker rebuilds the subdivided sphere, plane or cube and
displaces it along its normals from the height channel; normal mapping and lighting
still apply. **Export OBJ** and **Export glTF** write the displaced mesh, material and
`basecolor.png`, `normal.png`, `orm.png` to the folder you choose. `glaze mesh` and MCP
`glaze_export_mesh` do the same headlessly.

### Timeline

Click the **Timeline** tab above the centre area (or launch with `--view timeline`). The
editor shows transport controls (Play/Pause, Stop, Loop range, time, Range, FPS, frame
badge), a scrub bar with keyframe ticks (green linear, blue ease, amber hold), and one
row per track. Each key has editable time, value and interpolation; **Key at playhead**
inserts a key on the chosen node and numeric parameter; **Seed demo** adds two example
tracks. The 3D preview below the timeline plays the animation in real time on the
background worker. `glaze animate` writes a PNG sequence and, when `ffmpeg` is on PATH,
an MP4 and a looping GIF. See [ANIMATION.md](ANIMATION.md).

### Built-in material library

Open **Library**: the **Built-in** tab lists the 26 finished materials with category
chips, a search field, description, tags, **Open** and **Export .glaze**. **Open** puts
the material graph on the canvas as an editable project; use Save As to keep a copy.
The **Folder** tab is the earlier scanned library. CLI `glaze library builtin` and MCP
`glaze_library` list, search and export the same materials. See [LIBRARY.md](LIBRARY.md).

### TOML batch

`glaze batch run examples/batch/jobs.toml --jobs 2` runs four materials through the
Unity preset at 64 px. Manifests can be JSON or TOML and accept per-entry `preset`,
`channels`, `resolution` and folder `project` entries. See [BATCH.md](BATCH.md).

## 16. v1.7.0 limits

- No hardware GPU was available: 3D preview, animation frames and screenshots ran with
  Mesa llvmpipe (software Vulkan). Displacement uses a CPU-subdivided mesh; there is no
  GPU tessellation stage.
- Mesh export writes the material's normal map, not a re-baked normal map for the
  displaced geometry.
- The timeline editor edits numeric scalar keys with linear, ease or hold; array values
  can be authored in JSON. MP4 and GIF need `ffmpeg`.
- Keep the `packs/material-library/` folder next to the binaries so the built-in library
  is found in an extracted archive.

## 17. Curve nodes, tile sampler, reusable presets and 2D map preview (v1.8.0)

### Curve and path nodes

- **`curve_gradient`** turns an X/Y curve into a gradient. `curve` holds points as
  `x,y;x,y;...` in 0..1, and `angle`, `repeat`, `phase` and `mode` (mirror or repeat)
  control how the gradient tiles.
- **`spline_warp`** bends its `image` input along a `path` (0..1 coordinates) with
  `strength`, `radius` and `samples`.
- **`shape_path`** places `count` shapes (`circle`, `square`, `diamond`, `triangle`,
  `ring`) along a `path`, with `size`, `softness`, `jitter`, `rotation`, `start`, `seed`
  and `samples`.
- Open **Curves** in the centre tab bar (or `glaze-app --open <file> --view curves`).
  Pick the curve parameter, drag points, double-click or use the add button to insert a
  point, remove the selected point, or apply **Linear**, **Ease**, **S-Curve** or
  **Invert**. Path parameters for `spline_warp` and `shape_path` are edited in the same
  panel. Changes apply to the selected node and refresh the previews.

### Tile sampler

`tile_sampler` repeats its `image` input `repeat_x` by `repeat_y` times (1..16), with
`offset_x`/`offset_y`, `stagger` (shifts odd rows sideways), `variation`, `rotate`, `flip`
and `seed`. The sample is `examples/nodes/tile_sampler.glaze`.

### Reusable presets

Open **Presets** in the toolbar (or `--view presets`). Save the current project as a
material preset or the selected node as a graph preset, then **Open material**, **Insert
as layer**, **Insert branch**, **Export**, **Import** or **Remove**. The same operations
are available as `glaze reuse save|list|show|apply|export|import|remove` and six MCP
tools. Bundled examples live in `examples/presets/`. The full format is in
[REUSE.md](REUSE.md).

### 2D map preview

The 3D preview tab shows the seven exported maps (basecolor, height, normal, roughness,
metallic, AO, ORM) in a 2D grid to the left of the 3D render. Use **Hide 2D maps** to
collapse the grid and **1x1** / **2x2** to switch tiling.

## 18. v1.8.0 limits

- The curve editor edits X/Y points and joins them as a polyline; spline nodes resample
  that polyline with Catmull-Rom in the evaluator. There are no Bezier handles.
- Reusable presets contain built-in nodes only and sit in one flat folder (`GLAZE_REUSE_DIR`
  or `<library>/reuse-presets/`) with no tags, search or remote registry.
- A reusable material preset does not carry a project name, resolution or preview
  settings; the target project keeps its own.
- Earlier limits still apply: no hardware GPU was available, macOS and Windows builds
  are CI-built and unsigned, and `ffmpeg` is required for MP4/GIF animation output.

## 19. Evaluation device and flattening a layer stack (v1.9.0)

**Evaluation device.** Open **Settings** (gear icon, or `glaze-app --view settings`) and
use the **Evaluation** section: **Auto** (default), **CPU** or **GPU**, shown with the
`sync-16`, `cpu-16` and `project-16` Octicons. The choice is saved in the settings file as
`eval_device` and applies to the live preview, 3D preview, mesh export and map export.

- **Auto** uses the GPU compute path only when a hardware (non-software) wgpu adapter is
  present and every node in the graph is GPU-supported; otherwise it evaluates on the
  CPU. This is the default and what most graphs use.
- **CPU** always evaluates on the CPU. This is the reference path.
- **GPU** prefers the GPU compute path. If only a software adapter (for example Mesa
  llvmpipe) exists it uses it and labels it `software: true`; unsupported graphs fall
  back to the CPU with a reason. The preview footer shows which evaluator ran.

The same switch is available from the CLI (`glaze eval` and `glaze render` with
`--device auto|cpu|gpu`, or `GLAZE_EVAL_DEVICE`) and MCP (`glaze_eval_device`, and the
`device` argument on `glaze_render`). The GPU path supports 14 node types, four GPU graphs
(`enamel_paint`, `marble`, `velvet`, `examples/materials/animated_ceramic.glaze`) and up
to 2048 px. GPU maps match CPU maps within float <= 1e-5 and 8-bit <= 1/255. On a machine
with only a software Vulkan adapter the GPU path is slower than the CPU path (measured
1.36x to 1.79x on host `p025s2ywg0`); hardware GPU speed was not measured in this release.

**Flatten a layer stack.** In the **Layers** panel, with at least one layer in the stack,
click **Flatten** in the header (Octicon `container-16`). Every layer is baked with its
mask, opacity, mute/solo state and blend mode into one `baked_material` node; rendered
maps stay byte-identical to the live stack, and one **Undo** restores the stack. From the
CLI run `glaze layer flatten <file> [--out FILE] [--json]`; from MCP call
`glaze_flatten_layers`. The embedded stack lives in the node's `stack` parameter and is
limited to 4,000,000 characters. Animation tracks are cleared when the stack is flattened
(the CLI reports `animation_cleared`), because they refer to replaced nodes.


## 20. Cross-project packs, nested group editing and the render queue (v2.0.0)

### Packs with plugins and enable/disable

A `glaze-pack` v2 folder can carry material presets, group presets, node presets and
declarative plugin specs together. Install one with `glaze packs install <dir> --library
.glaze-library` or the editor **Packs > Install folder...**. Each pack card shows an
`enabled` or `disabled` badge, **Enable** (`play-16`) / **Disable** (`stop-16`) buttons
and a **Plugin specs** section (`plug-16`). Disabling keeps the pack installed but stops
loading its plugin nodes; enabling loads them again. When the registry changes, new
projects can use the pack's plugin nodes. See [PACKS.md](PACKS.md).

Bad packs (missing files, unknown fields, bad plugin specs, a v1 manifest with plugins) or
packs whose plugin/node ids conflict with another installed pack are rejected with a clear
message and nothing changes. CLI: `glaze packs list|install|enable|disable|remove`; MCP:
`glaze_enable_pack`, `glaze_disable_pack`.

### Editing inside a group

Open the **Groups** tab. The first group instance opens in its nested graph view, and
the panel shows a **Nested graph editing** banner with **Back** (`chevron-left-16`), a
name field (press Enter or click away to rename), **Dissolve** (`trash-16`) and the
definition's controls. Inside the nested graph you can add, move, connect, disconnect and
delete nodes, edit parameters, and create a group from selected nested nodes. Exposed
ports can be ticked or unticked, renamed, reordered with the up/down buttons
(`chevron-up-16`/`chevron-down-16`) and hidden with `x-16`. **Dissolve** flattens every
instance of the group into plain nodes and removes the definition in one undo step.
Grouped projects save as `.glaze` format v5 and reopen without loss. CLI: `glaze groups
rename|expose|unexpose|reorder|dissolve`; MCP: `glaze_edit_group`. See [GROUPS.md](GROUPS.md).

### Running the render queue

Click the **Queue** toolbar tab (`--view queue`). The Render queue panel loads
`examples/queue/jobs.json` by default (`--queue-file FILE` or `GLAZE_QUEUE_FILE` to
choose another). Set the queue file, tick **Resume ok jobs** to reuse intact finished
jobs, press **Load** to read the queue and its recorded state, **Start** (`play-16`) to
run headlessly in a worker thread, or **Stop** (`stop-16`) to let the current job finish
and cancel the rest. The job table shows ID, document, size, target/format and a status
badge (`ok`, `failed`, `cancelled`, `running`, `pending`); the summary card shows totals,
wall/export milliseconds, output bytes and per-job files. The same work is available as
`glaze queue run <file> [--resume] [--progress]` and `glaze queue status <file>`, and via
MCP `glaze_queue_run`/`glaze_queue_status`. See [BATCH.md](BATCH.md).

### v2.0.0 limits

- No hardware GPU was available; all measured v2.0.0 numbers come from the software Vulkan
  VM `p025s2ywg0` (llvmpipe on CPU). The queue and CLI paths are CPU-only.
- The queue runs sequentially in one process; there is no distributed queue server or
  worker registry.
- Disabled packs stay on disk; disabling removes plugin specs from the registry but does
  not rewrite existing projects. Conflicts are checked against other installed packs.


### v2.1.0 Queue and Packs panel updates

- **Queue panel:** choose **Workers** (1-8) next to the queue file and Resume checkbox,
  press **Start** to run the distributed coordinator over loopback socket workers. The
  panel shows worker badges (for example `local-1`, `local-2`), tile progress
  (`tiles 16 / 16`), requeue count and per-job progress; recorded worker/tile values are
  loaded from `<stem>.state.json` when the panel opens.
- **Packs panel:** each installed pack shows a Primer badge `verified` (success),
  `refused` (danger) or `unverified` (muted), plus a **Verify** button (`check-circle-16`)
  that reruns `verify_pack_folder` and reports the file count, bytes and checks, or the
  refusal reasons. Refused packs are never copied by install.
- **CLI and MCP:** `glaze queue run <file> --workers N`, `glaze queue worker
  --coordinator ADDR`, `glaze packs verify <dir>` and MCP `glaze_verify_pack`; MCP
  `glaze_queue_run` takes an optional `workers` argument.
- **Still no hardware GPU.** v2.1.0 numbers come from the software Vulkan VM
  `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, llvmpipe on CPU); no hardware GPU,
  other-machine or competitor claims are made.


## 21. Iteration, shapes, scripting, volumes and queue security (v2.2.0)

### Iterate view and graph iteration

Open `--view iterate` (or the **Iterate** tab) on `examples/materials/v220_scripted_cells.glaze`. The view selects the `graph_iterate` node; the inspector shows its embedded subgraph text parameter with a multiline editor. Edit the embedded `.glaze` project JSON, or use the node in any graph and connect its result to a material. `graph_iterate` runs the embedded graph up to 32 times and feeds the previous result into the subgraph through the `graph_input` node. The embedded text is limited to 2 MB and nested iteration is limited to depth 8. `scatter_shape` (Generator) distributes deterministic shapes over the filled area of an input shape or mask with count, seed, size, rotation, jitter and softness. Both are normal nodes, so they work in the editor, CLI batch (`glaze batch run`, `glaze render`) and MCP tool calls.

The twelve new shape nodes (`shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal`, `shape_heart`) are in the Generator tab next to the existing shape nodes. All are tileable and deterministic.

### Script panel and `pixel_script`

Open `--view script` (or the **Scripting** tab) on `examples/materials/v220_scripted_cells.glaze`. The panel edits the `script` parameter of the selected `pixel_script` node, shows a compact API reference, a `valid`/`error` badge and any errors linked to that node. The script runs once per pixel.

**API (also printed by `glaze_core::script::SCRIPT_API`):**

- Inputs: `in_a` (required gray input), `in_b` (optional gray input, default 0.5).
- Builtins: `u`, `v` (pixel centre in 0..1), `x`, `y` (pixel index), `size` (resolution in pixels), `pi`, `tau`.
- Functions: `sin cos tan asin acos atan atan2 abs sqrt floor ceil round fract frac log exp sign min max pow step smoothstep clamp mix lerp hypot sample_a(dx,dy) sample_b(dx,dy)`. `sample_a`/`sample_b` read a wrapped neighbour input at an offset in pixels.
- Syntax: `let name = expr;`, `name = expr;`, `if (cond) { ... } else { ... }`, `while (cond) { ... }`, `return expr;`, `//` and `#` line comments.
- Limits: script text up to 4096 characters, nesting up to 48, up to 512 statements and 256 `while` iterations per pixel. The result is clamped to 0..1.

Syntax errors are validation errors on parameter `script`; runtime errors (unknown name, bad call, division by zero, limits) are evaluation errors attached to the node and the `script` parameter. Errors appear in the node canvas as a red `ERROR` badge, in the inspector error banner, in the Script panel, and in the linked error list. The node never runs arbitrary code, files or network access.

### Volume panel and volumetric nodes

Open `--view volume` on `examples/materials/v220_volumetric.glaze`. The left panel lists the volumetric and mesh AO nodes (`volume_noise`, `volume_sphere`, `volume_fog`, `mesh_ao`) with their parameters, and the 3D viewport previews the material on a displaced mesh. The three volumetric nodes are deterministic tileable generators: they sample 3D fields and output normal gray/color maps that feed material graphs and the 3D preview.

`mesh_ao` (Post) bakes horizon-sampled ambient occlusion from the tile-wrapped height-field mesh with radius, strength and sample controls. It works from the height field of a material, not from arbitrary imported 3D mesh files.

### Queue shared secret and optional TLS

Generate a self-signed certificate and key for tests or a small trusted deployment:

```bash
glaze queue cert --out out/queue-cert --host localhost
export GLAZE_QUEUE_SECRET='choose-a-strong-secret'
glaze queue run examples/queue/jobs.json --workers 2 --json \
  --tls-cert out/queue-cert/cert.pem --tls-key out/queue-cert/key.pem \
  --tls-ca out/queue-cert/cert.pem
```

Start remote workers with the same secret and CA:

```bash
glaze queue worker --coordinator 127.0.0.1:47800 --id remote-1 \
  --secret "$GLAZE_QUEUE_SECRET" --tls-ca out/queue-cert/cert.pem
```

A wrong or missing secret is refused before any task is sent (`invalid shared secret`), with a non-zero worker exit and a clear error. `--secret` and `--tls-ca` also read `GLAZE_QUEUE_SECRET` and `GLAZE_QUEUE_TLS_CA`; `--tls-server-name` overrides the checked server name (fallback `GLAZE_QUEUE_TLS_SERVER_NAME`). Without TLS flags the queue stays plain TCP with no authentication, as before.

**Encryption notes, stated plainly:** with TLS on, credentials, task JSON (including document JSON) and tile pixel payloads are encrypted in transit, and workers verify the coordinator certificate against the supplied CA and name. With TLS off (default), all of that including the shared secret in the `Hello` message is plain TCP and not encrypted. Queue state and output files at rest are not encrypted. There is no worker authorization beyond the shared secret, no certificate rotation or revocation, and no TLS client certificates.

### v2.2.0 limits

- `mesh_ao` works on the height-field mesh, not arbitrary imported 3D mesh files. `.sbs` and `.sbsar` import is not supported.
- `pixel_script` has no arrays, pointers, file/network access or vector types and is bounded by the limits above.
- Queue encryption covers only the TLS transport. State/output files are not encrypted at rest; plain mode is unencrypted including the shared secret; no cert rotation/revocation or client certificates; no priority or heartbeat reconnection.
- No hardware GPU was available; all v2.2.0 measured numbers come from VM `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, llvmpipe on CPU). See [BENCHMARKS.md](BENCHMARKS.md).

## 22. Mesh AO, Designer filters, engine presets and queue hardening (v2.3.0)

- **Mesh AO panel (`--view meshao`).** Enter a Wavefront OBJ path (example: `examples/meshes/v230_notched_block.obj`), choose samples (4..256), distance and bias, press **Bake AO**, then inspect the AO map, vertex/triangle/occlusion statistics and the imported mesh rendered with the baked AO in the 3D viewport. The height-field path stays the fast mode (`mesh_ao` `mode=height_field`, the default); `mode=mesh` uses `mesh_path`. FBX is not supported.
- **Filters panel (`--view filters`).** Pick any of `auto_levels`, `histogram_scan`, `distance` (switch between the `out` distance and `angle` outputs), `flood_fill`, `flood_fill_random_grayscale`, `warp`, `value_processor` or `splatter_circular`; the panel renders a live preview and exposes its parameters.
- **Export presets.** The Export dialog lists the Unreal ORM, Unity metallic-smoothness and glTF metallic-roughness output files, the green-channel flip note, `preset.json`, and a toggle for exporting the displaced OBJ mesh next to the maps. `glaze preset` does the same from the CLI.
- **Queue panel.** Shows job priority, the stale-worker heartbeat timeout (default 5000 ms), how many workers were stopped and a **Drain** action that finishes the remaining jobs and stops workers. Queue files, state and job inputs/outputs at rest are not encrypted.
- **Examples:** `examples/materials/v230_filters.glaze`, `examples/materials/v230_mesh_bake.glaze`, `examples/nodes/auto_levels.glaze` (and the other new nodes), `examples/renders/v230_*.png`.

See [EXPORT.md](EXPORT.md), [BATCH.md](BATCH.md), [CLI.md](CLI.md), [NODES.md](NODES.md), [MCP.md](MCP.md) and [releases/v2.3.0.md](releases/v2.3.0.md).

## 23. Texture-set bake, queue auth fields and capture guard (v2.4.0)

- **Bake panel (`--view bake`).** Pick a preset (Draft 256, Game 512, Hero 1024, Film 2048), a format (PNG, EXR or Both) and a normal convention (OpenGL or DirectX), then press **Bake** (the panel bakes the current material once when it opens). It shows the basecolor preview, each map's PNG/EXR byte size, and the evaluation, encode and total milliseconds from the bake report. Output files land in the listed output folder with `bake.json`.
- **Queue auth fields (`--view queue`).** Enter a shared secret and an auth token, set retry attempts (1..100) and backoff base in ms, then start or drain the queue. The badges show whether the auth token is on and the retry/backoff setting. Queue data at rest and plain-TCP traffic stay unencrypted: use TLS (`glaze queue cert`) for remote workers.
- **CLI:** `glaze bake examples/materials/enamel_paint.glaze --out out/enamel_bake --preset hero --json`; `glaze queue worker --coordinator ADDR --id w1 --secret S --auth-token T --tls-ca cert.pem`.
- **CI capture guard:** `scripts/capture-shot.sh out.png <command...>`; tests with `bash scripts/test_capture_guard.sh`.

See [EXPORT.md](EXPORT.md), [BATCH.md](BATCH.md), [CLI.md](CLI.md), [API.md](API.md) and [releases/v2.4.0.md](releases/v2.4.0.md).

## v2.5.0 quick guide

- **Image input node.** Add the `image` node, set `path` to a PNG, TIFF or EXR file and pick `color_space` (`srgb` or `linear`) and `wrap` (`tile` or `clamp`). Its `color`, `gray` (linear luma) and `alpha` outputs work anywhere a node output is accepted. The editor `Image` view (`--view image`) shows the file preview, detected format/bit depth/channels and lets you edit and apply the parameters; MCP `glaze_set_image_path` sets or clears the path. `examples/materials/v250_image_input.glaze` is a ready example.
- **Channel pack.** Open the `Channel Pack` view (`--view channel-pack`) to pick R/G/B/A sources (map names or `node:port`), invert channels and choose 8 or 16 bits, then Save to document. The pack is stored in `.glaze` format v5, renders live in the preview, exports automatically as the `packed` map and has CLI `glaze channel-pack` plus MCP `glaze_render_channel_pack`/`glaze_set_channel_pack`. `examples/materials/v250_channel_pack.glaze` shows a saved 16-bit pack.
- **Bake to mesh UVs.** Open the `Bake to mesh UVs` view (`--view meshbake`), choose an OBJ mesh (and an optional low-poly cage OBJ and offset), size and padding, then Bake. The panel shows the basecolor atlas, coverage percentage, covered and dilated pixel counts, timing and the five output files. CLI: `glaze bake-mesh`; MCP: `glaze_bake_mesh_uv`. FBX is not supported.
- **Import.** `glaze import <material.gltf|.usda> --out imported.glaze` now wires recorded texture paths into `image` nodes and unpacks ORM through `channel_split`, so the imported material validates and evaluates immediately.


## v2.6.0 quick guide

- **Plugin packs.** `glaze plugins pack-import <pack-dir> --library .glaze-library`
  validates a pack (materials, group presets, node presets and plugin specs) strictly
  and loads its plugins; `glaze plugins pack-export <pack-id> <out-dir>` writes a
  portable folder with deterministic sorted files; `glaze plugins pack-list` shows the
  registry with each pack's version, source, enabled state and each plugin spec's
  loaded or skipped state with the reason. In the editor open **Plugins** (`--view
  plugins`): the **Plugin packs** section lists the registry and has **Import pack...**,
  **Export** and **Reload registry** actions.
- **Layer flatten.** In the editor Layers panel click **Flatten** to replace the stack
  with one baked material node; CLI `glaze layer flatten <file> --out <flat>` and MCP
  `glaze_flatten_layers` do the same. Rendered and exported maps are byte-identical
  before and after flatten.
- **Relative image paths.** Open `examples/materials/v260_image_relative.glaze` in the
  Image view (`--view image`): the path `../textures/v250_pattern.png` resolves from
  the project file (with a working-directory fallback), the panel shows the resolved
  path, and saving keeps it relative. A missing image error names the node and path.
  Multiple image nodes that read the same file decode it once per evaluation run
  (`glaze eval --json` shows `image_decodes` and `image_cache_hits`).
- **Benchmarks.** `bash scripts/bench_v260.sh` writes `benchmarks/v260.json` and prints
  a table; see [BENCHMARKS.md](BENCHMARKS.md) for the measured numbers on VM `nei3k2ikg0`.

## v2.7.0 quick guide

- **4096 px on a small machine.** `glaze render <file> --size 4096 --out <dir>` uses
  streaming+tiled evaluation at 2048 px and above; `GLAZE_EVAL_STREAMING=1` forces it and
  `0` keeps the single pass. v2.7.0 moves material and layer outputs instead of cloning
  them and streams the 2x2 tiled preview, so the three heaviest built-in presets render at
  4096 px with about 5.0 GiB peak RSS instead of about 7.1 GiB in v2.6.0. Every map stays
  byte-identical to the single pass (SHA-256 checked in tests and the benchmark).
- **Read the memory report.** `glaze render`, `glaze export`, `glaze preset` and
  `glaze eval` print `Memory: streaming+tiled mode: N intermediate buffer(s) released,
  0 retained of N output(s), final maps M MiB, P MiB peak process RSS`. `glaze eval --json`
  adds a `memory` object with the same fields; the editor Settings panel has a
  Memory-aware evaluation section with the current process peak RSS on Linux.
- **Batch panel resume and logs in the editor.** Open the Batch tab (or
  `glaze-app --view batch`). Use **Browse** to pick a job manifest, tick **Resume
  finished jobs**, tick **Write per-job logs** and pick a **Log folder** with Browse or
  **Default**. The panel shows the resolved log folder and whether a previous report
  exists; Start refuses to run when the job file is missing or the log folder is a file.
  `glaze-app --batch-resume --batch-log-dir <DIR>` starts the panel in that state.
- **Image path help.** The Image panel details box now states that relative paths resolve
  against the project folder first, then the working directory, matching the CLI and
  `glaze validate`.
- **Screenshots and benchmark.** Showcase captures `batch-resume-{dark,light}`,
  `image-help-{dark,light}` and `settings-memory-{dark,light}` at 1440x900;
  `scripts/bench_v270.sh` writes `benchmarks/v270.json` (see [PERFORMANCE.md](PERFORMANCE.md)).


## v2.8.0 quick guide

- **Streamed map output.** `glaze render` at 2048 px and above (CPU device) composes every
  canonical and packed map row by row from spilled material rows and streams PNG rows
  directly to disk. No whole final f32 map buffer is allocated; output bytes stay
  identical to v2.7.0 (SHA-256 pinned in the `heavy_4096` test).
- **Image decode cache.** Image nodes reuse decoded pixels from an on-disk, content-hash
  keyed cache (default 512 MiB, `GLAZE_IMAGE_CACHE_DIR`, `GLAZE_IMAGE_CACHE_MAX_MB`).
  Run `glaze cache info` to see entries, size and folder, and `glaze cache clear` to
  remove entries. MCP clients use `glaze_cache` (`info` or `clear`). In the editor open
  **Settings** and use the **Image decode cache** section to see entries, used MiB,
  folder state, current size and cap, and **Clear cache**.
- **Queue resume.** In the editor **Queue** panel set **Log folder** (text field,
  **Browse**, **Default**), see the resolved `Logs:` path and the resume plan line
  (existing state file with ok job count, or no previous plan), and toggle **Resume ok
  jobs** just like the Batch panel. CLI flags `--queue-resume` and `--queue-log-dir DIR`
  open the panel in that state.
- **Cross-platform memory report.** `MemoryReport.peak_rss_kb` now reports real process
  high-water RSS on Linux (`VmHWM`), macOS (`getrusage` bytes to KiB) and Windows
  (`PeakWorkingSetSize` bytes to KiB); `null` only where the OS gives no value.

## v2.9.0 queue logs and spill folder

- Queue runs (`glaze queue run|drain`, distributed workers and the Queue panel) write one real log file per job
  into the log folder: `batch-logs/` next to the queue file by default, `--queue-log-dir DIR`,
  `GLAZE_QUEUE_LOG_DIR`, or the Queue panel field with Browse and Default. Each job record names its `log` path,
  `peak_rss_kb` and `memory` report; the Queue summary shows the log path and memory line beneath each job.
- Streamed spill files at 2048 px and above use `--spill-dir DIR`, `GLAZE_SPILL_DIR`, or Settings **Spill
  folder** (Browse, Default; empty means the environment variable, then the system temp folder). A path that is
  a file is refused. The run's `glaze-stream-*` subfolder is removed on drop and on error.
- Settings shows the active spill root and written/peak spill badges from the last streamed evaluation;
  `glaze eval --json` and batch/queue reports include `spill_bytes_written` and `peak_spill_bytes`.
- `glaze-app --spill-dir DIR` and `--settings-spill` set the spill folder and scroll Settings for screenshots;
  `--queue-log-dir DIR` sets the Queue panel log folder.

## v3.0.0 threads and incremental re-render

- Independent material branches run on a CPU thread pool inside one job and merge in deterministic order; every
  map and the packed map stay byte-identical to a serial run. `--threads N` (CLI or `glaze-app`), `GLAZE_THREADS`,
  the MCP `threads` argument and Settings **CPU threads** (with **Default**) choose the pool. Reports carry the
  real `threads_used`.
- The incremental node cache on disk (default cap 1024 MiB; `GLAZE_INCREMENTAL_CACHE_DIR`,
  `GLAZE_INCREMENTAL_CACHE_MAX_MB`, `GLAZE_INCREMENTAL_CACHE=0` disables) reuses unchanged branches after a small
  edit and keeps output byte-identical to a fresh render. `glaze cache info` shows both caches, `glaze cache
  clear` clears them, and Settings shows cache size, **Clear cache** and the last hit/miss/timing readout.
- Batch and Queue panels show threads used and cache reuse per job. `glaze-app --threads N`,
  `--settings-threads` scroll Settings to the new section; six 1440x900 screenshots show the controls in both themes.

## v3.1.0 live editor evaluation, shared cache and cache inspector

- Editor previews, full-resolution refines and export, preset export and channel-set export run on background
  workers. The Live evaluation panel shows wave progress, elapsed time and a **Cancel** button; a newer edit cancels
  the previous refine and its stale result is dropped. Input, panning, node dragging and panel switching stay
  responsive during 2048 and 4096 px renders.
- Every edit shows a 128 px preview immediately, then at most one refine at the project resolution after a 180 ms
  debounce. The refine reuses the shared cache for branches the edit did not touch.
- The cache inspector (toolbar stack icon or `--view cache`) lists project namespaces with entry count, size, hit
  rate and last used time, and offers **Refresh**, **Prune oldest** and **Clear this project** with a confirmation
  step and a plain result message. Up/Down selects a project and the action buttons are keyboard reachable.
  `glaze cache list|prune|clear [--project NAME] [--json]` and the MCP cache tools manage the same namespaces.
- One project cannot evict another: each namespace has its own cap. Cached output is byte-identical to a fresh
  serial render; see [CACHE.md](CACHE.md) and the measured v3.1.0 numbers in [BENCHMARKS.md](BENCHMARKS.md).
- Six 1440x900 screenshots show the cache inspector, live render progress with Cancel and the ladder preview in
  both themes.


## v3.2.0 prompt to graph and the Design panel

- The local recipe engine is offline, deterministic and not a language model. It maps a material name or short description (for example `rusty iron plate`, `wet slate roof`, `worn brass`, `painted wood`) to a valid editable graph plus variants that differ by seed, noise family and wear amount. Unknown prompts fall back to a stated closest recipe and still build a valid graph. Full details and limits: [PROMPTS.md](PROMPTS.md).
- CLI: `glaze design "<prompt>" [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]`. MCP: `glaze_design` and `glaze_list_design_recipes`.
- Editor: open the **Design** tab in the toolbar or start with `glaze-app --view design` (optionally `--design-prompt "<prompt>"`). The panel has a prompt box, seed and variants controls, quick examples, real variant thumbnails, and empty, loading, error, done and fallback states. Use **Previous variant** / **Next variant** or click a card to select; **Insert as new project** uses the variant as a new unsaved project and **Replace current graph** keeps the current project name and path. Both are one undo step (Ctrl+Z restores the previous project or graph).
- The panel fits 1440x900 and 1280x800 and follows the Primer light and dark themes with Octicons only. Showcase captures `design-{empty,loading,error,done,fallback,inserted}-{dark,light}` at 1440x900.

## v3.3.0 custom recipes, blends, batch design and Design panel tabs

### Recipes CLI

```sh
glaze recipes list [--json]
glaze recipes validate <path>
glaze recipes install <path>
glaze recipes remove <id>
glaze recipes export <id> --out DIR
```

`install` validates first and copies to the active `recipes/` folder (`GLAZE_RECIPES_DIR` overrides it). Bad recipe files are listed with their reasons and skipped. Built-ins export as `<id>-template.json`; remove refuses built-ins. See [RECIPES.md](RECIPES.md).

### Blends

Prompts that name two materials with `with`, `and`, `plus`, `over`, `onto`, `blend`, `mixed` or ` + ` build a layered stack with a real blend mask through the layer system. Examples: `rusty iron with brass rivets`, `wet slate with moss`, `worn leather with painted trim`. If the second material is unknown, the output says `Cannot blend ...` and uses the closest single recipe.

### Batch design

```sh
glaze design --file prompts.txt --out DIR --variants 3 --seed 1 --render --size 512 --json
```

One prompt per line; blank lines and `#` comments are skipped. Output: `pNN-<slug>/variant-N.glaze`, `pNN-<slug>/design.json`, optional `pNN-<slug>/variant-N/` renders, and `DIR/design-report.json` with status (`done`/`fallback`/`failed`), recipe, fallback flag, blend details, variant metadata, per-prompt wall seconds and SHA-256 hashes. Reruns of projects, manifests and renders are byte-identical; report timing fields differ.

### Design panel

Open with the Design toolbar tab or `--view design`. Tabs:

- **Generate** — prompt box, variants, thumbnails, Insert/Replace, star rating and **Save variant to library**.
- **Compare** — up to three 1024 px lit previews side by side.
- **Queue** — multi-prompt queue with queued/working/done/fallback/failed rows, **Stop** and **Open** per finished row.
- **Recipes** — searchable browser with built-in and user-supplied badges and **Use prompt**.

## v3.4.0 quick guide: Save as recipe, Blend panel and recipe packs

### Save as recipe

Open the Design panel (**Design** toolbar tab or `--view design`) and stay on **Generate**. The **Save as recipe** card under the quick prompts writes the current editor graph into the active recipes folder as a `glaze-recipe` v1 JSON file. Enter a name (required) and optional comma-separated keywords, then choose **Save as recipe**. The success notice names the recipe id, node/link/layer counts and written path. An empty name or an invalid graph shows a plain danger notice and writes nothing.

The saved file contains name, description, keywords, every node with literal parameter values, every link, every layer and a `params` block (`seed`, `resolution`, scale and wear). Install it with `glaze recipes install path/to/<id>.json` or use **Recipes** in the Design panel; building it from the installed file gives the same graph and byte-identical rendered maps as the source graph. The same save is available as `glaze recipes save graph.glaze --name "..." [--id ...] [--keywords ...] --dir recipes --json`.

### Blend panel

Open the Design panel and choose the **Blend** tab (or `--view design --design-state blend --design-prompt "rusty iron with brass rivets and worn leather"`). The panel shows one row per material:

- **Base row** — the unmasked bottom material with weight 1.00 and mode `normal`, marked **base**.
- **Layer rows** — one per later material, each with a **MASK** combo (grayscale node outputs such as `blend_mask`, `blend_mask_2`, ...), a **WEIGHT** slider from 0.00 to 1.00 and a **MODE** combo with the eight layer blend modes.

Each edit applies immediately to the editor graph as one undo step. Use the **Undo** and **Redo** buttons in the panel or Ctrl+Z / Ctrl+Shift+Z; the undo-depth badge shows the current stack depth. The header shows row count, material count, a **fallback row** badge when relevant and a plain warning notice for a fallback prompt. Empty, loading, error, fallback and fallback-row states are all covered. The panel fits 1440x900 and 1280x800 and uses Primer tokens and Octicons only in light and dark.

Three- and four-material prompts build a masked stack: `rusty iron with brass rivets and worn leather` (3 materials), `wet slate, moss and copper trim` (3) and `rusty iron with brass rivets, wet slate and copper trim` (4).

### Recipe packs

```sh
# Pack recipes into one zip with pack.json
glaze recipes pack recipes/moss.json recipes/terracotta.json --out studio-pack.zip --name "Studio Set" --json

# Validate and install every recipe from the pack
glaze recipes unpack studio-pack.zip --dir recipes --json
```

MCP clients can call `glaze_export_recipe_pack` (`files`, `out`, optional `name`) and `glaze_install_recipe_pack` (`path`, optional `dir`). A pack with a bad manifest is rejected and names `pack.json`. A pack with a missing, duplicate or invalid recipe is rejected and names the entry. Nothing is written when validation fails.

## v3.5.0 quick guide: Variations, seam proof and export presets

### Recipe variations

Open the Design panel and choose **Recipes**. Select a recipe, set **COUNT** and **SEED**, then choose **Run**. The **Variations** section writes four (or the chosen count of) deterministic `.glaze` variations and shows up to four 512 px previews side by side. **Save variation to library** saves the selected variation as a real library project with a thumbnail and rating. Empty, working, error and done states are explicit; `--design-state variations-empty|variations-working|variations-error|variations-done|variations-saved` drives screenshots and smoke tests.

```sh
glaze recipes vary recipes/moss.json --count 4 --seed 1 --out out/moss-variations --render --json
glaze recipes vary recipes/moss.json --count 4 --seed 1 --out out/moss-variations --render --resume --json
```

The same seed and count produce byte-identical files in every `variation-NN` folder. `--resume` skips a variation only when every recorded file still matches its SHA-256. Only parameters declared in the recipe `variations` block are perturbed (plus the deterministic variation seed). MCP: `glaze_recipe_variations`.

### Seam proof

`glaze check seam PROJECT --size N [--maps basecolor,height,...] [--threshold T] [--json]` wraps each exported map, compares the last column with the first column and the last row with the first row, and reports per-map and overall mean absolute error, max absolute error, percentage of boundary pixels over the threshold and a pass/fail result. Default threshold is `0.06`; a map passes when its mean absolute wrap error is at or below the threshold. A non-tiling graph fails and exits non-zero. MCP: `glaze_check_seam`.

The editor status bar has a **Seam** row with a green pass or amber warning state. Click it (or Tab to it and press Enter/Space) for per-map details and the overall result; Escape closes the popover. `--seam-state pass|fail|details|fail-details` drives screenshots and smoke tests.

### Export presets

The Export dialog has an **Export presets** section above the destination fields:

- Choose a preset in the dropdown to load its target, format, bit depth, size, map selection and normal convention.
- Choose **Save preset...**, enter a name and choose **Save** to store the current settings in the project. Duplicate names and invalid settings show an inline error.
- Choose **Delete** to remove the selected preset from the project.

CLI `glaze export-preset list|save|apply|remove` and MCP `glaze_list_export_presets` / `glaze_save_export_preset` / `glaze_apply_export_preset` / `glaze_remove_export_preset` manage the same presets. The project file format is now v6; `glaze migrate` and normal loading migrate v1-v5 files losslessly and `export_presets` is added when saved.

## v3.6.0 curve editor and graph tools

### Visual curve editor

Select a curve, path or Bezier node to open its editor at the top of the inspector: `curve_gradient.curve`, `curve.points`, `curve_remap.points`, `value_processor.curve_r/g/b/a` (choose the channel), path lists (`spline.points`, `curve_spline.points`, `path_gradient.points`, `path_scatter.points`, `spline_warp.path`, `shape_path.path`) and the four cubic handles of `bezier_curve`.

- **Drag** a point to edit it; one completed drag is one undo step.
- **Double-click** empty canvas to add a point; **right-click** a point or press **Delete** to remove it (minimum two points).
- Hold **Shift** while dragging or adding to snap to the 0.1 grid; arrow keys nudge the selected point (Shift+arrows move by 0.1).
- **Reset** restores the declared default points. **Presets** offers Linear, Ease-in, Ease-out, S-curve and Spike for graph curves.
- The **Values** field keeps exact text entry available (`0,0;0.5,0.5;1,1`). Invalid or out-of-range text shows an inline error naming the failing index, keeps the last valid project value and is not applied until fixed. Empty, default, edited, invalid-text and out-of-range states all have explicit messages.
- Curve validation is strict: unsorted x, duplicate x, fewer than two points and values outside 0..1 are rejected. The CLI, MCP server and editor use the same validator; old valid `.glaze` projects load unchanged.

### Graph menu

The top toolbar **Graph** menu has three commands, each keyboard reachable:

- **Tidy graph** opens a confirmation naming the node count, layer count, moved count and node ids; confirming repositions nodes by dependency depth and records one undo step.
- **Find unused nodes** opens a read-only list of nodes that feed no material or channel output, or a success notice when every node feeds an output.
- **Collapse to group** opens a confirmation naming the selected nodes and external link count and lets you edit the group name; confirming wraps the selection into one group, reconnects links and exposes ports as one undo step. Select nodes in the Groups panel or on the canvas first.

The same operations are available as `glaze graph tidy|unused|collapse` and MCP `glaze_graph_tidy` / `glaze_graph_unused` / `glaze_graph_collapse`. The top toolbar was also tightened so all controls fit at 1440 px without overlap.

## v3.7.0 quick guide: Node previews, levels editor and map histograms

### Canvas node previews

Every node card on the Graph canvas draws a small live preview of its main output. The default size is 96 px. Use the **Previews** menu in the Graph header to choose **64 px**, **96 px**, **128 px** or **Off**. Previews reuse the incremental node cache, so an unchanged graph shows cached images without re-evaluating; edits are debounced by 70 ms and the UI throttles submits by 90 ms, drops stale results and cancels old work. Cards show loading, error, no-output and disabled states explicitly. Previews sit below the port rows and fit 1440x900 and 1280x800.

### Levels and histogram editor

Select `post_levels`, `levels`, `auto_levels` or another level-remapping node. The inspector opens first and shows **Levels editor** with a real-pixel histogram of the connected input computed from 128 px pixels; it updates when the upstream input changes. Drag the black, white and gamma handles, or type exact values in the numeric fields. **Auto levels** sets the range from input percentiles, **Reset** returns to defaults, and each completed drag is one undo step. An unconnected or empty input shows a plain state with no bars.

### Map histograms

```sh
glaze histogram examples/materials/brick_wall.glaze --map height --bins 32
glaze histogram examples/materials/brick_wall.glaze --map basecolor,roughness --bins 64 --json
```

CLI `glaze histogram` and MCP `glaze_map_histogram` return bin counts, min, max, mean and median per map from real rendered pixels. The editor preview panel shows the same 32-bin histogram and statistics under **Live preview** for the map chosen in the map picker; **2x2 tiled** sits below the lit preview. Screenshots `v370-previews`, `v370-levels` and `v370-histogram` in dark and light show each surface.

## v3.8.0 quick guide: Flatten stack and free-form group editing

### Flatten a layer stack

Open a layered material (for example `painted_metal`, `engine_trim`, `laminated_floor` or `layered_stone_wall`) and open the **Layers** panel. The **Flatten stack** button below the panel header merges the layer stack into plain wired nodes: one `layer_blend` per active layer, a `normal_from_height` helper where needed and one final `material` node. The success notice reports layer count, node counts and connection counts before and after plus pruned nodes, and the canvas shows the new chain. This is one undo step; Undo brings the full layer stack back. A stack with no layers or with `baked_material` layers shows a danger notice explaining the refusal and leaves the project unchanged. The same operation is `glaze layers flatten FILE [--out FILE] [--json]` and MCP `glaze_flatten_stack`. Every map is byte-identical before and after at 64 and 512 px.

### Edit inside a group definition

Open **Groups**, then **Open** a group instance (or double-click it on the canvas) to enter the nested view. Move, connect, disconnect, add and delete nodes directly on the canvas: each edit is saved into the definition and changes every instance, one undo step per edit. Instance parameter values stay on their own instances. Delete an exposed internal node to remove its exposed port/parameter and the parent wires or overrides that used it. Group flatten after an edit still matches byte for byte. See [LAYERS.md](LAYERS.md) and [GROUPS.md](GROUPS.md); screenshots `v380-flatten-before`, `v380-flatten-after`, `v380-flatten-refused` and `v380-group-edit` show each surface in dark and light.


## v3.9.0 quick guide: Node profiler

Open the **Profiler** tab on the editor toolbar (or start with `--view profiler`). Pick a resolution (64, 128, 256 or 512 px; default 128), then press **Run profile** or press `R`. Profiling runs the real CPU evaluator on a background thread with a timing collector; the project is not edited or saved, and the maps render byte-identically with and without profiling (the pinned map hashes are checked on every run).

When the run finishes, the **Graph total**, **Parallel share**, **Node total**, **Evaluated** and **Cache hits** cards summarise the pass. The **Hotspots** card lists the top nodes by wall time with their share of summed evaluated node time and a plain suggestion line built only from measured times and direct graph connections (for example, a heavy node with no graph inputs does its own work; a heavy node fed by a cheap input is called out as such; nodes whose evaluated inputs add at least half of their time say to look upstream). The per-node table lists every node with order, id, type, wave, time, a share bar and evaluated/cached state. Click any column header or press `1` to `7` to sort; the arrow shows the active direction. Hot nodes use the Primer attention highlight; click a row or use `Up`/`Down` to select it. Cached rows report zero node time and count as cache hits.

The panel covers empty (no profile yet), working (evaluating), error (failed run with a clear message and **Try again**) and done states in light and dark themes, and fits 1440x900 and 1280x800. Keyboard: `R` runs the profile, `1`-`7` sort columns, `Up`/`Down` select a row and `Esc` closes the panel. The same report is available headlessly with `glaze profile PROJECT [--size N] [--map M] [--top N] [--json]` and MCP `glaze_profile_graph`; see [PROFILING.md](PROFILING.md). Screenshots `v390-profiler-done`, `v390-profiler-sorted`, `v390-profiler-empty`, `v390-profiler-working` and `v390-profiler-error` are committed in both themes.
