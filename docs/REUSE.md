# Reusable material and graph presets

Glaze v1.8.0 can save a whole material or a branch of a graph as a portable preset file
and apply it to another document. Material presets keep the graph, the layer stack and
the animation; graph presets keep the selected node and every node upstream of it.

This is different from `.glaze` material presets (`glaze presets`, `glaze new --preset`)
and from preset packs (`docs/PACKS.md`):

| Thing | What it stores | Where it lives |
|---|---|---|
| Built-in material preset | One of the 26 shipped `.glaze` projects | `examples/materials/`, `packs/material-library/` |
| Preset pack | Material, group and node presets under one pack id | `<library>/packs/<id>/` (`glaze pack`) |
| Reusable preset (v1.8.0) | One saved material or one saved graph branch, without a project name or path | `<library>/reuse-presets/` or `GLAZE_REUSE_DIR` (`glaze reuse`) |

## File format

Reusable presets are JSON files with extension `.glazepreset`:

```json
{
  "format": "glaze-preset",
  "version": 1,
  "kind": "material",
  "name": "Curve Paths Tile",
  "description": "Curve gradient, spline warp, shape path and staggered tile sampler.",
  "created_with": "1.8.0",
  "nodes": [
    { "id": "ramp", "type": "curve_gradient", "params": { "curve": "0,0.05;0.2,0.25;...", "angle": 35 } }
  ],
  "connections": [
    { "from_node": "ramp", "from_port": "out", "to_node": "color", "to_port": "in" }
  ],
  "layers": [],
  "animation": null
}
```

- `format` is `glaze-preset`, `version` is `1`. Unknown fields are rejected.
- `kind` is `material` or `graph`.
- Only built-in node types are allowed; group and plugin nodes are rejected on save and
  on import.
- `layers` and `animation` are present for material presets and empty or `null` for
  graph presets.
- The file never contains a document path, resolution or seed outside the node params,
  so the same preset works in any project.

Bundled examples are in `examples/presets/`:

- `curve_paths_material.glazepreset` — material preset from `examples/materials/curve_paths.glaze`.
- `tiled_ramp_branch.glazepreset` — graph preset of the `tiled` branch (curve gradient, colour ramp, tile sampler).
- `bead_chain.glazepreset` — graph preset of the `beads` shape-path node.

## CLI: `glaze reuse`

```
glaze reuse save <FILE> --node <ID> --name <NAME> [--description TEXT] [--out FILE.glazepreset] [--json]
glaze reuse list [--json]
glaze reuse show <NAME> [--json]
glaze reuse apply <NAME> <FILE> [--out FILE] [--insert] [--json]
glaze reuse export <NAME> --out FILE.glazepreset
glaze reuse import <FILE.glazepreset> [--json]
glaze reuse remove <NAME>
```

- `save` takes a project and a node id. With the material node (`--node material`) it
  saves a material preset; with any other node it saves that node and its full upstream
  closure as a graph preset.
- `list` prints every stored preset with kind, name, node and connection counts, file
  and description. `--json` adds `count` and `dir`.
- `show` prints one stored preset (summary, or the full preset with `--json`).
- `apply` inserts the preset into a project. A material preset replaces the existing
  graph, layers and animation unless `--insert` is given, in which case it becomes a
  new top layer when the project already has a material. A graph preset always inserts
  with fresh node ids. `--out` may equal the input file for an in-place update; the
  write is atomic.
- `export` copies one stored preset to a `.glazepreset` file. `import` validates a
  `.glazepreset` file and stores it under a unique slug. `remove` deletes it.
- The store directory is `GLAZE_REUSE_DIR` when set, otherwise
  `<library>/reuse-presets/` where the library directory follows the normal Glaze rules
  (`GLAZE_LIBRARY_DIR`, then the platform data directory).

## MCP tools

Six tools were added (56 total):

| Tool | Purpose |
|---|---|
| `glaze_list_reuse_presets` | List stored presets |
| `glaze_save_reuse_preset` | Save a material or graph preset from a project and node |
| `glaze_apply_reuse_preset` | Apply a stored preset to a project (`insert` optional) |
| `glaze_export_reuse_preset` | Write a stored preset to a `.glazepreset` file |
| `glaze_import_reuse_preset` | Import a `.glazepreset` file into the store |
| `glaze_remove_reuse_preset` | Remove a stored preset |

All six take an optional `reuse_dir` argument that overrides `GLAZE_REUSE_DIR` for that
call. See the generated [MCP.md](MCP.md).

## Editor: Presets panel

Open **Presets** in the toolbar (or `--view presets`). The panel has:

- Save the current project as a material preset or as a graph preset of the selected node.
- The list of stored presets with kind, node count and description.
- **Open material** loads a material preset into the editor as the current project.
- **Insert as layer** / **Insert branch** applies the preset to the open project (with the
  same replace or insert rules as the CLI) and refreshes the graph and previews.
- **Export** writes the selected preset to a `.glazepreset` file; **Import** loads one.
- **Remove** deletes the selected preset from the store.

The panel refreshes when it opens and after every action; the status line reports each
result. All controls use Primer components and Octicons, in light and dark themes.
