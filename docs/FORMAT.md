# `.glaze` project format and map set layout

## Project file

A `.glaze` file is UTF-8 JSON. **Format version 6 is the current stable published format** (v3.5.0 adds the optional top-level `export_presets` array; see [Format version 6](#format-version-6-v350)). Glaze 3.5.0 reads format versions 1, 2, 3, 4, 5 and 6 and writes version 6. Group definitions live in format v3+, nested exposed parameters in format v4, the channel pack in format v5+ and export presets in format v6; v1-v5 files load losslessly and migrate to v6 in memory or explicitly with `glaze migrate` (the next save writes v6). Image path rules changed in v2.6.0, see [Image node paths (v2.6.0)](#image-node-paths-v260). Unknown top-level, node, group or connection fields are rejected on load (`E_FORMAT` / `E_PARSE`), while missing optional fields take their defaults. A file whose `version` is newer than the running build returns `E_VERSION` telling you to upgrade Glaze, even if the rest of the document would not parse as v6.

```json
{
  "format": "glaze",
  "version": 6,
  "name": "Painted Metal",
  "description": "Optional notes.",
  "resolution": 1024,
  "seed": 101,
  "nodes": [
    {
      "id": "base_material",
      "type": "material",
      "name": "Steel base",
      "params": { "normal_strength": 1.0 },
      "position": [120.0, 64.0]
    },
    {
      "id": "paint_material",
      "type": "material",
      "params": { "normal_strength": 1.0 }
    }
  ],
  "connections": [
    { "from_node": "base_color", "from_port": "out", "to_node": "base_material", "to_port": "base_color" }
  ],
  "layers": [
    {
      "id": "paint",
      "name": "Teal paint",
      "material": "paint_material",
      "mode": "overlay",
      "opacity": 0.85,
      "muted": false,
      "solo": false,
      "mask": { "from_node": "paint_mask", "from_port": "out" }
    }
  ]
}
```

| Field | Type | Required | Notes |
|---|---|---|---|
| `format` | string | yes | Must be exactly `"glaze"`. |
| `version` | integer | yes | Format version. Glaze 3.5.0 supports `1..=6`; files are saved as the stable version `6`. |
| `name` | string | yes | Display name; also used in manifest and graph drawings. |
| `description` | string | no | Notes; omitted when empty. |
| `resolution` | integer | yes | Preferred square map size, 64..=4096. Used when `render`/`preview` have no `--size`. |
| `seed` | integer | no | Master seed, unsigned 64-bit. Default 0. |
| `nodes` | array | no | Node objects. Default empty (such a project fails validation because it has no output). |
| `connections` | array | no | Connection objects. Default empty. |
| `layers` | array | no | Layer objects (format version 2+). Omitted when empty. |
| `groups` | array | no | Group definitions (format version 3+). Omitted when empty. See [Group object](#group-object-format-version-3). |
| `channel_pack` | object | no | Custom packed-map output (format version 5+). Omitted when absent. See [Format version 5](#format-version-5-v250). |
| `export_presets` | array | no | Named export presets (format version 6+). Omitted when empty. See [Format version 6](#format-version-6-v350). |

### Node object

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Unique in the project. Used by connections and error messages. Referenced node ids must exist. |
| `type` | string | yes | Node type id from the built-in library (`glaze nodes --json`), an installed plugin node id, or `"group"` for a group instance. |
| `name` | string | no | Optional display label for editors and drawings. No effect on evaluation. |
| `params` | object | no | Parameter values keyed by parameter name. Missing parameters use the node's defaults. Unknown parameter names are validation errors. For a `type: "group"` node, keys are the group's exposed parameter names. |
| `position` | `[x, y]` | no | Optional editor canvas position. No effect on evaluation or graph PNG layout. |
| `group` | string | for `type: "group"` | Format version 3+. Id of a group definition in the top-level `groups` array. Forbidden on all non-group nodes (`field 'group' is only allowed on group nodes`). |

### Connection object

| Field | Type | Required | Notes |
|---|---|---|---|
| `from_node` | string | yes | Source node id. |
| `from_port` | string | yes | Output port name on the source node. |
| `to_node` | string | yes | Target node id. |
| `to_port` | string | yes | Input port name on the target node. |

### Layer object (format version 2)

A layer is a blend layer over the base material. It does not embed a second graph: it references a `material` node, and the nodes upstream of that material node in the same project graph are the layer's content. The **base material** is the `material` node that no layer references. Layers are ordered from first (bottom) to last (top) and blend in that order over the base material.

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Unique layer id, 1–64 characters from letters, digits, `_`, `-` and `.`. |
| `name` | string | no | Display name (128 characters or fewer). Omitted when empty; listings fall back to the id. |
| `material` | string | yes | Id of the `material` node that produces this layer. Must exist, must be a `material` node, and must not be referenced by another layer. |
| `mode` | string | no | Blend mode, default `normal`: `normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min` or `height`. |
| `opacity` | number | no | Finite number in `0..=1`, default `1.0`. |
| `muted` | boolean | no | Default `false`. A muted layer is skipped. |
| `solo` | boolean | no | Default `false`. If any layer is solo, only solo layers are blended over the base. |
| `mask` | object | no | Optional `{ "from_node": "<node id>", "from_port": "<port name>" }` reference to a **gray** output used as the per-pixel blend mask. A missing node, missing output or color output is a validation error naming the node and port. |

Layer evaluation rules:

- Base maps come from the base material node (auto-normal from height when its normal input is unconnected). Each layer's maps come from its material node the same way.
- If any layer has `solo = true`, only solo layers are candidates; otherwise all non-muted layers are candidates. Each candidate is blended in stack order with weight `opacity × mask × mode_weight`, where the mask is sampled per pixel (wrapping) when set and `1.0` otherwise.
- `height` mode computes `mode_weight = clamp01(0.5 + (layer_height − base_height) × 2)` and then uses the normal blend; the other modes define their weight directly (`normal` is 1). Color channels (base colour) and data channels (height, roughness, metallic, AO) blend per mode.
- Normals are blended for every mode as decoded tangent-space vectors, then renormalised, so no separate normal-based blend mode is needed.
- Packed ORM is repacked from the blended AO, roughness and metallic at the end.
- Layer blending is deterministic and wraps: every operation is per pixel on wrapped buffers, so layer stacks tile seamlessly and evaluate in a fixed order.

### Group object (format version 3)

A group is a saved subgraph with a named set of exposed ports and optional exposed parameters. Group instances are ordinary nodes with `type: "group"` and a `group` reference. See [GROUPS.md](GROUPS.md) for creation, nesting, editing and evaluation rules.

```json
{
  "id": "stone_base",
  "name": "Stone Base",
  "description": "Optional notes.",
  "inputs": [ { "name": "height_in", "node": "height", "port": "a" } ],
  "outputs": [ { "name": "height", "node": "height", "port": "out" } ],
  "params": [ { "name": "rows", "node": "bricks", "param": "rows" } ],
  "nodes": [ /* internal nodes */ ],
  "connections": [ /* internal connections */ ]
}
```

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Unique group id, 1–64 characters from letters, digits, `_` and `-`, starting with a letter or `_`. Referenced by `nodes[].group`. |
| `name` | string | yes | Display name, 1–128 characters. |
| `description` | string | no | Optional notes; omitted when empty. |
| `inputs` | array | no | Exposed input bindings `{ "name", "node", "port" }`. Names unique. `node` is an internal node id and `port` an input port of that internal node. |
| `outputs` | array | no | Exposed output bindings `{ "name", "node", "port" }`. Names unique. `node` is an internal node id and `port` an output port of that internal node. |
| `params` | array | no | Exposed parameters `{ "name", "node", "param" }`. Names unique. `node` must be a built-in or plugin node directly inside the group; `param` must exist on that node type. Instances override them through `nodes[].params`. |
| `nodes` | array | yes | Internal nodes (same Node schema as top-level nodes, including `type: "group"` for nested groups, with its own `group` reference). Must not be empty. |
| `connections` | array | no | Internal connections between internal node ports. |

Group rules:

- Internal nodes may be built-in nodes, installed plugin nodes, or nested group nodes. Terminal/output nodes (`material`, `pbr_*` output markers, `map_splitter`) are not allowed inside a group. A node referenced as a layer's `material` cannot be grouped and a group node cannot be a layer material.
- Group references form a DAG: self-references, missing group ids and nesting cycles are validation errors.
- Every required input of an internal node must be connected internally or exposed in `inputs`. Group node inputs/outputs have the same type and optional flag as their bound internal ports. Exposed parameter overrides are range/type checked against the target built-in/plugin parameter spec.
- Evaluation expands group instances deterministically before evaluating built-in/plugin nodes. Internal node ids are kept when free so a single group instance evaluates bit-identically to the equivalent ungrouped graph; colliding ids get a stable hash-derived id.

### Plugin-supplied node types

A node `type` may also be an installed plugin node id (see [PLUGINS.md](PLUGINS.md)). Plugin node ids are resolved from the active plugins folder (`GLAZE_PLUGINS_DIR`, or `plugins/` by default); they are not declared in the `.glaze` file. If a project uses a plugin node whose plugin is missing or was rejected as invalid, validation reports `unknown node type` with the node id. Plugin nodes cannot shadow built-in node ids; their parameter schema comes from the installed spec and is checked with the same strict rule as built-in parameters. A plugin node expands deterministically into built-in template nodes before evaluation.

### Format migration (v1 to v2 to v3)

Full migration steps, the CLI, fixtures and the compatibility guarantee are in [MIGRATION.md](MIGRATION.md). Run `glaze migrate <file> --out <path>` (or `--in-place`) to write a lossless v3 file; loading and saving also upgrades in memory.

- **v1 -> v2 (lossless):** a version 1 file has no `layers`; it loads with an empty layer stack, evaluates exactly as before and is written as version 2 the next time it is saved. No node, parameter or position changes. A version 1 file that declares a non-empty `layers` array fails validation (`layers require project format version 2`).
- **v2 -> v3 (lossless):** a version 2 file has no `groups` and no `nodes[].group`. It loads with an empty `groups` array and no group fields; every existing node, parameter, position, connection and layer is preserved, and validation/evaluation are unchanged. The next save writes version 3. Version 2 files without `layers` remain valid as long as the project has one `material` node (or the fallback marker set); `layers` and `groups` are omitted on save when empty.
- **v1 files** pass through both migrations in memory (empty layers, empty groups) and save as version 3 (and later versions through the chain below).
- A `.glaze` file with `version` below 3 that declares a non-empty `groups` array fails validation (`groups require project format version 3`).
- A version 2 file read by Glaze v0.3.0 or earlier fails with `E_VERSION` and an upgrade message; a version 3 file read by Glaze v0.5.0 or earlier also fails with `E_VERSION` and an upgrade message.
- Saving always writes the current format version (`3` in Glaze 1.x) regardless of the version read.

### Validation rules

- Node ids are unique and non-empty; connection endpoints must reference existing nodes and ports.
- An input port has at most one incoming connection. A new connection into an occupied input replaces the old one (CLI/MCP connect).
- Port types are `gray` and `color`. A `gray` output may feed a `color` input (the gray value is replicated to RGB). A `color` output may not feed a `gray` input. A mismatch is an error naming both ports.
- Every required input must be connected. Optional inputs may stay unconnected and use their documented default behaviour.
- The graph must be acyclic. A cycle error lists node ids on the cycle.
- A project must contain a `material` node, or the fallback set `pbr_base_color`, `pbr_height`, `pbr_roughness`, `pbr_metallic`, `pbr_ao` with their inputs connected.
- With no layers, exactly one `material` node is allowed (the existing rule). With layers, the project needs exactly one base `material` node that no layer references, plus one valid `material` node per layer; a layer material cannot be shared, and every `material` node must be either the base or referenced by one layer.
- Parameters must match their declared kind and range (numbers, integers, booleans, enum variants, hex colours, gradient stops, curve points). Plugin node parameters are checked against the installed plugin's typed spec. Group exposed parameter overrides are checked against the target internal node's parameter spec. Errors name the node, node type, parameter, value and allowed range.
- Group definitions, exposed ports/parameters, nested-group references and group-instance connections are validated as described under [Group object](#group-object-format-version-3). Unknown node types (including plugin nodes whose plugin is missing or skipped) are errors, and `group` is only allowed on `type: "group"` nodes.
- Unknown fields at the project, node, connection, layer and group levels are rejected; unknown parameters are rejected with the valid parameter list.

### Parameter value encodings

- **float / int / bool:** JSON number / boolean.
- **enum:** JSON string, one of the listed variants.
- **color:** `#rrggbb` or `#rrggbbaa` hex string.
- **stops:** semicolon-separated `position:#rrggbb` pairs, for example `0:#101010;0.5:#c08040;1:#f0e0c0`. Positions are 0..=1.
- **points:** semicolon-separated `x:y` pairs for the curve node, for example `0:0;0.5:0.65;1:1`.

## Determinism

Before the topological pass, group instances and plugin nodes are deterministically expanded into built-in nodes (group internals keep their ids when free to preserve node-id-derived seeds; plugin templates use stable ids). Evaluation then visits nodes in deterministic topological order (ready nodes are picked by ascending id), evaluates the base material, then evaluates each layer graph and blends layers in stack order. Every noise node combines the project seed, the node id and the node's `seed` parameter through a fold hash; noise functions use periodic integer-lattice hashes and wrap in both axes; there is no wall clock, threading or unordered map iteration in the evaluation path. The same file, seed, resolution and Glaze build therefore give bit-identical image buffers, PNG bytes and FNV-1a fingerprints. The test suite asserts a golden fingerprint at 128×128, checks that reversing node and connection order does not change output, and checks every post node output and layer preset for determinism and seamless tiling.

## Map set export layout

`glaze render` and the MCP `glaze_export` tool write a folder:

| File | Channels | Encoding | Bit depth |
|---|---|---|---|
| `basecolor.png` | RGB | sRGB | 8 |
| `height.png` | gray | linear | 8 or 16 |
| `normal.png` | RGB | linear, OpenGL or DirectX convention | 8 or 16 |
| `roughness.png` | gray | linear | 8 or 16 |
| `metallic.png` | gray | linear | 8 or 16 |
| `ao.png` | gray | linear | 8 or 16 |
| `orm.png` | RGB: R = AO, G = roughness, B = metallic | linear | 8 or 16 |
| `preview_tiled.png` | RGB, 2×2 tiled base colour (side = 2 × resolution) | sRGB | 8 |
| `preview_lit.png` | RGB, offscreen wgpu lit preview | sRGB | 8 |
| `manifest.json` | description of the legacy export (`format: "glaze-maps"`) | JSON | — |

Normal convention: Glaze generates tangent-space normals from the height field with +X right, +Y up (OpenGL). `--normal directx` flips the green channel (Y) for engines that expect +Y down. The ORM file always packs R=AO, G=roughness, B=metallic.

`manifest.json` has `format: "glaze-maps"`, `version: 1`, `generator`, `material`, `resolution`, `seed`, `normal_convention`, `data_bit_depth`, `files` (name, file, channels, bit_depth, color_space, width, height, `fnv1a64` of the PNG bytes), `preview_tiled` and `notes`. `preview_lit.png` is noted in `notes` and is written alongside the manifest when previews are enabled (the manifest field list covers the seven map files plus the tiled preview reference; lit preview presence is reported by the CLI/MCP result, not as a manifest file entry).

### Interchange export manifest (`glaze export`)

The legacy `glaze render` / `glaze_export` layout above is unchanged in v0.5.0. The new `glaze export --target ...` command writes its own `manifest.json` with `format: "glaze-export"`, `version: 1`, `generator`, `target`, `material`, `material_file`, `resolution`, `seed`, `normal_convention`, `color_space`, `image_format`, `sample_type`, `files` (`role`, `file`, `channels`, `bit_depth`, `color_space`, `width`, `height`, `fnv1a64`) and `assumptions`. Target layouts, channel packing, colour-space rules and the glTF/USD material descriptions are specified in [EXPORT.md](EXPORT.md).

## Versioning policy

- `format` stays `"glaze"`. `version` increments only for breaking file changes: renamed or removed fields, changed parameter encodings, new schema that older readers cannot safely ignore, or changed node math that alters golden outputs.
- Version 2 was introduced in v0.4.0 for the `layers` array. Version 1 files remain readable with an empty layer stack and upgrade on save as described above. v0.5.0 added no `.glaze` fields and kept format version 2.
- **Version 3 was introduced in v0.6.0** for `groups` and `nodes[].group`. v1 and v2 files load losslessly and upgrade on save as described above.
- **Version 4 was introduced in v2.0.0** for nested exposed group parameters (v3 files with nested targets require v4). v1-v3 files load losslessly and save as v4.
- **Version 5 was introduced in v2.5.0** for the optional top-level `channel_pack` object. v1-v4 files load losslessly and save as v5; only v5 may declare `channel_pack`.
- Additive changes (new built-in node types, new optional parameters or fields with defaults) keep the version and are listed in [CHANGELOG.md](CHANGELOG.md). Plugin node types are supplied by installed plugin specs rather than the base format.
- A newer file on an older binary must fail with `E_VERSION` and an upgrade message. This is tested.
### Compatibility guarantee

- **Stable v3.** Format version 3 is the published stable `.glaze` format for the Glaze 1.x line. A version 3 file written by any released Glaze 1.x build loads, validates, evaluates and exports with identical map bytes in later Glaze 1.x builds. Node math and map encoding for existing node types and parameters do not change within 1.x; additive features keep version 3 and list their optional fields or new node types in [CHANGELOG.md](CHANGELOG.md).
- **Breaking changes.** Any breaking change needs a new format version number, a published spec in this file and a lossless migration from v3. Older binaries must reject a newer version with `E_VERSION` and an upgrade message before parsing fields.
- **Legacy v1 and v2.** Glaze 1.0.0 reads v1 and v2 files losslessly into v3. They are frozen legacy inputs: no Glaze 1.x build writes v1 or v2. `glaze migrate` makes the upgrade explicit; load/save upgrades on write.
- **Proven by tests.** Fixtures `examples/migrations/brick_wall_v1.glaze`, `painted_metal_v2.glaze` and their v3 counterparts migrate and render to byte-identical maps in `crates/glaze-core/tests/v100_format.rs`. Unknown fields stay errors on every version, so typos never pass silently.


## Format version 4 (v2.0.0)

v4 changes no core node, connection, layer or group schema field. It lifts one v3
validation rule: an exposed parameter (`groups[].params[]`, `{ name, node, param }`) may
target a **nested group instance** inside the definition, not only a built-in or plugin
node. During expansion the parameter override is forwarded into the nested instance's
effective parameters and then mapped to that definition's own exposed parameters.

- **v3 -> v4 (lossless):** every node, parameter, position, connection, layer, group
  definition, exposed port and exposed parameter is preserved; the next save writes
  version 4. A version 3 file whose exposed parameters only target direct nodes is valid
  in v4 unchanged apart from the version number.
- **Nested targets:** an exposed parameter of definition A may target a node inside A that
  is a group instance of definition B. The target parameter name must be an exposed
  parameter of B (or a further nested forwarding chain); cycles remain rejected.
  A version 3 file that targets a nested group with an exposed parameter fails validation
  (`exposed parameter targets a nested group instance; requires project format version
  4` or equivalent message) until migrated to v4.
- **v1/v2/v3 files** migrate through the existing v1->v2 (layers), v2->v3 (groups) and
  v3->v4 (nested exposed parameters) steps in memory and save as version 4.
- **Grouped save/reopen:** definitions, nested instances, exposed ports, exposed
  parameters, internal node positions and internal connections round-trip exactly; the
  v2.0.0 tests compare every field and expand/evaluate the reopened project.

## Format version 6 (v3.5.0)

v6 adds one optional top-level array, `export_presets`, and no new node types. Existing nodes, parameters, connections, layers, groups, exposed parameters and `channel_pack` are unchanged, and graphs without presets serialize without the field.

Each preset object is strict (`deny_unknown_fields`):

| Field | Type | Required | Notes |
|---|---|---|---|
| `name` | string | yes | 1..=60 characters, no leading or trailing whitespace, unique in the project (case-insensitive). |
| `target` | string | yes | `generic`, `unity`, `unreal`, `gltf` or `usd`. |
| `format` | string | yes | `png8`, `png16`, `exr-half`, `exr-float`, `tiff8` or `tiff16`. |
| `bit_depth` | integer | yes | Must equal the format depth: 8 for png8/tiff8, 16 for png16/exr-half/tiff16, 32 for exr-float. |
| `size` | integer | yes | Square export size, 64..=4096. |
| `maps` | array | yes | Non-empty, unique subset of `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm` (stored in canonical order when saved through the API). |
| `normal_convention` | string | yes | `opengl` or `directx`. |

Validation: `export_presets` on a project with version < 6 is rejected (`export_presets requires project format version 6`). Duplicate names, unknown fields, wrong bit depth, empty or unknown maps, out-of-range size and non-canonical target/format/convention values are rejected. Unknown fields in a preset object are rejected on load.

### Migration

v1-v5 files load losslessly: they receive an empty `export_presets` list and version 6 in memory; the next save writes version 6. A version 7+ file fails with `E_VERSION` and an upgrade message. `glaze migrate` reports `from_version` and `to_version` 6. Saving and reloading a v6 project with presets preserves every field.

## Format version 5 (v2.5.0)

v5 adds one optional top-level object, `channel_pack`, and the built-in `image` and
`channel_split` node types. Existing nodes, parameters, connections, layers, groups and
exposed parameters are unchanged.

### `channel_pack` object

| Field | Type | Required | Notes |
|---|---|---|---|
| `enabled` | boolean | no | Default `true`. Enabled packs render during evaluation (`MaterialMaps.packed`) and are exported automatically. |
| `bit_depth` | integer | no | `8` (default) or `16`. Channel values are quantised to this bit depth when the pack is rendered. |
| `r`, `g`, `b`, `a` | object | no | Channel source objects. Missing channels default to `{ "source": "", "invert": false }`. |

Each channel object has:

| Field | Type | Required | Notes |
|---|---|---|---|
| `source` | string | no | Empty string (default) uses a constant: `0` in R/G/B, `1` in A. Otherwise a canonical map (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`) or a graph output reference `<node_id>:<port>` (e.g. `ao:out`). Grayscale sources feed every target channel; colour sources take R, G, B or A respectively. |
| `invert` | boolean | no | Default `false`. `true` writes `1 - value` before quantisation. |

Example:

```json
"channel_pack": {
  "enabled": true,
  "bit_depth": 16,
  "r": { "source": "basecolor", "invert": false },
  "g": { "source": "roughness", "invert": false },
  "b": { "source": "metallic", "invert": true },
  "a": { "source": "ao:out", "invert": false }
}
```

Validation: `bit_depth` must be `8` or `16`; every non-empty `source` must be a canonical
map name or an existing node id with a non-empty port; a `channel_pack` in a project
whose version is below 5 is rejected. `channel_pack` is omitted from saved JSON when it
is `None`. The packed map exports through every export target as the extra map key
`packed` (see [EXPORT.md](EXPORT.md)).

### `image` and `channel_split` nodes

- `image` (Generator) has parameters `path` (text, default `""`), `color_space`
  (`srgb` default or `linear`) and `wrap` (`tile` default or `clamp`), and outputs
  `color` (color), `gray` (gray, linear Rec. 709 luma) and `alpha` (gray). It loads PNG
  8/16-bit, TIFF 8/16-bit and EXR half-float/float files. Since v2.6.0 a relative path
  resolves against the folder of the project file first and falls back to the current
  working directory; saving rewrites absolute paths inside the project folder to
  relative paths (paths outside stay absolute). An empty path renders a neutral grey
  placeholder; a missing file is an evaluation error naming the node, the raw path and
  the resolved path.
- `channel_split` (Operation) has one colour input `in` and four gray outputs `r`, `g`,
  `b`, `a`.

### Migration

v1-v4 files load losslessly: they receive `channel_pack: None` and the current version
in memory; the next save writes the current stable version. A v1-v4 file that declares
`channel_pack` fails validation. A file newer than the running build fails with `E_VERSION`
and an upgrade message.


## Image node paths (v2.6.0)

Format version stays 5: the path is still the plain string parameter `path` on an
`image` node, and the project folder is runtime-only state (`Project.base_dir`, never
serialized). The portable convention for new and saved projects is a relative path
using `/` separators, for example `"images/albedo.png"` or
`"../textures/pattern.png"`.

Resolution order for a relative `path` during load/evaluation:

1. `<project folder>/<path>` when that file exists;
2. `<current working directory>/<path>` when that file exists (fallback, keeps older
   projects and command-line use working);
3. otherwise the node fails with `E_EVALUATION` naming the node id, the raw path and
   the resolved `<project folder>/<path>` candidate.

On save (`save_project`, including `glaze migrate --out` and `glaze layer flatten --out`):
an absolute image path under the output folder (or a subfolder of it) is rewritten to a
path relative to the output file; an absolute path outside the output folder is kept
unchanged. Both cases resolve to the same file, so migration is lossless and saving
again is idempotent. Evaluation shares one decoded-image cache per run across every image
node (including nodes inside a `baked_material` stack and `graph_iterate` subgraphs), so
a file referenced by several nodes is decoded once per run.
