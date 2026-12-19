# `.glaze` project format and map set layout

## Project file

A `.glaze` file is UTF-8 JSON. Glaze v0.2.0 reads and writes format version 1. Unknown top-level or node fields are rejected on load (`E_FORMAT` / `E_PARSE`), while missing optional fields take their defaults. A file whose `version` is newer than the running build returns `E_VERSION` telling you to upgrade Glaze, even if the rest of the document would not parse as v1.

```json
{
  "format": "glaze",
  "version": 1,
  "name": "Brick Wall",
  "description": "Optional notes.",
  "resolution": 1024,
  "seed": 101,
  "nodes": [
    {
      "id": "bricks",
      "type": "warp",
      "name": "Optional display label",
      "params": { "amount": 0.004 },
      "position": [120.0, 64.0]
    }
  ],
  "connections": [
    { "from_node": "bricks", "from_port": "out", "to_node": "material", "to_port": "height" }
  ]
}
```

| Field | Type | Required | Notes |
|---|---|---|---|
| `format` | string | yes | Must be exactly `"glaze"`. |
| `version` | integer | yes | Format version. v0.2.0 supports `1..=1`. |
| `name` | string | yes | Display name; also used in manifest and graph drawings. |
| `description` | string | no | Notes; omitted when empty. |
| `resolution` | integer | yes | Preferred square map size, 64..=4096. Used when `render`/`preview` have no `--size`. |
| `seed` | integer | no | Master seed, unsigned 64-bit. Default 0. |
| `nodes` | array | no | Node objects. Default empty (such a project fails validation because it has no output). |
| `connections` | array | no | Connection objects. Default empty. |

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

Rules enforced by validation:

- Node ids are unique and non-empty; connection endpoints must reference existing nodes and ports.
- An input port has at most one incoming connection. A new connection into an occupied input replaces the old one (CLI/MCP connect).
- Port types are `gray` and `color`. A `gray` output may feed a `color` input (the gray value is replicated to RGB). A `color` output may not feed a `gray` input. A mismatch is an error naming both ports.
- Every required input must be connected. Optional inputs may stay unconnected and use their documented default behaviour.
- The graph must be acyclic. A cycle error lists node ids on the cycle.
- A project must contain a `material` node, or the fallback set `pbr_base_color`, `pbr_height`, `pbr_roughness`, `pbr_metallic`, `pbr_ao` with their inputs connected.
- Parameter values must match their declared kind and range (numbers, integers, booleans, enum variants, hex colours, gradient stops, curve points). Errors name the node, node type, parameter, value and allowed range.

### Parameter value encodings

- **float / int / bool:** JSON number / boolean.
- **enum:** JSON string, one of the listed variants.
- **color:** `#rrggbb` or `#rrggbbaa` hex string.
- **stops:** semicolon-separated `position:#rrggbb` pairs, for example `0:#101010;0.5:#c08040;1:#f0e0c0`. Positions are 0..=1.
- **points:** semicolon-separated `x:y` pairs for the curve node, for example `0:0;0.5:0.65;1:1`.

## Determinism

Evaluation visits nodes in deterministic topological order (ready nodes are picked by ascending id). Every noise node combines the project seed, the node id and the node's `seed` parameter through a fold hash; noise functions use periodic integer-lattice hashes and wrap in both axes; there is no wall clock, threading or unordered map iteration in the evaluation path. The same file, seed, resolution and Glaze build therefore give bit-identical image buffers, PNG bytes and FNV-1a fingerprints. The test suite asserts a golden fingerprint at 128×128 and checks that reversing node and connection order does not change output.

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
| `manifest.json` | description of the export | JSON | — |

Normal convention: Glaze generates tangent-space normals from the height field with +X right, +Y up (OpenGL). `--normal directx` flips the green channel (Y) for engines that expect +Y down. The ORM file always packs R=AO, G=roughness, B=metallic.

`manifest.json` has `format: "glaze-maps"`, `version: 1`, `generator`, `material`, `resolution`, `seed`, `normal_convention`, `data_bit_depth`, `files` (name, file, channels, bit_depth, color_space, width, height, `fnv1a64` of the PNG bytes), `preview_tiled` and `notes`. `preview_lit.png` is noted in `notes` and is written alongside the manifest when previews are enabled (the manifest field list covers the seven map files plus the tiled preview reference; lit preview presence is reported by the CLI/MCP result, not as a manifest file entry).

## Versioning policy

- `format` stays `"glaze"`. `version` increments only for breaking file changes: renamed or removed fields, changed parameter encodings, or changed node math that alters golden outputs.
- Additive changes (new node types, new optional parameters or fields with defaults) keep the version and are listed in [CHANGELOG.md](CHANGELOG.md).
- A newer file on an older binary must fail with `E_VERSION` and an upgrade message. This is tested.
- Format v2 is planned with the v1.0.0 milestone (see [ROADMAP.md](ROADMAP.md)); v1 files will be migrated by a documented converter, not silently reinterpreted.
