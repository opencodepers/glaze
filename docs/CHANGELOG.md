# Changelog

All notable changes to Glaze are documented here. The format follows Keep a Changelog and the project uses semantic versioning. The release workflow publishes the section for the tagged version as the GitHub release body.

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

[0.2.0]: https://github.com/opencodepers/glaze/releases/tag/v0.2.0
[0.1.0]: https://github.com/opencodepers/glaze/releases/tag/v0.1.0
