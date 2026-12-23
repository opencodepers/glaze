# Glaze plugins

Glaze v0.6.0 adds **declarative plugins**: plain JSON spec files that define new node types by composing the built-in node set. A plugin is data, not code. Glaze never loads a shared library, executes a script, or runs arbitrary code from a plugin file. Any plugin node can be evaluated by expanding it into its declared built-in template before the existing CPU evaluator runs.

> **Limit:** the format is deliberately declarative. There are no native dynamic-library plugins, no WebAssembly or script runtime, and no plugin callbacks. See [Limitations](#limitations).

## Where plugins live

Plugins are `*.json` files in a plugins folder. By default that is `plugins/` relative to the working directory; set `GLAZE_PLUGINS_DIR` to use another folder. Files are read in sorted filename order. Glaze ships one example plugin, [`plugins/plugin_checker_tile.json`](../plugins/plugin_checker_tile.json), which defines the `plugin_checker_tile` node.

The installed folder is reloaded when a command or the editor starts, and on demand in the editor's **Plugins** panel (**Reload**) or with the CLI commands below. A bad spec file is reported in the plugin issues list and skipped; the rest of the installed plugins, the editor, and normal project evaluation continue to work.

## Quick start

```bash
# List installed plugins, their nodes, and any validation issues
glaze plugins list

# Validate one spec without installing it (non-zero exit on any error)
glaze plugins validate plugins/plugin_checker_tile.json

# Copy a validated spec into the plugins folder
glaze plugins install path/to/my_plugin.json

# Remove an installed plugin by plugin id
glaze plugins remove cudic_checker_tile

# Write the bundled example spec into a directory
glaze plugins example --out my_plugins
```

`glaze nodes` lists plugin nodes in their declared category and marks them as plugin-supplied (`[plugin]` in the full listing, `plugin: true` in `--json`). The generated Markdown node reference covers the 74 built-in nodes; installed plugin nodes are documented in this file and in the plugin-supplied nodes section of [NODES.md](NODES.md). In the editor, use the **Plugins** panel to see installed plugins, validation errors, and to reload the folder.

## Spec schema (version 1)

A spec is one UTF-8 JSON object. Every field below is strict: **unknown fields at any level are rejected**. Missing optional fields take their defaults. All ids and port/parameter names are limited to letters, digits, `_` and `-`, must start with a letter or `_`, and are at most 64 characters. (Plugin ids use the same rule; dots are not accepted in plugin ids.)

### Top-level object

| Field | Type | Required | Notes |
|---|---|---|---|
| `format` | string | yes | Must be exactly `"glaze-plugin"`. |
| `version` | integer | yes | Must be `1`. Other versions are rejected with an "unsupported plugin version" error. |
| `id` | string | yes | Unique plugin id. The same id cannot be installed twice. |
| `name` | string | no | Display name; falls back to `id` when empty. |
| `description` | string | no | Free-text description shown in listings. |
| `nodes` | array | yes | One or more node definitions. Must not be empty. |

### Node object

| Field | Type | Required | Notes |
|---|---|---|---|
| `id` | string | yes | Node type id used in `.glaze` files. Must be unique, must not be `group`, and **must not shadow a built-in node id**. |
| `display_name` | string | yes | Human-readable name; must not be empty. |
| `category` | string | yes | One of `generator`, `mask`, `filter`, `adjustment`, `operation`, `color`, `post`, `pbr`. |
| `description` | string | yes | Must not be empty. |
| `inputs` | array | no | Input ports exposed by the plugin node. Default empty. |
| `params` | array | no | Typed parameters. Default empty. |
| `graph` | object | yes | Built-in template graph that implements the node. |

### Input port object

| Field | Type | Required | Notes |
|---|---|---|---|
| `name` | string | yes | Port name, unique within the node. |
| `type` | string | yes | `gray` or `color`. |
| `optional` | boolean | no | Default `false`. Optional plugin inputs may stay unconnected. |
| `doc` | string | no | Optional description. |

Every declared input must have exactly one binding in `graph.inputs`. An optional plugin input may only bind to an optional template input; a required plugin input may bind to a required or optional template input. A `color` plugin input cannot bind to a `gray` template input.

### Parameter object

| Field | Type | Required | Notes |
|---|---|---|---|
| `name` | string | yes | Parameter name, unique within the node. |
| `type` | string | yes | `float`, `int`, `bool` or `enum`. |
| `min`, `max` | number | for `float`/`int` | Required, finite, `min <= max`; `int` bounds must be integers. |
| `default` | value | yes | Must match the type and lie in range (or be one of the variants for `enum`). |
| `variants` | array of strings | for `enum` | Required, non-empty; `default` must be one of them. |
| `doc` | string | no | Optional description. |

Values are range-checked when a project is validated and when the plugin node is expanded. Unknown node parameters in a `.glaze` project are validation errors.

### Template graph object

| Field | Type | Required | Notes |
|---|---|---|---|
| `nodes` | array | yes | Built-in nodes only; must not be empty. Each has `id` (unique in the template), `type` (a built-in node id), optional `name`, optional `position` `[x,y]`, and optional `params`. |
| `connections` | array | no | Template internal connections: `{from_node, from_port, to_node, to_port}`. |
| `inputs` | array | no | Bindings `{input, node, port}` from a plugin input to a template node input. |
| `outputs` | array | yes | One or more `{name, node, port}` entries publishing a template output as a plugin output. Names must be unique. Must not be empty. |

Rules for the template:

- Template node types must be **built-in** node ids. Plugins cannot compose other plugin nodes or groups.
- Terminal/output nodes are not allowed in a template: `material`, every `pbr_*` output marker, and `map_splitter` are rejected. A plugin node produces images that can feed a project's material node, just like a built-in generator or filter.
- Connections must reference existing template nodes and ports and must respect gray/color port typing: a `color` output cannot feed a `gray` input. Template graphs must be acyclic.
- Every required template input must be connected internally or bound to a plugin input. An input cannot have both an internal connection and a binding.
- Plugin output ports take their type from the template source port. A plugin output name is what project connections use.
- Template parameter values are literals checked against the built-in node's parameter spec. Numeric parameters (`float` or `int` built-in params) may instead be an expression object `{"expr":"..."}`; expressions are not allowed on other parameter kinds.

## Worked example

This is the bundled example, [`plugins/plugin_checker_tile.json`](../plugins/plugin_checker_tile.json). It defines one generator node, `plugin_checker_tile`, with four typed parameters and no inputs. Its template is one built-in `tiles` node; `cells` drives both `rows` and `cols` through expressions, and the other three parameters drive `gap`, `bevel` and `variation`. The two exposed outputs `height` and `mask` both currently read `tiles.out` (the built-in `tiles` node used here has one output); name them as you like in your own templates.

```json
{
  "format": "glaze-plugin",
  "version": 1,
  "id": "cudic_checker_tile",
  "name": "Checker Tile Pack",
  "description": "A declarative checkerboard tile generator built from the built-in tiles node. No native code is loaded.",
  "nodes": [
    {
      "id": "plugin_checker_tile",
      "display_name": "Checker Tile",
      "category": "generator",
      "description": "Seamless checker-style tile height and mask. Composes the built-in tiles generator with a small parameter expression form; useful for quick checker tests and layered grout overrides.",
      "inputs": [],
      "params": [
        {
          "name": "cells",
          "type": "int",
          "min": 2,
          "max": 16,
          "default": 6,
          "doc": "Tiles per side of the checker grid."
        },
        {
          "name": "gap",
          "type": "float",
          "min": 0.0,
          "max": 0.3,
          "default": 0.06,
          "doc": "Mortar gap as a fraction of one tile cell."
        },
        {
          "name": "bevel",
          "type": "float",
          "min": 0.01,
          "max": 0.25,
          "default": 0.06,
          "doc": "Bevel width from the mortar edge to the tile top."
        },
        {
          "name": "variation",
          "type": "float",
          "min": 0.0,
          "max": 0.8,
          "default": 0.25,
          "doc": "Per-tile height variation."
        }
      ],
      "graph": {
        "nodes": [
          {
            "id": "tiles",
            "type": "tiles",
            "params": {
              "rows": { "expr": "cells" },
              "cols": { "expr": "cells" },
              "gap": { "expr": "gap" },
              "bevel": { "expr": "bevel" },
              "roundness": 0.12,
              "variation": { "expr": "variation" },
              "seed": 1
            }
          }
        ],
        "connections": [],
        "inputs": [],
        "outputs": [
          { "name": "height", "node": "tiles", "port": "out" },
          { "name": "mask", "node": "tiles", "port": "out" }
        ]
      }
    }
  ]
}
```

Use the node in a `.glaze` project like any built-in node. The project must be opened in a build/folder where the plugin is installed; otherwise the node type is unknown and validation fails with a clear "unknown node type" error.

```json
{
  "id": "tiles",
  "type": "plugin_checker_tile",
  "params": { "cells": 5, "gap": 0.08 }
}
```

A template demonstrating an input binding and a connection would look like this (abridged; it assumes a plugin `float` parameter named `opacity`):

```json
"inputs": [
  { "name": "height_in", "type": "gray", "optional": false, "doc": "Base height." }
],
"graph": {
  "nodes": [
    { "id": "base", "type": "uniform", "params": { "value": 0.5 } },
    { "id": "mix", "type": "blend_gray", "params": { "mode": "mix", "opacity": { "expr": "opacity" } } }
  ],
  "connections": [
    { "from_node": "base", "from_port": "out", "to_node": "mix", "to_port": "b" }
  ],
  "inputs": [
    { "input": "height_in", "node": "mix", "port": "a" }
  ],
  "outputs": [
    { "name": "height", "node": "mix", "port": "out" }
  ]
}
```

In that template `a` comes from the plugin input and `b` from the internal `uniform` node; the required template input `a` is satisfied by the binding.

## Expression form

Expressions are small arithmetic formulas in a JSON object with exactly one key: `{"expr": "..."}`. They are evaluated once when the plugin node is expanded, then the resulting number is passed to the built-in template node's parameter.

Grammar (lowest to highest precedence):

```text
expr    := term (('+' | '-') term)*
term    := unary (('*' | '/' | '%') unary)*
unary   := ('+' | '-') unary | primary
primary := number | identifier | function '(' args ')' | '(' expr ')'
```

- **Numbers:** decimal literals such as `0.5`, `12`, `.25`.
- **Identifiers:** names of the plugin node's `float`, `int` or `bool` parameters. `bool` parameters are `1.0` for `true` and `0.0` for `false`. `enum` parameters cannot be used in expressions. Unknown identifiers are rejected.
- **Operators:** `+`, `-`, `*`, `/`, `%` and unary `+`/`-`.
- **Functions:** `min(a, b)`, `max(a, b)`, `clamp(x, lo, hi)`, `abs(x)`, `floor(x)`, `ceil(x)`, `round(x)`, `sin(x)`, `cos(x)`, `sqrt(x)`, `pow(a, b)`. Arguments are checked for count.
- **Errors:** unknown functions, wrong argument counts, trailing input, division or modulo by zero, non-finite results, and `sqrt` of a negative value are all rejected. For an `int` template parameter, the result must be an integer within a small floating tolerance and in range.
- **No other language features:** there are no strings, conditionals, loops, variables, assignments, user functions or colour values in expressions. To vary a non-numeric template parameter (colour, enum, stops, text), expose it as a separate plugin parameter and assign the literal through the project's node parameters or use a small set of template alternatives.

Examples:

```json
{ "expr": "cells" }
{ "expr": "clamp(base * 2 + 0.1, 0.0, 1.0)" }
{ "expr": "max(0.05, gap * 0.5)" }
{ "expr": "enabled * 0.4" }
```

When a plugin parameter changes, its expanded template parameters change on the next evaluation; the same project, seed, resolution and installed plugin always produce the same template parameters and the same output. Plugin expansion uses deterministic, collision-free internal node ids; the expanded node order is fixed by the template, so repeated renders are byte-identical (covered by the test suite, which renders the example plugin twice and compares all seven maps).

## Validation and rejection

Validation happens in two layers:

1. **JSON/schema parsing.** Invalid JSON, a non-object root, unknown top-level or nested fields, missing required fields, and wrong types are rejected. Unknown fields at any level produce messages such as `unknown spec field 'bogus'` or a serde message naming the unknown field.
2. **Semantic checks.** After parsing, Glaze checks format/version, ids, duplicates, built-in shadowing, reserved `group` id, categories, port types, parameter ranges/defaults, template node types, forbidden terminal nodes, template connections and typing, cycles, expressions, input bindings, required inputs, and outputs.

A representative list of rejection messages:

| Situation | Message (example) |
|---|---|
| Unknown top-level field | `unknown spec field 'bogus'` |
| Wrong format | `format must be 'glaze-plugin', got 'something'` |
| Unsupported version | `unsupported plugin version 2; this build supports version 1` |
| Built-in shadow | `node 'bricks': cannot shadow built-in node id 'bricks'` |
| Reserved id | `node 'group': 'group' is reserved for node groups` |
| Duplicate node id in one plugin | `node 'x': duplicate node id in plugin` |
| Unknown category | `node 'x': unknown category 'weird' (use generator, mask, filter, adjustment, operation, color, post or pbr)` |
| Bad range | `node 'x': default 99 for 'cells' is outside 2..=16` |
| Unknown template type | `node 'x' template node 'a': unknown built-in node type 'fbm_extra' (plugin graphs may only use built-in nodes)` |
| Forbidden terminal node | `node 'x' template node 'm': terminal material and output marker nodes are not allowed inside a plugin` |
| Unknown expression parameter | `node 'x' template node 'a': parameter 'scale' expression: unknown parameter 'nope' in expression 'nope'` |
| Unknown function | `... unknown function 'foo' in expression 'foo(1)'` |
| Bytecode/division error | `... division by zero in expression '1 / 0'` |
| Optional input bound to required template input | `node 'x' input binding 'h': optional plugin input cannot bind to required template input mix:a` |
| Missing binding | `node 'x': input 'h' has no binding in graph.inputs` |
| Missing template output | `node 'x': graph.outputs must not be empty` |
| Unknown template port | `... node type 'tiles' has no input 'nope'` |
| Duplicate plugin id / node id across plugins | `plugin id 'p' is already installed` / `node id 'n' is already supplied by another plugin` |

### Bad plugins are reported and skipped

`PluginRegistry::load_dir` and the CLI/editor load every `*.json` file in sorted order. If a file fails parsing or validation, its error is recorded against the file path and that plugin is skipped. It does not crash the app, abort loading of other plugins, or change evaluation of projects that do not use it. If a project uses a node from a skipped or missing plugin, normal project validation reports the node type as unknown. `glaze plugins validate <path>` and the Plugins panel show the error directly; `glaze plugins install <path>` refuses to copy an invalid spec and exits non-zero.

### Cannot shadow built-ins or duplicate ids

A plugin node id may never equal a built-in node id (for example `bricks`, `fbm`, `material`). Plugin ids must be unique across the installed folder, and plugin node ids must be unique across plugins. Within one spec, node ids must be unique. A failing spec is skipped whole; Glaze does not install a subset of its nodes.

## Deterministic expansion and evaluation

Evaluating a project containing plugin nodes works as follows:

1. Validate the project against the active registry (built-in library plus installed plugins).
2. Expand groups, then expand each plugin node into its template graph using deterministic internal ids and a fixed order derived from the project node order and template order.
3. Evaluate the flattened built-in graph with the existing single-threaded CPU evaluator and existing node math. No new evaluation semantics are introduced by plugins.

Expressions are evaluated from the validated parameter values with defaults filled in. Template parameter values are checked again against the built-in spec at expansion. The internal expanded ids depend only on node ids and paths, never on wall-clock time or unordered iteration, so two renders of the same project with the same installed plugin are byte-identical.

## CLI reference for plugins

```text
glaze plugins list
glaze plugins validate <path>
glaze plugins install <path>
glaze plugins remove <id>
glaze plugins example --out <dir>
```

- `list` prints installed plugins (id, name, file, node ids) and reports any issues found while loading; it prints what it read. The plugins folder is `GLAZE_PLUGINS_DIR` if set, otherwise `plugins`.
- `validate <path>` parses and validates one spec file without installing it. It prints the node ids and parameter count on success and exits non-zero with every semantic error on failure.
- `install <path>` validates the spec, refuses shadows/duplicates/invalid specs, copies the file into the plugins folder, and prints the destination path and node ids.
- `remove <id>` finds the installed spec file whose plugin id matches, removes it, and prints what was removed. It exits non-zero when no installed plugin has that id.
- `example --out <dir>` writes the bundled `plugin_checker_tile.json` into `<dir>` and prints the written path.

`glaze nodes`, `glaze nodes --json`, `glaze nodes <query> --full`, category filters, and the MCP node tools include installed plugin nodes. CLI text marks plugin nodes as plugin-supplied (`[plugin]` / `plugin-supplied`); JSON node objects carry `"plugin": true` and plugin metadata. If a plugin node is used in a project without its plugin installed, validation reports `unknown node type` and suggests checking `glaze nodes`.

## MCP and editor

The MCP server exposes plugin tools (see the generated [MCP.md](MCP.md) for exact names and schemas): tools to list installed plugins and validate a plugin spec. An agent can use those plus the group tools to create and inspect projects with plugin nodes and groups.

The editor's **Plugins** panel lists installed plugins and their nodes, shows validation issues from bad spec files (path and reason), and has a **Reload** action that reloads the plugins folder and refreshes the node palette/canvas. The panel is a real editor view; see the showcase screenshot `examples/renders/editor-plugins.png`.

## Limitations

- **No native dynamic-library plugins.** Glaze does not load `.so`, `.dylib` or `.dll` files, does not expose a stable C ABI for plugin code, and does not execute scripts, WebAssembly or arbitrary code. This is a deliberate design choice; the declarative JSON form is the only plugin mechanism.
- **No code execution at all.** There is no expression language beyond the documented arithmetic form; no conditionals, loops, string handling, colour literals, texture sampling or custom per-pixel shaders. Complex behaviour must be composed from existing built-in nodes.
- **Template node set is built-ins only.** A plugin template cannot reference another plugin node, a group, `material`, `pbr_*` output markers or `map_splitter`. Plugins therefore cannot replace the terminal material/output stage.
- **Plugin expressions cover numeric parameters only.** Expression results can drive built-in `float` and `int` parameters. Non-numeric built-in parameters (colours, enums, gradient stops, text) must be literal values in the template. Plugin `enum` parameters cannot be referenced in expressions.
- **Folder-local installation.** Plugins are discovered from one local folder (`plugins/` or `GLAZE_PLUGINS_DIR`); there is no package registry, remote download, per-project plugin embedding, versioned dependency resolution or automatic sync across machines. A project that depends on a plugin needs that plugin installed locally.
- **Validation scope, not a security sandbox.** The declarative validator enforces the schema and graph rules above, which bounds plugins to composing built-in nodes and bounded arithmetic. It is not a process sandbox for native code (there is none to sandbox). Plugins can create expensive graphs by composing expensive built-ins (for example large blurs); normal project size, resolution and evaluator limits still apply. There are no per-plugin resource quotas or iteration limits beyond the existing evaluator.
- **No hot reload outside explicit reload.** Installing or editing files does not automatically refresh a running editor; use the Plugins panel Reload or restart/reload CLI. Evaluation and expansion remain single-threaded, like the rest of Glaze.
- **No per-node plugin UI widgets.** Plugin parameters use the standard typed parameter inspector rows (float, int, bool, enum); there are no custom widgets or icons.
- **No automated import from GLSL/OSL or shader graphs.** Plugins are authored in this JSON schema.
- **No plugin-supplied examples beyond the spec.** Node examples and docs for plugins are shown in the node listing and this doc; generated `docs/NODES.md` built-in sections remain generated by `scripts/gen-nodes-doc.sh` and do not automatically include third-party plugins.


## Plugins from packs (v2.0.0)

A `glaze-pack` v2 folder can include declarative plugin specs beside materials, group
presets and node presets. Each `plugins[]` entry names a spec file relative to the pack
folder:

```json
"plugins": [
  {"id": "studio_tiles", "name": "Studio Tiles", "description": "Bevelled tile grid.", "spec": "plugins/studio_tiles.json"}
]
```

The spec file is a normal `glaze-plugin` version 1 document; its `id` must equal the
manifest plugin id and it must define at least one node. `glaze packs install` validates
every spec and rejects a pack whose plugin ids or node ids conflict with another installed
pack before copying anything. `plugins::reload_active_plugins_for_library(library_dir)`
loads the default plugins folder plus the specs of every enabled pack; disabled packs
(`<library>/pack-state.json`) stay installed without contributing nodes. The bundled
starter pack ships `plugin_starter_tiles` (`starter_tiles`) and `examples/packs/studio`
ships the `studio_tiles` plugin (node `plugin_studio_tiles`). Plugin nodes from packs are
listed by `glaze nodes`, the editor Plugins panel and `glaze_validate_plugin` exactly like
folder-local plugins.


## Pack safety verification (v2.1.0)

Plugin specs shipped inside a pack are checked before install by
`glaze_core::packs::verify_pack_folder`, `glaze packs verify <dir>`, MCP
`glaze_verify_pack` and the editor Packs panel Verify button. The check includes the
strict pack manifest schema, paths that stay inside the pack folder, symlink refusal,
allowed UTF-8 text and image types, oversized/binary file refusal (8 MiB file, 64 MiB
pack, 512 files) and duplicate ids across materials, node presets, groups and plugins.
A refused pack changes nothing on disk and `glaze packs install` reports
`pack refused: <reasons>`.


## v2.6.0: plugin packs and the plugin registry

Plugins can travel inside packs. A pack manifest (version 2) lists plugin specs under
`plugins` (`id`, `name`, `description`, `spec`), and an installed pack lists its
`version` (`pack_version` from `pack.json`, or `format-v<manifest version>`) and
`source` (`bundled` for the embedded starter pack, otherwise the folder it was installed
or exported from). The plugin registry combines the plugins folder with the enabled
packs' specs; when a spec is skipped the registry reports why.

```
glaze plugins pack-import <pack-dir> [--library DIR] [--json]
glaze plugins pack-export <pack-id> <out-dir> [--library DIR] [--json]
glaze plugins pack-list [--library DIR] [--json]
```

- `pack-import` runs the full pack validation before installing: unknown manifest or
  plugin spec fields, invalid or out-of-range parameters, missing min/max, duplicate
  plugin or node ids, built-in node shadowing and conflicting plugin ids in another
  installed pack are rejected with the reason in the error. After install it reloads
  the plugin registry and reports each plugin spec's load state and any skip reason.
- `pack-export` writes a portable folder with deterministic bytes: data files are
  copied in sorted relative path order and `pack.json` is written last with materials,
  groups, node presets and plugins sorted by id. The output is verified with the same
  checks as an install source; exporting twice gives byte-identical folders.
- `pack-list` prints the registry: every installed pack with id, name, version, source,
  enabled state, entry counts and each plugin spec with `loaded`, node ids and
  `skip_reason`. Skipped specs are also listed flat. Reasons include a disabled pack,
  a duplicate plugin id already loaded from the plugins folder or an earlier pack, and
  an invalid spec.

MCP tools: `glaze_plugin_pack_import`, `glaze_plugin_pack_export`,
`glaze_plugin_pack_list` (82 tools total). Editor: the Plugins panel carries a
**Plugin packs** section with the same registry data (version, source, enabled badge,
loaded/skipped badges and skip reasons) plus **Import pack...**, **Export** and
**Reload registry** actions. Plugins remain plain declarative JSON; no native code is
loaded.
