# Node groups

Glaze v0.6.0 adds **node groups**: saved subgraphs with a name, exposed input and output ports, and optional exposed parameters, stored inside the `.glaze` document itself (format version 3). A group is a tidy-up tool and a reuse tool. A `type: "group"` node draws as one node on the editor canvas, participates in connections through its exposed ports, and can be opened into a nested view. On evaluation Glaze expands groups deterministically into the existing engine; no new node math is involved.

## What a group is

A `.glaze` project at format version 3 can carry a top-level `groups` array. Each entry is a reusable subgraph definition:

```json
{
  "id": "stone_base",
  "name": "Stone Base",
  "description": "Reusable stone block generator.",
  "inputs": [],
  "outputs": [
    { "name": "base_color", "node": "ramp", "port": "out" },
    { "name": "height", "node": "height", "port": "out" },
    { "name": "roughness", "node": "rough", "port": "out" },
    { "name": "ao", "node": "ao", "port": "out" }
  ],
  "params": [
    { "name": "rows", "node": "bricks", "param": "rows" },
    { "name": "tone", "node": "ramp", "param": "stops" }
  ],
  "nodes": [ /* internal built-in, plugin or nested group nodes */ ],
  "connections": [ /* internal connections */ ]
}
```

A top-level node instantiates a group:

```json
{
  "id": "lower_stone",
  "type": "group",
  "name": "Lower Stone Base",
  "group": "stone_base",
  "params": { "rows": 8, "tone": "0:#2b2825;0.5:#6e665b;1:#a89f8f" },
  "position": [120, 160]
}
```

The instance's `group` field names the definition. Its `params` object contains values for the group's **exposed parameters**; an instance with no overrides uses the internal nodes' own defaults.

### Ports and exposed parameters

- **Exposed inputs** (`inputs`): `{ "name", "node", "port" }` publishes an input port of an internal node as an input port of the group node. The port type and optional flag come from the internal target port.
- **Exposed outputs** (`outputs`): `{ "name", "node", "port" }` publishes an output port of an internal node as an output port of the group node. The port type comes from the internal source port.
- **Exposed parameters** (`params`): `{ "name", "node", "param" }` publishes one parameter of a direct internal built-in or plugin node on every group instance. The target node must be directly inside the group (not a nested group); values are validated against that node's parameter spec and forwarded to the internal node during expansion. Exposed parameter names must be unique.
- Port and parameter names follow the standard identifier rules: letters, digits, `_` and `-`, starting with a letter or `_`, max 64 characters. Exposed port names must be unique within their direction.

A group node has exactly the exposed ports above: connections outside the group can only attach to exposed inputs and outputs. Internal connections cannot reach out of the group.

## Creating a group

### Editor

Use the **Groups** panel:

1. Select the nodes you want to wrap on the canvas (the panel shows the current selection; multi-select is supported for grouping).
2. Choose **Create group**, enter a name, and confirm. Glaze replaces the selected nodes with one group node, saves the definition in the project, and keeps the graph valid.
3. On a group node, use **Edit exposed ports** to choose which internal input/output ports are exposed, and **Open** to enter the nested view showing the group's internal nodes and connections. **Ungroup** removes the instance and splices its internal nodes back at the top level (keeping the group definition). **Flatten** bakes the instance, including nested group instances, into plain built-in/plugin nodes and prunes unreferenced definitions (one undo step).

A group node is drawn as a single node with one port pin per exposed input (left) and exposed output (right), using the group's display name. Double-clicking or using Open enters the nested view; inside a nested view a group instance can be opened again to enter the next level, and the breadcrumb/back action leaves one level at a time back to the top level.

### CLI

```bash
glaze groups list [<in.glaze>]
glaze groups create <in.glaze> --select <id1,id2,...> --name "<name>" [--out <path>]
glaze groups expand <in.glaze> [--out <path>]
```

- `groups list <in.glaze>` prints every group definition in the project: id, name, exposed inputs/outputs, exposed parameters, internal node and connection counts, and which top-level nodes instantiate it. With no file, it prints the built-in presets that contain groups (for example `terrain_material`).
- `groups create` wraps the comma-separated selection into a new group using the requested name, prints the new group id and instance node id and the file it wrote, and exits non-zero if the selection is invalid. By default it writes back to the input file; `--out <path>` writes to a different file. Boundary connections become exposed ports automatically (one per distinct boundary internal port); disconnected required inputs and outputs of a freshly selected standalone node are exposed so the group remains valid.
- `groups expand <in.glaze> [--out <path>]` validates the project, expands every group instance into built-in/plugin nodes, and writes the flat project when `--out` is given (and prints a summary of expanded nodes/connections; without `--out` it prints the summary without modifying the input). Every command prints what it did; invalid projects exit non-zero.

### API

The core APIs are `glaze_core::groups::{create_group, ungroup, expand_groups, set_exposed_ports, set_group_param, validate_groups}`. MCP exposes tools for creating a group from a node set and expanding a group (see [MCP.md](MCP.md)).

### What creation does

Given a selection of top-level nodes:

- Connections with both ends inside the selection move into the group definition as internal connections.
- A connection from outside into the selection becomes an **exposed input** and a connection from the new group node's matching input to the outside target is not created; instead the external source connects to the group node input. Multiple external connections to the same internal input port share one exposed input.
- A connection from inside the selection to outside becomes an **exposed output**: the group node output connects to each outside target.
- Default exposed names use the internal port name when unique, otherwise `<node>_<port>`, with numeric suffixes on collision.
- Selected nodes are removed from the top-level graph and replaced by one `type: "group"` node positioned at the average of their canvas positions. The selection order is ignored; node ids, parameters and internal positions are preserved.
- The resulting project is validated before create returns.

## Editing exposed ports

`set_exposed_ports(project, group_id, inputs, outputs)` replaces a group's exposed input/output lists after validating every binding against the internal nodes. The editor's Groups panel exposes the same operation. Existing placeholder tokens/connections that refer to a removed exposed port make the project invalid until rewired or renamed; the editor's error list identifies them. Removing an exposed input that feeds a required internal input also requires either an internal connection or a different exposed input to satisfy that internal input.

Exposed outputs can be renamed freely; a group node's existing connections still use the old output name until updated, so rename in the editor or update connections. In the editor the port-editing dialog keeps the wires consistent by updating connections that use a renamed port.

## Nesting

A group definition's `nodes` may contain `type: "group"` nodes that reference another group definition in the same project. This is a **nested group**. Nested groups expand recursively, as do groups composed inside another group after creation. Cycles in the group reference graph are rejected (`group nesting cycle detected`) as are self-references, and a missing nested group reference is a validation error. A nested group can have exposed inputs/outputs and exposed parameters like any other group node; nested exposed parameter overrides are validated against the nested group's exposed parameter list.

Group definitions live in the same `.glaze` document as their instances; groups cannot reference a group from another project file.

## Entering nested groups and flattening

The editor nested view is a stack. Double-click a group instance or use **Open** in the Groups panel to push its definition; inside that view, a nested group instance can be opened again, pushing the next definition. **Back** pops one level and returns to the previous view; closing the view returns to the top-level project. `Editor::open_group_node(node_id)` resolves the node in the current view, so the same call works at any nesting depth, and the canvas breadcrumb shows the open path.

`groups::flatten_group(project, node_id)` is the bake operation:

- It targets one top-level group instance. The instance is expanded recursively (nested group instances inside its definition are baked too) into plain built-in or plugin nodes, and all external connections are rewired to the baked nodes through the same exposed-port mapping used by evaluation.
- Group definitions no longer referenced by any node or remaining definition are pruned from `groups`. Definitions still used by other instances stay.
- The result is validated strictly before being returned. The returned `Vec<String>` lists the new plain node ids.
- Because flatten uses the same deterministic expansion as evaluation, rendered maps are **identical before and after**: `crates/glaze-core/tests/v140_features.rs` builds a two-level nested group on `terrain_material`, evaluates every material map at 64 px, flattens the outer instance, evaluates again and compares every map byte-for-byte; it also compares against `expand_groups` and reloads a saved flattened file.
- `Editor::flatten_group_node(node_id)` records one undo snapshot and clears the group view. **Flatten** is available on each instance row in the Groups panel (and on the canvas group context).
- CLI: `glaze groups flatten <file> [--node ID ...] [--out FILE] [--json]`. With no `--node`, every top-level group instance is flattened; with `--node` (repeatable) only those instances are flattened. Writes to `--out` or overwrites the input, and prints the flattened group -> plain ids, remaining node/connection/instance/definition counts. MCP: `glaze_flatten_group` (optional `node`, optional `out_path`, `overwrite`).

## Ungrouping

Ungrouping a top-level group node removes the instance and splices the group's internal nodes and internal connections into the top-level graph. External connections are rewired to the corresponding internal exposed ports. Nested groups inside the removed instance are expanded during ungrouping. The group definition is pruned from `groups` when no remaining node or group definition references it. The resulting flat graph is validated before returning; the show/hide and expansion semantics mean the resulting rendered images match the grouped graph for the same inputs.

## Deterministic expansion and evaluation

Both evaluation and `glaze groups expand` use the same deterministic expansion:

- A group instance expands to its internal nodes and internal connections, with external connections mapped through its exposed ports and exposed parameter values applied to the target internal node parameters.
- Internal node ids are kept unchanged when they are free at the top level (or at the enclosing expansion level). This preserves node-id-derived noise seeds, so a project with one group instance evaluates **bit-identically** to the same graph with the group ungrouped. Only genuine id collisions (for example two instances of the same group) are renamed with a stable hash derived from the instance path and original id; a numeric suffix is added on the rare hash collision.
- The expanded node order is fixed: top-level nodes in project order, with group internals inserted at the position of the group instance in definition order, followed by deterministic topological evaluation by ascending id. The same project, seed, resolution and installed plugins therefore always produce the same buffers and PNG bytes.
- Exposed parameter overrides are validated against the target parameter spec at both project validation and expansion; an out-of-range override is a validation error.

Because evaluation expands groups before running the existing evaluator, group nodes have no effect on node math or tiling. The test suite covers: group round trip through `.glaze` v3, identical all-map evaluation between grouped, expanded and ungrouped graphs, ungrouping, nested groups, nested view enter/leave, flatten keeping every map identical, exposed port editing, exposed parameter validation, and a single-group expansion preserving seeds.

## Worked preset: `terrain_material`

Glaze v0.6.0 ships a fourteenth preset, `terrain_material` (`examples/materials/terrain_material.glaze`), shown in the showcase. It defines one group, `stone_base`:

- Internal nodes: `bricks` (type `bricks`), `grain` (`fbm`), `height` (`blend_gray`, overlay of bricks and grain), `ramp` (`color_ramp`), and two `uniform` nodes for roughness and AO.
- Exposed outputs: `base_color`, `height`, `roughness`, `ao`.
- Exposed parameters: `rows` -> `bricks.rows`, `gap` -> `bricks.gap`, `variation` -> `bricks.variation`, `tone` -> `ramp.stops`.

The top level uses the group twice:

- `lower_stone` with `rows: 8`, `gap: 0.07`, `variation: 0.45`, and a cool dark-to-light stone ramp.
- `upper_stone` with `rows: 5`, `gap: 0.1`, `variation: 0.25`, and a warmer light stone ramp.

A `gradient_mask` (`blend_mask`) drives `blend` and `blend_gray` nodes that mix the two group outputs into the final `material` node. To inspect it:

```bash
glaze presets
glaze render examples/materials/terrain_material.glaze --out out/terrain --size 512
glaze groups list examples/materials/terrain_material.glaze
glaze groups expand examples/materials/terrain_material.glaze --out out/terrain_flat.glaze
```

## Format v3

Groups require `.glaze` format version 3. `groups` is a top-level array (omitted when empty); `nodes[].group` is an optional string used by `type: "group"` nodes. Format v1 and v2 files load losslessly: they receive an empty `groups` array and no `nodes[].group` fields; all existing nodes, parameters, positions, connections and layers are unchanged, and the next save writes version 3. See [FORMAT.md](FORMAT.md) for the full schema and migration rules.

Minimal v3 project with a group:

```json
{
  "format": "glaze",
  "version": 3,
  "name": "Grouped Example",
  "resolution": 256,
  "seed": 1,
  "nodes": [
    { "id": "mix", "type": "group", "group": "mixer", "params": { "opacity": 0.5 } },
    { "id": "rough", "type": "uniform", "params": { "value": 0.7 } },
    { "id": "metal", "type": "uniform", "params": { "value": 0.0 } },
    { "id": "ao", "type": "uniform", "params": { "value": 1.0 } },
    { "id": "material", "type": "material" }
  ],
  "connections": [
    { "from_node": "mix", "from_port": "out", "to_node": "material", "to_port": "height" },
    { "from_node": "mix", "from_port": "out", "to_node": "material", "to_port": "base_color" },
    { "from_node": "rough", "from_port": "out", "to_node": "material", "to_port": "roughness" },
    { "from_node": "metal", "from_port": "out", "to_node": "material", "to_port": "metallic" },
    { "from_node": "ao", "from_port": "out", "to_node": "material", "to_port": "ao" }
  ],
  "groups": [
    {
      "id": "mixer",
      "name": "Mixer",
      "outputs": [ { "name": "out", "node": "mix", "port": "out" } ],
      "params": [ { "name": "opacity", "node": "mix", "param": "opacity" } ],
      "nodes": [
        { "id": "a", "type": "uniform", "params": { "value": 0.2 } },
        { "id": "b", "type": "uniform", "params": { "value": 0.8 } },
        { "id": "mix", "type": "blend_gray", "params": { "mode": "mix", "opacity": 0.5 } }
      ],
      "connections": [
        { "from_node": "a", "from_port": "out", "to_node": "mix", "to_port": "a" },
        { "from_node": "b", "from_port": "out", "to_node": "mix", "to_port": "b" }
      ]
    }
  ]
}
```

## What is not supported

- **Terminal/output nodes inside groups.** `material`, the `pbr_*` output markers and `map_splitter` are rejected inside a group (`node type 'material' is an output/terminal node and cannot be inside a group`). Group upstream content and connect the group's exposed output(s) to a top-level material node.
- **Layer materials in groups.** A node referenced as a layer's `material` cannot be selected for grouping, and a group cannot be used as a layer material; layers reference ordinary top-level `material` nodes. Group nodes can still feed nodes that are layer materials.
- **Nested exposed parameters targeting nested groups.** Shipped in v2.0.0 with `.glaze` format v4: exposed parameters may target group instances inside a definition and are forwarded through expansion. Format v3 files with nested-target parameters still fail validation.
- **Cycles and cross-project references.** Group nesting must be acyclic and every referenced group definition must be in the same `.glaze` file. There is no cross-file group library (planned with the v0.7.0 library browser).
- **Standalone group-only projects.** A project still needs a top-level terminal output (`material` or the marker set); a group definition on its own is not an output node.
- **Group-local coordinate transforms.** Groups have no transform/offset parameters; internal node positions are for the nested editor view only and do not affect evaluation.
- **Comments, frames and arbitrary graph nesting beyond groups.** Frames and comments are still not implemented.
- **Editor nested-view editing limits.** Since v2.0.0 the nested view is editable: create, move, connect, disconnect and delete nodes, edit parameters, group nodes inside the definition, rename, expose/unexpose/reorder ports and dissolve the group. There is no automatic graph layout inside a definition; internal node positions are stored and used by the nested view.
- **Group expansion is single-threaded.** Groups expand before evaluation; since v1.1.0 independent expanded nodes can evaluate in parallel waves, but expansion itself stays serial.


## v2.0.0: free-form nested editing, dissolve and format v4

A group definition can be edited as a nested graph without ungrouping it.

- **Enter and leave.** Open a group instance in the nested view (`Editor::open_group_node`);
  edits route into the open definition (`Editor::with_graph` / `apply_view`), including
  node add/delete/move/connect/disconnect and parameter edits, with value-live drags and
  undo/redo. The breadcrumb and the Groups panel **Back** button (`chevron-left-16`) return
  to the parent graph.
- **Create groups inside a definition.** `groups::create_group_in_definition(project,
  parent_group_id, selected, name) -> CreateGroupResult` moves the selected internal nodes
  into a new definition, replaces them with a group instance and forwards every exposed
  port and exposed parameter of the parent that targeted the moved nodes to the new inner
  instance. The parent keeps its public surface and stays valid.
- **Rename, expose, unexpose, reorder.** `groups::rename_group(project, group_id, name,
  description)`, `groups::expose_port(project, group_id, is_input, node, port, name)`,
  `groups::unexpose_port(project, group_id, is_input, exposed_name)` and
  `groups::reorder_exposed_ports(project, group_id, is_input, exposed_name, new_index)`.
  Reordering moves the exposed port to the new zero-based position in the input or output
  list; an out-of-range index is rejected without changing anything.
- **Dissolve.** `groups::dissolve_group(project, group_id) -> Vec<String>` flattens every
  top-level instance that uses the group (or a definition that nests it) into plain nodes,
  prunes definitions that are no longer referenced, validates the result and returns the
  new plain top-level node ids. An error restores the project. The CLI and MCP `dissolve`
  action save the result to `--out` / `out_path` (or overwrite the input when allowed).
- **Format v4.** `CURRENT_VERSION = 4`. The only semantic addition is nested exposed
  parameters: an exposed parameter of a definition may target a nested group instance and
  is merged into that instance's parameter overrides during expansion. v1, v2 and v3
  files load losslessly and save as v4. A grouped project saves and reopens with equal
  group definitions, nodes and connections (`v200_features.rs` checks all fields and
  evaluates the expanded graph).
- **CLI.** `glaze groups rename <file> <group> --name <name> [--description <text>]
  [--out FILE] [--json]`, `expose <file> <group> --node <id> --port <port> [--output]
  [--name <exposed>]`, `unexpose <file> <group> --name <exposed> [--output]`, `reorder
  <file> <group> --name <exposed> --index N [--output]`, `dissolve <file> <group>
  [--out FILE]`.
- **MCP.** `glaze_edit_group { path, group, action, ... }` with `action` one of `rename`
  (`name`, optional `description`), `expose` (`node`, `port`, optional `exposed_name`,
  `output`), `unexpose` (`exposed_name`, `output`), `reorder` (`exposed_name`, `index`,
  `output`) or `dissolve`. Optional `out_path` and `overwrite` write to another file.
- **Editor.** The Groups panel shows a **Nested graph editing** banner while a definition
  is open: Back (`chevron-left-16`), a name field (rename on focus loss), **Dissolve**
  (`trash-16`), per-port up/down buttons (`chevron-up-16`/`chevron-down-16`), expose
  checkboxes and rename/unexpose controls. All controls use Primer tokens and real
  Octicons in light and dark; screenshots are `assets/screenshots/groups-nested-dark.png`
  and `groups-nested-light.png`.

## v3.8.0: free-form editing in nested group definitions

When a nested group view is open, the canvas edits the group's definition, not the top-level graph. Moving, connecting, disconnecting, adding and deleting nodes inside the view changes the definition and therefore every instance in the top level and in other definitions:

- **Move** changes the definition node position only; rendered maps stay identical.
- **Connect / disconnect** rewires the definition with the usual replace-input rule.
- **Add node** adds a built-in or plugin node to the definition. Terminal/output nodes and group instances are refused inside a definition; instantiate groups from the Groups panel.
- **Delete node** removes the node from the definition. If the node was used by an exposed input, output or parameter, those interface entries are removed, and parent definitions or instance connections and parameter overrides that referenced the removed exposed port are cleaned up recursively. Deleting the last node in a definition is refused.
- Every edit above is **one undo step**. Undo restores the definition and all top-level wires and overrides.

Instance parameter overrides stay on the instance node and are never rewritten by definition edits. Definitions keep strict validation, and flattening an instance after a definition edit still produces identical maps. Tests: `nested_group_definition_edit_changes_all_instances_and_undo_restores` and `nested_group_free_form_edits_keep_overrides_validate_and_undo` in `crates/glaze-app/src/lib.rs`. See [LAYERS.md](LAYERS.md) for the full guide and known limits.
