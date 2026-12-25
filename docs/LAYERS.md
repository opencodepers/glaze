# Layer stack flatten and free-form groups

Glaze v3.8.0 closes two roadmap gaps: a layer/blend stack can be flattened into plain wired nodes, and nodes inside a group definition can be edited freely (move, connect, disconnect, add, delete) so every instance of the definition updates together.

## Flatten a layer stack into plain nodes

`glaze_core::layers::flatten_stack(&mut project)` merges the whole layer/blend stack of a material into ordinary graph nodes wired exactly like the stacked result:

1. The stack is validated strictly first. Invalid stacks are rejected without changing the project.
2. Any group instances in the stack are expanded into plain nodes first.
3. The base material's six maps (`base_color`, `height`, `normal`, `roughness`, `metallic`, `ao`) are the starting chain. When the material has no explicit normal input, a `normal_from_height` helper (default strength) is inserted and its `normal` output feeds the chain.
4. For every active layer (not muted, or the solo layer when any layer is solo) one `layer_blend` node is chained on top. It receives the six chain maps as `base_*`, the layer material's six maps as `top_*`, its layer mode, opacity and optional mask; its six outputs (`base_color`, `height`, `normal`, `roughness`, `metallic`, `ao`) become the next chain base.
5. A new final `material` node receives the six chain outputs and the material's remaining parameters (seed, tiling, normal strength). It does **not** receive the old layer stack.
6. Old `material` / `baked_material` nodes, the layer materials and every node they needed that is no longer reachable are pruned. Layers and timeline animation are cleared because their tracks referred to replaced nodes. Groups that only fed removed nodes are pruned; expanded plain nodes remain.
7. The rewritten project is validated strictly again before it is returned.

`FlattenStackReport` returns:

| Field | Meaning |
|---|---|
| `material_node_id` | Id of the new final `material` node. |
| `new_node_ids` | Every id created by the flatten (helpers, `layer_blend` nodes and the final material), in creation order. |
| `blend_node_ids` | The `layer_blend` node ids, bottom to top. |
| `layer_count` / `active_layers` | Layers in the stack / layers merged (solo and mute respected). |
| `nodes_before` / `nodes_after` | Top-level node counts before and after. |
| `connections_before` / `connections_after` | Top-level connection counts before and after. |
| `nodes_pruned` | Nodes removed and not replaced (old material, layer materials and their private helpers). |
| `groups_expanded` | True when group instances were expanded before flattening. |
| `animation_cleared` | True when a timeline animation was removed. |

### The `layer_blend` node

`layer_blend` is a built-in Operation-category node used by the flattened graph. Its inputs are `base_color`, `base_height`, `base_normal`, `base_roughness`, `base_metallic`, `base_ao`, `top_color`, `top_height`, `top_normal`, `top_roughness`, `top_metallic`, `top_ao` and an optional `mask`. Its outputs are `base_color`, `height`, `normal`, `roughness`, `metallic`, `ao`. Parameters are `mode` (`normal`, `add`, `multiply`, `overlay`, `screen`, `max`, `min`, `height`) and `opacity` (0..1). It uses the same math as the live layer compositor (`layers::blend_layer_maps`); the final `material` node packs ORM.

### Identity proof

The flatten changes graph structure, not output. Every map (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`) must be byte-identical before and after flattening:

- `crates/glaze-core/tests/v380_features.rs` checks all 26 built-in presets at 64 and 512 px. Layered presets (`painted_metal`, `engine_trim`, `laminated_floor`, `layered_stone_wall`) flatten and match byte for byte. Unlayered presets and the unlayered starter-pack materials (`marble`, `copper_patina`) are refused with no mutation. The same tests cover every layer mode, opacity, a mask, mute, solo and height mode.
- `benchmarks/v380.json` records measured flatten time, before/after equality at 64 and 512 px for each layered preset, and 512 px export SHA-256 hashes for every PNG map.

### Refusals

`flatten_stack` returns a validation error and leaves the project unchanged when:

- the project has no layer stack (`project has no layer stack to flatten; add a layer first`);
- a layer or the base material uses a `baked_material` node (`material node '...' is a 'baked_material' and cannot be flattened into plain nodes`);
- the graph or its layer stack fails strict validation (for example an unknown layer mode or a disconnected material input).

The legacy baked-stack flatten remains available unchanged: `layers::flatten_layer_stack`, `FlattenLayersReport`, the `baked_material` node, CLI `glaze layer flatten` and MCP `glaze_flatten_layers` bake the entire stack into one `baked_material` node. `glaze layers flatten` and `glaze_flatten_stack` are the plain-node flatten.

### CLI

```sh
glaze layers flatten examples/materials/painted_metal.glaze --out out/plain.glaze --json
glaze layers flatten examples/materials/layered_stone_wall.glaze
```

`--out FILE` leaves the input untouched; without it the project is rewritten in place. `--json` prints `{path, project, report}`; the human-readable output names the counts and every new node id. `glaze --help` lists 43 top-level commands.

### MCP

`glaze_flatten_stack` takes `path`, optional `out_path` and `overwrite` (default false; an existing different `out_path` is refused unless `overwrite=true`). It returns the edit summary, `path`, `report`, `new_node_ids` and the resulting top-level `nodes` list. See [MCP.md](MCP.md).

### Editor

Open a layered material and switch to the **Layers** panel. The **Flatten stack** button sits below the panel header and title; it is enabled when the project has at least one layer. Pressing it:

- flattens the stack as one undo step and selects the new final material node;
- shows a Primer success notice with layer count, active layers, node counts before → after, connection counts before → after and pruned node count;
- updates Channels, preview, histogram and the Graph canvas (which shows the new `layer_blend` chain and material).

When flattening is refused, the project is unchanged and a Primer danger notice states the reason, for example `Cannot flatten stack: E_VALIDATION: project has no layer stack to flatten; add a layer first`. Undo restores the complete layer stack, layers list and selection; redo returns the plain-node graph.

Screenshots `v380-flatten-before`, `v380-flatten-after` and `v380-flatten-refused` in dark and light show these states at 1440x900.

## Free-form editing inside group definitions

When a nested group view is open, the canvas edits the group's **definition** rather than the top-level graph. Moving, connecting, disconnecting, adding and deleting nodes all save into the definition, and every instance of that group (in the top level or inside other group definitions) uses the edited definition.

### Behaviour

- **Move** changes the node position inside the definition. Rendered maps are unchanged.
- **Connect / disconnect** rewires the definition. Existing connections into the same input are replaced as usual.
- **Add node** adds a normal built-in/plugin node to the definition. Terminal/output nodes and group instances are refused inside a definition; instantiate groups from the Groups panel.
- **Delete node** removes the node from the definition. If the node was used by an exposed input, output or parameter, those interface entries are cleaned up, and parent definitions or instance connections and parameter overrides that referenced the removed exposed port are cleaned up recursively. Deleting the last node in a definition is refused.
- **Undo / redo** treats each edit above as exactly one step. Undo restores the definition and all top-level wires and overrides.

Instance parameter overrides live on the instance node in the top-level graph and are never rewritten by definition edits, so every instance keeps its own values while sharing the edited structure.

Definitions keep strict validation: exposed ports and parameters must reference existing internal nodes and valid ports/params, and invalid edits are rejected without changing the project.

### Tests

- `nested_group_definition_edit_changes_all_instances_and_undo_restores` (editor): edits the shared `stone_base` definition inside the nested view, proves both `lower_stone` and `upper_stone` instances expand to the new node and wire, that the rendered output of both instances changes, that group flatten after the edit still matches byte for byte, and that three undo steps return to the exact baseline with clean state.
- `nested_group_free_form_edits_keep_overrides_validate_and_undo`: move, disconnect, add, connect and delete inside the definition; checks that both instances keep their own parameter overrides (`lower_stone.rows = 11`, `upper_stone.rows = 5`, `gap = 0.1`), that the graph validates strictly, that deleting an unused node keeps maps identical, that deleting an exposed node cleans the definition interface without invalidating definitions, that terminal material nodes are refused, and that undo restores every step.
- `crates/glaze-core/tests/v380_features.rs` and the CLI/MCP v3.8 tests cover flatten identity, new ids, pruning, refusal without mutation and the `glaze layers flatten` / `glaze_flatten_stack` surfaces.

### Flattening a group instance

Free-form definition editing does not change `groups::flatten_group`. Flattening an instance after a definition edit still produces identical maps, as proven in the editor test above; flattening is also available in the Groups panel, CLI `glaze groups flatten` and MCP `glaze_flatten_group` (see [GROUPS.md](GROUPS.md)).

## Known limits

- Flatten stack works on layered materials only. A graph with no layer stack is refused rather than silently rewriting its material node.
- `baked_material` layers cannot be decomposed into plain maps and are refused; flatten the live stack instead, or keep using `glaze layer flatten` / `glaze_flatten_layers`.
- Layer masks attached to layers are included in the flatten as mask connections. Graph-level animation tracks are cleared because they refer to replaced nodes and nodes are not remapped; this is reported in `animation_cleared` and the editor notice.
- Flattening uses the CPU evaluator and layer math; no GPU compute path is involved. Timings in `benchmarks/v380.json` are CPU timings on VM `nei3k2ikg0`.
- Editing definitions inside nested group views is available in the editor and core API; the MCP server exposes group rename/expose/reorder/dissolve/flatten plus generic node and connection tools, not a separate "open nested view" session.
- Two different instances of the same group can render different noise because node-id-derived seeds are part of node math for noise nodes; a definition edit changes both instances' graphs identically, not necessarily to identical pixels when their parameters or ids differ.
