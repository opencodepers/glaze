# Custom design recipes (`glaze-recipe` v1)

Glaze v3.5.0 makes design recipes declarative, savable from a graph, perturbable as deterministic variations and portable as packs. The 12 built-in prompt recipes can be exported as loadable JSON specs, and you can add your own specs in a `recipes/` folder. Custom recipes rank with the built-ins and are marked **user-supplied** in the CLI, MCP server and editor recipe browser.

A recipe spec is plain JSON with real built-in node types and parameter bindings. It is strictly validated, offline and deterministic. It is not code and not a language model.

## Folder and lookup order

The active recipe folder is resolved in this order:

1. `GLAZE_RECIPES_DIR` environment variable;
2. `./recipes` when that folder exists;
3. `<crate>/../../recipes` as a source-tree fallback;
4. `recipes`.

Every `*.json` file in the active folder is loaded. A bad file is reported with its file name and reason, then skipped. It never crashes the engine or hides valid recipes.

Two example recipes ship in `recipes/`:

- `recipes/moss.json` — material keywords `moss`, `lichen`, `mossy` with wet, heavy-wear slots;
- `recipes/terracotta.json` — material keywords `terracotta`, `clay tile`, `earthenware` with worn and painted slots.

## Spec shape

```json
{
  "format": "glaze-recipe",
  "version": 1,
  "id": "moss",
  "name": "Moss",
  "summary": "Damp green moss with soft clumps and worn edges.",
  "base_scale": 6.0,
  "description": "Optional longer description saved from the editor or CLI.",
  "example": "wet moss",
  "params": { "base_scale": 6.0, "seed": 1, "scale": 1.0, "wear": 0.25, "resolution": 1024 },
  "variations": {
    "base_scale": { "min": 0.5, "max": 2.0, "step": 0.5 },
    "scale": { "min": 0.8, "max": 1.2, "step": 0.2 },
    "wear": { "min": 0.1, "max": 0.6 },
    "resolution": { "min": 384, "max": 512, "step": 128 }
  },
  "keywords": {
    "material": ["moss", "mossy", "lichen"],
    "finish": { "wet": "wet", "dry": "fabric" },
    "scale": { "fine": 0.5, "coarse": 2.0 },
    "wear": { "light": 0.5, "heavy": 1.5 }
  },
  "template": {
    "nodes": [
      { "id": "noise", "type": "fbm", "params": { "scale": "${scale}", "seed": "${seed}" } },
      { "id": "material", "type": "material", "params": {} }
    ],
    "connections": [
      { "from": "noise", "from_port": "out", "to": "material", "to_port": "base_color" }
    ],
    "layers": []
  }
}
```

Top-level fields, node fields and connection fields are all strict: unknown fields are rejected.

### Top-level fields

| Field | Required | Meaning |
|---|---|---|
| `format` | yes | Must be `glaze-recipe`. |
| `version` | yes | Must be `1`. |
| `id` | yes | Lowercase slug. Must not shadow a built-in recipe id (`iron`, `brass`, `copper`, `slate`, `stone`, `brick`, `wood`, `fabric`, `concrete`, `marble`, `leather`, `asphalt`). Cannot contain path separators. |
| `name` | yes | Display name shown in the catalog and recipe browser. |
| `summary` | no | One-line description. |
| `description` | no | Longer description, for example the graph provenance saved by Save as recipe. |
| `base_scale` | no | Base texture scale, `0.5..=32` (default `6.0`). |
| `params` | no | Optional params block for exact graph round trips: `base_scale`, `seed`, `scale`, `wear`, `resolution` (defaults `6.0`, `1`, `1.0`, `0.25`, `1024`). |
| `variations` | no | Optional block declaring which parameters recipe variations may perturb (`base_scale`, `scale`, `wear`, `resolution`), each with `min`/`max` or `step`. Omitted means seed-only variations; old recipes load unchanged. |
| `example` | no | Example prompt used by the editor recipe browser. |
| `keywords` | yes | Keyword slots (below). |
| `template` | yes | Real node graph template (below). |

### Keywords

- `material` — list of material nouns/phrases. At least one is required. Matching is case-insensitive and uses the earliest start, then the longest phrase. A custom recipe and a built-in recipe with the same exact phrase: the built-in wins.
- `finish` — map of prompt word to one of `rusty`, `wet`, `worn`, `polished`, `painted`, `fabric`.
- `scale` — map of prompt word to a multiplier in `0.25..=4`.
- `wear` — map of prompt word to an intensity in `0.25..=2`.

### Template graph

`nodes` use real built-in node types. `params` holds real parameter names and values. `connections` use real port names. Templates are built with the same strict project validator as `.glaze` files.

Node parameter values may be literals or binding strings:

| Binding | Value |
|---|---|
| `${seed}`, `${seed+N}` | Variant master seed, optionally offset. |
| `${scale}`, `${scale*N}` | Base scale multiplied by parsed scale (or by `N`). |
| `${wear}`, `${wear*N}` | Parsed wear intensity (or multiplied by `N`). |
| `${resolution}`, `${resolution+N}` | Variant resolution, optionally offset. |

Only numeric parameters accept bindings. Integer parameters are rounded and range-checked against the node's real parameter specification.

### Validation rules

A spec is rejected with a specific reason when it has:

- an unknown field at any level, a wrong `format`, or `version != 1`;
- an invalid or built-in-shadowing `id`;
- an empty material keyword list, unknown finish word, or out-of-range scale/wear/base scale;
- an unknown node type, unknown node id in a connection, unknown port, unknown parameter, duplicate node id or duplicate input connection;
- a missing parameter binding, a binding on a non-numeric parameter, or a bound value outside the node's real range;
- a cycle in the template graph;
- zero terminal nodes, a terminal node other than a `material` node, more than one `material` node when `template.layers` is empty, no unreferenced base material when layers exist, or a layer that references a missing material, invalid mode, out-of-range opacity, invalid mask node or reused layer id;
- a `variations` range with no `min`, `max` or `step`, a non-finite or non-positive step, `min > max`, a single-value range, or bounds outside the parameter's allowed range;
- more than 512 template nodes or 2048 links;
- any error from the strict project validator after the template is built.

Unreferenced helper nodes are allowed in saved graphs. The design engine keeps pre-finish value nodes, and a saved graph must rebuild exactly.

## CLI

```sh
glaze recipes list [--json]
glaze recipes validate <path>
glaze recipes install <path>
glaze recipes remove <id>
glaze recipes export <id> --out DIR
glaze recipes vary FILE --count N --seed S --out DIR [--render] [--resume] [--json]
```

- `list` shows built-in and user-supplied recipes, skipped files with reasons, and `[user-supplied]` badges in text mode. `--json` returns the same catalog shape as MCP `glaze_list_design_recipes`.
- `validate <path>` checks one spec and exits non-zero with the reason when invalid.
- `install <path>` validates a spec, then copies it to `<active recipes folder>/<id>.json`.
- `remove <id>` deletes a user-supplied recipe. Built-ins cannot be removed.
- `export <id> --out DIR` writes a valid `glaze-recipe` v1 spec. A built-in exports as `<id>-template.json` so it never shadows the built-in when installed.
- `vary FILE --count N --seed S --out DIR [--render] [--resume] [--json]` generates N deterministic variations of a recipe file, built-in id or installed recipe id and writes `variation-NN/` folders plus `variations.json`. `--resume` skips variations whose output exists and matches its recorded SHA-256 hashes.

## MCP

- `glaze_list_design_recipes` returns the catalog: 12 built-ins plus user-supplied recipes, counts, skipped files with reasons, finishes, noise families and the engine note.
- `glaze_validate_design_recipe` takes `{ "path": "..." }` and returns a structured valid/invalid result.
- `glaze_install_design_recipe` takes `{ "path": "...", "dir"?: "..." }`, validates, installs, and returns the installed path and id.
- `glaze_recipe_variations` takes `{ "file": "...", "count": N, "seed"?: S, "out_dir": "...", "render"?: bool, "resume"?: bool }` and returns the variations report with per-variation seed, changed parameters, output path, file list and SHA-256.

## Editor

The Design panel **Recipes** tab shows all recipes with a search box (name, id, summary or material keyword), built-in and **user-supplied** badges, skipped-file warnings, and a **Use prompt** button that places the example prompt in the Generate tab and builds the recipe. A **Variations** section below the list has count and seed fields, a **Run** button, a compare grid of up to four 512 px previews, and **Save variation to library**, with empty, working, error and done states.

## Limits

- Recipes are declarative templates of built-in nodes. Plugins and scripts are not allowed in recipe specs.
- There is no network lookup and no API key.
- Unknown prompts still fall back to a stated closest built-in recipe; they never produce a blank graph.

## Save as recipe (v3.4.0)

The editor Design panel **Generate** tab has a **Save as recipe** card. Enter a name and optional comma-separated keywords, then choose **Save as recipe**. Glaze validates the current editor graph strictly, then writes `<id>.json` into the active recipes folder. The saved spec keeps:

- `name`, `description` (the graph description), `summary`, `keywords.material` and `example`;
- `params` with the project seed and resolution plus default scale/wear values;
- `template.nodes` (every node id, type and literal parameter value), `template.connections` (every link) and `template.layers` (every layer with material, mode, opacity, muted, solo and mask).

The same operation is available on the CLI:

```sh
glaze recipes save graph.glaze --name "Rusty Heritage Plate" --id rusty-heritage-plate \
  --keywords heritageplate,iron --summary "Saved layered iron" --dir recipes --json
```

The CLI uses the project name when `--name` is omitted. An explicit empty name, an empty graph, a duplicate or shadowing id or any graph validation error is refused with a plain message and nothing is written.

Round trip: install the saved recipe, then build it from the installed file (`build_recipe_round_trip` uses the saved `params` block). The rebuilt graph has the same nodes, node types, parameter values, links, layers, seed and resolution as the source graph, and exported map files are byte-identical. Tests in `crates/glaze-core/tests/v340_features.rs` compare a simple graph and a three-material layered graph field by field and render by render.

## Recipe packs (v3.4.0)

A recipe pack is one deterministic stored-only zip. It contains `pack.json` plus `recipes/<id>.json` for every recipe. `pack.json` is strict:

```json
{
  "format": "glaze-recipe-pack",
  "version": 1,
  "name": "Studio Set",
  "description": "Recipe pack with 2 recipe(s).",
  "recipes": [
    { "file": "recipes/moss.json", "id": "moss", "name": "Moss" }
  ]
}
```

CLI:

```sh
glaze recipes pack recipes/moss.json recipes/terracotta.json --out studio-pack.zip --name "Studio Set" [--json]
glaze recipes unpack studio-pack.zip [--dir recipes] [--json]
```

MCP:

- `glaze_export_recipe_pack` takes `{ "files": ["..."], "out": "PACK.zip", "name"?: "..." }`.
- `glaze_install_recipe_pack` takes `{ "path": "PACK.zip", "dir"?: "..." }`.

Export validates every input recipe first, sorts entries by id/file for deterministic bytes, and rejects an invalid recipe, duplicate id or built-in shadowing with the failing file named in `invalid recipe pack entry "<entry>": <reason>`. Unpack/install checks the manifest and every listed recipe before writing anything. A bad manifest names `pack.json`; a missing, unlisted, duplicate, unsafe or invalid entry names that zip entry. Nothing is written when any check fails.

## Recipe variations (v3.5.0)

A recipe can declare an optional `variations` block. Only the parameters declared in that block are perturbed by `glaze recipes vary`; every other parameter stays at its base value. Old recipes without the block load and validate unchanged, and a variation run still varies the seed for every built-in or saved recipe.

```json
"variations": {
  "base_scale": { "min": 4.0, "max": 6.0, "step": 0.5 },
  "scale": { "min": 0.8, "max": 1.2, "step": 0.2 },
  "wear": { "min": 0.1, "max": 0.6 },
  "resolution": { "min": 384, "max": 512, "step": 128 }
}
```

- Each range needs at least one of `min`, `max` or `step`. When only `step` is set, the range is one step below and above the base value. A step must be finite and positive. Bounds must be finite, ordered with `min < max` and inside the parameter's real range: `base_scale` 0.5..=32, `scale` 0.25..=4, `wear` 0.02..=2, `resolution` 64..=4096.
- Unknown fields or parameter names are rejected strictly. Sampled values snap to a step lattice around the base value when `step` is present. Integer bindings still require whole values after scaling; choose a step that keeps bound integer parameters whole.
- Variation 1 uses the base seed (reduced into 0..=1,000,000). Each later variation adds the fixed odd stride `0x9E3779B97F4A7C15` and wraps into 0..=1,000,000, which is accepted by every built-in noise node. Parameter samples use a deterministic FNV-1a/64-bit mix of the seed, index and parameter name.
- Output layout: `OUT/variation-01/<slug>.glaze`, optional render maps, `preview_tiled.png` and `manifest.json` when `--render` is used, and `variation.json` with the variation seed, changed parameters, the hashed file list and a combined SHA-256. `variation.json` stores relative paths. `OUT/variations.json` is the complete report.
- The same seed and count give byte-identical files in every `variation-NN` folder. Different seeds change the variation seeds, and changed parameters come only from the declared block (plus `seed` when it differs from the recipe base seed).
- `--resume` reads each `variation.json`, checks every listed file SHA-256 and the combined hash, and skips a variation only when all match. A missing or edited file regenerates that variation and leaves the other resumed variations untouched.
- Shipped recipes `moss` and `terracotta` declare a resolution variation (384, 512 at step 128). Exported built-in templates declare the same resource variation. Saved recipes from v3.4.0 keep working without a `variations` block.
- Editor: Design panel **Recipes** tab > **Variations** has count (1..=8 in the panel, up to 64 in CLI/MCP), seed, Run, a 512 px preview grid for up to four variations, and **Save variation to library**. `--design-state variations-empty|variations-working|variations-error|variations-done|variations-saved` covers all states.
