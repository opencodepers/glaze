# Glaze roadmap

Root `AGENTS.md` defines the engineering contract for correctness, deterministic evaluation, tests, data and plugin safety, performance, accessibility and visual QA. Root `design.md` preserves the existing Primer-based editor standard.

The detailed [feature and workflow parity ledger](PARITY.md) tracks external product comparisons separately from Glaze's internal editor, core, CLI, MCP, queue, plugin and export coverage.

Glaze is built milestone by milestone. Each heading has the form `## vX.Y.Z - Title`; the release workflow reads the title for the matching `vX.Y.Z` tag. v1.0.0 reached parity with the big material tools; v1.1.0, v1.2.0, v1.3.0, v1.4.0, v1.5.0, v1.6.0, v1.7.0, v1.8.0 and v1.9.0 continue the 1.x follow-up line; v2.0.0 starts the 2.x line with packs, nested group editing and a render queue; v2.1.0 adds distributed worker rendering, closes the curve/path node gaps and verifies packs before install; v2.2.0 adds graph iteration and scatter-over-shape, the complete basic shape library, height-field mesh AO, pixel scripting, 3D/volumetric nodes and queue shared-secret plus optional TLS security; v2.3.0 adds real 3D mesh AO, the remaining Designer filter nodes, engine presets with displaced meshes and queue priority/heartbeat/drain; v2.4.0 adds texture-set baking (PNG + tiled EXR), queue auth tokens with retry/backoff and resume, and a tested CI screenshot capture guard; v2.5.0 adds the image input node, a document channel pack exported through every target, bake-to-mesh-UVs with coverage and an optional cage, material import wiring and `.glaze` format v5; v2.6.0 adds cross-project plugin packs with a plugin registry, proves layer-stack flatten byte for byte and makes image node paths portable. v2.7.0 lowers the memory cost of 4096 px renders with a moved-not-cloned streaming path and row-streamed tiled preview output, adds a clear memory report, completes the editor Batch panel resume/log-folder controls and fixes the image help text. v2.8.0 streams final map output from row generators without whole final f32 map buffers, adds a content-hash keyed size-capped image decode cache with CLI/MCP/editor access, real cross-platform peak RSS, Queue panel resume and log-folder controls, and a CPU benchmark on the named VM. v2.9.0 routes batch, queue and export through that streamed path at 2048 px and above on CPU, writes a real log file per queue job, and adds configurable spill directory control with guaranteed cleanup and spill byte/peak reporting. v3.0.0 adds deterministic parallel evaluation of independent graph branches inside one job, an on-disk content-hash incremental node cache that re-renders edited graphs byte-identically, thread control across CLI, environment, MCP and the editor, and full-quality Settings/Batch/Queue controls with screenshots and measured benchmarks. v3.6.0 adds a visual curve editor in the node inspector, strict shared curve validation naming the failing index, graph tidy/unused/collapse tools across CLI, MCP and the editor with confirmation dialogs and one undo step, and measured benchmarks on VM `nei3k2ikg0`. v3.5.0 adds deterministic recipe variations with an optional strict `variations` block, CLI/MCP/editor Variations controls and resumable hashed outputs, a real edge-continuity seam proof with CLI/MCP/status-bar row and details popover, named export presets stored in `.glaze` format v6 with lossless migration, editor preset dropdown controls, the Showcase version-message fix, and measured benchmarks on VM `nei3k2ikg0`. v3.4.0 adds Save as recipe with exact graph round trips, three- and four-material N-way blends, an editable Blend panel with undo, portable recipe packs in CLI and MCP, `recipes/` inside every release archive, and measured benchmarks on VM `nei3k2ikg0`. v3.3.0 adds declarative `glaze-recipe` v1 custom recipes with strict validation and two shipped examples, two-material blends through the real layer system, batch design with JSON reports, a full-quality Design panel with Generate/Compare/Queue/Recipes tabs and save-to-library, and measured benchmarks on VM `nei3k2ikg0`. v3.2.0 adds offline deterministic prompt-to-graph design with 12 built-in recipes and three variants per prompt across CLI, MCP and the editor Design panel, a rebuilt parity matrix against v3.2.0 and measured benchmarks. v3.1.0 moves editor evaluation and export off the UI thread with progress, Cancel and stale-result dropping, adds the 128 px preview plus single background refine ladder, namespaces the shared cache per project, and adds the cache inspector panel, CLI/MCP cache list/prune/clear commands, docs/CACHE.md and measured benchmarks. v3.9.0 adds a real node profiler across core, CLI, MCP and the editor Profiler panel with per-node wall time, cache hits, parallel share, deterministic order, honest hotspot suggestions and byte-identical-map proof, plus measured benchmarks on VM `nei3k2ikg0`.

## v3.9.0 - Node profiler

Shipped on 2026-12-25. All work lands in the final main commit, annotated tag `v3.9.0` and the GitHub Release; main, tag and release point at the same commit.

### Shipped in v3.9.0

- **Per-node profiling from the real evaluator.** `glaze_core::profile` instruments the CPU evaluator wave loop with an optional collector and returns wall time per node, wave and wave size, evaluated or cached, share of summed evaluated node time and sorted direct inputs in deterministic order, plus graph total, node total, parallel share, parallel waves, max parallelism, cache hits and raw map SHA-256 hashes. Cached nodes report zero node time. Profiling changes no rendered byte; tests compare map hashes and PNG bytes with and without profiling at 64 and 512 px for `painted_metal`, `engine_trim` and `layered_stone_wall`.
- **Hotspot suggestions.** Top nodes by time with rank, share and a plain line built only from measured times and direct connections (own work, heavy node fed by a cheap input, look upstream, cached inputs, runs alone in its wave); no invented advice.
- **CLI and MCP.** `glaze profile PROJECT [--size N] [--map M] [--top N] [--json]` and `glaze_profile_graph` with the same arguments; map selection defaults to all seven canonical maps, top defaults to 8, JSON is the report plus `path`; reruns are identical apart from timings and map hashes stay pinned; input files are never modified.
- **Editor Profiler panel.** Toolbar **Profiler** tab and `--view profiler`; background worker, summary cards, map hash status, hotspots card, sortable seven-column per-node table with share bars, attention-highlighted hot nodes and cached badges; empty/working/error/done states; keyboard `R`, `1`-`7`, Up/Down, Esc; Primer tokens and Octicons only; fits 1440x900 and 1280x800 in light and dark.
- **Counts:** 123 built-in nodes (unchanged), 44 CLI top-level commands, 104 MCP tools, 26 presets, 12 built-in + 2 shipped recipes, `.glaze` format v6.
- **Benchmarks:** `benchmarks/v390.json` measured on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16371860 kB RAM, no hardware GPU), release build, CPU only: at 512 px with 4 threads median graph wall time 425.391 ms (`painted_metal`, parallel share 46.58%, 6 parallel waves, max 4), 529.979 ms (`engine_trim`, 46.6%, 6, max 4), 376.782 ms (`layered_stone_wall`, 45.33%, 5, max 4); with 1 thread 725.714 / 750.126 / 507.71 ms with parallel share 0; all profiled maps identical at 64 and 512 px; CLI cold/warm wall time 676.772/206.062, 853.006/256.6 and 531.553/202.046 ms, warm runs cached all nodes, reruns stable apart from timings.
- **Screenshots:** ten new 1440x900 screenshots in both themes (`v390-profiler-done`, `v390-profiler-sorted`, `v390-profiler-empty`, `v390-profiler-working`, `v390-profiler-error`), inspected at full size.
- **Docs and tests:** core/CLI/MCP/editor tests; new PROFILING.md and releases/v3.9.0.md; updated CLI, API, MCP (regenerated), NODES (regenerated), USER_GUIDE, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, this ROADMAP section and `scripts/check-docs.sh`; `scripts/check-docs.sh` passes.
- **Release:** annotated tag `v3.9.0` on final main, GitHub Release with the CHANGELOG section as body and nine checksum-verified assets, CI/Showcase/Release green, no temporary workflow or branch left.
- **Open calls for Cudic:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain out of scope.

## v3.8.0 - Layer stack flatten and free-form groups

Shipped on 2026-12-25. All work lands in the final main commit, annotated tag `v3.8.0` and the GitHub Release; main, tag and release point at the same commit.

### Shipped in v3.8.0

- **Flatten a layer stack into one material (roadmap gap closed).** `glaze_core::layers::flatten_stack` merges the whole layer/blend stack into plain wired nodes: one `layer_blend` node per active layer (mode, opacity, mask), `normal_from_height` helpers where needed and one final `material` node, pruning old material and unused layer nodes, expanding groups, clearing layers/animation and validating strictly; returns `FlattenStackReport` with the new node ids. Every map is byte-identical before and after at 64 and 512 px for all 26 built-in presets and the starter-pack materials, proven by tests; unlayered and `baked_material` stacks are refused without mutation. CLI `glaze layers flatten FILE [--out FILE] [--json]`, MCP `glaze_flatten_stack`, editor Layers panel **Flatten stack** (one undo step, Primer success/danger notice with counts before and after).
- **Free-form editing inside group definitions (roadmap gap closed).** In a nested group view, moving, connecting, disconnecting, deleting and adding nodes edits the shared definition and every instance, one undo step per edit; instance parameter overrides are kept, definitions keep strict validation, deleting an exposed node cleans exposed ports/params and parent wires/overrides recursively, and group flatten still produces identical maps. Tests prove a definition edit changes all instances and undo restores.
- **Counts:** 123 built-in nodes (new Operation node `layer_blend`), 43 CLI top-level commands, 103 MCP tools, 26 presets, `.glaze` format v6.
- **Benchmarks:** `benchmarks/v380.json` measured on VM `nei3k2ikg0` (CPU only): flatten 0.402-0.655 ms per layered preset, maps identical at 64 and 512 px, CLI `glaze layers flatten --json` median 2.79-5.47 ms with identical 512 px PNG hashes for all seven maps, four group edits 0.133 ms total / 0.033 ms average with four undo steps restoring the baseline.
- **Screenshots:** eight new 1440x900 screenshots in both themes (`v380-flatten-before`, `v380-flatten-after`, `v380-flatten-refused`, `v380-group-edit`), inspected at full size.
- **Docs and tests:** core/CLI/MCP/editor tests; new LAYERS.md; updated GROUPS, CLI, API, MCP (regenerated), NODES (regenerated), USER_GUIDE, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, this ROADMAP section and `docs/releases/v3.8.0.md`; `scripts/check-docs.sh` passes.
- **Release:** annotated tag `v3.8.0` on final main, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI/Showcase/Release green.
- **Open calls for Cudic:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain out of scope.

## v3.7.0 - Node previews, levels editor and real map histograms

Shipped on 2026-12-24. All work lands in the final main commit, annotated tag `v3.7.0` and the GitHub Release; main, tag and release point at the same commit.

### Shipped in v3.7.0

- **Node previews on the canvas.** Every node card draws its main output using the existing incremental node cache; default 96 px, Graph header choice of 64/96/128 px and Off, one persistent worker thread with a persistent incremental evaluator, 70 ms debounce plus 90 ms UI throttle, dropped stale jobs, and loading, error, no-output and disabled states. Smooth on a 120-node graph and fits 1440x900 and 1280x800.
- **Levels and histogram editor.** Inspector editor for `post_levels`, `levels`, `auto_levels` and other level-remapping nodes with a real-pixel histogram of the connected input, draggable black/white/gamma handles, numeric entry, Auto levels, Reset, one undo step per completed drag, live update when the input changes, and a plain state when unconnected or empty.
- **Real map histograms.** CLI `glaze histogram PROJECT --map height --bins N [--json]`, MCP `glaze_map_histogram` and the editor preview panel report bin counts, min, max, mean and median from real rendered pixels.
- **Counts:** 122 nodes, 42 CLI top-level commands, 102 MCP tools, 26 presets, `.glaze` format v6.
- **Benchmarks:** `benchmarks/v370.json` measured on VM `nei3k2ikg0` (CPU only): canvas previews cold 27.415 ms / warm 7.279 ms on a 120-node graph (120 cached, 0 evaluated, byte-identical outputs), throttled submit 0.016 ms average vs 22.715 ms direct edit, levels input histogram 0.504 ms and apply 5.651 ms, histogram at 1024 px median 1255.81 ms and 2048 px median 6004.27 ms, all reruns byte-identical.
- **Screenshots:** six new 1440x900 pairs in light and dark (`v370-previews`, `v370-levels`, `v370-histogram`), inspected before shipping; recaptured remote screenshots inspected in both themes.
- **Tests and docs:** core/CLI/MCP/editor tests cover histogram correctness against known images, preview cache reuse, throttle dropping, levels drag/undo and byte-identical output; NODES, CLI, MCP, USER_GUIDE, API, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, this ROADMAP section and `docs/releases/v3.7.0.md` are updated and `scripts/check-docs.sh` passes.
- **Release:** annotated tag `v3.7.0` on final main, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI/Showcase/Release green.
- **Open calls for Cudic:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain out of scope.

## v3.6.0 - Visual curve editor, strict curve validation and graph tools

Shipped. This release.

- **Visual curve editor.** Node inspector editor for `curve_gradient.curve`, `curve.points`, `curve_remap.points`, `value_processor.curve_r/g/b/a` (channel selector), path point lists (`spline.points`, `curve_spline.points`, `path_gradient.points`, `path_scatter.points`, `spline_warp.path`, `shape_path.path`) and `bezier_curve` handles `p0..p3`. Drag points, double-click add, right-click or Delete remove, Shift snap to 0.1, Reset, presets menu (Linear, Ease-in, Ease-out, S-curve, Spike), keyboard arrow nudge with Shift for 0.1, exact text entry and one undo step per completed drag. Covers empty, default, edited, invalid text and out-of-range states and fits 1440x900 and 1280x800.
- **Strict shared curve validation.** `parse_curve` and `parse_point` reject unsorted x, duplicate x, fewer than two points, malformed values and outside 0..1 with the failing 0-based index named; CLI, MCP and editor share `glaze_core::nodes` validation. Old valid projects still load.
- **Graph tools.** CLI `glaze graph tidy PROJECT [--in-place|--out FILE]`, `glaze graph unused PROJECT [--json]`, `glaze graph collapse PROJECT --nodes ID,ID --name NAME`; MCP `glaze_graph_tidy`, `glaze_graph_unused`, `glaze_graph_collapse` (101 tools); editor **Graph** menu with **Tidy graph**, **Find unused nodes** and **Collapse to group**, confirmation/result dialogs naming changes, one undo step for tidy and collapse.
- **Screenshot repair.** Fixed the top toolbar overflow at 1440 px where **Export** overlapped **Design**; reviewed the 130 recaptured screenshots.
- **Benchmarks.** `benchmarks/v360.json` on VM `nei3k2ikg0` (CPU only): 41-node tidy median 3.7 ms (7 layers, idempotent, byte-identical fresh outputs); unused scan 2.8 ms; 60-node collapse round trip 6.4 ms collapse + 3.6 ms expand with equal node ids and connections; curve-edited 256 px render 19.0 ms with all 9 files byte-identical on rerun.
- **Docs and screenshots.** Nine new 1440x900 screenshot pairs in both themes; updated NODES, CLI, MCP, USER_GUIDE, API, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, ROADMAP, `docs/releases/v3.6.0.md` and `scripts/check-docs.sh`.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies.

## v3.5.0 - Recipe variations, seam proof and export presets

Shipped. This release.

- **Recipe variations.** `glaze-recipe` v1 gains an optional, strictly validated `variations` block with `min`/`max`/`step` per perturbable parameter (`base_scale`, `scale`, `wear`, `resolution`); old recipes load unchanged. `glaze recipes vary FILE --count N --seed S --out DIR [--render] [--resume] [--json]` writes deterministic `variation-NN` folders with `variation.json` and a top-level report; `--resume` skips only outputs whose hashes still match. MCP `glaze_recipe_variations`; editor Recipes tab **Variations** section with count, seed, Run, four 512 px previews and Save variation to library, covering empty/working/error/done states.
- **Seam proof.** `glaze check seam PROJECT --size N --maps ... [--json]` wraps each map and reports per-map and overall mean absolute error, max absolute error, percentage over threshold and pass/fail. MCP `glaze_check_seam`; editor status bar Seam row with green/amber state and keyboard-reachable details popover. Seamless renders pass a tight threshold; a non-tiling graph fails; both tested.
- **Export presets.** Format v6 stores named presets (target, format, bit depth, size, maps, normal convention) inside `.glaze`; v1-v5 migrate losslessly. CLI `glaze export-preset list|save|apply|remove`, four MCP tools, and the Export dialog **Export presets** dropdown with **Save preset...** and **Delete**, every state covered and keyboard reachable.
- **Hygiene fix.** Showcase reads the version from `Cargo.toml` and commits `chore: v<version> screenshots`.
- **Benchmarks.** `benchmarks/v350.json` on VM `nei3k2ikg0` (CPU only): 8 rendered variations byte-identical on rerun, seam check at 1024 and 2048 px, export preset apply through every target with byte-identical output.
- **Docs and screenshots.** Twenty new 1440x900 screenshots in both themes; updated RECIPES, EXPORT, USER_GUIDE, CLI, README, CHANGELOG, ROADMAP, PARITY, BENCHMARKS, DESIGN, API, DECISIONS, PROGRESS, `docs/releases/v3.5.0.md`, generated NODES/MCP docs, and `scripts/check-docs.sh`.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies stay open calls for Cudic.

## v3.4.0 - Save as recipe, N-way blends and recipe packs

Shipped. This release.

- **Save as recipe** in the Design panel Generate tab and CLI `glaze recipes save`: strictly validate the current graph and write a `glaze-recipe` v1 JSON file with name, description, keywords, every node and link, layers and a `params` block into `recipes/`. Unnamed or invalid graphs are refused plainly. Installed saved recipes rebuild the source graph exactly (nodes, links, parameters, layers, seed, resolution) with byte-identical renders.
- **N-way blends**: three and four materials in one masked layer stack (`rusty iron with brass rivets and worn leather`, `wet slate, moss and copper trim`, four-material prompts) with unique prefixed nodes, unique masks and unique layer ids; deterministic and byte-identical on rerun; plain fallback reason when unblendable.
- **Blend panel** in the editor: one row per material with editable mask, weight and blend mode, Undo/Redo, one undo step per edit, all states (empty, loading, error, fallback, fallback row), keyboard reachable, fits 1440x900 and 1280x800, Primer tokens and Octicons only, light and dark.
- **Recipe packs**: deterministic zip with `pack.json` manifest; CLI `glaze recipes pack FILE... --out PACK.zip` and `glaze recipes unpack PACK.zip`; MCP `glaze_export_recipe_pack` and `glaze_install_recipe_pack` (92 tools); bad manifest or invalid recipe rejected with the failing entry named and nothing written.
- **Packaging fix**: `recipes/` now ships inside the Linux, macOS and Windows release archives (and the Linux `.deb`).
- **Benchmarks** `benchmarks/v340.json` on VM `nei3k2ikg0`, CPU only: save and round-trip install, three- and four-material blend build plus 1024 px render, 20-prompt batch with N-way prompts and renders, byte-identical reruns of every produced file.
- **Docs**: revised `docs/RECIPES.md` and `docs/PROMPTS.md`, regenerated NODES/MCP, updated CLI, README, CHANGELOG, PARITY, BENCHMARKS, USER_GUIDE, DESIGN, API, DECISIONS, PROGRESS, release notes and check-docs; fourteen new 1440x900 screenshots in both themes.
- Left out (open calls for Cudic): FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies.

## v3.3.0 - Custom recipes, material blends and batch design

Shipped. This release.

- Declarative `glaze-recipe` v1 specs in `recipes/`: 12 built-in recipes exportable as valid loadable specs plus two example user recipes (`moss`, `terracotta`). Strict validation rejects unknown fields, built-in shadowing, unknown ids/types/ports/params, bad ranges, cycles, unreachable/dangling nodes and terminal-node errors; bad files are reported with their reason and skipped.
- CLI `glaze recipes list|validate <path>|install <path>|remove <id>|export <id> --out DIR`; MCP extended `glaze_list_design_recipes` plus `glaze_validate_design_recipe` and `glaze_install_design_recipe` (90 tools). Custom recipes rank with built-ins and are marked user-supplied.
- Two-material blends from one prompt through the existing layer system with a real noise-driven blend mask; deterministic, strictly validated and byte-identical on rerun; clear fallback note when no second material matches.
- Batch design `glaze design --file prompts.txt --out DIR [--variants N] [--render] [--json]`: one project per prompt plus `design-report.json` with status, chosen recipe, fallback flag, variants, per-prompt wall time and SHA-256 hashes.
- Design panel tabs Generate / Compare / Queue / Recipes: recipe search and user-supplied badge, up to three 1024 px lit compare previews side by side, save variant to library with project, thumbnail and 0-5 star rating, multi-prompt queue with queued/working/done/fallback/failed rows, Stop for the working row and Open on each finished row. Primer tokens and Octicons only, light and dark, fits 1440x900 and 1280x800.
- Benchmarks `benchmarks/v330.json` on VM `nei3k2ikg0`, CPU only: prompt and blend prompt to inserted graph, 20-prompt batch at default variants, byte-identical reruns of every produced file.
- Docs: new `docs/RECIPES.md`, revised `docs/PROMPTS.md`, regenerated NODES/MCP/CLI, updated README, CHANGELOG, PARITY, BENCHMARKS, USER_GUIDE, DESIGN, API, DECISIONS, PROGRESS, release notes and check-docs.
- Left out (open calls for Cudic): FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies.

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

Shipped. This release.

- Node groups in core and `.glaze` format v3: saved subgraphs with a name, exposed input/output ports, optional exposed parameters, nested groups and deterministic expansion. Internal node ids are preserved when free so a single group evaluates bit-identically to the equivalent ungrouped graph. Users can create a group from a selection, edit exposed ports and ungroup; groups cannot contain terminal material/output nodes or layer materials. v1 and v2 files load losslessly and save as v3. The new `terrain_material` preset reuses one `stone_base` group twice with different row, gap, variation and colour-ramp parameters (fourteen presets total).
- Declarative JSON plugins (spec format `glaze-plugin`, version 1) in the plugins folder: node id, category, display name, description, typed parameters with ranges/defaults, input/output bindings and a template graph of built-in nodes with a small documented arithmetic expression form over parameters. Strict validation rejects unknown fields, built-in shadowing, duplicates, bad ranges/types, bad expressions, cycles, missing bindings and terminal template nodes. A bad plugin is reported and skipped; no native code or dynamic libraries are loaded. One example plugin ships in `plugins/plugin_checker_tile.json` (node `plugin_checker_tile`, four parameters).
- CLI `glaze plugins list|validate <path>|install <path>|remove <id>|example --out <dir>`, `glaze groups list|create|expand`, and plugin nodes listed in their category by `glaze nodes` marked plugin-supplied.
- MCP tools for listing plugins, validating a plugin spec, creating a group from a node set and expanding a group, with regenerated `docs/MCP.md`.
- Editor Groups panel (select nodes, create a group, edit exposed ports, ungroup; group nodes draw as one node with exposed ports and open into a nested view) and Plugins panel (installed plugins, validation errors, reload), with real showcases screenshots `editor-groups.png` and `editor-plugins.png`.
- Tests above v0.5.0's 102 covering group round trip, nested groups, v2 to v3 migration, exposed ports and parameters, ungrouping, plugin validation and rejection, deterministic plugin rendering (the same map rendered twice byte-identically), the grouped preset, and unchanged v0.5.0 outputs for `brick_wall`/`painted_metal` renders and `engine_trim` export.
- Docs: new [PLUGINS.md](PLUGINS.md) and [GROUPS.md](GROUPS.md); updated [FORMAT.md](FORMAT.md) (v3), [NODES.md](NODES.md) (plugin-supplied nodes), [CLI.md](CLI.md), regenerated [MCP.md](MCP.md), README Extend section, CHANGELOG and ROADMAP.
- Not shipped from the original v0.6.0 sketch and moved forward: a native Rust node API for external crates registered at runtime; a shader-style per-pixel expression language compiled to the CPU evaluator (v0.6.0 uses declarative built-in template graphs plus parameter arithmetic instead); and plugin-specific per-node resource quotas beyond the existing project resolution/evaluator limits. Native dynamic-library plugins remain out of scope by design.

### v0.6.0 known limits

- No hardware GPU was available; the editor was run and screenshotted only under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU).
- macOS and Windows binaries are built by the release workflow but were not launched on those operating systems. Release binaries are unsigned.
- Evaluation, group expansion and plugin expansion are single-threaded; no parallel evaluation or speed claim is made.
- No native dynamic-library plugins and no arbitrary code execution in plugin specs; plugin expressions cover numeric parameters, and non-numeric parameters are literal template values.
- No group cross-file library, group-local transforms, or layer material inside a group; nested exposed parameters target direct internal built-in/plugin nodes only.
- The editor nested group view is for inspection and selection; group creation, port editing and ungrouping live in the Groups panel at top level.

## v0.7.0 - Library browser and batch farm

Shipped. This release.

- Material library indexing all fourteen built-in presets, every `.glaze` project under a chosen folder recursively and every saved group, with plain metadata, skipped-file reasons, deterministic ordering and search/filters by name, tag, category, preset and group source.
- Real rendered thumbnails cached under the library folder (default `.glaze-library/`), reused by source content hash and regenerated when the source file changes; source projects are never modified.
- Editor Library panel with real thumbnail grid, search, filters, preview and Open project / New from preset / Insert group actions; scanning and thumbnail rendering run in a background worker thread.
- Batch farm strict JSON job files, validation without rendering, `glaze batch run --jobs N` parallel workers across independent jobs, per-job wall/export times, output sizes and per-file hashes, failure continuation with non-zero exit, and `batch-report.json` with `ok`/`failed`/`cancelled` statuses. Cancellation leaves a valid partial report.
- Editor Batch panel with queue, Start/Stop, background worker execution and finished or partial report display.
- CLI `glaze library scan|list|thumbnails|export` and `glaze batch run|validate` (legacy batch preserved); four MCP library tools (34 total); generated library examples in `examples/library/`; example job file in `examples/batch/`.
- Docs: new [LIBRARY.md](LIBRARY.md) and [BATCH.md](BATCH.md), updated CLI/MCP/NODES/README/CHANGELOG/ROADMAP; real showcase screenshots `editor-library.png` and `editor-batch.png` plus library example renders.
- Not shipped from the original v0.7.0 sketch and moved forward to v1.0.0: favourites and star ratings, import/export of library packs and cross-project plugin packs, resumable batches by job id, per-job log files, watch folders, progress bars per job and remote/headless render workers. Thumbnails are cached locally only and are not embedded in project files.
- Measured parallel batch timings on the benchmark VM (`358t8yl4um`, 4 vCPU Xeon E-2386G, release build, 4 jobs at 512 px glTF png16): median wall 1,374 ms (`--jobs 1`), 782 ms (`--jobs 2`), 550 ms (`--jobs 4`), identical per-job output hashes. No comparison with another tool is claimed.
- Remaining v0.6.0 limits carried forward: no hardware GPU verification (editor remains Xvfb + llvmpipe on the benchmark VM), macOS/Windows binaries built but not launched, unsigned binaries, evaluation single-threaded per job, no native dynamic-library plugins, and no editor nested-group editing beyond the top-level Groups panel.


The root [design.md](../design.md) formalises Glaze's existing Primer-based editor standard, with explicit geometry, icon-spacing, typography and screenshot QA requirements. It does not change the product roadmap or engine scope.

## v1.0.0 - Parity with the big tools

Shipped. This release.

- **Stable `.glaze` format v3 published.** [FORMAT.md](FORMAT.md) specifies every field, validation rule, map/export manifest, versioning policy and the written compatibility guarantee for the 1.x line. v1 and v2 files migrate losslessly to v3 in memory, on save or explicitly with `glaze migrate <file> --out <path>|--in-place [--json]`. Fixtures in `examples/migrations/` and tests in `crates/glaze-core/tests/v100_format.rs` prove that v1/v2 fixtures and their v3 counterparts render byte-identical maps, a v3 file is canonical-stable and newer versions are rejected with `E_VERSION`. Guide: [MIGRATION.md](MIGRATION.md).
- **Editor builds shipped.** Linux, macOS arm64 and Windows x86_64 archives keep `glaze`, `glaze-mcp`, `glaze-app`, docs, examples and plugins. The Linux archive also contains `glaze_1.0.0_amd64.deb` (package structure and metadata inspected in CI; installation not tested here). The Windows build uses the static C runtime (`+crt-static`) so no extra C runtime DLL is needed; it is built in CI and not launched here. Archives keep per-asset `.sha256` files and `SHA256SUMS.txt`.
- **Curated material library: 26 presets across seven families.** Twelve new presets join the fourteen existing ones: `brushed_steel`, `cast_iron`, `copper_patina` (metal); `sandstone`, `marble` (stone); `oak_parquet` (wood); `burlap`, `velvet` (fabric); `asphalt`, `mossy_ground` (ground); `enamel_paint` (paint); `comic_ink` (stylised). Every preset has real lit, tiled and graph renders in `examples/renders/`, a map set folder, and a library entry tagged with its family. `preset_family()` and `PRESET_FAMILIES` expose the families.
- **Measured 4K and published benchmarks.** `scripts/benchmark.sh` runs the public CPU-evaluation + lit-preview benchmark, `--check` is a CI regression gate (2.5x CPU-eval baseline) and `--4k` records the 4K target. Committed results are in `benchmarks/baseline.json`, `benchmarks/latest.json` and `benchmarks/4k.json`; [BENCHMARKS.md](BENCHMARKS.md) labels the renderer as software rasteriser or hardware GPU and names the VM. On VM `358t8yl4um` (observed 4 vCPU Xeon E-2386G, 7.8 GiB RAM, no GPU, llvmpipe software Vulkan), the six-node `enamel_paint` preset rendered 4096x4096 seven-map output in 16.40 s CPU evaluation / 20,171 ms total wall time. The 21-node `brick_wall` preset at 4096 was killed by OOM on that 7.8 GiB VM and is reported as not completed. No hardware GPU timing is claimed.
- **Complete documentation set.** New [USER_GUIDE.md](USER_GUIDE.md), [API.md](API.md), [MIGRATION.md](MIGRATION.md), [TUTORIALS.md](TUTORIALS.md) (four tutorials), [PARITY.md](PARITY.md), [BENCHMARKS.md](BENCHMARKS.md) and [docs/README.md](README.md) index. [NODES.md](NODES.md) (74 built-in nodes plus plugin-supplied nodes) and [MCP.md](MCP.md) (34 tools) are regenerated in CI and diffed against the binary; `scripts/check-docs.sh` checks required docs, local links, tutorial count and API coverage.
- **Parity matrix from published docs only.** [PARITY.md](PARITY.md) compares Glaze with Blender, Substance 3D Designer, Material Maker and ArmorPaint, with linked official documentation and `Documented` / `Unknown` cells (Unknown means not verified, not absent), plus a site-ready HTML table and an explicit no-speed-comparison rule.
- **Carried-forward features shipped:** star ratings and favourites stored in the library (`glaze library rate`, `--favourite`/`--min-stars` filters); portable library pack export/import (`glaze library pack-export|pack-import`, validated paths, projects and thumbnails); resumable batches by job id (`glaze batch run --resume`, checks recorded files and sizes); per-job log files (`--logs <dir>` or default `batch-logs/`, `--no-logs`); per-job progress (`--progress` start/done lines and `BatchProgress` core callback). Tests cover ratings, packs, resume, logs and progress.
- **Roadmap status:** v1.0.0 completes the roadmap. The project moves to maintenance on the 1.x line under the format compatibility guarantee.

### v1.0.0 known limits

- No hardware GPU was available. Lit previews and editor screenshots ran only with Mesa llvmpipe (software Vulkan) on Linux; hardware GPU behaviour and performance are not verified.
- macOS and Windows builds are produced by CI but were not launched here. All binaries are unsigned. The Linux `.deb` is built and inspected, not installed in this environment.
- The 4K render target was measured on a six-node preset; the heavier `brick_wall` preset ran out of memory on the 7.8 GiB VM.
- Exported assets target Unity, Unreal, glTF, USD and generic conventions and are checked by tests/parsers, not opened inside those tools.

### After v1.0.0

These items were in the v1.0.0 sketch or earlier leftovers and are **not shipped**; they are not half-built:

- Multi-threaded evaluation inside a single job (v1.0.0 parallelises across jobs with `--jobs N`; one job uses one CPU thread). **Shipped in v1.1.0.**
- Optional GPU compute path for material evaluation with CPU fallback (only lit previews use wgpu; map generation is CPU-only). **Still open after v1.1.0.**
- Watch folders for the material library (scanning stays explicit). **Shipped in v1.1.0 (CLI watch and editor auto-rescan).**
- Cross-project plugin packs / plugin registry (plugins remain folder-local declarative JSON specs; library packs carry materials, not plugins). **Still open after v1.1.0.**
- Remote or headless render workers and a distributed queue (batch farm runs locally). **Still open after v1.1.0.**
- Editor UI for star ratings, favourites and library packs, and a live per-job progress bar in the Batch panel (the CLI/core features ship; the editor panels do not expose them yet). **Shipped in v1.1.0.**
- 4K preset coverage for heavier presets on low-memory machines (memory-aware tiling or streaming evaluation). **Still open after v1.1.0.**

## v1.2.0 - GitHub Primer UI

Shipped. This release.

- **Primer theme module.** New `primer` module in `glaze-app` carries GitHub Primer tokens from `@primer/primitives` 11.10.1 (functional light and dark colour roles for foreground, background, border, accent, success, attention, danger and controls; type scale 12/14/16/20/32/40px; 4px spacing scale; 3/6/12px radii; 28/32/40px control heights). The editor uses Primer's system font stack (platform UI sans and monospace fonts with egui fallbacks). Tokens are pinned by unit tests against the upstream light and dark values.
- **Every surface restyled with Primer components.** Native egui ports of Primer buttons (default, primary, danger, invisible, small, icon), underline tabs, toggle switch, checkbox, text input, badges, notices, cards, list rows, thin rules, progress bars and dialogs replace the previous ad-hoc colours and controls. The toolbar, node canvas chrome, Layers, parameter inspector, project settings, error list, Library, Batch, Groups, Plugins, Export dialog, Settings window and status bar all use the active palette and components. The canvas uses inset and muted neutrals, tinted node headers, category accent stripes, selected/error borders and muted wires.
- **Real Octicons, no typed glyphs or emoji.** 63 real 16px Octicon SVGs from `@primer/octicons` 19.44.0 are committed under `crates/glaze-app/assets/octicons/` with the licence; white 64px PNG rasters are embedded and tinted with Primer foreground tokens at draw time. Every toolbar, panel, list, rating, favourite, dialog and status icon is an Octicon; typed glyph and emoji icon buttons are gone.
- **Working light, dark and system appearance.** System is the default and follows the OS theme; Light and Dark override and persist to `glaze/settings.json` (`GLAZE_SETTINGS_PATH` overrides the path). The toolbar has a quick sun/moon toggle and a Settings button; the Settings window (`--view settings`) offers System/Light/Dark tabs and palette swatches. `glaze-app --theme system|light|dark` overrides the mode for one run. Both modes are contrast-checked by token tests.
- **Real screenshots in both modes.** The editor window is captured under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner as `editor-light.png` and `editor-dark.png`, inspected, and added to the Showcase inventory (15 editor screenshots). The UI smoke suite checks the light and dark screenshots and the Settings view. No timing claim is made for this release; no new performance number was measured on VM `358t8yl4um`.
- **Docs and tests.** New [DESIGN.md](DESIGN.md) records the Primer token sources, components, Octicons pipeline, appearance behaviour, verification and limits. README, docs index, user guide, changelog and CI docs checks are updated for 1.2.0. Unit tests cover tokens, theme parsing/resolution, scales, embedded icons and checkbox/toggle helpers; UI smoke tests cover light/dark/settings. Workspace suite: 155 tests.

### v1.2.0 known limits

- No hardware GPU was available; the light/dark screenshots and UI tests ran only under Xvfb with Mesa llvmpipe (software Vulkan) on Linux. Hardware GPU rendering and hardware timing are not verified.
- macOS and Windows builds are produced by CI but were not launched here. All binaries are unsigned.
- Primer React is not embedded: this is a native Rust/egui port of Primer tokens and component visuals. Components not used by the editor are not ported. Mona Sans is not bundled; platform UI fonts with egui fallbacks are used, so glyph shapes vary slightly by OS. Native OS file dialogs do not follow Primer colours.
- Functionality, CLI, MCP (34 tools) and `.glaze` format v3 are unchanged apart from the new `--theme` flag and `settings` view.

### After v1.2.0

These items remain open and are not half-built:

- [ ] Optional GPU compute path for material evaluation with CPU fallback (only lit previews use wgpu; map generation is CPU-only). **Still open after v1.3.0.**
- [x] Cross-project plugin packs / plugin registry (plugins remain folder-local declarative JSON specs; library packs carry materials, not plugins). **Shipped in v2.6.0: packs carry plugin specs, `glaze plugins pack-import|pack-export|pack-list`, MCP tools and the editor Plugin packs registry.**
- [x] Remote or headless render workers and a distributed queue (the batch farm runs locally). **Headless worker shipped in v1.4.0; distributed queue with workers and TLS shipped in v2.1.0/v2.2.0.**
- [x] 4K preset coverage for heavier presets on low-memory machines (memory-aware tiling or streaming evaluation). **Shipped in v1.3.0.**
- [x] Editor Batch panel controls for resume and log folders (the editor runs all queued jobs fresh and does not expose `--resume` or `--logs` yet; the CLI and core expose them). **Shipped in v1.3.0.**
- [ ] Bundle a licensed web font if Cudic wants exact Mona Sans glyphs on every OS instead of the Primer system font stack.

### After v1.3.0

These items remain open and are not half-built:

- [ ] Optional GPU compute path for material evaluation with CPU fallback (only lit previews use wgpu; map generation is CPU-only).
- [x] Cross-project plugin packs / plugin registry (plugins remain folder-local declarative JSON specs). **Node and material preset packs shipped in v1.4.0; plugin specs in packs, deterministic export and the registry shipped in v2.6.0.**
- [x] Remote or headless render workers and a distributed queue (the batch farm runs locally). **Shipped in v1.4.0 as a documented headless worker with a stable atomic report; there is no queue server, leasing or worker registry.**
- [ ] Bundle a licensed web font if Cudic wants exact Mona Sans glyphs on every OS instead of the Primer system font stack.
- [x] Larger graph-editor gaps: flattening a layer stack into a single material and nested group editing (layers remain a live stack; groups expand at evaluation). **Nested group enter/leave and flatten shipped in v1.4.0; layer-stack flatten shipped in v1.9.0 and is proven byte-identical through tests and exported maps in v2.6.0.**

## v3.2.0 - Prompt to graph, and a true parity matrix

Shipped in v3.2.0.

- [x] **Prompt to graph, offline and deterministic.** `glaze-core/src/design.rs` parses material nouns, finish adjectives (`rusty`, `wet`, `worn`, `polished`, `painted`, `fabric`), scale words and wear words into a built-in library of 12 recipes (iron, brass, copper, slate, stone, brick, wood, fabric, concrete, marble, leather, asphalt) that map to real nodes. Every prompt produces a strictly validated editable graph plus variants (default 3) that differ by seed, noise family (fbm, turbulence, voronoi) and wear amount. No network call and no API key. Unknown prompts choose and state a closest recipe and still build a valid graph, never a blank one. Output is deterministic and byte-identical across reruns.
- [x] **Wired everywhere.** CLI `glaze design "<prompt>" [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]` writes `variant-N.glaze`, `design.json` and optional per-variant CPU map sets. MCP adds `glaze_design` (matching arguments) and `glaze_list_design_recipes` (88 tools total). The editor Design panel (toolbar Design tab or `--view design`) uses Primer tokens and Octicons only in light and dark modes, with a prompt box, real variant thumbnails, empty/loading/error/done/fallback states, full keyboard reach, and **Insert as new project** / **Replace current graph** as one undo step each.
- [x] **Honest limits.** Docs and UI state that this is a local recipe engine, not a language model, and that unknown prompts fall back to a stated closest recipe. `docs/PROMPTS.md` documents the parser, recipes, variants, CLI/MCP/editor wiring and limits.
- [x] **True parity matrix.** `docs/PARITY.md` rebuilt for v3.2.0 with real counts (122 built-in nodes, 38 top-level CLI commands, 88 MCP tools, format v5) and real statuses based on published official documentation only. No speed comparison and no claim another tool's published docs do not support; malformed rows and stale v1.8.0/v2.3.0 sections removed.
- [x] **Benchmarks.** `scripts/bench_v320.py` wrote `benchmarks/v320.json` on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MiB RAM, no hardware GPU), release build, CPU timings only: prompt to inserted graph in the real Editor model had median 0.5 ms and mean 0.585 ms (24 nodes, 33 links); generated variant 1 rendered at 1024 px in 1.03 s and at 2048 px in 4.925 s; all three variants rendered in 3.555 s wall at 1024 px and 16.638 s wall at 2048 px; every `.glaze` file and every rendered PNG map matched byte for byte by SHA-256 between two independent runs at both sizes. No hardware GPU timing and no other-tool comparison is claimed.
- [x] **Full-quality UI.** Primer light and dark tokens, Octicons only, no typed glyphs or emoji, fits 1440x900 and 1280x800. New 1440x900 screenshots in both themes captured by Showcase and inspected: `design-empty-{dark,light}`, `design-loading-{dark,light}`, `design-error-{dark,light}`, `design-done-{dark,light}`, `design-fallback-{dark,light}` and `design-inserted-{dark,light}`.
- [x] **Docs and repo upkeep.** Version 3.2.0 everywhere, README, CHANGELOG, ROADMAP, FORMAT (still v5, no format change), NODES (122 nodes, regenerated), MCP (88 tools, regenerated), CLI, API, USER_GUIDE, DESIGN, EVALUATION, PERFORMANCE, BENCHMARKS, DECISIONS, PROGRESS, PROMPTS, PARITY and `docs/releases/v3.2.0.md`; `scripts/check-docs.sh` passes.
- [x] **Release bar.** Annotated tag `v3.2.0`, GitHub Release with this CHANGELOG section as body and nine checksum-verified assets, CI, Showcase and Release green.

### v3.2.0 known limits and open items

- Prompt-to-graph is a deterministic keyword recipe engine, not a language model: synonyms outside the documented keyword lists are ignored and the engine maps to 12 built-in recipes. Edit the generated graph as usual for finer control.
- Editor variant thumbnails are 160 px base-colour swatches, not lit 3D previews; full renders, normals and AO go through the normal Glaze pipeline.
- FBX export and import, native `.sbs`/`.sbsar`, GPU compute evaluation, a Mona Sans bundle, code signing, any website repository and any network/API-key dependency remain out and open (Cudic's calls).
- macOS and Windows binaries are CI-built, unsigned and not launched here. All benchmark numbers are CPU timings on VM `nei3k2ikg0`; no hardware GPU timing is claimed. No hardware GPU was available; lit previews, 3D viewport renders and editor screenshots use Mesa llvmpipe software Vulkan.

## v3.1.0 - Live editor evaluation, shared cache and cache inspector

Shipped. This release.

- [x] **Editor evaluation off the UI thread.** Preview, refine and export run on background workers with real wave progress and elapsed time, a working Cancel button and stale-result dropping so a newer edit wins. Input, panning, node dragging and panel switching stay responsive during a 4096 px render.
- [x] **Resolution ladder.** Every edit submits an instant 128 px preview and at most one refine at the picked project resolution after a debounce; a newer edit cancels the previous refine. Refine reuses the shared incremental cache for untouched branches.
- [x] **One persistent namespaced cache.** Editor, CLI, MCP, batch and queue share the on-disk `eval_cache`, now laid out as `namespaces/<project-slug>-<hash8>/` with per-namespace `meta.json` and cap so a second project cannot evict the first. Cached output is byte-identical to a fresh serial render (`--threads 1`), including `packed.png`; tests assert it.
- [x] **Cache inspector.** Editor panel with namespace list (project, entries, size, hit rate, last used), Prune oldest and Clear this project with confirm and plain result messages, empty/loading/error/done states and keyboard reachability. CLI `glaze cache list|prune|clear [--project NAME] [--json]`, MCP `glaze_cache_list`, `glaze_cache_prune`, `glaze_cache_clear` and `glaze_cache` actions, and [CACHE.md](CACHE.md) with key, cap, pruning policy and what is never cached.
- [x] **Full-quality UI.** Primer light and dark tokens, Octicon SVGs only, no typed glyphs or emoji. Six new 1440x900 screenshots in both themes captured by Showcase and inspected: `cache-inspector-{dark,light}`, `editor-render-progress-{dark,light}` and `editor-ladder-{dark,light}`.
- [x] **Benchmarks.** `scripts/bench_v310.py` wrote `benchmarks/v310.json` on VM `nei3k2ikg0` (CPU timings only, no hardware GPU): editor UI frame time during a 4096 px render, time to first preview after an edit, refine warm versus cold, second-render hit rate, second-project namespace isolation proof, and SHA-256 equality of every map plus `packed.png` against a fresh serial render. Measured numbers are in [BENCHMARKS.md](BENCHMARKS.md).
- [x] **Docs and repo upkeep.** Version 3.1.0 everywhere, README, CHANGELOG, ROADMAP, FORMAT (still v5, no format change), NODES and MCP regenerated, CLI, API, EVALUATION, PERFORMANCE, BENCHMARKS, USER_GUIDE, DECISIONS, PROGRESS, CACHE and `docs/releases/v3.1.0.md`; `scripts/check-docs.sh` passes.
- [x] **Release bar.** Annotated tag `v3.1.0`, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI, Showcase and Release green.

### v3.1.0 known limits and open items

- FBX export, native `.sbs`/`.sbsar`, GPU compute evaluation, a Mona Sans bundle and code signing remain out and open (Cudic's calls).
- The editor UI frame-time measurement uses the real `GlazeApp::update_ui` code in a headless egui loop paced at 60 Hz on the named VM, because the VM has no display server; the same update loop runs in the Xvfb window used by Showcase. All numbers are CPU timings on VM `nei3k2ikg0`; no hardware GPU timing is claimed.
- macOS and Windows binaries are CI-built, unsigned and not launched here. Image nodes stay out of the incremental node cache and use the image decode cache; feedback (`graph_iterate`) graphs bypass the disk cache.

## v3.0.0 - Parallel branches, incremental re-render and thread control

Shipped.

- [x] **Parallel CPU evaluation inside one job.** Ready nodes of a wave evaluate on up to the configured CPU thread pool inside one job, not only whole jobs in parallel. Results merge in deterministic wave/id order, so every map and the packed map are byte-identical to serial evaluation (`--threads 1`). Streamed spill files go into the existing `SpillSession` folder and are cleaned on drop and on error. Core tests compare serial and four-thread output bit for bit and check spill cleanup.
- [x] **Incremental re-render.** An on-disk content-hash cache (`glaze_core::eval_cache`) stores evaluated node output sets keyed by the node graph hash, node parameters, resolution, project seed and evaluation mode. A rerun after a small edit loads unchanged branches from disk and re-evaluates only the edited branch; loaded raw `f32` samples are byte-identical to a fresh render. The cache is size-capped (default 1024 MiB, oldest-first pruning), corrupt entries are removed and it is user-clearable with `glaze cache clear` and Settings **Clear cache**. Hits, misses and load/store timings are reported in `MemoryReport`, `glaze eval --json`, batch and queue reports, MCP and the editor.
- [x] **Thread control.** `--threads N` on the CLI (including `glaze batch run`, `glaze queue`, `glaze export` and `glaze-app`), `GLAZE_THREADS`, an optional MCP `threads` argument on every tool (applied for that call only), and a Settings thread picker with **Default**. Reports carry the real `threads_used` value.
- [x] **Full-quality UI.** Primer light and dark tokens, Octicon SVGs only, no typed glyphs or emoji: Settings shows the thread picker, incremental cache size, **Clear cache** and hit/miss/timing readout; Batch and Queue panels show threads used and cache reuse per job. Six new 1440x900 screenshots in both themes captured by Showcase and inspected: `settings-threads-{dark,light}`, `batch-threads-{dark,light}` and `queue-threads-{dark,light}`.
- [x] **Benchmark.** `scripts/bench_v300.py` wrote `benchmarks/v300.json` on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, no hardware GPU), CPU timings only: serial vs parallel for painted_metal and engine_trim at 2048 and 4096 px, incremental rerun after one parameter edit, peak RSS per case, and SHA-256 equality of every map and `packed.png` against the serial render. Measured: painted_metal 2048 px serial eval 23,857.7 ms vs parallel eval (4 threads) 17,658.1 ms (1.351x), wall 25,424.6 ms vs 19,579.8 ms, peak RSS 1194.0 MB vs 1226.2 MB; painted_metal 4096 px serial eval 184,087.0 ms vs parallel 137,341.2 ms (1.34x), wall 192,863.7 ms vs 144,513.8 ms, peak RSS 4746.1 MB vs 4554.3 MB; engine_trim 2048 px serial eval 24,499.1 ms vs parallel 18,547.7 ms (1.321x), peak RSS 1193.9 MB vs 1178.1 MB; engine_trim 4096 px serial eval 156,768.8 ms vs parallel 120,145.0 ms (1.305x), peak RSS 4745.9 MB vs 4554.3 MB. Incremental rerun after `base_metal` `value` 0.94 -> 0.74 (4 threads, 38 cache hits, 3 misses): painted_metal 2048 px cold eval 29,512.6 ms, rerun eval 8,347.3 ms vs fresh serial 26,356.7 ms (3.158x), rerun peak RSS 1001.6 MB; painted_metal 4096 px cold 164,449.4 ms, rerun 28,938.9 ms vs fresh serial 168,539.2 ms (5.824x), rerun peak RSS 3977.6 MB; engine_trim 2048 px cold 22,225.2 ms, rerun 5,352.0 ms vs fresh serial 25,738.3 ms (4.809x), rerun peak RSS 1001.6 MB; engine_trim 4096 px cold 155,819.3 ms, rerun 28,209.0 ms vs fresh serial 157,800.5 ms (5.594x), rerun peak RSS 3977.7 MB. All eight outputs (seven maps plus packed.png) match the serial or fresh serial render by SHA-256 in every case.. CPU timings only; no hardware GPU or other-tool comparison claim.
- [x] **Docs and repo upkeep.** Version 3.0.0 everywhere, README, CHANGELOG, ROADMAP, FORMAT (still v5, no format change), NODES (122 nodes, regenerated), MCP (83 tools, regenerated, `threads` argument), CLI, BATCH, EXPORT, EVALUATION, API, USER_GUIDE, DECISIONS, PROGRESS, PERFORMANCE, BENCHMARKS and `docs/releases/v3.0.0.md`; `scripts/check-docs.sh` passes.
- [x] **Release bar.** Annotated tag `v3.0.0`, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI, Showcase and Release green.

### v3.0.0 known limits and open items

- FBX export, native `.sbs`/`.sbsar`, optional GPU compute evaluation, bundling Mona Sans and code signing remain out and open (Cudic's calls).
- The incremental node cache stores whole node output sets; the default cap balances reuse against disk use at 2048/4096 px. Nodes whose output is larger than the configured cap are evaluated and not stored.
- macOS and Windows binaries are CI-built, unsigned and not launched here. All benchmark numbers are CPU timings on VM `nei3k2ikg0`; no hardware GPU timing is claimed.

## v2.9.0 - Streamed batch and queue, real queue logs and spill control

Shipped. This release.

- [x] **Streamed batch and queue.** Batch farm jobs (`glaze batch run`, worker jobs), render queue workers (sequential and distributed coordinator, including the editor Queue panel) and `glaze export` / MCP `glaze_export_interchange` route CPU work at 2048 px and above through the v2.8.0 row-streamed path. Presets use `export_preset_streamed` and generic PNG targets use `export_target_streamed`; other target/format combinations materialise from the streamed plan after streamed evaluation. A 4096 px painted_metal seven-map batch job completed with measured peak RSS 2826.3 MB (spill 3072.0 MB) and a 4096 px queue job completed with measured peak RSS 2825.8 MB (spill 3072.0 MB). Every exported map and tiled preview stays byte-identical: `crates/glaze-core/tests/v290_features.rs` pins all seven painted_metal 4096 px map SHA-256 values against the v2.8.0 output in the ignored `heavy_4096_batch_streamed_matches_v280_sha256` release test, and `batch-report.json` and the queue report carry measured `peak_rss_kb`, a per-job `MemoryReport` and the per-job log path. Measured on `benchmarks/v290.json`: batch painted_metal 4096 px seven maps − median wall 178,801.8 ms, peak RSS 2826.3 MB, spill written 3072.0 MB, peak spill 3072.0 MB, all seven map SHA-256 values match the v2.8.0 output; queue painted_metal 4096 px basecolor − median wall 207,578.3 ms, peak RSS 2825.8 MB, spill 3072.0 MB, basecolor SHA-256 matches; export painted_metal 2048 px basecolor with custom spill − median wall 28,605.9 ms, peak RSS 810.0 MB, spill 768.0 MB, zero spill residue; example queue 128 px four jobs with `--queue-log-dir` − median wall 103.9 ms over 3 runs, peak RSS 23.1 MB, four log files written each run. CPU timings only; no hardware GPU timing and no comparison to other tools is claimed.
- [x] **Real queue log files.** Queue runs write one log file per job into the resolved log folder (`batch-logs/` next to the queue file by default, `--queue-log-dir`, `GLAZE_QUEUE_LOG_DIR`, or the Queue panel field with Browse and Default). Logs use the batch log content class (`job`, `project`/`document`, `out`, target/format/size, status, timings, output bytes, `peak_rss_kb`, memory and spill fields, file list). `QueueJobRecord.log` and the queue report name the log path per job; resume refreshes the log in the current folder. CLI, MCP (`glaze_queue_run`, `glaze_queue_drain`, `log_dir`) and editor UI tests cover it end to end.
- [x] **Spill control.** Streamed spill folder selection: `--spill-dir DIR` CLI flag, `GLAZE_SPILL_DIR` environment variable, and the editor Settings **Spill folder** field with Browse and Default. Precedence is explicit override, then environment variable, then the system temp folder. Each run uses a unique `glaze-stream-<pid>-<stamp>` subfolder that is removed on drop and on every error path; `check_spill_dir` refuses a path that is a file. `MemoryReport`, `glaze eval --json`, batch/queue reports, CLI memory lines and the editor Settings panel report `spill_bytes_written` and `peak_spill_bytes` (plus last-session stats in the editor).
- [x] **Full-quality UI.** Primer light and dark tokens, Octicon SVGs only, no typed glyphs or emoji. Six new 1440x900 screenshots in both themes captured by Showcase and inspected: `settings-spill-{dark,light}`, `queue-logs-{dark,light}` and `queue-logs-default-{dark,light}`.
- [x] **Benchmark.** `scripts/bench_v290.sh` / `scripts/bench_v290.py` wrote `benchmarks/v290.json` on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, no hardware GPU), CPU timings only with no hardware or other-tool comparison claim: streamed batch at 4096 px, streamed queue at 4096 px, streamed export at 2048 px with spill directory cleanup, and real queue log writing at 128 px.
- [x] **Docs and repo upkeep.** README, CHANGELOG, ROADMAP, FORMAT (still v5), NODES (122 nodes, regenerated), MCP (83 tools, regenerated), CLI, BATCH, EXPORT, EVALUATION, API, USER_GUIDE, DECISIONS, PROGRESS, PERFORMANCE, BENCHMARKS, `docs/releases/v2.9.0.md`; `scripts/check-docs.sh` passes.
- [x] **Release bar.** Version 2.9.0 everywhere, annotated tag `v2.9.0`, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI, Showcase and Release green.

### v2.9.0 known limits and open items

- FBX export, native `.sbs`/`.sbsar`, optional GPU compute evaluation, bundling Mona Sans and code signing remain out and open (Cudic's calls).
- Target or format combinations other than generic PNG 8/16-bit (Unity/Unreal/glTF/USD, EXR, TIFF, glTF material) use streamed evaluation but materialise the final maps before `export_target`; generic PNG 8/16-bit presets and maps never build whole final f32 maps.
- macOS and Windows binaries are CI-built, unsigned and not launched here. All benchmark numbers are CPU timings on VM `nei3k2ikg0`; no hardware GPU timing is claimed.
- No hardware GPU was available; lit previews, 3D viewport renders and editor screenshots use Mesa llvmpipe software Vulkan.

## v2.8.0 - Streamed map output, image decode cache and queue resume

Shipped in v2.8.0.

- [x] **Fully streamed final map output.** `evaluate_streamed_maps` / `evaluate_streamed_maps_with_threads` evaluate each material subgraph on its own, spill material node outputs to temporary row files (`SpillSession`) and build the final canonical maps and packed map one scanline at a time (`StreamedMaps::map_row`, `packed_row`); no whole final f32 map buffers exist. Streamed row PNG writers encode straight from the row generator with byte-identical output. `glaze render` uses it at 2048 px and above on CPU. Every map SHA-256 and the tiled preview remain equal to v2.7.0 (pinned in `heavy_4096`, plus `v280_features.rs` coverage). Measured on VM `nei3k2ikg0`: painted_metal 2825.6 MB peak RSS (v2.7.0 5001.9 MB), engine_trim 2825.9 MB (5002.0 MB), laminated_floor 2122.0 MB (5130.4 MB), all 8 files SHA-256 equal.
- [x] **On-disk image decode cache.** Content-hash (SHA-256) keyed, size-capped (default 512 MiB), user-clearable cache for image nodes with oldest-mtime eviction and corrupt-entry recovery. CLI `glaze cache info|clear`, MCP `glaze_cache`, editor Settings **Image decode cache** section with Clear cache and current size. `glaze eval --json` reports measured disk hits/misses and timings; benchmark measured cold miss 21.5 ms wall / 5.042 ms disk vs warm hit 19.2 ms / 1.244 ms at 128 px.
- [x] **Cross-platform `MemoryReport.peak_rss_kb`.** Real high-water values on Linux (`VmHWM`, `getrusage` fallback), macOS (`getrusage` bytes to KiB) and Windows (`K32GetProcessMemoryInfo` `PeakWorkingSetSize` bytes to KiB); `null` only where the OS gives no value; documented per platform.
- [x] **Queue panel batch resume.** Queue panel shows whether a resume plan exists for the active job file, the resolved log folder with Browse/Default, and a **Resume ok jobs** toggle matching the Batch panel; `--queue-resume` and `--queue-log-dir` flags.
- [x] **Full-quality UI.** Primer light/dark tokens, Octicon SVGs only, no typed glyphs or emoji. Six new 1440x900 screenshots in both themes captured by Showcase: `settings-cache-{dark,light}`, `queue-resume-{dark,light}` and `queue-resume-default-{dark,light}`.
- [x] **Benchmark.** `scripts/bench_v280.sh` / `scripts/bench_v280.py` wrote `benchmarks/v280.json` on VM `nei3k2ikg0` (CPU only, no hardware GPU): 4096 px streamed wall time/peak RSS against v2.7.0 with SHA-256 equality of all 8 files, and image cache cold miss vs warm hit timings.
- [x] **Docs and repo upkeep.** README, CHANGELOG, ROADMAP, FORMAT (still v5), NODES (122 nodes, regenerated), MCP (83 tools, regenerated), CLI, EVALUATION, API, USER_GUIDE, DECISIONS, PROGRESS, PERFORMANCE, BENCHMARKS, `docs/releases/v2.8.0.md`; `scripts/check-docs.sh` passes.
- [x] **Release bar.** Version 2.8.0 everywhere, annotated tag `v2.8.0`, GitHub Release with the CHANGELOG body and nine checksum-verified assets, CI, Showcase and Release green.

### v2.8.0 known limits and open items

- FBX export, native `.sbs`/`.sbsar`, optional GPU compute evaluation, bundling Mona Sans and code signing remain out and open (Cudic's calls).
- The Queue panel log folder is a resolved display/field only; v2.8.0 does not write per-job queue log files.
- No hardware GPU was available; all benchmark numbers are CPU timings on VM `nei3k2ikg0`, and macOS/Windows binaries are CI-built and unsigned.
- During 4096 px streaming, spilled material row files temporarily use disk space (about 1 GB to 1.3 GB per 4096 px material set); the spill folder is removed when the plan is dropped.

## v2.7.0 - Big maps on small machines, Batch resume controls and memory report

Shipped. This release.

- [x] **Big maps on small machines.** `evaluate_auto` already streams at 2048 px and above; v2.7.0 lowers its peak memory further: material and layer node outputs are moved out of the output map instead of cloned, remaining pinned outputs are cleared before export, the OpenGL normal export skips its clone, colour PNG encoding reads samples directly, and `preview_tiled.png` is written as a true 2x2 tiled preview row by row through a streaming PNG writer instead of building an 8192x8192 f32 image. Every `Evaluation` carries `MemoryReport` (`mode`, `streaming`, `tiled_output`, `intermediates_released`, `outputs_retained`, `outputs_total`, `material_map_bytes`, `peak_rss_kb`), printed by `glaze render`, `glaze export`, `glaze preset`, emitted by `glaze eval --json`, and shown in the editor Settings panel. Tests compare SHA-256 of every exported map and the tiled preview between the single pass and streaming/tiled output where the single pass fits (brick_wall at 4096 px, heavy presets at 512 px) and pin every map SHA-256 for painted_metal, engine_trim and laminated_floor at 4096 px in the release `heavy_4096` test (`crates/glaze-core/tests/v270_features.rs`).
- [x] **Editor Batch panel: resume and log folders.** The Batch panel has Browse for the job file and log folder, Default to return to `batch-logs/` next to the job file, a live resolved `Logs:` line, a resume plan line (previous report found or not), a danger notice when the log folder is a file (Start refuses to run), and the finished report shows the resumed job count. `glaze-app --batch-resume` and `--batch-log-dir DIR` expose the state for tests and screenshots; MCP `glaze_batch` accepts `log_dir`. `crates/glaze-cli/tests/v270_features.rs` and `crates/glaze-mcp/tests/v270_features.rs` cover the resume and log-folder behaviour.
- [x] **Image help text fix.** The Image panel details box now says relative paths resolve against the project file folder first, then fall back to the working directory. Other occurrences were audited: the image node docs, CLI help and v2.6.0 entry already had the correct rule; the v2.5.0 decision entry is historical and the mesh AO/OBJ path text is a separate node that still resolves from the working directory.
- [x] **Full-quality UI.** Primer tokens light and dark, Octicon SVGs only, no typed glyphs or emoji. Six new 1440x900 screenshots in both themes captured by Showcase: `batch-resume-{dark,light}.png`, `image-help-{dark,light}.png` and `settings-memory-{dark,light}.png`.
- [x] **Docs and repo upkeep.** README, CHANGELOG, ROADMAP, FORMAT (still v5, no format change), NODES (122 nodes, regenerated and diffed), CLI, MCP (82 tools, regenerated and diffed), BATCH, EVALUATION, PROGRESS, API, USER_GUIDE, DECISIONS, PERFORMANCE, BENCHMARKS and `docs/releases/v2.7.0.md`; `scripts/check-docs.sh` passes.
- [x] **Benchmarks.** `scripts/bench_v270.sh` / `scripts/bench_v270.py` wrote `benchmarks/v270.json` on VM with 4096 px timings for painted_metal, engine_trim and laminated_floor, peak RSS single pass against tiled for brick_wall and layered_stone_wall with SHA-256 equality of every map, and batch first-run and resume timing with per-job logs. CPU timings only; no hardware GPU or comparison claim.
- [x] **Release bar.** Version 2.7.0 everywhere, annotated tag `v2.7.0`, GitHub Release with this CHANGELOG section as body and nine checksum-verified assets, CI, Showcase and Release green.

### v2.7.0 known limits and open items

- FBX export stays out and unsupported; native `.sbs`/`.sbsar` stays out and unsupported; code signing stays out (macOS and Windows builds are unsigned). These are Cudic's calls and remain open.
- Optional GPU compute evaluation for material maps stays optional and unsupported on this VM (no hardware GPU); only lit previews and the 3D viewport use wgpu. All map evaluation timings are CPU timings.
- Mona Sans is not bundled (Primer system font stack is used).
- The three heaviest presets at 4096 px peak around 5.0 GiB RSS with streaming/tiled output; that fits an 8 GiB machine but is not a phone-class budget. Final maps still materialise as f32 buffers before PNG encoding. The single pass is not run for the three heaviest presets in the benchmark harness because it does not fit a low-memory VM.
- `MemoryReport.peak_rss_kb` is the process high-water mark from Linux `/proc/self/status` (`VmHWM`), not a per-evaluation allocation counter, and is `null` on macOS and Windows.
- The streaming take path is used when the base material is a material node and the project has no channel nodes, output markers or enabled channel pack; other graphs keep the clone path.
- `--resume` matches the previous report and output files; deleting the report or changing job outputs reruns the job. Batch resume/log controls remain absent from the Queue panel (the queue has its own state file and resume).

## v2.6.0 - Plugin packs, layer flatten proof and portable image paths

Shipped. This release.

- [x] **Cross-project plugin packs and a plugin registry.** Packs carry materials, groups, node presets and declarative plugin specs. Pack manifests take an optional `pack_version`; the registry reports each installed pack's version, source (`bundled` or install/export folder), enabled state and per-plugin load state with skip reasons. Export produces deterministic sorted files (data files in sorted relative path order, canonical `pack.json` sorted by id), and both export and import run the strict pack validation: unknown fields, bad parameter ranges, duplicate ids and built-in node shadowing are rejected with the reason named. CLI `glaze plugins pack-export <id> <out>`, `pack-import <folder>`, `pack-list`; MCP `glaze_plugin_pack_export`, `glaze_plugin_pack_import`, `glaze_plugin_pack_list`; editor Plugins panel Plugin packs section. This closes the cross-project plugin packs roadmap item open since v1.0.0.
- [x] **Flatten a layer stack into a single material.** One document operation replaces the stack with one `baked_material` node graph with equal output: CLI `glaze layer flatten`, MCP `glaze_flatten_layers` and the editor Layers panel Flatten action. Tests compare every rendered map and encoded PNG byte for byte before and after flatten (core, CLI exported maps, MCP tool); the benchmark compares exported map folders with `diff -r`.
- [x] **Image node portability.** Relative image paths resolve against the project file first and fall back to the working directory; saving keeps paths relative (absolute paths inside the project folder are rewritten, paths outside stay absolute, so migration is lossless); one decode cache is shared by all image nodes in an evaluation run; missing files fail with a clear error naming the node, raw path and resolved path. `glaze migrate --out` rewrites absolute paths under the target folder to relative paths. Format stays v5 (no new serialized fields). Example `examples/materials/v260_image_relative.glaze`.
- [x] **Full-quality UI.** Primer tokens light and dark, Octicon SVGs only, no typed glyphs or emoji. Plugins panel Plugin packs registry section and Image panel path resolution note; eight new 1440x900 screenshots in both themes: `plugins-packs-{dark,light}.png` and `image-relative-{dark,light}.png`.
- [x] **Docs and repo upkeep.** README, CHANGELOG, ROADMAP, FORMAT, NODES (regenerated, 122 nodes), CLI, MCP (regenerated and diffed, 82 tools), PLUGINS, PACKS, PROGRESS, API, USER_GUIDE, DECISIONS, PERFORMANCE, BENCHMARKS and `docs/releases/v2.6.0.md`. Repository description, topics, README links and folder layout stay correct.
- [x] **Benchmarks.** `scripts/bench_v260.sh` / `scripts/bench_v260.py` wrote `benchmarks/v260.json` on VM `nei3k2ikg0` with CPU timings for plugin pack import/list/export, relative and shared-decode image evaluation, layer flatten and byte-equal map export. No hardware GPU timing or comparison claim.
- [x] **Release bar.** Version 2.6.0 everywhere, annotated tag `v2.6.0`, GitHub Release with the CHANGELOG section as body and nine checksum-verified assets, CI, Showcase and Release green.

### v2.6.0 known limits and open items

- FBX import stays open and unsupported (OBJ only); native `.sbs`/`.sbsar` support stays open and unsupported.
- Optional GPU compute evaluation for material maps stays optional and unsupported on this VM (no hardware GPU); only lit previews and the 3D viewport use wgpu. All map evaluation timings are CPU timings.
- Mona Sans is not bundled (Primer system font stack is used); code signing for macOS and Windows builds is not done.
- Image node decode cache lives for one evaluation run only; there is no cross-run or on-disk cache. Absolute image paths outside the project folder stay absolute, so moving the project without those outside files still breaks those references. Image path strings use `/` separators on every platform.
- Plugin packs remain declarative JSON specs composed from built-in nodes: no native code, no scripting language, no plugin-provided UI. A pack plugin spec that is disabled, duplicate (already loaded from the plugins folder or an earlier pack) or invalid is skipped and reported with its reason instead of failing the whole registry.
- macOS and Windows builds are CI-built and unsigned; real desktop dialogs and the macOS/Windows archives were not run on real machines here.

## v2.5.0 - Image input, channel pack and bake to mesh UVs

Shipped. This release.

- [x] **Image input node.** Built-in `image` node loads PNG (8/16-bit), TIFF (8/16-bit) and EXR (half-float/float) files with `color_space=srgb|linear`, `wrap=tile|clamp`, `color`/`gray`/`alpha` outputs and tileable wrapped sampling. Works in the editor Image panel (`--view image`), CLI evaluation and MCP `glaze_set_image_path` (sets or clears the path). `.glaze` format bumps to v5 with lossless migration from v1-v4. `glaze import` wires recorded texture references into `image` nodes and unpacks ORM with `channel_split`, so imported materials evaluate. Example `examples/materials/v250_image_input.glaze`.
- [x] **Channel pack editor.** Saved top-level `channel_pack` (format v5): up to four sources (canonical maps or `node:port` graph outputs) into R/G/B/A, per-channel invert, 8 or 16 bits. Rendered in the editor preview (`--view channel-pack`), exported through every existing export target as the `packed` map, plus CLI `glaze channel-pack` and MCP `glaze_render_channel_pack`/`glaze_set_channel_pack`. Example `examples/materials/v250_channel_pack.glaze`.
- [x] **Bake to mesh UVs.** `mesh_uv_bake` rasterises an OBJ UV layout and bakes basecolor, normal, roughness, metalness and AO with padding, UV island dilation, per-face tangent normals and measured coverage in `mesh-bake.json`; an optional low-poly cage OBJ adds simple high-to-low projection with a ray offset. CLI `glaze bake-mesh`, MCP `glaze_bake_mesh_uv` and the editor Bake to Mesh panel. **FBX import is not supported; this is stated plainly in the docs.**
- [x] **Full-quality UI.** Primer light/dark tokens, Octicon SVGs only, no typed glyphs or emoji. New Image, Channel Pack and Bake to Mesh panels with coverage report; six new 1440x900 screenshots in both themes (`image-*`, `channel-pack-*`, `meshbake-*`), nothing clipped.
- [x] **Docs and repo upkeep.** README, CHANGELOG, ROADMAP, FORMAT (v5), NODES (122 nodes), CLI, MCP (79 tools, regenerated and diffed), EXPORT, DECISIONS, PERFORMANCE, BENCHMARKS, PROGRESS, API, USER_GUIDE and `docs/releases/v2.5.0.md`.
- [x] **Benchmarks.** `scripts/bench_v250.sh` / `scripts/bench_v250.py` wrote `benchmarks/v250.json` on VM `nei3k2ikg0`: image node evaluation at 1024 and 2048 px, channel pack render at 1024 px, bake-to-mesh at 1024 and 2048 px with coverage percent.
- [x] **Release bar.** Version 2.5.0 everywhere, annotated tag `v2.5.0`, GitHub Release with CHANGELOG body and nine checksum-verified assets, CI, Showcase and Release green.

### v2.5.0 known limits

- FBX import stays open and unsupported (OBJ only); native `.sbs`/`.sbsar` support stays open and unsupported.
- Image node relative paths resolve from the current working directory; imported material paths are resolved to absolute paths at import time, so moving the referenced textures breaks the project and evaluation reports the missing file. Files are decoded on evaluation (no cross-run file cache).
- Channel pack values are quantised to 8 or 16 bits; packed exports use the selected export format and the raw quantised channel values (no colour-space conversion).
- Bake-to-mesh cage projection is a simple single-ray high-to-low projection (one ray per cage texel, brute-force nearest hit) without cage smoothing, multi-sample anti-aliasing or tangent-space blending across seams. Coverage is the fraction of covered UV texels (or cage ray hits) in the atlas.
- No hardware GPU was available; lit previews, 3D viewport renders and editor screenshots ran with Mesa llvmpipe software Vulkan, and all measured timings are CPU timings on VM `nei3k2ikg0`. No hardware-GPU timing is claimed.
- macOS and Windows builds are CI-built and unsigned; real desktop dialogs and the macOS/Windows archives were not run on real machines here.

## v2.4.0 - Texture-set bake, queue auth tokens and CI capture guard

Shipped. This release.

- [x] **Texture-set bake from the material graph.** New `glaze_core::bake` module (`bake_project`, `bake_file`, `BakeRequest`, `BakeReport`, `BakePreset`, `BakeFormat`, `BAKE_MAPS`, `BAKE_SIZES`, `EXR_TILE_SIZE`) bakes `basecolor`, `normal`, `roughness`, `metalness` and `ao` at 256, 512, 1024 and 2048 px as lossless 8-bit PNG and 64x64 tiled half-float EXR (RLE `FAST_LOSSLESS`) with a `bake.json` manifest of real byte sizes, FNV-1a hashes and measured `eval_ms`/`encode_ms`/`total_ms`. Presets Draft 256, Game 512, Hero 1024, Film 2048; formats PNG, EXR, Both; OpenGL/DirectX normals. CLI `glaze bake`, MCP `glaze_bake_texture_set` (75 tools), and batch fields `bake`, `bake_preset`, `bake_format`.
- [x] **Remote queue hardening.** Auth token (`QueueSecurity.auth_token`, constant-time compare, refusal reason `invalid auth token`), retry with exponential backoff (`retry_attempts` default 5, `retry_base_ms` default 100, capped at 2000 ms), worker reconnect after socket loss, resume after a coordinator restart on the same state file, CLI flags/env vars on `queue run`/`drain`/`worker`, MCP arguments, and unit tests for each in `crates/glaze-core/tests/v240_queue_hardening.rs`. TLS and shared secret from v2.2.0 stay; queue data at rest and plain-TCP traffic stay unencrypted.
- [x] **CI screenshot SIGSEGV guard.** `scripts/capture-shot.sh` retries captures after a signal or invalid/empty output, validates the PNG signature and caps attempts; `scripts/test_capture_guard.sh` tests retry, cap, invalid output and first-try success. All 24 `.github/workflows/ci.yml` captures and the v2.4.0 showcase captures use the guard; the docs job runs the guard test. No further runner pin was added; the intermittent crash is in the Xvfb/llvmpipe startup or teardown, not the PNG writer.
- [x] **Full-quality editor UI.** Bake panel with presets, preview, per-map byte table and time report; Queue panel with shared secret, auth token, retry and backoff fields and badges. Primer light/dark tokens, Octicon SVGs only, no typed glyphs or emoji; screenshots `bake-{dark,light}.png` and `queue-auth-{dark,light}.png` at 1440x900.
- [x] **Benchmarks.** `scripts/bench_v240.sh` / `scripts/bench_v240.py` measured real bakes at 256/512/1024/2048 px and a TLS+secret+auth-token queue drain on VM `nei3k2ikg0`; numbers are in [BENCHMARKS.md](BENCHMARKS.md), [PERFORMANCE.md](PERFORMANCE.md) and `benchmarks/v240.json`.
- [x] **Release bar.** Version 2.4.0, release notes, CHANGELOG, README, regenerated MCP reference (75 tools; NODES stays 120), annotated tag `v2.4.0`, GitHub Release with nine checksum-verified assets, CI/Showcase/Release green.

### v2.4.0 known limits

- Bake writes the five standard PBR maps from the evaluated material; there is no cage, high-to-low projection, bake-to-mesh UV unwrap or FBX import, and `.sbs`/`.sbsar` import stays unsupported.
- Queue files, state and rendered job inputs/outputs at rest are not encrypted. Plain TCP (no TLS) sends the shared secret and auth token unencrypted. There is no certificate rotation/revocation, no TLS client certificates and no role-based authorization beyond the shared secret and auth token.
- No hardware GPU was available; lit previews, 3D viewport renders and editor screenshots ran with Mesa llvmpipe software Vulkan, and all measured bake timings are CPU timings on the VM named in the benchmark. No hardware-GPU timing is claimed.
- macOS and Windows builds are CI-built and unsigned. Real desktop file dialogs, native window behaviour on macOS/Windows and the macOS/Windows archives on real machines were not run here.
- The CI capture guard makes screenshot steps reliable and tested, but it does not remove the underlying intermittent Xvfb/llvmpipe crash; a SIGSEGV that persists for all attempts still fails the step with its exit code.
- The pixel-script limits from v2.2.0 stay (4096 characters, nesting 48, 512 statements, 256 loop iterations per pixel).

## v2.3.0 - Mesh AO, Designer filters, engine presets and queue hardening

Shipped.

- [x] **Mesh AO for real 3D meshes.** OBJ importer and BVH ray-traced ambient occlusion (`mesh_bake::{parse_obj, load_obj, bake_mesh_ao, bake_mesh_ao_with_stats}`) with sample count (4..256), distance and bias. `mesh_ao` gains `mode=mesh` with `mesh_path`, `distance` and `bias`; `mode=height_field` remains the default fast mode. CLI `glaze mesh-ao`, MCP `glaze_bake_mesh_ao`, imported mesh AO display in the 3D viewport and the Mesh AO editor panel. FBX is not imported (no FBX importer exists).
- [x] **Designer filter nodes.** `auto_levels`, `histogram_scan`, `distance` (distance + angle outputs), `flood_fill`, `flood_fill_random_grayscale`, `warp`, `value_processor` (curve-driven multi-channel), `splatter_circular`. Built-in count is 120 (56 generators). Live previews in the Filters editor panel, docs and one MCP tool per filter.
- [x] **Engine export presets and displaced mesh.** Unreal packed ORM with DirectX normal, Unity URP/HDRP metallic-smoothness packing with OpenGL normal, glTF metallic-roughness; each writes the right maps, flips green where needed, writes `preset.json` and exports the displaced OBJ + MTL mesh next to the maps (skippable with `--no-mesh`).
- [x] **Queue hardening.** Job priority (-100..100), worker heartbeats with stale-worker timeout (`GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS`, default 5000 ms), and `glaze queue drain` (MCP `glaze_queue_drain`) that finishes the queue and stops workers. Honest limit remains: queue files, state and job inputs/outputs at rest are not encrypted; plain-TCP mode including the shared secret is unencrypted.
- [x] **UI quality.** Filters and Mesh AO panels plus extended Export presets and Queue panels in Primer light/dark, Octicon SVGs only, no typed glyphs or emoji, key content above the fold at 1440x900; screenshots `filters-*`, `meshao-*`, `export-presets-*`, `queue-hardening-*` in both themes.
- [x] **Benchmarks.** `scripts/bench_v230.sh` / `scripts/bench_v230.py` ran 3 times per case on VM `goooxv2034`; measured numbers are in [BENCHMARKS.md](BENCHMARKS.md) and `benchmarks/v230.json`.
- [x] **Release bar.** Version 2.3.0 everywhere, release notes, CHANGELOG, README, regenerated NODES (120 nodes) and MCP (74 tools), refreshed examples and showcase renders, annotated tag `v2.3.0`, GitHub Release with CHANGELOG body and nine checksum-verified assets, CI/Showcase/Release green.

### v2.3.0 known limits

- FBX import is not supported; `.sbs`/`.sbsar` import is not supported and there is no built-in Substance library.
- No hardware GPU was available; lit previews, imported mesh viewport renders and editor screenshots ran with Mesa llvmpipe software Vulkan. No hardware-GPU timing is claimed.
- macOS and Windows builds are CI-built and unsigned; the Linux `.deb` is metadata-checked, not installed here.
- Queue files, state and rendered job inputs/outputs at rest are not encrypted; plain TCP including the shared secret is unencrypted; no certificate rotation/revocation, TLS client certificates or worker authorization beyond the optional shared secret.
- The pixel-script language keeps its v2.2 limits (4096 characters, nesting 48, 512 statements, 256 loop iterations per pixel).

## v2.2.0 - Graph iteration, complete shapes, pixel scripting, mesh AO, volumes and queue security

Shipped. This release.

- [x] **Graph iteration and scatter-over-shape.** New Generator nodes `graph_iterate` and `graph_input` embed and run a serialized `.glaze` subgraph up to 32 times, feeding the previous result in through `graph_input` (2 MB text guard, nesting depth 8); `scatter_shape` scatters deterministic shapes over the filled area of a shape or mask with count, seed, size, rotation, jitter and softness. Both work in the editor, CLI batch and MCP through normal evaluation. Example `examples/materials/v220_scripted_cells.glaze`.
- [x] **Complete shape library.** Twelve tileable Generator primitives (`shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal`, `shape_heart`) join the existing shape nodes in the same tab and order. Built-in count is 116.
- [x] **Mesh ambient occlusion.** Post node `mesh_ao` bakes horizon-sampled ambient occlusion from the tile-wrapped height-field mesh with radius, strength and sample controls. This closes height-field mesh AO; AO for arbitrary imported 3D mesh files remains open.
- [x] **Pixel scripting.** `pixel_script` runs a safe bounded script once per pixel with a documented API (`glaze_core::script::SCRIPT_API`), wrapped neighbour sampling, limits on length/nesting/statements/loop iterations, validation errors on the `script` parameter and runtime errors attached to the node and parameter. Errors show in the node canvas (`ERROR` badge), inspector, Script panel and error list. Interpreter in `crates/glaze-core/src/script.rs`.
- [x] **3D and volumetric nodes.** `volume_noise`, `volume_sphere` and `volume_fog` are deterministic, tileable generators that feed normal material graphs and the displaced 3D viewport; `examples/materials/v220_volumetric.glaze` and the Volume panel (`--view volume`) show them in the preview.
- [x] **Queue shared secret and optional TLS.** `--secret`/`GLAZE_QUEUE_SECRET` with constant-time compare and refusal of wrong or missing secrets before any task is sent; optional TLS via `--tls-cert`/`--tls-key` on the coordinator and `--tls-ca`/`--tls-server-name` on workers, pure-Rust rustls 0.23 + rcgen, and `glaze queue cert`. MCP `glaze_queue_run` accepts the matching optional fields. Tests cover wrong-secret refusal in process, over TLS, in the CLI and via MCP. Encryption limits are documented plainly.
- [x] **UI quality.** New views `script`, `volume` and `iterate` in Primer tokens light/dark with Octicon SVGs only, no typed glyphs or emoji, key content above the fold at 1440x900; new screenshots `script-*`, `volume-*`, `iterate-*` in both themes; node error badge and linked error display tested in UI smoke runs.
- [x] **Benchmark harness with peak memory.** `scripts/bench_v220.sh` / `scripts/bench_v220.py` measure queue sequential/workers/TLS+secret/resume, pack verify and 256 px CPU renders of the two example materials in fresh helper processes; writes `benchmarks/v220.json` with VM and CPU count. Measured on `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, no hardware GPU, llvmpipe software Vulkan): sequential 57.321 ms, 2 workers 86.529 ms, TLS+secret 2 workers 139.686 ms, resume 3.335 ms, pack verify 4.749 ms, scripted cells 188.551 ms, volumetric 331.183 ms; peak RSS 18.9-45.0 MB.
- [x] **Release bar.** Version 2.2.0 everywhere, release notes, CHANGELOG, README, regenerated NODES (116 nodes) and MCP (64 tools), refreshed showcase renders, `benchmarks/v220.json`, annotated tag `v2.2.0` with nine checksum-verified assets, CI/Showcase/Release green.

### v2.2.0 known limits

- **Mesh AO scope.** `mesh_ao` bakes from the height-field mesh of the material; arbitrary imported 3D mesh files are not supported. `.sbs`/`.sbsar` import stays open.
- **Queue encryption and auth.** With TLS on, credentials, task JSON (including document JSON) and tile pixel payloads are encrypted in transit, and workers verify the coordinator certificate against the supplied CA and name. With TLS off (default), all of that including the shared secret in the `Hello` message is plain TCP and not encrypted. Queue state and output files at rest are not encrypted. There is no worker authorization beyond the shared secret, no certificate rotation or revocation, no TLS client certificates, and no priority or heartbeat reconnection.
- **Small queue work.** Workers evaluate each material and return tile pixels; there is no regional graph evaluator, so 1-worker and TLS rows are slower than sequential on the small 4-job/128 px benchmark queue and no linear speedup is claimed.
- **Script bounds.** `pixel_script` is intentionally small: no arrays, pointers, file/network access or vector types; limits are 4096 characters, nesting 48, 512 statements and 256 `while` iterations per pixel.
- **No hardware GPU** was available. All v2.2.0 numbers come from VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, Mesa llvmpipe on CPU); hardware GPU behaviour and timing remain unverified.
- **Still open from earlier releases:** an optional licensed Mona Sans bundle; macOS and Windows builds are CI-built and unsigned; the Linux `.deb` is metadata-checked, not installed.

## v2.1.0 - Distributed render queue, closed curve/path gaps and safe packs

Shipped. This release.

- [x] **Distributed render queue.** `glaze queue run <file> --workers N [--listen ADDR]` binds a coordinator TCP listener and starts N local worker processes; `glaze queue worker --coordinator ADDR [--id NAME]` joins from another terminal or machine. Jobs split into 2x2 pixel tiles (four per job); the coordinator keeps a worker registry, dispatches tiles with job affinity, requeues an unfinished tile when a worker drops out (`requeues` count), waits up to `GLAZE_QUEUE_WORKER_TIMEOUT_MS` for a new worker when none remain, and writes atomic state per job so `--resume` works after a full stop. Summary and `queue status` add `workers`, `tiles_total`, `tiles_done`, `requeues`. MCP `glaze_queue_run` accepts optional `workers`.
- [x] **Curve and path node gaps closed.** Four new Generator nodes after `shape_path` in the existing node-library tab order: `bezier_curve` (cubic Bezier stroke with explicit p0-p3 handles), `curve_spline` (smooth stroke through up to 8 points), `path_gradient` (along/distance/x/y path gradient) and `path_scatter` (deterministic seeds, shapes, jitter and rotation). Node count is 96 and `docs/NODES.md` marks the curve/path gaps closed; larger gaps (full graph iterators, the rest of the Designer shape library, mesh AO, pixel scripting, 3D/volumetric nodes, `.sbs`) stay open and listed honestly.
- [x] **Pack safety verification.** `verify_pack_folder` runs before install and on demand: strict manifest schema, paths that cannot escape the pack folder (absolute, `..`, backslashes, drive colons, `%` tricks, symlinks), allowed UTF-8 text and image signatures, size limits (8 MiB file, 64 MiB pack, 512 files) and duplicate ids across materials, node presets, groups and plugins. Refusal names the reasons and changes nothing. `glaze packs verify <dir> [--json]`, MCP `glaze_verify_pack`, editor Packs panel verified/refused badges and Verify button.
- [x] **Benchmark harness with peak memory.** `scripts/bench_v210.sh` (or `python3 scripts/bench_v210.py`) runs sequential, 1-worker and 2-worker queue, resume and pack verify three times each, measures wall time and peak RSS per command in a fresh helper process, writes `benchmarks/v210.json` and prints a Markdown table naming the VM and CPU count. Measured on `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, software Vulkan llvmpipe, no hardware GPU).
- [x] **UI quality.** Queue panel adds a Workers control (1-8), worker badges, tile progress and requeue count; Packs panel adds verified/refused/unverified badges and a Verify button. Primer tokens light/dark, Octicon SVGs only (`check-circle-16`, `alert-16`, `x-circle-16` etc.), no typed glyphs or emoji, key controls above the fold at 1440x900; new screenshots `packs-verify-*` and `queue-workers-*` in both themes.
- [x] **Release bar.** Version 2.1.0 everywhere, release notes, CHANGELOG, README, regenerated NODES (96 nodes) and MCP (64 tools), refreshed showcase renders, `benchmarks/v210.json`, annotated tag `v2.1.0` with nine checksum-verified assets, CI/Showcase/Release green.

### v2.1.0 known limits

- No hardware GPU was available. All numbers come from VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, Mesa llvmpipe, CPU-only CLI/queue paths); no hardware-GPU, other-machine or competitor claims are made.
- Workers evaluate the material and return tile pixels; there is no per-tile regional graph evaluator, so wall-time gains are not guaranteed to be linear and are reported as measured side by side only.
- The distributed queue uses a plain TCP JSON protocol with no authentication, TLS, priority or heartbeat reconnection; use it on a trusted network. `--workers` starts local child workers on one machine; `glaze queue worker` supports remote join.
- Curve/path gaps are closed, but the remaining NODES.md gaps stay open: full arbitrary graph iterators, the complete Designer shape-primitive library, mesh AO, pixel scripting, 3D/volumetric nodes and `.sbs` import.
- Still open from earlier releases: a licensed Mona Sans bundle. macOS and Windows builds are CI-built and unsigned.

## v2.0.0 - Cross-project plugin packs, free-form group editing and a resumable render queue

Shipped. This release.

- [x] **Cross-project plugin packs.** `glaze-pack` v2 manifests carry materials, group presets, node presets and plugin specs together in one folder. `glaze packs install|list|enable|disable|remove`, MCP `glaze_enable_pack`/`glaze_disable_pack`, enabled state in `<library>/pack-state.json`, plugin specs loaded from every enabled pack, conflict and validation checks that reject bad packs without changing the library, a v2 bundled starter pack with `starter_tiles`, and `examples/packs/studio/`. Editor Packs panel shows enabled/disabled state, toggle buttons, plugin specs and reloads the registry.
- [x] **Free-form group editing and `.glaze` format v4.** Groups can be entered and edited as a nested graph: create groups inside a definition, rename, expose and unexpose ports, reorder exposed ports, and dissolve a definition into plain nodes. Format v4 adds nested exposed-parameter forwarding; v1-v3 files migrate losslessly and save as v4. Nested edits route through the editor model and panel; CLI `glaze groups rename|expose|unexpose|reorder|dissolve` and MCP `glaze_edit_group`.
- [x] **Resumable render queue.** `glaze-queue` v1 job files with strict validation, atomic per-job state (`<stem>.state.json`), headless sequential execution with progress and cancel, resume that reuses intact `ok` jobs, a real summary with per-job statuses/times/bytes and supervisor exit codes; CLI `glaze queue run|status`, MCP `glaze_queue_run`/`glaze_queue_status`, editor **Queue** panel with job table, progress bar and summary card, and `examples/queue/jobs.json`.
- [x] **UI quality.** All new controls use Primer tokens and Octicon SVGs in light and dark; Packs, Queue and nested Groups panels stay above the fold at 1440x900 and were captured in both themes (`packs-plugins-*`, `queue-*`, `groups-nested-*`).
- [x] **Release bar.** Version 2.0.0, release notes, CHANGELOG, README, regenerated NODES/MCP references, refreshed showcase renders, measured numbers in `benchmarks/v200.json` on host `p025s2ywg0` (software Vulkan llvmpipe, no hardware GPU), and annotated tag `v2.0.0` with nine release assets.

### v2.0.0 known limits

- No hardware GPU was available. All numbers come from the software Vulkan VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, Mesa llvmpipe, CPU-only CLI/queue paths); hardware GPU behaviour and timing remain unverified.
- The render queue runs sequentially in one process. There is still no distributed queue server, job leasing, heartbeat or worker registry; a farm must split queue files and collect state/outputs itself.
- Disabled packs stay on disk; disabling removes a pack's plugin specs from the registry but does not rewrite existing projects that already use those plugin nodes. Pack plugin conflicts are checked against other installed packs, not against loose folder-local plugin specs.
- Free-form editing covers nodes, connections, parameters, grouping, rename, exposed ports and dissolve inside definitions; there is no graph-layout auto-arrangement and no group library browser beyond packs.
- Still open from earlier releases: a distributed render queue/worker registry, a licensed Mona Sans bundle and the curve/path gaps listed in NODES.md.

## v1.9.0 - Optional GPU compute and layer-stack flatten

Shipped. This release.

- [x] **Optional GPU compute path for material evaluation, with CPU fallback and CPU default.** New `glaze_render::compute` module: wgpu compute pipelines with WGSL kernels for 14 built-in node types (`uniform`, `fbm`, `ridged`, `turbulence`, `clouds`, `color_ramp`, `levels`, `invert`, `brightness_contrast`, `threshold`, `blend_gray`, `blend`, `ambient_occlusion`, `material` plus an internal AO `blur`) and read-back of the material node's seven maps. Supported graphs today: `enamel_paint`, `marble`, `velvet` and `examples/materials/animated_ceramic.glaze` up to 2048 px; other graphs, layer stacks, extra channel nodes and larger sizes fall back to the CPU with a stated reason. `EvalDevice { Auto, Cpu, Gpu }` in `glaze_core::eval` and `GLAZE_EVAL_DEVICE`; `Auto` (default) uses the GPU path only for a non-software adapter, explicit `Gpu` accepts a software adapter and labels it `software: true`, and every fallback records why. GPU maps match CPU maps with a written tolerance: max absolute float difference <= 1e-5 and max 8-bit difference <= 1/255, checked by `crates/glaze-render/tests/v190_compute.rs` at 96 and 192 px on four presets (observed 1.19e-7 and 0/255). CLI `--device auto|cpu|gpu` on `eval` and `render`, MCP `glaze_eval_device` and a `device` argument on `glaze_render`, and an editor **Evaluation** setting with Auto/CPU/GPU Primer tabs and Octicons (`sync-16`, `cpu-16`, `project-16`).
- [x] **Flatten a layer stack into a single material.** New built-in node `baked_material` (92nd node) plus `layers::flatten_layer_stack`: one command (`glaze layer flatten`), one MCP tool (`glaze_flatten_layers`) and one editor Layers panel **Flatten** button bake every layer with its mask, opacity, mute/solo state and blend mode into one material node. Rendered maps are byte-identical to the live stack (tests at 64, 128 and 256 px across four layered presets, an added masked layer and a tiny stack), the editor action is one undo step, and the embedded stack JSON is guarded at 4,000,000 characters and depth 8.
- [x] **Release bar.** Version 1.9.0, release notes in [releases/v1.9.0.md](releases/v1.9.0.md), CHANGELOG, README, regenerated NODES/MCP references, fresh dark and light Primer screenshots (`settings-evaluation-*`, `layers-flatten-*`), measured CPU-vs-GPU numbers in `benchmarks/v190.json` (software Vulkan llvmpipe on host `p025s2ywg0`; no hardware GPU claim; CPU stays the default because the software GPU path is slower) and the repository description updated to the current tool count and product kind.

### v1.9.0 known limits

- The GPU compute path covers 14 node types, four GPU-supported graphs and up to 2048 px; layer stacks are always evaluated on the CPU (including inside `baked_material`).
- No hardware GPU was available. The GPU rows ran on Mesa llvmpipe (software Vulkan, device type `Cpu`) and were slower than the CPU path on the same host (1.36x to 1.79x CPU median); hardware GPU speed and behaviour are not verified and no hardware acceleration is claimed.
- A flattened project embeds the full stack JSON, so it is larger than the live stack; there is no un-flatten command (the embedded stack can be read from the `stack` parameter).
- Still open from earlier releases: cross-project plugin packs, a distributed render queue, free-form group editing, a licensed Mona Sans bundle and the curve/path gaps listed in NODES.md.

## v1.8.0 - Curve and path nodes, tile sampler, reusable presets and 2D map preview

Shipped.

- [x] **Curve and path nodes.** `curve_gradient` drives a gradient from an editable curve, `spline_warp` bends images along a spline path and `shape_path` places shapes along a spline path. An editable **Curves** panel in the editor adds, removes and drags curve points and edits spline paths.
- [x] **Tile sampler node.** `tile_sampler` repeats and offsets patterns inside the graph with repeat counts, offsets, row stagger, variation, rotation and flip.
- [x] **Reusable material and graph presets.** Save a material or graph branch to a portable `.glazepreset` file (`glaze-preset` v1) and apply or export it across documents from the editor **Presets** panel, `glaze reuse` and six MCP tools; examples in `examples/presets/`.
- [x] **2D exported map preview.** The 3D preview tab shows the seven exported maps in 2D beside the 3D render, with show/hide and 1x1/2x2 tiling toggles.
- [x] **Release bar.** Version 1.8.0, release notes, CHANGELOG, README, regenerated NODES/MCP references, fresh dark and light Primer screenshots under `assets/screenshots/`, fresh showcase renders on main and a measured benchmark on a named machine.

### v1.8.0 known limits

- Curve editing works on X/Y point lists stored in node `curve`/`path` parameters; the editor does not offer Bezier handles (the spline nodes resample with Catmull-Rom in the evaluator).
- Reusable presets contain built-in nodes only and sit in one flat store folder with no tags or search; they are separate from preset packs and have no remote registry.
- A reusable material preset does not carry a project name, resolution or preview settings.
- Still open from earlier releases: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue, layer-stack flattening, free-form group editing, a licensed Mona Sans bundle and the curve/path gaps listed in NODES.md.

## v1.7.0 - Displacement, animated materials, built-in library and batch manifests

Shipped in v1.7.0.

- [x] **Displaced 3D preview.** Height-channel displacement of the sphere, plane and cube at a chosen mesh density, with strength and midlevel controls, on the existing background worker.
- [x] **Displaced mesh export.** OBJ + MTL and glTF 2.0 + BIN with basecolor/normal/ORM maps and a material, from the editor 3D preview, CLI `glaze mesh` and MCP `glaze_export_mesh`.
- [x] **Animated materials.** Optional project timeline of node parameters with keyframes, linear/ease/hold interpolation, loop range, play/pause/scrub, real-time 3D playback, `glaze animate` (PNG sequence, MP4 via ffmpeg, looping GIF) and MCP `glaze_animate`.
- [x] **Built-in material library.** 26 finished editable material graphs in eight categories with descriptions, tags, search, an editor browser tab, CLI `glaze library builtin` and MCP `glaze_library`.
- [x] **Batch mode.** JSON or TOML manifests with channels, resolution, per-entry engine presets, folder expansion, parallel workers and a progress report; MCP `glaze_batch`.
- [x] **Node parity pass.** `spline`, `polygon`, `fx_map`, `normal_to_height`, `thickness` and `bent_normals` added (88 built-ins); parity table updated with remaining gaps listed.
- [x] **Release bar.** Version 1.7.0, release notes, CHANGELOG, README, regenerated NODES/MCP references, fresh dark and light Primer screenshots under `assets/screenshots/`, and a measured benchmark on a named machine with the software rasteriser labelled.

### v1.7.0 known limits

- No hardware GPU: preview, animation and screenshots use Mesa llvmpipe (software Vulkan). Timing and rendering on a hardware GPU are not verified.
- Displacement uses a CPU-subdivided mesh (8..=160 segments) and the existing preview map resolution; mesh export does not re-bake normals from the displaced geometry.
- The animation editor handles numeric scalar keys; array values can be authored in JSON. `ffmpeg` is required for MP4 and GIF output.
- Still open from earlier releases: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue, layer-stack flattening, free-form group editing and a licensed Mona Sans bundle.

## v1.6.0 - Multi-channel materials, 3D preview and engine presets

Shipped. This release.

- **Multi-channel graphs.** `channel` nodes write base colour, roughness, metallic, height or normal channels; `Evaluation.channels` reports every channel and its source; Channel nodes override the material node in node order and a missing normal is generated from height. The inspector Channels panel shows a thumbnail, source and `Channel node` badge per channel. `glaze channels` and MCP `glaze_export_channels` export the channel set (with AO and ORM) as separate PNGs plus `channels.json` or as one packed `<name>_channels.zip`. New `--view channels`.
- **Real 3D PBR preview.** wgpu rasterises a sphere, plane or cube with a depth buffer and a metallic-roughness PBR shader: GGX specular, Lambert diffuse, tangent-space normal mapping, roughness, metallic, AO, ACES tonemapping, a procedural studio or outdoor environment and a light set by draggable yaw/pitch. The editor 3D preview tab renders on a background worker thread with a latest-job slot so the UI does not stall; CLI `preview3d`, MCP `glaze_render_3d`, new `--view preview3d`.
- **Export presets.** `glaze preset` and the export dialog write one-click Unity, Unreal and glTF presets at 1024, 2048 or 4096: sRGB base colour, OpenGL or DirectX normal and packed ORM (R=AO, G=roughness, B=metallic) plus `preset.json`. The dialog writes to `<destination>/<preset>/`; 2048 and 4096 use streaming evaluation.
- **Node parity pass.** New `slope_blur`, `non_uniform_blur`, `quantize`, `custom_function` and `channel` nodes (82 built-ins); `curve`, `warp`, `histogram_scan` and `normal_from_height` remain delivered. Remaining gaps are documented in NODES.md and PARITY.md.
- **Release bar.** Version 1.6.0, CHANGELOG, README, this roadmap, PROGRESS.md, `docs/releases/v1.6.0.md`, EVALUATION/PERFORMANCE/BENCHMARKS/EXPORT/CLI/API/USER_GUIDE, regenerated NODES and MCP references with 46 MCP tools and 82 built-in nodes, fresh dark and light Primer screenshots of the 3D preview and Channels panel, and a measured benchmark of the 3D preview and 4096 preset export with the machine named.

### v1.6.0 known limits

- No hardware GPU was available; 3D previews and screenshots ran on the GitHub Actions Ubuntu runner with Mesa llvmpipe (software Vulkan). macOS and Windows builds are CI-built and unsigned.
- The 3D preview evaluates at 256 px and renders at 420x420; lighting environments are procedural and there are no ray-traced shadows, SSR or HDRI maps. The 420 px texture is scaled to the viewport.
- Packed channel ZIPs are stored, not deflated. Engine presets write PNG textures and `preset.json` only, not `.uasset`/Unity material assets or a glTF mesh. 4096 presets use streaming evaluation but still materialise the final maps in memory.
- `custom_function` is a scalar per-pixel expression (no loops, texture lookups, derivatives or vector types). `non_uniform_blur` samples a golden-angle disc; `slope_blur` follows the gradient direction capped by strength.
- Still open from earlier releases: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue, flattening a layer stack into one material, free-form group editing and a licensed Mona Sans bundle.

## v1.5.0 - Shape nodes, incremental editing and editing safety

Shipped.

- **Designer shape nodes.** `shape_curve` sums closed cubic bezier shapes with a threshold and an editable control-point viewport in the inspector; `flood_fill` fills connected regions from fixed seeds; `flood_fill_random` fills regions from jittered random seeds with colour and position variation; `tile_generator` adds per-tile `offset_variation` beside its existing rotation and scale variation. All are in the node library, inspector and palette with full parameter panels. Golden-image tests pin 64 px PNG renders in `crates/glaze-core/tests/golden/v150/`.
- **Incremental evaluation.** `glaze_core::eval::IncrementalEvaluator` keys every node by resolution, seed, node id, type, parameters and upstream keys, then reuses cached outputs for nodes whose key did not change. The editor live preview uses it, so editing one branch does not recompute unrelated branches. `glaze eval --incremental` and the MCP tool `glaze_eval_incremental` report evaluated and cached counts. `scripts/bench_incremental.sh` measures a fixed 50-node graph: on VM `m9cf4vpg13` (Intel Xeon E-2386G, 4 threads, release build), 512 px, editing one uniform value recomputed 2 nodes and reused 48; median full evaluation was 141.59 ms against 27.35 ms incremental (5.18x). This is one graph on one VM, not a general claim. Preview textures are cached by project key, so panning never evaluates.
- **Editing safety.** Autosave writes `recovery.glaze` and `recovery.json` atomically about every 1.5 seconds while unsaved changes exist; the History panel offers Recover graph or Discard recovery on the next launch. A Recent graphs list keeps the last 12 opened or saved files. The status bar and History panel show undo/redo history depth; tests cover node, connection, parameter and group edits. New History panel and `--view history`.
- **Release bar.** Version 1.5.0, CHANGELOG, README, this roadmap, `docs/EVALUATION.md`, API/CLI/USER_GUIDE docs, regenerated NODES and MCP references, 43 MCP tools and 77 built-in nodes.

### v1.5.0 known limits

- No hardware GPU was available; editor screenshots ran under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner. macOS and Windows builds are CI-built and unsigned.
- The incremental cache lives in process memory, covers whole node outputs (not tiles), is not used by the streaming evaluator and is not persisted. The measured 5.18x speedup is for one uniform-value edit on one 50-node graph at 512 px on VM `m9cf4vpg13`; graphs with different edit shapes gain less.
- Shape nodes do not wrap curves across tile edges automatically; crossing shapes need anchor points placed on both edges.
- Undo history is a fixed 200-step snapshot stack and is not persisted across sessions.
- Still open: optional GPU compute with CPU fallback, cross-project plugin packs, a distributed render queue (the headless worker remains a single job-file process), flattening a layer stack into one material, a licensed Mona Sans bundle, and free-form editing inside group definitions.

## v1.4.0 - Nested groups, preset packs and headless worker

Shipped. This release.

- **Nested group enter/leave and flatten.** `groups::flatten_group(project, node_id)` expands one top-level group instance, including group instances nested inside its definition, into plain nodes. It prunes group definitions that are no longer referenced, keeps the groups still used by other instances, validates the result and returns the new plain node ids. `Editor::open_group_node` now resolves group instances inside the current nested view, so nested groups can be entered and left with the existing breadcrumb stack. The Groups panel and top-level group context have a `Flatten` action (one undo step), and `glaze groups flatten <file> [--node ID ...] [--out FILE] [--json]` and the MCP tool `glaze_flatten_group` expose it. Tests compare every rendered map before and after flatten (and against fully expanded graphs) byte-for-byte at 64 px.
- **On-disk preset packs.** New `glaze-pack` version 1 folder format (`pack.json` plus material `.glaze` projects, group preset projects and preview thumbnails) installed under `<library>/packs/<id>/`. `glaze_core::packs` implements strict manifest validation (`deny_unknown_fields`, id and relative-path checks, no symlinks, group and node-type and param validation against the active built-in/plugin registry), full material validation, atomic folder install/reinstall, deterministic listing, lookup and removal, material project loading, node preset application, graph/group pack export with optional thumbnail, and group preset insertion into a graph. New `packs/starter/` is embedded in the binary: two material presets (`marble`, `copper_patina`), the `stone_base` group preset with a preview thumbnail, and two node presets (`fine_value_noise` on `value_noise`, `shallow_bricks` on `bricks`); two more example packs ship in `examples/packs/metals` and `examples/packs/groups`. CLI `glaze pack list|install|install-starter|export|remove|apply|insert|material`; MCP `glaze_list_packs`, `glaze_install_pack`, `glaze_export_pack`, `glaze_remove_pack`, `glaze_apply_node_preset`, `glaze_insert_group_preset`, `glaze_pack_material` (42 tools total).
- **Editor Packs panel.** New `Packs` toolbar tab and `--view packs` state show the library path, Install starter pack / Install folder... buttons, installed pack cards with material presets (Open loads the material as the current project) and node presets (Apply writes the preset to the selected node of the matching type, with hover feedback when the type does not match), Remove, Refresh and Primer notices for success and errors. Documented in [PACKS.md](PACKS.md).
- **Headless batch worker.** `BatchRunOptions.report_path` lets a run write its stable report to a chosen path; reports are written atomically through `batch::write_text_atomic` (temp file + rename), and resume reads the previous report from that path. New CLI `glaze worker run <jobs.json> [--jobs N] [--resume] [--progress] [--logs DIR | --no-logs] [--report PATH] [--worker-id ID] [--json]` validates first, runs one job file headlessly, prints a stable JSON summary when asked and exits `0` when all jobs are ok, `2` when any job failed or was cancelled and `1` for usage or validation errors. It is a worker process, not a queue: see [BATCH.md](BATCH.md).
- **Screenshots, docs and tests.** New `editor-packs.png` captured from the real window on CI; `editor-groups.png` shows the Flatten action. New [PACKS.md](PACKS.md); updated [GROUPS.md](GROUPS.md), [BATCH.md](BATCH.md), [CLI.md](CLI.md), [API.md](API.md), [MCP.md](MCP.md) (generated), [USER_GUIDE.md](USER_GUIDE.md), README and docs index. New `crates/glaze-core/tests/v140_features.rs` and editor tests cover identical flatten maps, nested view enter/leave, pack install/list/remove/apply/validation and atomic worker report/resume. No new performance number is claimed.

### v1.4.0 known limits

- No hardware GPU was available; the new panels were captured under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner. macOS and Windows builds are CI-built and unsigned.
- `glaze worker run` has no network protocol, queue, job leasing, heartbeat or worker authentication. A farm must copy the job file and projects to the machine, run the worker, and collect the report and outputs itself.
- Packs carry material projects and node presets only, not plugins, layers or group libraries. Material presets are embedded inside packs; there is no remote registry or dependency resolution. Node presets target one node type and replace that node's parameters.
- Flattening is offered for group instances; flattening a layer stack into one material and free-form nested-view editing (moving/connecting inside a group definition) remain open.

## v1.3.0 - Low-memory 4K, batch controls and GLB

Shipped. This release.

- **Memory-aware streaming evaluation.** `eval::evaluate_streaming` and `evaluate_streaming_with_threads` drop each node output after its last consumer wave; only terminal outputs and the nodes the material/layer stack reads stay in the output map. `evaluate_auto` (used by `glaze render`, `glaze export`, legacy batch, MCP evaluation and the editor Export dialog) switches to streaming at 2048 px and above; `GLAZE_EVAL_STREAMING=1` forces it and `GLAZE_EVAL_STREAMING=0` turns it off. Material maps are bit-identical to `evaluate` (tests compare every preset, and `brick_wall` retains fewer outputs). Measured 4K `brick_wall` render on VM `kfmwklmh6q` is recorded in [PERFORMANCE.md](PERFORMANCE.md) and the README; peak RSS was about 4.6 GiB, below the 7.8 GiB limit of the earlier OOM run.
- **Editor Batch panel: resume and log controls.** The Batch panel has `Resume finished jobs` and `Write per-job logs` checkboxes plus an editable Log folder (empty means `batch-logs/` next to the job file), wired to `BatchRunOptions { resume, log_dir, progress }`. Controls are disabled while a run is active; the finished report shows the log folder. `batch::default_log_dir` is shared by the CLI and editor.
- **Self-contained GLB export.** `glaze export --target gltf --glb` (MCP `glb=true`, editor Export dialog toggle for the glTF target) writes `<name>.glb` in addition to the PNG maps: glTF 2.0 binary container with embedded PNG textures, a single material swatch quad, and base colour, normal and ORM wired to the material. PNG8/PNG16 only; other formats return a usage error. Tests parse the GLB header, JSON chunk, image buffer views, accessors and manifest entry.
- **CLI, MCP, docs and tests.** CLI `--glb` help, MCP tool schema and export-target listing, [EXPORT.md](EXPORT.md), [BATCH.md](BATCH.md), [API.md](API.md), [PERFORMANCE.md](PERFORMANCE.md), [USER_GUIDE.md](USER_GUIDE.md) and release notes are updated. No new hardware-GPU claim is made.

## v1.1.0 - Editor workflow and parallel evaluation

Shipped. This release.

- [x] **Multi-threaded evaluation inside one job.** `evaluate` now evaluates independent graph nodes in parallel waves with up to `std::thread::available_parallelism()` CPU threads (`GLAZE_EVAL_THREADS=N` overrides; `1` forces serial). `evaluate_with_threads` exposes the thread count; node order, outputs and final maps are bit-identical to a serial run (tests compare every preset and four presets at 2, 4 and 8 threads). `glaze batch run --jobs 1` uses the parallel evaluator; with `--jobs N` (N > 1) each job stays on one thread so workers do not oversubscribe. No hardware-GPU claim is made.
- [x] **Editor Library panel: ratings, favourites, packs and watch folder.** Star buttons (1–5, Clear) and Add favourite toggle write `<library>/ratings.json`; Favourites only and Min stars filters refine the grid; each entry shows its rating and favourite state. Add/remove entries to a portable pack selection, Export pack... writes `pack.json`, `.glaze` projects and thumbnails, and Import pack... imports into a chosen folder and rescans. Watch folder polls the source folder every 1.5 s (hash of `.glaze` path, size and modification time) and rescans with the background worker when files change.
- [x] **Editor Batch panel: worker count and live progress.** The panel now runs with the chosen Workers value (1–8) instead of a hard-coded single worker. `BatchRunOptions` progress callbacks update each job status (`queued`/`running`/`ok`/`failed`/`cancelled`) and drive a live progress bar with finished count and running job id; the report display stays unchanged.
- [x] **CLI and core watch folders.** `glaze library watch <dir> [--library DIR] [--interval-ms N] [--once] [--size N] [--json]` scans once and then polls for `.glaze` additions, edits and removals, rescans and refreshes thumbnails on change. `library::source_snapshot(source_dir)` is the deterministic hash helper. Tests cover snapshot add/modify/remove, ignored non-project and hidden files, `watch --once` and a live watch rescan.
- [x] **Release notes links and docs.** The release workflow rewrites bare Markdown doc links in release notes to `docs/...`; the v1.0.0 release body was corrected with the GitHub integration. README, docs, changelog, parity matrix and generated node docs are updated for 1.1.0. Tests: 150 passing (143 in v1.0.0).

### v1.1.0 known limits

- No hardware GPU was available; lit previews and editor screenshots ran only with Mesa llvmpipe (software Vulkan) on Linux. No hardware-GPU timing is claimed.
- macOS and Windows builds are built by CI but were not launched here. All binaries are unsigned. The Linux `.deb` is built and metadata-checked, not installed in this environment.
- Parallel evaluation helps graphs with independent branches. A chain of nodes (for example the six-node `enamel_paint` 4K target) still runs mostly serially; measured numbers are in [PERFORMANCE.md](PERFORMANCE.md).
- 4K memory limits remain for heavier presets on the 7.8 GiB VM (`brick_wall` at 4096 was OOM-killed in v1.0.0 and was not retried here).

### After v1.1.0

These items remain open and are not half-built:

- [ ] Optional GPU compute path for material evaluation with CPU fallback (only lit previews use wgpu; map generation is CPU-only).
- [x] Cross-project plugin packs / plugin registry (plugins remain folder-local declarative JSON specs; library packs carry materials, not plugins). **Shipped in v2.6.0 (packs carry plugin specs, deterministic export, plugin pack registry, CLI/MCP/editor).**
- [ ] Remote or headless render workers and a distributed queue (the batch farm runs locally).
- [x] 4K preset coverage for heavier presets on low-memory machines (memory-aware tiling or streaming evaluation). **Shipped in v1.3.0 (streaming) and completed in v2.7.0: moved-not-cloned streaming path, row-streamed tiled output, memory report and 4096 px heavy preset tests with SHA-256 proofs.**
- [x] Editor Batch panel controls for resume and log folders (the editor runs all queued jobs fresh and does not expose `--resume` or `--logs` yet; the CLI and core expose them). **Shipped in v1.3.0 (controls) and completed in v2.7.0 (Browse/Default pickers, resolved log path, resume plan, validation, resumed count, CLI flags and MCP `log_dir`).**

## Browser application (planned; not shipped unless checked off)

The native desktop application remains the primary full-capability product. A continuously updated browser version is also a product goal, not merely a marketing page or static demo.

- [ ] Establish a real browser application with its own documented build and deployment pipeline.
- [ ] Keep the browser build continuously updated from approved changes to this repository; use preview deployments for testing and a stable release channel for users.
- [ ] Show the browser app's version/build identifier and make release status clear.
- [ ] Support browser-native project creation, editing, saving, import and export wherever the underlying feature can run safely in a browser.
- [ ] Use WebAssembly and WebGPU where they are supported and appropriate; provide a clear fallback or explain the limitation when a browser lacks a required capability.
- [ ] Keep browser work local-first. Do not make an account, subscription, paid service or cloud storage mandatory.
- [ ] Add browser-specific automated tests and smoke tests, including project round-trips and representative workflows.
- [ ] Track browser support and limitations explicitly. Do not mark a feature complete merely because the desktop implementation exists; verify it in the browser build.
- [ ] Preserve the native desktop application and its existing workflows. Browser limitations must not silently reduce desktop functionality.
- [ ] Do not claim desktop/browser feature parity until each relevant workflow has been tested in both environments.

### Agent instructions

Treat this file as the canonical roadmap for this repository. Update the existing sections and checkboxes in place; do not create a competing roadmap or copy this roadmap into another file. Preserve the current release history, evidence requirements, known limitations and project-specific scope. Never mark work as done without implementation and verification evidence. Browser work is planned until the relevant checkbox is checked with proof. Do not infer that a browser version already exists from this roadmap entry.
