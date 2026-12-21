# Packs: material and node presets on disk

Glaze v1.4.0 adds **preset packs**: folders that carry ready-made material projects
and reusable node presets. Packs are installed into the local library, listed and
removed from disk, and exposed through the CLI, the MCP server and the editor Packs
panel. Material and node preset packs are separate from the portable library packs
created by `glaze library pack-export` (those bundle selected library entries for
moving a library between machines); a `glaze-pack` can be installed, updated and
removed as a unit and contributes material and node presets directly.

## Format: `glaze-pack` version 1

A pack is a folder with a `pack.json` manifest and the projects it references:

```text
my_pack/
  pack.json
  materials/
    marble.glaze
    copper_patina.glaze
  groups/
    stone_base.glaze
  thumbs/
    stone_base.png
```

`pack.json` is strict JSON (unknown fields anywhere are rejected):

```json
{
  "format": "glaze-pack",
  "version": 1,
  "id": "starter",
  "name": "Glaze Starter Pack",
  "description": "Bundled starter pack with two material presets and two reusable node presets.",
  "materials": [
    {
      "id": "marble",
      "name": "Marble",
      "description": "Polished marble with soft white body and dark winding veins.",
      "project": "materials/marble.glaze",
      "thumbnail": "thumbs/marble.png"
    }
  ],
  "groups": [
    {
      "id": "stone_base",
      "name": "Stone Base",
      "description": "Reusable stone wall group with exposed parameters.",
      "group": "stone_base",
      "project": "groups/stone_base.glaze",
      "thumbnail": "thumbs/stone_base.png"
    }
  ],
  "node_presets": [
    {
      "id": "shallow_bricks",
      "name": "Shallow bricks",
      "description": "Wide brick rows with a tight mortar gap and low bevel.",
      "node_type": "bricks",
      "params": { "rows": 6, "cols": 4, "gap": 0.04, "bevel": 0.035, "variation": 0.18, "seed": 3 }
    }
  ]
}
```

| Field | Required | Meaning |
|---|---|---|
| `format` | yes | Must be `glaze-pack`. |
| `version` | yes | Must be `1`. |
| `id` | yes | Lowercase letters, digits, `_` or `-`, starting alphanumeric, at most 64 characters. Installed under `<library>/packs/<id>/`. |
| `name` | yes | Non-empty display name. |
| `description` | no | Shown in the editor panel and CLI list. |
| `materials` | no* | Material presets. Each has a unique `id`, non-empty `name`, optional `description`, relative `project` path and optional relative `thumbnail` path. |
| `groups` | no* | Group presets. Each has a unique `id`, non-empty `name`, optional `description`, `group` (the group definition id inside `project`), relative `project` path and optional relative `thumbnail` path. |
| `node_presets` | no* | Node presets. Each has a unique `id`, non-empty `name`, optional `description`, `node_type` and `params` object. |

\* A pack must contain at least one material, group or node preset.

Validation rules:

- Material `project` and `thumbnail` paths must be relative, inside the pack folder,
  with no `..`, absolute paths or symlinks. Symlinks anywhere in a pack folder are
  rejected on install.
- Every material `project` must be a valid `.glaze` v3 project (validated with the same
  strict rules as `glaze validate`). Every group preset `project` must validate and must
  contain a group definition with the referenced `group` id. Group presets keep that
  group's exposed ports and exposed parameters; inserting the preset copies the needed
  definitions into the target graph and adds a group instance node.
- Every node preset `node_type` must exist in the active built-in and plugin registry,
  and every parameter key/value must pass that node's strict parameter validation.
- Duplicate ids inside either list are rejected. `pack.json` with missing or extra
  fields is rejected with a parse error naming the file.

## Installed layout

Installed packs live under `<library>/packs/<id>/` with the same files as the source
folder. There is no separate registry file: `list_packs` scans pack folders in sorted
order (hidden temporary folders starting with `.` are skipped). Installing an id that
already exists validates the new copy first, copies it to a temporary folder, validates
the copy, then replaces the old folder.

`library_dir` resolves from `--library`, `GLAZE_LIBRARY_DIR`, or `.glaze-library` in the
current folder, the same as the material library.

## Bundled starter pack

`packs/starter/` in the repository is embedded in the `glaze` binary (`include_str!`
for projects and manifest, `include_bytes!` for the preview thumbnail) and installed by
`glaze pack install-starter` (or the **Install starter pack** button in the editor):

- Material presets: `marble` (polished white marble with dark veins) and
  `copper_patina` (aged copper with verdigris patches).
- Group preset: `stone_base` with exposed rows, gap, variation and tone parameters and a
  preview thumbnail.
- Node presets: `fine_value_noise` for `value_noise` and `shallow_bricks` for `bricks`.

The pack is registered in the source tree, so `glaze pack install packs/starter` also
works.

Two more example packs ship under `examples/packs/`:

- `examples/packs/metals/` (`metals`): `brushed_steel` and `cast_iron` materials with
  preview thumbnails, plus the `fine_value_noise` node preset.
- `examples/packs/groups/` (`groups`): the `stone_base` group preset with its exposed
  parameters and preview thumbnail, ready to insert into any graph.

Install them with `glaze pack install examples/packs/metals` and
`glaze pack install examples/packs/groups`, or with **Install folder...** in the editor.

## CLI

```bash
glaze pack install-starter [--library DIR] [--json]
glaze pack install <pack-dir> [--library DIR] [--json]
glaze pack list [--library DIR] [--json]
glaze pack remove <id> [--library DIR] [--json]
glaze pack export <project.glaze> --out DIR [--id ID] [--name NAME] [--description TEXT] [--group GROUP_ID] [--thumbnail PNG] [--json]
glaze pack insert <pack>/<group-preset> <project.glaze> [--out FILE] [--library DIR] [--json]
glaze pack material <pack>/<material> --out FILE [--library DIR] [--json]
glaze pack apply <pack>/<preset> <project.glaze> --node ID [--out FILE] [--library DIR] [--json]
```

- `export` saves a whole graph as a material preset pack, or one saved group (`--group`)
  as a group preset pack that keeps the group's exposed parameters. It writes
  `pack.json`, `materials/<id>.glaze` or `groups/<id>.glaze`, and copies `--thumbnail`
  (PNG, JPEG or WebP) into `thumbs/`. The folder must be empty of `pack.json`.
- `insert` inserts a group preset from an installed pack into a project: it copies the
  needed group definitions (reusing identical ones), adds an unattached group instance
  node, validates and saves the file. `--json` returns the group id and new node id.
- `list` prints each installed pack with its folder and one line per material, group and
  node preset. `--json` returns `{ library, packs }` where each pack includes its entries.
- `install` and `install-starter` validate and copy the pack, print the installed id,
  counts and folder, or return the `InstalledPack` object as JSON.
- `remove` deletes `<library>/packs/<id>/` and prints the removed id. An unknown id is a
  not-found error (`E_NOT_FOUND`); a malformed id is a usage error (`E_USAGE`).
- `material` loads and validates the material preset and writes it as a standalone
  `.glaze` project. `--json` prints pack, material, output path, node count and
  resolution.
- `apply` validates the preset and the target node type, replaces all of the node's
  parameters with the preset values, validates the project and saves it (to `--out` or
  over the input). A type mismatch is a validation error and leaves the file unchanged.

## MCP tools

| Tool | Purpose |
|---|---|
| `glaze_list_packs` | List installed packs and their material/node preset entries. |
| `glaze_install_pack` | Install a pack folder, or the bundled starter pack when `path` is omitted. |
| `glaze_remove_pack` | Remove an installed pack by id. |
| `glaze_apply_node_preset` | Apply a node preset (`pack`, `preset`, `path`, `node`, optional `out_path`, `overwrite`) to a project. |
| `glaze_pack_material` | Write a material preset (`pack`, `material`, `path`, optional `overwrite`) as a `.glaze` project. |
| `glaze_export_pack` | Save a project (or one saved group with `group`) as a new pack folder with an optional `thumbnail`. |
| `glaze_insert_group_preset` | Insert a group preset from an installed pack into a project as a new group instance. |

All pack tools accept `library_dir`. See the generated [MCP.md](MCP.md).

## Editor Packs panel

Open the **Packs** tab in the editor toolbar or start with `glaze-app --view packs`.
The panel shows:

- The library folder that holds `packs/`.
- **Install starter pack** (primary button), **Install folder...** (native folder
  picker for a folder containing `pack.json`) and **Save graph...** (save the current
  graph as a new pack folder), plus a Refresh icon button.
- One bordered card per installed pack with its name, id badge, description and Remove
  button (Octicon `trash-16`).
- **Material presets**: name, id badge, description and **Open**, which loads the
  material project as the current editor project.
- **Group presets**: name, id badge, description and **Insert**, which adds the saved
  group (with its exposed parameters) to the current graph as a group instance and
  records one undo step.
- **Node presets**: name, node-type badge, description and **Apply**. Apply is enabled
  only when the selected canvas node has the preset's node type; otherwise its hover
  text explains which node type is needed. Applying records one undo step.
- A status notice (success, info or danger) and a caption listing the matching CLI and
  MCP commands.

The panel uses the standard Primer tokens and components from `glaze-app/src/primer.rs`
(light and dark) and real Octicon SVGs; it has no typed glyphs or emoji. The showcase
screenshot is `examples/renders/editor-packs.png`.

## What packs do not do

- Packs carry material projects, group presets and node presets. Plugin specs and
  layers are not part of packs, and pack thumbnails are not installed into the material
  library index automatically. A pack folder is validated before install, but no remote
  registry or dependency resolution exists.
- There is no remote registry, package search, version constraint solver or dependency
  resolution. A pack is a local folder you install by path or id.
- Node presets target one node type and replace that node's parameters; they do not add
  nodes or rewiring. Use a material preset to get a whole graph.
- Pack installs are not sandboxed beyond path and symlink checks; install only packs
  you trust. Material projects are validated strictly before the copy is accepted.
