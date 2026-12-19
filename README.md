# Glaze

**Glaze is a procedural PBR material studio.** You author tileable materials as a node graph in a plain, versioned `.glaze` file. Generators, noise, filters and colour nodes feed PBR output nodes; Glaze validates the graph, evaluates it deterministically to a full map set (base colour, height, normal, roughness, metallic, ambient occlusion, packed ORM), checks that every map tiles seamlessly, and renders a lit PBR preview with wgpu.

It is a native Rust application for Linux, macOS and Windows. There is no web wrapper and no Python. The same engine ships in three front ends:

- **`glaze`** — the command line tool for authoring, validating, rendering, batch jobs and benchmarks.
- **`glaze mcp`** — a built-in Model Context Protocol server (stdio, JSON-RPC 2.0) with 17 tools, so an AI assistant can build and render materials directly.
- **`glaze-app`** — the editor document model crate (selection, edits, undo/redo). The graphical shell is the v0.2.0 milestone; v0.1.0 has no editor window.

Glaze v0.1.0 is the graph core, PBR map pipeline and CLI/MCP release. Read [Limits](#limits) before you rely on it.

## Showcase

All renders below are built from the six shipped presets by `scripts/build-showcase.sh`. They were rendered on the benchmark VM with Mesa llvmpipe (software Vulkan); no hardware GPU was used. See [docs/PERFORMANCE.md](docs/PERFORMANCE.md).

| Brick Wall | Wood Planks | Rusted Metal |
|---|---|---|
| ![Brick Wall lit preview](examples/renders/brick_wall_lit.png) | ![Wood Planks lit preview](examples/renders/wood_planks_lit.png) | ![Rusted Metal lit preview](examples/renders/rusted_metal_lit.png) |

| Concrete | Fabric Weave | Cobblestone |
|---|---|---|
| ![Concrete lit preview](examples/renders/concrete_lit.png) | ![Fabric Weave lit preview](examples/renders/fabric_weave_lit.png) | ![Cobblestone lit preview](examples/renders/cobblestone_lit.png) |

Each preset has a map set, a 2×2 tiled preview and a node graph drawing in `examples/renders/`:

- `examples/renders/<preset>_lit.png` — lit PBR preview (768×768, wgpu shader, 2×2 tiled maps)
- `examples/renders/<preset>_tiled.png` — 2×2 tiled base colour (1024×1024)
- `examples/renders/<preset>_graph.png` — node graph illustration
- `examples/renders/<preset>/` — the full 512×512 map set, manifest and previews

![Brick Wall 2x2 tiled base colour](examples/renders/brick_wall_tiled.png)

![Brick Wall node graph](examples/renders/brick_wall_graph.png)

## Install

Prebuilt archives are attached to the [GitHub release](https://github.com/opencodepers/glaze/releases):

| Platform | Archive |
|---|---|
| Linux x86_64 | `glaze-v0.1.0-linux-x86_64.tar.gz` |
| macOS arm64 | `glaze-v0.1.0-macos-arm64.tar.gz` |
| Windows x86_64 | `glaze-v0.1.0-windows-x86_64.zip` |

Each archive contains `glaze` (and `glaze.exe` on Windows), `glaze-mcp`, the six example `.glaze` materials, the README, the docs and the MIT licence. Verify with `sha256sum -c <asset>.sha256` or `SHA256SUMS.txt`.

From source (Rust stable, tested with rustc 1.100.1):

```bash
git clone https://github.com/opencodepers/glaze
cd glaze
cargo build --release --workspace
# binaries: target/release/glaze and target/release/glaze-mcp
```

Lit previews need a working wgpu backend (Vulkan, Metal or DX12). Map evaluation, export, tiling checks and tiled previews are CPU only.

## Quickstart

```bash
# Explore the six built-in materials
glaze presets
glaze presets --write my_materials

# Create a new project from a preset or the starter graph
glaze new demo.glaze --preset brick_wall
glaze validate demo.glaze
glaze info demo.glaze

# Browse the node library (47 node types, every one documented)
glaze nodes
glaze nodes voronoi --full
glaze nodes --category pbr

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
```

`glaze render` writes: `basecolor.png` (8-bit sRGB RGB), `height.png`, `roughness.png`, `metallic.png`, `ao.png` (linear grayscale, 8 or 16 bit), `normal.png` and `orm.png` (linear RGB, 8 or 16 bit), `preview_tiled.png` (2×2 base colour), `manifest.json` (file list, fingerprints, conventions), and `preview_lit.png` unless `--no-previews` is given. ORM packs R = AO, G = roughness, B = metallic. Normal maps use the OpenGL convention by default; `--normal directx` flips green.

## Features in v0.1.0

- **Workspace crates:** `glaze-core` (graph, node library, evaluation, export, tiling, graph drawing), `glaze-render` (wgpu lit preview and thumbnails), `glaze-cli` (binary `glaze`), `glaze-mcp` (library and binary `glaze-mcp`), `glaze-app` (editor document model with undo/redo, tested headless).
- **`.glaze` project format:** versioned JSON (`"format": "glaze"`, `"version": 1`), strict validation with stable error codes, helpful node/port/parameter messages and a clear "upgrade Glaze" message for newer files. See [docs/FORMAT.md](docs/FORMAT.md).
- **Typed graph:** `gray` and `color` ports, cycle detection, missing input and type mismatch checks. A `gray` output can feed a `color` input (replicated); a `color` output cannot feed a `gray` input.
- **47 node types** in six categories:
  - generators (17): uniform, gradient, radial, shape, bricks, tiles, hex, checker, perlin, simplex, value_noise, voronoi, fbm, ridged, turbulence, clouds, wave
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
- **Six presets** in `examples/materials/`: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`.
- **Showcase:** 18 top-level PNG renders plus six full map sets in `examples/renders/`, rebuilt by `scripts/build-showcase.sh`.

## Repository layout

```
crates/
  glaze-core/    graph, nodes, eval, image, noise, color, tile, export, graphviz, presets
  glaze-render/  wgpu offscreen lit preview shader and PNG writer
  glaze-cli/     the `glaze` binary
  glaze-mcp/     MCP server library and `glaze-mcp` binary
  glaze-app/     editor document model (undo/redo); GUI shell planned for v0.2.0
docs/            CLI, MCP, FORMAT, NODES, CHANGELOG, ROADMAP, PERFORMANCE, DECISIONS
examples/
  materials/     six preset .glaze projects
  renders/       showcase renders and map sets
scripts/         build-showcase.sh, gen-nodes-doc.sh, bench.sh
.github/workflows/  ci.yml, release.yml, showcase.yml
```

## Testing

```bash
cargo test --workspace
```

The suite covers noise periodicity and math, image wrapping, blend math, graph validation and version handling, a golden fingerprint, all 47 node types (evaluation and seamless tiling of every output), all six presets (validation, evaluation, tiling, distinct fingerprints), PNG bit-depth and normal-convention layout, CLI commands against the real binary, and the MCP stdio protocol. The automated tests need no GPU. Lit previews are exercised by the `showcase` workflow on Mesa llvmpipe and by the benchmark run recorded in `docs/PERFORMANCE.md`.

## Limits

These are the real limits of v0.1.0. Do not assume more.

- **No graphical editor yet.** `glaze-app` is a document model only. Authoring happens through `.glaze` files, the CLI, MCP or your own code using `glaze-core`. An interactive editor is v0.2.0.
- **Preview shader, not a DCC renderer.** The lit preview is a compact GGX studio shader for judging materials. It is not a path tracer and does not match Substance Designer, Unreal, Unity or Blender lighting.
- **CPU evaluation, single-threaded.** Evaluation, filtering, tiling checks and PNG encoding run on one CPU thread. There is no GPU evaluation. 2048 px maps work but are slow; see [docs/PERFORMANCE.md](docs/PERFORMANCE.md).
- **Presets are procedural approximations.** The six materials read clearly as brick, timber, corroded steel, concrete, twill cloth and cobbles, and they tile, but they are stylised procedural patterns, not scans. They will not fool a look-dev artist at close range.
- **Node library scope.** 47 nodes cover a solid first library, but there are no dedicated mask/scatter nodes, no blend layers, no post-processing stack, no parallax/height-blend and no user-defined nodes yet. Those are later roadmap milestones.
- **No hardware GPU was available to test.** wgpu was exercised only on Mesa llvmpipe (software Vulkan, CPU) on the Linux benchmark VM. Hardware Vulkan, macOS Metal and Windows DX12 runs are built by CI/release workflows but were not run on real hardware in this release. The macOS and Windows archives are cross-compiled in GitHub Actions and were not smoke-run on those operating systems.
- **Format v1 is intentionally small.** Textures are square, power-of-two is not enforced (any 64–4096 px), there are no subgraphs, groups, comments, metadata blocks or embedded previews.
- **Determinism is within one build.** Evaluation uses f32 math and deterministic ordering. Same binary and inputs give bit-identical results. Different CPUs, compilers or future Glaze versions may differ in the last bit of a float; the format version and changelog will mark deliberate node-math changes.
- **Batch mode is sequential.** `glaze batch` runs jobs one after another on one machine; there is no farm or queue yet.
- **No thumbnails in project files, no GLB/EXR export.** GLB was optional and is not implemented; EXR is v0.5.0.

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
