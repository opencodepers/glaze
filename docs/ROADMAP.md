# Glaze roadmap

Glaze is built milestone by milestone. Each heading has the form `## vX.Y.Z - Title`; the release workflow reads the title for the matching `vX.Y.Z` tag. The last milestone is v1.0.0, parity with the big material tools.

## v0.1.0 - Graph core, PBR maps and CLI/MCP

Shipped. This release.

- Workspace crates `glaze-core`, `glaze-render`, `glaze-cli`, `glaze-mcp`, `glaze-app` (document model).
- `.glaze` format v1 with strict validation and forward-compatible version checking.
- 47 documented tileable nodes, typed gray/color graph, deterministic evaluation, seamless wrapping.
- PBR map export (base colour, height, normal, roughness, metallic, AO, ORM), 8/16-bit data maps, OpenGL/DirectX normals, 2×2 tiled preview and wgpu lit preview.
- CLI (`glaze`) and built-in MCP server with 17 tools.
- Six presets, 18 showcase renders plus map sets, tests, docs, CI and tagged release with cross-platform archives.

## v0.2.0 - Interactive editor

Shipped. This release.

- Native `glaze-app` window (wgpu + egui via eframe, no web wrapper) with node canvas, pan/zoom, node placement and selection, connection editing, parameter inspector and live lit/tiled previews that refresh on changes.
- Undo/redo wired to the existing document model, dirty tracking, new from starter or preset, open/save with file dialogs.
- Export dialog matching the CLI options (size, map selection, 8/16-bit, OpenGL/DirectX normals, previews).
- Error list linked to the nodes and ports that cause validation or evaluation errors (structured `node`/`port`/`param` fields on `GlazeError`).
- Headless editor-model, canvas and export tests stay, plus window/UI smoke tests and real editor screenshots under Xvfb with llvmpipe (software Vulkan) on Linux; no hardware GPU and no real macOS or Windows run.
- `glaze-app` bundled in the Linux, macOS and Windows release archives.

## v0.3.0 - Masks, generators and scattering

Shipped. This release.

- Dedicated mask nodes: curve remap, histogram scan, distance, slope, cavity, curvature, edge wear, position/gradient masks.
- More pattern generators: tile generator with per-tile colour/rotation/scale, scatter on points and along splines, splatter, starburst, pavement and brick variations.
- Improved shape nodes (rounded polygons, arcs, rings) and multi-channel shape outputs.
- New presets built with masks and scattering; tiling tests for all new nodes.

## v0.4.0 - Post-processing and material layers

Shipped. This release.

- Material layers as first-class `.glaze` data (format version 2): each layer references a `material` node with its upstream node graph, an optional gray blend mask, a blend mode (`normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min`, `height`), opacity, mute and solo. The base material is the material node no layer references. v1 files load with an empty stack and save as v2.
- Post-processing and finishing nodes in a new `post` category: `post_levels`, `box_blur`, `finish_sharpen`, `normal_from_height`, `ao_from_height`, `color_grade`, `tonemap` and `map_splitter` (basecolor, height, normal, roughness, metallic, ao, orm). Node count is 74 in eight categories.
- Editor layers panel with add, select, rename, reorder, mute, solo and delete, blend mode/opacity/mask editing and a layer blend preview scope; post nodes in the palette and node editor.
- Layered presets `painted_metal`, `layered_stone_wall` and `laminated_floor` (twelve presets total), with showcase renders and node demos for all eight new post nodes.
- CLI `glaze layer list|add|remove|reorder|set` and five MCP layer tools (22 tools total); layer evaluation, blend mode, migration, determinism and tiling tests.
- Not shipped from the original v0.4 sketch and moved forward: graph groups, comments, frames and reusable subgraphs; preview environment presets; thumbnail sprite export.

## v0.5.0 - Export interchange

Shipped. This release.

- `glaze export --target generic|unity|unreal|gltf|usd --format png8|png16|exr-half|exr-float|tiff8|tiff16 --color-space auto|linear|srgb --size N --maps ... --material --json`.
- 16-bit PNG, OpenEXR half/float (`exr` crate) and TIFF 8/16 (`tiff` crate) for every map; legacy 8-bit PNG path byte-identical to v0.4.0.
- Per-map colour-space conversion (basecolor and AO sRGB by default, height/normal/roughness/metallic/ORM linear; explicit linear/sRGB overrides).
- Unity URP/HDRP naming plus packed HDRP-style mask map (R=metallic, G=AO, B=detail mask 0, A=smoothness) and separate height; Unreal `_BC`/`_N` (DirectX)/`_ORM`/`_H`; glTF 2.0 textures plus `.gltf` material description; USD ASCII `UsdPreviewSurface` `.usda`; generic canonical layout. All written with documented assumptions.
- Portable material descriptions read back by `glaze import` into a valid starter project (name, texture references and factors recorded; no texture-driven graph yet because Glaze has no image node).
- Editor Export interchange panel (target, format, colour space, maps, destination, material, previews, file-name preview) with real screenshots.
- Four new MCP tools (`glaze_list_export_targets`, `glaze_export_interchange`, `glaze_read_material`, `glaze_import_material`; 26 total), regenerated docs, MCP/browser tests.
- Layered export preset `engine_trim` (thirteen presets), exported and checked in every target.
- Tests: material round trip, EXR read-back of every map with channel count/type for half and float, colour-space values, Unity/Unreal packing, glTF and USD parsing, deterministic image bytes, planned file names matching exports, unchanged v0.4.0 8-bit PNG hashes for two presets.
- Docs: `docs/EXPORT.md` and updates to README, CLI, MCP (generated), FORMAT, PERFORMANCE (measured export timings on the same VM), DECISIONS, CHANGELOG, ROADMAP; showcase keeps the existing renders and adds the export panel screenshot.
- Not shipped from the original v0.5 sketch and moved forward: optional GLB material preview with embedded textures and a mesh, channel packing editor for custom packed maps. Verification inside real Unity, Unreal Engine or USD tools was not possible in this environment and is not claimed.

## v0.6.0 - Extensible nodes and plugins

- Stable node API for external crates: custom generators, filters and adjustments registered at runtime.
- Plugin discovery/loading with a declared ABI/version check; no dynamic code from untrusted sources by default.
- Declarative shader-style node graph for simple pixel expressions, compiled to the CPU evaluator, with tiling guarantees.
- Sandboxed limits (resolution, iteration count, memory) for third-party nodes; MCP/CLI list plugin nodes.

## v0.7.0 - Library browser and batch farm

- Material library browser with tags, search, thumbnails, favourites and import/export of library packs.
- Thumbnail cache and preview grid in the editor.
- Batch farm: job queues with parallel workers, resumable batches, progress reporting, per-job logs, watch folders.
- Remote/headless render mode using the same job format as `glaze batch`.

## v1.0.0 - Parity with the big tools

- Stable `.glaze` format v2 (introduced in v0.4.0) with a published migration from v1 and a compatibility guarantee.
- Editor builds shipped in release archives for Linux, macOS and Windows, with installers/packages where practical.
- Curated built-in material library and templates covering common game/film surfaces.
- Performance work: multi-threaded evaluation, optional GPU compute paths, 4K maps within interactive edit budgets on mid-range hardware.
- Public benchmark suite with reproducible hardware results (labelled hardware vs software), regression tracking in CI.
- Complete documentation: user guide, node reference, format spec, API docs, migration guide and tutorials.
- Parity targets with established material authoring tools for a documented feature matrix: node coverage, masks, layers, export presets, editor workflow and performance.
