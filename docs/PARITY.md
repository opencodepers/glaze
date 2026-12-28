# Parity matrix

This matrix compares **Glaze 3.9.0** with established material authoring tools using **published official documentation only**, reviewed in December 2026. `Documented` means the linked official documentation describes the capability (with the scope stated in the cell). `Unknown` means this review did not verify the capability in the published documentation; it is **not** a claim that the tool lacks it. No speed comparison is made, and no performance numbers or benchmark claims for other tools are reproduced.

Glaze claims are backed by this repository's docs, tests and fixtures: 123 built-in nodes ([NODES.md](NODES.md)), 44 top-level CLI commands ([CLI.md](CLI.md)), 104 MCP tools ([MCP.md](MCP.md)), `.glaze` format v6 ([FORMAT.md](FORMAT.md)), 26 built-in material presets ([LIBRARY.md](LIBRARY.md)), and the prompt-to-graph local recipe engine ([PROMPTS.md](PROMPTS.md)), custom `glaze-recipe` v1 recipes, recipe variations, Save as recipe, recipe packs and N-way (2-4 material) blends ([RECIPES.md](RECIPES.md), [PROMPTS.md](PROMPTS.md)), real edge-continuity seam proof ([EXPORT.md](EXPORT.md)), named export presets stored inside `.glaze` ([EXPORT.md](EXPORT.md)), a visual curve editor with strict shared curve validation, and graph tidy, unused-node scan and collapse-to-group tools ([CLI.md](CLI.md), [USER_GUIDE.md](USER_GUIDE.md)).

Sources reviewed (official documentation entry points, December 2026):

- **Blender** — [Shader Nodes manual](https://docs.blender.org/manual/en/latest/render/shader_nodes/index.html), [Cycles baking](https://docs.blender.org/manual/en/latest/render/cycles/baking.html), [Command line](https://docs.blender.org/manual/en/latest/advanced/command_line/index.html), [Python API](https://docs.blender.org/api/current/)
- **Adobe Substance 3D Designer** — [User guide](https://helpx.adobe.com/substance-3d-designer/user-guide.html)
- **Material Maker** — [Documentation](https://materialmaker.readthedocs.io/en/latest/), [Project repository](https://github.com/RodZill4/material-maker)
- **ArmorPaint** — [Website](https://armorpaint.org/), [Project repository](https://github.com/armory3d/armorpaint)

## Feature matrix

| Capability | Glaze 3.9.0 | Blender | Substance 3D Designer | Material Maker | ArmorPaint |
|---|---|---|---|---|---|
| Node-graph procedural material authoring | Documented — 123 built-in tileable nodes in eight categories ([NODES.md](NODES.md)), typed gray/color ports, groups, layers and declarative JSON plugins | Documented (shader node editor) | Documented (node graphs) | Documented (node-based PBR materials) | Unknown |
| Prompt to editable material graph, offline and deterministic | Documented — local recipe engine with 12 recipes, finish/scale/wear parsing, three variants per prompt, CLI/MCP/editor Design panel; no network call, no API key, not a language model ([PROMPTS.md](PROMPTS.md)) | Unknown | Unknown | Unknown | Unknown |
| Tileable / seamless map generation | Documented (`glaze tile-check`, seamless periodic evaluation) | Documented (procedural shader nodes; baking) | Documented (procedural graphs) | Documented (tileable textures) | Unknown |
| PBR map outputs (base colour, height, normal, roughness, metallic, AO, ORM) | Documented ([FORMAT.md](FORMAT.md), [EXPORT.md](EXPORT.md)) | Documented (shader and bake outputs) | Documented (PBR map export) | Documented (PBR maps) | Unknown |
| 8/16-bit PNG plus EXR/TIFF export | Documented ([EXPORT.md](EXPORT.md)) | Documented (render and bake formats) | Unknown | Unknown | Unknown |
| Engine-specific export presets (Unity, Unreal, glTF, USD, generic) | Documented — one-click Unity/Unreal/glTF presets at 1024/2048/4096, plus USD and generic interchange targets ([EXPORT.md](EXPORT.md)) | Unknown | Unknown | Unknown | Unknown |
| Material layer stack with blend modes and masks | Documented ([FORMAT.md](FORMAT.md), [USER_GUIDE.md](USER_GUIDE.md)) | Unknown (node trees, not a layer stack) | Unknown | Unknown | Documented (paint layers) |
| Reusable node groups with exposed ports and parameters | Documented ([GROUPS.md](GROUPS.md)) | Documented (node groups) | Unknown | Unknown | Unknown |
| Declarative data-only plugins and cross-project plugin packs (no native code) | Documented ([PLUGINS.md](PLUGINS.md), [PACKS.md](PACKS.md)) | Unknown | Unknown | Unknown | Unknown |
| Saved format with published spec and lossless version migration | Documented — `.glaze` v5, v1–v4 migration ([FORMAT.md](FORMAT.md), [MIGRATION.md](MIGRATION.md)) | Documented (`.blend` versions are documented; migration paths vary) | Unknown | Unknown | Unknown |
| Local material library with thumbnails, search, ratings, favourites, portable packs and watch folders | Documented ([LIBRARY.md](LIBRARY.md)) | Unknown | Unknown | Unknown | Unknown |
| Batch jobs with parallel workers, report, resume by job id, per-job logs and progress | Documented ([BATCH.md](BATCH.md)) | Documented (command-line batch rendering; resume/log details Unknown) | Unknown | Unknown | Unknown |
| Resumable render queue, distributed workers, worker jobs and optional queue security | Documented ([BATCH.md](BATCH.md), [USER_GUIDE.md](USER_GUIDE.md)) | Unknown | Unknown | Unknown | Unknown |
| Native desktop editor with node canvas, parameter inspector, 3D preview, Channels, layers, groups, library, batch, queue, cache and Design panels | Documented; verified under Xvfb + llvmpipe only ([USER_GUIDE.md](USER_GUIDE.md)) | Documented (desktop UI) | Documented (desktop UI) | Documented (desktop UI) | Documented (desktop UI) |
| Linux editor package (`.deb` inside Linux archive) | Documented; package built and inspected in CI, not installed here | Unknown | Unknown | Unknown | Unknown |
| Command-line interface | Documented — 44 top-level commands ([CLI.md](CLI.md)) | Documented (command line) | Unknown | Unknown | Unknown |
| Built-in MCP server for AI/tool clients | Documented — 104 tools ([MCP.md](MCP.md)) | Unknown | Unknown | Unknown | Unknown |
| Rust library API | Documented ([API.md](API.md)) | Unknown (Python API documented) | Unknown | Unknown | Unknown |
| Multi-channel output graphs (base colour, roughness, metallic, height, normal) | Documented — Channel node, Channels panel, normal from height, channel-set ZIP ([USER_GUIDE.md](USER_GUIDE.md), [EXPORT.md](EXPORT.md)) | Unknown | Documented (PBR map outputs) | Unknown | Unknown |
| Real 3D mesh preview with PBR shading and draggable light | Documented — wgpu sphere/plane/cube, studio/outdoor environments, background worker ([USER_GUIDE.md](USER_GUIDE.md)) | Documented (3D viewport/shader preview) | Documented (3D view) | Documented (3D preview) | Documented (3D viewport) |
| Real height displacement in the 3D preview, with strength, midlevel and mesh density controls | Documented — CPU-subdivided sphere/plane/cube displaced from the height channel, background worker, OBJ and glTF mesh export ([EXPORT.md](EXPORT.md)) | Unknown | Unknown | Unknown | Unknown |
| Animated materials: timeline keyframes, easing, loop range, play/pause/scrub and PNG/MP4/GIF render | Documented — per-parameter keyframes with linear/ease/hold, real-time 3D playback, `glaze animate` with ffmpeg MP4 and GIF ([ANIMATION.md](ANIMATION.md)) | Documented (shader node animation/keyframes; output formats differ) | Documented (animated parameters) | Unknown | Unknown |
| Built-in finished material library with descriptions, tags, search and editable packs | Documented — 26 materials in eight categories with Open/Export in the Library panel and `glaze library builtin` ([LIBRARY.md](LIBRARY.md)) | Unknown | Unknown | Unknown | Unknown |
| Batch manifests in JSON or TOML with per-entry engine presets, channels, resolution and parallel workers | Documented — `glaze batch run`, `examples/batch/jobs.toml`, MCP `glaze_batch` ([BATCH.md](BATCH.md)) | Unknown | Unknown | Unknown | Unknown |
| Texture-set bake (PNG and tiled EXR) | Documented — `glaze bake`, sizes 256–2048, presets draft/game/hero/film, MCP `glaze_bake_texture_set` ([EXPORT.md](EXPORT.md)) | Documented (Cycles baking) | Unknown | Unknown | Unknown |
| Bake PBR maps into a mesh UV layout | Documented — `glaze bake-mesh`, padding, island dilation, optional cage, MCP `glaze_bake_mesh_uv` ([USER_GUIDE.md](USER_GUIDE.md)) | Unknown | Unknown | Unknown | Unknown |
| Real 3D mesh ambient occlusion from imported OBJ geometry | Documented — BVH ray test, samples, distance and bias ([USER_GUIDE.md](USER_GUIDE.md)) | Unknown | Unknown | Unknown | Unknown |
| Headless CPU evaluation without a GPU | Documented — maps, export, library, batch, queue, design ([EVALUATION.md](EVALUATION.md), [PROMPTS.md](PROMPTS.md)) | Documented (background/CPU rendering; shader evaluation details Unknown) | Unknown | Unknown | Unknown |
| Deterministic parallel evaluation and incremental rerender cache | Documented — independent branches on CPU threads, byte-identical merges, content-hash disk cache, per-project namespaces ([PERFORMANCE.md](PERFORMANCE.md), [CACHE.md](CACHE.md)) | Unknown | Unknown | Unknown | Unknown |
| Per-node performance profiling from the real evaluator | Documented — wall time per node, cache hits vs evaluated, graph total, parallel share, deterministic order, top hotspots with measured-only suggestions, CLI/MCP/editor Profiler panel, maps byte-identical ([PROFILING.md](PROFILING.md)) | Unknown | Unknown | Unknown | Unknown |
| Hardware GPU compute evaluation | Not shipped; GPU compute evaluation is an open item. Previews use wgpu, and benchmarks are CPU timings only | Documented (GPU rendering support is documented; compute details not reviewed here) | Documented (GPU-accelerated authoring is documented; compute details not reviewed here) | Unknown | Unknown |
| macOS build | Built in CI; not launched here | Documented | Documented | Unknown | Documented |
| Windows build | Built in CI with static CRT; not launched here | Documented | Documented | Unknown | Documented |
| Hardware GPU verification | **Not verified** (the project VM has no hardware GPU; screenshots use llvmpipe software Vulkan) | Documented | Documented | Unknown | Unknown |

## Glaze verified scope (what backs the "Documented" cells)

- `.glaze` format v6 with strict validation, deterministic topological evaluation, groups, layers, channel packs, animation and lossless migration from v1–v4.
- 123 built-in node types generated into [NODES.md](NODES.md), plus the example declarative plugin.
- 44 top-level CLI commands and 104 MCP tools; the MCP reference is generated from the server definitions into [MCP.md](MCP.md).
- Offline prompt-to-graph: 12 built-in recipes, six finish adjectives, scale and wear parsing, three deterministic variants per prompt (different seed, noise family and wear amount), stated closest-match fallback for unknown prompts, and byte-identical rerenders. See [PROMPTS.md](PROMPTS.md) and `benchmarks/v320.json`.
- Native editor in GitHub Primer tokens and Octicons only, light and dark modes, verified by UI smoke tests and 1440x900 Showcase screenshots.
- Committed benchmarks and tests for deterministic output, seamless tiling, migration, batch/queue, export interchange, prompt parsing and byte-identical rerenders. CPU benchmark numbers live in [BENCHMARKS.md](BENCHMARKS.md) and `benchmarks/v320.json`.
- Not shipped and open (Cudic's calls): FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, a Mona Sans bundle, code signing, any website repository, and any network or API-key dependency.

## Site-ready table

Compact HTML-ready table for a website (copy as-is; the same statuses as the matrix, no speed claims):

```html
<table>
  <thead><tr><th>Feature</th><th>Glaze 3.9.0</th><th>Blender</th><th>Substance 3D Designer</th><th>Material Maker</th><th>ArmorPaint</th></tr></thead>
  <tbody>
    <tr><td>Node-graph procedural materials</td><td>Yes (123 built-in nodes)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Unknown</td></tr>
    <tr><td>Offline prompt to editable material graph</td><td>Yes (local recipe engine, not a language model)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Multi-channel graphs (base colour, roughness, metallic, height, normal)</td><td>Yes</td><td>Unknown</td><td>Documented</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Real 3D mesh preview (wgpu PBR, draggable light)</td><td>Yes (llvmpipe only; no hardware GPU verified)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Documented</td></tr>
    <tr><td>PBR map export</td><td>Yes (7 maps, 8/16-bit, EXR/TIFF)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Unknown</td></tr>
    <tr><td>Engine presets (Unity, Unreal, glTF, USD)</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Material layer stacks</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Documented (paint layers)</td></tr>
    <tr><td>Reusable groups</td><td>Yes</td><td>Documented</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Per-node performance profiling from the real evaluator</td><td>Yes (CLI, MCP, editor Profiler panel; maps byte-identical)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>CLI and MCP server</td><td>Yes (44 CLI commands, 104 MCP tools)</td><td>Documented (CLI; MCP Unknown)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>GPU compute material evaluation</td><td>Not shipped (open item)</td><td>Documented (GPU support; compute details not reviewed here)</td><td>Documented (GPU-accelerated authoring; compute details not reviewed here)</td><td>Unknown</td><td>Unknown</td></tr>
  </tbody>
</table>
```

`Unknown` means not verified in the official documentation reviewed, not absent. No comparison of speed, quality or price is made. See [ROADMAP.md](ROADMAP.md) for open items.

## v3.6.0 additions

- **Visual curve editor:** the node inspector edits `curve_gradient.curve`, `curve.points`, `curve_remap.points`, `value_processor.curve_r/g/b/a`, path point lists and `bezier_curve` handles with drag, add, remove, Shift snap, Reset, presets, arrow keys, exact text entry and one undo step per drag. Curve parameters reject unsorted x, duplicate x, fewer than two points and values outside 0..1 in CLI, MCP and editor with the failing index named.
- **Graph tools:** CLI `glaze graph tidy|unused|collapse`, MCP `glaze_graph_tidy|glaze_graph_unused|glaze_graph_collapse` and editor **Graph** menu commands with confirmation dialogs, deterministic layered layout and one undo step for tidy and collapse.
- **Counts:** 123 built-in nodes, 43 top-level CLI commands, 103 MCP tools, `.glaze` format v6, 26 presets. Measured benchmarks on VM `nei3k2ikg0` are in [BENCHMARKS.md](BENCHMARKS.md).

## v3.7.0 additions

- **Canvas node previews:** every node card draws a live 96 px preview of its main output (64/96/128 px or Off in the Graph header) from the incremental cache, with throttled background evaluation and loading/error/no-output/disabled states.
- **Levels and histogram editor:** `post_levels`, `levels`, `auto_levels` and other level-remapping nodes get an inspector editor with a real-pixel input histogram, draggable black/white/gamma handles, numeric entry, Auto levels, Reset and one undo step per drag.
- **Real map histograms:** CLI `glaze histogram PROJECT --map height --bins N [--json]`, MCP `glaze_map_histogram` and the editor preview panel return bin counts, min, max, mean and median from real rendered pixels.
- **Counts:** 123 built-in nodes, 43 top-level CLI commands, 103 MCP tools, `.glaze` format v6, 26 presets. Measured benchmarks on VM `nei3k2ikg0` are in [BENCHMARKS.md](BENCHMARKS.md).

## v3.8.0 additions

- 123 built-in node types (new `layer_blend`), 43 top-level CLI commands and 103 MCP tools.
- Plain-node layer stack flatten: `glaze layers flatten`, MCP `glaze_flatten_stack`, editor Layers panel **Flatten stack**; byte-identical maps at 64 and 512 px; clear refusals for unlayered and `baked_material` stacks.
- Free-form editing inside nested group definitions: move, connect, disconnect, add and delete change the definition and every instance, one undo step per edit, instance overrides preserved, group flatten identical after edits. See [LAYERS.md](LAYERS.md).


## v3.9.0 additions

- 123 built-in node types (unchanged), 44 top-level CLI commands and 104 MCP tools.
- Per-node profiling from the real evaluator: `glaze profile`, MCP `glaze_profile_graph` and the editor Profiler panel report wall time per node, cache hits vs evaluated nodes, graph total, parallel share, deterministic order and top hotspots with plain suggestion lines built only from measured times and direct connections. Profiling never changes rendered bytes. See [PROFILING.md](PROFILING.md).

## Workflow and surface parity ledger

The comparison table above is the external product-feature matrix. This section records Glaze's internal contract across native editor, core evaluator, CLI, MCP, batch/queue workers, plugins, recipes and exported artifacts.

### Status vocabulary
- **Implemented:** exact behavior present and backed by repository evidence.
- **Partial:** subset exists; list missing semantics, formats or front ends.
- **Planned:** roadmap item only.
- **Unverified:** not proven by current tests or external application.
- **Not applicable:** no meaningful equivalent on that surface.

### Surfaces and responsibilities

| Surface | Responsibility | Parity contract |
|---|---|---|
| glaze_core | Project model, graph validation/evaluation, caching, maps, materials, recipes, layers and export data | Canonical semantics; deterministic results for fixed inputs |
| Native editor | Graph authoring, inspector, previews, material viewport, layers, library, profiler, queue and settings | Controls work; state/undo/save correct; previews refresh; failures visible |
| CLI | Project CRUD, graph tools, render/export, batch, benchmark/profile, library/recipe/cache | Exact flags/defaults/errors; validated automation output |
| MCP | Agent access to core/CLI operations | Schema/default/result/error parity; bounded project/path access |
| Batch/queue | Multi-project rendering, resumable jobs, distributed workers and logs | Durable state, idempotent retry, safe cancel and verified publication |
| Plugins/packs | Extend nodes, recipes and reusable materials | Versioned manifests, capability limits, validation and safe install/update |
| Exports | Maps, texture sets, mesh UV bakes, atlases, material/recipe packs | Dimensions, channels, colour space, UVs and metadata match docs |

### End-to-end workflow matrix

| Workflow | Required stages | Completion evidence |
|---|---|---|
| Project | Create starter/preset → edit graph → validate → save/reopen → inspect → export | .glaze semantic round trip, migration tests and editor/CLI/MCP consistency |
| Graph | Add/search/connect/disconnect/reorder/duplicate/delete/group/collapse/tidy/unused → undo/redo | Graph invariants, deterministic tidy, history semantics and UI interaction |
| Evaluation | Resolve dependencies → evaluate → cache/reuse → maps → preview → final output | Fixed-seed hashes, cache correctness/invalidation and preview/final distinction |
| Node authoring | Parameters, sockets, defaults, units and validation | Registry/socket tests, UI wiring and representative output fixture |
| Layers | Build stack → blend/mask/opacity → flatten where supported → compare | Byte-identical proof where promised; explicit refusals for unsupported stacks |
| Groups | Nested group → edit definition → preserve instance overrides → flatten/export | Definition/instance propagation and semantic equivalence tests |
| Recipes | Prompt/spec → deterministic draft → review/accept → save/variation/pack → reuse | Schema validation, reproducible graph and pack round trip |
| Texture bake | Mesh UVs/maps → bake → coverage/cage validation → export | UV coverage/seam tests, map/channel checks and independent image parsing |
| Queue | Submit → persist → schedule → monitor → cancel/retry/resume → collect logs | Crash recovery, duplicate prevention, output hashes and cleanup |
| Distributed queue | Authenticate → claim → render → heartbeat → publish → drain | Auth/TLS, lease state, idempotency, bounded resources and worker isolation |
| Profiling | Instrument evaluator → node timing/cache/parallel share → inspect UI/CLI/MCP | Profiling-on/off byte identity and deterministic report order |
| Plugins/packs | Validate manifest → install → load → execute → remove/update | Malformed pack, traversal, version mismatch and capability tests |

### Surface coverage matrix

| Capability | Core | Editor | CLI | MCP | Batch/queue | Export |
|---|---|---|---|---|---|---|
| Graph validation/evaluation | Canonical | Live edit/preview | Project commands | Shared tools | Job evaluation | Evaluated maps |
| Node parameters | Node schema | Inspector | Flags/recipe/project | Tool args | Stored project | Output-affecting fields |
| Cache | Key/invalidation | Inspector/controls | List/prune/clear | Cache tools | Reuse where documented | N/A |
| Layers/groups | Shared semantics | Layers/group UI | Graph/layer commands | Layer/group tools | Same project | Flatten where supported |
| Recipes/prompts | Deterministic engine | Design panel | Prompt/recipe commands | Recipe tools | Reusable input | Recipe packs |
| Export/bake | Map/bake data | Export/progress | Export/batch | Export tools | Workers | PNG/EXR/texture sets |
| Profiling | Evaluator instrumentation | Profiler | profile | glaze_profile_graph | N/A | N/A |
| Plugins/packs | Validation/runtime | Install/use where present | Pack/plugin commands | Tools where exposed | Worker trust rules | Pack archive |

### Data, image and compatibility invariants

- .glaze is editable source of truth; exported maps and flattened materials are derived.
- Migrations preserve graph topology, node IDs, parameters, nested group definitions, overrides, layer order, seeds, recipes, export presets and supported metadata.
- Evaluation is deterministic for fixed graph, seed, resolution and evaluator settings wherever promised.
- Cache keys include every output-affecting input; cache hits are semantically identical to fresh evaluation.
- Map dimensions, channel order, bit depth, colour space, alpha semantics, normal convention, tiling/seam behavior and encoding are explicit.
- Mesh bake validates UV channel, overlaps, missing coverage, cage behavior and seam continuity.
- Queue state is durable and retries idempotent. Partial maps are never marked complete.
- Plugins/packs are untrusted: validate manifests, versions, paths, archive entries, resource limits and capabilities.

### External reference and audit rules

External rows cite official product docs, product/version and review date, comparing defined workflows rather than marketing names. Unknown means not verified in public docs, not absent. Glaze-specific capabilities should be recorded as distinct where no one-to-one equivalent exists.

1. Pick workflow and write expected input, transitions, outputs and failure behavior.
2. Trace core, editor, CLI, MCP and batch/queue.
3. Add core and front-end tests plus save/load/export round trips.
4. Validate files with independent image/mesh readers; compare hashes/pixels for deterministic claims.
5. Run actual editor at representative resolutions/themes; capture screenshots for alignment, states and progress.
6. Update external rows only after checking official docs; update internal rows when Glaze changes.
7. Update PARITY, node/export/format/CLI/MCP docs, roadmap, changelog and benchmark evidence.

External product matrix, internal workflow matrix and benchmark report are separate evidence types.
