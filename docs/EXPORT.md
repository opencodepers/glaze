# Export interchange

Glaze v0.5.0 adds an interchange export path beside the original v0.4.0 PNG map-set
export. The original path (`glaze render`, MCP `glaze_export`, and the CLI `batch`/editor
preview helper) is unchanged so old 8-bit PNG renders stay byte-identical.

What this document covers:

- image formats: PNG 8/16, EXR half/float, TIFF 8/16 (`glaze export --format`)
- colour-space conversion applied on the way out per map (`--color-space`)
- target layouts, file naming, channel packing and normals for `generic`, `unity`,
  `unreal`, `gltf` and `usd` (`glaze export --target`)
- the glTF JSON and USD USDA material descriptions and `glaze import`
- the export manifest
- an honest list of what is not covered

## Honesty and verification

Glaze writes files in these layouts and its own tests read the image bytes and parse the
material files back with independent libraries (`exr`, `png`, `tiff`, `serde_json`) and
with Glaze's own reader. **Glaze was not opened in real Unity, Unreal Engine or a USD
hosting tool in this environment.** Those applications were not available on the Linux
cloud VM, so compatibility inside those engines is not verified. The layouts and channel
packing below are documented assumptions based on common conventions; check them in your
engine and set the texture import settings (sRGB/linear, normal convention, channel
roles) by hand.

## `glaze export`

```text
glaze export [OPTIONS] --out <OUT> <FILE>
  --out <DIR>                    Output folder for exported maps and manifest.json
  --target <TARGET>              generic | unity | unreal | gltf | usd [default: generic]
  --format <FORMAT>              png8 | png16 | exr-half | exr-float | tiff8 | tiff16 [default: png8]
  --color-space <MODE>           auto | linear | srgb [default: auto]
  --size <N>                     Square map size in pixels, 64..=4096 (default: project resolution)
  --maps <LIST>                  Comma separated subset of basecolor,height,normal,roughness,metallic,ao,orm [default: all]
  --material                     Write the portable material description (glTF .gltf JSON; USD always writes .usda)
  --normal <opengl|directx>      Normal convention for the generic target [default: opengl]
  --json                         Print the export report (eval/export timings and manifest) as JSON
```

Format aliases: `exr` is `exr-half`, `tiff`/`tif` is `tiff8`, `png` is `png8`.

`glaze export` evaluates the project once at `--size`, writes the target files and
`manifest.json`, and does **not** write `preview_tiled.png` or `preview_lit.png` and does
not need a GPU. The editor Export panel writes the same target files and manifest, and
can additionally write the tiled and lit previews.

Examples:

```bash
glaze export examples/materials/engine_trim.glaze --out out/engine_unity --target unity --format png8
glaze export examples/materials/engine_trim.glaze --out out/engine_ue --target unreal --format png16
glaze export examples/materials/engine_trim.glaze --out out/engine_gltf --target gltf --format png16 --material
glaze export examples/materials/engine_trim.glaze --out out/engine_usd --target usd --format png8 --material
glaze export examples/materials/engine_trim.glaze --out out/engine_exr --format exr-float --color-space linear --maps height,normal,roughness
glaze import out/engine_gltf/Engine_Trim.gltf --out out/engine_starter.glaze
```

## Image formats

| Format id | Container | Bit depth / sample type | Channels |
|---|---|---|---|
| `png8` | PNG | 8-bit unsigned | gray (1), RGB (3), RGBA (4 only for the Unity mask map) |
| `png16` | PNG | 16-bit unsigned big-endian | gray (1), RGB (3), RGBA (4 only for the Unity mask map) |
| `exr-half` (`exr`) | OpenEXR | IEEE half (`float16`) | `Y` (1), `R,G,B` (3), `R,G,B,A` (4 for mask map) |
| `exr-float` | OpenEXR | IEEE float (`float32`) | `Y` (1), `R,G,B` (3), `R,G,B,A` (4 for mask map) |
| `tiff8` (`tiff`) | TIFF, uncompressed little-endian | 8-bit unsigned | gray, RGB, RGBA for mask map |
| `tiff16` | TIFF, uncompressed little-endian | 16-bit unsigned | gray, RGB, RGBA for mask map |

All maps are written at the same chosen format and bit depth: `png16` writes base colour
as 16-bit RGB too (the old `render` path still writes base colour as 8-bit RGB).
EXR grayscale maps use one channel named `Y`; colour maps use `R`,`G`,`B`; the Unity mask
map uses `R`,`G`,`B`,`A`. EXR files are written with the `exr` crate (1.74). TIFF files
are plain uncompressed strips written with the `tiff` crate (0.11). Encoded bytes are
deterministic for equal inputs (asserted in the tests for every format).

## Colour space

Glaze stores authored base colour already sRGB-encoded; all data maps (height, normal,
roughness, metallic, AO, ORM) are stored linear in memory. The export step converts per
map:

- `--color-space auto` (default, what engines expect):
  - **basecolor** → sRGB (no numeric change: Glaze base colour is already sRGB-encoded)
  - **ao** → sRGB (encoded from linear with the IEC 61966-2-1 curve)
  - **height, normal, roughness, metallic, orm** → linear (no numeric change)
- `--color-space linear`: every selected map is exported linear. Base colour is decoded
  sRGB → linear; data maps are unchanged.
- `--color-space srgb`: every selected map is exported sRGB-encoded. Linear data maps are
  encoded linear → sRGB; base colour is unchanged.

The sRGB transfer functions used are the standard piecewise sRGB curve
(`linear_to_srgb` / `srgb_to_linear` in `glaze-core::interchange`); tests pin known values
(0.5 linear → 0.7353569 sRGB; 0.5 sRGB → 0.21404114 linear) and round-trip tolerance.

The legacy `glaze render` path is **not** changed by this: it still writes `ao.png` as
linear 8/16-bit gray and keeps its manifest and 8-bit PNG bytes byte-identical to v0.4.0
(two presets are pinned by FNV-1a hash in `crates/glaze-core/tests/v050_export.rs`).
`ao.png` from `glaze render` therefore differs in encoding from AO written by the new
interchange path; use `glaze export` for engine-bound maps.

The PNG, TIFF and EXR files have no embedded ICC/colour-space profile. The colour-space
choice is recorded per file in `manifest.json` and in the material descriptions; set the
corresponding import colour space in your engine.

## Targets: naming and channel packing

`<Name>` is the material name reduced to ASCII letters, digits and underscores with
spaces/punctuation collapsed to `_` and existing case preserved (for example
`Engine Trim` → `Engine_Trim`). `<name>` in the glTF/USD rows is the same slug. File
extensions follow `--format`.

Selected maps are respected as follows: a target writes its core file only when at least
one of the source maps it needs is selected. Individual `roughness`, `metallic` and `ao`
files are also written when those keys are explicitly selected.

### `generic`

Canonical names, one file per selected map:

| Map key | File | Channels | Normal convention | Default colour space |
|---|---|---|---|---|
| basecolor | `basecolor.<ext>` | RGB | — | sRGB |
| height | `height.<ext>` | gray | — | linear |
| normal | `normal.<ext>` | RGB | `--normal` (OpenGL default) | linear |
| roughness | `roughness.<ext>` | gray | — | linear |
| metallic | `metallic.<ext>` | gray | — | linear |
| ao | `ao.<ext>` | gray | — | sRGB (auto) |
| orm | `orm.<ext>` | RGB: R=AO, G=roughness, B=metallic | — | linear |

### `unity`

Assumption: Unity URP/HDRP naming (`T_<Name>_<Role>`) with an HDRP-style packed mask
map. Unity has no single mask layout that includes height, so height is written as a
separate texture. Set texture roles and import flags by hand.

| Role | File | Written when | Channels / packing | Colour space | Normal |
|---|---|---|---|---|---|
| basecolor | `T_<Name>_BaseColor.<ext>` | basecolor selected | RGB | sRGB | — |
| normal | `T_<Name>_Normal.<ext>` | normal selected | RGB | linear | OpenGL (green up) |
| height | `T_<Name>_Height.<ext>` | height selected | gray | linear | — |
| orm | `T_<Name>_ORM.<ext>` | orm selected | RGB: R=AO, G=roughness, B=metallic | linear | — |
| mask | `T_<Name>_MaskMap.<ext>` | roughness, metallic or ao selected | **RGBA: R=metallic, G=AO, B=detail mask (0), A=smoothness (1 − roughness)** | linear | — |
| individual | `T_<Name>_Roughness`, `_Metallic`, `_AO`.<ext> | each map explicitly selected | gray | AO sRGB (auto), others linear | — |

The packed `MaskMap` is the HDRP layout (R metallic, G ambient occlusion, B detail mask,
A smoothness). URP's mask map uses the same channel roles for metallic/occlusion/detail/
smoothness; height is not part of it and is written separately as `_Height`. The mask is
packed from the linear map values, so it stays linear even though standalone `_AO` uses
the default sRGB encoding.

### `unreal`

Assumption: Unreal's common `_BC` / `_N` / `_ORM` texture naming, with a DirectX
(green-down) normal map and linear ORM. No `.uasset` or material instance is generated.

| Role | File | Written when | Channels / packing | Colour space | Normal |
|---|---|---|---|---|---|
| basecolor | `T_<Name>_BC.<ext>` | basecolor selected | RGB | sRGB | — |
| normal | `T_<Name>_N.<ext>` | normal selected | RGB, green flipped vs OpenGL | linear | DirectX (green down) |
| height | `T_<Name>_H.<ext>` | height selected | gray | linear | — |
| orm | `T_<Name>_ORM.<ext>` | roughness, metallic, ao or orm selected | RGB: R=AO, G=roughness, B=metallic | linear | — |
| individual | `T_<Name>_Roughness`, `_Metallic`, `_AO`.<ext> | each map explicitly selected | gray | AO sRGB (auto), others linear | — |

### `gltf`

Assumption: glTF 2.0 metallic-roughness texture set. OpenGL normals (green up) as glTF
expects. The ORM file matches the glTF occlusion (R) plus metallic-roughness (G roughness,
B metallic) packing, so one texture serves both.

| Role | File | Written when | Channels / packing | Colour space | Normal |
|---|---|---|---|---|---|
| basecolor | `<name>_baseColor.<ext>` | basecolor selected | RGB | sRGB | — |
| normal | `<name>_normal.<ext>` | normal selected | RGB | linear | OpenGL |
| height | `<name>_height.<ext>` | height selected | gray | linear | — |
| orm | `<name>_orm.<ext>` | roughness, metallic, ao or orm selected | RGB: R=occlusion, G=roughness, B=metallic | linear | — |
| individual | `<name>_roughness`, `_metallic`, `_ao`.<ext> | each explicitly selected | gray | AO sRGB (auto), others linear | — |
| material | `<name>.gltf` | `--material` | glTF 2.0 JSON description | — | — |
| binary | `<name>.glb` | `--glb` | glTF 2.0 binary with embedded PNG maps and one swatch quad | — | — |

With `--material`, `<name>.gltf` contains `asset` (`version: "2.0"`, generator),
`scene`/`scenes`/`nodes` (one empty node named after the material), `materials` (one
material with name, `pbrMetallicRoughness` factors 1.0 and `baseColorTexture` /
`metallicRoughnessTexture`, `normalTexture`, `occlusionTexture`), `textures`, `images`
(relative `uri` values matching the exported files), `samplers`, and an `extras.glaze`
block documenting the normal convention, ORM packing and colour spaces. It contains **no
mesh geometry** and no cameras/lights.

With `--glb` (MCP `glb: true`, editor Export toggle when the target is glTF), Glaze also
writes `<name>.glb`: a glTF 2.0 binary container whose JSON chunk references one embedded
buffer. The selected PNG maps are stored as image buffer views (`mimeType: image/png`)
with textures wired into the material's `baseColorTexture`, `normalTexture`,
`metallicRoughnessTexture` and `occlusionTexture`. The mesh is a single unit quad
(`<name>_swatch`; positions, normals, UVs and six indices) so viewers show the material.
GLB embedding supports PNG8 and PNG16 maps only; other formats return a usage error and
write nothing. The GLB is listed in `manifest.json` and batch reports with role `glb`.
The container is parsed by Glaze's tests; it is not opened in external glTF viewers here.

### `usd`

`--target usd` always writes an ASCII `<name>.usda` material description (with or
without `--material`) plus the selected textures. It is a `UsdPreviewSurface` material
that references the textures by relative path in the same folder:

- `def Material "<Name>"` with `def Shader "PreviewSurface"` (`info:id = "UsdPreviewSurface"`)
- a `UsdPrimvarReader_float2` (`uvReader`, `inputs:varname = "st"`)
- `UsdUVTexture` shaders: `baseColorTexture` (`sourceColorSpace = "sRGB"`,
  `inputs:diffuseColor.connect`), `normalTexture` (`raw`), `ormTexture` (`raw`, outputs
  `r`/`g`/`b` connected to `occlusion`/`roughness`/`metallic`), `heightTexture` (`raw`,
  written when height is selected and not connected to UsdPreviewSurface, which has no
  height input), and `roughTexture`/`metalTexture`/`aoTexture` when those individual maps
  are selected.
- default scalar inputs: `diffuseColor = (1, 1, 1)`, `roughness = 1`, `metallic = 0`,
  `occlusion = 1`, `useSpecularWorkflow = 0`.

Texture files use `<name>_baseColor`, `_normal`, `_height`, `_orm`, `_roughness`,
`_metallic`, `_ao` with the same channel content and colour spaces as the glTF target.
The USDA has no geometry stage and was parsed by Glaze's reader and checked as text; it
was not opened in a USD tool.

## Material description and `glaze import`

`glaze import <FILE> --out <PROJECT> [--name <NAME>] [--json]` reads a Glaze-written
`.gltf` (JSON) or `.usda` (ASCII) material description back and creates a valid `.glaze`
project (512 px, format v5) with:

- the imported material name (or `--name`),
- a project description that records the source format, material name, texture URIs for
  base colour, normal, ORM and height, and the factors (base colour, metallic, roughness,
  normal scale, occlusion strength),
- `image` nodes for every recorded texture reference (since v2.5.0): each path is
  resolved against the description file folder, base colour uses `color_space=srgb` and
  data maps use `color_space=linear`; the nodes feed the `material` node directly and a
  packed ORM texture is unpacked through a `channel_split` node (R = AO, G = roughness,
  B = metallic). Missing required maps fall back to `uniform` constants, so the imported
  material validates and evaluates instead of being an inert starter graph.

`--json` prints the parsed `MaterialDescription` (`name`, `source_format`, texture
fields, factors, notes). The reader supports the Glaze-generated glTF/USD fields above;
it is not a general glTF or USD importer for arbitrary third-party files (no binary
`.glb`, no USD crate; texture files are read through the `image` node at evaluation time,
with PNG/TIFF/EXR decoding only).

Round trip coverage: `crates/glaze-core/tests/v050_export.rs` exports glTF with
`--material` and USD, parses both back, compares name and texture references, creates
starter projects and validates them; `crates/glaze-cli/tests/cli_integration.rs` and the
MCP tool test do the same through the real CLI and MCP tools. The two formats can parse
each other's material name/texture roles, not convert one file into the other.

## Export manifest

Every target export writes `manifest.json` with `format: "glaze-export"`, `version: 1`,
`generator`, `target`, `material`, `material_file`, `resolution`, `seed`,
`normal_convention`, `color_space`, `image_format`, `sample_type`, `files` (each with
`role`, `file`, `channels`, `bit_depth`, `color_space`, `width`, `height`, `fnv1a64` of
the bytes) and `assumptions` (the target assumptions listed above). Selectable map names
are `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm` (the same seven
canonical keys as the legacy path).

## Editor Export panel

`glaze-app`'s **Export interchange** panel has destination, target, format, colour space,
map size, normal convention, material and GLB checkboxes (GLB only for the glTF target), map checkboxes and previews, plus a live
**Files to write** list computed from the same naming rules as the CLI (tested against
real exports). `--view export` opens it; `editor-export.png` (brick_wall) and
`editor-export-panel.png` (engine_trim) are captured by the showcase script and CI under
Xvfb with Mesa llvmpipe.

## The `engine_trim` preset

`examples/materials/engine_trim.glaze` is the v0.5.0 export-oriented preset: a layered
stack (brushed alloy base with map splitter, burnt-orange chipped paint layer masked by
edge wear, multiply cavity grime layer) and a post chain (post levels, sharpen, AO,
colour grade, tonemap, map splitter). It validates, tiles seamlessly and is exported and
checked against every target (`generic`, `unity`, `unreal`, `gltf`, `usd`) in the core
tests and showcase.

## Not covered

- No decals, no baked lighting, no lightmaps, no AO baking beyond Glaze's procedural
  `ao_from_height`/`ambient_occlusion` nodes.
- No shader graph generation, no Unity Shader Graph, no Unreal Material Graph or material
  instance/`.uasset`, no USD shading variants beyond a simple `UsdPreviewSurface`.
- No FBX, OBJ, rig, camera, animation, multi-material or general scene geometry export.
  The glTF JSON file has an empty node and no mesh; the optional GLB has a single swatch
  quad only; the USD file has no geometry.
- No channel-packing editor for arbitrary custom packed maps. GLB export covers PNG maps
  only and has no subdivided preview mesh or glTF material-variant generator.
- No texture import-setting automation (mipmaps, compression, sRGB flags, wrapping) in
  Unity, Unreal or USD hosts; set them manually.
- No embedded colour profiles in PNG/TIFF/EXR and no separate occlusion-only glTF chunk:
  occlusion shares the ORM texture's R channel.
- No verification in real Unity, Unreal Engine or USD tools; no claim of drop-in
  compatibility beyond the documented layouts and the files Glaze itself reads back.
- No general third-party `.gltf`/`.glb`/`.usda` import, no texture image decoding on
  import, and no node graph reconstruction from imported textures.
- No multi-material, UDIM, texture arrays, virtual textures, KTX2/Basis or DDS output.
- `glaze export` does not render lit or tiled previews and needs no GPU.

## One-click engine presets (v1.6.0)

`glaze preset <file> --out DIR --preset unity|unreal|gltf [--size N] [--name NAME]`,
the export dialog **Engine presets** buttons (1024, 2048, 4096) and MCP
`glaze_export_preset` write exactly these files plus `preset.json`:

| Preset | Base colour (sRGB RGB) | Normal | Packed ORM (linear RGB) |
|---|---|---|---|
| Unity | `T_<Name>_BaseColor.png` | `T_<Name>_Normal.png`, OpenGL (green up) | `T_<Name>_ORM.png`: R=AO, G=roughness, B=metallic |
| Unreal | `T_<Name>_BC.png` | `T_<Name>_N.png`, DirectX (green down) | `T_<Name>_ORM.png`: R=AO, G=roughness, B=metallic |
| glTF | `<name>_baseColor.png` | `<name>_normal.png`, OpenGL | `<name>_orm.png`: R=occlusion, G=roughness, B=metallic |

`preset.json` records `preset`, `material`, `resolution`, `normal_convention`,
`files` (file, role, channels, color_space, size), `notes` and `memory_path`.
The export dialog writes into `<destination>/<preset>/`; the CLI writes into `--out`.
The presets are texture sets, not Unity materials, Unreal `.uasset` files or glTF
meshes. Unity's HDRP MaskMap (R=metallic, G=AO, B=detail, A=smoothness) is not
repacked; split ORM by hand if a project uses HDRP's mask layout.

Sizes 2048 and 4096 call `evaluate_auto`, which uses streaming evaluation and drops
intermediate node outputs; 4096 still materialises the seven final maps, tiled
preview buffers and PNG encoding. On memory-limited machines use `--size 2048` or
lower. Presets are PNG only (base colour and ORM 8-bit, normal 8-bit); the general
`glaze export` path remains available for 16-bit PNG, EXR and TIFF.

## Channel sets (v1.6.0)

`glaze channels <file> --out DIR` and MCP `glaze_export_channels` export the resolved
channel set. Loose output:

- `basecolor.png` (sRGB RGB, 8-bit)
- `roughness.png`, `metallic.png`, `height.png`, `normal.png`, `ao.png`, `orm.png`
  (linear; data channels use `--bit-depth 8|16`; normal uses the selected convention)
- `channels.json` with format `glaze-channels`, version 1, material, resolution,
  normal convention, data depth and each file's channel description

`--packed` writes one stored (uncompressed) `<Name>_channels.zip` with CRC32
containing the same eight entries and writes no loose files. Channel source labels
(`material node`, `channel node`, `generated from height`) are returned by the CLI
`--json` output and shown in the editor Channels panel.

## Tiled 4096 path

For large outputs Glaze uses the existing streaming evaluator at 2048 px and above:
it evaluates node waves and releases intermediate images that no later node needs,
pinning only the material/Channel inputs. It is bit-identical to full evaluation
and is shared by `glaze render`, `glaze export`, `glaze preset`, `glaze channels`
and the editor export dialog. It is not tile-based output: the final seven maps are
held at full resolution before PNG encoding, so a heavy 21-node preset at 4096 can
need several GiB. There is no separate tiled file writer; reduce `--size` on a
memory-limited machine. See [PERFORMANCE.md](PERFORMANCE.md) for the measured 4K run.

## Displaced mesh export (v1.7.0)

`glaze_render::mesh` exports the preview mesh with height-channel displacement and the
material's texture maps:

- **OBJ:** `<Name>.obj`, `<Name>.mtl`, `basecolor.png`, `normal.png`, `orm.png`.
- **glTF 2.0:** `<Name>.gltf`, `<Name>.bin`, `basecolor.png`, `normal.png`, `orm.png`. The
  PBR material embeds `baseColorTexture` (sRGB), `normalTexture` (OpenGL convention),
  `metallicRoughnessTexture` and `occlusionTexture` sharing `orm.png` (R=AO,
  G=roughness, B=metallic). DirectX normals are converted to OpenGL for glTF.

Geometry is upright model space; the sphere and cube are centred on the origin, the
plane lies in XY facing +Z, and UVs cover 0..2. `displacement` (0..=2), `midlevel`
(0..=1) and `density` (8..=160) control the relief; densities above 160 are rejected.
The normal map is the material's normal map, not re-baked from the displaced mesh.

From the editor, use **Export OBJ** or **Export glTF** in the 3D preview controls. From
the CLI use `glaze mesh`; from MCP use `glaze_export_mesh`. Mesh export needs no GPU.

## 2D map preview and reusable presets (v1.8.0)

The 3D preview centre tab shows the seven exported maps (basecolor, height, normal,
roughness, metallic, AO, ORM) as a 2D grid next to the 3D render. **Hide 2D maps** /
**Show 2D maps** toggles the grid and **1x1** / **2x2** switches between a single tile and
a tiled preview. The grid uses the same evaluated maps as the export set at the preview
resolution; it is a preview, not an extra export.

**Reusable presets** (`glaze-preset` v1, `.glazepreset`) save a complete material or a
graph branch and apply it to another project from the editor **Presets** panel or
`glaze reuse`. They are separate from export presets (`glaze preset`, Unity/Unreal/glTF
layouts) and from preset packs. See [REUSE.md](REUSE.md).

## v2.3.0 engine presets and displaced mesh

`glaze preset` and MCP `glaze_export_preset` write real per-engine layouts and `preset.json` (fields `engine`, `normal_flips_green`, `packing`, `files`, optional `mesh`):

| Preset | Maps | Normal convention | Packing |
| --- | --- | --- | --- |
| Unreal | `T_<Name>_BC.png` (sRGB), `T_<Name>_N.png`, `T_<Name>_ORM.png` | DirectX, green flipped | ORM: R=AO, G=roughness, B=metallic |
| Unity | `T_<Name>_BaseColor.png` (sRGB), `T_<Name>_Normal.png`, `T_<Name>_MetallicSmoothness.png` (RGBA), `T_<Name>_AO.png` | OpenGL | MetallicSmoothness: R=metallic, G=AO, B=detail 0.5, A=1-roughness (URP R/A and HDRP MaskMap) |
| glTF | `<name>_baseColor.png` (sRGB), `<name>_normal.png`, `<name>_orm.png` | OpenGL | ORM: R=occlusion, G=roughness, B=metallic |

By default each preset also exports the displaced mesh as OBJ + MTL next to the maps through `export_mesh_obj` and records it in `preset.json` via `attach_preset_mesh` (`--no-mesh` or MCP `mesh=false` skips it; `--mesh sphere|plane|cube`, `--displacement`, `--density` control the mesh). The editor Export dialog shows the file list, green-flip note, manifest and displaced-mesh toggle. Presets still do not create engine material assets or shaders; Unreal/Unity/glTF outputs are file layouts and manifest fields validated by tests and parsers, not opened inside the engines here.

## v2.4.0 texture-set bake (PNG + tiled EXR)

`glaze bake <file.glaze> --out DIR` (MCP `glaze_bake_texture_set`, batch `bake` fields) bakes the five standard PBR maps from the evaluated material graph:

| Map | PNG | EXR | Notes |
| --- | --- | --- | --- |
| `basecolor` | 8-bit RGB, lossless | half-float RGB | sRGB/interchange colour space defaults |
| `normal` | 8-bit RGB, lossless | half-float RGB | OpenGL default; `--normal directx` flips green |
| `roughness` | 8-bit gray, lossless | half-float gray | linear |
| `metalness` | 8-bit gray, lossless | half-float gray | linear |
| `ao` | 8-bit gray, lossless | half-float gray | interchange colour space defaults |

Sizes are 256, 512, 1024 and 2048 px (presets `draft`, `game`, `hero`, `film`); formats are `png`, `exr` or `both` (default). EXR files are written by the `exr` crate with its default `FAST_LOSSLESS` encoding: half-float channels in 64x64 tile blocks with lossless RLE compression. `bake.json` lists every file with width, height, channels, bit depth, real byte size, FNV-1a 64-bit hash and the measured `eval_ms`, `encode_ms`, `total_ms` and `total_bytes`. Bakes are deterministic for the same project and request.

Limits: this texture-set bake writes the evaluated material in its own UV space; it has no cage, high-to-low projection, UV unwrap, lighting bake or FBX / `.sbs` / `.sbsar` import. Use `glaze bake-mesh` (v2.5.0, below) to rasterise the five maps into an existing OBJ mesh UV layout with padding, island dilation, per-face tangent normals, measured coverage and an optional low-poly cage; FBX is still not supported.

## v2.5.0: channel pack export (packed map)

A project with an enabled `channel_pack` (format v5) also exports the packed map
through every existing export target. When the channel pack is enabled, CLI
`glaze export`, MCP `glaze_export_interchange`, batch jobs, queue jobs and the
editor Export panel add the map key `packed` to the selected maps
automatically; `packed` can also be requested explicitly with `--maps packed`
and is rejected with a clear error when the project has no enabled pack.

| Target | Packed file name | Channels | Colour space |
| --- | --- | --- | --- |
| `generic` | `packed.<ext>` | RGBA | linear (raw quantised values) |
| `unity` | `T_<Name>_Packed.<ext>` | RGBA | linear |
| `unreal` | `T_<Name>_Packed.<ext>` | RGBA | linear |
| `gltf` | `<name>_packed.<ext>` | RGBA | linear |
| `usd` | `<name>_packed.<ext>` | RGBA | linear |

The output uses the export `--format` (PNG 8/16, EXR half/float, TIFF 8/16) and
records `role: "packed"` in `manifest.json`. Channel values are already
quantised to the pack's saved `bit_depth` (8 or 16) before export. The
`glaze channel-pack` command and MCP `glaze_render_channel_pack` write the packed
map directly as an RGBA PNG at the saved bit depth (8 or 16) with optional
per-channel overrides.

## v2.9.0: streamed export

- `glaze export` and MCP `glaze_export_interchange` at 2048 px and above on CPU use streamed evaluation.
  Generic PNG 8/16-bit targets are written row by row by `export_target_streamed` with the same bytes and
  `manifest.json` as `export_target`; Unity, Unreal and glTF presets use `export_preset_streamed`.
- `--spill-dir DIR` (or `GLAZE_SPILL_DIR`) selects the spill folder. `--json` memory reports include
  `spill_bytes_written` and `peak_spill_bytes`; the per-run spill subfolder is removed after export.

## v3.0.0: threads and incremental export

- `glaze export --threads N` (or global `--threads`, `GLAZE_THREADS`) sets the CPU pool for parallel graph
  branches inside one export job; independent branches merge deterministically and every PNG map equals the
  serial render.
- The disk incremental node cache reuses unchanged branches on a re-export after a parameter edit; loaded node
  outputs are raw `f32` samples, so maps stay byte-identical to a fresh render. `export --json` reports
  `memory.threads_used`, `cache_hits`, `cache_misses`, `cache_hit_ms` and `cache_store_ms`.
- `glaze cache info` shows the incremental cache beside the image cache, `glaze cache clear` clears both, and
  `GLAZE_INCREMENTAL_CACHE=0` disables the node cache for fresh timings.

## Named export presets (v3.5.0)

`.glaze` format v6 stores named export presets inside the project document. Each preset records `name`, `target` (`generic`, `unity`, `unreal`, `gltf`, `usd`), `format` (`png8`, `png16`, `exr-half`, `exr-float`, `tiff8`, `tiff16`), `bit_depth`, `size` (64..=4096), `maps` (a non-empty subset of `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`) and `normal_convention` (`opengl`, `directx`). Naming and channel packing come from the target, exactly like `glaze export --target`.

Validation is strict: names are 1..=60 characters without edge whitespace and unique (case-insensitive), target and format must be canonical names, `bit_depth` must equal the format depth, maps must be known, non-empty and unique, size must be 64..=4096, and the normal convention must be `opengl` or `directx`.

```sh
glaze export-preset list PROJECT.glaze [--json]
glaze export-preset save PROJECT.glaze --name "Unity 2K" --target unity --format png16 --size 2048   --maps basecolor,normal,roughness --normal opengl [--bit-depth 16] [--json]
glaze export-preset apply PROJECT.glaze --name "Unity 2K" [--out DIR] [--json]
glaze export-preset remove PROJECT.glaze --name "Unity 2K" [--json]
```

- `save` validates and upserts a preset by name, then saves the project as format v6. `remove` deletes it and saves. `list` prints or returns every preset.
- `apply` evaluates the project at the preset size and runs the real target export with the preset target, format, maps and normal convention (plus the portable material file for `gltf` and `usd`). The default `--out` folder is `out/export-preset/<preset-slug>`.
- Format v6 adds `export_presets` and is a lossless migration from v1-v5: older files load in memory as v6 with an empty preset list and keep their graphs, layers, groups, animation and channel pack. A file that declares presets with version < 6 is rejected by validation.
- MCP: `glaze_list_export_presets`, `glaze_save_export_preset`, `glaze_apply_export_preset` and `glaze_remove_export_preset`.
- Editor: the Export dialog has an **Export presets** section with a dropdown, **Save preset...** (name entry, inline validation error, saved notice) and **Delete**. Applying a preset sets target, format, size, normal convention, map selection and bit depth in the dialog. Every state is covered and controls are keyboard reachable.
- Tests cover round trip, migration, strict validation, apply through all five targets and byte-identical reruns.
