# Changelog

All notable changes to Glaze are documented here. The format follows Keep a Changelog and the project uses semantic versioning. The release workflow publishes the section for the tagged version as the GitHub release body.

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
- Docs: new [docs/EXPORT.md](docs/EXPORT.md); README, CLI, generated MCP and NODES, FORMAT, PERFORMANCE (measured v0.5.0 export timings on the same VM, Mesa llvmpipe software Vulkan/CPU, `engine_trim` 512 px), DECISIONS (D28–D32), ROADMAP and CHANGELOG updated.
- Showcase: `engine_trim` preset renders and map set plus `editor-export-panel.png`: 39 preset renders, 27 node renders, 9 editor screenshots, 13 map sets (75 top-level PNGs). The existing 71 renders and 12 map sets remain; the showcase workflow stays upload-only.

### Changed

- Workspace version bumped to 0.5.0. `.glaze` project format stays version 2 (no file-format change). New dependencies: `exr` 1.74 and `tiff` 0.11.
- Editor Export dialog is now the Export interchange panel and uses the target export path; `ExportSettings` carries target/format/colour space/material instead of a bit-depth field. Export panel default target is Unity, format png8, colour space auto, material on, previews on.
- `glaze mcp`/`glaze mcp-docs` expose 26 tools; `glaze presets` lists 13 presets; CI docs checks expect the v0.5.0 changelog heading and the v0.6.0 roadmap heading, and CI smoke runs export/import. `release.yml` defaults to `v0.5.0`; showcase inventory checks 75 top-level PNGs, 13 presets, 27 node demos and 9 editor screenshots and uploads `glaze-showcase-v0.5.0`.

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

[0.5.0]: https://github.com/opencodepers/glaze/releases/tag/v0.5.0
[0.4.0]: https://github.com/opencodepers/glaze/releases/tag/v0.4.0
[0.3.0]: https://github.com/opencodepers/glaze/releases/tag/v0.3.0
[0.2.0]: https://github.com/opencodepers/glaze/releases/tag/v0.2.0
[0.1.0]: https://github.com/opencodepers/glaze/releases/tag/v0.1.0
