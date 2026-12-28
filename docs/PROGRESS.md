# Glaze progress

Status of the v3.9.0 line. Everything listed as shipped is covered by tests in the workspace suite and, where a GPU is needed, exercised on the GitHub Actions Ubuntu runner with Mesa llvmpipe (software Vulkan). `glaze_core::VERSION` and the workspace version are `3.9.0`.

## Shipped in v3.9.0

| Item | Status | Where |
|---|---|---|
| Per-node profiling from the real CPU evaluator: `glaze_core::profile`, `ProfileReport`, `NodeProfile`, `Hotspot`, `MapHash`, wall time per node, cache hits vs evaluated, graph total, parallel share, deterministic order, top-N hotspots with measured-only suggestion lines; maps byte-identical with and without profiling at 64 and 512 px | Shipped in v3.9.0 | `crates/glaze-core/src/{profile,eval,lib}.rs`, `crates/glaze-core/tests/v390_features.rs` |
| CLI `glaze profile PROJECT [--size N] [--map M] [--top N] [--json]` (44 top-level commands) with stable report, map selection, human and JSON output | Shipped in v3.9.0 | `crates/glaze-cli/src/main.rs`, `crates/glaze-cli/tests/v390_features.rs` |
| MCP `glaze_profile_graph` with `path`, `size`, `map`, `top` default 8 (104 tools); MCP docs regenerated | Shipped in v3.9.0 | `crates/glaze-mcp/src/lib.rs`, `crates/glaze-mcp/tests/v390_features.rs`, `docs/MCP.md` |
| Editor Profiler panel: toolbar tab and `--view profiler`, background Run profile, resolution picker, five metric cards, hotspots card, sortable 7-column per-node table, share bars, attention highlight for hot nodes, empty/working/error/done states, keyboard R/1-7/Up-Down/Esc, light and dark, fits 1440x900 and 1280x800 | Shipped in v3.9.0 | `crates/glaze-app/src/{app,main}.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| Benchmarks `benchmarks/v390.json` on VM `nei3k2ikg0` (CPU only): 512 px 4-thread medians painted_metal 425.391 ms (46.58% parallel share), engine_trim 529.979 ms (46.6%), layered_stone_wall 376.782 ms (45.33%); all maps identical at 64/512 px; CLI cold/warm runs and stable reruns | Shipped in v3.9.0 | `crates/glaze-app/examples/bench_v390.rs`, `scripts/bench_v390.py`, `benchmarks/v390.json`, `docs/BENCHMARKS.md` |
| Ten new 1440x900 screenshots in both themes: `v390-profiler-done`, `v390-profiler-sorted`, `v390-profiler-empty`, `v390-profiler-working`, `v390-profiler-error`; inspected at full size | Shipped in v3.9.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Docs and release notes: PROFILING (new), CLI, API, MCP (regenerated), NODES (regenerated), USER_GUIDE, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, ROADMAP (`## v3.9.0 - ...`), `docs/releases/v3.9.0.md`; `scripts/check-docs.sh` passes | Shipped in v3.9.0 | `docs/`, `README.md` |
| Annotated tag `v3.9.0` on final main and GitHub Release with nine checksum-verified assets | Shipped in v3.9.0 | this repository; see [releases/v3.9.0.md](releases/v3.9.0.md) |

## Shipped in v3.8.0

| Item | Status | Where |
|---|---|---|
| Plain-node layer stack flatten: `layers::flatten_stack`, `FlattenStackReport`, new `layer_blend` node, `normal_from_height` helpers, final `material`, pruning, group expansion, strict validation, new node ids; byte-identical maps at 64 and 512 px for every built-in preset and starter-pack material; clear refusals | Shipped in v3.8.0 | `crates/glaze-core/src/{layers,nodes,eval}.rs`, `crates/glaze-core/tests/v380_features.rs` |
| CLI `glaze layers flatten FILE [--out FILE] [--json]` (43 top-level commands) and MCP `glaze_flatten_stack` (103 tools), legacy baked flatten kept | Shipped in v3.8.0 | `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-{cli,mcp}/tests/v380_features.rs` |
| Editor Layers panel **Flatten stack** action, one undo step, Primer notice with counts before/after, clear refusal, final material selected and preview refreshed | Shipped in v3.8.0 | `crates/glaze-app/src/{app,lib}.rs` |
| Free-form nested group editing: move, connect, disconnect, add, delete edit the definition and all instances, one undo step each, overrides preserved, strict validation, exposed-node delete cleanup, group flatten identical after edits | Shipped in v3.8.0 | `crates/glaze-app/src/lib.rs`, `crates/glaze-core/src/groups.rs` |
| Benchmarks `benchmarks/v380.json` on VM `nei3k2ikg0` (CPU only): flatten 0.402-0.655 ms, maps identical 64/512 px, CLI flatten median 2.79-5.47 ms with identical 512 px PNG hashes, four group edits 0.133 ms total with undo restore | Shipped in v3.8.0 | `crates/glaze-app/examples/bench_v380.rs`, `scripts/bench_v380.py`, `benchmarks/v380.json`, `docs/BENCHMARKS.md` |
| Eight new 1440x900 screenshots in both themes: `v380-flatten-before`, `v380-flatten-after`, `v380-flatten-refused`, `v380-group-edit`; inspected at full size | Shipped in v3.8.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Docs and release notes: LAYERS (new), GROUPS, CLI, API, MCP (regenerated), NODES (regenerated), USER_GUIDE, ROADMAP (both gaps ticked), CHANGELOG, README, DESIGN, DECISIONS, PROGRESS, PARITY, BENCHMARKS, `docs/releases/v3.8.0.md`; `scripts/check-docs.sh` passes | Shipped in v3.8.0 | `docs/`, `README.md` |
| Annotated tag `v3.8.0` on final main and GitHub Release with nine checksum-verified assets | Shipped in v3.8.0 | this repository; see [releases/v3.8.0.md](releases/v3.8.0.md) |

## Shipped in v3.7.0

| Item | Status | Where |
|---|---|---|
| Live node previews on every canvas node card: 96 px default, Graph header 64/96/128 px and Off, 70 ms debounce + 90 ms UI throttle, dropped stale jobs, loading/error/no-output/disabled states, incremental cache reuse, smooth on 120 nodes, fits 1440x900 and 1280x800 | Shipped in v3.7.0 | `crates/glaze-app/src/{node_previews,canvas,app}.rs` |
| Levels and histogram editor for `post_levels`, `levels`, `auto_levels` and other level-remapping nodes: real-pixel input histogram, black/white/gamma handles, numeric entry, Auto levels, Reset, one undo step per completed drag, plain unconnected/empty state | Shipped in v3.7.0 | `crates/glaze-app/src/levels.rs`, `crates/glaze-app/src/app.rs` |
| Real map histograms: CLI `glaze histogram PROJECT --map height --bins N [--json]`, MCP `glaze_map_histogram` (102 tools), preview-panel histogram and statistics for the selected map from real rendered pixels | Shipped in v3.7.0 | `crates/glaze-core/src/histogram.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Benchmarks `benchmarks/v370.json` on VM `nei3k2ikg0` (CPU only): 120-node previews cold 27.415 ms / warm 7.279 ms (120 cached, 0 evaluated, outputs identical), throttle avg submit 0.016 ms vs direct edit 22.715 ms, levels input histogram 0.504 ms / apply 5.651 ms, histogram 1024 px median 1255.81 ms and 2048 px median 6004.27 ms, byte-identical reruns | Shipped in v3.7.0 | `crates/glaze-app/examples/bench_v370.rs`, `scripts/bench_v370.py`, `benchmarks/v370.json`, `docs/BENCHMARKS.md` |
| Six new 1440x900 screenshot pairs in both themes: `v370-previews`, `v370-levels`, `v370-histogram`; levels editor and map histogram layout fixed after visual review | Shipped in v3.7.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Docs and release notes: NODES, CLI, MCP, USER_GUIDE, API, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, ROADMAP and `docs/releases/v3.7.0.md`; `scripts/check-docs.sh` passes | Shipped in v3.7.0 | `docs/`, `README.md` |
| Annotated tag `v3.7.0` on final main and GitHub Release with nine checksum-verified assets | Shipped in v3.7.0 | this repository; see [releases/v3.7.0.md](releases/v3.7.0.md) |

## Shipped in v3.6.0

| Item | Status | Where |
|---|---|---|
| Visual curve editor in the node inspector: drag, double-click add, right-click/Delete remove, Shift snap, Reset, presets (Linear, Ease-in, Ease-out, S-curve, Spike), arrow-key nudge, exact text entry, one undo step per drag, empty/default/edited/invalid/out-of-range states; fits 1440x900 and 1280x800 | Shipped in v3.6.0 | `crates/glaze-app/src/app.rs`, `crates/glaze-app/src/lib.rs` |
| Strict shared curve validation in CLI, MCP and editor; rejects unsorted x, duplicate x, fewer than two points and outside 0..1 with failing 0-based index; old valid projects load unchanged | Shipped in v3.6.0 | `crates/glaze-core/src/{color,nodes}.rs` |
| CLI `glaze graph tidy|unused|collapse`, MCP `glaze_graph_tidy|glaze_graph_unused|glaze_graph_collapse` (101 tools), editor Graph menu with confirmation/result dialogs and one undo step for tidy and collapse | Shipped in v3.6.0 | `crates/glaze-core/src/graphops.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Top toolbar overflow fixed at 1440 px (Export/Design overlap) after reviewing the 130 recaptured Showcase screenshots | Shipped in v3.6.0 | `crates/glaze-app/src/app.rs`, `assets/screenshots/` |
| Benchmarks `benchmarks/v360.json` on VM `nei3k2ikg0`: 41-node tidy 3.7 ms, unused scan 2.8 ms, 60-node collapse round trip 6.4 + 3.6 ms, curve-edited 256 px render 19.0 ms with 9 byte-identical files | Shipped in v3.6.0 | `scripts/bench_v360.py`, `benchmarks/v360.json`, `docs/BENCHMARKS.md` |
| Nine new 1440x900 screenshot pairs in both themes: `curve-default/edited/empty/invalid/out-of-range`, `graph-tidy-confirm/tidy-done/unused/collapse-confirm` | Shipped in v3.6.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Docs and release notes: NODES, CLI, MCP, USER_GUIDE, API, DESIGN, DECISIONS, PROGRESS, CHANGELOG, PARITY, BENCHMARKS, README, ROADMAP, `docs/releases/v3.6.0.md`; `scripts/check-docs.sh` passes | Shipped in v3.6.0 | `docs/`, `README.md` |
| Annotated tag `v3.6.0` on final main and GitHub Release with nine checksum-verified assets | Shipped in v3.6.0 | this repository; see [releases/v3.6.0.md](releases/v3.6.0.md) |

## Shipped in v3.2.0

| Item | Status | Where |
| --- | --- | --- |
| Offline deterministic prompt-to-graph recipe engine: 12 recipes, six finish adjectives, scale/wear parsing, three variants differing by seed/noise family/wear, stated closest-match fallback, strict validation | Shipped in v3.2.0 | `crates/glaze-core/src/design.rs`, `docs/PROMPTS.md` |
| CLI `glaze design "<prompt>" [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]` and 38 top-level commands | Shipped in v3.2.0 | `crates/glaze-cli/src/main.rs`, `docs/CLI.md` |
| MCP `glaze_design` and `glaze_list_design_recipes` (88 tools total) | Shipped in v3.2.0 | `crates/glaze-mcp/src/lib.rs`, `docs/MCP.md` |
| Editor Design panel (Primer tokens, Octicons only, light/dark, prompt/seed/variants, real thumbnails, empty/loading/error/done/fallback, keyboard reach, Insert/Replace with undo) | Shipped in v3.2.0 | `crates/glaze-app/src/{app,main}.rs`, `docs/USER_GUIDE.md` |
| Rebuilt parity matrix against v3.2.0 with real counts/statuses from published documentation only | Shipped in v3.2.0 | `docs/PARITY.md` |
| Tests for prompt parser, fallback, variant determinism, byte-identical CLI rerenders, MCP design tools and Design UI states | Shipped in v3.2.0 | `crates/glaze-core/src/design.rs`, `crates/glaze-cli/tests/v320_design.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| UI screenshots `design-{empty,loading,error,done,fallback,inserted}-{dark,light}` at 1440x900 | Shipped in v3.2.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Benchmark `benchmarks/v320.json` from `scripts/bench_v320.py`: prompt to inserted graph, variant renders at 1024/2048 px CPU, byte-identical rerenders | Shipped in v3.2.0 | `scripts/bench_v320.py`, `benchmarks/v320.json`, `docs/BENCHMARKS.md` |
| Docs, regenerated NODES/MCP, annotated tag `v3.2.0` and GitHub Release with nine assets | Shipped in v3.2.0 | this repo; see [releases/v3.2.0.md](releases/v3.2.0.md) |

## Shipped in v3.1.0

| Item | Status | Where |
| --- | --- | --- |
| Editor preview, refine and export off the UI thread with wave progress, elapsed time, Cancel and stale-result dropping | Shipped in v3.1.0 | `crates/glaze-app/src/{live_eval,export,app}.rs`, `crates/glaze-core/src/eval.rs` |
| 128 px preview plus one 180 ms debounced refine at project resolution reusing the shared disk cache | Shipped in v3.1.0 | `crates/glaze-app/src/{live_eval,app}.rs` |
| Project-namespaced shared incremental cache with per-namespace cap and meta, serial byte equality tests | Shipped in v3.1.0 | `crates/glaze-core/src/{eval_cache,eval}.rs`, `crates/glaze-core/tests/v310_features.rs` |
| Cache inspector panel (namespace list, Prune oldest, Clear this project, confirm, states, keyboard) and `--view cache` | Shipped in v3.1.0 | `crates/glaze-app/src/app.rs`, `docs/CACHE.md` |
| CLI `glaze cache list|prune|clear [--project NAME] [--json]` and MCP `glaze_cache_list|glaze_cache_prune|glaze_cache_clear` | Shipped in v3.1.0 | `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `docs/{CLI,MCP,CACHE}.md` |
| UI screenshots `cache-inspector-{dark,light}`, `editor-render-progress-{dark,light}`, `editor-ladder-{dark,light}` at 1440x900 | Shipped in v3.1.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Benchmark `benchmarks/v310.json` from `scripts/bench_v310.py`: UI frame time, preview/refine ladder warm vs cold, hit rate, namespace isolation, SHA-256 equality | Shipped in v3.1.0 | `scripts/bench_v310.py`, `benchmarks/v310.json`, `docs/BENCHMARKS.md` |
| Docs, regenerated MCP (86 tools), annotated tag and GitHub Release | Shipped in v3.1.0 | this repo; see [releases/v3.1.0.md](releases/v3.1.0.md) |

## Shipped in v2.8.0

| Item | Status | Where |
| --- | --- | --- |
| Fully streamed final map output: per-material subgraph evaluation, spilled material rows, row-composed canonical and packed maps, row-streamed PNG writers with byte-identical output | Shipped in v2.8.0 | `crates/glaze-core/src/{stream_maps,eval,export}.rs`, `crates/glaze-cli/src/main.rs` |
| On-disk content-hash image decode cache (size cap, clear, prune, corrupt-entry recovery), CLI `glaze cache info|clear`, MCP `glaze_cache`, editor Settings cache section | Shipped in v2.8.0 | `crates/glaze-core/src/{image_cache,image_input}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Cross-platform `MemoryReport.peak_rss_kb` (Linux `VmHWM`, macOS `getrusage`, Windows `PeakWorkingSetSize`) | Shipped in v2.8.0 | `crates/glaze-core/src/eval.rs` |
| Queue panel batch resume: plan existence caption, resolved Log folder, Resume toggle, Log folder Browse/Default, `--queue-resume`/`--queue-log-dir` | Shipped in v2.8.0 | `crates/glaze-app/src/{app,main}.rs` |
| UI screenshots `settings-cache-{dark,light}`, `queue-resume-{dark,light}`, `queue-resume-default-{dark,light}` at 1440x900 | Shipped in v2.8.0 | `assets/screenshots/`, `tests/ui_smoke.rs`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Benchmark `benchmarks/v280.json` from `scripts/bench_v280.{sh,py}`: 4096 px streamed peak RSS/wall time against v2.7.0 and image cache hit/miss timings | Shipped in v2.8.0 | `scripts/bench_v280.{sh,py}`, `benchmarks/v280.json` |
| Docs, regenerated MCP (83 tools), annotated tag and GitHub Release | Shipped in v2.8.0 | this repo; see [releases/v2.8.0.md](releases/v2.8.0.md) |

Status of the v2.7.0 line. Everything listed as shipped is covered by tests in the workspace suite and, where a GPU is needed, exercised on the GitHub Actions Ubuntu runner with Mesa llvmpipe (software Vulkan). `glaze_core::VERSION` and the workspace version are `2.7.0`.

## Shipped in v2.7.0

| Feature | Status | Where |
| --- | --- | --- |
| Memory-aware streaming and tiled output for 4096 px: material/layer outputs moved not cloned, pinned outputs cleared, 2x2 preview written row by row, normal clone skipped for OpenGL, direct colour PNG encoding | Shipped in v2.7.0 | `crates/glaze-core/src/{eval,export,image}.rs` |
| Memory report (`MemoryReport`, `process_peak_rss_kb`, `material_map_bytes`) in CLI render/export/preset/eval and Settings panel | Shipped in v2.7.0 | `crates/glaze-core/src/eval.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-app/src/app.rs` |
| Heaviest presets at 4096 px covered by tests; SHA-256 equality of every map and preview between single pass and tiled streaming where the single pass fits | Shipped in v2.7.0 | `crates/glaze-core/tests/v270_features.rs`, `crates/glaze-cli/tests/v270_features.rs` |
| Editor Batch panel resume and log folder controls: Browse job file and log folder, Default, resolved log path, resume plan, validation, resumed count in report, `--batch-resume`/`--batch-log-dir` flags; MCP `log_dir` | Shipped in v2.7.0 | `crates/glaze-app/src/app.rs`, `crates/glaze-app/src/main.rs`, `crates/glaze-mcp/src/lib.rs` |
| Image panel help text corrected (project folder first, cwd fallback); other occurrences audited | Shipped in v2.7.0 | `crates/glaze-app/src/app.rs` |
| UI screenshots `batch-resume-{dark,light}`, `image-help-{dark,light}`, `settings-memory-{dark,light}` at 1440x900 | Shipped in v2.7.0 | `assets/screenshots/`, `tests/ui_smoke.rs`, `.github/workflows/showcase.yml` |
| Benchmark `benchmarks/v270.json` on VM with 4096 heavy preset timings, peak RSS single pass vs tiled and batch resume timing | Shipped in v2.7.0 | `scripts/bench_v270.{sh,py}`, `benchmarks/v270.json` |
| Docs, regenerated MCP (82 tools), annotated tag and GitHub Release | Shipped in v2.7.0 | this repo; see [releases/v2.7.0.md](releases/v2.7.0.md) |

## Shipped in v2.6.0

| Area | Status | Where |
| --- | --- | --- |
| Cross-project plugin packs: `pack_version`, registry version/source, deterministic sorted export, strict validation with reasons, skip reasons | Shipped in v2.6.0 | `crates/glaze-core/src/{packs,plugins}.rs`, `v260_features.rs` (core/CLI/MCP) |
| CLI `glaze plugins pack-import | pack-export | pack-list`; MCP `glaze_plugin_pack_import`, `glaze_plugin_pack_export`, `glaze_plugin_pack_list` (82 tools); editor Plugins panel Plugin packs registry section | Shipped in v2.6.0 | `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Layer stack flatten proven byte-identical through rendered maps, exported PNG files and MCP tool | Shipped in v2.6.0 | `crates/glaze-core/tests/v260_features.rs`, `crates/glaze-cli/tests/v260_features.rs`, `crates/glaze-mcp/tests/v260_features.rs`, `crates/glaze-core/src/layers.rs` |
| Image node portability: project-relative paths with cwd fallback, relative on save, lossless migration, per-run decode cache with counters, missing-file error naming node and paths | Shipped in v2.6.0 | `crates/glaze-core/src/{graph,eval,image_input}.rs`, `examples/materials/v260_image_relative.glaze`, `v260_features.rs` |
| UI: Plugins panel Plugin packs section and Image panel path resolution note, Primer light/dark, Octicons only, four new 1440x900 screenshots | Shipped in v2.6.0 | `crates/glaze-app/src/app.rs`, `tests/ui_smoke.rs`, `assets/screenshots/{plugins-packs,image-relative}-{dark,light}.png` |
| Docs, regenerated NODES (122) and MCP (82), benchmark `benchmarks/v260.json`, annotated tag and GitHub Release | Shipped in v2.6.0 | this repo; see [releases/v2.6.0.md](releases/v2.6.0.md) |

## Shipped in v2.5.0

| Area | Status | Where |
| --- | --- | --- |
| Image input node: `image` loads PNG/TIFF 8/16-bit and EXR half/float, `color_space=srgb|linear`, `wrap=tile|clamp`, tileable sampling, `color`/`gray`/`alpha` outputs; CLI evaluation, MCP `glaze_set_image_path`, Image panel | Shipped in v2.5.0 | `crates/glaze-core/src/{image_input,nodes,eval}.rs`, `v250_features.rs` tests, `crates/glaze-app/src/app.rs`, `examples/materials/v250_image_input.glaze` |
| `.glaze` format v5 with lossless v1-v4 migration; `channel_pack` saved in the document | Shipped in v2.5.0 | `crates/glaze-core/src/{graph,channel_pack}.rs`, `docs/FORMAT.md`, v250 tests |
| Channel pack: up to four sources (maps or `node:port`), per-channel invert, 8/16-bit, preview, packed export through all targets, CLI `glaze channel-pack`, MCP tools | Shipped in v2.5.0 | `crates/glaze-core/src/{channel_pack,interchange}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `examples/materials/v250_channel_pack.glaze` |
| Bake to mesh UVs: OBJ UV raster, padding and island dilation, per-face tangent normals, coverage report, optional low-poly cage projection; no FBX | Shipped in v2.5.0 | `crates/glaze-core/src/mesh_uv_bake.rs`, CLI `bake-mesh`, MCP `glaze_bake_mesh_uv`, Bake to Mesh panel |
| `glaze import` wires texture references into `image` nodes and unpacks ORM with `channel_split`; imported materials evaluate | Shipped in v2.5.0 | `crates/glaze-core/src/interchange.rs`, v250 core/CLI tests |
| UI: Image, Channel Pack and Bake to Mesh panels in Primer light/dark, Octicons only, six 1440x900 screenshots | Shipped in v2.5.0 | `crates/glaze-app/src/app.rs`, `tests/ui_smoke.rs`, `assets/screenshots/{image,channel-pack,meshbake}-{dark,light}.png` |
| Docs, regenerated NODES (122) and MCP (79), benchmark `benchmarks/v250.json`, annotated tag and GitHub Release | Shipped in v2.5.0 | this repo; see [releases/v2.5.0.md](releases/v2.5.0.md) |

## Shipped in v2.4.0

| Area | Status | Where |
| --- | --- | --- |
| Texture-set bake: basecolor, normal, roughness, metalness, AO at 256/512/1024/2048 px, lossless PNG + 64x64 tiled half-float EXR, `bake.json` bytes/timings; CLI, batch, MCP and Bake panel | Shipped in v2.4.0 | `crates/glaze-core/src/bake.rs`, `v240_bake.rs` (core/CLI/MCP), `crates/glaze-app/src/app.rs`, `docs/MCP.md` (75 tools) |
| Queue auth token, exponential-backoff retry/reconnect, resume after restart, CLI/env/MCP/UI fields | Shipped in v2.4.0 | `crates/glaze-core/src/{queue_dist,queue}.rs`, `v240_queue_hardening.rs`, CLI/MCP/UI |
| CI screenshot SIGSEGV guard with tests and docs; all CI and showcase captures wrapped | Shipped in v2.4.0 | `scripts/capture-shot.sh`, `scripts/test_capture_guard.sh`, `.github/workflows/{ci,showcase}.yml` |
| UI: Bake panel and Queue auth/retry fields, Primer light/dark, Octicons only, screenshots in both themes | Shipped in v2.4.0 | `crates/glaze-app/src/app.rs`, `tests/ui_smoke.rs`, `assets/screenshots/bake-*.png`, `queue-auth-*.png` |
| Docs, regenerated MCP reference, benchmark `benchmarks/v240.json`, annotated tag and GitHub Release | Shipped in v2.4.0 | this repo; see [releases/v2.4.0.md](releases/v2.4.0.md) |

## Shipped in v2.3.0

| Area | Status | Where |
| --- | --- | --- |
| Mesh AO for imported OBJ with BVH rays, samples/distance/bias, viewport display, height-field fast mode | Shipped in v2.3.0 | `crates/glaze-core/src/mesh_bake.rs`, `crates/glaze-render/src/imported.rs`, `v230_mesh_bake.rs`, `v230_imported.rs`, `v230_nodes.rs` |
| Designer filters: `auto_levels`, `histogram_scan`, `distance` (out + angle), `flood_fill`, `flood_fill_random_grayscale`, `warp`, `value_processor`, `splatter_circular` with previews, docs and MCP tools (120 nodes, 74 tools) | Shipped in v2.3.0 | `crates/glaze-core/src/{nodes,eval}.rs`, `v230_nodes.rs`, `docs/NODES.md`, `docs/MCP.md`, Filters panel |
| Unreal ORM, Unity URP/HDRP metallic-smoothness and glTF metallic-roughness presets with manifests, green flips and displaced OBJ mesh | Shipped in v2.3.0 | `crates/glaze-core/src/export.rs`, `v230_export.rs`, CLI `preset`, MCP `glaze_export_preset` |
| Queue priority, worker heartbeat/stale timeout and `glaze queue drain`; unencrypted-at-rest note kept | Shipped in v2.3.0 | `crates/glaze-core/src/{queue,queue_dist}.rs`, `v230_queue_hardening.rs`, CLI/MCP/UI |
| UI: Filters and Mesh AO panels, Export presets and Queue hardening panels, screenshots in both themes | Shipped in v2.3.0 | `crates/glaze-app/src/app.rs`, `export.rs`, `tests/ui_smoke.rs`, `assets/screenshots/` |
| Docs, regenerated references, benchmark `benchmarks/v230.json`, annotated tag and GitHub Release | Shipped in v2.3.0 | this repo; see [releases/v2.3.0.md](releases/v2.3.0.md) |

## Shipped in v2.2.0

| Area | Status | Where |
| --- | --- | --- |
| Graph iteration and scatter-over-shape: `graph_iterate` + `graph_input` embedded subgraph (32 iterations, 2 MB text guard, nesting 8), `scatter_shape` over a shape/mask | Shipped in v2.2.0 | `crates/glaze-core/src/{nodes,eval}.rs`, `v220_nodes.rs`, `examples/materials/v220_scripted_cells.glaze` |
| Complete shape library: `shape_ellipse`, `shape_rectangle`, `shape_triangle`, `shape_trapezoid`, `shape_parallelogram`, `shape_rhombus`, `shape_star`, `shape_pie`, `shape_teardrop`, `shape_cross`, `shape_petal`, `shape_heart` (116 built-in nodes, 55 generators) | Shipped in v2.2.0 | `crates/glaze-core/src/{nodes,eval}.rs`, `v220_nodes.rs`, `docs/NODES.md` |
| Mesh AO: `mesh_ao` horizon-sampled ambient occlusion from the tile-wrapped height-field mesh | Shipped in v2.2.0 | `crates/glaze-core/src/eval.rs`, `v220_nodes.rs`, `examples/materials/v220_volumetric.glaze` |
| Pixel scripting: `pixel_script`, safe bounded interpreter, documented `SCRIPT_API`, validation/runtime errors attached to node and parameter, errors in canvas/inspector/Script panel/error list | Shipped in v2.2.0 | `crates/glaze-core/src/script.rs`, `crates/glaze-app/src/{app,canvas}.rs`, `v220_nodes.rs`, `ui_smoke.rs` |
| 3D/volumetric nodes: `volume_noise`, `volume_sphere`, `volume_fog`; Volume and Iterate panels and 3D viewport preview | Shipped in v2.2.0 | `crates/glaze-core/src/{nodes,eval}.rs`, `crates/glaze-app/src/app.rs`, `examples/materials/v220_volumetric.glaze` |
| Queue security: shared secret with constant-time compare and wrong-secret refusal, optional TLS (rustls 0.23 + rcgen), `glaze queue cert`, CLI/MCP fields, tests | Shipped in v2.2.0 | `crates/glaze-core/src/queue_dist.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `v220_queue_security.rs`, `v220_security.rs` |
| UI: Script, Volume and Iterate views in Primer light/dark, Octicons only, above the fold at 1440x900, node ERROR badge; new screenshots both themes | Shipped in v2.2.0 | `crates/glaze-app/tests/ui_smoke.rs`, `assets/screenshots/{script,volume,iterate}-{dark,light}.png` |
| Benchmark harness with peak RSS and measured v2.2.0 rows | Shipped in v2.2.0 | `scripts/bench_v220.py`, `scripts/bench_v220.sh`, `benchmarks/v220.json`, `docs/BENCHMARKS.md`, `docs/PERFORMANCE.md` |
| Docs, generated references (116 nodes, 64 tools), screenshots, benchmark, tag and release | Shipped in v2.2.0 | this repo; see [releases/v2.2.0.md](releases/v2.2.0.md), `benchmarks/v220.json` |

## How to verify v2.2.0 locally

```bash
cargo test --workspace --locked
cargo test -p glaze-core --test v220_nodes --locked
cargo test -p glaze-core --test v220_queue_security --locked
cargo test -p glaze-cli --test v220_security --locked
cargo test -p glaze-mcp --test v220_queue_security --locked
cargo test -p glaze-app --test ui_smoke --locked -- --nocapture   # needs DISPLAY + Vulkan (llvmpipe is fine)
bash scripts/bench_v220.sh
```

Open items after v2.2.0 are listed in [ROADMAP.md](ROADMAP.md) and [NODES.md](NODES.md):
`.sbs`/`.sbsar` import, AO for arbitrary imported 3D mesh files beyond the height-field
mesh AO, an optional licensed Mona Sans bundle, no hardware GPU verification, and queue
limits (no cert rotation/revocation or client certificates, state/output not encrypted at
rest, plain-TCP mode unencrypted). No hardware GPU was available; all v2.2.0 numbers come
from the software Vulkan VM `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs).

## Shipped in v2.1.0

| Area | Status | Where |
| --- | --- | --- |
| Distributed render queue: TCP worker registry, `glaze queue worker`, `glaze queue run --workers N`, 2x2 pixel tiles, dropped-worker requeue, resume after stop | Shipped in v2.1.0 | `crates/glaze-core/src/queue_dist.rs`, `queue.rs`, `crates/glaze-cli/src/main.rs`, `v210_queue_dist.rs`, `v210_cli.rs` |
| Curve/path gaps closed: `bezier_curve`, `curve_spline`, `path_gradient`, `path_scatter` (96 built-in nodes, Generator tab order after `shape_path`) | Shipped in v2.1.0 | `crates/glaze-core/src/{nodes,eval}.rs`, `v210_curve_nodes.rs`, `docs/NODES.md` |
| Pack safety verification: schema, path escape, binary/oversized files, duplicate ids; `glaze packs verify`, MCP `glaze_verify_pack`, Packs panel verified/refused state | Shipped in v2.1.0 | `crates/glaze-core/src/packs.rs`, `v210_pack_verify.rs`, `v210_cli.rs`, `v210_verify.rs`, `crates/glaze-app/src/app.rs` |
| Benchmark harness with peak RSS, JSON results and docs table, VM named with CPU count | Shipped in v2.1.0 | `scripts/bench_v210.py`, `scripts/bench_v210.sh`, `benchmarks/v210.json`, `docs/BENCHMARKS.md`, `docs/PERFORMANCE.md` |
| Queue panel worker list/tile progress and Packs panel verify state in Primer light/dark, Octicons only, above the fold at 900 px; new screenshots both themes | Shipped in v2.1.0 | `crates/glaze-app/tests/ui_smoke.rs`, `assets/screenshots/{packs-verify,queue-workers}-{dark,light}.png` |
| Docs, generated references (96 nodes, 64 tools), screenshots, benchmark, tag and release | Shipped in v2.1.0 | this repo; see [releases/v2.1.0.md](releases/v2.1.0.md), `benchmarks/v210.json` |

## How to verify v2.1.0 locally

```bash
cargo test --workspace --locked
cargo test -p glaze-core --test v210_queue_dist --locked
cargo test -p glaze-core --test v210_pack_verify --locked
cargo test -p glaze-core --test v210_curve_nodes --locked
cargo test -p glaze-cli --test v210_cli --locked
cargo test -p glaze-mcp --test v210_verify --locked
cargo test -p glaze-app --test ui_smoke --locked -- --nocapture   # needs DISPLAY + Vulkan (llvmpipe is fine)
bash scripts/bench_v210.sh
```

Open items after v2.1.0 are listed in [ROADMAP.md](ROADMAP.md) and [NODES.md](NODES.md):
an optional licensed Mona Sans bundle, full arbitrary graph iterators, the rest of the
Designer shape-primitive library, mesh AO, pixel scripting, 3D/volumetric nodes and
`.sbs` import. No hardware GPU was available; all v2.1.0 numbers come from the software
Vulkan VM `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs).

## Shipped in v2.0.0

| Area | Status | Where |
| --- | --- | --- |
| Cross-project plugin packs (manifest v2, plugins, enable/disable, conflict checks) | Shipped in v2.0.0 | `crates/glaze-core/src/packs.rs`, `plugins.rs`, `crates/glaze-core/tests/v200_features.rs`, `crates/glaze-cli/tests/v200_cli.rs` |
| Free-form nested group editing, dissolve, `.glaze` format v4 with lossless migration | Shipped in v2.0.0 | `crates/glaze-core/src/groups.rs`, `graph.rs`, `crates/glaze-app/src/{lib,app}.rs`, `v200_features.rs` |
| Resumable render queue (strict files, atomic state, stop/resume, real summary) | Shipped in v2.0.0 | `crates/glaze-core/src/queue.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Editor Packs, Queue and nested Groups panels in Primer light and dark with Octicons only | Shipped in v2.0.0 | `crates/glaze-app/tests/ui_smoke.rs`, `assets/screenshots/{packs-plugins,queue,groups-nested}-{dark,light}.png` |
| Docs, generated references (92 nodes, 63 tools), screenshots, benchmark, tag and release | Shipped in v2.0.0 | this repo; see [releases/v2.0.0.md](releases/v2.0.0.md), `benchmarks/v200.json` |

## How to verify v2.0.0 locally

```bash
cargo test --workspace --locked
cargo test -p glaze-cli --test v200_cli --locked
cargo test -p glaze-core --test v200_features --locked
cargo test -p glaze-mcp --test stdio --locked
cargo test -p glaze-app --test ui_smoke --locked -- --nocapture   # needs DISPLAY + Vulkan (llvmpipe is fine)
bash scripts/bench_v200.sh
xvfb-run -a -s "-screen 0 1440x900x24" ./target/release/glaze-app --preset brick_wall --view queue --queue-file examples/queue/jobs.json --size 1440x900 --screenshot /tmp/queue.png
```

Open items after v2.0.0 are listed in [ROADMAP.md](ROADMAP.md): a distributed render
queue/worker registry, an optional licensed Mona Sans bundle and the curve/path gaps in
[NODES.md](NODES.md). No hardware GPU was available; all v2.0.0 numbers come from the
software Vulkan VM `p025s2ywg0`.

## Shipped in v1.9.0

| Area | Status | Where |
|---|---|---|
| Optional GPU compute path for material evaluation with CPU default and fallback (14 node types, four GPU graphs, up to 2048 px, tolerance float <= 1e-5 / 8-bit <= 1/255) | Shipped | `crates/glaze-render/src/compute.rs`; `crates/glaze-render/tests/v190_compute.rs`; `EvalDevice` in `crates/glaze-core/src/eval.rs` |
| Device switch: CLI `--device auto\|cpu\|gpu`, MCP `glaze_eval_device` and `device` on `glaze_render`, editor Settings Evaluation tabs | Shipped | `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/{app.rs,primer.rs}` |
| Layer-stack flatten into one `baked_material` node: one command, one MCP tool, one editor Layers action, byte-identical maps, one undo step | Shipped | `crates/glaze-core/src/{layers.rs,nodes.rs,eval.rs}`; `crates/glaze-core/tests/v190_features.rs`; CLI `glaze layer flatten`; MCP `glaze_flatten_layers`; `Editor::flatten_layers` |
| Docs, generated references (92 nodes, 58 tools), screenshots, benchmark, tag and release | Shipped in v1.9.0 | this repo; see [releases/v1.9.0.md](releases/v1.9.0.md), `assets/screenshots/`, `benchmarks/v190.json` |

## How to verify v1.9.0 locally

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bash scripts/check-docs.sh
glaze nodes | head                                  # 96 built-in nodes
glaze eval examples/materials/marble.glaze --size 1024 --device cpu --json
glaze layer flatten examples/materials/painted_metal.glaze --out /tmp/painted_flat.glaze --json
glaze render examples/materials/painted_metal.glaze --out /tmp/live --size 64 --no-previews
glaze render /tmp/painted_flat.glaze --out /tmp/flat --size 64 --no-previews
cmp /tmp/live/basecolor.png /tmp/flat/basecolor.png  # byte-identical maps
bash scripts/bench_v190.sh                           # CPU vs GPU, needs an ICD for the GPU rows
glaze-app --preset marble --view settings           # Evaluation setting (needs a display)
glaze-app --preset painted_metal --view layers      # Layers panel with Flatten (needs a display)
```

## Shipped in v1.8.0

| Area | Status | Where |
|---|---|---|
| Curve gradient, spline warp and shape path nodes | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs`; `examples/materials/curve_paths.glaze`, `examples/nodes/{curve_gradient,spline_warp,shape_path}.glaze` |
| Tile sampler repeats and staggers patterns inside the graph | Shipped | `tile_sampler` in `nodes.rs`/`eval.rs`; `examples/nodes/tile_sampler.glaze` |
| Editable curve editor panel and Curves view | Shipped | `curve_editor_param`, `curve_points_editor_ui`, `curves_center_ui` in `crates/glaze-app/src/app.rs`; `--view curves` |
| Reusable material and graph presets (`glaze-preset` v1, `.glazepreset`) | Shipped | `crates/glaze-core/src/reuse.rs`; CLI `glaze reuse`; six MCP tools (56 total); `examples/presets/` |
| Editor Presets panel and Presets view | Shipped | `reuse_panel_ui`, `reuse_panel_action` in `crates/glaze-app/src/app.rs`; `--view presets` |
| 2D exported map set beside the 3D preview with tiling toggle | Shipped | `export_maps_panel_ui`, `preview3d_center_ui`, `show_2d_maps` in `crates/glaze-app/src/app.rs` |
| Docs, examples, generated references, screenshots, benchmark, tag and release | Shipped in v1.8.0 | this repo; see [releases/v1.8.0.md](releases/v1.8.0.md), [REUSE.md](REUSE.md), `assets/screenshots/`, `benchmarks/v180.json` |

## How to verify v1.8.0 locally

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bash scripts/check-docs.sh
glaze nodes | head                                  # 91 built-in nodes
glaze validate examples/materials/curve_paths.glaze
export GLAZE_REUSE_DIR=$(mktemp -d)
glaze reuse save examples/materials/curve_paths.glaze --node material --name "Curve Paths Tile"
glaze reuse list
glaze reuse apply "Curve Paths Tile" examples/materials/enamel_paint.glaze --out /tmp/reused.glaze
glaze validate /tmp/reused.glaze
glaze-app --open examples/materials/curve_paths.glaze --view curves      # curve editor (needs a display)
glaze-app --open examples/materials/curve_paths.glaze --view preview3d   # 2D map set beside 3D preview
glaze-app --open examples/materials/curve_paths.glaze --view presets     # Presets panel
```

`glaze reuse`, validation and node listing need no GPU; the editor views need a display
and a wgpu adapter (under Xvfb they use Mesa llvmpipe, software Vulkan). Measured numbers
and the machine name are in [BENCHMARKS.md](BENCHMARKS.md) and `benchmarks/v180.json`.

## Shipped in v1.7.0 (previous release)

| Area | Status | Where |
|---|---|---|
| Height-channel displacement of sphere, plane and cube with strength, midlevel and mesh density | Shipped | `crates/glaze-render/src/p3d.rs`, `Preview3dSettings`, editor 3D preview controls |
| Displaced mesh export as OBJ + MTL and glTF 2.0 + BIN with basecolor, normal and ORM maps | Shipped | `crates/glaze-render/src/mesh.rs`, CLI `glaze mesh`, MCP `glaze_export_mesh`, editor Export OBJ/glTF buttons |
| Editor Timeline tab: keyframes, linear/ease/hold interpolation, loop range, play/pause/stop, scrub bar, add/remove keys and tracks, Seed demo | Shipped | `crates/glaze-app/src/app.rs` (`timeline_ui`), `crates/glaze-core/src/animation.rs` |
| Real-time animated 3D playback on the background worker | Shipped | `poll_preview3d`, `preview3d_project`, `apply_animation` |
| Animation render: PNG sequence, H.264 MP4 and looping GIF through ffmpeg | Shipped | CLI `glaze animate`, MCP `glaze_animate`; example `examples/materials/animated_ceramic.glaze` |
| Built-in library of 26 finished materials in eight categories with descriptions, tags, search and editable packs | Shipped | `packs/material-library/`, `crates/glaze-core/src/builtin_library.rs` |
| Editor material library browser: Built-in and Folder tabs, search, category chips, tags, Open and Export | Shipped | `builtin_library_ui` in `crates/glaze-app/src/app.rs` |
| TOML and JSON batch manifests with preset, channels, resolution, folder expansion, workers and report | Shipped | `crates/glaze-core/src/batch.rs`, `examples/batch/jobs.toml`, CLI `glaze batch`, MCP `glaze_batch` |
| Node parity additions: `spline`, `polygon`, `fx_map`, `normal_to_height`, `thickness`, `bent_normals` | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs`; 88 built-ins |
| Docs, generated references, screenshots, benchmark, tag and release | Shipped in v1.7.0 | this repo; see [releases/v1.7.0.md](releases/v1.7.0.md), `assets/screenshots/`, `benchmarks/v170.json` |

## How to verify v1.7.0 locally

```sh
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
bash scripts/check-docs.sh
glaze nodes | head                       # 88 built-in nodes
glaze library builtin --query steel      # 26 built-in materials
glaze mesh examples/materials/engine_trim.glaze --out /tmp/mesh --format both --density 32
glaze batch validate examples/batch/jobs.toml
glaze batch run examples/batch/jobs.toml --jobs 2
glaze preview3d examples/materials/brick_wall.glaze --out /tmp/relief.png --mesh plane --displacement 0.08 --density 64
glaze animate examples/materials/animated_ceramic.glaze --out /tmp/anim --format all
```

`glaze preview3d` and `glaze animate` need a wgpu adapter; mesh export, library builtin,
batch and node listing need no GPU. Measured numbers and the machine name are in
[BENCHMARKS.md](BENCHMARKS.md) and `benchmarks/v170.json`.

## Shipped in v1.6.0 (previous release)

| Area | Status | Where |
|---|---|---|
| Channel node (`channel`) writing base colour, roughness, metallic, height or normal | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs` (`resolve_material`, `CHANNEL_NAMES`, `ChannelInfo`) |
| Channel resolution priority: material node base, Channel nodes override in order; neutral base without a material node; normal generated from height | Shipped | `crates/glaze-core/src/eval.rs`, validated in `crates/glaze-core/tests/v160_features.rs` |
| Channels panel in the inspector with a thumbnail, source and `Channel node` badge per channel | Shipped | `crates/glaze-app/src/app.rs` (`channels_panel_ui`) |
| Channel set export: separate PNG files + `channels.json`, or one stored ZIP with CRC32 | Shipped | `glaze_core::export::export_channel_set`, CLI `glaze channels`, MCP `glaze_export_channels` |
| Real wgpu 3D PBR preview on sphere, plane and cube | Shipped | `crates/glaze-render/src/p3d.rs` (`render_mesh_preview`) |
| Studio and outdoor environments, draggable light, correct roughness/metallic/normal/AO | Shipped | `crates/glaze-render/src/p3d.rs`, editor 3D tab in `crates/glaze-app/src/app.rs` |
| Background 3D worker so the editor stays responsive | Shipped | `spawn_preview3d_worker`, `poll_preview3d` in `crates/glaze-app/src/app.rs` |
| One-click Unity, Unreal and glTF presets at 1024, 2048 and 4096 | Shipped | `glaze_core::export::export_preset`, export dialog preset buttons, CLI `glaze preset`, MCP `glaze_export_preset` |
| Streaming evaluation at 2048/4096 (tiled/memory-aware path) | Shipped (existing) | `glaze_core::eval::evaluate_auto` / `evaluate_streaming`; used by preset, channel and CLI exports |
| Node parity additions: `slope_blur`, `non_uniform_blur`, `quantize`, `custom_function`, `channel` | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs`; 82 built-ins |
| Existing parity nodes: `curve`, `warp`, `histogram_scan`, `normal_from_height` | Verified present | node library and NODES.md |
| Docs, generated references, screenshots, benchmark, tag and release | Shipped in v1.6.0 | this repo; see [releases/v1.6.0.md](releases/v1.6.0.md) |

## How to verify v1.6.0 locally

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check-docs.sh
glaze nodes | head                      # 82 built-in nodes
glaze preview3d examples/materials/engine_trim.glaze --out /tmp/trim3d.png --mesh sphere --env studio
glaze preset examples/materials/engine_trim.glaze --preset unity --size 1024 --out /tmp/trim_unity
glaze channels examples/materials/engine_trim.glaze --packed --out /tmp/trim_channels
```

A wgpu adapter (Vulkan, Metal or DX12) is needed for `preview3d` and `preview --mode lit`; map and preset export work without one. The benchmark that names the machine is committed as `benchmarks/preview3d-v1.6.0.json` and summarised in [BENCHMARKS.md](BENCHMARKS.md).

## Open items after v1.6.0 (still open after v1.8.0 where not listed above)

- Optional GPU compute path for material evaluation with CPU fallback (only previews use wgpu; channel evaluation is CPU).
- Cross-project plugin packs / plugin registry (node and material packs are shipped; plugins remain folder-local JSON).
- Distributed render queue with leasing and heartbeat (the headless worker remains a single job-file process).
- Flattening a layer stack into one material; free-form editing inside group definitions.
- Licensed Mona Sans bundle for exact Primer glyph shapes on every OS.
- 3D preview extras not in v1.6.0: HDRI environment maps, shadows, screen-space reflections, tessellation/displacement, and saving 3D preview settings with the project.
- Additional Substance Designer parity nodes: FX-Map-style iterators, more shape/spline primitives, dedicated PBR utilities and pixel-processor scripting. Remaining gaps are listed in [NODES.md](NODES.md) and [PARITY.md](PARITY.md).

## v2.9.0 progress

| Item | Status | Where |
| --- | --- | --- |
| Streamed batch, queue and export at 2048 px+ on CPU, byte-identical maps pinned to v2.8.0 SHA-256, per-job peak RSS and MemoryReport | Shipped in v2.9.0 | `crates/glaze-core/src/{batch,queue,queue_dist,interchange,export,eval}.rs`, `crates/glaze-core/tests/v290_features.rs` |
| Real per-job queue log files, `--queue-log-dir`, Default folder, resume, CLI/MCP/UI coverage | Shipped in v2.9.0 | `crates/glaze-core/src/{batch,queue,queue_dist}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Spill folder control (`--spill-dir`, `GLAZE_SPILL_DIR`, Settings Browse/Default), file refusal, guaranteed cleanup, spill byte/peak reporting | Shipped in v2.9.0 | `crates/glaze-core/src/{stream_maps,eval}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-app/src/{primer,app,main}.rs` |
| Six new Primer 1440x900 screenshots both themes (`settings-spill`, `queue-logs`, `queue-logs-default`) | Shipped in v2.9.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Benchmark, docs, annotated tag `v2.9.0`, GitHub Release with Windows/macOS/Linux/source and checksums | Shipped in v2.9.0 | this repo; see [releases/v2.9.0.md](releases/v2.9.0.md) |

## Shipped in v3.0.0

| Item | Status | Where |
| --- | --- | --- |
| Deterministic parallel CPU evaluation inside one job with spill session cleanup | Shipped in v3.0.0 | `crates/glaze-core/src/eval.rs`, `crates/glaze-core/tests/v300_features.rs` |
| On-disk content-hash incremental node cache, size cap, clear, hit/miss/timing reports | Shipped in v3.0.0 | `crates/glaze-core/src/eval_cache.rs`, `crates/glaze-core/src/eval.rs`, `crates/glaze-cli/src/main.rs` |
| Thread control: `--threads N`, `GLAZE_THREADS`, MCP `threads`, editor picker with Default, real `threads_used` | Shipped in v3.0.0 | `crates/glaze-core/src/eval.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/{primer,app,main}.rs` |
| Full-quality Settings, Batch and Queue UI with threads, cache size, Clear cache and hit/miss readout | Shipped in v3.0.0 | `crates/glaze-app/src/{app,primer}.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| Six new Primer 1440x900 screenshots both themes (`settings-threads`, `batch-threads`, `queue-threads`) | Shipped in v3.0.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| `benchmarks/v300.json`: serial vs parallel at 2048/4096, incremental rerun after edit, peak RSS, SHA-256 equality | Shipped in v3.0.0 | `scripts/bench_v300.py`, `benchmarks/v300.json`, `docs/BENCHMARKS.md` |
| Docs, regenerated NODES/MCP, release notes, annotated tag `v3.0.0`, GitHub Release with nine assets | Shipped in v3.0.0 | this repo; see [releases/v3.0.0.md](releases/v3.0.0.md) |

## Shipped in v3.3.0

| Capability | Status | Where |
|---|---|---|
| Declarative `glaze-recipe` v1 custom recipes with strict validation, catalog ranking, built-in export, two example recipes (`moss`, `terracotta`) | Shipped in v3.3.0 | `crates/glaze-core/src/recipe_spec.rs`, `recipes/`, `docs/RECIPES.md` |
| CLI `glaze recipes list|validate|install|remove|export`; 39 top-level commands | Shipped in v3.3.0 | `crates/glaze-cli/src/main.rs`, `docs/CLI.md` |
| MCP extended catalog plus `glaze_validate_design_recipe` and `glaze_install_design_recipe`; 90 tools | Shipped in v3.3.0 | `crates/glaze-mcp/src/lib.rs`, `docs/MCP.md` |
| Two-material blends from one prompt through the real layer system with blend mask, deterministic and strictly validated; plain fallback when unblendable | Shipped in v3.3.0 | `crates/glaze-core/src/design.rs`, `docs/PROMPTS.md` |
| Batch design `glaze design --file` with `design-report.json` (status, recipe, fallback, variants, wall time, SHA-256 hashes) | Shipped in v3.3.0 | `crates/glaze-core/src/design.rs`, `crates/glaze-cli/src/main.rs` |
| Editor Design panel tabs Generate/Compare/Queue/Recipes, 1024 px lit compare previews, save-to-library with stars, queue row states/Stop/Open | Shipped in v3.3.0 | `crates/glaze-app/src/app.rs`, `crates/glaze-app/src/app/design_ui.rs` |
| Core, CLI, MCP and UI tests for recipe validation/rejection, blends, batch reports/byte-identical output, library save and UI tabs | Shipped in v3.3.0 | `crates/glaze-core/tests/v330_features.rs`, `crates/glaze-cli/tests/v330_design.rs`, `crates/glaze-mcp/tests/v330_features.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| Benchmarks `benchmarks/v330.json`: prompt and blend prompt to inserted graph, 20-prompt batch at default variants, byte-identical reruns | Shipped in v3.3.0 | `scripts/bench_v330.py`, `benchmarks/v330.json`, `docs/BENCHMARKS.md` |
| New 1440x900 screenshots in both themes: `design-browser`, `design-compare`, `design-queue`, `design-saved` | Shipped in v3.3.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Annotated tag `v3.3.0` and GitHub Release with nine checksum-verified assets | Shipped in v3.3.0 | this repository; see [releases/v3.3.0.md](releases/v3.3.0.md) |

## Shipped in v3.4.0

| Capability | Status | Where |
|---|---|---|
| Save as recipe (Design panel Generate tab card + CLI `glaze recipes save`) with strict validation and plain refusal for unnamed/invalid graphs | Shipped in v3.4.0 | `crates/glaze-core/src/recipe_spec.rs`, `crates/glaze-app/src/app/design_ui.rs`, `crates/glaze-cli/src/main.rs` |
| Exact round trip: installed saved recipe rebuilds identical nodes, links, params, layers and byte-identical renders | Shipped in v3.4.0 | `crates/glaze-core/src/recipe_spec.rs`, `crates/glaze-core/tests/v340_features.rs` |
| N-way blends (3 and 4 materials) with unique masks, material nodes and layer ids; deterministic byte-identical reruns; plain fallback reason | Shipped in v3.4.0 | `crates/glaze-core/src/design.rs`, `crates/glaze-core/tests/v340_features.rs`, `crates/glaze-cli/tests/v340_design.rs` |
| Blend panel tab: one row per material, editable mask/weight/mode, Undo/Redo, empty/loading/error/fallback/fallback-row states, fits 1440x900 and 1280x800, Primer/Octicons light and dark | Shipped in v3.4.0 | `crates/glaze-app/src/app.rs`, `crates/glaze-app/src/app/design_ui.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| Recipe packs: deterministic zip with `pack.json`, CLI `recipes pack`/`unpack`, MCP `glaze_export_recipe_pack`/`glaze_install_recipe_pack` (92 tools), failing entry named | Shipped in v3.4.0 | `crates/glaze-core/src/{recipe_spec,export}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs` |
| Release archives include `recipes/` on Linux, macOS and Windows (and Linux `.deb`) | Shipped in v3.4.0 | `.github/workflows/release.yml` |
| Core, CLI, MCP and UI tests for save/round trip, pack validation/rejection, N-way construction/determinism, batch reports and byte-identical output | Shipped in v3.4.0 | `crates/glaze-core/tests/v340_features.rs`, `crates/glaze-cli/tests/v340_design.rs`, `crates/glaze-mcp/tests/v340_features.rs`, `crates/glaze-app/tests/ui_smoke.rs` |
| Benchmarks `benchmarks/v340.json` on VM `nei3k2ikg0`: save/install, 3- and 4-material blend build+render 1024 px, 20-prompt N-way batch, byte-identical reruns | Shipped in v3.4.0 | `scripts/bench_v340.py`, `benchmarks/v340.json`, `docs/BENCHMARKS.md` |
| Fourteen new 1440x900 screenshots in both themes: `blend-three`, `blend-four`, `blend-empty`, `blend-loading`, `blend-error`, `blend-fallback`, `save-recipe` | Shipped in v3.4.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Annotated tag `v3.4.0` and GitHub Release with nine checksum-verified assets | Shipped in v3.4.0 | this repository; see [releases/v3.4.0.md](releases/v3.4.0.md) |

## Shipped in v3.5.0

| Item | Status | Where |
|---|---|---|
| Recipe variations: optional strict `variations` block (`base_scale`, `scale`, `wear`, `resolution` with min/max or step); old recipes load unchanged; deterministic per-variation seeds and changed-parameter report | Shipped in v3.5.0 | `crates/glaze-core/src/recipe_spec.rs`, `docs/RECIPES.md` |
| CLI `glaze recipes vary FILE --count N --seed S --out DIR [--render] [--resume] [--json]`; `--resume` checks recorded SHA-256 hashes; byte-identical reruns | Shipped in v3.5.0 | `crates/glaze-cli/src/main.rs` |
| MCP `glaze_recipe_variations` (98 tools total) | Shipped in v3.5.0 | `crates/glaze-mcp/src/lib.rs` |
| Editor Design panel Recipes tab Variations section: count, seed, Run, 4 x 512 px preview grid, Save variation to library; empty/working/error/done states | Shipped in v3.5.0 | `crates/glaze-app/src/app.rs`, `crates/glaze-app/src/app/design_ui.rs` |
| Seam proof: wrap each map and compare last/first column and row; per-map and overall mean/max/percent over threshold; CLIs `glaze check seam`, MCP `glaze_check_seam`, status bar row and details popover | Shipped in v3.5.0 | `crates/glaze-core/src/tile.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/app.rs` |
| Seam pass on seamless renders and fail on a deliberately non-tiling graph, covered by tests | Shipped in v3.5.0 | `crates/glaze-core/tests/v350_features.rs`, `crates/glaze-cli/tests/v350_features.rs`, `crates/glaze-mcp/tests/v350_features.rs` |
| Export presets stored in `.glaze` format v6 with lossless v1-v5 migration; strict validation; CLI `export-preset list|save|apply|remove`; four MCP tools; editor Export dialog dropdown, Save preset... and Delete | Shipped in v3.5.0 | `crates/glaze-core/src/{export_preset,graph}.rs`, `crates/glaze-cli/src/main.rs`, `crates/glaze-mcp/src/lib.rs`, `crates/glaze-app/src/export.rs` |
| Showcase workflow reads version from `Cargo.toml` and commits `chore: v<version> screenshots`; no temporary workflows or helper commits in the tree | Shipped in v3.5.0 | `.github/workflows/showcase.yml` |
| Benchmarks `benchmarks/v350.json` on VM `nei3k2ikg0`: 8 rendered variations, seam at 1024/2048 px, preset apply through every target, byte-identical reruns | Shipped in v3.5.0 | `scripts/bench_v350.py`, `benchmarks/v350.json`, `docs/BENCHMARKS.md` |
| Twenty new 1440x900 screenshots in both themes: `variations-empty/working/error/done/saved`, `seam-pass/fail`, `export-presets`, `preset-save`, `preset-saved` | Shipped in v3.5.0 | `assets/screenshots/`, `scripts/showcase-capture.sh`, `scripts/showcase-inventory.sh` |
| Annotated tag `v3.5.0` and GitHub Release with nine checksum-verified assets | Shipped in v3.5.0 | this repository; see [releases/v3.5.0.md](releases/v3.5.0.md) |


## Visual documentation (2026-12-28)

Added the root `design.md` contributor guide for the existing Primer-based editor. It codifies precise icon/container spacing, border insets, typography alignment, state coverage and screenshot inspection. No UI implementation or visual audit status is changed by this documentation-only update.
