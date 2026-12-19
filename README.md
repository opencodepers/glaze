# Glaze

**Glaze is a procedural PBR material studio.** You author tileable materials as a node graph in a plain, versioned `.glaze` file. Generators, noise, filters, masks and colour nodes feed PBR output nodes; Glaze validates the graph, evaluates it deterministically to a full map set (base colour, height, normal, roughness, metallic, ambient occlusion, packed ORM), checks that every map tiles seamlessly, and renders a lit PBR preview with wgpu.

It is a native Rust application for Linux, macOS and Windows. There is no web wrapper and no Python. The same engine ships in three front ends:

- **`glaze`** — the command line tool for authoring, validating, editing layer stacks, rendering, batch jobs and benchmarks.
- **`glaze mcp`** — a built-in Model Context Protocol server (stdio, JSON-RPC 2.0) with 26 tools, so an AI assistant can build, layer, render and export materials directly.
- **`glaze-app`** — the native interactive editor window (egui on the wgpu renderer): node canvas, layers panel with blend preview, parameter inspector, live lit and 2x2 tiled previews, export interchange panel, file dialogs and an error list linked to nodes and ports.

Glaze v0.5.0 is the export interchange release. It adds engine-ready export targets (Unity URP/HDRP naming with a packed mask map, Unreal `_BC`/`_N`/`_ORM`/`_H`, glTF 2.0 metallic-roughness with a material file, USD `UsdPreviewSurface` and a generic layout), 16-bit PNG, OpenEXR half/float and TIFF output, per-map colour-space conversion, a glTF/USD material description that `glaze import` reads back into a starter project, an Export interchange panel in the editor, MCP export/material tools, and the layered `engine_trim` preset, on top of the v0.4.0 layers and post nodes, v0.3.0 masks and scattering, and the v0.2.0 editor. Read [Limits](#limits) and [docs/EXPORT.md](docs/EXPORT.md) before you rely on it.

## Showcase

All renders below are built from the thirteen shipped presets, the node demo projects and the editor by `scripts/build-showcase.sh`. They were rendered on the benchmark VM with Mesa llvmpipe (software Vulkan); no hardware GPU was used. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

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

| Engine Trim (export preset) | | |
|---|---|---|
| ![Engine Trim lit preview](examples/renders/engine_trim_lit.png) | | |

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

| Post node in the inspector | |
|---|---|
| ![Editor post node on Painted Metal](examples/renders/editor-post.png) | |

## Install

Prebuilt archives are attached to the [GitHub release](https://github.com/opencodepers/glaze/releases):

| Platform | Archive |
|---|---|
| Linux x86_64 | `glaze-v0.5.0-linux-x86_64.tar.gz` |
| macOS arm64 | `glaze-v0.5.0-macos-arm64.tar.gz` |
| Windows x86_64 | `glaze-v0.5.0-windows-x86_64.zip` |

Each archive contains `glaze`, `glaze-mcp` and `glaze-app` (`.exe` on Windows), the thirteen example `.glaze` materials, the README, the docs and the MIT licence. Verify with `sha256sum -c <asset>.sha256` or `SHA256SUMS.txt`.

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
# Explore the thirteen built-in materials
glaze presets
glaze presets --write my_materials

# Create a new project from a preset or the starter graph
glaze new demo.glaze --preset painted_metal
glaze validate demo.glaze
glaze info demo.glaze

# Browse the node library (74 node types, every one documented)
glaze nodes
glaze nodes tonemap --full
glaze nodes --category post
glaze nodes --category mask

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

# Open the native interactive editor
glaze-app
glaze-app --open examples/materials/painted_metal.glaze
glaze-app --preset painted_metal --view layers
```

In the editor: pan by dragging empty canvas or the middle mouse button, zoom with the scroll wheel, drag nodes to place them, drag from an output port to an input port to connect, drag a connected input to re-route, right-click an input to disconnect, add nodes from the palette, edit parameters in the inspector, watch the live lit and 2x2 tiled previews refresh, undo/redo with Ctrl+Z / Ctrl+Shift+Z, save with Ctrl+S, and open the Export interchange panel with Export... (or Ctrl+E). The **Layers** panel on the left lists the layer stack and lets you add a layer, select one (the canvas selects its material node), rename it, change blend mode, opacity and mask, toggle mute (`M`) and solo (`S`), reorder it with `^`/`v`, delete it, and choose a blend preview scope (composite, base only, or base plus the first N layers). The error list at the bottom links each validation or evaluation error to its node and port with a Locate button.

`glaze-app --preset painted_metal --view layers --size 1280x800 --screenshot editor.png` runs the same window non-interactively for smoke tests and screenshots (on headless Linux wrap it in `xvfb-run -a -s "-screen 0 1280x800x24"`).

`glaze render` keeps the v0.4.0 behaviour and bytes: `basecolor.png` (8-bit sRGB RGB), `height.png`, `roughness.png`, `metallic.png`, `ao.png` (linear grayscale, 8 or 16 bit), `normal.png` and `orm.png` (linear RGB, 8 or 16 bit), `preview_tiled.png` (2×2 base colour), `manifest.json` (file list, fingerprints, conventions), and `preview_lit.png` unless `--no-previews` is given. ORM packs R = AO, G = roughness, B = metallic. Normal maps use the OpenGL convention by default; `--normal directx` flips green. `glaze export` is the new interchange path (see [docs/EXPORT.md](docs/EXPORT.md)) and writes the target's files and export manifest without previews.

## Features in v0.5.0

- **Image export upgrade:** `glaze export --format png8|png16|exr-half|exr-float|tiff8|tiff16` writes PNG 8/16-bit, OpenEXR half and float, and TIFF 8/16-bit for every map, with deterministic bytes. `--color-space auto|linear|srgb` applies per-map conversion on the way out; `auto` encodes basecolour and AO as sRGB and leaves height, normal, roughness, metallic and ORM linear. The legacy `glaze render` 8-bit PNG path is byte-identical to v0.4.0 for two pinned presets.
- **Engine targets:** `glaze export --target generic|unity|unreal|gltf|usd --out DIR [--maps ...] [--material]`. Unity: `T_<Name>_BaseColor`, `_Normal` (OpenGL), `_Height`, `_ORM` and a packed `_MaskMap` (HDRP layout R=metallic, G=AO, B=detail mask 0, A=smoothness). Unreal: `T_<Name>_BC`, `_N` (DirectX), `_ORM` (R=AO, G=roughness, B=metallic), `_H` and optional individual maps. glTF: `<name>_baseColor`, `_normal`, `_orm`, `_height` plus an optional `<name>.gltf` glTF 2.0 material description. USD: `<name>.usda` ASCII `UsdPreviewSurface` referencing the exported textures. Generic: canonical map names. Every target writes `manifest.json` (`format: "glaze-export"`) with files, colour spaces, normal convention, fingerprints and documented assumptions. See [docs/EXPORT.md](docs/EXPORT.md).
- **Material interchange and `glaze import`:** glTF material JSON and USD USDA descriptions are read back with a tested parser (`glaze import <FILE> --out <PROJECT>`), creating a valid starter `.glaze` project that keeps the imported name, texture references and factors in its description. Round trips of the material document, glTF JSON parsing and USD parsing are tested. Glaze has no image-texture node yet, so imported textures are not wired into the graph.
- **CLI:** `glaze export` (target, format, colour space, size, maps, material, normal, json) and `glaze import` (material description to starter project, name, json); all previous commands including `render` keep working.
- **MCP:** four new tools in the `glaze_` style: `glaze_list_export_targets`, `glaze_export_interchange`, `glaze_read_material` and `glaze_import_material` (26 tools total), with regenerated `docs/MCP.md` and tests.
- **Editor Export interchange panel:** destination, target, format, colour space, map size, normal convention, material checkbox, map checkboxes, previews and a live preview of the file names it will write. The panel uses the same target export path as the CLI. Real screenshots `editor-export.png` and `editor-export-panel.png`.
- **`engine_trim` preset (new in v0.5.0):** a layered material (brushed alloy base with map splitter, chipped burnt-orange paint layer masked by edge wear, multiply cavity grime) with a post chain, built for game-engine export and checked in every target.
- **Material layers (format v2):** a layer stack stored in `.glaze` as `layers`. Each layer references a `material` node; the nodes upstream of that material are the layer graph. The layer that no layer references is the base material. Each layer has an id, name, blend mode (`normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min`, `height`), opacity 0..1, optional mute/solo and optional gray-output blend mask `{from_node, from_port}`. Layers blend in stack order across all seven maps: colour and data channels per mode with opacity × mask, normals mixed as decoded vectors and renormalised, ORM repacked at the end. `height` derives its weight from the layer height difference (`0.5 + (layer_height − base_height) × 2`, clamped) and then mixes normally.
- **Format migration:** format v1 files open unchanged with an empty layer stack and are written as version 2 on the next save; v1 files that declare layers are rejected by validation, and newer versions still report `E_VERSION` before field parsing. See [docs/FORMAT.md](docs/FORMAT.md).
- **Post-processing and finishing nodes (`post` category, 8 nodes):** `post_levels` (levels, gamma and contrast), `box_blur` (wrapping separable box blur), `finish_sharpen` (thresholded unsharp mask), `normal_from_height` (OpenGL-convention normal with optional detail height), `ao_from_height` (wrapped-blur cavity AO), `color_grade` (temperature, tint, saturation, contrast, lift, gain), `tonemap` (exposure plus Reinhard, ACES or filmic curve) and `map_splitter` (base colour + height + optional roughness/metallic/AO to the canonical seven-map set: basecolor, height, normal, roughness, metallic, ao, orm). Existing nodes such as `curve_remap`, `levels`, `blur`, `sharpen`, `hsv`, `pbr_normal` and `ambient_occlusion` remain available for finishing chains. Every new output is tiled and tested.
- **Three new layered presets (new in v0.4.0):** `painted_metal` (brushed steel base with map splitter, chipped teal paint layer masked by edge wear, and multiply cavity grime), `layered_stone_wall` (edge-worn flagstone base with a lapped smaller-stone layer blended in `height` mode through a band mask) and `laminated_floor` (plank and grain base with box-blurred lacquer and sheen overlay layers).
- **Editor layers panel:** add, select, rename, reorder, mute, solo and delete layers; edit blend mode, opacity and mask; layer blend preview scope; post nodes appear in the palette and work in the node editor and inspector. Layer graphs are edited on the same canvas by selecting the layer (its material node and upstream graph are ordinary nodes).
- **CLI and MCP:** `glaze layer list|add|remove|reorder|set` edits layer stacks; MCP gains `glaze_list_layers`, `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer` (five layer tools added; the v0.5.0 total is 26 tools). Post nodes work through the existing node, connect and parameter tools.
- **Native interactive editor (`glaze-app`):** egui 0.29 on eframe's wgpu renderer, no web wrapper and no Python. Node canvas with pan/zoom, node placement and selection, connection editing and a searchable node palette; per-node parameter inspector; live lit preview and 2x2 tiled preview (all seven maps, OpenGL/DirectX normals) that refresh when the graph or a parameter changes; undo/redo, dirty tracking, new from starter or preset; native open/save file dialogs; Export interchange panel with target, format, colour space, map size, maps, destination, material, previews and file-name preview (v0.5.0); error list linked to nodes and ports. Supported on Linux, macOS and Windows.
- **Workspace crates:** `glaze-core` (graph, layers, node library, evaluation, export, tiling, graph drawing), `glaze-render` (wgpu 22 lit preview and thumbnails), `glaze-cli` (binary `glaze`), `glaze-mcp` (library and binary `glaze-mcp`), `glaze-app` (editor document model plus the native editor binary).
- **`.glaze` project format:** versioned JSON (`"format": "glaze"`, `"version": 2`), strict validation with stable error codes, helpful node/port/parameter messages and a clear "upgrade Glaze" message for newer files. See [docs/FORMAT.md](docs/FORMAT.md).
- **Typed graph:** `gray` and `color` ports, cycle detection, missing input and type mismatch checks. A `gray` output can feed a `color` input (replicated); a `color` output cannot feed a `gray` input.
- **74 node types** in eight categories:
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
- **CLI:** `new`, `info`, `validate`, `graph`, `nodes`, `layer`, `render`, `export`, `import`, `preview`, `tile-check`, `batch`, `mcp`, `mcp-docs`, `presets`, `bench`. See [docs/CLI.md](docs/CLI.md).
- **MCP server:** 26 tools over newline-delimited JSON-RPC 2.0 (protocol `2024-11-05`), stateless and file-path based. See [docs/MCP.md](docs/MCP.md).
- **Thirteen presets** in `examples/materials/`: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`, `worn_pavement`, `terrazzo_tiles`, `deco_starburst`, `painted_metal`, `engine_trim`, `layered_stone_wall`, `laminated_floor`.
- **Showcase:** 39 preset PNG renders, 27 node demo renders, 9 real editor screenshots plus thirteen full map sets in `examples/renders/` (75 top-level PNGs), rebuilt by `scripts/build-showcase.sh`. The showcase workflow stays upload-only and never commits renders back to main.

## Repository layout

```
crates/
  glaze-core/    graph, layers, nodes, eval, image, noise, color, tile, export, graphviz, presets
  glaze-render/  wgpu offscreen lit preview shader and PNG writer
  glaze-cli/     the `glaze` binary
  glaze-mcp/     MCP server library and `glaze-mcp` binary
  glaze-app/     editor document model and native editor binary (egui + wgpu)
docs/            CLI, MCP, FORMAT, EXPORT, NODES, CHANGELOG, ROADMAP, PERFORMANCE, DECISIONS
examples/
  materials/     thirteen preset .glaze projects
  nodes/         one demo .glaze project per new v0.3.0 and v0.4.0 node (27 files)
  renders/       showcase renders and map sets
scripts/         build-showcase.sh, gen-nodes-doc.sh, bench.sh
.github/workflows/  ci.yml, release.yml, showcase.yml
```

## Testing

```bash
cargo test --workspace
```

The suite covers noise periodicity and math, image wrapping, blend math, graph validation and version handling, a golden fingerprint, all 74 node types (evaluation, determinism and seamless tiling of every output), focused tests for the v0.3.0 mask/generator/shape nodes, v0.4.0 layer evaluation, every blend mode, mask/mute/solo, format v1 to v2 migration, layer editing helpers, determinism and tiling for every new post node output, all thirteen presets (validation, evaluation, tiling, distinct fingerprints), PNG bit-depth and normal-convention layout, CLI commands against the real binary (including layer commands), the MCP stdio protocol and layer tools, the editor document model (selection, layer edits, undo/redo, error linking to nodes/ports/params, node moves), canvas transforms/layout/hit tests and the export runner. v0.5.0 adds colour-space conversion values, EXR read-back of every map with channel count and sample type for half and float, Unity and Unreal channel packing, glTF and USD material parsing and material round trips through `glaze import`, determinism of exported bytes for every format, planned file names matching written files for every target, and unchanged v0.4.0 8-bit PNG hashes for two presets. All of these run without a GPU.

The window and UI smoke tests in `crates/glaze-app/tests/ui_smoke.rs` open the real editor window, load a preset, build a graph, edit a parameter, open the layers panel and a post node, render frames and capture real screenshots. They run in the Linux CI `editor-ui-smoke` job under Xvfb with Mesa llvmpipe (software Vulkan) and skip themselves when no display is available:

```bash
xvfb-run -a -s "-screen 0 1280x800x24" \
  cargo test -p glaze-app --test ui_smoke --locked -- --nocapture --test-threads=1
```

Lit previews are also exercised by the `showcase` workflow on Mesa llvmpipe and by the benchmark run recorded in `docs/PERFORMANCE.md`.

## Limits

These are the real limits of v0.5.0. Do not assume more.

- **Editor verified only under Xvfb with software Vulkan.** The editor was run and screenshotted only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; the macOS and Windows editor binaries are built by the release workflow but were not launched on those operating systems. Release binaries are unsigned.
- **Editor previews are interactive quality.** The editor evaluates previews at up to 256 px and renders the lit preview at 320 px so edits stay responsive on the VM; final output comes from the export dialog or CLI at full size. Preview evaluation and lit rendering run synchronously on the UI thread, so large graphs can lag.
- **Editor workflow scope.** The editor has no node groups, comments, copy/paste, auto-layout or multi-select yet; node positions are stored in `.glaze` `position` fields (auto-layout is used for nodes without one). Text fields edit in place; drags coalesce into one undo step. Layer reorder uses `^`/`v` buttons, not drag and drop.
- **Layer design scope.** A layer is a reference to a `material` node in the project graph; all layer nodes share one canvas and one graph, and a layer cannot hold a separate embedded subgraph or an arbitrary single node. Blend modes are `normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min` and `height`. There is no separate normal-based blend mode: normals are mixed as decoded vectors and renormalised for every mode. There is no merge-down or flatten command; layers evaluate at render time.
- **Post-processing scope.** Finishing nodes run per-node on the CPU. Some post ideas (for example local dodge/burn or resolution-dependent grain) are not included. The preview shader's tone mapping is separate from the `tonemap` node.
- **Preview shader, not a DCC renderer.** The lit preview is a compact GGX studio shader for judging materials. It is not a path tracer and does not match Substance Designer, Unreal, Unity or Blender lighting.
- **CPU evaluation, single-threaded.** Evaluation, layer blending, filtering, tiling checks and PNG encoding run on one CPU thread. There is no GPU evaluation. 2048 px maps work but are slow; see [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Presets are procedural approximations.** The thirteen materials read clearly as brick, timber, corroded steel, concrete, twill cloth, cobbles, worn flagstones, terrazzo tiles, deco starbursts, painted metal, engine trim, layered stone and a laminated floor, and they tile, but they are stylised procedural patterns, not scans. They will not fool a look-dev artist at close range.
- **Node library scope.** 74 nodes cover generators, masks, filters, adjustments, operations, colour, post-processing and PBR output, but there are no parallax/height-blend nodes, no user-defined/plugin nodes and no library/farm yet. Those are later roadmap milestones.
- **No hardware GPU was available to test.** wgpu was exercised only on Mesa llvmpipe (software Vulkan, CPU) on the Linux benchmark VM. Hardware Vulkan, macOS Metal and Windows DX12 runs are built by CI/release workflows but were not run on real hardware in this release. The macOS and Windows archives are cross-compiled in GitHub Actions and the binaries were not run on those operating systems (the archive smoke test extracts them and runs `--version` on Linux only).
- **Format v2 is intentionally small.** Textures are square, power-of-two is not enforced (any 64–4096 px), there are no subgraphs, groups, comments, metadata blocks or embedded previews. v1 files load with an empty layer stack and upgrade on save.
- **Determinism is within one build.** Evaluation uses f32 math and deterministic ordering. Same binary and inputs give bit-identical results. Different CPUs, compilers or future Glaze versions may differ in the last bit of a float; the format version and changelog will mark deliberate node-math changes.
- **Batch mode is sequential.** `glaze batch` runs jobs one after another on one machine; there is no farm or queue yet.
- **Export interchange scope and verification.** Export targets are written by Glaze with documented naming, packing and colour-space assumptions, but **they were not opened in real Unity, Unreal Engine or USD tools** on this VM; only Glaze's own parser and independent image/JSON readers were used. No decals, baked lighting, shader graph generation, Unreal material instance/`.uasset`, FBX/OBJ, GLB/mesh, channel-packing editor, texture import-setting automation or general third-party glTF/USD import is implemented. `glaze import` creates a starter project with the imported name/texture references in its description; it does not rebuild a texture-driven node graph. PNG/TIFF/EXR files do not embed ICC profiles. See [docs/EXPORT.md](docs/EXPORT.md) for the full list.
- **No thumbnails in project files, no GLB export.**
- **Linux glibc floor.** The `glaze` and `glaze-mcp` Linux binaries need glibc 2.35 or newer; the `glaze-app` Linux binary links glibc symbols up to `GLIBC_2.39` and needs glibc 2.39 as published (for example Ubuntu 24.04).

## Documentation

- [docs/CLI.md](docs/CLI.md) — every command and option with examples
- [docs/MCP.md](docs/MCP.md) — MCP tools, protocol details, client config (generated by `glaze mcp-docs`)
- [docs/FORMAT.md](docs/FORMAT.md) — `.glaze` format v2, layers and map-set layout
- [docs/EXPORT.md](docs/EXPORT.md) — export formats, colour space, engine targets, packing, material files and limits
- [docs/NODES.md](docs/NODES.md) — node reference (generated)
- [docs/CHANGELOG.md](docs/CHANGELOG.md) — release notes
- [docs/ROADMAP.md](docs/ROADMAP.md) — milestones to v1.0.0
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) — benchmark VM and measured numbers
- [docs/DECISIONS.md](docs/DECISIONS.md) — design decisions and why

## License

MIT © 2026 Cudic. See [LICENSE](LICENSE).
