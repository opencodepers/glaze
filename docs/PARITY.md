# Parity matrix

This matrix compares Glaze 1.8.0 with established material authoring tools using **published documentation only**. `Documented` means the linked official documentation describes the capability (with the scope in the cell). `Unknown` means this review did not verify the capability in published documentation; it is **not** a claim that the tool lacks it. No speed comparison is made, and no performance numbers for other tools are reproduced.

Sources reviewed (official documentation entry points, December 2026):

- **Blender** — [Shader Nodes manual](https://docs.blender.org/manual/en/latest/render/shader_nodes/index.html), [Cycles baking](https://docs.blender.org/manual/en/latest/render/cycles/baking.html), [Command line](https://docs.blender.org/manual/en/latest/advanced/command_line/index.html), [Python API](https://docs.blender.org/api/current/)
- **Adobe Substance 3D Designer** — [User guide](https://helpx.adobe.com/substance-3d-designer/user-guide.html)
- **Material Maker** — [Documentation](https://materialmaker.readthedocs.io/en/latest/), [Project repository](https://github.com/RodZill4/material-maker)
- **ArmorPaint** — [Website](https://armorpaint.org/), [Project repository](https://github.com/armory3d/armorpaint)

Glaze claims are backed by this repository's docs, tests and fixtures.

## Feature matrix

| Capability | Glaze 1.8.0 | Blender | Substance 3D Designer | Material Maker | ArmorPaint |
|---|---|---|---|---|---|
| Node-graph procedural material authoring | Documented — 91 built-in tileable nodes in eight categories ([NODES.md](NODES.md)), including spline, polygon, FX-Map-style iteration, normal-to-height, thickness and bent normal utilities, curve gradients, spline warps, shape paths and a tile sampler | Documented (shader node editor) | Documented (node graphs) | Documented (node-based PBR materials) | Unknown |
| Tileable / seamless map generation | Documented (`tile-check`, seamless eval) | Documented (procedural shader nodes; baking) | Documented (procedural graphs) | Documented (tileable textures) | Unknown |
| PBR map outputs (basecolour, height, normal, roughness, metallic, AO, ORM) | Documented ([FORMAT.md](FORMAT.md)) | Documented (shader/bake outputs) | Documented (PBR map export) | Documented (PBR maps) | Unknown |
| 8/16-bit PNG plus EXR/TIFF export | Documented ([EXPORT.md](EXPORT.md)) | Documented (render/bake formats) | Unknown | Unknown | Unknown |
| Engine-specific export presets (Unity, Unreal, glTF, USD, generic) | Documented — one-click Unity/Unreal/glTF presets at 1024/2048/4096 with base colour, normal and packed ORM ([EXPORT.md](EXPORT.md)) | Unknown | Unknown | Unknown | Unknown |
| Material layer stack with blend modes and masks | Documented ([GROUPS.md](GROUPS.md) links layers; format v2) | Unknown (node trees, not a layer stack) | Unknown | Unknown | Documented (paint layers) |
| Reusable node groups with exposed ports/parameters | Documented ([GROUPS.md](GROUPS.md)) | Documented (node groups) | Unknown | Unknown | Unknown |
| Declarative data-only plugins (no native code) | Documented — 1 JSON node spec ([PLUGINS.md](PLUGINS.md)) | Unknown | Unknown | Unknown | Unknown |
| Saved format with published spec and lossless version migration | Documented — stable v3, v1/v2 migration ([FORMAT.md](FORMAT.md), [MIGRATION.md](MIGRATION.md)) | Documented (`.blend` versions are documented; migration paths vary) | Unknown | Unknown | Unknown |
| Local material library with thumbnails, search, ratings, favourites, portable packs and watch folders | Documented ([LIBRARY.md](LIBRARY.md)) | Unknown | Unknown | Unknown | Unknown |
| Batch jobs with parallel workers, report, resume by job id, per-job logs and progress | Documented ([BATCH.md](BATCH.md)) | Documented (command-line batch rendering; resume/log details Unknown) | Unknown | Unknown | Unknown |
| Native desktop editor with node canvas, 3D preview, Channels panel, layers, groups, library and batch panels | Documented; run under Xvfb + llvmpipe only ([USER_GUIDE.md](USER_GUIDE.md)) | Documented (desktop UI) | Documented (desktop UI) | Documented (desktop UI) | Documented (desktop UI) |
| Linux editor package (`.deb` inside Linux archive) | Documented; package built/inspected, not installed here | Unknown | Unknown | Unknown | Unknown |
| Command-line interface | Documented ([CLI.md](CLI.md)) | Documented (command line) | Unknown | Unknown | Unknown |
| Built-in MCP server for AI/tool clients (50 tools) | Documented ([MCP.md](MCP.md)) | Unknown | Unknown | Unknown | Unknown |
| Rust library API | Documented ([API.md](API.md)) | Unknown (Python API documented) | Unknown | Unknown | Unknown |
| Multi-channel output graphs (base colour, roughness, metallic, height, normal) | Documented — Channel node, Channels panel, normal from height, channel-set ZIP ([USER_GUIDE.md](USER_GUIDE.md), [EXPORT.md](EXPORT.md)) | Unknown | Documented (PBR map outputs) | Unknown | Unknown |
| Real 3D mesh preview with PBR shading and draggable light | Documented — wgpu sphere/plane/cube, studio/outdoor environments, background worker ([USER_GUIDE.md](USER_GUIDE.md)) |
| Real height displacement in the 3D preview, with strength, midlevel and mesh density controls | Documented — dense CPU-subdivided sphere/plane/cube displaced from the height channel, background worker, OBJ and glTF mesh export ([EXPORT.md](EXPORT.md)) | Unknown | Unknown | Unknown | Unknown |
| Animated materials: timeline keyframes, easing, loop range, play/pause/scrub and PNG/MP4/GIF render | Documented — per-parameter keyframes with linear/ease/hold, real-time 3D playback, `glaze animate` with ffmpeg MP4 and GIF ([ANIMATION.md](ANIMATION.md)) | Documented (shader node animation/keyframes; output formats differ) | Documented (animated parameters) | Unknown | Unknown |
| Built-in finished material library with descriptions, tags, search and editable packs | Documented — 26 materials in eight categories with Open/Export in the Library panel and `glaze library builtin` ([LIBRARY.md](LIBRARY.md)) | Unknown | Unknown | Unknown | Unknown |
| Batch manifests in JSON or TOML with per-entry engine presets, channels, resolution and parallel workers | Documented — `glaze batch run`, `examples/batch/jobs.toml`, MCP `glaze_batch` ([BATCH.md](BATCH.md)) | Unknown | Unknown | Unknown | Unknown | Documented (3D viewport/shader preview) | Documented (3D view) | Unknown | Unknown |
| Headless CPU evaluation without a GPU | Documented (maps, export, library, batch, migration) | Documented (background/CPU rendering; shader evaluation details Unknown) | Unknown | Unknown | Unknown |
| Optional GPU compute path for material evaluation | **Not shipped** (after v1.1.0) | Unknown | Unknown | Unknown | Unknown |
| Multi-threaded evaluation inside one job | Documented — independent graph nodes on CPU threads; serial chains stay serial ([API.md](API.md), [PERFORMANCE.md](PERFORMANCE.md)) | Unknown | Unknown | Unknown | Unknown |
| macOS build | Built in CI; not launched here | Documented | Documented | Unknown | Documented |
| Windows build | Built in CI with static CRT; not launched here | Documented | Documented | Unknown | Documented |
| Hardware GPU verification | **Not verified** (no GPU on the VM) | Documented | Documented | Unknown | Unknown |
| Speed comparison against other tools | Not claimed | — | — | — | — |

## Glaze verified scope (what backs the "Documented" cells)

- 26 built-in presets across metal, stone, wood, fabric, ground, paint and stylised, each with lit, tiled and graph renders and a library entry.
- Stable `.glaze` v3 spec with lossless v1/v2 migration proven by fixtures and tests.
- 74 built-in nodes plus installed plugin nodes; generated node reference.
- Library scan/list/watch/thumbnails/export plus ratings, favourites, pack import/export and editor rating/pack/watch controls; batch validation/run with `--jobs N`, resume, logs, CLI progress and an editor live progress bar; multi-threaded inside-job evaluation for independent graph nodes; nested group views and a flatten operation that keeps maps identical; on-disk material/node preset packs with a bundled starter pack and editor panel; a documented headless batch worker with an atomic report; save/insert pack flow with preview thumbnails and three example packs; 42 MCP tools; 22 top-level CLI commands.
- Docs set checked in CI: user guide, node reference, format spec, API, migration guide, four tutorials, this matrix, CLI/library/batch/export/groups/plugins/performance/benchmarks, docs index.

## Site-ready table

Compact HTML-ready table for the website (copy as-is; the same statuses as above, no speed claims):

```html
<table>
  <thead><tr><th>Feature</th><th>Glaze</th><th>Blender</th><th>Substance 3D Designer</th><th>Material Maker</th><th>ArmorPaint</th></tr></thead>
  <tbody>
    <tr><td>Node-graph procedural materials</td><td>Yes (120 nodes)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Unknown</td></tr>
    <tr><td>Multi-channel graphs (base colour, roughness, metallic, height, normal)</td><td>Yes</td><td>Unknown</td><td>Documented</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Real 3D mesh preview (wgpu PBR, draggable light)</td><td>Yes (llvmpipe only; no hardware GPU verified)</td><td>Documented</td><td>Documented</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>PBR map export</td><td>Yes (7 maps, 8/16-bit, EXR/TIFF)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Unknown</td></tr>
    <tr><td>Engine presets (Unity, Unreal, glTF, USD)</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Material layers</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Documented</td></tr>
    <tr><td>Reusable groups</td><td>Yes</td><td>Documented</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Declarative JSON plugins</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Stable format spec + lossless migration</td><td>Yes (v3, v1/v2 migration)</td><td>Documented</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Library: thumbnails, search, ratings, packs</td><td>Yes</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Batch: parallel workers, resume, logs, progress</td><td>Yes</td><td>Documented (batch rendering)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Desktop editor</td><td>Yes (Xvfb/llvmpipe only; macOS/Windows built, not launched)</td><td>Documented</td><td>Documented</td><td>Documented</td><td>Documented</td></tr>
    <tr><td>CLI</td><td>Yes</td><td>Documented</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>MCP server</td><td>Yes (74 tools)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Headless CPU map evaluation</td><td>Yes</td><td>Documented</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>Multi-threaded inside-job evaluation</td><td>Yes (independent graph nodes; serial chains stay serial)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
    <tr><td>GPU compute material evaluation</td><td>Not shipped (after v1.1.0)</td><td>Unknown</td><td>Unknown</td><td>Unknown</td><td>Unknown</td></tr>
  </tbody>
</table>
```

`Unknown` means not verified in the official documentation reviewed, not absent. No comparison of speed, quality or price is made. See [ROADMAP.md](ROADMAP.md) for shipped and after-v1.1.0 status.

## v2.3.0 status

Mesh ambient occlusion now covers real imported Wavefront OBJ meshes through a BVH ray test with sample count, distance and bias settings, with the height-field path kept as the fast mode; FBX is not imported. The Designer filter gap list for this release is closed: Auto Levels (`auto_levels`), Histogram Scan, Distance with distance and angle outputs, Flood Fill, Flood Fill to Random Grayscale, Warp, Value Processor and Splatter Circular all ship with previews, docs and MCP tools (120 built-in nodes). Unreal, Unity URP/HDRP and glTF presets write real engine layouts, green-channel flips where needed, manifests and displaced OBJ meshes. The render queue has job priority, worker heartbeats with stale-worker timeout and drain. Still not covered: `.sbs`/`.sbsar` import, a built-in Substance library, FBX import, hardware-GPU verified rendering and queue encryption at rest.
