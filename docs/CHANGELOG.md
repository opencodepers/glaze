# Changelog

All notable changes to Glaze are documented here. The format follows Keep a Changelog and the project uses semantic versioning. The release workflow publishes the section for the tagged version as the GitHub release body.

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

[0.1.0]: https://github.com/opencodepers/glaze/releases/tag/v0.1.0
