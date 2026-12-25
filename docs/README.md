# Glaze documentation index

Start here, then follow the links. Every document is checked in CI for required content and local links (`scripts/check-docs.sh`); the node and MCP references are generated and diffed against the binary.

## Getting started

- [README](../README.md) — download, quick start, feature overview, install assets and limits.
- [User guide](USER_GUIDE.md) — install, concepts, authoring, export, library, batch, benchmarks and troubleshooting.
- [Tutorials](TUTORIALS.md) — four step-by-step lessons: first material, layers and export, groups/plugins/library, migration and resumable batch.
- [CLI reference](CLI.md) — every top-level command and flag.
- [Prompt to graph](PROMPTS.md) — offline deterministic prompt parser, 12 built-in recipes, variants, CLI/MCP/editor Design panel, fallback and honest limits.
- [Cache](CACHE.md) — shared incremental node cache key, per-project namespaces, cap, pruning policy and what is never cached.
- [Library](LIBRARY.md) — scanning, watch folders, thumbnails, search, ratings/favourites and portable packs.
- [Preset packs](PACKS.md) — `glaze-pack` v1 manifest, bundled starter pack, CLI/MCP install flow and the editor Packs panel.
- [Batch farm](BATCH.md) — job schema, validation, workers, resume, logs, progress, reports and the headless `glaze worker run`.
- [Shape nodes and incremental evaluation](EVALUATION.md) — Curve shape, Flood Fill and Flood Fill Random, tile offset, incremental cache, preview caching and the measured benchmark, plus v1.6.0 channel resolution, 3D preview worker and new node semantics.
- [Animated materials](ANIMATION.md) — timeline keyframes, interpolation, editor playback and PNG/MP4/GIF rendering.
- [Progress](PROGRESS.md) and [v2.8.0 release notes](releases/v2.8.0.md) — shipped v2.2.0 areas, verification steps, known limits and the release summary.
- [Reusable presets](REUSE.md) — `glaze-preset` v1 format, `glaze reuse`, MCP tools and the editor Presets panel.

## Format, API and migration

- [Format spec](FORMAT.md) — stable `.glaze` v4 schema, map set and export manifests, versioning policy and compatibility guarantee.
- [Migration guide](MIGRATION.md) — v1/v2/v3/v4 differences, `glaze migrate`, fixtures and lossless proof.
- [API reference](API.md) — Rust crate entry points, renderer, MCP server and stability.
- [Export interchange](EXPORT.md) — Unity, Unreal, glTF, USD and generic targets, formats and colour spaces.
- [Node groups](GROUPS.md) — group schema, exposed ports/parameters, nested enter/leave, flatten, ungrouping and limits.
- [Declarative plugins](PLUGINS.md) — JSON plugin spec format, expressions, validation and limits.

## UI standard

- [Design standard](DESIGN.md) — GitHub Primer tokens, components, Octicons, light/dark/system appearance and verification for the native editor.

## Reference

- [Node reference](NODES.md) — generated full reference for all 123 built-in nodes, example plugin nodes and remaining Substance Designer gaps.
- [MCP tool reference](MCP.md) — generated reference for the 90 MCP tools.
- [Performance](PERFORMANCE.md) — evaluation model, measured timings, memory notes and limits.
- [Benchmarks](BENCHMARKS.md) — public benchmark suite, committed baseline, CI regression gate and measured 4K target.
- [Parity matrix](PARITY.md) — feature comparison against established tools from published documentation, plus a site-ready table.

## Project

- [Roadmap](ROADMAP.md) — every milestone through v3.6.0 and the open follow-up list.
- [Changelog](CHANGELOG.md) — `[3.4.0]`, `[3.3.0]`, `[3.2.0]`, `[3.1.0]`, `[3.0.0]`, `[2.6.0]`, `[2.5.0]`, `[2.4.0]`, `[2.3.0]`, `[2.2.0]`, `[2.1.0]`, `[2.0.0]`, `[1.9.0]`, `[1.8.0]`, `[1.7.0]`, `[1.6.0]`, `[1.5.0]`, `[1.4.0]`, `[1.3.0]`, `[1.2.0]`, `[1.1.0]`, `[1.0.0]` and earlier release notes.
- [Examples](../examples/) — 35 example `.glaze` materials (26 presets plus `curve_paths`, `v220_scripted_cells`, `v220_volumetric` and the v2.5.0/v2.6.0 feature examples), three reusable presets in `examples/presets/`, library samples, batch jobs and migration fixtures; real renders in [examples/renders](../examples/renders/).
- [Plugins](../plugins/) — example declarative plugin spec.

## Quick links by task

| I want to... | Read |
|---|---|
| make my first material | [Tutorial 1](TUTORIALS.md#tutorial-1-your-first-material-in-five-minutes) |
| turn a prompt into a material graph | [PROMPTS.md](PROMPTS.md) |
| export for Unity, Unreal, glTF or USD | [EXPORT.md](EXPORT.md), [Tutorial 2](TUTORIALS.md#tutorial-2-layers-masks-and-engine-export) |
| rate, pack or watch materials | [LIBRARY.md](LIBRARY.md), [Tutorial 3](TUTORIALS.md#tutorial-3-groups-plugins-and-the-library) |
| resume a batch or read job logs | [BATCH.md](BATCH.md), [Tutorial 4](TUTORIALS.md#tutorial-4-migrate-old-projects-and-run-a-resumable-batch) |
| upgrade an old `.glaze` file | [MIGRATION.md](MIGRATION.md) |
| call Glaze from code or an AI client | [API.md](API.md), [MCP.md](MCP.md) |
| check measured speed and limits | [BENCHMARKS.md](BENCHMARKS.md), [PERFORMANCE.md](PERFORMANCE.md) |

v2.3.0 adds [releases/v2.3.0.md](releases/v2.3.0.md), the 120-node reference, the 74-tool MCP reference and the measured v2.3.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md). v2.4.0 adds [releases/v2.4.0.md](releases/v2.4.0.md), the 75-tool MCP reference (nodes stay at 120), texture-set bake docs and the measured v2.4.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md). v2.5.0 adds [releases/v2.5.0.md](releases/v2.5.0.md), the 122-node reference, the 79-tool MCP reference, format v5 channel pack docs, image input and bake-to-mesh UV docs and the measured v2.5.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md). v2.6.0 adds [releases/v2.6.0.md](releases/v2.6.0.md), plugin pack registry docs ([PLUGINS.md](PLUGINS.md), [PACKS.md](PACKS.md)), image path portability rules in [FORMAT.md](FORMAT.md), the 82-tool MCP reference (nodes stay at 122) and the measured v2.6.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md).

v2.7.0 adds [releases/v2.7.0.md](releases/v2.7.0.md) and the measured v2.7.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md) (nodes stay at 122, MCP tools 82 in v2.7.0). v2.8.0 adds [releases/v2.8.0.md](releases/v2.8.0.md), the 83-tool MCP reference with `glaze_cache` (nodes stay at 122), streamed map output and image decode cache docs in [EVALUATION.md](EVALUATION.md), queue resume notes in [USER_GUIDE.md](USER_GUIDE.md), and the measured v2.8.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md). v2.9.0 adds [releases/v2.9.0.md](releases/v2.9.0.md), streamed batch/queue/export notes and the spill folder controls. v3.0.0 adds [releases/v3.0.0.md](releases/v3.0.0.md), parallel branch evaluation, the on-disk incremental node cache, thread control and the measured v3.0.0 benchmark (nodes stay at 122, MCP tools 83 with the optional `threads` argument on every tool). v3.1.0 adds [releases/v3.1.0.md](releases/v3.1.0.md), [CACHE.md](CACHE.md), off-UI-thread editor evaluation and export, the resolution ladder, namespaced cache inspector panel, CLI/MCP cache list/prune/clear and the measured v3.1.0 benchmark (nodes stay at 122, MCP tools 86 with `glaze_cache_list`, `glaze_cache_prune` and `glaze_cache_clear`). v3.6.0 adds [releases/v3.6.0.md](releases/v3.6.0.md), the visual curve editor in the node inspector, strict shared curve validation naming the failing point index, graph tidy/unused/collapse in CLI, MCP (101 tools) and the editor Graph menu, the 1440 px toolbar fix, and the measured v3.6.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md) (122 nodes, 41 CLI commands, 101 MCP tools). v3.5.0 adds [releases/v3.5.0.md](releases/v3.5.0.md), deterministic recipe variations with `--resume`, seam proof with real wrap-edge error (CLI, MCP, status bar row and popover), named export presets inside `.glaze` format v6, the Showcase commit-message fix and the measured v3.5.0 benchmark (122 nodes, 41 CLI commands, 98 MCP tools, 12 built-in + 2 shipped user recipes). v3.4.0 adds [releases/v3.4.0.md](releases/v3.4.0.md), Save as recipe with exact round trips, three- and four-material N-way blends, the editable Blend panel with undo, recipe packs in CLI and MCP (92 MCP tools), `recipes/` inside every release archive, and the measured v3.4.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md) (122 nodes, 39 CLI commands, 92 MCP tools, 12 built-in + 2 shipped user-supplied recipes). v3.3.0 adds [releases/v3.3.0.md](releases/v3.3.0.md), [RECIPES.md](RECIPES.md), declarative `glaze-recipe` v1 custom recipes, two-material blends, batch design (`glaze design --file`), Design panel Generate/Compare/Queue/Recipes tabs with 1024 px lit compare previews and save-to-library, and the measured v3.3.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md) (122 nodes, 39 CLI commands, 90 MCP tools, 12 built-in + 2 shipped user-supplied recipes). v3.2.0 adds [releases/v3.2.0.md](releases/v3.2.0.md), [PROMPTS.md](PROMPTS.md), offline deterministic prompt-to-graph design (`glaze design`, MCP `glaze_design`/`glaze_list_design_recipes`, editor Design panel), a rebuilt [PARITY.md](PARITY.md) against v3.2.0 with 122 nodes, 38 CLI commands and 88 MCP tools, and the measured v3.2.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md).


v3.9.0 adds [releases/v3.9.0.md](releases/v3.9.0.md) and [PROFILING.md](PROFILING.md): per-node profiling from the real CPU evaluator with wall time, cache hits vs evaluated nodes, graph total, parallel share and deterministic order; top hotspots with plain measured-only suggestion lines; CLI `glaze profile`, MCP `glaze_profile_graph` and the editor Profiler panel in empty/working/error/done states; ten new 1440x900 screenshots in both themes and the measured v3.9.0 benchmark in [BENCHMARKS.md](BENCHMARKS.md) (123 nodes, 44 CLI commands, 104 MCP tools).
