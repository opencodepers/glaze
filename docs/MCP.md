# Glaze MCP server

The `glaze-mcp` binary (also available as `glaze mcp`) is a Model Context Protocol server over stdio. It implements protocol revision `2024-11-05` and exposes **104 tools**.

## Transport and startup

- Transport: newline-delimited JSON-RPC 2.0 on stdin/stdout (one JSON message per line).
- Stdout carries protocol messages only. Diagnostics go to stderr.
- Start with `glaze mcp` or run the `glaze-mcp` binary directly.
- Supported methods: `initialize`, `notifications/initialized`, `ping`, `tools/list`, `tools/call`, `resources/list`, `prompts/list`.
- Every tool is stateless and works on `.glaze` files by path. Relative paths resolve against the server process working directory.
- Tool failures return a normal result with `isError: true` and a text message starting with a stable code such as `E_VALIDATION`. Unknown methods return JSON-RPC error `-32601`; malformed JSON returns `-32700`.

## Client configuration

```json
{
  "mcpServers": {
    "glaze": {
      "command": "/absolute/path/to/glaze",
      "args": ["mcp"]
    }
  }
}
```

Or use the standalone binary: `"command": "/absolute/path/to/glaze-mcp"`.

## Example exchange

```json
{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"demo","version":"1"}}}
{"jsonrpc":"2.0","id":2,"method":"tools/list"}
{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"glaze_create_project","arguments":{"path":"out/demo.glaze","preset":"brick_wall"}}}
{"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"glaze_export","arguments":{"path":"out/demo.glaze","out_dir":"out/demo_maps","size":512}}}
```

## Tool reference

### `glaze_list_nodes`

List or search the node library. Returns id, category, doc and parameters for each matching node type.

| Argument | Type | Required | Description |
|---|---|---|---|
| `category` | string | no |  Values: generator, mask, filter, adjustment, operation, color, post, pbr. |
| `full` | boolean | no | Include ports and parameter metadata. Default true. |
| `search` | string | no | Case-insensitive text matched against id, doc and params. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_get_node`

Get the full documentation, ports and parameters of one node type.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Node type id, for example 'bricks'. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_presets`

List the built-in example materials that ship with Glaze.

| Argument | Type | Required | Description |
|---|---|---|---|
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_design_recipes`

List built-in and user-supplied prompt-to-graph recipes with source badges, finish words, noise families, skipped bad recipe files with reasons, and the local recipe engine note. This is a deterministic offline recipe library, not a language model.

| Argument | Type | Required | Description |
|---|---|---|---|
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_validate_design_recipe`

Strictly validate one glaze-recipe v1 JSON recipe file. Checks unknown fields, built-in shadowing, unknown node types and ids, parameter ranges, cycles, dangling terminal nodes and bindings. Returns the id, name, keyword slots and template size when valid.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a glaze-recipe v1 JSON file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_install_design_recipe`

Validate one glaze-recipe v1 JSON file and install it into the active recipes folder (default recipes/ or GLAZE_RECIPES_DIR). Invalid recipes are rejected with the reason and nothing is written.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Optional recipe folder override; defaults to GLAZE_RECIPES_DIR or recipes/. |
| `path` | string (.glaze) | yes | Path to a glaze-recipe v1 JSON file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_recipe_pack`

Validate recipe JSON files and export them as one recipe pack zip with a pack.json manifest. Rejects an invalid recipe or duplicate id and names the failing entry.

| Argument | Type | Required | Description |
|---|---|---|---|
| `files` | array | yes | Recipe JSON file paths to include. |
| `name` | string | no | Optional pack display name; defaults to the output file stem. |
| `out` | string | yes | Destination pack zip path. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_install_recipe_pack`

Strictly validate a recipe pack zip (manifest plus every recipe) and install all recipes into the active recipes folder. A bad manifest or invalid recipe is rejected with the failing entry named and nothing is written.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Optional recipe folder override; defaults to GLAZE_RECIPES_DIR or recipes/. |
| `path` | string (.glaze) | yes | Path to the recipe pack zip. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_design`

Turn a material prompt such as 'rusty iron plate' into a valid editable graph plus variants (default 3) using the offline deterministic local recipe engine. No network call and no API key. Unknown prompts fall back to a stated closest recipe. Prompts can name two to four materials for a masked layered blend. Saves variant-1.glaze ... and design.json into out; with render=true also renders each variant map set on CPU.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | no | Output folder for variant .glaze files and design.json; defaults to out/design/<prompt-slug>. |
| `prompt` | string | yes | Material name or short description, for example 'rusty iron plate', 'wet slate roof' or 'worn brass'. |
| `render` | boolean | no | Render each generated variant map set on CPU into variant-N/ folders. Default: false. |
| `seed` | integer | no | Master seed for deterministic variants. Default: 1. |
| `size` | integer | no | Square render size when render=true (default: project resolution). |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `variants` | integer | no | Number of variants; each differs by seed, noise family and wear amount. Default: 3. |

### `glaze_create_project`

Create a new .glaze project. Uses the starter graph or a built-in preset. Fails if the file exists unless overwrite is true.

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | no |  |
| `overwrite` | boolean | no |  Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preset` | string | no |  Values: brick_wall, wood_planks, rusted_metal, concrete, fabric_weave, cobblestone, worn_pavement, terrazzo_tiles, deco_starburst, painted_metal, engine_trim, layered_stone_wall, terrain_material, laminated_floor, brushed_steel, cast_iron, copper_patina, sandstone, marble, oak_parquet, burlap, velvet, asphalt, mossy_ground, enamel_paint, comic_ink. |
| `resolution` | integer | no |  Default: 512. |
| `seed` | integer | no |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_read_project`

Read a .glaze project file. Returns the project JSON plus validation status.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_project_info`

Summarise a project: metadata, node list, connections, output node and validation errors.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_validate_project`

Validate a .glaze project strictly: format, parameters, ports, type compatibility, missing inputs, cycles and output nodes.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_add_node`

Add a node to a project file. Fails on duplicate id or unknown type. The file is saved; the result reports validation status.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `name` | string | no |  |
| `params` | object | no |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `type` | string | yes |  |

### `glaze_remove_node`

Remove a node and its connections from a project file, then validate.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_set_param`

Set a parameter value on a node in a project file, then validate and save.

| Argument | Type | Required | Description |
|---|---|---|---|
| `node` | string | yes |  |
| `param` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `value` | object | yes | JSON value: number, bool, enum string, hex colour, or stops/points text. |

### `glaze_connect`

Connect an output port to an input port in a project file. An existing connection into that input is replaced. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `from_node` | string | yes |  |
| `from_port` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `to_node` | string | yes |  |
| `to_port` | string | yes |  |

### `glaze_disconnect`

Remove the connection feeding an input port in a project file. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `to_node` | string | yes |  |
| `to_port` | string | yes |  |

### `glaze_update_project`

Update project metadata: name, description, resolution or seed. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `description` | string | no |  |
| `name` | string | no |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `resolution` | integer | no |  |
| `seed` | integer | no |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_layers`

List the material layer stack of a project, including blend mode, opacity, mask, mute and solo flags.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_add_layer`

Add a layer to a project. Without material, a starter layer graph is created with a new material node; with material, an existing material node is used. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `mask` | string | no | Gray output as node.port. |
| `material` | string | no |  |
| `mode` | string | no |  Values: normal, add, multiply, overlay, screen, max, min, height. |
| `name` | string | no |  |
| `opacity` | number | no |  Default: 1. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_remove_layer`

Remove a layer and prune the nodes used only by that layer graph. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_reorder_layer`

Move a layer to a new stack index (0 = first layer over the base). Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `index` | integer | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_set_layer`

Change layer properties: name, blend mode, opacity, mask (node.port, or 'none' to clear), muted or solo. Validates and saves.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes |  |
| `mask` | string | no | Gray output as node.port, or 'none' to clear. |
| `mode` | string | no |  Values: normal, add, multiply, overlay, screen, max, min, height. |
| `muted` | boolean | no |  |
| `name` | string | no |  |
| `opacity` | number | no |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `solo` | boolean | no |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_render`

Evaluate a project and render one map to PNG. Set tiled=true for a 2x2 tiled image. Base colour is 8-bit sRGB RGB; data maps accept bit_depth 8 or 16.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bit_depth` | integer | no |  Values: . |
| `device` | string | no | Evaluation device: auto (GPU when a hardware adapter and supported graph exist), cpu or gpu. Defaults to GLAZE_EVAL_DEVICE or auto. Values: auto, cpu, gpu. |
| `map` | string | no |  Values: basecolor, height, normal, roughness, metallic, ao, orm. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out` | string | yes | Output PNG path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Override project resolution. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `tiled` | boolean | no |  Default: false. |

### `glaze_eval_device`

Evaluate a project with the optional GPU compute path or the CPU path and report which device ran, the wgpu adapter details, any fallback reason and the wall time. Auto uses the GPU only on a hardware adapter and a GPU-supported graph; cpu always uses the CPU evaluator.

| Argument | Type | Required | Description |
|---|---|---|---|
| `device` | string | no | Evaluation device: auto, cpu or gpu. Values: auto, cpu, gpu. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Override project resolution. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_preview`

Render a lit PBR preview PNG with wgpu using the material maps (2x2 tiles, PBR shader).

| Argument | Type | Required | Description |
|---|---|---|---|
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out` | string | yes | Output PNG path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preview_size` | integer | no |  Default: 768. |
| `size` | integer | no | Map resolution to evaluate at. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_channels`

Export the resolved graph channel set (basecolor, roughness, metallic, height, normal, plus ao and orm) at the chosen resolution as separate PNG files with channels.json, or as one packed <name>_channels.zip archive.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bit_depth` | integer | no |  Values: . |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes |  |
| `packed` | boolean | no | Write one <name>_channels.zip instead of separate files. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Override project resolution; 2048 and 4096 use streaming evaluation. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_preset`

One-click engine preset export for unity, unreal or gltf. Writes base colour (sRGB), normal in the preset convention (OpenGL for Unity/glTF, DirectX for Unreal) and packed ORM (R=AO, G=roughness, B=metallic) plus preset.json. Use 1024, 2048 or 4096.

| Argument | Type | Required | Description |
|---|---|---|---|
| `density` | integer | no |  Default: 48. |
| `displacement` | number | no |  Default: 0.08. |
| `mesh` | boolean | no | Also export the displaced mesh as OBJ + MTL next to the maps and record it in preset.json. Default: true. |
| `mesh_kind` | string | no |  Values: sphere, plane, cube. |
| `midlevel` | number | no |  Default: 0.5. |
| `name` | string | no | Material name used for file names (default: project name). |
| `normal_convention` | string | no | Optional normal convention override for the OBJ textures (default: preset convention). Values: opengl, directx. |
| `out_dir` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preset` | string | yes |  Values: unity, unreal, gltf. |
| `size` | integer | no | Output resolution (default: project resolution). Values: . |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_bake_texture_set`

Bake a PBR texture set from the material graph at 256, 512, 1024 or 2048 px: basecolor, normal, roughness, metalness and AO written as lossless PNG and half-float tiled OpenEXR (64x64 tile blocks), plus bake.json with real byte sizes and measured eval/encode/total milliseconds. Optional bake preset draft (256), game (512), hero (1024) or film (2048).

| Argument | Type | Required | Description |
|---|---|---|---|
| `format` | string | no | Write PNG, tiled EXR or both. Values: png, exr, both. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes | Output folder for the texture set and bake.json. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preset` | string | no | Optional bake preset selecting 256, 512, 1024 or 2048 px. Values: draft, game, hero, film. |
| `size` | integer | no | Square bake size in pixels (default: preset size or 512). Values: . |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_render_3d`

Render the channel set on a 3D mesh (sphere, plane, cube) with the wgpu PBR shader: GGX lighting, tangent-space normal mapping, roughness, metallic, AO and a studio or outdoor environment. Light direction is draggable in the editor and set by light_yaw/light_pitch here.

| Argument | Type | Required | Description |
|---|---|---|---|
| `environment` | string | no |  Values: studio, outdoor. |
| `light_pitch` | number | no |  Default: 40.0. |
| `light_yaw` | number | no |  Default: -35.0. |
| `mesh` | string | no |  Values: sphere, plane, cube. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out` | string | yes | Output PNG path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preview_size` | integer | no |  Default: 768. |
| `size` | integer | no | Map resolution to evaluate at. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_mesh`

Export a displaced 3D mesh with its PBR material: OBJ + MTL or glTF 2.0 + BIN, plus basecolor.png, normal.png and orm.png. Sphere, plane or cube; displacement comes from the height channel with strength, midlevel and mesh density controls.

| Argument | Type | Required | Description |
|---|---|---|---|
| `density` | integer | no |  Default: 48. |
| `displacement` | number | no |  Default: 0.08. |
| `format` | string | no |  Values: obj, gltf, both. |
| `mesh` | string | no |  Values: sphere, plane, cube. |
| `midlevel` | number | no |  Default: 0.5. |
| `name` | string | no | Material name used for file names (default: project name). |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes | Output folder for mesh, material and texture files. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Map resolution to evaluate at. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_animate`

Render a project's keyframed animation timeline to a PNG sequence and optionally MP4 (H.264 via ffmpeg) and a looping GIF. Animation tracks live in the project's optional `animation` object; see docs/ANIMATION.md.

| Argument | Type | Required | Description |
|---|---|---|---|
| `density` | integer | no |  Default: 32. |
| `displacement` | number | no |  Default: 0.0. |
| `environment` | string | no |  Values: studio, outdoor. |
| `format` | string | no |  Values: png, mp4, gif, all. |
| `fps` | integer | no | Frame rate override (default: timeline fps). |
| `frames` | integer | no | Frame count override. |
| `light_pitch` | number | no |  Default: 40.0. |
| `light_yaw` | number | no |  Default: -35.0. |
| `mesh` | string | no |  Values: sphere, plane, cube. |
| `midlevel` | number | no |  Default: 0.5. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes | Output folder for frames/, MP4 and GIF. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preview_size` | integer | no |  Default: 512. |
| `size` | integer | no | Map resolution to evaluate at. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_library`

Browse and export the built-in v1.7.0 material library (26 finished material graphs across metals, wood, stone, fabric, terrain, glass, ceramic and organic). List or search by text/category, or export editable .glaze files to a folder.

| Argument | Type | Required | Description |
|---|---|---|---|
| `action` | string | no |  Values: list, search, export. |
| `category` | string | no | Optional category filter: metals, wood, stone, fabric, terrain, glass, ceramic or organic. |
| `id` | string | no | Material id to export (default: all matched materials). |
| `out_dir` | string | no | Folder for exported editable .glaze files (export action). |
| `query` | string | no | Case-insensitive text over name, description, tags, category and id. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_batch`

Validate or run a Glaze batch manifest (JSON or TOML) that renders .glaze projects, folders of projects, channel/map sets or unity/unreal/gltf presets with per-entry resolution and channels, parallel workers and a progress report written to batch-report.json.

| Argument | Type | Required | Description |
|---|---|---|---|
| `log_dir` | string | no | Folder for per-job logs (default: batch-logs next to the manifest). |
| `manifest` | string | yes | Path to batch manifest .json or .toml. |
| `mode` | string | no |  Values: run, validate. |
| `report_path` | string | no | Optional report path instead of batch-report.json next to the manifest. |
| `resume` | boolean | no | Skip jobs already finished in the previous report. Default: false. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `workers` | integer | no | Parallel jobs (0 uses the manifest workers field). Default: 1. |

### `glaze_tile_check`

Check seamless tiling of all PBR maps by comparing wrap-seam jumps with the worst interior neighbour jumps.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_recipe_variations`

Generate N deterministic variations of a glaze-recipe v1 by perturbing only the parameters declared in its optional variations block. Variation 0 uses the base seed; each later variation derives its seed with a fixed odd stride. Writes one variation-NN folder per variation (.glaze, optional rendered maps and variation.json with per-file SHA-256) plus variations.json. resume=true skips variations whose files exist and match their recorded hashes, giving byte-identical output for the same seed and count.

| Argument | Type | Required | Description |
|---|---|---|---|
| `count` | integer | yes | Number of variations. |
| `file` | string | yes | Recipe JSON path, built-in recipe id, or installed recipe id. |
| `out_dir` | string | yes | Output folder for variation-NN folders and variations.json. |
| `render` | boolean | no | Also render all PBR maps and tiled preview for each variation. Default: false. |
| `resume` | boolean | no | Skip variations whose output exists and matches its recorded hash. Default: false. |
| `seed` | integer | no | Base seed; each variation derives a deterministic seed from it. Default: 1. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_check_seam`

Seam proof: compute real edge continuity error for every selected exported map by wrapping the map and comparing the last column with the first column and the last row with the first row. Reports per-map and overall mean absolute error, max absolute error and percentage of boundary pixels over the threshold, with pass/fail. Default threshold 0.06; a map passes when mean absolute error is at or below the threshold.

| Argument | Type | Required | Description |
|---|---|---|---|
| `maps` | array | no | Maps to check (default: all seven canonical maps, plus packed when defined). |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Square map size in pixels (default: project resolution). |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `threshold` | number | no | Per-pixel absolute RGB difference threshold. Default: 0.06. |

### `glaze_map_histogram`

Compute a real pixel histogram over rendered PBR maps and return bin counts, min, max, mean, median and pixel count per map. Grayscale maps use their channel; colour maps use Rec. 709 luma. Values are clamped to 0..1 and each pixel lands in one of the equal-width bins from 0 to 1. Defaults to all seven canonical maps and 32 bins.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bins` | integer | no | Number of equal-width bins per map. Default: 32. |
| `map` | string | no | Single map key (or comma-separated keys): basecolor, height, normal, roughness, metallic, ao, orm, packed. |
| `maps` | array | no | Maps to histogram (default: all seven canonical maps). |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Square map size in pixels (default: project resolution). |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_graph_tidy`

Lay out every node in a .glaze project by dependency depth with even spacing and no overlaps. The layout is deterministic; positions are saved to the project (or to out when given). Returns the layer count, moved node count, canvas size and positions.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | no | Optional output .glaze path; when omitted the input project is saved in place. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_graph_unused`

List nodes in a .glaze project that feed no material or channel output (nodes outside every path to an output node). Returns the count and sorted node ids with type and label.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_graph_collapse`

Wrap selected top-level nodes of a .glaze project into one saved group, reconnect external links through exposed input and output ports, validate and save the project. Returns group id, instance node id, exposed port counts and remaining node count.

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | yes | Group name (1..=128 characters). |
| `nodes` | array | yes | Node ids to collapse into one group. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_export_presets`

List named export presets stored inside a .glaze project (format v6). Each preset records target, format, bit depth, size, map selection and normal convention.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_save_export_preset`

Save or replace a named export preset inside a .glaze project (format v6). Validates target, format, bit depth matching the format, size 64..=4096, non-empty unique maps and normal convention, then saves the project.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bit_depth` | integer | no | Optional; must match the format bit depth (default: format depth). Values: . |
| `format` | string | yes |  Values: png8, png16, exr-half, exr-float, tiff8, tiff16. |
| `maps` | array | no | Selected maps (default: all seven). |
| `name` | string | yes | Unique preset name, 1..=60 characters. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | yes |  |
| `target` | string | yes |  Values: generic, unity, unreal, gltf, usd. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_apply_export_preset`

Apply a named export preset stored in a .glaze project: evaluate at the saved size and run a real export through its target layout, image format and bit depth, selected maps and normal convention. Writes the target files and manifest.json, and returns the report.

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | yes | Preset name. |
| `out_dir` | string | yes | Output folder for the target export. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_remove_export_preset`

Remove a named export preset from a .glaze project and save the project. Returns the removed preset and remaining count.

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | yes | Preset name. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export`

Export the full PBR map set (basecolor, height, normal, roughness, metallic, ao, orm as PNG, plus preview_tiled.png and manifest.json) and, unless previews=false, preview_lit.png rendered with wgpu.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bit_depth` | integer | no |  Values: . |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preview_size` | integer | no |  Default: 768. |
| `previews` | boolean | no |  Default: true. |
| `size` | integer | no |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_export_targets`

List export targets (generic, unity, unreal, gltf, usd) with their normal convention, naming and channel-packing notes.

| Argument | Type | Required | Description |
|---|---|---|---|
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_interchange`

Export engine-ready PBR maps for a target (generic, unity, unreal, gltf, usd) as png8, png16, exr-half, exr-float, tiff8 or tiff16 with per-map colour-space conversion (auto, linear, srgb), optional map selection and optional portable material description (glTF .gltf or USD .usda), plus manifest.json.

| Argument | Type | Required | Description |
|---|---|---|---|
| `color_space` | string | no |  Values: auto, linear, srgb. |
| `format` | string | no |  Values: png8, png16, exr-half, exr-float, tiff8, tiff16. |
| `glb` | boolean | no | glTF target: embed PNG maps and a swatch quad in a self-contained .glb Default: false. |
| `maps` | array | no | Subset of basecolor, height, normal, roughness, metallic, ao, orm (default all). |
| `material` | boolean | no |  Default: false. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes |  |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no |  |
| `target` | string | no |  Values: generic, unity, unreal, gltf, usd. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_read_material`

Read a portable Glaze material description (.gltf JSON or .usda ASCII) and return name, texture references and factors.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a Glaze .gltf or .usda material description. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_import_material`

Read a Glaze glTF or USD material description back as a valid starter .glaze project (starting point with the imported name and texture references recorded; the graph is the neutral starter graph).

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | no | Optional material name override. |
| `out` | string | yes | Output .glaze project path. |
| `path` | string (.glaze) | yes |  |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_plugins`

List installed declarative plugins from the plugins folder (or an explicit plugins_dir), including plugin-supplied node ids and any rejected spec files with their validation errors.

| Argument | Type | Required | Description |
|---|---|---|---|
| `plugins_dir` | string | no | Optional plugins folder; defaults to GLAZE_PLUGINS_DIR or ./plugins. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_plugin_pack_list`

List the installed plugin pack registry: every installed pack with its id, name, version, source (bundled or install folder), enabled state, entry counts and each plugin spec with its loaded state, node ids and skip reason. Skipped plugin specs are also returned in a flat list with reasons.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_plugin_pack_import`

Strictly validate and import a pack folder carrying materials, groups, node presets and declarative plugin specs into <library_dir>/packs/<pack-id>, then reload the plugin registry. Rejects unknown fields, bad parameter ranges, duplicate ids, built-in node shadowing and conflicting plugin ids with a clear reason; reports every skipped plugin spec with its reason.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `path` | string (.glaze) | yes | Pack folder containing pack.json. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_plugin_pack_export`

Export an installed pack to a portable folder with deterministic sorted files: every data file is copied in sorted relative path order and pack.json is rewritten with material, group, node preset and plugin entries sorted by id. The exported folder passes the same strict validation as an install source and can be imported on another project or machine.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Installed pack id, for example starter. |
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `out_dir` | string | yes | Empty output folder for the exported pack. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_validate_plugin`

Validate one declarative plugin JSON spec strictly. Returns valid=true with plugin id and node ids, or valid=false with the full error message; unknown fields, bad expressions and attempts to shadow built-in node ids are rejected.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Path to a plugin JSON spec file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_create_group`

Create a saved node group from a set of top-level node ids in a .glaze project. Boundary connections become exposed ports; writes v3 format to the project (or out_path) and returns the group id, instance node id and exposed ports.

| Argument | Type | Required | Description |
|---|---|---|---|
| `name` | string | yes | Group name. |
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `select` | array | yes | Top-level node ids to group. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_expand_group`

Deterministically expand groups into a flat graph. By default expands every group instance and can save to out_path; with node it ungroups that one group instance and saves the edited project. Returns node/connection counts and flat node ids.

| Argument | Type | Required | Description |
|---|---|---|---|
| `node` | string | no | Optional group node id to ungroup in place instead of expanding all groups to a flat view. |
| `out_path` | string | no | Optional output .glaze path for the expanded graph. |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_flatten_group`

Flatten one group instance (or every group instance when node is omitted) into plain built-in/plugin nodes, recursively expanding nested groups, pruning unused group definitions and validating the result. Material maps evaluate identically before and after flatten. Writes the project (or out_path) and returns flattened group -> plain node ids.

| Argument | Type | Required | Description |
|---|---|---|---|
| `node` | string | no | Optional top-level group instance node id; omitted flattens every group instance. |
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_packs`

List installed packs under <library_dir>/packs with their enabled state, material presets, group presets, node presets and plugin specs. Packs are installed with glaze_install_pack; the bundled starter pack can be installed without a path.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_install_pack`

Install a pack folder (pack.json plus material projects, group presets, node presets and plugin specs) into <library_dir>/packs/<pack-id>, or install the bundled starter pack when path is omitted. Validates every entry, rejects bad or conflicting packs with a reason and replaces an existing pack with the same id.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `path` | string (.glaze) | no | Pack folder containing pack.json; omit to install the bundled starter pack. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_verify_pack`

Verify a pack folder before install without changing anything on disk. Checks the manifest schema, relative paths that could escape the pack folder, oversized or binary files, allowed image signatures and duplicate ids across materials, node presets, groups and plugins. Returns a report with valid, file count, total bytes, checks and clear refusal reasons.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Pack folder containing pack.json. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_pack`

Save a .glaze project, or one saved group inside it, as a new pack folder (materials/, groups/ and pack.json) with an optional preview thumbnail copied into thumbs/. Fails if the output folder already contains pack.json. The new pack can then be installed with glaze_install_pack.

| Argument | Type | Required | Description |
|---|---|---|---|
| `description` | string | no | Optional description. |
| `group` | string | no | Optional saved group id to export as a group preset instead of the whole graph as a material preset. |
| `id` | string | no | Pack and entry id (lowercase letters, digits, '_' or '-'); defaults to the sanitised project file stem. |
| `name` | string | no | Display name; defaults to the project name. |
| `out_dir` | string | yes | Path to a .glaze project file. |
| `path` | string (.glaze) | yes | Source .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `thumbnail` | string | no | Optional preview image (png, jpg or webp) copied into the pack. |

### `glaze_insert_group_preset`

Insert a group preset from an installed pack into a .glaze project as a new group instance. Copies the needed group definitions (reusing identical ones), adds an unattached group node, validates and saves the project, and returns the group id and new node id.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `pack` | string | yes | Installed pack id. |
| `path` | string (.glaze) | yes | Target .glaze project file. |
| `preset` | string | yes | Group preset id inside the pack. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `x` | number | no | Optional canvas x position for the new group node. |
| `y` | number | no | Optional canvas y position for the new group node. |

### `glaze_remove_pack`

Remove an installed pack by id from <library_dir>/packs. Returns the removed pack id.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Installed pack id, for example starter. |
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_apply_node_preset`

Apply a node preset from an installed pack to a node in a .glaze project. The node type must match the preset; all preset parameters replace the node's parameters and the project is validated and saved.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `node` | string | yes | Node id whose type matches the preset node type. |
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `pack` | string | yes | Installed pack id, for example starter. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `preset` | string | yes | Node preset id inside the pack, for example fine_value_noise. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_pack_material`

Write a material preset from an installed pack as a standalone .glaze project after validating it. Fails if the output exists unless overwrite is true.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `material` | string | yes | Material preset id inside the pack, for example marble. |
| `overwrite` | boolean | no | Allow replacing an existing output file. Default: false. |
| `pack` | string | yes | Installed pack id, for example starter. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_scan_library`

Scan the material library: index all built-in presets, every .glaze project under source_dir recursively, and every saved group. Reads metadata without changing source files and writes the library index under library_dir. Returns counts by source kind, entries and skipped files with reasons.

| Argument | Type | Required | Description |
|---|---|---|---|
| `library_dir` | string | no | Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `source_dir` | string | no | Folder to scan recursively for .glaze projects; defaults to examples/library when present, otherwise the working directory. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_list_library`

List and search material library entries in deterministic order. Scans first when the index is missing or scan=true. Filters by name/description/tag text, tag, category, preset id or group source.

| Argument | Type | Required | Description |
|---|---|---|---|
| `category` | string | no | Category filter: preset, material or group. |
| `group_source` | string | no | Group source filter, for example preset:terrain_material or a project path. |
| `library_dir` | string | no | Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `preset` | string | no | Preset id filter. |
| `query` | string | no | Case-insensitive text matched against name, description, id, tags, preset and group source. |
| `scan` | boolean | no | Scan source_dir before listing. Default: false. |
| `source_dir` | string | no | Folder scanned when the index is missing or scan=true. |
| `tag` | string | no | Exact tag filter. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_get_library_entry`

Get one material library entry's metadata by id, including source hash, tags, group source, node counts and cached thumbnail path when present. Scans automatically when the index is missing.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Library entry id, for example preset:brick_wall or project:brick_sample-... |
| `library_dir` | string | no | Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `scan` | boolean | no | Scan source_dir before reading the entry. Default: false. |
| `source_dir` | string | no | Folder scanned when the index is missing or scan=true. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_create_project_from_library`

Create a new .glaze project from a library entry (preset, project file or saved group rendered as a standalone project). Loads the entry, validates it and saves it to path; fails if path exists unless overwrite is true.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Library entry id to build on. |
| `library_dir` | string | no | Library cache/index folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `overwrite` | boolean | no | Allow replacing an existing output file. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `scan` | boolean | no | Scan source_dir before creating the project. Default: false. |
| `source_dir` | string | no | Folder scanned when the index is missing or scan=true. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_eval_incremental`

Evaluate a project with the incremental evaluator. Run one or more passes over the same graph: the first fills the cache, later passes reuse cached node outputs and report evaluated and cached node counts with timings. Returns the cache statistics and output resolution.

| Argument | Type | Required | Description |
|---|---|---|---|
| `passes` | integer | no | Number of evaluation passes on the same graph. Default: 2. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Optional output resolution override. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_profile_graph`

Profile every node of a project with the real CPU evaluator. Returns wall time per node, cache hits vs nodes actually evaluated, graph total, parallel share, deterministic node order, hotspot nodes with share of node time and a plain suggestion line, and SHA-256 hashes of the rendered map samples. Optional map selects which map hashes to include (basecolor, height, normal, roughness, metallic, ao, orm, packed). Profiling does not change rendered bytes.

| Argument | Type | Required | Description |
|---|---|---|---|
| `map` | string | no | Map key or comma-separated keys to hash: basecolor, height, normal, roughness, metallic, ao, orm, packed (default: all seven canonical maps). |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no | Optional output resolution override. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `top` | integer | no | Number of hotspot nodes to report. Default: 8. |

### `glaze_list_reuse_presets`

List reusable material and graph presets stored in the presets folder. Returns kind, name, description, node count and file for each preset.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_save_reuse_preset`

Save a reusable preset from a project: pass a material node id to save the complete material (material preset), or one or more other node ids to save their upstream graph branch (graph preset). The preset is stored in the presets folder and can be applied to other documents.

| Argument | Type | Required | Description |
|---|---|---|---|
| `description` | string | no |  Default: "". |
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `kind` | string | no |  Values: auto, material, graph. |
| `name` | string | yes | Preset display name. |
| `node` | string | no | Node id to save, or comma separated node ids. |
| `nodes` | array | no | Node ids to save (alternative to node). |
| `out` | string | no | Also write the portable preset file to this path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_apply_reuse_preset`

Apply a stored reusable preset to a project. Material presets replace the project graph by default, or are inserted as a new top layer when replace is false; graph presets are inserted as a new branch with fresh ids. Validates the result and writes the project to path or out.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `name` | string | yes | Preset name or file slug. |
| `out` | string | no | Output project path; defaults to path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `replace` | boolean | no | Material presets replace the graph when true and are inserted as a top layer when false. Default: true. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_export_reuse_preset`

Export a stored reusable preset to a portable .glazepreset file that can be imported on another machine or document set.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `name` | string | yes | Preset name or file slug. |
| `out` | string | yes | Output preset file path. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_import_reuse_preset`

Import a .glazepreset file into the presets folder. The file is validated strictly (format, version, node types, parameters, ports, cycles).

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `path` | string (.glaze) | yes | Preset file (.glazepreset) to import. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_remove_reuse_preset`

Remove a stored reusable preset from the presets folder.

| Argument | Type | Required | Description |
|---|---|---|---|
| `dir` | string | no | Presets folder; defaults to GLAZE_REUSE_DIR or <library>/reuse-presets. |
| `name` | string | yes | Preset name or file slug. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_flatten_stack`

Flatten a layered .glaze project into plain wired graph nodes: one final material node, one layer_blend node per active layer (with normal helpers when a layer material has no explicit normal), unused layer nodes pruned, groups expanded and the graph validated strictly. Every map renders byte-identical to the live layer stack at 64 and 512 px. Returns the new node ids, final material id, blend node ids and before/after counts. Refuses stacks with no layers or baked_material layers.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_flatten_layers`

Flatten a layered .glaze project into one baked material node. The base material, every layer with its mask, opacity and blend mode and the nodes that feed them are baked into a single baked_material node; layers, connections, groups and timeline animation are removed. The flattened project renders byte-identical maps to the live stack.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_enable_pack`

Enable an installed pack. Its plugin specs load into the active plugin registry; disabled packs stay installed but their plugins do not load.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Installed pack id. |
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_disable_pack`

Disable an installed pack without removing it. Its plugin specs stop loading into the active plugin registry; materials, groups and node presets stay on disk.

| Argument | Type | Required | Description |
|---|---|---|---|
| `id` | string | yes | Installed pack id. |
| `library_dir` | string | no | Library folder; defaults to GLAZE_LIBRARY_DIR or .glaze-library. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_edit_group`

Free-form group editing: rename a group definition, expose or unexpose an internal port as a group input or output, reorder an exposed port, or dissolve the group (flatten its instances and remove the definition). Writes the project (or out_path) and returns the updated group.

| Argument | Type | Required | Description |
|---|---|---|---|
| `action` | string | yes | Edit action. Values: rename, expose, unexpose, reorder, dissolve. |
| `description` | string | no | Optional new description for rename. |
| `exposed_name` | string | no | Exposed port name for unexpose/reorder, or the desired name for expose. |
| `group` | string | yes | Group definition id. |
| `index` | integer | no | New zero-based position for reorder. |
| `name` | string | no | New group name for rename. |
| `node` | string | no | Internal node id for expose. |
| `out_path` | string | no | Optional output .glaze path (default: overwrite the input). |
| `output` | boolean | no | Target exposed outputs instead of inputs (expose/unexpose/reorder). Default: false. |
| `overwrite` | boolean | no | Allow replacing an existing out_path. Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `port` | string | no | Internal port name for expose. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_queue_run`

Run a resumable render queue file headlessly. Each job names a document, out folder, size, maps and target. The state file is written after every job; with resume=true, ok jobs whose outputs are intact are skipped. Returns a summary with per-job status, timings and output bytes.

| Argument | Type | Required | Description |
|---|---|---|---|
| `auth_token` | string | no | Optional auth token required from workers (constant-time check). |
| `log_dir` | string | no | Optional folder for one log file per job (default: batch-logs next to the queue file). |
| `path` | string (.glaze) | yes | Queue file (.json). |
| `resume` | boolean | no | Reuse ok jobs from the recorded state file when their outputs are intact. Default: false. |
| `retry_attempts` | integer | no | Optional worker reconnect attempts with exponential backoff (default 5). |
| `retry_base_ms` | integer | no | Optional base delay in milliseconds for exponential reconnect backoff (default 100). |
| `secret` | string | no | Optional shared secret required by workers when workers is set. |
| `stale_timeout_ms` | integer | no | Optional stale-worker timeout in milliseconds (default: GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS or 5000). |
| `state_path` | string | no | Optional state file path (default: <queue stem>.state.json next to the queue file). |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `tls_ca` | string | no | Optional CA/certificate PEM path local workers use to verify the coordinator (default: tls_cert). |
| `tls_cert` | string | no | Optional TLS certificate PEM path for the local coordinator (requires tls_key). |
| `tls_key` | string | no | Optional TLS private key PEM path for the local coordinator (requires tls_cert). |
| `tls_server_name` | string | no | Optional TLS server name checked against the coordinator certificate. |
| `workers` | integer | no | Optional number of local workers for a distributed run over loopback sockets; omitted runs sequentially. |

### `glaze_queue_status`

Show recorded job states of a render queue file without rendering anything. Returns counts, timings and one record per job.

| Argument | Type | Required | Description |
|---|---|---|---|
| `path` | string (.glaze) | yes | Queue file (.json). |
| `state_path` | string | no | Optional state file path. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_cache`

Inspect, list, prune or clear the on-disk Glaze caches. action=info reports the image decode cache and incremental node cache; action=list lists project cache namespaces with entries, bytes, hit rate and last used time; action=prune removes the oldest quarter of entries from one project or all projects; action=clear removes cached decoded images (and with project set, that project's node namespace).

| Argument | Type | Required | Description |
|---|---|---|---|
| `action` | string | no | info, list, prune or clear. Values: info, list, prune, clear. |
| `project` | string | no | Optional project name or namespace id for prune; with action=clear removes that project namespace. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_cache_list`

List the on-disk incremental node cache project namespaces: project name, namespace id, entry count, bytes on disk, hit rate, hits, misses and last used time.

| Argument | Type | Required | Description |
|---|---|---|---|
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_cache_prune`

Remove the oldest quarter of cached node entries from one project namespace (project name or id) or from every project when project is omitted. Returns files and bytes removed per project.

| Argument | Type | Required | Description |
|---|---|---|---|
| `project` | string | no | Optional project name or namespace id; omitted prunes every namespace. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_cache_clear`

Clear one project's incremental node cache namespace when project is set, or clear both the incremental node cache and the image decode cache when project is omitted. Returns removed files and bytes.

| Argument | Type | Required | Description |
|---|---|---|---|
| `project` | string | no | Optional project name or namespace id to clear only that namespace. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_queue_drain`

Drain a render queue: finish every remaining job (reusing intact ok jobs), write the state file, and stop workers when the queue is empty. Set workers to run local worker threads over loopback sockets; omitted runs sequentially. Returns the queue summary with stopped workers.

| Argument | Type | Required | Description |
|---|---|---|---|
| `auth_token` | string | no | Optional auth token required from local workers. |
| `log_dir` | string | no | Optional folder for one log file per job (default: batch-logs next to the queue file). |
| `path` | string (.glaze) | yes | Queue file (.json). |
| `secret` | string | no | Optional shared secret required by local workers. |
| `stale_timeout_ms` | integer | no | Optional stale-worker timeout in milliseconds (default: GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS or 5000). |
| `state_path` | string | no | Optional state file path. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `tls_ca` | string | no | Optional CA/certificate PEM path local workers use to verify the coordinator (default: tls_cert). |
| `tls_cert` | string | no | Optional TLS certificate PEM path for the local coordinator (requires tls_key). |
| `tls_key` | string | no | Optional TLS private key PEM path for the local coordinator (requires tls_cert). |
| `tls_server_name` | string | no | Optional TLS server name checked against the coordinator certificate. |
| `workers` | integer | no | Optional number of local workers; omitted runs sequentially. |

### `glaze_filter_auto_levels`

Auto Levels filter preview: stretches a gray input using low/high percentiles with strength and optional invert.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_histogram_scan`

Histogram Scan filter preview: ranks pixels by cumulative histogram and thresholds around a scan position with a contrast window.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_distance`

Distance and Angle filter preview: outputs the wrapped distance falloff (`out`) and/or nearest-edge direction angle (`angle`) from a thresholded gray input.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_flood_fill`

Flood Fill preview: grows seeded regions inside a colour tolerance on a generated colour source and returns the filled colour or mask preview.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_flood_fill_random_grayscale`

Flood Fill to Random Grayscale preview: fills every connected region of a thresholded mask with a deterministic random gray value.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_warp`

Warp filter preview: displaces a gray source by wrapped displacement maps and returns the warped result.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_value_processor`

Value Processor preview: applies separate editable curves to the R, G, B and A channels of an input and returns the processed colour.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_filter_splatter_circular`

Splatter Circular preview: scatters deterministic shapes on concentric rings and returns the colour or mask preview.

| Argument | Type | Required | Description |
|---|---|---|---|
| `out` | string | yes | Output PNG preview path. |
| `output` | string | no | Output port to preview when the node has several outputs (default: first output). |
| `params` | object | no | Node parameter overrides validated against the node spec. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_bake_mesh_ao`

Bake real 3D mesh ambient occlusion from a Wavefront OBJ file with a BVH ray test. Writes a UV-space AO PNG and returns bake statistics; sample count, distance and bias are configurable. FBX is not supported.

| Argument | Type | Required | Description |
|---|---|---|---|
| `bias` | number | no |  Default: 0.001. |
| `distance` | number | no |  Default: 0.5. |
| `mesh` | string | yes | Path to a Wavefront OBJ mesh with UVs (planar fallback if none). |
| `out` | string | yes | Output AO PNG path. |
| `samples` | integer | no |  Default: 64. |
| `size` | integer | no |  Default: 512. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_set_image_path`

Set or clear the file path of an `image` node in a project, and optionally its color_space and wrap parameters. Pass an empty image_path to clear the path back to the neutral grey placeholder. The image node reads PNG (8/16-bit), TIFF (8/16-bit) and EXR (half/float) files. Saves and validates the project.

| Argument | Type | Required | Description |
|---|---|---|---|
| `color_space` | string | no | Optional colour space override: srgb (default) or linear. Values: srgb, linear. |
| `image_path` | string | yes | Path to a PNG, TIFF or EXR file; empty clears the path. |
| `node` | string | yes | Id of an existing image node. |
| `out_path` | string | no | Optional output project path (default: overwrite the input path). |
| `overwrite` | boolean | no |  Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |
| `wrap` | string | no | Optional wrap override: tile (default) or clamp. Values: tile, clamp. |

### `glaze_render_channel_pack`

Render the project's custom packed RGBA map (or override the four channel sources, invert flags and bit depth) to a PNG. Sources are canonical map names (basecolor, height, normal, roughness, metallic, ao, orm) or node:port graph outputs; empty sources use constants (0 in R/G/B, 1 in A).

| Argument | Type | Required | Description |
|---|---|---|---|
| `a` | string | no | Optional alpha channel source override. |
| `b` | string | no | Optional blue channel source override. |
| `bit_depth` | integer | no | Bit depth override: 8 or 16. Values: . |
| `g` | string | no | Optional green channel source override. |
| `invert_a` | boolean | no |  Default: false. |
| `invert_b` | boolean | no |  Default: false. |
| `invert_g` | boolean | no |  Default: false. |
| `invert_r` | boolean | no |  Default: false. |
| `out` | string | yes | Output RGBA PNG path. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `r` | string | no | Optional red channel source override. |
| `size` | integer | no | Square output size in pixels (default: project resolution). |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_set_channel_pack`

Save a custom packed-map channel pack in the project document: up to four sources into R, G, B and A, per-channel invert and 8/16-bit choice. Enabled packs render during evaluation and export through the existing export targets as the `packed` map. Saves and validates the project.

| Argument | Type | Required | Description |
|---|---|---|---|
| `a` | string | no | Alpha source: map name or node:port; empty for constant 1. |
| `b` | string | no | Blue source: map name or node:port; empty for constant. |
| `bit_depth` | integer | no |  Values: . |
| `enabled` | boolean | no |  Default: true. |
| `g` | string | no | Green source: map name or node:port; empty for constant. |
| `invert_a` | boolean | no |  Default: false. |
| `invert_b` | boolean | no |  Default: false. |
| `invert_g` | boolean | no |  Default: false. |
| `invert_r` | boolean | no |  Default: false. |
| `out_path` | string | no | Optional output project path (default: overwrite the input path). |
| `overwrite` | boolean | no |  Default: false. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `r` | string | no | Red source: map name or node:port; empty for constant. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

### `glaze_bake_mesh_uv`

Bake the five standard PBR maps (basecolor, normal, roughness, metalness, ao) into an existing OBJ mesh UV layout by rasterising its UV triangles, with padding, UV island dilation, per-face tangent normals and measured coverage in the report. An optional low-poly cage OBJ adds simple high-to-low projection with a ray offset. FBX is not supported.

| Argument | Type | Required | Description |
|---|---|---|---|
| `cage` | string | no | Optional low-poly cage OBJ path for high-to-low projection. |
| `cage_offset` | number | no |  Default: 0.05. |
| `format` | string | no |  Values: png8, png16, exr-half. |
| `mesh` | string | yes | Wavefront OBJ mesh with UVs that receives the bake. |
| `normal_convention` | string | no |  Values: opengl, directx. |
| `out_dir` | string | yes | Output folder for the five maps and mesh-bake.json. |
| `padding` | integer | no |  Default: 4. |
| `path` | string (.glaze) | yes | Path to a .glaze project file. |
| `size` | integer | no |  Default: 1024. |
| `threads` | integer | no | Optional CPU thread count for parallel graph evaluation inside one job (default: GLAZE_THREADS, then CPU count). |

## Graph editing behaviour

- `glaze_add_node`, `glaze_connect` and `glaze_remove_node` save the project and return `{valid, errors}`. Adds and connects that would make the graph structurally invalid (unknown node type, duplicate id, missing port, type mismatch, cycle, missing required input) are rejected with `isError: true` and the file is not changed.
- `glaze_disconnect` always saves, because removing an input legitimately makes a project incomplete until the input is reconnected; it returns `valid: false` with the missing-input error so the client can repair the graph.
- `glaze_set_param` validates the whole project after the change; an out-of-range value is rejected and the file is left unchanged.
- `glaze_update_project` validates after the change (a new resolution must stay in 64..=4096).
- `glaze_add_layer`, `glaze_remove_layer`, `glaze_reorder_layer` and `glaze_set_layer` edit the layer stack, validate the whole project and save; invalid changes are rejected and the file is left unchanged. Layers require format version 2; older version 1 files load with an empty stack and are upgraded on the next save.

## Groups and plugins (v0.6.0)

- `glaze_create_group` turns selected top-level nodes into a saved group in the `.glaze` v3 document and saves the project; `glaze_expand_group` expands all groups deterministically into a flat graph (`out_path` saves it) or ungroups one group instance when `node` is passed.
- `glaze_list_plugins` reports installed declarative plugins and rejected specs; `glaze_validate_plugin` returns `{valid, errors}` without loading code. Plugins are plain JSON specs in the plugins folder (or `GLAZE_PLUGINS_DIR`); bad specs are reported and skipped, and plugin nodes are expanded to built-in node templates before evaluation.

## Material library (v0.7.0)

- `glaze_scan_library` indexes all built-in presets, every `.glaze` file under `source_dir` recursively and every saved group, writes `index.json` under `library_dir` (default `GLAZE_LIBRARY_DIR` or `.glaze-library`) and never changes source files. Skipped files include a reason.
- `glaze_list_library` lists and searches entries in deterministic order by query, tag, category, preset and group source; it scans automatically when no index exists. `glaze_get_library_entry` returns one entry's metadata and cached thumbnail path.
- `glaze_create_project_from_library` creates a valid `.glaze` project from a preset, project or saved-group entry so an agent can build on a library material. Thumbnails are real base-colour renders cached by the CLI or editor; the MCP tools index entries and report thumbnail status without pretending a thumbnail exists.

## Channels, presets and 3D preview (v1.6.0)

- `glaze_export_channels` exports the resolved channel set (base color, roughness, metallic, height, normal plus ao and orm) as separate PNGs with `channels.json`, or as one `<name>_channels.zip` with `packed=true`. Channel nodes in the graph override the material node per channel; a missing normal is generated from height.
- `glaze_export_preset` writes the one-click Unity, Unreal or glTF preset at 1024, 2048 or 4096: base colour (sRGB), normal (OpenGL for Unity/glTF, DirectX for Unreal) and packed ORM (R=AO, G=roughness, B=metallic) plus `preset.json`. The material name is used for file names (`--name` equivalent: `name`).
- `glaze_bake_texture_set` bakes basecolor, normal, roughness, metalness and ao at 256, 512, 1024 or 2048 px as lossless PNG and half-float tiled OpenEXR (64x64 tile blocks) plus `bake.json` with real byte sizes and measured eval/encode/total ms; presets draft/game/hero/film select the four sizes.
- `glaze_cache` reports the on-disk content-hash image decode cache (folder, entries, bytes, size cap) and clears it on demand; the same cache is controlled by `glaze cache info|clear` and the editor Settings panel.
- `glaze_queue_run` and `glaze_queue_drain` accept `secret` and `auth_token` (constant-time checks), TLS certificate/key/CA paths, worker `retry_attempts`/`retry_base_ms` with exponential backoff and resume after a coordinator restart; workers reconnect to a restarted coordinator and reuse intact ok jobs.
- `glaze_render_3d` rasterises the channel set on a sphere, plane or cube with the wgpu PBR shader (GGX, normal mapping, AO, studio or outdoor environment) and a light direction set by `light_yaw` and `light_pitch`. Displacement uses the height channel with `displacement`, `midlevel` and `density`.
- `glaze_export_mesh` writes a displaced mesh as OBJ + MTL or glTF 2.0 + BIN together with `basecolor.png`, `normal.png` and `orm.png`; mesh, displacement strength, midlevel and density are arguments.
- `glaze_animate` renders a project's keyframed `animation` timeline to a PNG sequence and, through ffmpeg, an H.264 MP4 and a looping GIF. Timeline tracks animate numeric node parameters with linear, ease or hold interpolation; see docs/ANIMATION.md.
- `glaze_library` lists or searches the built-in 26-material library (metals, wood, stone, fabric, terrain, glass, ceramic, organic) and exports editable `.glaze` graphs.
- `glaze_batch` validates or runs a JSON or TOML batch manifest with channel/map selections, per-entry resolution, unity/unreal/gltf presets, folder expansion and parallel workers, and returns the report.

## GPU compute path, layer stack flattening and reusable presets (v1.9.0 and v1.8.0)

- `glaze_eval_device` evaluates a project on `auto`, `cpu` or `gpu` and reports the device that ran, the wgpu adapter details, any fallback reason and the wall time. `glaze_render` accepts the same `device` argument. `auto` uses the GPU path only when a hardware compute adapter exists and the graph uses GPU-supported nodes; otherwise the CPU evaluator runs.
- `glaze_flatten_layers` bakes a layer stack (base material, every layer with its mask, opacity and blend mode, and the nodes that feed them) into one `baked_material` node; the result renders byte-identical maps to the live stack.
- Reusable presets: `glaze_list_reuse_presets`, `glaze_save_reuse_preset`, `glaze_apply_reuse_preset`, `glaze_export_reuse_preset`, `glaze_import_reuse_preset` and `glaze_remove_reuse_preset` store and move `.glazepreset` material and graph presets.

## Recipe variations, seam proof and export presets (v3.5.0)

- `glaze_recipe_variations` generates N deterministic recipe variations by perturbing only parameters declared in the recipe's optional `variations` block (`base_scale`, `scale`, `wear`, `resolution` with min/max or step). Each `variation-NN` folder holds the `.glaze` file, optional rendered maps and `variation.json` with per-file SHA-256; `variations.json` lists every variation's seed, changed parameters, output path and SHA-256. The same seed and count give byte-identical output; `resume=true` skips variations whose files match their recorded hashes.
- `glaze_check_seam` wraps each exported map and compares the last column with the first column and the last row with the first row. It reports per-map and overall mean absolute error, max absolute error and percentage of boundary pixels over the threshold (default 0.06; a map passes when mean absolute error is at or below it) with a pass/fail result.
- Export presets are stored in `.glaze` format v6: `glaze_list_export_presets`, `glaze_save_export_preset`, `glaze_apply_export_preset` and `glaze_remove_export_preset` manage target, format, bit depth, size, map selection and normal convention inside the project. `glaze_apply_export_preset` runs a real export through the saved target. Older v1-v5 files migrate losslessly in memory and get presets when saved as v6.

## Curve validation, graph tidy and collapse (v3.6.0)

- Curve and point-list parameters (`curve`, `points`, `path`, `curve_r`..`curve_a` and Bezier handles `p0`..`p3`) are validated strictly by `glaze_set_param`, `glaze_validate_project` and every save. Unsorted x, duplicate x, fewer than two points and values outside 0..1 are rejected with the failing point index named; x values are never silently reordered. Old projects with valid curves load unchanged.
- `glaze_graph_tidy` places every node by dependency depth with fixed spacing and no overlaps, then saves the project. `glaze_graph_unused` lists nodes outside every path to a material or channel output. `glaze_graph_collapse` wraps selected top-level nodes into one saved group with external links reconnected and inputs exposed.

## Node previews, levels editor and histograms (v3.7.0)

- `glaze_map_histogram` evaluates the project and computes a real pixel histogram for each requested map: bin counts over equal-width 0..1 bins plus min, max, mean and median. Grayscale maps sample their channel, colour maps sample Rec. 709 luma; default is all seven canonical maps with 32 bins. The same numbers appear in `glaze histogram` and the editor preview panel.

## Layer stack flatten and free-form groups (v3.8.0)

- `glaze_flatten_stack` merges the whole layer/blend stack of a material into plain wired nodes: one `layer_blend` node per active layer (layer mode, opacity and mask wired into the blend), `normal_from_height` helpers where a layer material has no explicit normal, and one final `material` node. Unused layer nodes are pruned, groups expand first, the graph is validated strictly and the new node ids, final material id, blend ids and before/after counts are returned. Every map renders byte-identical to the live layer stack at 64 and 512 px. Stacks with no layers or `baked_material` layers are refused without writing. The older `glaze_flatten_layers` still bakes to one `baked_material` node.
- `glaze_edit_group` keeps its rename/expose/unexpose/reorder/dissolve actions; free-form edits inside a group definition (move, connect, disconnect, add, delete nodes) are made with the node/connection tools over the group view in the editor and change every instance at once. The editor Layers panel **Flatten stack** action is one undo step and shows a Primer notice with node counts before and after, or a clear refusal.

## Node profiler (v3.9.0)

- `glaze_profile_graph` runs the real CPU evaluator with a timing collector and reports every node in deterministic order: node id, type, wave, wave size, evaluated or cached, wall time and share of summed node time. The report includes graph total, node total, parallel share, parallel wave count, max parallelism, cache hits and evaluated count, SHA-256 hashes of the rendered map samples, and hotspot nodes by time with a plain suggestion line built from measured times and graph connections. `size`, `map` and `top` work the same as `glaze profile`. Profiling never changes a rendered byte; tests compare map hashes with and without profiling.

## Limits

- Paths only: there is no tool that returns an image inline; render tools write PNG files and return their paths.
- No undo history is kept by the MCP server; the client owns rollback.
- Rendering is CPU evaluation by default, an optional wgpu compute path for the per-pixel node set, and wgpu for the lit preview. On a machine without a Vulkan/Metal/DX12 adapter, map export and tile checks still work on the CPU path; `glaze_preview` and export with previews report `E_RENDER`.
- A single server process handles one request at a time in arrival order.
- Node reference for tool responses: see `docs/NODES.md` (generated from the same registry).

<!-- Generated with `glaze mcp-docs` (123 node types, 104 tools). -->
