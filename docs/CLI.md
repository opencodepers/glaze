# Glaze CLI reference

Binary: `glaze` (crate `glaze-cli`). Run `glaze --help` or `glaze <command> --help` for the built-in help. `glaze --version` prints `glaze 3.9.0`.

The native editor binary `glaze-app` is documented in the [glaze-app section](#glaze-app-editor-binary) at the end of this file.

All commands exit `0` on success and non-zero on failure. Errors go to stderr as one line starting with a stable code, for example `error: E_VALIDATION: node 'material' (material): missing input 'base_color' (color): ...`. Codes: `E_IO`, `E_PARSE`, `E_VERSION`, `E_FORMAT`, `E_VALIDATION`, `E_EVALUATION`, `E_RENDER`, `E_USAGE`, `E_NOT_FOUND`.

Commands that render lit previews (`render` without `--no-previews`, `preview --mode lit`, `batch` preview jobs, `bench`) need a wgpu adapter (Vulkan, Metal or DX12). On a machine with only Mesa llvmpipe, Glaze works but prints a note that the adapter is a software rasteriser.

## `glaze new`

```
glaze new [OPTIONS] <PATH>
  --preset <ID>       Start from a built-in preset instead of the starter graph
  --name <NAME>       Project name (defaults to the file stem)
  --resolution <N>    Square resolution, 64..=4096 [default: 512]
  --seed <N>          Master seed
  --force             Overwrite an existing file
```

Creates a validated `.glaze` project (format version 6). Preset ids: `brick_wall`, `wood_planks`, `rusted_metal`, `concrete`, `fabric_weave`, `cobblestone`, `worn_pavement`, `terrazzo_tiles`, `deco_starburst`, `painted_metal`, `engine_trim`, `layered_stone_wall`, `laminated_floor`, `terrain_material`, `brushed_steel`, `cast_iron`, `copper_patina`, `sandstone`, `marble`, `oak_parquet`, `burlap`, `velvet`, `asphalt`, `mossy_ground`, `enamel_paint`, `comic_ink`.

```bash
glaze new wall.glaze --preset brick_wall --resolution 1024
glaze new scratch.glaze --name "Scratch" --seed 7
```

## `glaze info`

```
glaze info [--json] <FILE>
```

Shows project name, description, format version, resolution, seed, node and connection counts, output node, base material, layer count and layer summaries, validation status and, for `--json`, the full summary object (`layers` is included and `base_material` names the unreferenced base material node).

## `glaze validate`

```
glaze validate <FILE>
```

Validates strictly: JSON shape, format name, format version, node ids and types (including plugin-supplied types and group nodes), duplicate ids, parameter names, types and ranges, connections to existing nodes and ports, type compatibility, required inputs, cycles, the presence of a `material` node or the `pbr_*` marker set, format v3 group definitions and exposed ports, v1/v2 migration, and the layer rules: unique valid layer ids and names, known blend modes, opacity 0..=1, one unique `material` node per layer, one unreferenced base material, and gray-only mask outputs. Prints every error it finds, not only the first. Newer format versions report `E_VERSION` with an "upgrade Glaze" message.

## `glaze migrate`

```
glaze migrate [--out <PATH> | --in-place] [--json] <FILE>
```

Migrates a format v1 or v2 `.glaze` file losslessly to v3 and validates the result before writing. Exactly one of `--out` or `--in-place` may be given; `--in-place` replaces the input atomically. `--json` prints `{path, out, from_version, to_version, migrated, changed}`. Migrating an already v3 file succeeds with `migrated: false`. On any error the command exits non-zero and writes nothing. See [MIGRATION.md](MIGRATION.md) and the compatibility guarantee in [FORMAT.md](FORMAT.md).

## `glaze nodes`

```
glaze nodes [QUERY] [OPTIONS]
  --category <CAT>   generator | mask | filter | adjustment | operation | color | post | pbr
  --full             Print full port and parameter details
  --json             Machine-readable JSON ({"count", "nodes": [...]})
  --markdown         Print the full node reference (this is docs/NODES.md)
```

With no query and no `--full`, prints one line per node type (74 built-in types in eight categories, plus plugin-supplied nodes from the active plugin registry). A query matches id, documentation, parameter names and plugin ids, case-insensitive. `post` lists the eight v0.4.0 finishing nodes. Plugin nodes appear in their declared category with a `plugin:<plugin_id>` source marker and are marked `(plugin-supplied by <plugin_id>)` in `--full`. `--json` adds `"plugin": true`, `"source": "plugin"` and `"plugin_id"` for plugin nodes (and `"plugin": false` for built-ins). `--markdown` prints the built-in reference plus a plugin-supplied nodes section when plugins are loaded.

```bash
glaze nodes
glaze nodes voronoi --full
glaze nodes --category generator
glaze nodes plugin_checker_tile --full
glaze nodes --category post --json
glaze nodes tonemap --full
glaze nodes --markdown > docs/NODES.md
```

## `glaze plugins`

```
glaze plugins list [--json]
glaze plugins validate <PATH>
glaze plugins install <PATH>
glaze plugins remove <ID>
glaze plugins example --out <DIR>
```

Every CLI command loads declarative plugins at startup from `GLAZE_PLUGINS_DIR` when set, otherwise from `./plugins` next to the current working directory. Plugin specs are plain JSON (no native code); see [PLUGINS.md](PLUGINS.md).

- `list` loads the plugins folder, prints each installed plugin with its plugin-supplied node ids/categories, reports invalid spec files with their error and `(skipped)` on stderr, and still lists good plugins. `--json` prints `{plugins_dir, plugin_count, node_count, issue_count, plugins, issues}`.
- `validate <path>` strictly validates one spec: format name/version, known fields only, plugin/node id rules, cannot shadow a built-in id, typed parameters with ranges and defaults, template graph references/ports, expressions and output bindings. On success prints `VALID plugin ...` and exits 0; on failure prints `INVALID plugin spec ...` with the reason and exits non-zero.
- `install <path>` validates the spec, rejects an id or node id already installed, creates the plugins folder, copies the JSON file there and prints the installed path and node ids. Already-installed identical files are reported without error. Exits non-zero on a bad spec or conflict.
- `remove <id>` finds the installed JSON whose plugin id matches `<id>` in the plugins folder, deletes only that file and prints what it removed; exits non-zero if not found.
- `example --out <dir>` writes the shipped example plugin (`plugin_checker_tile.json`) into `<dir>`, creating the folder, and prints the path.

```bash
glaze plugins example --out /tmp/glaze-plugins
glaze plugins validate /tmp/glaze-plugins/plugin_checker_tile.json
GLAZE_PLUGINS_DIR=/tmp/glaze-plugins glaze plugins list
GLAZE_PLUGINS_DIR=/tmp/glaze-plugins glaze plugins install plugins/plugin_checker_tile.json
GLAZE_PLUGINS_DIR=/tmp/glaze-plugins glaze plugins remove cudic_checker_tile
```

## `glaze groups`

```
glaze groups list [<FILE>] [--json]
glaze groups create <FILE> --select <IDS> --name <NAME> [--out <PATH>]
glaze groups expand <FILE> [--out <PATH>]
glaze groups flatten <FILE> [--node <ID> ...] [--out <PATH>] [--json]
```

Saved groups are subgraphs stored inside the `.glaze` v3 document (see [GROUPS.md](GROUPS.md)). Group instances are nodes with `"type": "group"` and a `"group"` reference; evaluation expands them deterministically before running the existing engine.

- `list <file>` loads and validates the project and prints each group definition (id, name, node and internal connection counts, exposed inputs/outputs, exposed parameters) and each group instance. `--json` prints `{path, project, group_count, instance_count, groups, instances}`. With no file, lists built-in presets that contain groups (`terrain_material` reuses one `stone_base` group twice) and prints a hint; `--json` returns that preset summary.
- `create <file> --select <ids> --name <name> [--out <path>]` creates a group from selected top-level nodes. `<ids>` is a comma-separated list and `--select` may be repeated. Boundary connections become exposed ports automatically; the group replaces the selection with one instance node. Writes v3 to `--out` (default: overwrite the input after saving) and prints the group id, instance node id, exposed ports and output path. Exits non-zero for unknown/terminal nodes or invalid names.
- `expand <file> [--out <path>]` validates the project and deterministically expands every group instance into a flat graph (no groups, no group nodes). With `--out`, saves the flat project to that path and prints counts; without `--out`, prints the flat summary and node ids without modifying the input.

- `flatten <file> [--node <id> ...] [--out <path>] [--json]` bakes group instances (including nested groups) into plain nodes and prunes unreferenced group definitions. With no `--node`, every top-level group instance is flattened; repeat `--node` to choose instances. Writes `--out` or overwrites the input and prints the plain node ids and remaining counts; `--json` returns `{path, out, flattened, nodes, connections, groups_before, groups_after, group_instances_remaining}`. Rendered maps are identical before and after flatten.

```bash
glaze groups list examples/materials/terrain_material.glaze
glaze groups create wall.glaze --select brick_raw,bricks --name "Brick Core" --out wall_grouped.glaze
glaze groups expand wall_grouped.glaze --out wall_flat.glaze
glaze groups flatten wall_grouped.glaze --out wall_flattened.glaze --json
glaze groups list wall_grouped.glaze --json
```

## `glaze library`

```
glaze library scan <DIR> [--library <DIR>] [--json]
glaze library list [--library <DIR>] [--query <TEXT>] [--tag <TAG>] [--category <CATEGORY>] [--preset <ID>] [--group-source <SOURCE>] [--favourite] [--min-stars <N>] [--json]
glaze library rate <ID> [--stars <N>] [--favourite] [--unfavourite] [--library <DIR>] [--json]
glaze library pack-export <IDS>... --out <DIR> [--library <DIR>] [--json]
glaze library pack-import <PACK> --into <DIR> [--json]
glaze library watch <DIR> [--library <DIR>] [--interval-ms <N>] [--once] [--size <N>] [--json]
glaze library thumbnails [--library <DIR>] [--size <N>] [--json]
glaze library export <ID> --out <DIR> [--library <DIR>] [--json]
```

The library indexes all 26 built-in presets (tagged with their family), every valid `.glaze` project found recursively under `<DIR>` and every saved group in those projects. Source files are read only; scanning never changes them. The index and thumbnail cache live in the library folder: `--library` if given, else `GLAZE_LIBRARY_DIR`, else `.glaze-library` in the current folder.

- `scan <dir>` walks the folder in sorted order, parses and validates each `.glaze` file, writes `index.json` and prints entry counts by source (presets, projects, groups) and every skipped file with its reason (malformed JSON, future format version, invalid graph, or unreadable file). Output order is deterministic. `--json` includes `counts`, `skipped` and the full `entries` list.
- `list` loads the saved index and prints deterministic rows or JSON (`{library_dir, count, entries}`). `--query` matches name, description, id, category, tags, preset and group source; `--tag`, `--category` (`preset`, `material`, `group`), `--preset` and `--group-source` (for example `preset:terrain_material` or the project path) filter exactly. `--favourite` keeps favourites and `--min-stars N` (1..=5) keeps entries rated at least N stars. Each row shows stars/favourite and whether a cached thumbnail exists.
- `rate <id> [--stars N] [--favourite] [--unfavourite]` stores a 0..=5 star rating (`0` clears) and/or favourite flag in `<library>/ratings.json`, prints the saved rating, and never modifies source projects.
- `pack-export <id>... --out <dir>` writes a portable library pack (`pack.json`, `.glaze` projects and cached thumbnails) for the chosen entries. `pack-import <pack> --into <dir>` validates the pack, writes its projects into `<dir>` with collision-safe names and copies thumbnails. Both print what they did; bad ids or packs exit non-zero.
- `watch <dir> [--interval-ms N] [--once]` scans once and renders missing thumbnails, then polls every interval (default 2000 ms, minimum 10) and prints a `Rescanned` line (or JSON event) whenever a `.glaze` file is added, removed or changed (hashed from relative path, size and modification time; hidden folders ignored). `--once` scans once, prints the snapshot hash and exits. `--json` prints one JSON object per scan event. Stop with Ctrl+C.
- `thumbnails` renders a real base-colour map thumbnail for every indexed entry at `--size` (default 128, minimum 64), writes PNGs under `<library>/thumbnails/` and records source content hashes in `thumbnails.json`. Unchanged entries are reused; changed or missing sources are rendered again. One failed entry is reported and does not stop the rest; the command exits non-zero if any entry failed.
- `export <id> --out <dir>` writes a valid `.glaze` project for a preset, project or saved-group entry into `<dir>` and copies its cached thumbnail beside it when present. The project can be opened directly with `glaze validate`, `glaze render`, `glaze export` or the editor.

```bash
glaze library scan examples/library
glaze library list --category group
glaze library list --query brick --json
glaze library thumbnails --size 128
glaze library rate preset:marble --stars 5 --favourite
glaze library list --favourite --min-stars 4
glaze library pack-export preset:brick_wall preset:marble --out pack/
glaze library pack-import pack/ --into imported/
glaze library watch examples/library --interval-ms 2000   # Ctrl+C to stop
glaze library watch examples/library --once --json       # one scan and exit
glaze library export preset:brick_wall --out out/library
glaze library export group:stone_base-5d00a8b0 --out out/library
```

See [LIBRARY.md](LIBRARY.md) for the entry fields, cache invalidation rules and limits.

## `glaze pack`

```
glaze pack install-starter [--library <DIR>] [--json]
glaze pack install <PACK_DIR> [--library <DIR>] [--json]
glaze pack list [--library <DIR>] [--json]
glaze pack remove <ID> [--library <DIR>] [--json]
glaze pack export <PROJECT> --out <DIR> [--id <ID>] [--name <NAME>] [--description <TEXT>] [--group <GROUP_ID>] [--thumbnail <IMAGE>] [--json]
glaze pack insert <PACK>/<GROUP_PRESET> <PROJECT> [--out <FILE>] [--library <DIR>] [--json]
glaze pack material <PACK>/<MATERIAL> --out <FILE> [--library <DIR>] [--json]
glaze pack apply <PACK>/<PRESET> <PROJECT> --node <ID> [--out <FILE>] [--library <DIR>] [--json]
```

Installs, lists, removes, saves and applies `glaze-pack` v1 preset packs under `<library>/packs/<id>/`. The bundled starter pack has two material presets (`marble`, `copper_patina`), the `stone_base` group preset with a preview thumbnail and two node presets (`fine_value_noise`, `shallow_bricks`); extra example packs are in `examples/packs/metals` and `examples/packs/groups`. `export` saves a graph (or one saved group with `--group`) as a new pack with an optional thumbnail; `insert` inserts a group preset into a graph as a group instance; `apply` replaces the target node's parameters after checking the preset's node type and validates the project. `--library` falls back to `GLAZE_LIBRARY_DIR` or `.glaze-library`. See [PACKS.md](PACKS.md) for the manifest schema, validation and limits.

## `glaze worker`

```
glaze worker run <JOBS.json> [--jobs N] [--resume] [--progress] [--logs <DIR> | --no-logs] [--report <PATH>] [--worker-id <ID>] [--json]
```

Runs one batch job file headlessly for a remote or farm machine. It validates the job file first, runs with `--jobs N` workers (default 1, range 1–64), supports `--resume`, `--logs`/`--no-logs` and `--progress` exactly like `batch run`, and writes the stable `batch-report.json` schema via an atomic temp-file + rename to `--report` (default `batch-report.json` next to the job file). `--resume` reads the previous report from the same path. `--worker-id` (default from `GLAZE_WORKER_ID`, `HOSTNAME`, or `worker`) is echoed in the JSON summary and log prefix line. With `--json`, stdout is one JSON object: `{worker_id, jobs, report, total_jobs, ok, failed, cancelled, total_wall_ms, total_export_ms, total_output_bytes, exit_code}`. Exit codes: `0` all jobs ok, `2` any job failed or was cancelled, `1` usage or validation error (invalid jobs print all issues). This is a worker process only; there is no queue server, job leasing, heartbeat or network protocol. See [BATCH.md](BATCH.md).

## `glaze graph`

```
glaze graph [OPTIONS] <FILE>
  --format <FORMAT>  text (default) | dot | mermaid | svg | png
  --output <FILE>    Output file (required for png, optional for svg; other formats print to stdout)
```

`text` prints nodes in evaluation order with parameters and connections. `dot` and `mermaid` are deterministic text formats. `svg` and `png` are drawn by Glaze itself with a deterministic layered layout (no Graphviz binary needed).

v3.6.0 adds three graph tools as subcommands (the file still comes before or after the subcommand flags as shown):

```
glaze graph tidy PROJECT [--in-place | --out FILE] [--json]
glaze graph unused PROJECT [--json]
glaze graph collapse PROJECT --nodes ID,ID --name NAME [--json]
```

- `tidy` lays out every node by dependency depth (longest path from a source) with fixed 220x90 node boxes, 60 px horizontal gaps, 40 px vertical gaps and 40 px margins. Nodes in the same layer are sorted by id, so the result is deterministic; running tidy twice moves 0 nodes. It writes the project in place by default or to `--out FILE`.
- `unused` lists nodes outside every path to a material, `baked_material` or `channel` output; if the project has no output node, literal dead ends with no outgoing links are listed. Output is sorted by node id and `--json` prints the report `{project, count, nodes}`.
- `collapse` wraps the comma-separated node ids into one saved group, reconnects external links through exposed input/output ports, validates the result and saves the project. `--json` prints the collapse report.
- All three reject invalid projects first, including strict curve errors that name the failing 0-based point index.

```bash
glaze graph wall.glaze
glaze graph wall.glaze --format png --output wall_graph.png
glaze graph wall.glaze --format mermaid
```

## `glaze layer`

```
glaze layer list <FILE> [--json]
glaze layer add [OPTIONS] <FILE> <ID>
  --name <NAME>          Display name (defaults to the id)
  --material <MATERIAL>  Existing material node to use for the layer
  --mode <MODE>          normal | add | multiply | overlay | screen | max | min | height [default: normal]
  --opacity <OPACITY>    Opacity 0..=1 [default: 1]
  --mask <MASK>          Blend mask as node.port (must be a gray output)
glaze layer remove <FILE> <ID>
glaze layer reorder <FILE> <ID> <INDEX>
glaze layer set [OPTIONS] <FILE> <ID>
  --name <NAME>          Display name
  --mode <MODE>          Blend mode
  --opacity <OPACITY>    Opacity 0..=1
  --mask <MASK>          Blend mask as node.port, or "none" to clear
  --muted <true|false>   Mute or unmute the layer
  --solo <true|false>    Solo or unsolo the layer
glaze layer flatten <FILE> [--out FILE] [--json]
```

`list` prints the layer stack bottom to top with material node, mode, opacity, mask, mute/solo flags, and the base material node id. `--json` prints `{file, version, base_material, layers: [...]}`. `add` creates a starter layer graph (fBm height, colour ramp, uniform roughness/metallic/AO and a `material` node with ids `<id>_height`, `<id>_base`, `<id>_rough`, `<id>_metal`, `<id>_ao`, `<id>_material`) unless `--material` names an existing unreferenced `material` node. `remove` deletes the layer and prunes its material node and any nodes used only by that layer graph. `reorder` moves a layer to a zero-based index (`0` is the first layer over the base). `set` changes any combination of name, mode, opacity, mask, mute and solo; `--mask none` clears the mask. All commands validate the project after editing, save it as format v3 and keep layer ids unique. Errors use the stable codes above (`E_NOT_FOUND` for an unknown layer or node, `E_USAGE` for bad ids/modes/opacity and `E_VALIDATION` for mask/validation failures).

`layer flatten` (v1.9.0) bakes the whole stack — base material, every layer with its mask, opacity, mute/solo state and blend mode — into one `baked_material` node whose `stack` text parameter holds the serialized project of the stack. It replaces the graph, clears layers, connections, groups and animation, validates the result and re-evaluates the embedded stack, so rendered maps are byte-identical to the live stack. `--out` writes to a new file instead of replacing `<FILE>`; `--json` prints `{path, project, report}` with `layer_count`, `active_layers`, `node_id`, layer/node/connection counts before and after, `stack_bytes` and `animation_cleared`. The stack JSON is limited to 4,000,000 characters. `--device auto|cpu|gpu` is also accepted on `glaze render` (v1.9.0) and selects how the maps are evaluated before export.

```bash
glaze layer list examples/materials/painted_metal.glaze
glaze layer add wall.glaze dust --name "Dust" --mode overlay --opacity 0.4 --mask wear.out
glaze layer set wall.glaze dust --mask none --muted true --opacity 0.25
glaze layer reorder wall.glaze dust 0
glaze layer flatten wall.glaze --out wall_baked.glaze --json
glaze layer remove wall.glaze dust
```

## `glaze render`

```
glaze render [OPTIONS] --out <OUT> <FILE>
  --out <DIR>                    Output folder for the map set
  --size <N>                     Square map size in pixels (default: project resolution)
  --bit-depth <8|16>             Bit depth for linear data maps [default: 8]
  --normal <opengl|directx>      Normal map convention [default: opengl]
  --no-previews                  Skip preview_lit.png (wgpu); maps and preview_tiled.png are still written
  --preview-size <N>             Lit preview size [default: 768]
  --device <auto|cpu|gpu>        Evaluation device (default: auto, or GLAZE_EVAL_DEVICE) [v1.9.0]
```

Exports:

| File | Content | Format |
|---|---|---|
| `basecolor.png` | base colour | always 8-bit sRGB RGB |
| `height.png` | height field | linear grayscale, 8 or 16 bit |
| `normal.png` | tangent-space normal from height | linear RGB, 8 or 16 bit, chosen convention |
| `roughness.png` | roughness | linear grayscale, 8 or 16 bit |
| `metallic.png` | metallic | linear grayscale, 8 or 16 bit |
| `ao.png` | ambient occlusion | linear grayscale, 8 or 16 bit |
| `orm.png` | packed channels R=AO, G=roughness, B=metallic | linear RGB, 8 or 16 bit |
| `preview_tiled.png` | 2×2 tiled base colour | 8-bit sRGB RGB |
| `preview_lit.png` | lit PBR preview | 8-bit sRGB RGB, present unless `--no-previews` |
| `manifest.json` | material name, resolution, seed, conventions, file list with FNV-1a 64 fingerprints | JSON |

`preview_lit.png` always lights with the OpenGL convention: when `--normal directx` is given, the shader flips green back internally, so the lit preview matches the exported DirectX normal map.

`glaze render` is the legacy v0.4.0 path and stays byte-identical for 8-bit PNG output; use `glaze export` for new interchange formats and targets.

## `glaze export`

```
glaze export [OPTIONS] --out <OUT> <FILE>
  --out <DIR>                    Output folder for exported maps and manifest.json
  --target <TARGET>              generic | unity | unreal | gltf | usd [default: generic]
  --format <FORMAT>              png8 | png16 | exr-half | exr-float | tiff8 | tiff16 [default: png8]
  --color-space <MODE>           auto | linear | srgb [default: auto]
  --size <N>                     Square map size in pixels, 64..=4096 (default: project resolution)
  --maps <LIST>                  Comma separated subset of basecolor,height,normal,roughness,metallic,ao,orm [default: all]
  --material                     Write the portable material description (glTF .gltf JSON; USD always writes .usda)
  --glb                          glTF target: also embed the PNG maps and a swatch quad in <name>.glb
  --normal <opengl|directx>      Normal convention for the generic target [default: opengl]
  --json                         Print the export report (eval/export timings and manifest) as JSON
```

Writes the target's maps and `manifest.json` (`format: "glaze-export"`) without previews and without a GPU. Outputs at 2048 px and above use memory-aware streaming evaluation (`GLAZE_EVAL_STREAMING=1` forces it, `0` disables). `--format exr` means `exr-half`, `tiff` means `tiff8`. `--color-space auto` encodes `basecolor` and `ao` as sRGB and keeps `height`, `normal`, `roughness`, `metallic` and `orm` linear; `linear` and `srgb` force the encoding for every selected map. Target naming, channel packing, colour space, assumptions and the material descriptions are documented in [EXPORT.md](EXPORT.md).

```bash
glaze export examples/materials/engine_trim.glaze --out out/unity --target unity --format png8
glaze export examples/materials/engine_trim.glaze --out out/unreal --target unreal --format png16
glaze export examples/materials/engine_trim.glaze --out out/gltf --target gltf --format png16 --material
glaze export examples/materials/engine_trim.glaze --out out/gltf-glb --target gltf --format png8 --glb
glaze export examples/materials/engine_trim.glaze --out out/usd --target usd --format png8 --material --size 512
glaze export examples/materials/engine_trim.glaze --out out/exr --format exr-float --color-space linear --maps height,normal,roughness
```

## `glaze import`

```
glaze import [OPTIONS] <FILE>
  --out <PROJECT>      Output .glaze project (required)
  --name <NAME>        Override the imported material name
  --json               Print the parsed material description as JSON
```

Reads a Glaze-written glTF (`.gltf`) or USD (`.usda`) material description back, prints/keeps its name, texture references and factors, and writes a valid `.glaze` project (format v5, 512 px) whose description records the imported material. Since v2.5.0 every recorded texture reference becomes an `image` node whose path is resolved against the description file folder (sRGB for base colour, linear for data maps); the image nodes feed the `material` node, ORM is unpacked through `channel_split` (R = AO, G = roughness, B = metallic), and missing required maps fall back to uniform constants, so an imported material evaluates instead of being an inert starter graph. The reader covers Glaze-generated material files; it is not a general glTF/USD importer. See [EXPORT.md](EXPORT.md).

```bash
glaze import out/gltf/Engine_Trim.gltf --out out/engine_imported.glaze
glaze import out/usd/Engine_Trim.usda --out out/engine_usd_imported.glaze --name "USD Imported" --json
```

## `glaze preview`

```
glaze preview [OPTIONS] --out <FILE> <FILE>
  --out <FILE>                   Output PNG path
  --mode <lit|tiled>             lit: wgpu PBR preview; tiled: 2x2 wrapped repetition [default: lit]
  --map <MAP>                    Map for --mode tiled: basecolor, height, normal, roughness, metallic, ao, orm [default: basecolor]
  --size <N>                     Square map size evaluated before previewing (default: project resolution)
  --preview-size <N>             Output size for lit preview [default: 768]
  --normal <opengl|directx>      Normal convention
```

`--mode tiled` is CPU only and writes an 8-bit RGB PNG of the map repeated 2×2. `--mode lit` renders the offscreen wgpu shader; on a software adapter it prints `note: the wgpu adapter is a software rasteriser; no hardware GPU acceleration was used.`

```bash
glaze preview wall.glaze --out wall_lit.png --size 512 --preview-size 768
glaze preview wall.glaze --out wall_height_2x2.png --mode tiled --map height --size 512
```

## `glaze tile-check`

```
glaze tile-check [OPTIONS] <FILE>
  --size <N>   Square map size (default: project resolution)
  --json       Print JSON reports
```

Evaluates the project and checks all seven material maps. For each map and axis it compares the worst pixel jump across the wrap seam with the worst jump between ordinary neighbours inside the image. A map passes when `seam <= interior * 1.35 + 0.01` on both axes. This catches hard cuts without false alarms on legitimately hard patterns such as brick gaps or checkerboards. Exit code is non-zero if any map fails.

## `glaze batch`

```
glaze batch run <JOBS.json> [--jobs N] [--resume] [--progress] [--logs <DIR> | --no-logs]
glaze batch validate <JOBS.json>
glaze batch <LEGACY-JOBS.json>
```

The batch farm runs interchange export jobs from a strict JSON job file. Each job has `project`, `out`, `target`, `format`, `size`, `maps` and optional `id` and `material`. Relative paths resolve against the folder that contains the job file.

- `batch validate <jobs.json>` checks JSON shape, unknown fields, ids, project paths (loads and validates each project without rendering), output paths (not an existing regular file), target, format, size, map names and duplicates. It creates no files or folders. Valid files print `VALID batch job file ...`; invalid files print every issue and exit non-zero.
- `batch run <jobs.json> [--jobs N]` validates first, then runs every job. `--jobs N` (default 1) runs up to N independent jobs at the same time. With one worker a job evaluates independent graph nodes on the `--threads N` / `GLAZE_THREADS` CPU pool (default all available CPU threads; `1` forces serial); with N above 1 each job stays on one thread so workers do not oversubscribe. Batch and queue reports include each job's `threads_used` and incremental cache hit/miss timings. `run` prints per-job status, wall time, export time, file count, output bytes and output folder, then summary counts and the report path. It writes `batch-report.json` next to the job file with per-job status, timings, output sizes and FNV-1a 64 hashes of every exported file. A failed job is recorded and the other jobs still run; the command exits non-zero at the end if any job failed. Results and report order follow the job file order, and per-job output hashes are identical for `--jobs 1` and `--jobs N`.
- `--resume` reuses an `ok` job from the recorded `batch-report.json` when its settings match and every output file still exists with the same size; reused jobs print `[ok/resumed]` and are marked `resumed: true`. `--logs <dir>` writes one log per job (default `batch-logs/` next to the job file); `--no-logs` disables logs. `--progress` prints `[start i/n] <id>` and `[done i/n] <id>` lines.
- `batch <legacy-jobs.json>` keeps the v0.3–v0.6 op-based runner. Each legacy job has an `op` (`render`/`export`, `preview`, `tile-check`, `graph`) and runs sequentially; the summary prints `[ok]`/`[fail]` per job and `Batch finished: N ok, M failed, T total.`

```bash
glaze batch validate examples/batch/jobs.json
glaze batch run examples/batch/jobs.json --jobs 2
glaze batch legacy_jobs.json
```

```json
{
  "jobs": [
    {
      "id": "brick_gltf",
      "project": "../materials/brick_wall.glaze",
      "out": "../../batch-out/brick_gltf",
      "target": "gltf",
      "format": "png16",
      "size": 64,
      "maps": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"],
      "material": true
    }
  ]
}
```

See [BATCH.md](BATCH.md) for the full schema, validation errors, report format and the worked example.

## `glaze presets`

```
glaze presets [--write <DIR>] [--json]
```

Lists the 26 built-in materials across seven families (metal, stone, wood, fabric, ground, paint, stylised). `--write DIR` writes every preset `.glaze` file into `DIR`. `--json` prints `{"count": 26, "presets": [...]}` with node, connection and layer counts. The export-oriented v0.5.0 preset is `engine_trim` (2 layers plus post chain, checked in every export target); the v0.4.0 layered presets are `painted_metal` (2 layers), `layered_stone_wall` (1 lapped layer in `height` mode) and `laminated_floor` (2 layers); the v0.6.0 grouped preset is `terrain_material` (one saved `stone_base` group reused twice with different exposed parameters). v1.0.0 adds twelve presets: `brushed_steel`, `cast_iron`, `copper_patina` (metal); `sandstone`, `marble` (stone); `oak_parquet` (wood); `burlap`, `velvet` (fabric); `asphalt`, `mossy_ground` (ground); `enamel_paint` (paint); `comic_ink` (stylised).

## `glaze mcp`

```
glaze mcp
```

Runs the MCP server on stdin/stdout (newline-delimited JSON-RPC 2.0) and loads the active plugin registry at startup. Diagnostics go to stderr only. The standalone binary `glaze-mcp` does the same. It exposes 82 tools, including plugin listing/validation, group creation/expansion/flatten, pack install/list/export/remove/apply/insert/material, library scan/search/get/create-project tools and the editor/export helpers. See [MCP.md](MCP.md).

## `glaze mcp-docs`

```
glaze mcp-docs [--output <FILE>]
```

Prints the generated MCP reference (the content of `docs/MCP.md`, 82 tools).

## `glaze eval`

```
glaze eval <file> [--size N] [--incremental] [--repeat N] [--device auto|cpu|gpu] [--json]
```

Evaluates a validated project. Without `--incremental` it runs one pass through
`glaze_render::evaluate_project` with the chosen evaluation device (default `Auto`, or
`GLAZE_EVAL_DEVICE`): `Auto` uses the GPU compute path only when a non-software wgpu
adapter exists and every node is GPU-supported, `Cpu` always uses the CPU path, and
`Gpu` prefers the GPU path (accepting a software adapter and labelling it). Unsupported
graphs and missing adapters fall back to the CPU with a reason. `--device` also accepts
`auto|cpu|gpu` on `glaze render` (v1.9.0). With `--incremental` it runs `--repeat` passes
(default 2, clamped to 1..=50) on one CPU `IncrementalEvaluator` and prints evaluated,
cached and total node counts plus milliseconds per pass; `--incremental --device gpu` is
rejected. `--size` overrides the project resolution (64..=4096). `--json` prints the same
data as JSON, including a `device` object with `requested`, `used`, `adapter`, `backend`,
`device_type`, `driver`, `driver_info`, `software` and `fallback_reason`.

## `glaze bench`

```
glaze bench [OPTIONS]
  --size <LIST>          Comma separated map sizes [default: 512,1024]
  --presets <LIST>       Comma separated preset ids [default: all 26 presets]
  --preview-size <N>     Lit preview size [default: 768]
  --json                 Machine-readable output
```

Measures single-run wall time for evaluation and for a wgpu lit preview for each preset/size, and reports the wgpu adapter name, backend, device type and whether it is a software rasteriser. Numbers are single runs on the current machine, not statistically robust benchmarks. See [PERFORMANCE.md](PERFORMANCE.md).

## `glaze-app` (editor binary)

The interactive editor is a separate binary, `glaze-app`, bundled in the release archives next to `glaze` and `glaze-mcp`. With no arguments it opens an editable starter project. It needs a window system (X11/Wayland, macOS or Windows) and a wgpu adapter; on headless Linux run it under Xvfb with Mesa llvmpipe (software Vulkan).

```
glaze-app [OPTIONS]
  --open <FILE>        Open a .glaze project
  --preset <ID>        Start from a built-in preset (or 'starter')
  --view <NAME>        Initial state: open, edit, export, errors, layers, post, groups, plugins, library, batch, settings (default: open)
  --library-source <DIR>  Library source folder for the Library panel
  --library-dir <DIR>     Library cache folder (default .glaze-library)
  --jobs-file <FILE>      Batch job file for the Batch panel
  --screenshot <PNG>   Save a real window frame to PNG and exit
  --size <WxH>         Window size in pixels [default: 1280x800]
  --frames <N>         Close automatically after N frames (smoke tests)
  --version            Print the version and exit
  --help               Print help
```

Inside the window:

- **Canvas:** drag empty space or the middle mouse button to pan, scroll to zoom, drag nodes to move them, drag from an output port to an input port to connect, drag a connected input to re-route it, right-click an input to disconnect, click a node to select it, and use the Nodes palette on the left to add nodes.
- **Inspector (right):** parameters for the selected node, label, reset buttons, input connections, delete node, plus project name, resolution and seed when nothing is selected.
- **Previews (right):** live wgpu lit preview and 2x2 tiled preview (map and OpenGL/DirectX normal choice). Both refresh when the graph or a parameter changes. The editor evaluates previews at up to 256 px and shows the wgpu adapter; a software rasteriser is labelled.
- **Toolbar and shortcuts:** New, From preset, Open (Ctrl+O), Save (Ctrl+S), Save As, Undo (Ctrl+Z), Redo (Ctrl+Shift+Z or Ctrl+Y), Export (Ctrl+E), Fit view, Delete node (Delete).
- **Export interchange panel:** destination, target (Unity, Unreal, glTF, USD, generic), format (PNG 8/16, EXR half/float, TIFF 8/16), colour space (auto, linear, sRGB), map size 64-4096, map selection, normal convention, material checkbox, tiled and lit previews with preview size, plus a live **Files to write** list computed from the same naming rules as `glaze export`.
- **Error list:** validation and evaluation errors with a Locate button that selects the node, centres the canvas and highlights the port in red.

Example automated runs (used by CI and the showcase):

```bash
# Open brick_wall, add a node, connect it, edit a parameter and save a real screenshot
xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset brick_wall --view edit \
  --size 1280x800 --screenshot editor-node-edit.png

# Open the export interchange panel over the graph
xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset brick_wall --view export \
  --size 1280x800 --screenshot editor-export.png
xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset engine_trim --view export \
  --size 1280x800 --screenshot editor-export-panel.png

# Open the layers panel (Painted Metal, last layer selected) and a post node
xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset painted_metal --view layers \
  --size 1280x800 --screenshot editor-layers.png
xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset painted_metal --view post \
  --size 1280x800 --screenshot editor-post.png

# Library panel with cached real thumbnails, and Batch panel with a finished report
GLAZE_LIBRARY_SOURCE="$PWD/examples/library" GLAZE_LIBRARY_DIR="$PWD/.glaze-library" \
  xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset brick_wall --view library \
  --size 1280x800 --screenshot editor-library.png
GLAZE_BATCH_FILE="$PWD/examples/batch/jobs.json" \
  xvfb-run -a -s "-screen 0 1280x800x24" \
  ./target/release/glaze-app --preset brick_wall --view batch \
  --size 1280x800 --screenshot editor-batch.png
```

## v1.6.0 commands: channels, presets and 3D preview

### `glaze channels <file>`

Exports the resolved channel set: `basecolor.png`, `roughness.png`, `metallic.png`,
`height.png`, `normal.png`, `ao.png`, `orm.png` and `channels.json`.

```sh
glaze channels examples/materials/engine_trim.glaze --out out/trim_channels
glaze channels examples/materials/engine_trim.glaze --out out/trim_channels --packed --bit-depth 16 --normal directx --size 2048 --json
```

- `--out DIR` output folder (required).
- `--packed` writes one stored `<Name>_channels.zip` with CRC32 and the same `channels.json`; no loose PNGs are written.
- `--bit-depth 8|16` data channel depth (default 8; base colour is always 8-bit sRGB RGB).
- `--normal opengl|directx` normal green convention (default opengl).
- `--size N` square size 64..=4096; 2048 and 4096 use streaming evaluation.
- `--json` prints channel sources, timings and the report.

Resolution order: a material node supplies the base map set, Channel nodes override named channels in node order, and a graph of Channel nodes without a material node starts from neutral defaults. A missing normal is generated from height.

### `glaze preset <file>`

One-click engine preset export:

```sh
glaze preset examples/materials/engine_trim.glaze --preset unity --size 2048 --out out/trim_unity
glaze preset examples/materials/engine_trim.glaze --preset unreal --size 1024 --out out/trim_unreal
glaze preset examples/materials/engine_trim.glaze --preset gltf --size 4096 --out out/trim_gltf --name "Engine Trim" --json
```

- `--preset unity|unreal|gltf` (aliases: urp/hdrp, ue/ue5, gltf2).
- `--size N` square size 64..=4096; use 1024, 2048 or 4096. 2048/4096 use streaming evaluation.
- `--out DIR` output folder (files are written directly there, plus `preset.json`).
- `--name NAME` file-name material name (default: project name).
- `--json` prints evaluation/export seconds and the full report.

What each preset writes: see the table in [EXPORT.md](EXPORT.md#one-click-engine-presets-v160).

### `glaze preview3d <file>`

Renders the channel set on a mesh with the wgpu PBR shader.

```sh
glaze preview3d examples/materials/engine_trim.glaze --out trim3d.png \
  --mesh sphere --env outdoor --light-yaw -35 --light-pitch 40 --preview-size 768 --size 256 --json
```

- `--mesh sphere|plane|cube` (default sphere).
- `--env studio|outdoor` (default studio).
- `--light-yaw DEG` around the vertical axis (default -35), `--light-pitch DEG` above the horizon (default 40, clamped to -10..85 in the editor).
- `--preview-size N` output PNG size (default 768).
- `--normal opengl|directx`, `--size N` (map resolution, default project resolution).
- `--json` includes adapter, software flag, timings and channel sources.

`glaze preview3d` needs a wgpu adapter (Vulkan, Metal or DX12); on Linux CI that is Mesa llvmpipe. No GPU or display is needed for `glaze channels` or `glaze preset`.

Editor views for screenshots: `--view preview3d` opens the 3D preview centre tab with the Channels panel in the inspector; `--view channels` adds Channel nodes to the preset graph, selects one and shows the Channels panel at the top of the inspector. Use `--theme dark` or `--theme light` for the Primer palette.

## Environment and headless notes

- `GLAZE_PLUGINS_DIR` selects the declarative plugins folder loaded at startup (default: `plugins` in the current working directory). Bad spec files in that folder are reported and skipped; they never crash a command. `glaze plugins list --json` and the MCP `glaze_list_plugins` tool report them.
- `GLAZE_LIBRARY_DIR` selects the library index and thumbnail cache folder (default: `.glaze-library` in the current working directory); `--library <DIR>` overrides it for one command. `GLAZE_LIBRARY_SOURCE` and `--library-source <DIR>` set the editor Library source folder; `GLAZE_BATCH_FILE` and `--jobs-file <FILE>` set the editor Batch job file. `glaze library scan` reads source projects only and never writes to the scanned folder.
- `glaze render --no-previews`, `glaze export`, `glaze import`, `glaze preview --mode tiled`, `glaze tile-check`, `glaze graph`, `glaze library`, `glaze batch run`/`validate` and legacy `glaze batch` jobs with `"previews": false`: no GPU or display needed.
- On a headless Linux box with Mesa llvmpipe, point Vulkan at the lavapipe ICD (`VK_ICD_FILENAMES` / `VK_DRIVER_FILES`) as described in [PERFORMANCE.md](PERFORMANCE.md). Glaze does not create a window; offscreen wgpu rendering works under llvmpipe without X11 or Wayland.
- No command modifies a file unless you point it at an output path; `new` refuses to overwrite unless `--force` is given.
- `glaze-app` needs an X display (or Wayland) and a wgpu adapter. On Linux CI install `xvfb`, `x11-xkb-utils` (xkbcomp is required by Xvfb), `xkb-data`, Mesa (`mesa-vulkan-drivers`, `libvulkan1`) and the usual X11 client libraries, then run it through `xvfb-run -a -s "-screen 0 1280x800x24"`. `glaze-app --screenshot` captures the real window frame through eframe/egui.
- The Linux `glaze` and `glaze-mcp` release binaries need glibc 2.35 or newer (highest symbol version `GLIBC_2.35` in published Linux archives, checked with `objdump -T`). The published `glaze-app` Linux binary links glibc symbols up to `GLIBC_2.39`, so `glaze-app` needs glibc 2.39 as published (for example Ubuntu 24.04). Release binaries are unsigned.

## `glaze preview3d` displacement flags (v1.7.0)

`--displacement S` (0 disables, default 0 in the CLI and 0.08 in the editor 3D view),
`--midlevel M` (0..=1, default 0.5) and `--density D` (8..=160, default 32) displace the
sphere, plane or cube from the height channel.

## `glaze mesh` (v1.7.0)

```
glaze mesh <FILE> --out <DIR> [--format obj|gltf|both] [--name NAME]
            [--mesh sphere|plane|cube] [--displacement S] [--midlevel M] [--density D]
            [--normal opengl|directx] [--size N] [--json]
```

Writes the displaced mesh with its material and textures: OBJ + MTL + `basecolor.png`,
`normal.png`, `orm.png`, or glTF 2.0 + BIN + the same maps. Needs no GPU.

## `glaze animate` (v1.7.0)

```
glaze animate <FILE> --out <DIR> [--format png|mp4|gif|all] [--fps N] [--frames N]
              [--preview-size N] [--mesh sphere|plane|cube] [--env studio|outdoor]
              [--light-yaw DEG] [--light-pitch DEG]
              [--displacement S] [--midlevel M] [--density D]
              [--normal opengl|directx] [--size N] [--json]
```

Renders the project's `animation` timeline to `frames/frame_%04d.png`, an H.264 MP4 and a
looping GIF (both through `ffmpeg` when requested). See [ANIMATION.md](ANIMATION.md).

## `glaze library builtin` (v1.7.0)

```
glaze library builtin [--query TEXT] [--category metals|wood|stone|fabric|terrain|glass|ceramic|organic]
                      [--id ID --out DIR] [--json]
```

Lists or searches the 26 built-in materials, or exports one material (or all matches)
as editable `.glaze` files into `DIR`. See [LIBRARY.md](LIBRARY.md).

## `glaze reuse` (v1.8.0)

```
glaze reuse save <FILE> --node <ID> --name <NAME> [--description TEXT] [--out FILE.glazepreset] [--json]
glaze reuse list [--json]
glaze reuse show <NAME> [--json]
glaze reuse apply <NAME> <FILE> [--out FILE] [--insert] [--json]
glaze reuse export <NAME> --out FILE.glazepreset
glaze reuse import <FILE.glazepreset> [--json]
glaze reuse remove <NAME>
```

Saves, lists, applies and shares reusable material and graph presets (`glaze-preset` v1,
`.glazepreset`). `--node material` saves a material preset; any other node saves that
node and its upstream closure as a graph preset. `apply` replaces the target graph,
layers and animation unless `--insert` is given. The store is `GLAZE_REUSE_DIR` or
`<library>/reuse-presets/`. See [REUSE.md](REUSE.md).

## v1.9.0: evaluation device and layer-stack flatten

```
glaze eval <FILE> --device auto|cpu|gpu
glaze render <FILE> --out DIR --device auto|cpu|gpu
glaze layer flatten <FILE> [--out FILE] [--json]
```

`--device` selects how the maps are evaluated: `auto` (default, or `GLAZE_EVAL_DEVICE`)
uses the GPU compute path only for a hardware wgpu adapter and a GPU-supported graph,
`cpu` always uses the CPU path, and `gpu` prefers the GPU path (accepting a software
adapter and labelling it in the `device` JSON object). `glaze layer flatten` bakes every
layer with its mask, opacity, mute/solo state and blend mode into one `baked_material`
node with byte-identical rendered maps; the optional `baked_material` stack text is
limited to 4,000,000 characters. See [releases/v1.9.0.md](releases/v1.9.0.md) and
[BENCHMARKS.md](BENCHMARKS.md).


## v2.0.0: packs, queue and free-form group commands

30 top-level commands in total; existing commands keep their flags and output.

### `glaze packs`

```
glaze packs install <pack-dir> [--library DIR] [--json]
glaze packs list [--library DIR] [--json]
glaze packs enable <id> [--library DIR] [--json]
glaze packs disable <id> [--library DIR] [--json]
glaze packs remove <id> [--library DIR] [--json]
```

Install, list, enable, disable and remove cross-project `glaze-pack` v2 folders carrying
materials, group presets, node presets and plugin specs. `list` prints each pack's enabled
state, counts, plugin specs and entry lines; `--json` returns `{ library, packs }` where
each pack has `enabled` and `plugins`. Install rejects bad or conflicting packs with a
clear error and non-zero exit, leaving the library and `pack-state.json` unchanged.
Enable/disable update `<library>/pack-state.json` and reload the plugin registry for the
process. The v1.4.0 `glaze pack list|install|install-starter|export|remove|apply|insert|
material` commands still work.

### `glaze queue`

```
glaze queue run <file> [--resume] [--progress] [--state FILE] [--json]
glaze queue status <file> [--state FILE] [--json]
glaze queue validate <file> [--json]
```

Run a `glaze-queue` v1 file headlessly (sequential, state written atomically after every
job to `<stem>.state.json`), resume intact `ok` jobs, print progress lines (`--progress`,
on stderr with `--json`), or show recorded job statuses. Exit codes: 0 all jobs ok, 2 any
job failed/cancelled/pending, 1 usage or validation error. See [BATCH.md](BATCH.md).

### `glaze groups` additions

```
glaze groups rename <file> <group> --name <name> [--description <text>] [--out FILE] [--json]
glaze groups expose <file> <group> --node <id> --port <port> [--output] [--name <exposed>] [--out FILE] [--json]
glaze groups unexpose <file> <group> --name <exposed> [--output] [--out FILE] [--json]
glaze groups reorder <file> <group> --name <exposed> --index N [--output] [--out FILE] [--json]
glaze groups dissolve <file> <group> [--out FILE] [--json]
```

Rename a definition, expose or unexpose an internal port as an input/output, move an
exposed port to a new zero-based index, or dissolve a definition (flatten its instances,
prune unused definitions, validate and save). `--out` writes to another file; without it
the input file is overwritten. See [GROUPS.md](GROUPS.md).

### Editor flags (v2.0.0)

`glaze-app --view queue` opens the Render queue panel; `--queue-file <FILE>` (or
`GLAZE_QUEUE_FILE`) sets its queue file (default `examples/queue/jobs.json`). `--view
packs` and `--view groups` include the new pack toggle/plugin and nested editing controls;
`--library-dir DIR` selects the pack library.

## v2.1.0: distributed queue workers and pack verification

Still 30 top-level commands; `glaze queue worker` and `glaze packs verify` are new
subcommands.

### `glaze queue` additions

```
glaze queue run <file> --workers N [--listen ADDR] [--resume] [--progress] [--state FILE] [--json]
glaze queue worker --coordinator <ADDR> [--id <WORKER_ID>]
```

`--workers N` binds a coordinator TCP listener on `--listen` (default
`127.0.0.1:0`), starts `N` local `glaze queue worker` child processes over the socket
and runs the queue in a distributed mode: each job splits into 2x2 pixel tiles (four
tiles per job), the coordinator keeps a worker registry, assigns tiles with job affinity,
requeues the tile of a worker that drops its connection and writes state after every
finished job. `--workers 0` starts the coordinator without local workers so remote
workers can join with `glaze queue worker --coordinator ADDR` (use a fixed `--listen`
port such as `127.0.0.1:47800`). `--workers` omitted keeps the sequential in-process run.
The JSON summary adds `workers`, `tiles_total`, `tiles_done` and `requeues` (omitted when
zero/empty in a sequential run); `queue status --json` reports the recorded values.
`glaze queue worker` connects, sends its id, renders tile tasks until the coordinator
sends shutdown, and exits non-zero with a clear error if the coordinator cannot be
reached. `GLAZE_QUEUE_WORKER_TIMEOUT_MS` (default 15000) controls how long the
coordinator waits with zero connected workers before failing unfinished jobs.

### `glaze packs verify`

```
glaze packs verify <pack-dir> [--json]
```

Runs every safety check before install without changing any file: pack folder exists and
has no symbolic links, strict manifest schema and version, relative paths stay inside the
pack folder, allowed file types (UTF-8 text with no NUL for manifests/projects/specs,
PNG/JPEG/WebP signatures for images), single-file limit 8 MiB, total limit 64 MiB, file
count limit 512, and unique ids within and across materials, node presets, groups and
plugins. Prints `VALID ...` or `REFUSED ...` with every reason; exit code 0 valid, 2
refused, 1 usage/read error. `--json` prints `PackVerifyReport { valid, pack_id, name,
files, total_bytes, checks, errors }`. `glaze packs install` calls the same verification
first and refuses with `pack refused: <reasons>` before copying anything.

## v2.2.0: queue security, certificate helper and new editor views

Still 30 top-level commands; `glaze queue cert` is a new `queue` subcommand.

### `glaze queue` security additions

```
glaze queue run <file> --workers N [--listen ADDR] [--resume] [--progress] [--state FILE] [--json]
  [--secret SECRET] [--tls-cert CERT.pem] [--tls-key KEY.pem]
  [--tls-ca CA.pem] [--tls-server-name NAME]
glaze queue worker --coordinator <ADDR> [--id <WORKER_ID>]
  [--secret SECRET] [--tls-ca CA.pem] [--tls-server-name NAME]
glaze queue cert --out DIR [--host NAME]
```

- `--secret` (coordinator and worker; fallback `GLAZE_QUEUE_SECRET`) requires a shared secret. The coordinator compares it in constant time before registering a worker; a wrong or missing secret gets `Refused` with reason `invalid shared secret`, no task is sent, and the worker exits with a clear error. With `--workers N`, the coordinator passes the secret and TLS CA/name to its local child workers through environment variables (`GLAZE_QUEUE_SECRET`, `GLAZE_QUEUE_TLS_CA`, `GLAZE_QUEUE_TLS_SERVER_NAME`).
- `--tls-cert` and `--tls-key` enable TLS on the coordinator. `--tls-ca` (fallback `GLAZE_QUEUE_TLS_CA`) enables TLS on a worker and verifies the coordinator certificate; `--tls-server-name` (fallback `GLAZE_QUEUE_TLS_SERVER_NAME`) overrides the checked name. Local workers started by `queue run` use `--tls-ca` or, when omitted, the coordinator `--tls-cert` as their CA. TLS uses rustls 0.23 (ring), rustls-pemfile and rcgen.
- `glaze queue cert --out DIR [--host NAME]` writes a self-signed `cert.pem` and `key.pem` for `NAME` (default `localhost`, also valid for `localhost` and `127.0.0.1`) for tests and small trusted deployments. Put `key.pem` only on the coordinator.
- Default without these flags stays plain TCP with no authentication.
- **What is and is not encrypted:** with TLS on, credentials, task JSON (including document JSON) and tile pixel payloads are encrypted in transit, and the certificate is verified against the supplied CA and name. With TLS off (default), all of that including the shared secret in the `Hello` message is plain TCP and not encrypted. Queue state and output files at rest are not encrypted. There is no worker authorization beyond the shared secret, no certificate rotation or revocation, and no TLS client certificates.
- MCP `glaze_queue_run` accepts optional `secret`, `tls_cert`, `tls_key`, `tls_ca` and `tls_server_name` for the local distributed run; tool count stays 64.

### Editor views (v2.2.0)

`glaze-app --view script` opens the **Scripting** panel for a `pixel_script` node (script editor, API reference, valid/error state and linked errors). `--view volume` opens the **Volume** panel with the volumetric and mesh AO node list and the 3D viewport preview of `examples/materials/v220_volumetric.glaze`. `--view iterate` opens `examples/materials/v220_scripted_cells.glaze`, selects `graph_iterate` and shows the embedded subgraph text editor in the inspector. All three use Primer tokens in light and dark, Octicon SVGs only, and fit their key content above the fold at 1440x900.

## v2.3.0 commands

- `glaze mesh-ao <mesh.obj> --out <ao.png> [--samples 64] [--distance 0.5] [--bias 0.001] [--size 512] [--json]` — parse a Wavefront OBJ, build a BVH, trace hemisphere rays per vertex and write a UV-space AO PNG plus bake statistics. FBX is not supported.
- `glaze preset <file.glaze> --preset unity|unreal|gltf --out DIR [--size N] [--name NAME] [--mesh sphere|plane|cube] [--displacement 0.08] [--density 48] [--no-mesh] [--json]` — now writes engine-specific naming and packing, a `preset.json` manifest and, unless `--no-mesh` is passed, the displaced `<Name>.obj` + `<Name>.mtl` next to the maps.
- `glaze queue run <jobs.json> [--stale-timeout-ms MS]` — jobs now accept `priority` (-100..100, default 0), scheduled highest first; workers send heartbeats and stale workers are requeued after the timeout (`GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS`, default 5000 ms).
- `glaze queue drain <jobs.json> [--state FILE] [--workers N] [--stale-timeout-ms MS] [--json]` — finish all remaining jobs, reuse intact ok jobs, write state and stop workers when empty.
- `glaze queue status` prints a job's priority when it is not 0.
- `glaze nodes --markdown` now emits 120 nodes; `glaze mcp-docs` emits 74 tools.

## v2.6.0 commands

### `glaze plugins pack-import <pack-dir> [--library DIR] [--json]`

Strictly validates a pack folder (manifest and plugin specs: unknown fields, bad
parameter ranges, duplicate plugin/node ids, built-in node shadowing, conflicting
plugin ids in another installed pack) and installs it into
`<library>/packs/<pack-id>/`, then reloads the plugin registry. The pack's `version`
(`pack_version` or `format-v<manifest version>`) and `source` are recorded in
`pack-state.json`. `--json` prints `{installed, library_dir, pack, registry_entry,
skipped}`; text output prints the pack and each plugin spec's loaded or skipped state.
A rejected pack changes nothing on disk and the error names the reason.

### `glaze plugins pack-export <pack-id> <out-dir> [--library DIR] [--json]`

Exports an installed pack to an empty output folder with deterministic bytes: data
files are copied in sorted relative path order and `pack.json` is written last with
materials, groups, node presets and plugins sorted by id. The exported folder passes
the same strict validation as an install source. `--json` prints
`{id, name, version, source, format_version, output, files, total_bytes,
manifest_bytes, valid}`. Exporting twice gives byte-identical folders; a folder that
already contains `pack.json` is refused.

### `glaze plugins pack-list [--library DIR] [--json]`

Lists the installed plugin pack registry: each pack's id, name, version, source,
enabled state, material/group/node-preset counts and each plugin spec with `loaded`,
node ids and `skip_reason`. Skipped specs are also emitted on stderr (text) or in the
flat `skipped` array (JSON). `glaze plugins list` now includes enabled pack specs.

### Related v2.6.0 behaviour

- `glaze eval --json` (and text output) reports `image_decodes` and `image_cache_hits`
  for the per-run image decode cache. Two image nodes that read the same file in one
  run report 1 decode and 1 hit.
- Image node paths resolve relative to the project file first, then the current
  working directory. `glaze migrate --out` and every save rewrite absolute image paths
  inside the output folder to relative paths; a missing image error names the node id,
  the raw path and the resolved path.
- `glaze layer flatten <file> --out <flat> --json` is unchanged in behaviour; the CLI
  test suite compares exported maps of the live and flattened projects byte for byte.
- `glaze mcp-docs` emits 82 tools; `glaze nodes --markdown` emits 122 nodes.

## v2.4.0 commands

- `glaze bake <file.glaze> --out <dir> [--preset draft|game|hero|film|256|512|1024|2048] [--size 256|512|1024|2048] [--format png|exr|both] [--normal opengl|directx] [--json]` — bake a texture set from the material graph: `basecolor`, `normal`, `roughness`, `metalness` and `ao`. PNG is lossless 8-bit; EXR is half-float OpenEXR with 64x64 tile blocks and lossless RLE compression. Writes `<map>.png` and/or `<map>.exr` plus `bake.json` with the file list, byte sizes, FNV-1a hashes and `eval_ms`/`encode_ms`/`total_ms`. `--json` prints `{path, out_dir, report}`. `--preset` names a size (default 512, format `both`, OpenGL normals); an explicit `--size` overrides the preset size.
- `glaze queue run`, `glaze queue drain` and `glaze queue worker` accept `--auth-token` (`GLAZE_QUEUE_AUTH_TOKEN`), `--retry-attempts` (`GLAZE_QUEUE_RETRY_ATTEMPTS`, default 5) and `--retry-base-ms` (`GLAZE_QUEUE_RETRY_BASE_MS`, default 100). Local child workers inherit these through environment variables. A wrong or missing auth token is refused before any task is sent; workers reconnect with exponential backoff capped at 2000 ms, and a coordinator restarted on the same state file resumes and reuses intact ok jobs.
- `glaze batch run` / `validate` accept bake fields on each job: `"bake": true`, `"bake_preset"`, `"bake_format"`; `out` is the output directory and the job reports target `bake`.
- `glaze nodes --markdown` emits 120 nodes; `glaze mcp-docs` emits 75 tools. Editor views: `--view bake` (also `texture-bake`).
- CI screenshot helper: `scripts/capture-shot.sh <out.png> <cmd...>`; tests in `scripts/test_capture_guard.sh`.

## v2.5.0 commands

### `glaze channel-pack <file> --out <png> [--size N] [--bit-depth 8|16] [--r SRC --g SRC --b SRC --a SRC] [--invert-r] [--invert-g] [--invert-b] [--invert-a] [--json]`

Renders the project's custom packed RGBA map. Without channel flags it uses the
saved `channel_pack` in the document (format v5); `--r/--g/--b/--a` override a
source, `--invert-r` etc. invert a channel and `--bit-depth` overrides 8/16.
Sources are canonical maps (`basecolor`, `height`, `normal`, `roughness`,
`metallic`, `ao`, `orm`) or graph output references `node:port`; an empty source
uses a constant (0 in R/G/B, 1 in A). Writes an 8-bit or 16-bit RGBA PNG and
reports resolution, bit depth, byte size, FNV-1a and the resolved channels with
`--json`.

### `glaze bake-mesh <file> --mesh <obj> --out <dir> [--size 64..2048] [--padding 0..32] [--format png8|png16|exr-half] [--cage <low.obj>] [--cage-offset 0..10] [--normal opengl|directx] [--json]`

Bakes `basecolor`, `normal`, `roughness`, `metalness` and `ao` into an existing
Wavefront OBJ mesh UV layout by rasterising its UV triangles with padding and UV
island dilation. Normal maps use per-face tangent frames; `--normal directx`
flips green before baking. With `--cage`, the low-poly cage OBJ is rasterised and
rays are cast inward from the cage offset by `--cage-offset` to the target mesh
(simple high-to-low projection). Writes the five maps plus `mesh-bake.json` with
real byte sizes, coverage (`coverage_percent`), covered and dilated pixels,
triangles, cage hits/misses and measured `raster_ms`/`encode_ms`/`total_ms`. FBX
is not supported.

### Related v2.5.0 behaviour

- The `image` node (PNG/TIFF 8/16-bit, EXR half/float; `color_space=srgb|linear`; `wrap=tile|clamp`) works in every evaluating command: `eval`, `render`, `export`, `bake`, `preview`, `preview3d`, batch, queue and MCP.
- `glaze export` and other export paths automatically add the `packed` map when the project has an enabled channel pack.
- `glaze import` wires recorded texture references into `image` nodes (ORM is unpacked through `channel_split`) so imported materials evaluate.
- `glaze migrate` upgrades v1-v4 projects to format v5.
- `glaze mcp-docs` emits 82 tools; `glaze nodes --markdown` emits 122 nodes.
- Editor views: `--view image` (also `image-input`), `--view channel-pack` (also `channelpack`, `pack-map`) and `--view meshbake` (also `mesh-bake`, `bake-mesh`). `--view meshao` stays the v2.3.0 Mesh AO view.

## v2.7.0 CLI notes

- `glaze render`, `glaze export`, `glaze preset` print a `Memory:` line with the memory
  mode (`streaming+tiled`, `standard` or `gpu-compute`), released/retained output buffer
  counts, final map bytes and peak process RSS (Linux `VmHWM`). `glaze export --json`,
  `glaze preset --json` and `glaze eval --json` (top-level `memory`) include the same
  `MemoryReport`.
- `GLAZE_EVAL_STREAMING=1` forces streaming+tiled evaluation at any size and `0` keeps
  the single pass; auto selects streaming at 2048 px and above.
- `glaze-app` gains `--batch-resume` and `--batch-log-dir <DIR>` to start the Batch panel
  with Resume finished jobs and a custom log folder (which enables per-job logs). Its
  `--help` shows both flags; `--view`, `--jobs-file` and the other flags are unchanged.
- MCP `glaze_batch` accepts `log_dir` (and documented `resume`, `report_path`); the tool
  count stays 82.


## v2.8.0 CLI notes

- `glaze cache info [--json]` prints the on-disk image decode cache folder, entry count,
  current bytes and cap. `glaze cache clear [--json]` removes all cache entries and
  reports `files_removed` and `bytes_removed`. `GLAZE_IMAGE_CACHE_DIR` sets the folder and
  `GLAZE_IMAGE_CACHE_MAX_MB` sets the cap in MiB (`0` disables the disk cache).
- `glaze render` streams final maps from rows for CPU renders at 2048 px and above; the
  `Memory:` line says `final maps encoded from streamed rows (no whole f32 map buffers)`.
  `GLAZE_EVAL_STREAMING=0` keeps the legacy path, `1` forces the streamed plan at any
  size, and `--device gpu` keeps the GPU/legacy path.
- `glaze eval --json` adds top-level `image_disk_cache` with measured `hits`, `misses`,
  `hit_ms` and `miss_ms` for the run's image nodes.
- `glaze-app` gains `--queue-resume` and `--queue-log-dir <DIR>` to start the Queue panel
  with the Resume toggle on and a custom log folder, and `--settings-cache` to scroll the
  Settings panel to the Image decode cache section for screenshots and tests. `--help`
  lists these flags.
- `glaze mcp-docs` emits 83 tools (new `glaze_cache` with `action=info|clear`);
  `glaze nodes --markdown` still emits 122 nodes.

## v3.0.0 CLI notes

- Global flag `--threads N` (1..=256) sets the CPU thread pool for parallel graph evaluation inside one job.
  Precedence: explicit `--threads` (or MCP argument), then `GLAZE_THREADS`, then legacy `GLAZE_EVAL_THREADS`,
  then available CPU parallelism. `glaze batch run` also accepts `--threads N` after the subcommand.
- Every evaluation reports the effective `threads_used` value. `MemoryReport` adds `threads_used`, `cache_hits`,
  `cache_misses`, `cache_hit_ms` and `cache_store_ms`; `glaze eval --json` puts them in `memory` and in every
  `passes[]` row. `glaze eval --json` on the normal paths also reports disk cache hit/miss counts and timings.
- The on-disk incremental node cache stores evaluated node output sets keyed by node graph hash, node parameters,
  resolution, project seed and evaluation mode (standard or streamed). A re-render after a small edit reuses
  unchanged branches; loaded pixels are the raw `f32` samples so output stays byte-identical to a fresh render.
  Default cap 1024 MiB; `GLAZE_INCREMENTAL_CACHE_DIR` sets the folder, `GLAZE_INCREMENTAL_CACHE_MAX_MB` the cap
  and `GLAZE_INCREMENTAL_CACHE=0` disables it. Oldest entries are pruned first; corrupt entries are removed.
- `glaze cache info [--json]` reports both caches (`image_decode` and `incremental`: folder, entries, bytes, cap);
  `glaze cache clear [--json]` clears both and reports files/bytes removed for each.
- `glaze batch run`, `glaze queue run|drain`, `glaze worker` and `glaze export` accept the global `--threads N`.
  Batch and queue reports carry per-job `memory.threads_used`, `cache_hits`, `cache_misses`, `cache_hit_ms` and
  `cache_store_ms`; batch jobs with more than one worker keep one evaluation thread per job.
- `glaze-app` gains `--threads N` and `--settings-threads` (scroll Settings to the threads and incremental cache
  section), plus the Settings thread picker with **Default**, incremental cache size, **Clear cache** and last
  hit/miss readout. Batch and Queue panels show threads used and cache reuse per job.

## v2.9.0 CLI notes

- Global flag `--spill-dir DIR` sets the streamed evaluation spill folder for any command (fallback:
  `GLAZE_SPILL_DIR`, then the system temp folder). A path that is a file is refused before work starts; the
  active run uses a unique `glaze-stream-<pid>-<stamp>` subfolder removed on drop and on error. `glaze eval --json`,
  `glaze export --json` and CLI memory lines report spill bytes written and peak spill size.
- `glaze export` at 2048 px and above on CPU uses streamed evaluation and row-streamed generic PNG export.
- `glaze queue run` and `glaze queue drain` accept `--queue-log-dir DIR`; the default folder is `batch-logs/`
  next to the queue file (or `GLAZE_QUEUE_LOG_DIR`). Each job writes one `<id>.log` and the JSON summary/state
  names it in `jobs[].log`, with `peak_rss_kb` and a per-job `memory` report.
- `glaze-app` gains `--spill-dir DIR` and `--settings-spill`; the Settings panel **Spill folder** card has
  Browse, Default, the active root and last-session spill written/peak badges. `--queue-log-dir` is now used
  for real logs written by the Queue panel.

## v3.1.0 CLI notes

- The incremental node cache is now namespaced per project under `namespaces/<project-slug>-<hash8>/`, each with its
  own `meta.json` (project name, cumulative hits/misses, last used UTC) and its own byte cap, so a second project
  cannot evict the first. See [CACHE.md](CACHE.md) for the key, cap, pruning policy and what is never cached.
- `glaze cache list [--json]` lists every project namespace with project name, namespace id, entry count, bytes on
  disk, hits, misses, hit rate and last used time. `incremental_cache_info` (`glaze cache info --json`) adds
  `total_projects`, `hit_rate` and the `namespaces` array.
- `glaze cache prune [--project NAME] [--json]` removes the oldest quarter of entries from one project namespace
  (or every namespace when `--project` is omitted) and reports `files_removed`, `bytes_removed` and per-project rows.
- `glaze cache clear [--project NAME] [--json]` clears one project namespace and leaves other projects intact; with
  no `--project` it clears all namespaces, legacy root entries and the image decode cache as before. An unknown
  project name is a usage error naming the missing namespace.
- `glaze batch run`, `glaze queue`, MCP and the editor use the same namespaced disk cache. `--threads N` is unchanged.
- `glaze-app` gains `--view cache` (cache inspector), `--view render` (4096 px live render with progress and Cancel),
  `--view ladder` (2048 px paint edit with preview plus refine), and `--bench-ui-json` / `--bench-ladder-json`
  headless benchmark modes used by `scripts/bench_v310.py`. Export, preset export and channel-set export in the
  editor run on a background worker with progress and Cancel.
- `glaze mcp-docs` emits 86 tools (new `glaze_cache_list`, `glaze_cache_prune`, `glaze_cache_clear`; `glaze_cache`
  accepts `action=list|prune|clear` with optional `project`); `glaze nodes --markdown` still emits 122 nodes.


## v3.2.0 CLI notes

- New top-level command `glaze design <PROMPT> [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]`.
  It uses the offline deterministic local recipe engine in `glaze-core/src/design.rs` (12 recipes, six finish
  adjectives, scale and wear words; not a language model, no network call, no API key). It writes
  `variant-1.glaze`... and `design.json` into `--out` (default `out/design/<prompt-slug>`), validates every variant
  strictly, and with `--render` renders each variant map set on CPU at `--size` (64..=4096, default 1024).
  Same prompt + seed + count produce byte-identical `.glaze` and PNG outputs. Unknown prompts set
  `parsed.matched=false`, state the closest recipe in `parsed.fallback`, and still write a valid graph.
  Empty prompts and `--variants` outside 1..=8 are usage errors. See [PROMPTS.md](PROMPTS.md).
- `glaze mcp-docs` now emits 88 tools: new `glaze_design` (prompt, variants, seed, out, render, size) and
  `glaze_list_design_recipes`.
- `glaze-app` gains `--view design` (Design panel), `--design-prompt <TEXT>` and `--design-state
  empty|loading|error|done|fallback|inserted|replaced` for screenshots and smoke tests, and
  `--bench-design-json` for the prompt-to-inserted-graph benchmark used by `scripts/bench_v320.py`.
- Top-level command count is 38 (37 in v3.1.0 plus `design`); `glaze nodes --markdown` still emits 122 nodes.


## v3.3.0 CLI notes

- New top-level command family `glaze recipes` (top-level command count is 39):
  - `glaze recipes list [--json]` lists built-in and user-supplied recipes from the active recipe folder,
    with skipped files and their reasons; text mode marks custom recipes `[user-supplied]`.
  - `glaze recipes validate <path>` validates one `glaze-recipe` v1 JSON spec and exits non-zero with the reason.
  - `glaze recipes install <path>` validates then copies the spec to `<active recipes folder>/<id>.json`.
  - `glaze recipes remove <id>` removes a user-supplied recipe; built-ins cannot be removed.
  - `glaze recipes export <id> --out DIR` writes a valid spec (`<id>-template.json` for built-ins).
- `glaze design` adds batch mode:
  `glaze design --file <prompts.txt> --out DIR [--variants N] [--seed N] [--render] [--size N] [--json]`.
  One prompt per line (blank lines and `#` comments skipped), default variants 3. It writes
  `pNN-<slug>/variant-N.glaze`, `pNN-<slug>/design.json`, optional `pNN-<slug>/variant-N/` renders and
  `DIR/design-report.json` with status (`done`/`fallback`/`failed`), recipe, fallback flag, blend details,
  variant metadata, per-prompt `wall_seconds` and SHA-256 hashes of every produced project/manifest/render.
  Projects, manifests and renders are byte-identical on rerun; report timing fields differ.
- Blend prompts (`rusty iron with brass rivets`, `wet slate with moss`, `worn leather with painted trim`)
  build a layered project with a real blend mask. Prompts that request a blend without a matching second
  material set `parsed.blend_note` and fall back to the closest single recipe. See [RECIPES.md](RECIPES.md)
  and [PROMPTS.md](PROMPTS.md).
- `glaze mcp-docs` emits 90 tools (v3.3.0 note; the current server has 98): `glaze_list_design_recipes` is extended with the full catalog and two
  tools are new: `glaze_validate_design_recipe` and `glaze_install_design_recipe`.
- `glaze-app` adds Design panel tabs Generate/Compare/Queue/Recipes, `--design-state browser|compare|queue|saved`,
  and saves variants to the library (project, thumbnail, 0-5 stars).
- `glaze nodes --markdown` still emits 122 nodes; 12 built-in recipes and 2 shipped user-supplied recipes.

## v3.4.0 CLI notes

- `glaze recipes save <PROJECT> [--name NAME] [--id ID] [--keywords LIST] [--summary TEXT] [--dir DIR] [--json]` validates the `.glaze` project and writes a `glaze-recipe` v1 JSON spec into the active recipes folder (or `--dir`). The spec stores name, description, keywords, every node with literal parameter values, every link, every layer and a `params` block with the project seed and resolution. An explicit empty `--name`, an empty graph, a shadowing/duplicate id or an invalid graph fails with a plain message and writes nothing. Without `--name`, the project name is used.
- `glaze recipes pack FILE... --out PACK.zip [--name TEXT] [--json]` validates every recipe JSON file first, sorts entries by file/id and writes one deterministic stored-only zip with `pack.json` and `recipes/<id>.json`. An invalid recipe, duplicate id or built-in shadowing is rejected with `invalid recipe pack entry "<entry>": <reason>` and no pack is written.
- `glaze recipes unpack PACK.zip [--dir DIR] [--json]` strictly validates `pack.json` and every listed recipe before writing anything to the target recipes folder. A bad manifest names `pack.json`; a missing, unlisted, unsafe, duplicate or invalid entry names that zip entry. Only then are recipes copied as `<dir>/<id>.json`.
- `glaze design` accepts three- and four-material prompts such as `rusty iron with brass rivets and worn leather`, `wet slate, moss and copper trim` and `rusty iron with brass rivets, wet slate and copper trim`. `--json` reports the full `blend` object with `material_count` and `layers` in stack order.
- Release archives for Linux, macOS and Windows include `recipes/` with the shipped examples.


## v3.5.0 CLI notes

- `glaze recipes vary FILE --count N --seed S --out DIR [--render] [--resume] [--json]` generates N deterministic variations (1..=64) of a recipe JSON file, built-in id or installed recipe id. It writes `DIR/variation-NN/<slug>.glaze`, optional maps and tiled preview with `--render`, `variation.json`, and `DIR/variations.json`. Only parameters declared in the recipe `variations` block are perturbed. `--resume` skips a variation only when every recorded file SHA-256 and the combined hash match. Same seed and count give byte-identical files in every variation folder.
- `glaze check seam PROJECT --size N [--maps basecolor,height,...] [--threshold T] [--json]` computes the seam proof for every selected exported map. Each map is wrapped and its last column is compared with the first column and its last row with the first row. JSON has `passed`, `overall` and `maps` with `mean_abs_error`, `max_abs_error`, `percent_over_threshold`, `over_threshold`, `samples`, `threshold` and `passed`. Default threshold is 0.06; exit code is non-zero when the proof fails. Valid map names: `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`, `packed`.
- `glaze export-preset list PROJECT [--json]` lists named export presets stored in the project.
- `glaze export-preset save PROJECT --name NAME --target TARGET --format FORMAT --size N [--maps LIST] [--normal opengl|directx] [--bit-depth N] [--json]` validates and upserts a preset inside the project, then saves it as format v6. Target: `generic`, `unity`, `unreal`, `gltf`, `usd`. Format: `png8`, `png16`, `exr-half`, `exr-float`, `tiff8`, `tiff16`. Bit depth defaults to the format depth and must match it.
- `glaze export-preset apply PROJECT --name NAME [--out DIR] [--json]` evaluates at the preset size and runs the real target export (default output `out/export-preset/<preset-slug>`).
- `glaze export-preset remove PROJECT --name NAME [--json]` removes a preset and saves the project.
- `glaze migrate` migrates v1-v5 projects losslessly to format v6.
- `glaze-app` adds `--design-state variations-empty|variations-working|variations-error|variations-done|variations-saved`, `--seam-state pass|fail|details|fail-details`, and `--export-state presets|preset-apply|preset-save|preset-error|preset-saved|preset-deleted`.
- `glaze --help` lists 41 top-level commands and `glaze mcp-docs` emits 98 tools. Node count stays at 122.

## v3.7.0 CLI notes

- `glaze histogram PROJECT --map height --bins N [--json]` evaluates the project at its preview size and computes a real-pixel histogram for each requested map. `--map` accepts one map name or a comma-separated list (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`, `packed`); default is all seven canonical maps. `--bins N` is 1..=1024 and defaults to 32. JSON returns per-map `bins` counts over equal-width 0..1 ranges, `pixels`, `min`, `max`, `mean`, `median` and `bin_edges`; grayscale maps sample the channel, colour maps sample Rec. 709 luma.
- `glaze mcp-docs` emits 102 tools, including `glaze_map_histogram`. `glaze --help` lists 42 top-level commands. Node count stays at 122; `.glaze` format stays v6.
- `glaze-app` adds `--canvas-preview 64|96|128|off` (default 96 px), `--preview-state ready|loading|error|no-output|disabled`, `--levels-state default|edited|unconnected` and `--preview-map NAME` for screenshots and smoke tests.

## v3.8.0 CLI notes

- `glaze layers flatten FILE [--out FILE] [--json]` flattens the whole layer/blend stack into plain nodes: one `layer_blend` node per active layer (mode, opacity, mask), `normal_from_height` helpers where a layer material has no explicit normal and one final `material` node. Unused layer nodes are pruned, groups expand first, the graph is validated strictly and the new node ids are returned. `--out` leaves the input untouched; without it the file is rewritten in place. `--json` prints `{path, project, report}` with `material_node_id`, `new_node_ids`, `blend_node_ids`, layer/active counts, node and connection counts before/after, `nodes_pruned`, `groups_expanded` and `animation_cleared`. Unlayered projects and `baked_material` stacks are refused without writing.
- `glaze layer flatten FILE [--out FILE] [--json]` remains the legacy baked flatten into one `baked_material` node.
- `glaze mcp-docs` emits 103 tools including `glaze_flatten_stack`; `glaze --help` lists 43 top-level commands. Node count is 123 (new `layer_blend` in Operation). `.glaze` format stays v6.
- `glaze-app` adds `--layers-state before|after|refused` and `--group-state editing` for screenshots and smoke tests.


## v3.9.0 CLI notes

- `glaze profile PROJECT [--size N] [--map M] [--top N] [--json]` runs the real CPU evaluator with a per-node timing collector. `--size` overrides the project resolution (64..=4096). `--map` takes one map key or a comma-separated list from `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`, `packed`; the default is all seven canonical maps. `--top` sets the number of hotspot rows and defaults to 8. The input project is never written.
- The JSON report is a `ProfileReport` object plus `path`: `project`, `resolution`, `threads`, `graph_total_ms`, `node_total_ms`, `parallel_share_percent`, `parallel_waves`, `max_parallelism`, `total_nodes`, `evaluated_nodes`, `cached_nodes`, `cache_hits`, `cache_hit_ms`, `cache_store_ms`, `nodes`, `hotspots`, `suggestions` and `map_hashes`. Every node row has `node_id`, `node_type`, `order`, `wave`, `wave_size`, `evaluated`, `cached`, `time_ms`, `share_percent` and `inputs`; rows stay in deterministic evaluation order even if the editor table is sorted. Cached nodes report `cached=true`, `evaluated=false`, zero node time and count as cache hits.
- Hotspots are the top `--top` evaluated nodes by wall time, each with rank, node id, type, time, share of summed node time and a plain suggestion line built only from measured times and direct connections. Reruns are identical apart from timings, and the pinned map SHA-256 hashes match with and without profiling.
- Human output prints graph and node totals, parallel share, cache hits, map hashes, the hotspot list and the full node table. `glaze --help` lists 44 top-level commands and `glaze mcp-docs` emits 104 tools including `glaze_profile_graph`. Node count stays 123; `.glaze` format stays v6.
- `glaze-app` adds `--view profiler` (aliases `profile`, `node-profiler`) and `--profile-state empty|working|error|done|sorted` for screenshots and smoke tests.
