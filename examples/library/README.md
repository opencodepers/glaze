# Library example materials

These `.glaze` files are generated demo data. They come from built-in Glaze presets
with resolution 256 so a first library scan has real projects to find:

- `brick_sample.glaze` from `brick_wall`
- `painted_metal_sample.glaze` from `painted_metal`
- `wood_sample.glaze` from `wood_planks`
- `terrain_sample.glaze` from `terrain_material` (contains the `stone_base` group)

Regenerate them from the repository root with:

```sh
./scripts/build-library-examples.sh examples/library
```

They are not hand-authored materials, and scanning them never modifies them.
