# Glaze tutorials

Four short, copy-pasteable lessons. Commands assume the `glaze` binary is on PATH and you start in the Glaze repository root (or replace example paths with your own). No GPU is needed for maps, exports, library, batch or migration; lit previews use wgpu and work on Mesa llvmpipe.

## Tutorial 1: Your first material in five minutes

1. Create a project from a built-in preset and inspect it.

   ```sh
   mkdir -p work && cd work
   glaze new --preset marble --out marble.glaze
   glaze info marble.glaze
   glaze validate marble.glaze
   ```

   `info` shows node/connection counts and the resolution (512). `validate` exits 0 and prints no errors.

2. Draw the graph and browse the nodes that built it.

   ```sh
   glaze graph marble.glaze --format png --output marble_graph.png
   glaze nodes --search noise
   ```

3. Render the seven maps with previews.

   ```sh
   glaze render marble.glaze --out out/marble --size 1024 --preview-size 768
   ```

   Open `out/marble/preview_lit.png` and `preview_tiled.png`. `out/marble/manifest.json` lists every map with its FNV-1a hash.

4. Check the edges tile and export for an engine.

   ```sh
   glaze tile-check marble.glaze
   glaze export marble.glaze --out out/gltf --target gltf --format png16 --material
   ```

Tutorial 2 adds layers and post-processing.

## Tutorial 2: Layers, masks and engine export

1. Inspect the layered preset `engine_trim` (created in v0.5.0 for export checks).

   ```sh
   glaze layer list ../examples/materials/engine_trim.glaze
   glaze info ../examples/materials/engine_trim.glaze
   ```

2. Render it once as legacy maps and once for glTF.

   ```sh
   glaze render ../examples/materials/engine_trim.glaze --out out/trim-maps --size 512
   glaze export ../examples/materials/engine_trim.glaze --out out/trim-gltf --target gltf --format png16 --material
   ```

   The glTF folder holds 16-bit PNG maps and a `.gltf` material description with `assumptions` recorded in `manifest.json`. Unity, Unreal and USD targets follow [EXPORT.md](EXPORT.md).

3. Add a layer to your own project and edit its blend settings.

   ```sh
   cp ../examples/materials/painted_metal.glaze paint.glaze
   glaze layer add paint.glaze --material paint_material --mode overlay --opacity 0.8
   glaze layer list paint.glaze
   glaze validate paint.glaze
   ```

4. Render, compare the manifest hashes with the unmodified project, and undo by removing the layer.

   ```sh
   glaze render paint.glaze --out out/paint --size 256 --no-previews
   glaze layer remove paint.glaze --id <layer-id-from-list>
   glaze validate paint.glaze
   ```

## Tutorial 3: Groups, plugins and the library

1. Create a group from nodes in a copy of a preset, list groups and expand it back to check equivalence.

   ```sh
   cp ../examples/materials/brick_wall.glaze group_demo.glaze
   glaze nodes --json | head -c 400
   glaze groups list ../examples/materials/terrain_material.glaze
   glaze groups list group_demo.glaze
   ```

   `terrain_material` reuses one `stone_base` group twice; `glaze graph` on it shows the two group instances.

2. Validate and install the shipped example plugin, then list it and render a graph that uses it.

   ```sh
   glaze plugins validate ../plugins/plugin_checker_tile.json
   glaze plugins install ../plugins/plugin_checker_tile.json
   glaze plugins list
   glaze nodes --search plugin_checker_tile
   ```

   Plugins are plain JSON specs composed from built-in nodes with numeric parameter expressions. No native code loads. A bad spec is rejected with a reason and skipped. Use `glaze plugins remove cudic_checker_tile` to undo.

3. Scan the library, rate a preset, export and re-import a portable pack.

   ```sh
   glaze library scan ../examples/library
   glaze library list --query marble
   glaze library rate preset:marble --stars 5 --favourite
   glaze library list --favourite --min-stars 5 --json
   glaze library thumbnails --size 128
   glaze library pack-export preset:marble preset:brick_wall --out pack/
   glaze library pack-import pack/ --into imported/
   glaze validate imported/marble.glaze
   ```

   Ratings and thumbnails live in your library cache (default `.glaze-library/`), not in the source projects. See [LIBRARY.md](LIBRARY.md) and [PLUGINS.md](PLUGINS.md).

## Tutorial 4: Migrate old projects and run a resumable batch

1. Migrate the shipped v1 fixture and confirm it matches its v3 counterpart.

   ```sh
   glaze migrate ../examples/migrations/brick_wall_v1.glaze --out brick_v3.glaze --json
   glaze validate brick_v3.glaze
   glaze render ../examples/migrations/brick_wall_v1.glaze --out out/from-v1 --size 128 --no-previews
   glaze render brick_v3.glaze --out out/from-v3 --size 128 --no-previews
   diff out/from-v1/manifest.json out/from-v3/manifest.json || true
   ```

   The only differences are output paths; every per-file `fnv1a64` is identical. See [MIGRATION.md](MIGRATION.md).

2. Validate and run the three-job example batch with two workers, progress lines and per-job logs.

   ```sh
   glaze batch validate ../examples/batch/jobs.json
   glaze batch run ../examples/batch/jobs.json --jobs 2 --progress --logs batch-logs
   cat batch-logs/job1.log
   ```

   `batch-report.json` is written next to the job file. Job output paths resolve relative to the job file folder.

3. Resume: run the same command with `--resume`. Finished `ok` jobs whose output files still exist are skipped and marked `resumed`.

   ```sh
   glaze batch run ../examples/batch/jobs.json --jobs 2 --resume --no-logs
   ```

4. Run the benchmark suite and inspect the committed baseline.

   ```sh
   bash ../scripts/benchmark.sh --check
   bash ../scripts/benchmark.sh --4k
   cat ../benchmarks/baseline.json ../benchmarks/4k.json
   ```

   The output labels the renderer as hardware GPU or software rasteriser. On this VM it is llvmpipe software Vulkan. Numbers are single runs; see [BENCHMARKS.md](BENCHMARKS.md).
