# Glaze cache

Glaze keeps two on-disk caches: the **incremental node cache** (evaluated node output sets) and the **image decode cache** (decoded image inputs). The incremental node cache is shared by the editor, CLI, MCP server, batch runner and render queue. This page explains the key, the cap, the pruning policy and what is never cached.

## Cache folders

| Platform | Default incremental node cache folder |
| --- | --- |
| Linux | `$XDG_CACHE_HOME/glaze/incremental-nodes` or `~/.cache/glaze/incremental-nodes` |
| macOS | `~/Library/Caches/glaze/incremental-nodes` |
| Windows | `%LOCALAPPDATA%\glaze\incremental-nodes` |

`GLAZE_CACHE_DIR` sets the base cache folder for both caches. `GLAZE_INCREMENTAL_CACHE_DIR` overrides the incremental node cache folder. `GLAZE_INCREMENTAL_CACHE=0` (or `false`) disables the incremental node cache for a run. `GLAZE_INCREMENTAL_CACHE_MAX_MB` sets the per-project cap in MiB (default `1024`; `0` disables it).

## Project namespaces

Every project gets its own namespace folder:

```
<incremental-nodes>/namespaces/<project-slug>-<hash8>/
  meta.json          project name, cumulative hits and misses, last used UTC time
  <key>.gnc          one cached node output set per content key
```

`<project-slug>-<hash8>` is built from the project name (`Painted Metal` -> `painted_metal-...`). Two projects with similar names get different folders because the name is hashed. The size cap is applied to each namespace on its own, so opening or rendering a second project can never prune the first project's entries. Legacy entries directly in the cache root from v3.0.0 are still cleared by `glaze cache clear` without `--project`.

The cache inspector panel in the editor, `glaze cache list|prune|clear`, and the MCP tools `glaze_cache_list`, `glaze_cache_prune`, `glaze_cache_clear` (plus the `glaze_cache` `list|prune|clear` actions) read and manage the same namespaces.

## Key

Each entry key is a content hash that covers:

- the node graph hash: node id, type, parameter fingerprint and upstream keys, so an edit changes the key of that node and every descendant, while untouched branches keep their key;
- the square resolution in pixels;
- the project seed;
- the evaluation mode (`standard`, or `stream` for the row-streamed path at large sizes and in export/batch/queue);
- the engine salt `glaze-node-key/<version>/3`, so a new engine version never reuses stale entries;
- for image nodes, the resolved canonical path and the file content SHA-256.

Re-rendering after a small edit loads unchanged branches from disk and evaluates only the edited branch and its descendants. Cached values are raw `f32` samples, so a cache hit is byte-identical to a fresh serial render (`--threads 1`). `MemoryReport` reports `cache_hits`, `cache_misses`, `cache_hit_ms` and `cache_store_ms`.

## Cap and pruning policy

Each namespace has its own byte cap (`GLAZE_INCREMENTAL_CACHE_MAX_MB`, default 1024 MiB). When a store pushes a namespace over its cap, the oldest entries in that namespace are removed first until it fits again. Corrupt or unreadable entries are removed when found and treated as a miss.

- `glaze cache prune --project NAME` and the editor **Prune oldest** button remove the oldest quarter of entries in one namespace.
- `glaze cache clear --project NAME` and **Clear this project** remove every entry in one namespace and keep other projects.
- `glaze cache clear` without `--project` clears both the incremental node cache (all namespaces and legacy root entries) and the image decode cache.
- `glaze cache list` shows per-namespace project name, id, entry count, bytes on disk, hits, misses, hit rate and last used time; `--json` prints the same data.

## What is never cached

- **Image node outputs** are not stored as `.gnc` entries in the incremental node cache. Image nodes always run through the image decode cache; downstream keys still fold in the image path and content hash.
- **Feedback subgraphs** (`graph_iterate`) bypass the disk cache so each iteration reads the real previous result.
- **Failed evaluations** are never stored.
- **Unsupported nodes** (nodes whose outputs are not deterministic value maps for the key) are evaluated directly each run.

## Editor panel

The cache inspector (toolbar stack icon, or `glaze-app --view cache`) lists project namespaces with entry count, size on disk, hit rate and last used time, and offers **Refresh**, **Prune oldest** and **Clear this project** with a confirmation step and a plain result message. Up/Down selects a project; every action is a keyboard-reachable button. It shows empty, loading, error and done states with Primer light and dark tokens and Octicon SVGs only.
