# Design decisions

Short records of the choices behind Glaze v0.1.0, v0.2.0, v0.3.0, v0.4.0 and v0.5.0 and their trade-offs. Dates are December 2026.

## D1. Rust workspace with five focused crates

**Decision.** `glaze-core` owns the format, node library, evaluation, tiling, export and graph drawing. `glaze-render` owns wgpu. `glaze-cli` is a thin binary over core/render/mcp. `glaze-mcp` is a library plus a standalone binary. `glaze-app` holds the editor document model.

**Why.** Core stays GPU-free, so evaluation, export and tiling tests run on any headless machine and in CI without a graphics adapter. The wgpu dependency is isolated to two crates. The CLI and MCP server share the same engine instead of duplicating logic. `glaze-app` exists from day one so the v0.2.0 GUI has a tested edit/undo/redo layer to build on rather than starting from a blank model.

**Trade-off.** More manifests and a little boilerplate. Accepted for clean boundaries.

## D2. `.glaze` is plain JSON with an explicit format and version

**Decision.** UTF-8 JSON with `"format": "glaze"`, `"version": 1`, a top-level object, named node ids and explicit port connections. Unknown fields are rejected. Newer versions fail with `E_VERSION` before field parsing.

**Why.** JSON is diffable, inspectable, easy to generate from scripts or MCP tools and trivial to validate strictly with serde. Requiring exact fields catches typos instead of silently ignoring them. Checking the version first means a future file gives "upgrade Glaze", not a confusing missing-field error. Node ids are stable, human-readable strings so error messages and connections read well.

**Trade-off.** More verbose than a binary format and not compact for very large graphs. Graph size is small in practice; a future v2 can add a compact encoding if needed.

## D3. Gray and color ports with gray-to-color promotion only

**Decision.** Two port types: `gray` (single linear channel) and `color` (RGB). Gray outputs can connect to color inputs (replicated); color outputs cannot connect to gray inputs.

**Why.** Most procedural work is grayscale masks and heights, and accidental color-to-gray conversion hides bugs (which channel? luminance?). Explicit promotion in the harmless direction keeps graphs ergonomic. Errors name both ports and the type mismatch.

**Trade-off.** Some authors want "use red channel" or "desaturate here"; the correct answer is an explicit node or parameter. Dedicated channel extraction can come later.

## D4. Tileable by construction

**Decision.** Every generator, noise and filter wraps. Noise uses periodic integer lattices with a dependency-free integer hash; filters and samplers use wrapped pixel access; positional parameters are periodic in the unit tile. Pixel-sized parameters (blur radius, AO radius, bevel px hints) are authored at 512 px and scaled with render size.

**Why.** Seamless tiling is the core promise of a material tool. Designing wrapping into primitives avoids per-node seam fixes. A dependency-free periodic hash keeps builds simple and deterministic across platforms (no trig in the hash path). Scaling pixel-sized parameters by `size / 512` makes a 1024 render look like the 512 preview.

**Trade-off.** Image-space filters cost more than a separable FFT approach, and the unit-tile periodicity constrains some patterns (for example, non-periodic domain warps must still wrap). Acceptable for v0.1.0.

## D5. Tiling check compares seam jumps with interior jumps

**Decision.** For each image and axis compute the worst absolute neighbor difference across the wrap seam and the worst neighbor difference inside the image. Pass if `seam <= interior * 1.35 + 0.01` on both axes. Applied to all seven material maps.

**Why.** A naive "seam jump must be near zero" check fails on legitimately hard patterns: brick mortar gaps, checkerboards, tile bevels. A real cut has a seam jump larger than any interior neighbour jump; a correct wrap has the seam behave like any other tile boundary. The ratio plus a small absolute tolerance catches cuts while passing hard patterns. Every node output and every preset is checked at 128–160 px in tests.

**Trade-off.** It is a heuristic. A subtle seam that is no worse than the strongest interior edge could pass, and very low-contrast images rely on the absolute tolerance. Visual inspection of the 2×2 tiled showcase remains the final arbiter.

## D6. Deterministic evaluation order independent of file order

**Decision.** Validate first, then evaluate in topological order where ready nodes are visited by ascending id. Seed derivation mixes project seed, node id and the node's seed parameter. Node insertion order and connection order have no effect on the result.

**Why.** Users reorder nodes in files and editors; output must not change. Sorting by id gives a stable order without storing positions. Tests assert bit-identical results across two evaluations and across reversed node/connection lists, plus a golden fingerprint.

**Trade-off.** The golden fingerprint changes deliberately if node math changes; that is treated as a format/changelog event. Determinism is guaranteed within one Glaze build and platform; f32 edge cases across compilers are not promised bit-for-bit.

## D7. Material node with auto-normal and packed ORM

**Decision.** One `material` node gathers base colour, height, roughness, metallic and AO, takes an optional normal input, auto-generates an OpenGL-convention normal from height when no normal is wired, and outputs `packed_orm` (R=AO, G=roughness, B=metallic) alongside the individual maps. Marker nodes (`pbr_base_color` etc.) remain as a fallback if a graph has no `material` node.

**Why.** A single gather node keeps presets readable and makes the export contract obvious. Auto-normal means authors do not need a normal node in every graph, while still allowing custom normals. ORM is the common packing for engines; individual maps are exported too for pipelines that want them. DirectX green-flip happens at export, so the stored graph stays convention-neutral.

**Trade-off.** Two ways to declare outputs (material or markers) is slight redundancy. The material node is documented as preferred; markers exist for simple test graphs and older-style authoring.

## D8. Base colour in sRGB, data maps in linear

**Decision.** Base colour is authored and exported as 8-bit sRGB RGB. Height, roughness, metallic, AO are linear grayscale; normal and ORM are linear RGB; data maps are 8 or 16 bit. Normal maps are tangent space generated from height by a wrapped Sobel filter.

**Why.** Matches how engines sample colour vs data textures and avoids ambiguity in preview and export. 16-bit data maps reduce banding on height and roughness. The wgpu preview samples base colour as sRGB and data maps as linear.

**Trade-off.** Higher bit depth increases file size; 8-bit remains the default. No EXR yet (roadmap v0.5.0).

## D9. wgpu 0.20 with a compact PBR studio shader

**Decision.** Use wgpu 0.20 with a single WGSL shader: three analytic lights, GGX specular, procedural gradient/strip environment, ACES tone mapping, 2×2 tiled texture sampling, offscreen render to texture with readback and PNG write. Detect software adapters and report them.

**Why.** wgpu is the native cross-platform choice (Vulkan/Metal/DX12) and matches the project requirement. A deterministic analytic studio environment needs no HDR assets and gives readable previews at any size. Reporting the adapter honestly avoids any impression of hardware GPU testing when running on llvmpipe.

**Trade-off.** The preview is a judgment aid, not a reference renderer. It does not reproduce a specific engine's BRDF or lighting. Real hardware GPU paths are untested in this release.

## D10. MCP server: stateless, newline-delimited JSON-RPC 2.0, 17 tools

**Decision.** `glaze mcp` and `glaze-mcp` read one JSON-RPC message per line on stdin and write one response per line on stdout. Tools operate on `.glaze` file paths; there is no in-memory project session. Protocol version `2024-11-05`. Tool failures return `isError: true` with a text message beginning with the stable error code; unknown tool is `-32602`, unknown method `-32601`, parse error `-32700`.

**Why.** Statelessness makes the server robust: restart it at any time, call tools in any order, and the file on disk is the source of truth. Line-delimited JSON matches MCP stdio transport and is easy to script and test. Stable error codes let clients branch without parsing prose.

**Trade-off.** Every tool call reloads and re-saves the project file (cheap for small JSON graphs), and there is no undo across MCP calls. File locking for concurrent edits is not implemented.

## D11. CLI shape and honest tooling

**Decision.** Subcommands mirror the material workflow: `new`, `info`, `validate`, `nodes`, `graph`, `render`, `preview`, `tile-check`, `batch`, `presets`, `mcp`, `mcp-docs`, `bench`. JSON flags exist on info/nodes/presets/tile-check/bench for scripting. Errors use stable codes on stderr and non-zero exit codes. `glaze graph` draws SVG/PNG itself without Graphviz.

**Why.** A small, predictable surface is easier to document and test. Self-contained graph drawing avoids an external binary dependency. Batch jobs and MCP share the same operations.

**Trade-off.** `glaze graph` layout is a deterministic layered layout, not a hand-tuned editor canvas; complex graphs can have crossing edges.

## D12. Tests: counts are real, GPU-dependent tests are explicit

**Decision.** Unit and integration tests cover core math, wrapping, validation, determinism, every node output, every preset, PNG layout, CLI commands against the built binary and MCP over real stdio. Automated tests need no GPU adapter; the renderer unit test checks the WGSL shader source, and actual lit rendering is exercised by the showcase workflow on llvmpipe and by the benchmark run. No test claims a hardware GPU run.

**Why.** The release must be verifiable. GPU-free tests run everywhere, including CI runners without Vulkan. The golden fingerprint and all-node tiling test give real regression protection rather than inflated test counts.

**Trade-off.** Lit preview rendering has thinner automated coverage than CPU paths; it is exercised by the showcase workflow on llvmpipe and by the benchmark build on the benchmark VM, not by a unit test with pixel assertions.

## D13. Earlier presets and the v0.1 visual bar

**Decision.** The six presets were iterated against rendered lit previews several times (brick colours and grime, wood grain and overlay direction, rust coverage and palette, replacing Voronoi cracks on concrete with layered fBm, switching fabric from a checker weave to a diagonal twill, compressing cobble per-stone tone and widening joints). The generator `crates/glaze-core/examples/make_presets.rs` rebuilds all six files and the showcase is rebuilt by script.

**Why.** A material tool is judged by its output. Early drafts were flat, pastel or noisy; each was rejected after looking at the actual lit render. Keeping the preset generator in the repo makes the `.glaze` files reproducible and reviewable.

**Trade-off.** The presets remain procedural approximations with a stylised look; they are not scans and do not match high-end scanned libraries. This is stated in the README and changelog.

## D14. Native editor with egui 0.29 on eframe's wgpu renderer

**Decision.** `glaze-app` is a native Rust binary: egui 0.29 for the interface, eframe's wgpu renderer for the window, winit for windowing and `rfd` for native open/save/folder dialogs. There is no web wrapper, no Python and no extra UI runtime. The editor links `glaze-render`, `glaze-core` and the document model in `Editor`; previews use the same offscreen PBR shader and export code as the CLI. `glaze-render` was upgraded from wgpu 0.20 to wgpu 22 so the whole workspace uses one wgpu version (egui-wgpu 0.29 needs wgpu 22).

**Why.** One native codebase for Linux, macOS and Windows, with the exact same evaluation and export engine as the CLI and MCP server. Sharing the engine avoids a second renderer drifting from the CLI. Using one wgpu version avoids duplicate C symbols at link time and shrinks the build.

**Trade-off.** The editor binary is much larger than the CLI because it bundles egui, winit and wgpu. Preview evaluation runs synchronously on the UI thread and is capped at 256 px (lit preview 320 px) so edits stay responsive on the llvmpipe benchmark VM; final quality comes from the export dialog or CLI. Drag interactions coalesce into one undo snapshot, other edits push one snapshot each.

## D15. Structured error locations in `GlazeError`

**Decision.** `GlazeError` keeps its kind, message and subject, and adds optional `node`, `port` and `param` fields. Graph validation fills them for missing inputs, unknown ports, type mismatches, duplicate connections, cycles, node ids, bad parameters and multiple material nodes; evaluation fills them for node and output failures. `Editor::problems()` turns errors into `Problem` values, falling back to parsing the subject and the `parameter '<name>'` prefix when an error only has a clause list.

**Why.** The editor error list must link each error to the node and port that cause it. Structured fields are more reliable than parsing prose, and keeping the fields optional preserves every existing error constructor and CLI/MCP message format (`one_line()` is unchanged).

**Trade-off.** A few error sites still rely on the fallback parser, and the fields are an internal API addition rather than part of the `.glaze` file format.

## D16. Editor verification limits and the GLIBC note

**Decision.** The editor is tested headless (document model, canvas transforms, export runner) on all platforms, and under Xvfb on Linux with Mesa llvmpipe for the window and UI smoke tests and screenshots. CI installs `xvfb`, `x11-xkb-utils` (`xkbcomp`) and `mesa-vulkan-drivers`. The docs state the real Linux binary requirement: `readelf --version-info` and `objdump -T` on the published v0.1.0 `glaze` binary show a highest symbol version of `GLIBC_2.35`, not the 2.39 glibc of the Ubuntu 24.04 build machine. The same check on the published v0.2.0 Linux archive shows `GLIBC_2.35` for `glaze` and `glaze-mcp`, but `GLIBC_2.39` for the new `glaze-app` binary; the docs and changelog state 2.35 for the CLI/MCP binaries and 2.39 for `glaze-app` rather than claiming one floor for all three.

**Why.** Shipping a GUI claim without a real window run would be unverifiable. Xvfb with software Vulkan exercises the real window, egui, wgpu surface and screenshot path on CI hardware without claiming a GPU run. Correcting the glibc note keeps the install instructions honest; Debian 12 (glibc 2.36) ran the v0.1.0 `glaze` binary. The v0.2.0 `glaze` and `glaze-mcp` binaries keep the 2.35 floor, while `glaze-app` needs 2.39 as published; building it on an older glibc base (or in a manylinux-style container) is left for a later release.

**Trade-off.** No hardware GPU and no real macOS or Windows editor run are verified in this release; those binaries are compiled and archive-smoke-tested in CI but not launched. Binaries are unsigned.

## D17. A seventh node category for masks

**Decision.** v0.3.0 adds `NodeCategory::Mask` (`"mask"` in the CLI, MCP and graph drawings) for the nine dedicated mask nodes: curve remap, histogram scan, distance, slope, cavity, curvature, edge wear, position and gradient. Mask nodes output gray so they plug into every gray input, including blend masks, height inputs and therefore normal maps. The CLI category filter, the MCP category whitelist, the graph illustration legend and the editor node accent colours all know the new category. The category order in the docs is generators, masks, filters, adjustments, operations, colour, PBR.

**Why.** Masks are a distinct authoring stage, not filters: they derive blend weights and heights from other maps. A separate category makes them easy to find in the palette and the node reference. They stay ordinary gray nodes, so no new port type, format change or evaluator special case was needed.

**Trade-off.** The node count grows from 47 to 66 and the fixed category list grows to seven; clients that filter by category must accept `"mask"`. The MCP tool count stays at 17 because the existing node, render and export tools already cover the new nodes.

## D18. Seamless-by-construction masks and periodic distance

**Decision.** Every new node is periodic on the unit tile without boundary hacks. Position masks use cosine ramps for the x and y axes, a periodic vector field for the angle mask (so it stays continuous across the wrap) and wrapped torus distance for the radial mask. Gradient mask profiles are periodic (triangle, sine, smoothed triangle) so there is no sawtooth cut at the tile edge. The distance node uses a periodic jump-flooding transform on the threshold boundary, so it measures wrapped distance and tiles exactly. Cavity, curvature and edge wear use the existing wrapped Gaussian blur and wrapped Laplacian stencils.

**Why.** The roadmap asks for tiling tests with no visible seams on every new node, and the all-node test checks every output of every node with the same seam metric as the presets. A linear ramp or polar-angle triangle wave has a real discontinuity; making the profiles periodic was better than documenting an exception.

**Trade-off.** "linear" gradient mask is a periodic triangle rather than an unbounded ramp, and the angle position mask is a smooth cosine of the polar angle rather than a linear sawtooth. The docs and examples describe this.

## D19. New presets and deterministic showcase renders

**Decision.** Three new presets join the six existing ones: `worn_pavement` (pavement height plus edge wear, cavity, curve remap and a gradient mask), `terrazzo_tiles` (tile generator plus scattered diamond chips and fBm speckle) and `deco_starburst` (starbursts with gradient-mask-driven colour, height, roughness and metal). `scripts/build-showcase.sh` also renders one demo project per new node from `examples/nodes/` to `examples/renders/node_<id>.png`, and captures two editor screenshots for the new presets (`editor-masks.png`, `editor-scatter.png`). The showcase workflow checks the full inventory and uploads the artifact. It does not commit renders back to main: llvmpipe lit previews and editor screenshots can differ between CI runs, so an automatic commit caused repeated churn; renders are committed from a local or CI build.

**Why.** The release must show the new features, not only test them. The existing presets and the golden fingerprint are unchanged so their renders and regression value stay stable.

**Trade-off.** Showcase builds take longer than v0.2.0 (nine presets plus nineteen node demos and six editor screenshots). Lit previews on llvmpipe can differ in the last bit between runs, so a showcase rerun may commit a fresh render set; those renders are demonstration output, not golden test fixtures.

## D20. v0.3.0 limits stay explicit

**Decision.** v0.3.0 keeps the v0.2.0 honesty rules: no hardware GPU was available (wgpu ran on Mesa llvmpipe, software Vulkan on CPU), no real macOS or Windows run happened, release binaries are unsigned and evaluation remains single-threaded. The new node timings in `docs/PERFORMANCE.md` are labelled software Vulkan (CPU) and are single warmed-up runs. The Linux glibc note is re-checked against the published v0.3.0 binaries.

**Why.** A benchmark or platform claim that was not measured is a defect. This release adds CPU-heavy nodes (JFA distance, histogram scan, pavement and splat loops), so measured timings matter for users deciding between 512, 1024 and 2048 px maps.

**Trade-off.** No speed-up is claimed on real GPU or Apple/Windows hardware, and multi-threaded evaluation remains a v1.0.0 roadmap item.

## D21. Layers reference material nodes in the shared graph; format v2

**Decision.** v0.4.0 stores the layer stack in a new optional top-level `layers` array and bumps the format to version 2. A layer does not embed a second graph: it references a `material` node (`material: "<id>"`), and the nodes upstream of that material are the layer content. The base material is the `material` node that no layer references. A project with layers must have exactly one unreferenced base material and one distinct material node per layer; a v1 file has no layers, loads with an empty stack, evaluates unchanged and is saved as v2 next time. A v1 file that declares layers fails validation, and older binaries reject v2 with `E_VERSION`.

**Why.** Every node, connection, parameter, position and existing v1 preset stays valid and the canvas, inspector and node palette need no second data model for embedded subgraphs. Selecting a layer simply selects its material node on the same canvas; the graph drawing, validation and evaluation continue to work on one graph. The base material rule gives a unique anchor and avoids an implicit "last material" guess. Version 2 is an honest bump because older v1 readers would reject the new field anyway and the semantics now say "one material node plus layer references".

**Trade-off.** A layer cannot hold an arbitrary single node or an isolated namespace; node ids are project-global and authors must name starter layer nodes uniquely (helpers prefix ids with the layer id). There is no merge-down or flatten step, so the layer stack stays live data and evaluation always blends. The roadmap's graph groups/subgraphs were not shipped in v0.4.0 and move to a later milestone; v2 is the version those can also use.

## D22. Layer evaluation: blend modes, height blend, uniforms for normals and ORM

**Decision.** Layers blend in array order over the base material. Muted layers are skipped; if any layer is solo, only solo layers are blended over the base. Per-pixel weight is `opacity × mask × mode_weight`, with a missing mask equal to 1. Modes are `normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min` and `height`. Color and data channels blend with the selected mode formula; `height` computes `clamp01(0.5 + (layer_height − current_height) × 2)` as its mode weight and then mixes as normal. Normals are mixed as decoded tangent-space vectors and renormalised for every mode; ORM is repacked from the blended AO, roughness and metallic after the stack. Evaluation evaluates base and layer graphs through the same deterministic evaluator and wraps every sample.

**Why.** The list covers the common compositing modes with per-pixel formulas that are deterministic, symmetric enough to test and work on gray and colour maps alike. Adding a separate normal-based blend mode would have created a mode that silently changes behaviour for every non-normal map; mixing normals as vectors in all modes is physically sensible and removes a class of seam artefacts. Repacking ORM at the end guarantees the packed map always agrees with the individual maps, including after layers.

**Trade-off.** `height` uses the accumulated height as its reference (so earlier layers affect later ones) and is a simple linear mix, not parallax occlusion mapping. There is no separate normal-based mode (documented in README/CLI/FORMAT). Layer blending is single-threaded like the rest of evaluation.

## D23. A `post` category with eight finishing nodes

**Decision.** `NodeCategory::Post` (`"post"` in CLI/MCP/graph legend and the editor palette) holds eight nodes: `post_levels`, `box_blur`, `finish_sharpen`, `normal_from_height`, `ao_from_height`, `color_grade`, `tonemap` and `map_splitter`. `map_splitter` takes base colour, height and optional roughness/metallic/AO and outputs the canonical `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao` and `orm` maps with the same normal generation and ORM packing as the material node. Every post node uses wrapped sampling and periodic parameters so every output tiles; tests check all outputs for determinism and tiling.

**Why.** Finishing operations are authoring-stage nodes, not new generators or PBR markers; a separate category keeps them discoverable without disturbing the v0.3.0 categories. Reusing existing math where it exists (curve/levels/blur/sharpen/hsv/ambient occlusion) keeps existing presets and golden fingerprints unchanged, while the dedicated post variants expose the controls authors need in one node each (gamma/contrast, box blur, thresholded sharpen, vector normal output, AO from height, colour grade, tonemap). `map_splitter` gives graphs that are not built around a `material` gather node an explicit way to produce the same seven-map contract, including inside layer graphs if desired.

**Trade-off.** There is deliberate overlap with older nodes (`levels`, `blur`, `sharpen`, `curve_remap`, `pbr_normal`, `ambient_occlusion`). The node count grows from 66 to 74 and the fixed category list grows to eight; clients that filter by category must accept `"post"`. The preview shader's tone mapping remains separate from the `tonemap` node.

## D24. Editor layer panel on the shared canvas

**Decision.** The editor adds a `Layers` panel above the node palette. It lists the base material and layers bottom to top, with `+ Add layer`, per-layer selection, name, blend mode combo, opacity slider, mask combo (`none` or gray outputs), `M` (mute), `S` (solo), `^`/`v` reorder and delete. Selecting a layer selects its material node and centres the canvas. A blend preview scope combo truncates the evaluated project to composite, base only, or base plus the first N layers for the live previews. Post nodes are in the palette with the `Post` category and appear in the inspector like other nodes. `glaze-app --view layers` opens `painted_metal` with the last layer selected; `--view post` opens it with `ao_from_height` selected.

**Why.** The shared-graph layer design (D21) makes the canvas, inspector, undo/redo and error linking work for layer content without a second editor. The blend preview scope is a real authoring need: seeing only base or one layer shows what each layer contributes without destructive hides. Selecting a layer's material node makes the relationship between the panel and the canvas obvious.

**Trade-off.** Reordering uses buttons, not drag and drop. Deleting a layer from the panel calls the same helpers as CLI/MCP and prunes exclusive nodes, so it is undoable as one edit. The panel fits a narrow left column; long layer names are clipped in the compact list and editable in the name field.

## D25. CLI and MCP layer commands, 22 tools, no new post-specific tools

**Decision.** `glaze layer list|add|remove|reorder|set` edits the stack in place, validates after editing and saves as v2. `add` creates a starter layer graph with predictable ids unless `--material` names an existing unreferenced material; `set --mask none` clears a mask. MCP adds `glaze_list_layers`, `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer`, documented in generated `docs/MCP.md` and tested over stdio. Post nodes need no new MCP tools because the existing node/connect/parameter tools cover them; `glaze info`, layout summaries and MCP `edit_result` include layers and `base_material`.

**Why.** Layer editing is stateful across multiple fields (order, mode, opacity, mask), so dedicated tools are clearer and safer than a generic patch. Summing layer commands under one CLI group keeps the top-level command list readable. Not adding `glaze_add_post_node`-style tools avoids duplicating the generic node API.

**Trade-off.** The tool count grows from 17 to 22; clients that enumerate tools see the new list. Each MCP call is still stateless and reloads/saves the file, so no undo spans calls (same as v0.1.0 D10).

## D26. Three layered presets, 27 node demos and an extended showcase

**Decision.** v0.4.0 adds `painted_metal` (41 nodes, 52 connections, 2 layers: chipped teal paint over a brushed steel base, then multiply cavity grime; post nodes include `map_splitter`, `post_levels`, `ao_from_height`, `tonemap`), `layered_stone_wall` (27 nodes, 37 connections, 1 `height`-mode lapped smaller-stone layer over a flagstone base with edge wear and post nodes) and `laminated_floor` (38 nodes, 46 connections, 2 layers: box-blurred lacquer layer and sheen overlay over planks). Demo projects for all eight post nodes live in `examples/nodes/`; the showcase script renders all 12 presets, all 27 node demos and 8 editor screenshots (71 top-level PNGs, 12 map sets). The original six presets and their v0.1/v0.2 golden fingerprints are untouched; the v0.3.0 presets and the new v0.4.0 presets are shipped `.glaze` files embedded at compile time (the `make_presets` example still only regenerates the original six).

**Why.** The release must show layers and post nodes in real renders: one paint-over-metal stack, one height-blended lapped stone stack and one lacquer/sheen floor stack cover different blend modes and post chains. Rendering a demo per new node keeps the node reference honest. Leaving the older presets unchanged preserves regression value.

**Trade-off.** New preset `.glaze` files were authored as data and are not reproduced by `make_presets.rs`; that example is documented as covering the original six only. Showcase builds take longer than v0.3.0 (12 presets, 27 node demos, 8 editor screenshots) and lit previews on llvmpipe can differ in the last bit between runs; renders are demonstration output, not golden fixtures.

## D27. v0.4.0 limits, verification and tooling

**Decision.** v0.4.0 keeps all v0.3.0 honesty rules: verification is under Xvfb on Linux with Mesa llvmpipe (software Vulkan, CPU); no hardware GPU, no real macOS or Windows run, release binaries unsigned, evaluation single-threaded. `docs/PERFORMANCE.md` adds single warmed-up runs for the three new presets on the same VM with the same labels as v0.3.0. The workspace is rustfmt-clean and passes `cargo clippy --workspace --all-targets --locked -- -D warnings`; a few legacy lints (`print_literal` in the CLI, `collapsible_if`/`too_many_arguments` in the app, `bool_assert_comparison` in older tests) are allowed at crate/test scope rather than rewriting old code, and `cargo fmt --all` reformatted a number of pre-existing files. CI still has no fmt/clippy job (the repo keeps the three existing workflows and CI jobs); the checks were run locally.

**Why.** A benchmark, glibc or platform claim that was not measured is a defect. Allowing a small set of legacy lints keeps the v0.4.0 clippy gate strict for new code without a risky broad refactor of old modules. The release workflow already builds and smoke-tests all archives; no workflow was added.

**Trade-off.** Rustfmt touched files unrelated to v0.4.0, making the v0.4.0 diff larger than the feature diff. The glibc note is verified on the published v0.4.0 Linux archive after release. No speed-up is claimed; layer masking and the new post nodes add CPU work and the measured numbers show that.

## D28. A separate interchange export path; legacy PNG export untouched

**Decision.** v0.5.0 adds `glaze-core::interchange` with `ImageFormat` (png8, png16, exr-half, exr-float, tiff8, tiff16), `ColorSpaceMode`, `ExportTarget`, `export_target`, `planned_file_names`, `read_material_description` and `import_material`. The v0.4.0 `export_map_set`/`export_map_set_selected` functions, their `manifest.json` (`format: "glaze-maps"`) and `glaze render` are not modified. New exports use the `exr` 1.74 and `tiff` 0.11 crates as pure library dependencies; no external binaries are called. Target exports write a new `manifest.json` (`format: "glaze-export"`, version 1) with per-file colour space, channels, bit depth, dimensions, FNV-1a and assumptions. Tests pin the 8-bit PNG output of `brick_wall` and `painted_metal` at 64 px to FNV-1a hashes recorded from the v0.4.0 code path.

**Why.** Old renders must remain reproducible byte-for-byte, while new formats need 16-bit base colour, RGBA mask maps, EXR/TIFF containers and target-specific naming. Keeping two paths is safer than bending the old one. The `exr` and `tiff` crates are pure Rust and work headless without a GPU.

**Trade-off.** Two export paths and two manifest formats exist (`glaze-maps` for render/batch/MCP `glaze_export`; `glaze-export` for `glaze export` and the editor Export panel). Docs explain the difference. `glaze export` writes no previews; the editor panel can add tiled/lit previews on top.

## D29. Colour space applied per map on export, with legacy render left alone

**Decision.** Glaze stores base colour already sRGB-encoded and data maps linear. `--color-space auto` writes base colour unchanged as sRGB, encodes AO linear→sRGB, and leaves height/normal/roughness/metallic/ORM unchanged as linear. `--color-space linear` decodes base colour sRGB→linear; `--color-space srgb` encodes linear data maps. Conversion uses the standard piecewise sRGB curve. The conversion is applied to the f32 raster before quantising to 8/16-bit or writing float EXR. No ICC profile is embedded; the manifest and material descriptions record the per-file colour space.

**Why.** The requirement is that engines get base colour and AO as sRGB and data maps linear by default, with an explicit override; the internal base colour is already sRGB, so the default base-colour bytes stay identical. Applying conversion before quantisation avoids banding and gives exact deterministic values for the conversion tests. Leaving the legacy `glaze render` AO linear keeps v0.4.0 byte-identical, so the docs call out the difference explicitly.

**Trade-off.** `ao.png` from `glaze render` and standalone AO from `glaze export --color-space auto` use different encodings; the packed Unity mask and ORM keep linear AO deliberately because those containers are sampled as linear data. PNG/TIFF/EXR have no embedded profile, so import settings must match the manifest.

## D30. Target naming and packing assumptions, stated instead of guessed

**Decision.** Targets: `generic` canonical names with `--normal`; `unity` uses `T_<Name>_BaseColor`, `_Normal` (OpenGL), `_Height`, `_ORM` and a packed RGBA `_MaskMap` in HDRP layout (R=metallic, G=AO, B=detail mask 0, A=smoothness=1−roughness), plus standalone `_Roughness`/`_Metallic`/`_AO` when selected; `unreal` uses `T_<Name>_BC`, `_N` with DirectX green flip, `_ORM` (R=AO, G=roughness, B=metallic), `_H` and optional individual maps; `gltf` uses `<name>_baseColor`, `_normal` (OpenGL), `_orm` (R=occlusion, G=roughness, B=metallic), `_height`, optional `<name>.gltf`; `usd` writes `<name>.usda` ASCII `UsdPreviewSurface` always (and honors `--material`) referencing the exported textures by relative path. Unity has no standard mask-map height channel, so height is separate and this assumption is documented. Every report/manifest lists the assumptions.

**Why.** Engines disagree on normal convention and channel packing; choosing common conventions and writing them down is more honest than claiming universal compatibility. Using one ORM texture for glTF occlusion and metallic-roughness is the glTF 2.0 convention. Separating height keeps Unity's mask map compatible with HDRP's mask layout.

**Trade-off.** Unity URP users must set the mask texture role and import flags by hand; Unreal gets no `.uasset`/material instance; no FBX/OBJ/mesh is written. The files were not opened in real Unity, Unreal or USD tools in this environment, so compatibility is limited to the documented layout and Glaze's own tests.

## D31. Portable material descriptions and a starter-project `glaze import`

**Decision.** With `--material`, the glTF target writes a glTF 2.0 JSON (`asset.version "2.0"`, one material with pbr factors 1.0 and texture references, textures/images/samplers, an empty node and `extras.glaze` notes). The USD target writes an ASCII `UsdPreviewSurface` `.usda` with `UsdUVTexture` shaders and relative `@file@` references. `read_material_description` parses these Glaze-generated files (glTF via `serde_json`, USDA via a small line-based reader); `glaze import` creates a valid format-v2 `.glaze` project using the starter graph at 512 px, with the imported material name and a description recording source format, texture names and factors. It does not decode textures or build a node graph from them. Tests round-trip glTF and USD through the reader and `glaze import`, plus CLI and MCP paths.

**Why.** The round trip is tested for Glaze's own material documents rather than merely claimed, without adding a texture-loading node in a milestone that is about export rather than new nodes. Using `serde_json` avoids a new JSON dependency and keeps glTF output deterministic. A full USDA parser or `usd` crate would be heavy for a small material description and would still not be a USD host.

**Trade-off.** The reader is not a general glTF/GLB/USD importer, and the imported starter project keeps texture references in metadata rather than wired into the graph. A future image-texture node can complete the import path.

## D32. v0.5.0 scope, verification limits and tooling

**Decision.** v0.5.0 adds four MCP tools (`glaze_list_export_targets`, `glaze_export_interchange`, `glaze_read_material`, `glaze_import_material`; 26 total), `glaze export`/`glaze import`, the editor Export interchange panel, and the layered export preset `engine_trim` (thirteen presets). The showcase script adds the `engine_trim` preset renders and `editor-export-panel.png` (39 preset renders, 27 node renders, 9 editor screenshots, 13 map sets, 75 top-level PNGs); the showcase workflow stays upload-only with `permissions: contents: read`. The GLB material preview with mesh and the channel packing editor from the original v0.5 sketch are not shipped and are listed in the CHANGELOG known limits and roadmap. Tests run without a GPU (102 tests on the benchmark VM) and include EXR read-back, colour-space values, packing, material parsing/round trip, byte determinism and unchanged v0.4.0 PNG hashes. Export timings and the editor remain measured only on the same software-Vulkan VM.

**Why.** The release must be honest about what was verified. Export files are checked with independent crates and Glaze's reader, but no Unity, Unreal or USD application was available on the VM, so engine compatibility is not claimed. Keeping the showcase upload-only avoids the v0.3 commit churn from llvmpipe differences.

**Trade-off.** No real engine import verification, no hardware GPU timing, no macOS/Windows run on real machines, unsigned binaries; `glaze export` has no batch op (use shell scripts or existing render batch for legacy sets). The new format crates increase the binary size; release workflow and archive smoke tests cover them.

## D33. The GPU compute path is a scoped, opt-in path with the CPU as reference and default

**Decision.** v1.9.0 adds `glaze_render::compute` with wgpu compute kernels for 14 built-in node types and read-back of the material node's seven maps. It runs only for graphs made entirely of those nodes (the supported presets `enamel_paint`, `marble`, `velvet` and `examples/materials/animated_ceramic.glaze`) at up to 2048 px, with no layer stack, no group nodes, no extra channel nodes and no connected `material.normal` input. Everything else falls back to the CPU path with a stated reason. `EvalDevice { Auto, Cpu, Gpu }` selects the policy: `Auto` (default, and `GLAZE_EVAL_DEVICE` default) uses the GPU only for a non-software adapter and a supported graph; `Cpu` always uses the CPU; `Gpu` prefers the GPU and accepts a software adapter while labelling it `software: true`.

**Why.** The CPU path has years of byte-identical golden tests and covers every node, layer and group. Porting the full evaluator to WGSL in one release would either delay the feature or ship unverified kernels. A scoped path with an explicit support check, a named fallback reason and a published tolerance (float <= 1e-5, 8-bit <= 1/255; observed one f32 ULP and 0/255 on llvmpipe) gives users a real GPU option without risking map changes on the default path. Requiring a non-software adapter for `Auto` follows the measured reality: on the only adapter available for this release (Mesa llvmpipe, software Vulkan) the GPU compute path was 1.36x to 1.79x slower than the CPU path on the same host. Explicit `Gpu` still lets a user or CI run the GPU path on a software adapter and see that label.

**Trade-off.** Most real graphs (layers, groups, shapes, masks) stay CPU-only on the GPU setting and report why. Hardware GPU acceleration is implemented and tested for numeric agreement, but not measured on GPU hardware in this release. The GPU path's 2048 px cap and 12-storage-buffer material kernel are implementation limits, not format limits.

## D34. Flattening embeds the stack in a `baked_material` node instead of losing it

**Decision.** Flattening a layer stack produces one new built-in node type `baked_material` (PBR category, seven outputs like `material`, no inputs). Its `stack` text parameter holds the serialized `.glaze` project of the whole stack (base material, layers with mask/opacity/mute/solo/mode, and their nodes), limited to 4,000,000 characters. The flattened project keeps the base material's node id, drops all other nodes, connections, layers, groups and animation, validates strictly, and is evaluated by re-running the embedded stack. `layers::flatten_layer_stack` is shared by the CLI (`glaze layer flatten`), MCP (`glaze_flatten_layers`) and the editor (`Editor::flatten_layers`, one undo step).

**Why.** Byte-identical maps are the requirement. Compiling every blend mode and mask into a separate WGSL/CPU program would duplicate the layer evaluator and could drift; embedding the stack and re-evaluating it through the same code guarantees identical maps at every size, keeps the stack readable for later un-baking, and makes saving/reloading a flattened file behave exactly like the live project. A text parameter reuses the existing param validation, JSON format and editor inspector instead of adding a new top-level project field or a second file format. Keeping the base material id keeps references in reports and tools stable.

**Trade-off.** A flattened project is larger than the live stack (the stack JSON is stored once inside the node), animation tracks that pointed at replaced nodes are cleared (reported as `animation_cleared`), and there is no un-flatten command. Nested stacks are guarded to depth 8. Layer stacks still evaluate on the CPU even when `--device gpu` is requested.

## D35. v1.9.0 scope, repository description and verification limits

**Decision.** v1.9.0 adds the GPU compute path and layer-stack flatten end to end (core, render, CLI, MCP, editor settings and Layers panel with Primer tokens and Octicons `cpu-16`, `sync-16`, `project-16`, `container-16`), regenerates NODES (92 nodes) and MCP (58 tools), and updates the GitHub repository description to name 58 tools and the product kind. The benchmark `scripts/bench_v190.sh` measures CPU against GPU on the same host at 1024 and 2048 px for four graphs and commits `benchmarks/v190.json`; the measured GPU rows are software Vulkan (llvmpipe) on a host with no GPU, so the release states that the GPU path is slower there and makes no hardware GPU claim. No competitor claims are made and no website repository is touched.

**Why.** The release bar requires honest, reproducible numbers on a named host and adapter, and a default that users can trust. Making CPU the default and Auto exclude software adapters keeps every existing map byte-identical while still shipping a working, tested GPU path. Naming the adapter and host in the release notes, PERFORMANCE and BENCHMARKS lets anyone judge the applicability of the numbers.

**Trade-off.** Hardware GPU speed remains unverified; cross-project plugin packs, a distributed render queue, free-form group editing, a licensed Mona Sans bundle and the curve/path gaps in NODES.md remain open.


## D36. Plugin packs: one v2 manifest, separate state file, all-or-nothing install

**Decision.** `glaze-pack` stays a single strict manifest and bumps to `PACK_VERSION = 2`
(accepting 1 and 2). Plugin specs are referenced by relative `spec` paths and must match
the manifest plugin id. Enabled/disabled state lives in `<library>/pack-state.json`
(`{"disabled":[...]}`) rather than inside pack folders, so installed pack bytes are never
rewritten by a toggle. `install_pack` validates the manifest, presets, plugin specs and
plugin/node id conflicts with every other installed pack before it copies anything.

**Why.** A pack must remain a portable folder that can be zipped, copied and installed
elsewhere; keeping state outside the folder keeps pack contents deterministic. Checking
conflicts before the atomic folder swap gives a clear failure reason and guarantees that
bad or conflicting packs change nothing, as the release requires. Rejecting v1 manifests
with `plugins` avoids ambiguity about whether a v1 reader should load them.

**Trade-off.** Conflicts with loose folder-local plugin specs in the default plugins
folder are not checked at install time (the registry reports duplicate ids as issues).
Disabling a pack does not rewrite projects that already use its plugin nodes.

## D37. Nested exposed parameters: format v4 instead of overloading v3

**Decision.** `.glaze` `CURRENT_VERSION` becomes 4. v4 permits exposed group parameters to
target nested group instances, forwarded through expansion (`overrides` merge into the
nested instance's effective parameters). v1-v3 files migrate losslessly in memory and save
as v4; v3 files with nested-target parameters remain invalid.

**Why.** Forwarding nested parameters changes expansion semantics, so a v3 reader that
accepted the same document could silently mis-evaluate it. A version bump makes older
builds reject the file with the upgrade message (`E_VERSION`). The schema shape does not
change, only a validation rule, which keeps migration trivial and lossless.

**Trade-off.** Every save after v2.0.0 writes v4, so v1/v2/v3 fixtures are no longer
byte-identical after migration (only the version field changes for v3); the tests pin the
v4 canonical form instead.

## D38. Queue as its own module, sequential and state-per-job

**Decision.** The render queue is a new `glaze_core::queue` module with its own strict
`glaze-queue` v1 file and `glaze-queue-state` state file, separate from the batch farm
(`glaze batch`) though it reuses `batch::execute_job`. It runs sequentially, writes state
atomically after each job, and resumes any recorded `ok` job whose output files still
exist with the same size. Exit codes: 0 all ok, 2 failed/cancelled/pending, 1 usage or
validation.

**Why.** A queue is ordered, stop-and-continue work, while the batch farm is parallel
one-shot work with a report. Reusing the job executor keeps export behaviour identical
(targets, formats, maps, material files) without duplicating export code. Writing state
after each job bounds lost work to one job and makes resume deterministic; verifying
output size avoids reusing truncated files.

**Trade-off.** Execution is sequential (no parallel workers inside a queue file) and
there is no distributed queue server, leasing, heartbeat or worker authentication. Those
remain open roadmap items.

## D39. v2.0.0 scope, verification and hardware limit

**Decision.** v2.0.0 ships cross-project plugin packs, free-form group editing with
format v4, and the resumable render queue end to end in core, CLI (30 top-level commands),
MCP (63 tools) and the editor panels with Primer tokens and Octicons only. The benchmark
`scripts/bench_v200.sh` measures real CLI wall times on the current host and writes
`benchmarks/v200.json`; the release states honestly that all numbers come from the
software Vulkan VM `p025s2ywg0` with no hardware GPU. No website or other repository is
touched.

**Why.** The release bar requires honest, named-host numbers and no unmeasured speed or
competitor claims. Keeping the queue and CLI paths CPU-only means the numbers do not
depend on a GPU, while the editor screenshots still need a Vulkan adapter (llvmpipe on
this VM).

**Trade-off.** Hardware GPU behaviour and timing remain unverified; the distributed queue,
Mona Sans bundle and curve/path gaps stay open and are listed in ROADMAP.


## v2.1.0 decisions

- **Distributed queue protocol.** A single TCP socket with newline-delimited JSON messages is enough for a worker registry and tile dispatch: `Hello`/`Welcome`, `Task`, `Result`, `Shutdown`. The coordinator is the only writer of state and output files. `glaze queue run --workers N` starts N local worker child processes so the same protocol is exercised on one machine; `glaze queue worker --coordinator ADDR` joins remotely. No authentication/TLS is provided and the coordinator should listen on a trusted network address.
- **Pixel tiles and honest work.** Each job is split into 2x2 pixel tiles; there is no regional graph evaluator, so a worker evaluates the material and returns the pixels for its tile, then the coordinator assembles all maps and calls the existing exporter. This is real distributed rendering and real tile hand-off, but it is not a claim of linear speedup; measured wall times are reported side by side on the named VM only.
- **Dropped workers.** A worker disconnect puts its unfinished tile back at the front of the queue and increments `requeues`; when no workers remain the coordinator waits `GLAZE_QUEUE_WORKER_TIMEOUT_MS` (default 15 s) for a new worker before failing unfinished jobs with a clear reason. State is written after every finished job so `--resume` works after a full stop.
- **Pack safety.** Verification is a pure check (`verify_pack_folder`) used by `glaze packs verify`, MCP `glaze_verify_pack`, the Packs panel and `install_pack` before any copy. Limits are 8 MiB per file, 64 MiB per pack, 512 files; duplicate ids are rejected across all entry kinds; symlinks, path traversal, non-UTF-8 text, invalid image signatures and unsupported binary files are refused with every reason listed.
- **Curve/path closure.** `bezier_curve`, `curve_spline`, `path_gradient` and `path_scatter` close the curve and path gaps recorded in `docs/NODES.md` using the existing eight node-library categories and tab order. Larger gaps (full graph iterators, the rest of the shape library, mesh AO, pixel scripting, 3D/volumetric nodes, `.sbs`) stay open and are listed honestly in NODES/ROADMAP.
- **Benchmark harness.** `scripts/bench_v210.py` (wrapped by `scripts/bench_v210.sh`) runs each measured command in a fresh helper process and reads peak RSS with Linux `getrusage(RUSAGE_CHILDREN).ru_maxrss`, so peak memory is measured per command rather than guessed; results go to `benchmarks/v210.json` and a Markdown table with hostname and CPU count.

## v2.2.0 decisions

- **Iteration as an embedded graph.** `graph_iterate` stores a serialized `.glaze` project in a text parameter rather than adding a new graph structure to the format. The embedded graph uses the reserved `graph_input` node as its feedback input; the evaluator runs it up to 32 times and passes the previous result into `graph_input`. Text is limited to 2 MB and nesting to depth 8. This keeps `.glaze` format v4 unchanged, makes iteration visible in the editor inspector, and lets CLI batch and MCP use the feature through normal evaluation. The trade-off is that iteration is explicit nested graphs, not a new loop construct in the graph editor.
- **Shape primitives in the existing Generator tab order.** The twelve new shapes (`shape_ellipse` through `shape_heart`) use the existing shape-node pattern and category so the palette stays consistent with the big tools' basic shape list. They share one primitive rasteriser (`eval_shape_primitive`), which keeps parameters, edge softness and tiling uniform.
- **Height-field mesh AO scope.** `mesh_ao` builds a tile-wrapped height-field mesh from its height input and computes horizon-sampled ambient occlusion with radius, strength and sample controls. The release documents plainly that this is not AO for arbitrary imported 3D mesh files; no mesh import format exists in Glaze. The trade-off is honest scope: the node delivers usable material AO without claiming a mesh baking pipeline.
- **Bounded per-pixel scripting.** `pixel_script` uses a small hand-written interpreter in `crates/glaze-core/src/script.rs` with no dynamic code, pointers, arrays, file or network access. Limits (4096 chars, nesting 48, 512 statements, 256 loop iterations per pixel) bound worst-case work; parse errors are validation errors on the `script` parameter and runtime errors are attached to the node and parameter so every UI surface can link to them. The trade-off is a small language without arrays or vector types, chosen for safety and clear errors.
- **Queue shared secret first, optional TLS second.** The shared secret is compared in constant time before a worker registers; a wrong or missing secret gets a `Refused` message with reason `invalid shared secret` and no task is sent. TLS is opt-in with pure-Rust rustls 0.23 + rcgen (no OpenSSL/system dependency) and an explicit CA/name check on workers; local workers inherit the secret and CA through environment variables so the secret is not in process arguments. Defaults stay plain TCP for backward compatibility. Documented limits: plain mode sends the secret in clear text; TLS encrypts credentials, task JSON and tile pixels in transit; state/output files at rest are unencrypted; no worker authorization beyond the shared secret, no cert rotation/revocation and no client certificates.
- **UI panels for the new authoring tools.** New `script`, `volume` and `iterate` views give each v2.2.0 area a focused workspace instead of crowding the node inspector. A canvas `ERROR` badge plus inspector banner and error list make scripting errors visible where the node is. All panels use Primer tokens, Octicon SVGs and light/dark variants; the new screenshots were generated from the real `glaze-app` under Xvfb at 1440x900 and checked above the fold.
- **Benchmark honesty.** `scripts/bench_v220.py` measures each command in a fresh helper process and reports wall time and peak RSS. Rows cover sequential/1-worker/2-worker/TLS+secret/resume queue, pack verify and 256 px CPU renders of both new example materials. The TLS+secret row uses a generated self-signed certificate and redacts the secret in `benchmarks/v220.json`; the small 4-job queue is slower with 1 worker and TLS than sequential, and that result is reported as measured rather than hidden.

## v2.3.0

- **Mesh AO keeps both modes.** `mesh_ao` defaults to `mode=height_field` (the v2.2 fast path, so existing projects and tests are unchanged) and adds `mode=mesh` with `mesh_path`, `distance` and `bias`; the `height` input is optional in mesh mode. The OBJ importer supports `v`, `vt`, `vn`, `f` (negative and polygon faces) and planar UV fallback; FBX is not supported because the workspace has no FBX importer.
- **Distance outputs both values.** `distance` exposes `out` (wrapped distance falloff) and `angle` (nearest-edge direction) from the same wrapped pass. `splatter_circular` is a Generator because it creates content without an input; the other filter nodes are Operations/Filters.
- **Engine presets use real layouts.** Unity MetallicSmoothness packs R=metallic, G=AO, B=detail 0.5, A=1-roughness so one RGBA map serves URP (R/A) and HDRP MaskMap; Unreal uses DirectX normal with green flipped; glTF uses OpenGL normal. `attach_preset_mesh` runs in CLI/MCP/UI after `glaze-render`'s `export_mesh_obj` because `glaze-core` cannot depend on `glaze-render`.
- **Displaced mesh is on by default for presets.** `glaze preset` writes the OBJ + MTL and records it in `preset.json` unless `--no-mesh` is passed; MCP `mesh` defaults to true. This satisfies "also export the displaced mesh next to the maps" without a second command.
- **Queue priority and heartbeats.** Priority is -100..100 with default 0 and highest-first scheduling; stale timeout is `GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS` default 5000 ms. `drain_queue_file` reuses intact ok jobs and stops local workers when the queue is empty. Queue files/state and job inputs/outputs at rest remain unencrypted; this is stated in CLI, MCP, UI and docs.
- **Benchmark VM name is the measured hostname.** The v2.3.0 runs executed on VM `goooxv2034` and all docs name that VM and its measured numbers only.

## v2.4.0

- **Bake before FBX and `.sbs`/`.sbsar`.** Per the owner decision, v2.4.0 ships texture-set bake from the material graph first; FBX import and native `.sbs`/`.sbsar` support stay open questions and are not faked with another format.
- **Lossless stays the default.** PNG output is 8-bit lossless and EXR uses the `exr` crate default `FAST_LOSSLESS` (half-float, 64x64 tile blocks, RLE). Both formats are written by default (`both`), and every report lists real byte sizes and measured timings.
- **Bake is a separate command and tool, not an export preset.** `glaze bake`, `glaze_bake_texture_set` and batch `bake` fields produce a standard five-map texture set independent of the engine-specific packing of `glaze preset`; this avoids mixing Unreal/Unity/glTF packing with raw PBR maps.
- **Queue auth token is separate from the shared secret.** The shared secret authenticates the worker registration; the auth token is an additional constant-time token checked before any task is sent, with refusal reason `invalid auth token`. Retry/backoff uses exponential delays capped at 2000 ms, and a clean shutdown never reconnects. Queue data at rest and plain-TCP traffic stay unencrypted and this is stated in every surface.
- **CI screenshot guard instead of another runner pin.** The root cause of the intermittent SIGSEGV was not isolated to one line, so `scripts/capture-shot.sh` retries after a signal or invalid PNG output up to a fixed cap and fails loudly on persistent crashes. `scripts/test_capture_guard.sh` tests the guard, CI runs the test and all screenshot captures use the guard; the runner pin is not used as the fix.
- **Benchmark VM name is the measured hostname.** The v2.4.0 runs executed on VM `nei3k2ikg0` and all docs name that VM and its measured numbers only.

## v2.5.0

- **Image node reads raw files and converts at sampling.** `image_input::load_image_file` decodes PNG (8/16-bit), TIFF (8/16-bit) and EXR (half/float) into raw 0..1 RGBA samples and records format, bit depth, sample type and channel count. `evaluate_image_node` samples with wrapped (tile) or clamped bilinear filtering; `color_space=srgb` passes RGB through unchanged while `linear` converts linear light into Glaze's sRGB-encoded colour space. The `gray` output is always a linear Rec. 709 luma. Relative paths resolve from the current working directory (consistent with `mesh_ao`), an empty path renders a neutral grey placeholder and a missing file is a clear evaluation error. FBX is not an image format and is not supported.
- **Channel pack is a top-level document field, not a node.** Format v5 adds `channel_pack` with `enabled`, `bit_depth` (8/16) and four `{source, invert}` channels. Sources are canonical maps or `node:port` graph outputs; empty sources use constants (0 in R/G/B, 1 in A). Keeping it top-level means the pack survives graph edits, is saved in the document and is available to every export path without extra wiring.
- **Packed exports reuse the existing targets.** `packed` is an additional map key handled by `export_target` and `planned_file_names`; targets write `packed.*`, `T_<Name>_Packed.*` or `<name>_packed.*` with RGBA channels and record `role: "packed"`. CLI/MCP/batch/queue/editor add it automatically when the pack is enabled. `MaterialMaps` gained an optional `packed` image filled during evaluation; `export_target` rejects `packed` with a clear error when no enabled pack exists.
- **Bake to mesh UVs rasterises OBJ UV triangles; no FBX.** `mesh_uv_bake::bake_mesh_uv_with_paths` rasterises the target OBJ's UV layout (image row 0 is OBJ `v = 1`), samples the five material maps with wrapped bilinear filtering, dilates islands by iterative 8-neighbour padding up to `padding` pixels and records measured coverage (`coverage_percent`, covered/dilated pixels). Normal maps are encoded in a per-face tangent frame (`T = dP/du`, `B = cross(N, T)`, `N` from winding); mirrored UV islands (negative UV determinant) flip green. An optional low-poly cage OBJ adds simple high-to-low projection: rays start at cage surface points offset by `cage_offset` along the cage normal and travel inward to the nearest target triangle, taking that triangle's UV and tangent frame; misses are counted and lower the coverage percentage. FBX import stays open and unsupported.
- **Import wires texture references into image nodes.** `interchange::import_material` resolves every recorded texture path against the description file folder, creates `image` nodes (sRGB for base colour, linear for data maps), wires them into the material node and unpacks a packed ORM texture with a `channel_split` node (R = AO, G = roughness, B = metallic). Missing required maps fall back to uniform constants. Imported projects validate and evaluate instead of being an inert starter graph.
- **Format v5 with lossless migration.** `CURRENT_VERSION = 5`; v1-v4 files load losslessly and save as v5, and only v5 may declare `channel_pack`. Tests cover v4 -> v5 canonical migration, rejection of a newer version and lossless round trips.
- **Benchmark VM name is the measured hostname.** The v2.5.0 runs executed on VM `nei3k2ikg0` and all docs name that VM and its measured numbers only. No speed comparison with other tools is made.


## v2.6.0 decisions

- **Plugin packs are packs, not a second format.** Plugin specs stay declarative JSON
  files inside a pack folder (`plugins/<spec>.json`), listed in `pack.json` under
  `plugins`; the pack manifest version stays 2 with an optional `pack_version` field.
  The plugin registry (`pack_registry`) is derived from the installed packs plus the
  plugins folder, not stored as a separate database, so there is no second source of
  truth. `pack-state.json` gains `sources` and `versions` maps only to remember each
  pack's install provenance; packs installed before v2.6.0 report `unknown`.
- **Deterministic pack export.** Export copies data files in sorted relative path order
  and writes a canonical `pack.json` sorted by id, then verifies the result with the
  install checks. Two exports of the same pack are byte-identical, which lets packs be
  diffed, cached or checked into version control. Import never rewrites the source
  folder; it validates and installs a copy.
- **Skip reasons instead of a hard failure at load time.** A plugin spec that cannot
  load (disabled pack, duplicate plugin id already loaded from the plugins folder or an
  earlier pack, invalid spec) is skipped with a reason in the registry; pack install
  still rejects invalid packs strictly. One bad or conflicting installed pack cannot
  take down every other plugin in the editor or CLI.
- **Image paths are relative to the project file, with cwd fallback.** The project
  folder is stored in runtime-only `Project.base_dir` (never serialized) so `.glaze`
  stays format v5; there is no new format field and no migration step to run. Load
  resolves relative paths against the project folder first, then the working directory,
  so existing projects and command-line use keep working.
- **Lossless save rewrite.** Save rewrites an absolute image path to relative only when
  the image lives inside the output folder (or a subfolder); paths outside the project
  folder stay absolute. Both resolve to the same file, saving is idempotent, and an
  image outside the project folder is never silently broken by a `..` path.
- **Per-run decode cache, not a cross-run cache.** Image files are decoded into one
  cache shared by every image node of one evaluation run (including baked material
  stacks and `graph_iterate` subgraphs); the cache is dropped when the run ends so an
  edited or replaced image file is always re-read on the next run. `glaze eval --json`
  reports `image_decodes` and `image_cache_hits`.
- **Layer flatten is one operation already shipped; v2.6.0 proves it.** `glaze layer
  flatten`, `glaze_flatten_layers` and the editor Layers panel action all call
  `layers::flatten_layer_stack`. v2.6.0 adds byte-for-byte tests through rendered maps,
  exported PNG files and a benchmark `diff -r` instead of adding a second flatten path.

## v2.7.0 decisions

- **Streaming takes material outputs instead of cloning them.** `resolve_material_node`
  cloned every material map, so the streaming evaluator held each final map twice in the
  output map and in `MaterialMaps`. In streaming mode the base material node and each
  layer material node are now removed from the output map with
  `resolve_material_node_take`; any pinned outputs left after layer blending are cleared
  before export. Graphs with channel nodes, output markers or an enabled channel pack
  keep the existing clone path, so channel overrides and pack sources still see every
  output. This keeps one live buffer per map with no change to evaluation order or values.
- **The tiled preview is written row by row.** `preview_tiled.png` used to build a
  8192x8192 f32 `Image` with `tiled(2)` and encode a full RGB byte buffer. It is now
  streamed one output row at a time through `png`'s `StreamWriter`
  (`write_tiled_preview_png`). The pixels are identical to direct tiled encoding (a unit
  test decodes both and compares); single-pass and streaming renders use the same writer,
  so the file hash is identical between them. The PNG chunk layout differs from the old
  one-shot encoder, which is fine because the file is a preview, not a data map.
- **The memory report is explicit, with honest scope.** `MemoryReport` reports
  deterministic fields from evaluation (mode, released and retained buffer counts, final
  map bytes) plus `peak_rss_kb`, documented as the Linux process high-water RSS
  (`VmHWM`), not a per-evaluation counter, and `None` on other systems. CLI render,
  export, preset and eval print or emit it; the editor Settings panel shows the policy and
  current process peak RSS.
- **Batch panel controls use real dialogs and validation.** Browse uses `rfd` (already
  used by the app) for the job file and log folder; Default clears the custom path to
  `batch-logs/` next to the job file. Start validates that the job file exists and that a
  custom log folder is not a file before spawning the worker, and the panel shows the
  resolved log folder and resume plan so the editor exposes exactly what `--resume` and
  `--logs` do in the CLI/core.
- **Image help text is corrected at the source.** The v2.6.0 slip was one sentence in the
  Image panel details box. The other audit hits are valid: `mesh_ao`/OBJ mesh paths still
  resolve from the working directory, the v2.5.0 entry is a historical record, and the
  v2.6.0 changelog, NODES, CLI and image_input doc already describe project-folder-first
  resolution.


## v2.8.0 decisions

- **Final maps are composed from rows; material subgraphs are evaluated one at a time.**
  Keeping every pinned material output in RAM made peak RSS at 4096 px depend on the
  number of materials, not on the final maps. v2.8.0 evaluates each material node's
  ancestor subgraph separately (`evaluate_focused_material`) and immediately spills its
  seven outputs to temporary row files (`SpillSession`), so only one material subgraph is
  live at a time. `StreamedMaps` reads rows from those files or from memory and builds
  each canonical and packed row with the exact `layers::blend_layer_into` /
  `channel_pack::render_channel_pack` arithmetic. The shared upstream nodes are
  recomputed per subgraph when present; outputs are deterministic for the same seed and
  resolution. Graphs with channel nodes, output markers or an enabled channel pack keep
  the single-pass spilled-output path. Output bytes are unchanged and pinned by SHA-256
  against the v2.7.0 goldens.
- **The streamed PNG writer mirrors the one-shot encoder byte for byte.** `png` 0.17.16
  uses `fdeflate` (`Compression::Fast`), the `Sub` filter, the `78 01` zlib header and one
  IDAT for the one-shot data maps. The row writer feeds filtered rows into
  `fdeflate::Compressor` one at a time, adds `crc32fast` CRCs and writes a single IDAT,
  while the tiled preview keeps `png::StreamWriter` to preserve its chunked bytes. This
  makes streamed PNG output identical to v2.7.0 without holding whole f32 maps.
- **The image cache is content-addressed and storage-safe.** Keys are SHA-256 of the
  source file bytes, so renames or path changes reuse entries and edits miss. Entries are
  simple `GZIC` files of raw RGBA f32 rows; corrupt or truncated entries are deleted on
  load; writes evict oldest-mtime entries to stay under the cap; `GLAZE_IMAGE_CACHE_MAX_MB=0`
  disables the cache. Clearing never touches source images. The editor and MCP expose the
  same `image_cache` functions as the CLI.
- **Cross-platform peak RSS uses the OS high-water counter.** Linux `VmHWM` (with unix
  `getrusage` fallback), macOS `getrusage` bytes converted to KiB, and Windows
  `K32GetProcessMemoryInfo` `PeakWorkingSetSize` converted to KiB are real process
  high-water values; the field stays optional and is `null` only where no OS value exists.
- **Queue resume mirrors Batch without inventing a queue log writer.** The Queue panel
  shows the resume plan state from `queue::default_state_path`, the resolved log folder
  (custom field or `batch-logs/` next to the job file), a Resume toggle and the same
  Browse/Default folder controls as Batch. The log folder is a resolved display/field;
  v2.8.0 does not add per-job queue log files.
- **Screenshots keep the established Showcase path.** Six new 1440x900 screenshots in
  both themes (`settings-cache`, `queue-resume` with a real queue state, and
  `queue-resume-default` with no previous plan) are produced by the v2.8.0 UI smoke test
  and Showcase capture block; the cache folder is populated by a real image-node eval and
  the queue state by a real queue run.

## v2.9.0 decisions

- **Streamed routing threshold.** Batch, queue and export reuse `streaming_for_resolution` (CPU at 2048 px and
  above; `GLAZE_EVAL_STREAMING=1/0` overrides) instead of a second threshold. Distributed queue jobs at or above
  the threshold run one at a time in the coordinator through the streamed batch executor so final maps are never
  assembled from tiles; smaller jobs keep tile distribution across workers.
- **Generic PNG first, materialise for the rest.** `export_target_streamed` covers the generic PNG 8/16-bit
  layout (all maps plus packed). Other targets/formats evaluate streamed, then materialise the plan and call
  `export_target`, so their output stays exactly as v2.8.0 without duplicating every engine layout.
- **Spill precedence and cleanup.** Explicit override (`--spill-dir` or editor field) > `GLAZE_SPILL_DIR` >
  system temp. A path that exists and is a file is refused before work starts. A run creates one unique
  `glaze-stream-<pid>-<stamp>` subfolder under the root; `SpillDir::drop` removes only that subfolder, so
  cleanup happens on normal drop, errors and process exit without touching other files in the root.
- **Spill totals.** Bytes are measured from the spill files written by the session; because every spill file
  lives until the session folder is removed, peak live spill size equals bytes written for a complete session.
  Both values are copied into `MemoryReport` and the most recent session publishes `last_spill_stats` for the
  editor.
- **Queue log location and content.** Queue logs are always written (one `<safe id>.log` per job) into the
  resolved folder; custom folder wins over `GLAZE_QUEUE_LOG_DIR`, which wins over `batch-logs/` next to the queue
  file. They share `batch::write_job_log` and the batch log text format, with both `document` and `project`
  lines plus memory/spill values; resume rewrites logs into the current folder and names the path in every record.

## v3.0.0 decisions

- **Incremental cache is on by default and stores node output sets per node key.** A key covers node id, type,
  compiled parameter fingerprint, connected input keys, resolution, project seed and evaluation mode. Storing
  each node's output set (not just final maps) is what lets an edit reuse unchanged branches; raw `f32` samples
  keep cached output byte-identical to a fresh render. The default cap is 1024 MiB with oldest-first pruning;
  `GLAZE_INCREMENTAL_CACHE=0` disables it for fresh benchmark timings. `glaze cache info|clear` manage both the
  image decode cache and the incremental node cache.
- **`threads_used` is the resolved effective thread count for the job, not the peak number of workers spawned.**
  Reports always carry at least 1 and reflect the explicit flag/argument, `GLAZE_THREADS`, legacy
  `GLAZE_EVAL_THREADS` or available CPU parallelism. Batch jobs with multiple workers keep `threads_used = 1`;
  queue jobs run sequentially and use the configured pool.
- **MCP thread override is per call.** The wrapper applies the optional `threads` argument before dispatching
  and restores the previous override afterwards, so one client request cannot change later requests. Every tool
  schema advertises the argument.
- **No hardware GPU claim in v3.0.0 benchmarks.** All `benchmarks/v300.json` timings are CPU wall times on VM
  `nei3k2ikg0`, with peak RSS from `MemoryReport.peak_rss_kb` and SHA-256 equality checked for all seven maps and
  `packed.png`. Optional GPU compute stays out and open.

## v3.1.0 decisions

- **Cache namespaces are per project with a per-namespace cap.** The folder id is a readable project-name slug plus
  an 8-hex FNV hash of the exact name, so similar names never collide and a second project cannot prune the first.
  `meta.json` in each namespace carries project name, cumulative hits/misses and last used UTC for the inspector.
  Legacy v3.0.0 root entries are still cleared by an unscoped clear. See [CACHE.md](CACHE.md).
- **Evaluation control is thread-local for the worker.** `with_eval_control` installs a cancel token and progress
  callback on the evaluating thread; checks run before waves and inside the worker loop, and a cancel returns
  `evaluation cancelled`. This keeps the core API unchanged for headless callers while giving the editor and export
  worker real progress and cancellation.
- **Editor uses two background workers from `live_eval.rs`:** a 128 px Preview worker with no debounce and a Refine
  worker at project resolution with a 180 ms debounce. Each stage keeps one pending slot, replaces it on a newer
  edit and cancels the running job; job ids drop stale results. Export and preset/channel export use a separate
  background worker with the same cancel/progress channel pattern.
- **Benchmarks measure the real `GlazeApp::update_ui` loop headlessly.** The VM has no display server, so
  `--bench-ui-json` runs the actual update code in an egui loop at 1440x900 paced at 60 Hz while the real refine
  worker renders 4096 px. The ladder benchmark drives the real live workers on a warmed standard-mode cache. All
  numbers in `benchmarks/v310.json` are CPU timings on VM `nei3k2ikg0`; no hardware GPU or other-tool comparison is
  claimed.


## v3.2.0 decisions

- **Prompt to graph is a deterministic recipe library, not a model.** `glaze-core/src/design.rs` uses keyword noun matching, finish adjective lists, scale and wear words, and a fixed 12-recipe table. This keeps behaviour offline, testable and byte-identical for the same prompt, seed and variant count. Unknown prompts use finish hints then character-bigram similarity to pick a closest recipe and always state that fallback in metadata, the project description and the UI.
- **Variants differ by three real graph inputs.** Each variant changes the seed (`seed + i * 1009`), cycles the primary noise family through fbm/turbulence/voronoi, and spreads the wear amount around the parsed base wear. Wear drives grime coverage, roughness, height erosion and finish mask thresholds, so variants differ in both structure and rendered appearance.
- **Generated graphs use ordinary built-in nodes.** Recipes are built from real `fbm`/`turbulence`/`voronoi`/`wave` generators, color ramps, levels, blends, ambient occlusion and `material`; every variant passes `validate_strict` before it is returned. Generated projects are ordinary format v5 `.glaze` files with canvas positions and no special runtime dependency.
- **CLI, MCP and editor share one engine.** `glaze design`, MCP `glaze_design` and the editor Design panel all call `glaze_core::design::design` and write the same file layout. The editor adds a worker that renders 160 px base-colour swatches for thumbnails and inserts variants through `Editor::mutate_project`, so Insert as new project and Replace current graph each become one undo step.
- **UI states are real.** Empty, loading, error, done and fallback are driven by the actual worker and parser results (empty prompt and invalid seed are real errors; fallback is the parser's closest-match result); screenshot flags select those states for Showcase capture.
- **Parity claims use published documentation only.** `docs/PARITY.md` was rebuilt for v3.2.0 and lists only capabilities backed by linked official documentation with the scope in the cell; unverified cells say `Unknown`, and no speed or unsupported competitive claim is made.
- **Benchmarks measure CPU wall times on the named VM.** `benchmarks/v320.json` records prompt-to-inserted-graph time in the real Editor model, CPU render time at 1024 and 2048 px, and SHA-256 equality of rerenders. No hardware GPU timing is claimed.

## v3.3.0 decisions

- **Recipes are declarative templates, not code.** `glaze-recipe` v1 specs use real built-in nodes, strict serde (`deny_unknown_fields`) and real parameter bindings (`${seed}`, `${scale}`, `${wear}`, `${resolution}`). No scripts, plugins, network lookup or executable hooks are allowed.
- **Validation is strict at every layer.** Unknown fields, built-in id shadowing, unknown ids/types/ports/params, bad ranges, cycles, unreachable/dangling nodes and non-material or multiple terminal nodes are rejected with a reason. Catalog loading records skipped files with reasons and continues; one bad file never hides valid recipes.
- **Built-ins export under `<id>-template`.** Exporting a built-in produces a loadable spec that never shadows the built-in on install.
- **Blends use the real layer system.** A second material adds prefixed nodes, a `layer_material`, a noise-driven `levels` blend mask and a normal layer entry. No fake single-graph merge and no shader trick. Unblendable prompts state the reason and fall back to the closest single recipe.
- **Batch reports hash every deterministic output.** `.glaze` projects, `design.json` manifests and renders are SHA-256 hashed and must be byte-identical on rerun. `design-report.json` holds measured wall times, so timing fields are excluded from byte comparisons.
- **Editor features stay offline and local.** Compare previews render on CPU with the existing lit preview path; saving to library reuses `save_variant_to_library` (project, thumbnail, rating) and scans the library folder. All UI uses Primer tokens and Octicons only.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain open calls for Cudic.

## v3.4.0 decisions

- **Saved graphs must round-trip exactly, so helper nodes are allowed.** The design engine leaves a pre-finish `metallic_value` node disconnected in every generated graph. Recipe template validation no longer rejects unreferenced helper nodes; it still validates every node type, parameter, connection target, terminal material, layer reference and the strict project validator. Multiple `material` nodes are accepted only when `template.layers` describes the stack, and an unreferenced base material is required.
- **Templates grew to 512 nodes and 2048 links.** A four-material blend graph has 126 nodes and 171 links; the old 64-node cap rejected saved layered graphs.
- **Exact numeric round trip uses `serde_json` `float_roundtrip`.** Without it, parsing a serialized f32 value such as `0.9200000166893005` could land one f64 ULP away. With the feature the saved literal parses back to the identical number, so parameters compare equal without fudging them to f32.
- **Save as recipe takes a literal graph snapshot.** Nodes, links, layers and the params block are stored literally; no bindings are invented. The same spec still works as a normal user recipe, and building from the saved `params` block (`build_recipe_round_trip`) gives the identical graph and renders.
- **An explicit empty name is refused; an omitted name uses the project name.** `SaveRecipeInput.name` is `Option<String>`: `None` falls back to the project name (CLI without `--name`), `Some("")` is an unnamed recipe error (the editor form passes the field contents).
- **N-way blends reuse the existing layer system and add no new evaluation code.** Every material above the base gets prefixed nodes (`layer_`, `layer2_`, `layer3_`), its own material node, a noise-driven `levels` mask node with a unique id, and a unique `blend_<recipe-id>` layer entry. Layer weights decrease by 0.07 per layer from 0.88. The existing layer stack evaluator already handled N layers.
- **Generic `trim` after a material name qualifies that material.** Prompt matching skips a `trim`/`finish`/`surface`/`accent`/`detail` keyword when it directly follows a selected material match, so `copper trim` does not add wood.
- **Recipe packs are deterministic stored-only zips.** No compression and no timestamps makes pack bytes reproducible regardless of input file order. `pack.json` and every recipe are validated before any file is written; errors use `invalid recipe pack entry "<entry>": <reason>` and a bad manifest is reported under `pack.json`.
- **Recipe packs live in the same zip helpers as other exports.** `export::zip_stored` became crate-visible and `zip_read_stored` was added with CRC checks and method/duplicate/truncation rejection. No new dependency.
- **Screenshot save-recipe state uses a temporary recipes folder.** Showcase sets `GLAZE_RECIPES_DIR` to a temp folder so capturing the Save as recipe success notice never writes into the repository `recipes/` examples.
- **Release archives include `recipes/` in all three platforms.** The release workflow stages `recipes/*.json` for Windows, macOS and Linux archives and copies them into the Linux `.deb` under `/usr/share/glaze/recipes/`.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain open calls for Cudic.

## v3.5.0 decisions

- **Variations are declarative and opt-in.** A recipe's optional `variations` block lists only `base_scale`, `scale`, `wear` and `resolution` ranges. Unknown fields, empty ranges, non-positive steps, inverted bounds and out-of-range values are rejected by the same strict recipe validator. Recipes without the block keep working; only the deterministic variation seed changes for them.
- **Deterministic PRNG without a new dependency.** Variation seeds are `(base % 1_000_001 + index * 0x9E3779B97F4A7C15) % 1_000_001`, so every seed stays inside the range accepted by built-in noise nodes. Each declared parameter samples with an FNV-1a/64-bit mix of the seed, index and parameter name, snaps to the step lattice around the base value and clamps to the declared range. `step` is used for quantisation when present; `min`/`max` alone use a continuous value.
- **`variation.json` stores relative paths.** The report keeps full output paths for callers, while the on-disk `variation.json` stores `variation-NN`-relative paths. This makes all files inside each variation folder byte-identical across reruns into a different output directory. `--resume` validates every recorded file SHA-256 and the combined output hash before skipping.
- **Seam pass rule is a real mean absolute edge error threshold.** Every exported map is wrapped and each boundary pixel is compared with its wrapped opposite (last column to first, last row to first) in RGB average absolute difference. A map passes when mean absolute error is at or below the threshold (default 0.06); the report also carries max absolute error and the percentage of boundary pixels over the threshold. This passes smooth periodic and deco-starburst renders with wide margin and fails a `custom_function` `u` ramp with mean error above 0.2. High-frequency presets can show an honest warning at the default threshold; a looser `--threshold` can be passed on the CLI or MCP.
- **Export presets live in the project, not in editor settings.** `Project.export_presets` is serialized in format v6 and omitted when empty, so v6 files from graphs without presets stay compact. Saving or removing a preset in the editor mutates the project document and marks it modified; normal Save persists it. Presets validate target, canonical format, bit depth matching format depth, size 64..=4096, unique known maps and normal convention. `glaze_apply_export_preset` evaluates the project at the saved size and calls the same `interchange::export_target` as `glaze export`.
- **Format v6 migration is lossless in memory.** v1-v5 files gain an empty `export_presets` list when parsed and save as v6. A file that carries presets while declaring version < 6 fails validation with `export_presets requires project format version 6`. No existing v5 field or render output changes.
- **Seam row and status layout.** The status bar reserves room for the seam control and right-hand status cluster so long messages truncate instead of overlapping. The seam control is a focusable button with an Octicon and opens a details popover; Escape closes it.
- **Showcase commit message reads the crate version.** `.github/workflows/showcase.yml` reads `version` from the workspace `Cargo.toml` and commits `chore: v<version> screenshots`, so future releases cannot carry a stale message.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain open calls for Cudic.

## v3.6.0 decisions

- **One strict curve parser shared by every surface.** `glaze_core::color::parse_curve` no longer sorts points silently. It validates in order and reports the 0-based index for unsorted x, duplicate x, malformed values and outside-0..1 values; `parse_point` applies the same rule to single Bezier handles. `glaze_core::nodes` maps each curve/path/handle parameter to `CurveParamKind`, and CLI, MCP and editor all validate through the same node registry path. `.glaze` format stays v6; valid old projects load unchanged.
- **Editor validation is limited to curve-family parameters on edit.** Scalar range checks stay on explicit validation/save as before, so existing workflows that surface invalid scalar values through the problems list still work. Curve, point-list and Bezier-handle edits fail immediately without changing the project.
- **Tidy is a deterministic longest-path layered layout.** Node boxes are 220x90 with 60 px column gaps, 40 px row gaps and 40 px margins; every layer starts at y=40 and ids are sorted inside a layer. The same graph always gives the same positions, a second tidy moves 0 nodes and fresh identical files produce byte-identical output. Tidy validates/cycle-checks through the project and CLI/MCP load.
- **Unused means outside every path to an output.** Outputs are `material`, `baked_material`, `channel`; a project with no output falls back to literal dead ends. The scan is read-only in the editor and sorted by id for deterministic CLI/MCP JSON.
- **Collapse reuses group creation and expose rules.** `collapse_nodes` calls `groups::create_group`, so external links reconnect through exposed ports and the result validates. The editor performs the same operation on explicit ids as one undo step, in the top-level graph or inside an open nested group view.
- **Curve drags are live edits plus one snapshot.** Dragging uses `set_param_live` several times and `commit_snapshot` once on release, so one completed drag is one undo step. Dragged x is rounded to 3 decimals and clamped between neighbours by at least 0.001 so the strict validator accepts every intermediate value.
- **Toolbar spacing and the Preset control absorb the new Graph menu.** Row 2 uses 3 px item spacing and an 84 px Preset control, fitting all controls at 1440 px and removing the pre-existing Export/Design overlap seen in the recaptured screenshots.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain open calls for Cudic.

## v3.7.0 decisions

- **One worker, one persistent evaluator.** Canvas previews run on one `NodePreviewWorker` thread that owns a persistent `IncrementalEvaluator`; jobs carry a generation id and stale results are dropped after evaluation, while pending work can be cancelled. A 70 ms debounce on the worker plus a 90 ms UI submit throttle keeps parameter drags responsive (12 submits cost 0.194 ms total vs 22.715 ms for a direct edit).
- **Preview size is per-canvas UI state, default 96 px.** 64/96/128 px and Off are in the Graph header; cards grow vertically below the port rows rather than overlaying ports or labels.
- **Histogram math is owned by `glaze_core::histogram`.** Grayscale maps use the channel, colour maps use Rec. 709 luma, values clamp to 0..1, bins are equal-width, and median is exact from sorted samples; CLI, MCP and editor all call the same functions, so the numbers match.
- **Levels input histogram is keyed by the upstream-only signature.** The signature ignores the levels node's own parameters, so dragging a handle does not recompute the input histogram; changing an upstream connection or parameter does. One snapshot is committed on drag release for one undo step.
- **Auto levels uses real input percentiles.** `auto_levels` uses its `low_percentile`/`high_percentile`; `post_levels`/`levels` use 200 px/64 px sample windows as exposed in the editor controls.
- **Histogram previews use stored final preview maps.** The preview-panel histogram is computed from the last evaluated preview map set at 32 bins and cached per preview generation, so it introduces no extra render.
- **Left out on purpose:** FBX export/import, native `.sbs`/`.sbsar`, GPU compute evaluation, Mona Sans bundle, code signing, website repositories and network/API-key dependencies remain open calls for Cudic.

## v3.8.0 decisions

- **Plain-node flatten is separate from the legacy baked flatten.** `flatten_stack` / `layer_blend` / `glaze layers flatten` / `glaze_flatten_stack` are new; `flatten_layer_stack`, `FlattenLayersReport`, `baked_material`, `glaze layer flatten`, `glaze_flatten_layers` and `Editor::flatten_layers` stay for compatibility and existing tests.
- **One `layer_blend` node per active layer.** It consumes all six base maps, all six top maps and an optional mask, so modes, opacity and masks compose exactly like the live stack; the final `material` node packs ORM. Muted layers are skipped; solo limits to solo layers.
- **Refuse rather than guess.** No layers, `baked_material` layers, invalid stacks and disconnected material inputs produce clear validation errors with no mutation; unlayered built-in and starter materials are tested for refusal and unchanged bytes.
- **Animation is cleared, not remapped.** Timeline tracks refer to replaced nodes and node ids; flattening reports `animation_cleared` in the report and notice rather than writing broken tracks.
- **Free-form edits route through `Editor::apply_view`.** Moving, connecting, disconnecting, adding and deleting in a nested view edit the definition copy; `apply_view` first merges edits to other definitions, then writes the open definition's nodes and connections, never letting the view's stale group copy overwrite edits.
- **Exposed-node deletion cleans interfaces recursively.** `groups::delete_node_in_group` removes exposed ports/params that reference the node and scrubs parent definitions and instance connections/overrides recursively; deleting the last node is refused. Terminal/output member types stay forbidden inside definitions via public `groups::is_forbidden_group_member`.
- **UI feedback.** Layers **Flatten stack** is on its own row to fit 1440 px; Group edit notices moved to the top of the Groups panel. Nested group screenshots use previews Off because group internals have no standalone output to preview.


## v3.9.0 decisions

- **Profiling lives in the evaluator, not in a parallel model.** A new `glaze_core::profile` module passes an optional collector through `evaluate_flat` and the real wave loop, timing each node's own node code. Node code, wiring, wave order and output buffers are not touched, so profiling cannot change rendered bytes; tests compare raw map hashes and PNG bytes with and without profiling at 64 and 512 px.
- **Parallel share is a formula, not a guess.** `parallel_share_percent = clamp((1 - graph_total_ms / node_total_ms) * 100, 0, 100)` when more than one thread is used and node total exceeds graph total, otherwise 0. `parallel_waves` counts multi-node waves that ran with more than one thread (0 for one thread) and `max_parallelism` is capped by the thread count. This keeps one-thread reports honestly serial.
- **Shares use summed evaluated node time.** Each node's `share_percent` divides its wall time by the summed time of evaluated nodes only. Hotspot rank is descending wall time with deterministic order as the tie-break.
- **Suggestion lines state measured facts only.** Suggestions are built from measured node/input times and direct graph connections: no inputs means own work; a cheap input (at or below 10% of node time) names a heavy node fed by a cheap input; evaluated inputs adding at least half of node time say to look upstream; all-cached inputs get a cache note; a single-node wave with at least 20% share notes that it runs alone. No optimization advice is invented.
- **Reports keep two orders.** `ProfileReport.nodes` is always in deterministic evaluation order. Sorting belongs to the editor table only; the CLI and MCP JSON stay stable across reruns apart from timing fields.
- **Map hashes are opt-in by map key.** `--map` accepts canonical keys plus `packed`; the default is all seven canonical maps. Unknown keys and a missing packed map fail with a clear error. The JSON root is the report object plus `path`.
- **Cache hits are visible and zero-cost in node time.** Cached nodes record `cached=true`, `evaluated=false`, `time_ms=0`, `share_percent=0`, and count as cache hits; warm runs show evaluated + cached = total nodes and still pin identical map hashes.
- **Editor shows the top two hotspots, the CLI/MCP keep all `--top`.** The panel fits 1280x800 with a fixed 200 px table scroll region; the top two hotspots keep the summary, hotspots, share bars and at least a few table rows visible without overlap. The full top list stays in the report. Screenshot automation runs done/sorted at 256 px with a fresh cache to show real evaluated rows, attention highlighting and share bars.
- **Background work and explicit states.** Run profile uses a worker thread and the panel has empty, working, error and done states; the UI stays responsive and errors come from the real evaluator path.


## Visual quality guide (2026-12-28)

The root `design.md` formalises the existing Primer-based UI and Octicons requirements from `docs/DESIGN.md`. It adds a mandatory visual inspection checklist without changing the theme, icon source or rendering architecture.
