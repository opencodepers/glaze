# Prompt to graph

Glaze v3.4.0 turns a material name or short description into a valid, editable node graph plus variants, including three- and four-material masked blends. **This is a local recipe engine, not a language model.** It makes no network call, needs no API key, and gives the same result for the same prompt, seed and variant count on every run.

The engine lives in `crates/glaze-core/src/design.rs` and is wired into the CLI, the MCP server and the editor Design panel.

## Quick start

```sh
# Build three variants and save the editable .glaze graphs + manifest
glaze design "rusty iron plate" --out out/rusty_iron

# Choose the seed and variant count, and render every variant on CPU
glaze design "wet slate roof" --variants 4 --seed 42 --out out/slate --render --size 1024

# Machine-readable result
glaze design "worn brass" --json

# An unknown prompt still builds a valid graph and states the closest recipe
glaze design "blorptastic surface"
```

The default output folder is `out/design/<prompt-slug>`. A run writes:

- `variant-1.glaze`, `variant-2.glaze`, ... complete valid editable projects (format v5);
- `design.json` with the parsed prompt, matched recipe, fallback note when present, variant metadata, file names and optional render records;
- with `--render`, one folder per variant (`variant-1/`, ...) containing `basecolor.png`, `height.png`, `normal.png`, `roughness.png`, `metallic.png`, `ao.png`, `orm.png`, `preview_tiled.png` and `manifest.json` rendered on CPU.

`--size` sets the square render size for `--render` (default: project resolution, 1024). Generated projects are valid `.glaze` files and open in the editor and CLI like any other material.

## What the parser understands

The parser is deterministic and keyword based. It handles:

- **Material nouns and synonyms**: 12 built-in recipes (below).
- **Finish adjectives**: `rusty` (also `rusted`, `rust`, `corroded`, `corrosion`, `oxidised`, `oxidized`), `wet` (`damp`, `soaked`, `rainy`, `rained`, `moist`), `worn` (`weathered`, `aged`, `old`, `battered`, `scratched`, `scuffed`, `chipped`, `eroded`, `distressed`), `polished` (`glossy`, `shiny`, `burnished`, `lacquered`, `smooth`), `painted` (`paint`, `enamel`, `coated`, `varnished`), and `fabric` (`woven`, `weave`, `knitted`, `textile`).
- **Scale words**: `fine`, `small`, `tiny`, `micro`, `detailed` increase pattern scale; `large`, `big`, `macro`, `coarse`, `chunky`, `huge`, `giant` decrease it; `medium`, `normal`, `standard` keep it at 1.0.
- **Wear words**: `light`, `lightly`, `slight`, `slightly`, `subtle`, `mild`, `mildly` lower wear; `heavy`, `heavily`, `severe`, `severely`, `extreme`, `badly`, `very` raise it. Finish words also set a base wear level (`rusty` 0.70, `worn` 0.62, `painted` 0.32, `wet` 0.22, `fabric` 0.18, `polished` 0.05; 0.25 with no finish).

Words that are not recognised are recorded in `ignored_terms`; they never stop generation.

## Built-in recipe library

Each recipe defines a real node graph: a primary generator (fbm, turbulence or voronoi), a detail generator, a height blend, a colour ramp palette, roughness levels, a metallic source, finish modifiers, a wear grime layer, ambient occlusion and a `material` output. Finish modifiers add real nodes for rust masks/colour, wet darkening and sheen, wear scuffs and erosion, polish, paint chips, or woven warp/weft/twill waves.

| Recipe id | Name | Example prompt | Main noun keywords |
|---|---|---|---|
| `iron` | Iron & Steel | `rusty iron plate` | iron, steel, metal, plate, sheet, alloy, ferrous, stainless, cast iron, steel plate, metal plate |
| `brass` | Brass | `worn brass` | brass, bronze, gold, golden |
| `copper` | Copper | `polished copper` | copper, patina, verdigris |
| `slate` | Slate | `wet slate roof` | slate, roof, shingle, shingles, cladding |
| `stone` | Stone | `worn stone` | stone, rock, granite, sandstone, cobble, cobblestone, flagstone, pavement, pebble, mineral |
| `brick` | Brick | `weathered brick wall` | brick, bricks, masonry, wall, terracotta |
| `wood` | Wood | `painted wood` | wood, timber, plank, planks, oak, log, lumber, floor, floorboards |
| `fabric` | Fabric | `worn fabric` | fabric, cloth, textile, woven, weave, canvas, burlap, velvet, cotton, linen, denim |
| `concrete` | Concrete | `worn concrete` | concrete, cement, plaster, stucco, mortar |
| `marble` | Marble | `polished marble` | marble, vein, veined, quartz |
| `leather` | Leather | `worn leather` | leather, hide, suede |
| `asphalt` | Asphalt | `wet asphalt` | asphalt, tarmac, road, bitumen |

"Unknown prompt" handling is explicit. When no noun keyword matches, the engine picks the closest recipe (finish hints first, then character-bigram similarity), sets `"matched": false`, fills `parsed.fallback` with a note that names the closest recipe, records it in the generated project description, shows a warning notice in the editor and still writes a complete valid graph. It never writes an empty graph.

## Variants

Every prompt produces one or more variants (`--variants 1..8`, default 3). Variants differ in three ways:

1. **Seed**: variant `i` uses `base seed + i * 1009`, and node seeds are derived from it.
2. **Noise family**: variants cycle through `fbm`, `turbulence` and `voronoi` as the primary height generator; the detail generator uses a different family.
3. **Wear amount**: variants spread around the parsed base wear by +/-0.12, clamped to 0.02–1.0, and wear drives grime coverage, roughness, height erosion and finish mask thresholds.

All variants are validated strictly before they are returned. Rendering is deterministic: the same prompt, seed and size produce byte-identical `.glaze` files and PNG maps on two independent runs. `benchmarks/v320.json` records SHA-256 hashes and equality results for 1024 px and 2048 px rerenders.

## CLI reference

```text
glaze design <PROMPT> [--variants N] [--seed N] [--out DIR] [--render] [--size N] [--json]
```

- `<PROMPT>` is required and must contain at least one word.
- `--variants` accepts 1–8 (default 3).
- `--seed` is a non-negative integer (default 1).
- `--out` picks the output folder (default `out/design/<prompt-slug>`).
- `--render` renders each variant map set on CPU at `--size` (64–4096, default project resolution 1024).
- `--json` prints the same manifest written to `design.json`.

Exit codes are non-zero for an empty prompt, an invalid variant count, an invalid size or a write failure. See [CLI.md](CLI.md).

## MCP tools

- `glaze_design` accepts `prompt` (required), `variants`, `seed`, `out`, `render` and `size`, and returns the design manifest. It writes the same files as the CLI.
- `glaze_list_design_recipes` lists the 12 recipes, their keywords, examples, the finish words, the noise families and the engine note.

See [MCP.md](MCP.md).

## Editor Design panel

Open the **Design** tab in the editor toolbar, or start with `glaze-app --view design` (optionally `--design-prompt "<prompt>"`).

- **Prompt box** with **Generate** (also Enter in the prompt box or Ctrl+Enter), **Seed**, **Variants** selector (1–8) and quick example prompts.
- **States**: empty (guidance and accepted nouns/finishes), loading (worker building graphs and rendering 160 px thumbnails), error (for example an empty prompt or invalid seed), done (recipe badges, parsed finish/scale/wear, variant cards, actions) and fallback (warning notice naming the closest recipe).
- **Variant cards**: real base-colour thumbnails rendered on CPU, variant number, noise family, seed, wear and node/link counts. Click a card or its variant label, or use **Previous variant** / **Next variant**. All controls are standard Primer/egui widgets and reachable with Tab and Enter.
- **Insert as new project** uses the selected variant as a new unsaved project; **Replace current graph** swaps the graph while keeping the current project name and file path. Both are one undo step: Ctrl+Z restores the previous project or graph.
- Primer light and dark tokens and Octicons only; no typed glyphs or emoji.
- The panel states clearly that this is a local recipe engine, not a language model.

## Honest limits

- This is a deterministic keyword recipe engine, not natural-language understanding. Synonyms outside the keyword lists are ignored, and multi-clause descriptions are not interpreted beyond matching nouns, finishes, scale and wear words.
- It maps to the 12 built-in recipes. New recipes are code changes in `crates/glaze-core/src/design.rs`, not learned behaviour.
- Generated graphs use real nodes from the built-in library and are fully editable, but they are a starting point; edit nodes, parameters and layers as usual.
- The editor thumbnails are 160 px base-colour swatches, not lit 3D previews. The full graph renders maps, normals, AO and lit previews through the normal Glaze pipeline.
- No network, API key, telemetry or generative model is involved. Everything runs locally and deterministically.

## v3.3.0: custom recipes, blends and batch design

### Custom recipes

The 12 built-in recipes can be exported as loadable `glaze-recipe` v1 JSON specs. Put custom specs in `recipes/` (or set `GLAZE_RECIPES_DIR`). Custom recipes rank with the built-ins, are marked user-supplied, and bad specs are reported with a reason and skipped, never a crash. See [RECIPES.md](RECIPES.md) for the full format, validation rules and CLI/MCP commands.

Two example recipes ship in `recipes/`: `moss.json` and `terracotta.json`.

### Two-material blends from one prompt

When a prompt names two materials connected by a blend word (`with`, `and`, `plus`, `over`, `onto`, `blend`, `mixed`, or a literal ` + `), Glaze builds a layered material stack instead of a single graph:

- `rusty iron with brass rivets` builds iron as the base plus brass as a layer;
- `wet slate with moss` builds slate plus the user-supplied moss recipe;
- `worn leather with painted trim` builds leather plus wood (the built-in recipe whose keywords include `trim`).

The layer uses the existing layer system: the layer recipe's graph is added with prefixed ids (`layer_*`), its material is `layer_material`, and a real blend mask is built from a `levels` node (`blend_mask`) driven by a noise field (`blend_mask_noise`). The layer is applied with the `blend_<layer>` layer entry and opacity `0.88`. The result is deterministic, strictly validated and byte-identical on rerun.

The parsed prompt reports `blend` with base and layer recipe ids/names, the layer keyword and whether the layer is user-supplied. If a blend is requested but no second material recipe matches, the engine says so plainly in `blend_note` (`Cannot blend "...": no second material recipe matched. Using the closest single recipe ...`) and falls back to the closest single recipe. Nothing crashes and no blank graph is produced.

```sh
glaze design "rusty iron with brass rivets" --out out/iron_brass --render --size 1024 --json
glaze design "wet slate with moss" --json
```

### Batch design

```sh
glaze design --file prompts.txt --out DIR [--variants N] [--render] [--size N] [--json]
```

`prompts.txt` holds one prompt per line; blank lines and `#` comments are skipped. The batch writes:

- `pNN-<slug>/variant-N.glaze` and `pNN-<slug>/design.json` for every prompt;
- with `--render`, `pNN-<slug>/variant-N/` map sets on CPU;
- `DIR/design-report.json` with one entry per prompt: `status` (`done`, `fallback` or `failed`), chosen recipe, `fallback` flag, blend details, `user_supplied`, variant metadata, per-prompt `wall_seconds`, and SHA-256 hashes of every produced project and manifest.

Every project is validated strictly. Reruns with the same prompts, seed and options produce byte-identical project files, manifests and renders. `design-report.json` carries measured wall times, so its timing fields differ between runs.

### Editor Design panel tabs

The Design panel has four keyboard-reachable tabs (all controls use Primer tokens, Octicon icons, light and dark themes, and fit 1440x900 and 1280x800):

- **Generate** — the v3.2 prompt box, variants, thumbnails, Insert/Replace, plus star rating and **Save variant to library** (project, thumbnail and optional 0–5 star rating written into the material library).
- **Compare** — up to three variants side by side as 1024 px lit previews rendered on CPU, with variant metadata and per-variant save.
- **Queue** — multi-prompt queue, one prompt per line. Each row shows `queued`, `working`, `done`, `fallback` or `failed`; the working row can be stopped with **Stop**; every finished row has an **Open** button that imports it as a new unsaved project (one undo step).
- **Recipes** — searchable recipe browser with built-in and **user-supplied** badges, skipped-file warnings and **Use prompt**.

The CLI smoke automation exposes `--design-state browser|compare|queue|saved` for screenshot capture and tests.

## N-way blends (v3.4.0)

Blend prompts accept two, three or four materials in one masked layer stack. The parser finds material keywords in the prompt in order, uses the first as the base material and every later material as one layer. Generic words such as `with`, `and`, `plus`, `blend` and a bare `trim` that qualifies the preceding material do not add a material.

Examples:

| Prompt | Base | Layers | Layer count |
|---|---|---|---|
| `rusty iron with brass rivets` | iron | brass | 1 |
| `rusty iron with brass rivets and worn leather` | iron | brass, leather | 2 |
| `wet slate, moss and copper trim` | slate | moss, copper | 2 |
| `rusty iron with brass rivets, wet slate and copper trim` | iron | brass, slate, copper | 3 |

Each material is built as a real node graph. Layer nodes are prefixed `layer_` for the first layer, `layer2_` for the second, `layer3_` for the third, and so on; each layer gets its own material node (`layer_material`, `layer2_material`, ...). Every layer has a real per-pixel grayscale mask: a noise field (`blend_mask_noise`, `blend_mask_noise_2`, ...) wired through a `levels` node (`blend_mask`, `blend_mask_2`, ...) into the layer's mask port. Layer ids are unique (`blend_<recipe-id>`, then `blend_<recipe-id>_2` if a recipe repeats), modes are `normal` and default weights are 0.88, 0.81 and 0.74 in stack order.

`ParsedPrompt.blend` still carries the legacy `base_*` and `layer_*` fields for the first two materials, plus `material_count` and `layers: [{ recipe_id, recipe_name, keyword, user_supplied }]` in stack order. Batch entries and `glaze design --json` include the full blend object. Same prompt, seed and count give byte-identical `.glaze` projects, manifests and rendered PNG maps on rerun; tests compare every file byte for byte.

Unblendable prompts fall back with a plain reason in `blend_note`, for example: `Cannot blend "rusty iron with blorptastic rivets": no second material recipe matched. Using the closest single recipe Iron & Steel (iron).` The fallback graph has no layers and is still valid.

The editor **Blend** tab edits the same layer stack: one row per material with a mask picker, weight slider and blend mode combo; see `docs/USER_GUIDE.md` and `docs/RECIPES.md`.
