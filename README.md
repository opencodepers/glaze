# Glaze

**Glaze is a procedural PBR material studio.** You author tileable materials as a node graph in a plain, versioned `.glaze` file. Generators, noise, filters and colour nodes feed PBR output nodes; Glaze validates the graph, evaluates it deterministically to a full map set (base colour, height, normal, roughness, metallic, ambient occlusion, packed ORM), checks that every map tiles seamlessly, and renders a lit PBR preview with wgpu.

It is a native Rust application for Linux, macOS and Windows. There is no web wrapper and no Python. The same engine ships in three front ends:

- **`glaze`** — the command line tool for authoring, validating, rendering, batch jobs and benchmarks.
- **`glaze mcp`** — a built-in Model Context Protocol server (stdio, JSON-RPC 2.0) with 17 tools, so an AI assistant can build and render materials directly.
- **`glaze-app`** — the native interactive editor window (egui on the wgpu renderer): node canvas, parameter inspector, live lit and 2x2 tiled previews, export dialog, file dialogs and an error list linked to nodes and ports.

Glaze v0.3.0 is the masks, generators and scattering release. It adds nine dedicated mask nodes, ten new pattern and shape generators, and three new presets built with them, on top of the v0.2.0 editor and v0.1.0 graph core. Read [Limits](#limits) before you rely on it.

## Showcase

All renders below are built from the nine shipped presets, the new-node demo projects and the editor by `scripts/build-showcase.sh`. They were rendered on the benchmark VM with Mesa llvmpipe (software Vulkan); no hardware GPU was used. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

| Brick Wall | Wood Planks | Rusted Metal |
|---|---|---|
| ![Brick Wall lit preview](examples/renders/brick_wall_lit.png) | ![Wood Planks lit preview](examples/renders/wood_planks_lit.png) | ![Rusted Metal lit preview](examples/renders/rusted_metal_lit.png) |

| Concrete | Fabric Weave | Cobblestone |
|---|---|---|
| ![Concrete lit preview](examples/renders/concrete_lit.png) | ![Fabric Weave lit preview](examples/renders/fabric_weave_lit.png) | ![Cobblestone lit preview](examples/renders/cobblestone_lit.png) |

| Worn Pavement | Terrazzo Tiles | Deco Starburst |
|---|---|---|
| ![Worn Pavement lit preview](examples/renders/worn_pavement_lit.png) | ![Terrazzo Tiles lit preview](examples/renders/terrazzo_tiles_lit.png) | ![Deco Starburst lit preview](examples/renders/deco_starburst_lit.png) |

Each preset has a map set, a 2×2 tiled preview and a node graph drawing in `examples/renders/`:

- `examples/renders/<preset>_lit.png` — lit PBR preview (768×768, wgpu shader, 2×2 tiled maps)
- `examples/renders/<preset>_tiled.png` — 2×2 tiled base colour (1024×1024)
- `examples/renders/<preset>_graph.png` — node graph illustration
- `examples/renders/<preset>/` — the full 512×512 map set, manifest and previews
- `examples/renders/node_<id>.png` — 2×2 tiled preview of the demo project for each of the 19 new v0.3.0 nodes (`examples/nodes/<id>.glaze`)

![Brick Wall 2x2 tiled base colour](examples/renders/brick_wall_tiled.png)

![Brick Wall node graph](examples/renders/brick_wall_graph.png)

### Editor screenshots

These are real frames captured by the `glaze-app` window under Xvfb with Mesa llvmpipe (software Vulkan on Linux; no hardware GPU and no real macOS or Windows run). They are rebuilt by `scripts/build-showcase.sh` and the showcase workflow.

| Editor open | Node edit |
|---|---|
| ![Editor open with Brick Wall](examples/renders/editor-open.png) | ![Editor with an edited node](examples/renders/editor-node-edit.png) |

| Export dialog | Error list linked to a node and port |
|---|---|
| ![Export dialog](examples/renders/editor-export.png) | ![Editor error list](examples/renders/editor-errors.png) |

| Masks in the editor (Worn Pavement) | Scatter and tiles in the editor (Terrazzo Tiles) |
|---|---|
| ![Editor with mask nodes](examples/renders/editor-masks.png) | ![Editor with tile and scatter nodes](examples/renders/editor-scatter.png) |

## Install

Prebuilt archives are attached to the [GitHub release](https://github.com/opencodepers/glaze/releases):

| Platform | Archive |
|---|---|
| Linux x86_64 | `glaze-v0.3.0-linux-x86_64.tar.gz` |
| macOS arm64 | `glaze-v0.3.0-macos-arm64.tar.gz` |
| Windows x86_64 | `glaze-v0.3.0-windows-x86_64.zip` |

Each archive contains `glaze`, `glaze-mcp` and `glaze-app` (`.exe` on Windows), the nine example `.glaze` materials, the README, the docs and the MIT licence. Verify with `sha256sum -c <asset>.sha256` or `SHA256SUMS.txt`.

The Linux `glaze` and `glaze-mcp` binaries are built on Ubuntu 24.04 but need only glibc 2.35 or newer at runtime (the v0.1.0 `glaze` binary's highest symbol version is `GLIBC_2.35`, checked with `readelf --version-info` / `objdump -T`; it ran on Debian 12 with glibc 2.36). The published v0.2.0 and v0.3.0 `glaze-app` binaries are different: the highest symbol version is `GLIBC_2.39` (checked the same way), so `glaze-app` as published needs glibc 2.39. Release binaries are unsigned.

From source (Rust stable, tested with rustc 1.100.1):

```bash
git clone https://github.com/opencodepers/glaze
cd glaze
cargo build --release --workspace
# binaries: target/release/glaze, target/release/glaze-mcp and target/release/glaze-app
```

Lit previews and the editor window need a working wgpu backend (Vulkan, Metal or DX12) and a display. Map evaluation, export, tiling checks and tiled previews are CPU only.

## Quickstart

```bash
# Explore the nine built-in materials
glaze presets
glaze presets --write my_materials

# Create a new project from a preset or the starter graph
glaze new demo.glaze --preset brick_wall
glaze validate demo.glaze
glaze info demo.glaze

# Browse the node library (66 node types, every one documented)
glaze nodes
glaze nodes voronoi --full
glaze nodes --category pbr
glaze nodes --category mask

# Check seamless tiling of all maps
glaze tile-check demo.glaze --size 512

# Render the full map set, manifest, 2x2 tiled preview and lit preview
glaze render demo.glaze --out out/brick --size 1024 --bit-depth 16 --normal opengl

# Quick previews
glaze preview demo.glaze --out out/brick_lit.png --mode lit --preview-size 768
glaze preview demo.glaze --out out/brick_height_tiled.png --mode tiled --map height --size 512

# Draw the graph
glaze graph demo.glaze --format png --output out/graph.png
glaze graph demo.glaze --format mermaid

# Open the native interactive editor
glaze-app
glaze-app --open examples/materials/brick_wall.glaze
glaze-app --preset brick_wall
```

In the editor: pan by dragging empty canvas or the middle mouse button, zoom with the scroll wheel, drag nodes to place them, drag from an output port to an input port to connect, drag a connected input to re-route, right-click an input to disconnect, add nodes from the palette, edit parameters in the inspector, watch the live lit and 2x2 tiled previews refresh, undo/redo with Ctrl+Z / Ctrl+Shift+Z, save with Ctrl+S, and open the export dialog with Export... (or Ctrl+E). The error list at the bottom links each validation or evaluation error to its node and port with a Locate button.

`glaze-app --preset brick_wall --view edit --size 1280x800 --screenshot editor.png` runs the same window non-interactively for smoke tests and screenshots (on headless Linux wrap it in `xvfb-run -a -s "-screen 0 1280x800x24"`).

`glaze render` writes: `basecolor.png` (8-bit sRGB RGB), `height.png`, `roughness.png`, `metallic.png`, `ao.png` (linear grayscale, 8 or 16 bit), `normal.png` and `orm.png` (linear RGB, 8 or 16 bit), `preview_tiled.png` (2×2 base colour), `manifest.json` (file list, fingerprints, conventions), and `preview_lit.png` unless `--no-previews` is given. ORM packs R = AO, G = roughness, B = metallic. Normal maps use the OpenGL convention by default; `--normal directx` flips green.

## Features in v0.3.0

- **Mask nodes (9, new in v0.3.0):** `curve_remap`, `histogram_scan`, `distance` (periodic jump-flooding distance to a threshold boundary), `slope`, `cavity`, `curvature`, `edge_wear`, `position_mask` and `gradient_mask`. Each outputs a seamless gray mask usable as a blend weight and, where it makes sense, as a height input for normal maps.
- **New generators and shapes (10, new in v0.3.0):** `tile_generator` (per-tile colour, rotation and scale), `scatter_points`, `scatter_splines`, `splatter`, `starburst`, `pavement`, `brick_variants`, and multi-channel shape nodes `rounded_polygon`, `arcs` and `rings` (fill plus edge or even/odd ring channels).
- **Three new presets (new in v0.3.0):** `worn_pavement`, `terrazzo_tiles` and `deco_starburst`, built with the new masks, tile generator and scatter nodes.
- **Native interactive editor (`glaze-app`):** egui 0.29 on eframe's wgpu renderer, no web wrapper and no Python. Node canvas with pan/zoom, node placement and selection, connection editing and a searchable node palette; per-node parameter inspector; live lit preview and 2x2 tiled preview (all seven maps, OpenGL/DirectX normals) that refresh when the graph or a parameter changes; undo/redo, dirty tracking, new from starter or preset; native open/save file dialogs; export dialog with size, map selection, 8/16-bit, normal convention and previews; error list linked to nodes and ports. Supported on Linux, macOS and Windows.
- **Workspace crates:** `glaze-core` (graph, node library, evaluation, export, tiling, graph drawing), `glaze-render` (wgpu 22 lit preview and thumbnails), `glaze-cli` (binary `glaze`), `glaze-mcp` (library and binary `glaze-mcp`), `glaze-app` (editor document model plus the native editor binary).
- **`.glaze` project format:** versioned JSON (`"format": "glaze"`, `"version": 1`), strict validation with stable error codes, helpful node/port/parameter messages and a clear "upgrade Glaze" message for newer files. See [docs/FORMAT.md](docs/FORMAT.md).
- **Typed graph:** `gray` and `color` ports, cycle detection, missing input and type mismatch checks. A `gray` output can feed a `color` input (replicated); a `color` output cannot feed a `gray` input.
- **66 node types** in seven categories:
  - generators (27): uniform, gradient, radial, shape, bricks, tiles, hex, checker, perlin, simplex, value_noise, voronoi, fbm, ridged, turbulence, clouds, wave, tile_generator, scatter_points, scatter_splines, splatter, starburst, pavement, brick_variants, rounded_polygon, arcs, rings
  - masks (9): curve_remap, histogram_scan, distance, slope, cavity, curvature, edge_wear, position_mask, gradient_mask
  - filters (6): blur, directional_blur, sharpen, high_pass, emboss, edge_detect
  - adjustments (7): levels, brightness_contrast, invert, threshold, curve, gradient_map, posterize
  - operations (7): blend, blend_gray, warp, warp_color, directional_warp, tile_sampler, transform
  - colour (2): hsv, color_ramp
  - PBR / output (8): material, pbr_base_color, pbr_height, pbr_normal, pbr_roughness, pbr_metallic, pbr_ao, ambient_occlusion
  Full parameter and port reference: [docs/NODES.md](docs/NODES.md) (generated by `scripts/gen-nodes-doc.sh`).
- **Seamless tiling everywhere:** periodic hash noise, wrapping generators and wrapped filters/samplers. `glaze tile-check` compares the worst wrap-seam pixel jump with the worst interior neighbour jump for all seven maps; it is used in the test suite for every node type and every preset.
- **Deterministic evaluation:** the same project, seed and resolution give bit-identical buffers. A golden FNV-1a 64 fingerprint is asserted in tests; evaluation does not depend on node insertion order.
- **Material node:** gathers base colour, height, roughness, metallic and ambient occlusion, auto-generates a normal map from height when no normal input is wired (OpenGL convention), and outputs the packed ORM channels. Marker nodes (`pbr_*`) are supported as a fallback output style.
- **wgpu lit preview:** an offscreen PBR shader (GGX specular, three lights, procedural studio environment, ACES tone mapping) renders the 2×2 tiled maps at any preview size, with a software-adapter note when wgpu picks llvmpipe.
- **CLI:** `new`, `info`, `validate`, `graph`, `nodes`, `render`, `preview`, `tile-check`, `batch`, `mcp`, `mcp-docs`, `presets`, `bench`. See [docs/CLI.md](docs/CLI.md).
- **MCP server:** 17 tools over newline-delimited JSON-RPC 2.0 (protocol `2024-11-05`), stateless and file-path based. See [docs/MCP.md](docs/MCP.md).
- **Nine presets** in `examples/materials/`: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`, `worn_pavement`, `terrazzo_tiles`, `deco_starburst`.
- **Showcase:** 27 preset PNG renders, 19 new-node demo renders, 6 real editor screenshots plus nine full map sets in `examples/renders/`, rebuilt by `scripts/build-showcase.sh`.

## Repository layout

```
crates/
  glaze-core/    graph, nodes, eval, image, noise, color, tile, export, graphviz, presets
  glaze-render/  wgpu offscreen lit preview shader and PNG writer
  glaze-cli/     the `glaze` binary
  glaze-mcp/     MCP server library and `glaze-mcp` binary
  glaze-app/     editor document model and native editor binary (egui + wgpu)
docs/            CLI, MCP, FORMAT, NODES, CHANGELOG, ROADMAP, PERFORMANCE, DECISIONS
examples/
  materials/     nine preset .glaze projects
  nodes/         one demo .glaze project per new v0.3.0 node
  renders/       showcase renders and map sets
scripts/         build-showcase.sh, gen-nodes-doc.sh, bench.sh
.github/workflows/  ci.yml, release.yml, showcase.yml
```

## Testing

```bash
cargo test --workspace
```

The suite covers noise periodicity and math, image wrapping, blend math, graph validation and version handling, a golden fingerprint, all 66 node types (evaluation, determinism and seamless tiling of every output), focused tests for the new mask/generator/shape nodes, all nine presets (validation, evaluation, tiling, distinct fingerprints), PNG bit-depth and normal-convention layout, CLI commands against the real binary, the MCP stdio protocol, the editor document model (selection, edits, undo/redo, error linking to nodes/ports/params, node moves), canvas transforms/layout/hit tests and the export runner.

The window and UI smoke tests in `crates/glaze-app/tests/ui_smoke.rs` open the real editor window, load a preset, build a graph, edit a parameter, render frames and capture real screenshots. They run in the Linux CI `editor-ui-smoke` job under Xvfb with Mesa llvmpipe (software Vulkan) and skip themselves when no display is available:

```bash
xvfb-run -a -s "-screen 0 1280x800x24" \
  cargo test -p glaze-app --test ui_smoke --locked -- --nocapture --test-threads=1
```

Lit previews are also exercised by the `showcase` workflow on Mesa llvmpipe and by the benchmark run recorded in `docs/PERFORMANCE.md`.

## Limits

These are the real limits of v0.3.0. Do not assume more.

- **Editor verified only under Xvfb with software Vulkan.** The editor was run and screenshotted only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU). No hardware GPU was available, and there was no real macOS or Windows run; the macOS and Windows editor binaries are built by the release workflow but were not launched on those operating systems. Release binaries are unsigned.
- **Editor previews are interactive quality.** The editor evaluates previews at up to 256 px and renders the lit preview at 320 px so edits stay responsive on the VM; final output comes from the export dialog or CLI at full size. Preview evaluation and lit rendering run synchronously on the UI thread, so large graphs can lag.
- **Editor workflow scope.** The editor has no node groups, comments, copy/paste, auto-layout or multi-select yet; node positions are stored in `.glaze` `position` fields (auto-layout is used for nodes without one). Text fields edit in place; drags coalesce into one undo step.
- **Preview shader, not a DCC renderer.** The lit preview is a compact GGX studio shader for judging materials. It is not a path tracer and does not match Substance Designer, Unreal, Unity or Blender lighting.
- **CPU evaluation, single-threaded.** Evaluation, filtering, tiling checks and PNG encoding run on one CPU thread. There is no GPU evaluation. 2048 px maps work but are slow; see [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Presets are procedural approximations.** The nine materials read clearly as brick, timber, corroded steel, concrete, twill cloth, cobbles, worn flagstones, terrazzo tiles and deco starbursts, and they tile, but they are stylised procedural patterns, not scans. They will not fool a look-dev artist at close range.
- **Node library scope.** 66 nodes cover generators, masks, filters, adjustments, operations, colour and PBR output, but there are no material blend layers, no post-processing stack, no parallax/height-blend and no user-defined nodes yet. Those are later roadmap milestones.
- **No hardware GPU was available to test.** wgpu was exercised only on Mesa llvmpipe (software Vulkan, CPU) on the Linux benchmark VM. Hardware Vulkan, macOS Metal and Windows DX12 runs are built by CI/release workflows but were not run on real hardware in this release. The macOS and Windows archives are cross-compiled in GitHub Actions and the binaries were not run on those operating systems (the archive smoke test only extracts them and runs `--version` on Linux).
- **Format v1 is intentionally small.** Textures are square, power-of-two is not enforced (any 64–4096 px), there are no subgraphs, groups, comments, metadata blocks or embedded previews.
- **Determinism is within one build.** Evaluation uses f32 math and deterministic ordering. Same binary and inputs give bit-identical results. Different CPUs, compilers or future Glaze versions may differ in the last bit of a float; the format version and changelog will mark deliberate node-math changes.
- **Batch mode is sequential.** `glaze batch` runs jobs one after another on one machine; there is no farm or queue yet.
- **No thumbnails in project files, no GLB/EXR export.** GLB was optional and is not implemented; EXR is v0.5.0.
- **Linux glibc floor.** The `glaze` and `glaze-mcp` Linux binaries need glibc 2.35 or newer (highest symbol version `GLIBC_2.35` in the v0.1.0 `glaze` binary and in the published v0.2.0 `glaze`/`glaze-mcp` binaries; the v0.1.0 `glaze` binary ran on Debian 12, glibc 2.36, so the v0.1.0 report's GLIBC 2.39 claim was wrong). `glaze-app` v0.2.0/v0.3.0 links glibc symbols up to `GLIBC_2.39` (checked with `objdump -T`), so the editor binary as published needs glibc 2.39.

## Documentation

- [docs/CLI.md](docs/CLI.md) — every command and option with examples
- [docs/MCP.md](docs/MCP.md) — MCP tools, protocol details, client config (generated by `glaze mcp-docs`)
- [docs/FORMAT.md](docs/FORMAT.md) — `.glaze` format and map-set layout
- [docs/NODES.md](docs/NODES.md) — node reference (generated)
- [docs/CHANGELOG.md](docs/CHANGELOG.md) — release notes
- [docs/ROADMAP.md](docs/ROADMAP.md) — milestones to v1.0.0
- [docs/PERFORMANCE.md](docs/PERFORMANCE.md) — benchmark VM and measured numbers
- [docs/DECISIONS.md](docs/DECISIONS.md) — design decisions and why

## License

MIT © 2026 Cudic. See [LICENSE](LICENSE).
