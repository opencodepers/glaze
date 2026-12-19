# `.glaze` project format and map set layout

## Project file

A `.glaze` file is UTF-8 JSON. Glaze v0.5.0 reads format versions 1 and 2 and writes version 2 (the v0.5.0 export interchange work does not change the `.glaze` file format). Unknown top-level or node fields are rejected on load (`E_FORMAT` / `E_PARSE`), while missing optional fields take their defaults. A file whose `version` is newer than the running build returns `E_VERSION` telling you to upgrade Glaze, even if the rest of the document would not parse as v2.

```json
{
  "format": "glaze",
  "version": 2,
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
| `version` | integer | yes | Format version. v0.5.0 supports `1..=2`; files are saved as `2`. |
| `name` | string | yes | Display name; also used in manifest and graph drawings. |
| `description` | string | no | Notes; omitted when empty. |
| `resolution` | integer | yes | Preferred square map size, 64..=4096. Used when `render`/`preview` have no `--size`. |
| `seed` | integer | no | Master seed, unsigned 64-bit. Default 0. |
| `nodes` | array | no | Node objects. Default empty (such a project fails validation because it has no output). |
| `connections` | array | no | Connection objects. Default empty. |
| `layers` | array | no | Layer objects (format version 2+). Omitted when empty. |

### Node object

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Unique in the project. Used by connections and error messages. Referenced node ids must exist. |
| `type` | string | yes | Node type id from the library (`glaze nodes --json`). |
| `name` | string | no | Optional display label for editors and drawings. No effect on evaluation. |
| `params` | object | no | Parameter values keyed by parameter name. Missing parameters use the node's defaults. Unknown parameter names are validation errors. |
| `position` | `[x, y]` | no | Optional editor canvas position. No effect on evaluation or graph PNG layout. |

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

### Format migration (v1 to v2)

- A version 1 file has no `layers`; it loads with an empty layer stack, evaluates exactly as before and is written as version 2 the next time it is saved. No node, parameter or position changes.
- A version 1 file that declares a non-empty `layers` array fails validation (`layers require project format version 2`).
- Version 2 files without `layers` are valid as long as the project has one `material` node (or the fallback marker set); the `layers` field is omitted on save when empty.
- A version 2 file read by Glaze v0.3.0 or earlier fails with `E_VERSION` and an upgrade message.

### Validation rules

- Node ids are unique and non-empty; connection endpoints must reference existing nodes and ports.
- An input port has at most one incoming connection. A new connection into an occupied input replaces the old one (CLI/MCP connect).
- Port types are `gray` and `color`. A `gray` output may feed a `color` input (the gray value is replicated to RGB). A `color` output may not feed a `gray` input. A mismatch is an error naming both ports.
- Every required input must be connected. Optional inputs may stay unconnected and use their documented default behaviour.
- The graph must be acyclic. A cycle error lists node ids on the cycle.
- A project must contain a `material` node, or the fallback set `pbr_base_color`, `pbr_height`, `pbr_roughness`, `pbr_metallic`, `pbr_ao` with their inputs connected.
- With no layers, exactly one `material` node is allowed (the existing rule). With layers, the project needs exactly one base `material` node that no layer references, plus one valid `material` node per layer; a layer material cannot be shared, and every `material` node must be either the base or referenced by one layer.
- Parameters must match their declared kind and range (numbers, integers, booleans, enum variants, hex colours, gradient stops, curve points). Errors name the node, node type, parameter, value and allowed range.

### Parameter value encodings

- **float / int / bool:** JSON number / boolean.
- **enum:** JSON string, one of the listed variants.
- **color:** `#rrggbb` or `#rrggbbaa` hex string.
- **stops:** semicolon-separated `position:#rrggbb` pairs, for example `0:#101010;0.5:#c08040;1:#f0e0c0`. Positions are 0..=1.
- **points:** semicolon-separated `x:y` pairs for the curve node, for example `0:0;0.5:0.65;1:1`.

## Determinism

Evaluation visits nodes in deterministic topological order (ready nodes are picked by ascending id), evaluates the base material, then evaluates each layer graph and blends layers in stack order. Every noise node combines the project seed, the node id and the node's `seed` parameter through a fold hash; noise functions use periodic integer-lattice hashes and wrap in both axes; there is no wall clock, threading or unordered map iteration in the evaluation path. The same file, seed, resolution and Glaze build therefore give bit-identical image buffers, PNG bytes and FNV-1a fingerprints. The test suite asserts a golden fingerprint at 128×128, checks that reversing node and connection order does not change output, and checks every post node output and layer preset for determinism and seamless tiling.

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
- Version 2 was introduced in v0.4.0 for the `layers` array. Version 1 files remain readable with an empty layer stack and upgrade on save as described above. v0.5.0 adds no `.glaze` fields and keeps format version 2.
- Additive changes (new node types, new optional parameters or fields with defaults) keep the version and are listed in [CHANGELOG.md](CHANGELOG.md).
- A newer file on an older binary must fail with `E_VERSION` and an upgrade message. This is tested.
- Format v2 is the planned stable format for the v1.0.0 milestone (see [ROADMAP.md](ROADMAP.md)) with a compatibility guarantee.
