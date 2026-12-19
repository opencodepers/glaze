# Material library and thumbnails

The library in Glaze v0.7.0 indexes materials so you can find a starting point quickly.
It reads `.glaze` files and never writes to them. It stores its own plain JSON index and
cached thumbnail PNGs in a library folder.

## What the library indexes

`glaze library scan <dir>` (and the editor Library panel, or the MCP
`glaze_scan_library` tool) indexes three kinds of entry:

1. **Built-in presets** — all fourteen presets from `glaze_core::presets`, always added
   even when the scanned folder is empty. IDs are `preset:<preset_id>`, for example
   `preset:brick_wall`.
2. **Project files** — every `.glaze` file found recursively under `<dir>`. Directories
   whose names start with `.` are skipped. Each valid project gets an ID of the form
   `project:<stem>-<hash8>`, where `<hash8>` is derived from the file path so two files
   with the same stem stay distinct. The source path is recorded relative to the working
   directory as given on the command line.
3. **Saved groups** — every saved group in every valid project and built-in preset is an
   entry of its own. IDs have the form `group:<group_id>-<hash8>`, derived from the
   scanned file path or `preset:<preset_id>`. For example the grouped `terrain_material`
   preset produces `group:stone_base-<hash8>` with `group_source` set to
   `preset:terrain_material`; the generated example `examples/library/terrain_sample.glaze`
   produces a second `stone_base` entry whose `group_source` is the project file path.

A file that cannot be read, is not valid JSON, fails the `.glaze` format/version check or
fails strict validation is not indexed. It is listed under **skipped files** with its path
and a clear reason. A bad file never stops the scan and never crashes the command or the
editor.

### Entry metadata

`index.json` stores plain, licence-free metadata only. Each entry has:

| Field | Meaning |
|---|---|
| `id` | Stable deterministic identifier used by CLI, MCP and editor actions. |
| `name` | Project name, preset display name or saved group name. |
| `description` | Description from the project or group definition (may be empty). |
| `kind` | `preset`, `project` or `group`. |
| `source` | `builtin`, the project file path, or the group source (`preset:<id>` or file path). |
| `file` | Source `.glaze` path for file-backed entries (`null` for built-ins). |
| `preset` | Built-in preset id when the entry comes from a preset. |
| `group_id` | Saved group id for group entries. |
| `group_source` | Where a saved group lives: `preset:<preset_id>` or a file path. |
| `category` | Plain category: `preset`, `material` or `group`. |
| `tags` | Deterministic lowercase tags: kind, preset id, filename stem, material name, node types and saved group ids. |
| `source_hash` | FNV-1a 64-bit hash (hex) of the source bytes. Used to invalidate thumbnails. |
| `node_count` | Top-level nodes for projects/presets; internal nodes for groups. |
| `group_count` | Number of saved groups in the source project. |
| `resolution` | Preferred project resolution in pixels. |

No external metadata service, licence database, stock images or remote requests are used.
The description and tags come only from the source project/group and its node types.

### Deterministic order

Entries are sorted by kind first (`preset`, then `project`, then `group`), then by
lowercase name, then by `id`. Skipped files are sorted by path and reason. Running
`glaze library scan` twice on the same folder gives the same `index.json` entry order.

## Library folder and files

The library folder is selected in this order:

1. `--library <dir>` on a CLI command;
2. the `GLAZE_LIBRARY_DIR` environment variable;
3. `.glaze-library` in the current working directory.

The folder contains:

- `index.json` — the scanned entries, skipped files and scanned roots.
- `thumbnails/<slug>-<hash8>.png` — 8-bit RGB PNG thumbnails of the base colour map.
- `thumbnails.json` — cache records keyed by entry id (`source_hash`, `thumb_path`,
  `width`, `height`, `rendered`).

Scanning writes only to the library folder. It never edits, renames or deletes a source
`.glaze` file. A test hashes a scanned source project before and after scanning and
thumbnail generation to check this.

## Thumbnails

Thumbnails are always real Glaze renders:

- **Preset** — parse the embedded preset, evaluate it at the requested thumbnail size
  (default 128 px, minimum 64) and encode the base colour map as PNG.
- **Project** — load and validate the project file, evaluate it at the thumbnail size and
  encode its base colour map.
- **Saved group** — build a small preview project that embeds the containing project's
  group definitions, adds a group instance with default parameters, connects exposed
  inputs to default uniform sources and connects exposed outputs to material inputs
  (matching names such as `basecolor`, `height`, `roughness`, `metallic`, `ao` when
  possible, otherwise height/base colour), then evaluate that project at the thumbnail
  size. A group that cannot form a valid preview is reported under `failed`; the rest of
  the refresh continues.

`glaze library thumbnails [--size N]` refreshes the cache:

- If a thumbnail PNG exists and its cache record's `source_hash` equals the entry's
  current `source_hash`, it is reused.
- If the PNG is missing, or the source file content changed (new `source_hash` after a
  scan), the thumbnail is regenerated from the new render.
- Stale thumbnail files for entries that are no longer in the index are removed when
  safe.
- One failed render is recorded with its id and error; other entries still render.

Thumbnails are not embedded in `.glaze` files. `.glaze-library/` is a cache folder, not a
project format.

## Search and filters

`glaze library list` filters preserve the deterministic index order:

```bash
glaze library list --query brick
glaze library list --tag stone_base
glaze library list --category group
glaze library list --preset terrain_material
glaze library list --group-source preset:terrain_material
glaze library list --query wood --json
```

`--query` is a case-insensitive substring match over name, description, tags, preset id
and group source. `--tag`, `--category`, `--preset` and `--group-source` are
case-insensitive filters. `--json` prints the filtered entries and their count.

## Exporting a library entry

```bash
glaze library export preset:brick_wall --out out/library
glaze library export project:brick_sample-e13e45c0 --out out/library
glaze library export group:stone_base-5d00a8b0 --out out/library
```

`export` writes a valid `.glaze` project for the entry and copies the cached thumbnail
beside it as `<stem>_thumb.png` when a thumbnail exists. Preset entries are parsed from
the embedded preset; project entries are loaded and saved; group entries are written as a
preview project that embeds the group and instantiates it. The result can be opened with
`glaze validate`, `glaze render`, `glaze export` or the editor.

## Editor Library panel

Open the **Library** panel (or run `glaze-app --view library` for the showcase state).
It provides:

- a grid of real cached thumbnail images;
- a search box and category, tag, preset and group-source filters;
- a details preview for the selected entry;
- **Open project** for project entries, **New from preset** for preset entries and
  **Insert group** for saved-group entries (copies the group and nested dependencies into
  the open graph, allocates unique ids and wires default uniform sources for exposed
  inputs; the new instance is selected and the edit is undoable).

Scanning and thumbnail generation run in a background worker thread. The UI polls the
worker without blocking the canvas. Cached thumbnails are loaded from the library folder;
missing ones are rendered by the worker at 128 px. The panel shows progress and errors
instead of freezing the window.

Relevant environment variables and flags for screenshot automation:

- `GLAZE_LIBRARY_SOURCE` or `--library-source <dir>` — folder to scan (default
  `examples/library` if it exists, otherwise the current directory).
- `GLAZE_LIBRARY_DIR` or `--library-dir <dir>` — cache folder.

## Command and tool summary

- CLI: `glaze library scan|list|thumbnails|export` (see [CLI.md](CLI.md)).
- MCP: `glaze_scan_library`, `glaze_list_library`, `glaze_get_library_entry`,
  `glaze_create_project_from_library` (see [MCP.md](MCP.md)).
- Core API: `glaze_core::library::{scan_library, load_library_index, search_library,
  refresh_thumbnails, export_library_entry, load_entry_project, project_from_group,
  insert_group_into_project}`.

## Example data

`examples/library/` contains four `.glaze` projects generated from built-in presets at
resolution 256 (`brick_sample`, `painted_metal_sample`, `wood_sample`, `terrain_sample`).
Its README and `scripts/build-library-examples.sh` state that they are generated demo
data, not hand-authored materials. A first scan of that folder finds 14 presets, 4
projects and 2 saved `stone_base` groups (20 entries total), with no skipped files.

## Limits

- Metadata is plain project/group data plus derived tags. There are no user-authored
  licence fields, star ratings, favourites, collections or remote pack downloads.
- Thumbnails are base-colour renders only; there are no normal/ORM thumbnails and no
  embedded thumbnails in `.glaze` files.
- Scanning is explicit (`scan`, editor open or MCP scan). The library does not watch
  folders for changes; run scan again after editing or adding files.
- Group previews use default parameters and synthetic uniform inputs for exposed inputs;
  they show the group as a usable material preview, not a user-specific input setup.
- The index and thumbnail cache are local files under the library folder. They are not
  synchronized between machines.
