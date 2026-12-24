# Migrating `.glaze` projects to format v3

Glaze 1.0.0 treats `.glaze` format version 3 as the stable format. It reads every v1, v2 and v3 project losslessly and writes v3. This guide covers the format changes, the migration CLI, the compatibility guarantee and how to verify a migration.

## What changed between versions

| Version | Introduced | Added | Migration to v3 |
|---|---|---|---|
| 1 | v0.1.0 | Nodes, connections, material/output markers, seed and resolution. | Add an empty `layers` array and empty `groups` on save. No node, parameter, position or connection changes. |
| 2 | v0.4.0 | `layers` layer stack (material, blend mode, opacity, mute, solo, mask). | Keep every layer unchanged and add an empty `groups` array. |
| 3 | v0.6.0 | `groups` definitions and `nodes[].group` group instances. Current stable format. | Already v3; load/save is byte-stable for canonical JSON. |

The field-level schema is in [FORMAT.md](FORMAT.md). Older files that declare fields from a newer version fail validation (`layers require project format version 2`, `groups require project format version 3`). A file with a `version` newer than the running build fails with `E_VERSION` and an upgrade message.

## Migrate with the CLI

```sh
# Write a new v3 file, leaving the original untouched.
glaze migrate examples/migrations/brick_wall_v1.glaze --out brick_wall_v3.glaze

# Print a JSON summary for scripts and CI.
glaze migrate examples/migrations/brick_wall_v1.glaze --out brick_wall_v3.glaze --json
# {"from_version":1,"to_version":3,"migrated":true,"changed":true,...}

# Upgrade a file in place (atomic write).
glaze migrate old_project.glaze --in-place
```

`--out` and `--in-place` cannot be combined. Migrating a v3 file succeeds and reports `migrated: false`. Every migrated file is validated before it is written; a broken project exits non-zero and writes nothing.

You can also skip the CLI: `glaze info`, `glaze render`, `glaze export`, the editor and every other load path upgrade v1/v2 in memory, and the next save writes v3.

## Compatibility guarantee

- **v3 is stable across Glaze 1.x.** A v3 file written by any released Glaze 1.x build loads, validates, evaluates and exports byte-identical maps in later 1.x builds. Existing node math, parameter meanings and map encoding do not change in 1.x.
- **Additive changes keep v3.** New node types, optional fields with defaults and new CLI flags do not bump the format version. Unknown fields remain errors so typos cannot pass silently.
- **Breaking changes bump the version.** A breaking change needs a new format version, an updated [FORMAT.md](FORMAT.md) and a lossless migration from v3.
- **Older binaries reject newer files.** A newer `version` returns `E_VERSION` before field parsing. This is covered by tests.
- **v1 and v2 are frozen legacy inputs.** Glaze 1.x reads them losslessly and never writes them.

## Verify losslessness yourself

The repository ships fixtures and tests proving v1 and v2 migration gives identical maps:

- `examples/migrations/brick_wall_v1.glaze` (v1, no layers or groups) and `brick_wall_v3.glaze`.
- `examples/migrations/painted_metal_v2.glaze` (v2, layers, no groups) and `painted_metal_v3.glaze`.
- `crates/glaze-core/tests/v100_format.rs` runs `migrate_project_str`, checks v3 output, evaluates both and compares all seven map hashes byte for byte; it also checks a v3 fixture is stable and a future version is rejected.

Manual check:

```sh
glaze migrate examples/migrations/painted_metal_v2.glaze --out /tmp/painted_v3.glaze
glaze render examples/migrations/painted_metal_v2.glaze --out /tmp/from_v2 --size 128 --no-previews
glaze render /tmp/painted_v3.glaze --out /tmp/from_v3 --size 128 --no-previews
diff /tmp/from_v2/manifest.json /tmp/from_v3/manifest.json
```

The manifests differ only in the output paths; the per-file `fnv1a64` hashes are identical.

## Limits

- Migration upgrades the format only. Plugin nodes still need their declarative plugin installed; a missing plugin remains a validation error after migration.
- Unknown fields, unknown node types and invalid parameter values are rejected rather than guessed.
- Migration does not bundle thumbnails, library ratings or batch logs.


## v3 -> v4 (v2.0.0)

Format v4 adds nested exposed group parameters: exposed parameters may target group
instances inside a definition and are forwarded through expansion. It is the only format
change in v2.0.0.

- **Load and save.** `parse_project_str` and `load_project` accept versions 1, 2, 3 and 4.
  A v3 file migrates in memory to v4 without changing nodes, parameters, positions,
  connections, layers, group definitions, exposed ports or direct-target exposed
  parameters; the next save writes `"version": 4`. `migrate_project_str` reports
  `from_version` 1, 2 or 3 and writes v4.
- **CLI.** `glaze migrate <file> [--out FILE] [--json]` converts any v1-v3 fixture to v4
  and prints `from_version`, `to_version` (4) and `migrated`. `glaze validate` checks the
  v4 nested-target rule.
- **Fixtures.** `examples/migrations/brick_wall_v1.glaze`, `painted_metal_v2.glaze`,
  `brick_wall_v3.glaze` and `painted_metal_v3.glaze` stay at their original versions and
  load losslessly; `crates/glaze-core/tests/v100_format.rs` checks that they lift to the
  v4 canonical form and render byte-identically at 64 px.
- **Lossless proof.** v1 and v2 fixtures render to the same hashes before and after
  migration; the v3 fixture's v4 canonical text equals the v3 text with only the version
  field changed; nested group save/reopen equality is checked in
  `crates/glaze-core/tests/v200_features.rs`.
- **Rollback.** Older builds reject a v4 file with `E_VERSION` and the upgrade message; to
  go back to a v3 build, replace `"version": 4` with `"version": 3` only when no exposed
  parameter targets a nested group instance.


## v4 -> v5 -> v6 (v2.5.0 to v3.5.0)

- **Format v5 (v2.5.0)** adds the optional top-level `channel_pack` object and the `image` and `channel_split` nodes. v1-v4 files migrate in memory without changing nodes, parameters, links, layers, groups or exposed parameters.
- **Format v6 (v3.5.0)** adds the optional top-level `export_presets` array for named export presets (target, format, bit depth, size, map selection, normal convention). v1-v5 files receive an empty list in memory and save as v6; graphs render identically. A file that declares `export_presets` while its `version` is below 6 is rejected by validation. Future version 7+ files fail with `E_VERSION`.
- **CLI and API.** `glaze migrate FILE [--out FILE | --in-place] [--json]` reports `from_version` and `to_version` (6 when migrating older files). `migrate_project_str` and normal project loading upgrade in memory; `glaze validate` checks preset rules. Covered by `crates/glaze-core/tests/v350_features.rs`, `crates/glaze-core/tests/v250_features.rs` and the format tests.
