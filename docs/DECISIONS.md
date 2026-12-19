# Design decisions

Short records of the choices behind Glaze v0.1.0, v0.2.0 and v0.3.0 and their trade-offs. Dates are December 2026.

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

**Decision.** Three new presets join the six existing ones: `worn_pavement` (pavement height plus edge wear, cavity, curve remap and a gradient mask), `terrazzo_tiles` (tile generator plus scattered diamond chips and fBm speckle) and `deco_starburst` (starbursts with gradient-mask-driven colour, height, roughness and metal). `scripts/build-showcase.sh` also renders one demo project per new node from `examples/nodes/` to `examples/renders/node_<id>.png`, and captures two editor screenshots for the new presets (`editor-masks.png`, `editor-scatter.png`). The showcase workflow checks the full inventory and commits renders back to main.

**Why.** The release must show the new features, not only test them. The existing presets and the golden fingerprint are unchanged so their renders and regression value stay stable.

**Trade-off.** Showcase builds take longer than v0.2.0 (nine presets plus nineteen node demos and six editor screenshots). Lit previews on llvmpipe can differ in the last bit between runs, so a showcase rerun may commit a fresh render set; those renders are demonstration output, not golden test fixtures.

## D20. v0.3.0 limits stay explicit

**Decision.** v0.3.0 keeps the v0.2.0 honesty rules: no hardware GPU was available (wgpu ran on Mesa llvmpipe, software Vulkan on CPU), no real macOS or Windows run happened, release binaries are unsigned and evaluation remains single-threaded. The new node timings in `docs/PERFORMANCE.md` are labelled software Vulkan (CPU) and are single warmed-up runs. The Linux glibc note is re-checked against the published v0.3.0 binaries.

**Why.** A benchmark or platform claim that was not measured is a defect. This release adds CPU-heavy nodes (JFA distance, histogram scan, pavement and splat loops), so measured timings matter for users deciding between 512, 1024 and 2048 px maps.

**Trade-off.** No speed-up is claimed on real GPU or Apple/Windows hardware, and multi-threaded evaluation remains a v1.0.0 roadmap item.
