# Custom design recipes (`glaze-recipe` v1)

Glaze v3.3.0 makes design recipes declarative. The 12 built-in prompt recipes can be exported as loadable JSON specs, and you can add your own specs in a `recipes/` folder. Custom recipes rank with the built-ins and are marked **user-supplied** in the CLI, MCP server and editor recipe browser.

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
  "example": "wet moss",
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
    ]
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
| `base_scale` | no | Base texture scale, `0.5..=32` (default `6.0`). |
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
- a dangling or unreachable non-terminal node;
- zero terminal nodes, more than one terminal node, or a terminal node other than a `material` node;
- any error from the strict project validator after the template is built.

## CLI

```sh
glaze recipes list [--json]
glaze recipes validate <path>
glaze recipes install <path>
glaze recipes remove <id>
glaze recipes export <id> --out DIR
```

- `list` shows built-in and user-supplied recipes, skipped files with reasons, and `[user-supplied]` badges in text mode. `--json` returns the same catalog shape as MCP `glaze_list_design_recipes`.
- `validate <path>` checks one spec and exits non-zero with the reason when invalid.
- `install <path>` validates a spec, then copies it to `<active recipes folder>/<id>.json`.
- `remove <id>` deletes a user-supplied recipe. Built-ins cannot be removed.
- `export <id> --out DIR` writes a valid `glaze-recipe` v1 spec. A built-in exports as `<id>-template.json` so it never shadows the built-in when installed.

## MCP

- `glaze_list_design_recipes` returns the catalog: 12 built-ins plus user-supplied recipes, counts, skipped files with reasons, finishes, noise families and the engine note.
- `glaze_validate_design_recipe` takes `{ "path": "..." }` and returns a structured valid/invalid result.
- `glaze_install_design_recipe` takes `{ "path": "...", "dir"?: "..." }`, validates, installs, and returns the installed path and id.

## Editor

The Design panel **Recipes** tab shows all recipes with a search box (name, id, summary or material keyword), built-in and **user-supplied** badges, skipped-file warnings, and a **Use prompt** button that places the example prompt in the Generate tab and builds the recipe.

## Limits

- Recipes are declarative templates of built-in nodes. Plugins and scripts are not allowed in recipe specs.
- There is no network lookup and no API key.
- Unknown prompts still fall back to a stated closest built-in recipe; they never produce a blank graph.
