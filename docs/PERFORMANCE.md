# Performance on the benchmark VM

All numbers in this file were measured on the Freebuff cloud VM that built Glaze v0.1.0, v0.2.0, v0.3.0, v0.4.0 and v0.5.0. **The VM has no hardware GPU.** wgpu ran on Mesa llvmpipe, a software rasteriser on the CPU. None of these numbers are hardware GPU numbers, and they must not be quoted as such.

The numbers below are from a 2 vCPU VM with 3.8 GiB RAM and no root (the Xvfb and Mesa libraries were unpacked into a local prefix). The editor was run under Xvfb (`1280x800x24`) with llvmpipe on the same machine.

## Machine

| Item | Value |
|---|---|
| Environment | Freebuff cloud VM |
| OS / kernel | Ubuntu 24.04.5 LTS, Linux 7.0.0-38-generic |
| CPU | 2 vCPU, Intel Xeon E-2386G @ 3.50 GHz (`lscpu` inside the VM) |
| RAM | 3.8 GiB total (3.4 GiB available during the run) |
| GPU | none; software rasteriser only |
| wgpu adapter | `llvmpipe (LLVM 17.0.6, 256 bits)` |
| wgpu backend / device type | Vulkan / Cpu |
| Vulkan ICD | Mesa lavapipe (`libvulkan_lvp.so`, extracted locally because the VM has no root/apt) |
| Display | none; wgpu renders offscreen, no X11 or Wayland involved |
| Toolchain | rustc 1.100.1, release profile (`opt-level = 3`, thin LTO, `codegen-units = 1`, `strip = true`) |
| Benchmark date | 2026-12-19 |

Reproduce with:

```bash
source /path/to/vkenv.sh   # sets VK_ICD_FILENAMES / VK_DRIVER_FILES for lavapipe
./scripts/bench.sh         # target/release/glaze bench --size 512,1024 --preview-size 768
./scripts/bench.sh --json  # same measurement, JSON output
```

## v1.1.0: parallel graph evaluation inside one job (CPU; benchmark VM)

Measured on benchmark VM `358t8yl4um` (observed 4 vCPU Intel Xeon E-2386G @ 3.50 GHz, 7.8 GiB RAM, no GPU) on 2026-12-20 with release `glaze` 1.1.0 (`cargo build --release -p glaze-cli --locked`) and `glaze render --no-previews` (CPU evaluation plus PNG encoding and writes; wall time is the whole process). Each row is three runs per thread count; numbers are CPU evaluation milliseconds parsed from the render report, with the range and median shown. `GLAZE_EVAL_THREADS=1` forces serial evaluation; `4` uses four CPU threads for independent graph nodes.

| Preset | Size | 1 thread eval (ms) | 4 threads eval (ms) | 4-thread range (ms) |
|---|---:|---:|---:|---:|
| `brick_wall` | 1024 | 1,310 median (1,300–1,380) | 960 median | 920–1,060 |
| `engine_trim` | 1024 | 3,640 median (3,380–3,650) | 1,890 median | 1,860–1,930 |
| `enamel_paint` | 4096 | 28,810 (one run) | 28,800 (one run) | — |

`engine_trim` has two independent material branches, so four threads cut its measured 1024 px CPU evaluation from a 3,640 ms median to 1,890 ms on this VM. `brick_wall` has fewer wide branches and measured 1,310 ms to 960 ms. The six-node `enamel_paint` graph is mostly a serial chain: at 4096 px four threads measured 28,800 ms CPU evaluation and 32,388 ms wall time against 28,810 ms and 32,369 ms with one thread. These are single-machine measurements on a shared VM, not a guarantee for other graphs or machines; no comparison with another tool is made.

## v0.5.0: export interchange (CPU; same VM)

Measured on the same Freebuff cloud VM on 2026-12-19 with the release profile (`cargo build --release --locked`) and the same Mesa llvmpipe software Vulkan adapter `llvmpipe (LLVM 17.0.6, 256 bits)`, backend Vulkan, device type Cpu (named exactly as in the older tables; **no hardware GPU**). `glaze export` itself is CPU only and does not touch wgpu; the adapter name is recorded for continuity with the editor and lit preview numbers.

### Interchange export wall time (`glaze export`, `engine_trim`, 512 px)

Single warmed-up runs of the whole release process, measured with Python `time.perf_counter` around `./target/release/glaze export examples/materials/engine_trim.glaze --size 512 --out <dir> --json <target/format options>`. `eval` and `export` are the process's own reported seconds; the wall time includes startup and argument parsing. Output size is the total bytes of all files in the output folder including `manifest.json` (one material file when applicable).

| Target / format / options | Eval (ms) | Export encode + write (ms) | Wall time (ms) | Files | Output (KiB) |
|---|---:|---:|---:|---:|---:|
| unity / png8 | 458 | 30 | 497 | 8 | 1779 |
| unity / png16 | 462 | 41 | 513 | 8 | 5770 |
| unreal / png8 | 455 | 22 | 485 | 7 | 1414 |
| gltf / png16 / `--material` | 455 | 29 | 493 | 7 | 4623 |
| usd / png8 / `--material` | 456 | 21 | 486 | 7 | 1417 |
| generic / png16 | 458 | 29 | 496 | 7 | 4621 |
| generic / exr-half | 456 | 24 | 490 | 7 | 3916 |
| generic / exr-float | 459 | 38 | 507 | 7 | 12438 |
| generic / tiff8 | 466 | 20 | 496 | 7 | 3332 |
| generic / tiff16 | 461 | 23 | 493 | 7 | 6660 |

All rows evaluate the same 41-node `engine_trim` layered material, so evaluation (about 455–466 ms, single-threaded) dominates; target-specific packing, colour-space conversion, EXR/TIFF/PNG encoding and writes take about 20–41 ms at 512 px on this VM. `unity / png8` writes 8 files because the selected `roughness`, `metallic` and `ao` maps also produce individual textures beside the packed mask; `unreal` and the glTF/USD/generic rows write 7 texture files, and the USD row's material file is included in the count (files column excludes `manifest.json`). EXR float output is the largest at about 12.1 MiB because it stores 32-bit float samples for all seven maps.

### What is not measured for v0.5.0

- No timing inside Unity, Unreal Engine or a USD host: those applications were not available on this VM, so import time and visual results there are not measured or claimed.
- Only the `engine_trim` preset at 512 px was timed for interchange export; other presets, 1024/2048/4096 px, `--maps` subsets, the editor Export panel and `glaze import` were not benchmarked. The legacy `glaze render` timings below were not re-run on the v0.5.0 binary.
- Each row is one warmed-up run on a shared 2 vCPU VM, not a distribution.
- No new editor frame timing was measured for the Export interchange panel; the v0.4.0 editor numbers below remain the latest editor measurements.

## v0.4.0: post-processing and material layers (software Vulkan)

Measured on the same VM on 2026-12-19 with the release profile (`cargo build --release --locked`) and the Mesa llvmpipe adapter `llvmpipe (LLVM 17.0.6, 256 bits)` (Vulkan, Cpu). All timings here are **software Vulkan (CPU)**; there is no hardware GPU in this VM. The editor was verified only under Xvfb on Linux.

### New layered presets: evaluation and lit preview (`glaze bench`)

`glaze bench --presets painted_metal,layered_stone_wall,laminated_floor --size 256,512,1024 --preview-size 320 --json` (single warmed-up run per cell):

| Preset | Nodes / connections / layers | Map size | Eval (ms) | Lit preview 320² on llvmpipe (ms) |
|---|---:|---:|---:|---:|
| painted_metal | 41 / 52 / 2 | 256 | 110 | 27 |
| painted_metal | 41 / 52 / 2 | 512 | 458 | 38 |
| painted_metal | 41 / 52 / 2 | 1024 | 2114 | 81 |
| layered_stone_wall | 27 / 37 / 1 | 256 | 64 | 58 |
| layered_stone_wall | 27 / 37 / 1 | 512 | 280 | 42 |
| layered_stone_wall | 27 / 37 / 1 | 1024 | 1397 | 82 |
| laminated_floor | 38 / 46 / 2 | 256 | 54 | 38 |
| laminated_floor | 38 / 46 / 2 | 512 | 220 | 36 |
| laminated_floor | 38 / 46 / 2 | 1024 | 1048 | 83 |

`painted_metal` is the heaviest of the three at every size: its 41 nodes include two layered material graphs, post levels/sharpen/AO/tonemap nodes, and a `map_splitter`. `layered_stone_wall` includes two pavement generators, edge wear and the height-blended lapped layer; `laminated_floor` includes the plank/grain base and two box-blurred lacquer/sheen layers. The 320² lit preview timings are single runs on the software rasteriser and vary by several milliseconds between runs; the 256² stone row (58 ms) ran slower than its 512² row (42 ms), which shows the single-run noise. All evaluation and layer blending is single-threaded.

### Export wall time (`glaze render`, v0.4.0 presets)

Wall-clock time of the whole process including startup, evaluation, layer blending, PNG encoding and disk writes (Python `time.perf_counter` around the release binary), map size 512:

| Preset | Command | Maps | Previews | Wall time (ms) |
|---|---|---|---:|---:|
| painted_metal | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 515 |
| painted_metal | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 592 |
| layered_stone_wall | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 376 |
| layered_stone_wall | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 428 |
| laminated_floor | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 306 |
| laminated_floor | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 460 |

### Editor frame time under Xvfb (1280x800 window, llvmpipe)

Measured with the release `glaze-app` binary, automated run (`--size 1280x800 --frames 10`, no screenshot), reading `avg_update_ms` from the smoke line. The value is the average `update()` time over the rendered frames, including the first-frame preview evaluation and 320² llvmpipe lit preview, on the software Vulkan adapter. The layers and post views use the layered `painted_metal` preset:

| Run | Frames | Average update (ms) |
|---|---:|---:|
| `--preset painted_metal --view open` | 10 | 15.41 |
| `--preset painted_metal --view layers` (last layer selected, layers panel) | 10 | 15.78 |
| `--preset painted_metal --view post` (`base_ao` post node selected) | 10 | 15.26 |

These are higher than the single-layer v0.3.0 presets because `painted_metal` evaluates 41 nodes and blends two layers for its preview; the editor still evaluates previews at up to 256 px and renders the lit preview at 320 px. This is a software-rasteriser measurement, not a hardware GPU frame rate.

### What is not measured for v0.4.0

- No hardware GPU, no macOS or Windows timing and no 4096 px run were measured. The editor was run only under Xvfb on Linux with llvmpipe.
- Only the three new v0.4.0 presets were benchmarked. The older nine presets are unchanged; their v0.2.0/v0.3.0 numbers lower in this file were not re-run on the v0.4.0 binary.
- Individual layer and post node costs (for example box blur at 1024 px or layer blend alone) were not tabulated separately; the preset totals include them.
- Each cell is a single warmed-up run, not a statistical distribution.

## v0.3.0: masks, generators and scattering (software Vulkan)

Measured on the same VM on 2026-12-19 with the release profile (`cargo build --release --locked`) and the Mesa llvmpipe adapter `llvmpipe (LLVM 17.0.6, 256 bits)` (Vulkan, Cpu). All timings here are **software Vulkan (CPU)**; there is no hardware GPU in this VM. The editor was verified only under Xvfb on Linux.

### New presets: evaluation and lit preview (`glaze bench`)

`glaze bench --presets worn_pavement,terrazzo_tiles,deco_starburst --size 256,512,1024 --preview-size 320 --json` (single warmed-up run per cell):

| Preset | Nodes / connections | Map size | Eval (ms) | Lit preview 320² on llvmpipe (ms) |
|---|---:|---:|---:|---:|
| worn_pavement | 17 / 28 | 256 | 46 | 32 |
| worn_pavement | 17 / 28 | 512 | 194 | 45 |
| worn_pavement | 17 / 28 | 1024 | 945 | 105 |
| terrazzo_tiles | 12 / 20 | 256 | 34 | 24 |
| terrazzo_tiles | 12 / 20 | 512 | 130 | 34 |
| terrazzo_tiles | 12 / 20 | 1024 | 572 | 84 |
| deco_starburst | 13 / 20 | 256 | 13 | 26 |
| deco_starburst | 13 / 20 | 512 | 61 | 37 |
| deco_starburst | 13 / 20 | 1024 | 319 | 82 |

The mask-heavy `worn_pavement` preset is the most expensive of the three at every size: its `edge_wear` and `cavity` nodes use wrapped Gaussian blurs and the pavement generator is a per-pixel Voronoi search. `terrazzo_tiles` includes the tile generator and scatter points; `deco_starburst` is the cheapest because its masks are closed-form. All evaluation is single-threaded.

### Export wall time (`glaze render`, v0.3.0 presets)

Wall-clock time of the whole process including startup, evaluation, PNG encoding and disk writes (Python `time.perf_counter` around the release binary), map size 512:

| Preset | Command | Maps | Previews | Wall time (ms) |
|---|---|---|---:|---:|
| worn_pavement | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 251 |
| worn_pavement | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 342 |
| terrazzo_tiles | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 193 |
| terrazzo_tiles | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 278 |
| deco_starburst | `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 122 |
| deco_starburst | `glaze render --size 512` | 7 PNG + tiled preview + manifest | lit 768² | 209 |

### Editor frame time under Xvfb (1280x800 window, llvmpipe)

Measured with the release `glaze-app` binary, automated run (`--size 1280x800 --frames 10`, no screenshot), reading `avg_update_ms` from the smoke line. The value is the average `update()` time over the rendered frames, including the first-frame 256 px preview evaluation and 320² llvmpipe lit preview, on the software Vulkan adapter:

| Run | Frames | Average update (ms) |
|---|---:|---:|
| `--preset worn_pavement --view open` | 10 | 8.77 |
| `--preset terrazzo_tiles --view open` | 10 | 8.15 |
| `--preset deco_starburst --view open` | 10 | 5.80 |

### What is not measured for v0.3.0

- No hardware GPU, no macOS or Windows timing and no 4096 px run were measured. The editor was run only under Xvfb on Linux with llvmpipe.
- Only the three new presets were benchmarked for v0.3.0. The six older presets are unchanged; their v0.2.0 numbers lower in this file were not re-run on the v0.3.0 binary.
- Individual node-level timings (for example `distance` at 1024 px or `scatter_splines` at high line counts) were not tabulated separately; the preset totals above include them.
- Each cell is a single warmed-up run, not a statistical distribution.

## v0.2.0: editor, graph evaluation and export (software Vulkan)

Measured on the same VM on 2026-12-19 with the release profile (`cargo build --release --locked`) and the Mesa llvmpipe adapter `llvmpipe (LLVM 17.0.6, 256 bits)` (Vulkan, Cpu). All timings here are **software Vulkan (CPU)**; there is no hardware GPU in this VM. The editor was verified only under Xvfb on Linux.

### Graph evaluation and lit preview (`glaze bench`)

`glaze bench --presets brick_wall --size 256,512 --preview-size 320 --json` (single warmed-up run per cell, brick_wall has 21 nodes / 29 connections):

| Map size | Eval (ms) | Lit preview 320² on llvmpipe (ms) |
|---|---:|---:|
| 256 | 66 | 28 |
| 512 | 271 | 50 |

These are the sizes the editor uses for live previews (eval at up to 256 px, lit preview at 320 px) and a CLI-quality size for comparison.

### Editor frame time under Xvfb (1280x800 window, llvmpipe)

Measured with the release `glaze-app` binary, automated run (`--size 1280x800`, no screenshot), reading `avg_update_ms` from the smoke line. The value is the average `update()` time (UI layout/paint plus preview refresh when the graph changed) over the rendered frames, on the software Vulkan adapter:

| Run | Frames | Average update (ms) |
|---|---:|---:|
| `--preset brick_wall --view open` | 10 | 10.47 |
| `--preset brick_wall --view open` | 30 | 3.73 |
| `--preset brick_wall --view edit` (node added, connected, value edited) | 10 | 10.43 |

The 10-frame runs include the first-frame preview refresh: the 256 px brick_wall graph evaluation (66 ms) and the 320² wgpu lit preview render on llvmpipe (28 ms) happen in one frame. The 30-frame average shows steady-state frames without preview changes at 3.73 ms on llvmpipe. A graph or parameter change triggers a fresh preview refresh, so interaction on this VM costs roughly the eval + lit preview time above per change (about 0.1 s for brick_wall) plus frame time. This is a software-rasteriser measurement, not a hardware GPU frame rate.

### Export wall time (`glaze render`, brick_wall)

Wall-clock time of the whole process including startup, evaluation, PNG encoding and disk writes (measured with Python `time.perf_counter` around the release binary):

| Command | Maps | Previews | Wall time (ms) |
|---|---|---:|---:|
| `glaze render --size 256 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 85 |
| `glaze render --size 512 --no-previews` | 7 PNG + tiled preview + manifest | no lit | 313 |
| `glaze render --size 256 --preview-size 320` | 7 PNG + tiled preview + manifest | lit 320² | 125 |
| `glaze render --size 512` (CLI default preview 768) | 7 PNG + tiled preview + manifest | lit 768² | 379 |

The export dialog uses the same `glaze_core` evaluation and export path; its lit preview uses the same wgpu shader. It adds map selection and an output folder, and shows the measured elapsed time of the export it ran.

### What is not measured for v0.2.0

- No hardware GPU frame time, no real macOS or Windows editor run and no input-latency benchmark. The editor's interactive feel on real hardware is not claimed.
- Drag, pan and zoom interaction timing was not benchmarked separately; they only repaint the egui canvas and do not trigger preview evaluation until a node or parameter actually changes.
- Only `brick_wall` was measured for the editor and export table; the other presets have not been re-timed for v0.2.0.

## Method

`glaze bench` first evaluates one preset at 64 px and renders one 64 px lit preview to warm up wgpu and the CPU code paths. Then, for each preset and map size, it measures:

- **eval (ms)** — `evaluate(project, Some(size))`: full graph evaluation on one CPU thread, producing the seven floating-point map buffers in memory. No PNG encoding and no disk I/O are included.
- **lit preview (ms)** — `render_lit_preview(maps, OpenGL, 768, 768)`: upload maps to wgpu, render the 2×2 tiled PBR studio shader offscreen on llvmpipe at 768×768, and read the RGBA image back to CPU memory. PNG encoding and file writes are not included.

Each cell is a single run after warm-up. Timings are rounded to 1 ms in the table below and come from one run; expect a few percent variation between runs on a shared 2 vCPU VM.

## Results: evaluation and lit preview

Lit preview size 768×768, wgpu on llvmpipe (software Vulkan, CPU).

| Preset | Map size | Nodes / connections | Eval (ms) | Lit preview 768² (ms) |
|---|---:|---:|---:|---:|
| brick_wall | 512 | 21 / 29 | 325 | 63 |
| brick_wall | 1024 | 21 / 29 | 1143 | 140 |
| wood_planks | 512 | 20 / 25 | 315 | 53 |
| wood_planks | 1024 | 20 / 25 | 1327 | 100 |
| rusted_metal | 512 | 28 / 41 | 471 | 62 |
| rusted_metal | 1024 | 28 / 41 | 1718 | 124 |
| concrete | 512 | 21 / 24 | 262 | 65 |
| concrete | 1024 | 21 / 24 | 998 | 105 |
| fabric_weave | 512 | 17 / 20 | 133 | 63 |
| fabric_weave | 1024 | 17 / 20 | 514 | 114 |
| cobblestone | 512 | 21 / 27 | 211 | 63 |
| cobblestone | 1024 | 21 / 27 | 851 | 109 |

Observations from these numbers:

- Evaluation scales a little worse than linearly with pixel count (about 4× time for 4× pixels, plus cache pressure). It is single-threaded; the VM has 2 vCPUs and Glaze uses one of them for evaluation.
- The most expensive preset is `rusted_metal` (28 nodes, fBm/turbulence/Voronoi, panel warps); the cheapest is `fabric_weave` (17 nodes, mostly waves and blends).
- A 512 px map set evaluates in 0.13–0.47 s and a 1024 px set in 0.51–1.72 s on this VM. A full showcase build (6 presets × 512 px maps, 768 px lit preview, graph PNG, PNG encoding and disk writes) completed well within the five-minute command limit in the final run.
- The lit preview at 768² takes 53–140 ms on the llvmpipe software rasteriser, including texture upload and readback. This is not a hardware GPU measurement; a real GPU would behave differently and was not available.

### Larger maps

A single-run check of `brick_wall` at 2048 px on the same VM:

| Preset | Map size | Eval (ms) | Lit preview 64² (ms) |
|---|---:|---:|---:|
| brick_wall | 2048 | 5488 | 436 |

A 2048 px `brick_wall` evaluation took 5.5 seconds on one CPU thread; a 2048 px export is usable for final maps but is not interactive on this VM. Memory grows with map size (seven float RGBA/gray buffers plus per-node intermediates; a 2048² RGBA f32 buffer is 64 MiB).

## What is not measured

- No hardware GPU performance (Vulkan, Metal or DX12 on real GPUs) was measured or is claimed.
- No macOS or Windows timings; those platforms were built only in GitHub Actions.
- PNG encoding, file I/O, SVG/PNG graph drawing, MCP round trips and CLI startup are outside the benchmark table. They are small relative to evaluation for typical presets but are not tabulated here.
- No statistical distribution (median, percentiles) was collected; the table is one warmed-up run per cell.
- No 4096 px benchmark. 4096 maps are allowed by the format and CLI but are expected to be slow and memory-heavy on this VM.

## Honest limits

- All numbers come from a shared 2 vCPU cloud VM with software Vulkan (`llvmpipe`). They show what a CPU-only headless machine can do; they say nothing about hardware GPU acceleration.
- Results depend on CPU load from other tenants, compiler version and crate versions. Rebuild with the locked `Cargo.lock` for comparable numbers.
- Performance work (multi-threaded evaluation, optional GPU compute) is on the after-v1.0.0 list, not part of v0.2.0 or v1.0.0.


## v1.0.0 measured benchmark and 4K target

The public benchmark suite (`scripts/benchmark.sh`, committed results in `benchmarks/`) measured Glaze 1.0.0 release builds on VM `358t8yl4um` (observed 4 vCPU Intel Xeon E-2386G, 7.8 GiB RAM, no GPU; wgpu adapter `llvmpipe`, software rasteriser). Full tables and the CI gate are in [BENCHMARKS.md](BENCHMARKS.md).

- CPU evaluation (single-threaded) and 128 px lit preview (llvmpipe software Vulkan), single runs: `brick_wall` 512 px 337 ms eval / 45 ms preview, 1024 px 966 ms / 98 ms; `engine_trim` 512 px 451 ms / 38 ms, 1024 px 2,485 ms / 104 ms.
- 4K target: `enamel_paint` (6 nodes) at 4096x4096, seven maps plus 2x2 tiled preview, about 85 MB output: 16.40 s CPU evaluation, 20,171 ms total wall time. `brick_wall` (21 nodes) at 4096 was killed by OOM on the 7.8 GiB VM and is not reported as a completed run.
- Multi-threaded evaluation inside one job and a GPU compute path for map generation did **not** ship in v1.0.0; both are on the after-v1.0.0 list in [ROADMAP.md](ROADMAP.md). Batch parallelism still comes from independent jobs (`--jobs N`); the v0.7.0 4-job timing table in [BATCH.md](BATCH.md) remains valid for the unchanged worker scheduler.
- No hardware GPU, macOS or Windows timing and no comparison with another tool is claimed.

## v1.3.0 memory-aware 4K run

One real run of the v1.3.0 release build on VM `kfmwklmh6q` (observed 4 vCPU AMD Ryzen 7 3800X, 15 GiB visible RAM, no GPU; wgpu adapter not used because `--no-previews` was passed):

- `glaze render examples/materials/brick_wall.glaze --out /tmp/bw4k --size 4096 --no-previews`: completed (exit 0) in **31.88 s CPU evaluation** / **35,420 ms wall** (wall from shell timestamps, includes process start, PNG encoding and 2x2 tiled preview). Peak RSS was **about 4.6 GiB** (polled `/proc/<pid>/status` `VmHWM` every 50 ms; 4,752,948 KiB observed), measured with memory-aware streaming active.
- That is a single run on a different, larger VM than the 7.8 GiB v1.0.0 machine (`358t8yl4um`) where `brick_wall` 4K was killed by OOM; it is not a head-to-head comparison with the full-retention evaluator. The older v1.1.0 numbers on `358t8yl4um` above were not remeasured for v1.3.0.
- Streaming releases intermediate node outputs, but the seven final maps, the 2x2 tiled preview and PNG encoding still materialise at 4K, so memory stays in the multi-gigabyte range for heavy presets.

## Incremental evaluation measured in v1.5.0

`scripts/bench_incremental.sh 512 7` on VM `m9cf4vpg13` (Intel Xeon E-2386G, 4 CPU
threads, release build, no GPU involved), 2026-12-21: a 50-node graph with twelve
noise/blur/levels branches and a blend chain, 512 px, editing one uniform roughness
value. Median of 7 runs: full evaluation **141.59 ms**, incremental pass **27.35 ms**
(48 of 50 nodes reused, 2 recomputed), **5.18x** on this graph and VM. Committed JSON:
[`benchmarks/incremental-v1.5.0.json`](../benchmarks/incremental-v1.5.0.json). See
[EVALUATION.md](EVALUATION.md) for method, cache keys and limits. This is not a general
speedup claim.

## 3D preview and 4096 preset measured in v1.6.0

`scripts/bench_v160.sh` on the GitHub Actions Ubuntu runner `ip-10-0-139-54`
(Intel Xeon 6975P-C, 4 logical CPUs, Linux 7.0.0-1021-aws x86_64, wgpu adapter
`llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware
GPU), 2026-12-21, release build:

- `engine_trim` 3D preview (sphere, studio, 256 px maps, 768 px PNG), 3 runs:
  3.5981 s first run (includes wgpu adapter/device init), then 0.1598 s and 0.1547 s;
  median **0.1598 s** = 0.0751 s CPU evaluation + 0.0809 s wgpu render. The editor
  evaluates at 256 px and renders at 420x420 on a background worker, so these
  numbers bound one worker job, not UI latency.
- `engine_trim` Unity preset at 4096 px, 1 run: **56.9635 s** total = 55.634 s
  streaming evaluation + 1.3295 s export; 4 files, 33,763,925 bytes; memory path
  `streaming evaluation (intermediates released)`.

Committed in [`benchmarks/preview3d-v1.6.0.json`](../benchmarks/preview3d-v1.6.0.json);
see [BENCHMARKS.md](BENCHMARKS.md) for the table and limits. Single graph, single
runner, software Vulkan: this is not a hardware GPU claim.

## Displacement, animation, mesh export and batch measured in v1.7.0

`scripts/bench_v170.sh`, GitHub Actions Ubuntu runner `ip-10-0-130-65` (Intel(R) Xeon(R) 6975P-C, 4 logical CPUs, Linux-7.0.0-1021-aws-x86_64-with-glibc2.43, wgpu adapter `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware GPU), measured 2026-12-21T17:34:35Z in a release build:

- Displaced 3D preview (`examples/materials/brick_wall.glaze`, plane mesh, displacement 0.08, midlevel 0.5, density 64, 256 px maps to a 512 px PNG, studio environment), 3 runs: 3.3023 s, 0.1147 s, 0.1165 s; **median 0.1165 s** = 0.0436 s CPU evaluation + 0.0726 s wgpu render (the first run includes wgpu adapter/device initialisation).
- Reference 3D preview (`examples/materials/engine_trim.glaze`, sphere mesh, no displacement, 256 px maps to a 768 px PNG), 2 runs: 0.1622 s, 0.1618 s; median 0.1620 s.
- Animation, PNG frames only (`glaze animate`, 12 frames at 24 fps over 4.0 s, 384 px): **0.787 s total** = 0.2252 s evaluation + 0.5603 s render; 0.0656 s per frame; PNG sequence under frames/.
- Animation, PNG + MP4 + GIF (all 24 frames at 24 fps, 384 px, ffmpeg): **1.8098 s total** = 0.4450 s evaluation + 1.1330 s render; 0.0754 s per frame; MP4 12,955 B, GIF 309,363 B, 2 files.
- Displaced mesh export (`examples/materials/engine_trim.glaze`, sphere mesh, displacement 0.08, midlevel 0.5, density 48, 512 px maps, OBJ and glTF in one run): 0.3571 s; 4,753 vertices and 9,216 triangles per file; 7 files, 2,097,540 B.
- Batch (TOML, 4 materials, unity preset, 512 px, basecolor/normal/orm, 2 workers): 0.7932 s wall; 4/4 jobs ok, 0 failed; 4,603,306 B output.

Committed in [`benchmarks/v170.json`](../benchmarks/v170.json); see [BENCHMARKS.md](BENCHMARKS.md) for limits. Single graph per row, shared CI runner, llvmpipe software Vulkan for wgpu: this is not a hardware GPU claim.

## Curve/path evaluation, 2D map set and reusable presets measured in v1.8.0

`scripts/bench_v180.sh`, release build, CPU only (no wgpu device). Measured 2026-12-22T04:26:47Z on GitHub Actions Ubuntu runner `runnervmee2he` (AMD EPYC 7763 64-Core Processor, 4 logical CPUs, `Linux-7.0.0-1024-azure-x86_64-with-glibc2.43`), release build:

- Curve/path node evaluation (`examples/materials/curve_paths.glaze`, 13 nodes using `curve_gradient`, `spline_warp`, `shape_path` and `tile_sampler`, 512 px), 3 runs: 755.45 ms, 737.41 ms, 738.45 ms; **median 738.45 ms (0.7384 s)**.
- 2D exported map set (`curve_paths`, 256 px, seven maps plus manifest, no lit previews), 3 runs: 0.2025 s, 0.2235 s, 0.2024 s wall; **median 0.2025 s**; 9 files, 972,937 B.
- Reusable preset save (`Curve Paths Tile`, 5,192 B), 3 runs: 0.0030 s, 0.0030 s, 0.0034 s; **median 0.0030 s**.
- Reusable preset apply (`Curve Paths Tile` replacing `enamel_paint.glaze`, 13 nodes and 15 connections), 3 runs: 0.0030 s, 0.0032 s, 0.0029 s; **median 0.0030 s**.

Committed in [`benchmarks/v180.json`](../benchmarks/v180.json); see [BENCHMARKS.md](BENCHMARKS.md) for limits. CPU-only measurements; no wgpu device is used.

## v1.9.0: optional GPU compute path against the CPU path (same machine)

Measured with `scripts/bench_v190.sh` (release build, 2 runs per cell) on host
`p025s2ywg0`: AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs visible,
`Linux-7.0.0-38-generic-x86_64-with-glibc2.39`, measured 2026-12-22T05:29:48Z. wgpu
adapter: `llvmpipe (LLVM 17.0.6, 256 bits)` (Vulkan, device type `Cpu`, driver llvmpipe,
Mesa 24.0.5-1ubuntu1) — a **software rasteriser**; the host has no GPU hardware. Values
are `passes[0].ms` from `glaze eval <graph> --size N --device cpu|gpu --json`. Committed
in [`benchmarks/v190.json`](../benchmarks/v190.json); table and raw runs in
[BENCHMARKS.md](BENCHMARKS.md).

- `enamel_paint`: CPU 610.78 ms vs GPU (software) 1071.06 ms at 1024 px; 4032.92 ms vs
  5475.42 ms at 2048 px.
- `marble`: 635.31 vs 954.45 ms at 1024 px; 3880.46 vs 5615.94 ms at 2048 px.
- `velvet`: 757.62 vs 1277.05 ms at 1024 px; 4146.15 vs 5761.57 ms at 2048 px.
- `animated_ceramic` (example): 512.13 vs 915.56 ms at 1024 px; 2564.07 vs 3901.89 ms at
  2048 px.

On this software adapter the GPU compute path is slower than the CPU path in every cell
(GPU/CPU 1.36x to 1.79x). That is why `Auto` keeps the CPU path when only a software
adapter exists; `Gpu` still runs the software adapter and labels it `software: true`.
No hardware GPU timing is claimed. GPU maps match the CPU maps within max absolute float
difference 1e-5 and max 8-bit difference 1/255 (observed 1.19e-7 and 0/255).


## v2.0.0: packs, group editing and the render queue on `p025s2ywg0` (software Vulkan, no hardware GPU)

Measured in a release build on host `p025s2ywg0` (AMD Ryzen 7 3800X, 4 logical CPUs, Linux
7.0.0, Mesa llvmpipe software Vulkan), wall-clock CLI time including process start, 3 runs
per row (`benchmarks/v200.json`, script `scripts/bench_v200.sh`):

| Measurement | Median | Detail |
| --- | --- | --- |
| Queue run, 4 jobs at 128 px | 71.221 ms | 4 ok, 0 failed, 314,195 bytes output, 6 ms export |
| Queue resume, 4 jobs | 2.259 ms | 4 jobs reused, outputs intact |
| Queue status | 1.858 ms | 4 jobs read from state |
| Pack install (`studio`) | 4.591 ms | 4 entries including 1 plugin spec |
| Pack list | 1.529 ms | 1 pack |
| Pack disable | 1.541 ms | state file write |
| Pack remove | 1.975 ms | single run |
| Group rename (`terrain_material`) | 1.598 ms | load, validate, save |
| Group dissolve (`terrain_material`) | 1.875 ms | 2 instances flattened, validate, save |

These paths are CPU-only, so no GPU is involved; the VM has no hardware GPU, and all
numbers are from software/CPU execution only. Small commands are dominated by process
start; no hardware-GPU or other-machine claim is made. Editor screenshot capture and UI
smoke tests used Mesa llvmpipe (software Vulkan) on the same VM.


## v2.1.0: distributed queue, pack verification and peak memory (VM `p025s2ywg0`)

VM `p025s2ywg0`: AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, Linux
7.0.0-38-generic x86_64, no hardware GPU (llvmpipe software Vulkan). Release build,
3 runs per case, measured 2026-12-22 by `scripts/bench_v210.py`; peak memory is Linux
`ru_maxrss` per measured command. Saved in [`benchmarks/v210.json`](../benchmarks/v210.json).

Wrote benchmarks/v210.json

| Benchmark | Command | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | --- | ---: | --- | ---: | --- |
| queue_sequential | `glaze queue run examples/queue/jobs.json --json` | 69.099 | 70.463, 69.099, 65.099 | 18.8 | 4 ok, 0 worker(s), 0/0 tiles |
| queue_1_worker | `glaze queue run examples/queue/jobs.json --workers 1 --json` | 98.280 | 85.677, 103.709, 98.280 | 18.7 | 4 ok, 1 worker(s), 16/16 tiles |
| queue_2_workers | `glaze queue run examples/queue/jobs.json --workers 2 --json` | 89.279 | 89.279, 99.516, 88.798 | 18.8 | 4 ok, 2 worker(s), 16/16 tiles |
| queue_resume_2_workers | `glaze queue run examples/queue/jobs.json --workers 2 --resume --json` | 3.735 | 3.393, 3.735, 3.872 | 18.8 | 4 ok, 0 worker(s), 0/0 tiles |
| packs_verify | `glaze packs verify examples/packs/studio --json` | 5.220 | 5.593, 4.898, 5.220 | 18.8 | valid=True, 8 files |

VM `p025s2ywg0`: 4 logical CPUs (AMD Ryzen 7 3800X 8-Core Processor), kernel 7.0.0-38-generic, no hardware GPU (llvmpipe software Vulkan).

### What the numbers mean and do not mean

- The one-worker and two-worker rows ran the same four-job 128 px set (16 pixel tiles)
  and both completed 4/4 jobs. Real wall times: 1 worker median 98.280 ms, 2 workers
  median 89.279 ms. The work per job is tiny, so process startup dominates; this is not a
  claim of linear speedup.
- Sequential `glaze queue run` (no `--workers`) takes 69.099 ms on the same set because
  it avoids spawning worker processes and sending tile pixels over a socket.
- Resume after the 2-worker run took 3.735 ms and reused all 4 ok jobs.
- `glaze packs verify examples/packs/studio` took 5.220 ms and reported 8 files valid.
- Peak RSS was 18.8 MB across all cases. No hardware GPU was available; the queue and
  CLI paths are CPU-only. No other-machine or competitor claims are made.

## v2.2.0: queue security, scripting and volumetric nodes (VM `p025s2ywg0`, software Vulkan, no hardware GPU)

Measured 2026-12-22 with `scripts/bench_v220.sh` (release build, 3 runs per case, fresh helper process per run, peak RSS from `getrusage(RUSAGE_CHILDREN).ru_maxrss`), on VM `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, machine x86_64, no hardware GPU; wgpu software adapter llvmpipe where the editor/preview is used). Committed in [`benchmarks/v220.json`](../benchmarks/v220.json).

| Case | Description | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | --- | ---: | --- | ---: | --- |
| `queue_sequential` | 4 jobs at 128 px, sequential | 57.321 | 57.644, 56.453, 57.321 | 18.9 | 4 ok |
| `queue_1_worker` | 4 jobs, 1 local worker, 16 px tiles | 106.301 | 99.845, 107.253, 106.301 | 19.0 | 4 ok, 16/16 tiles |
| `queue_2_workers` | 4 jobs, 2 local workers, 16 px tiles | 86.529 | 85.370, 86.529, 86.779 | 18.9 | 4 ok, 16/16 tiles |
| `queue_resume_2_workers` | Resume after 2-worker run | 3.335 | 3.532, 3.335, 3.281 | 19.0 | 4 ok, 0 tiles |
| `queue_tls_secret_2_workers` | 4 jobs, 2 workers, TLS + shared secret | 139.686 | 133.532, 139.686, 145.779 | 18.9 | 4 ok, 16/16 tiles |
| `packs_verify` | Verify `examples/packs/studio` | 4.749 | 4.973, 4.749, 4.643 | 18.9 | valid, 8 files |
| `render_scripted_cells` | `v220_scripted_cells.glaze`, 256 px CPU, all 7 maps, no preview | 188.551 | 188.551, 165.156, 189.162 | 45.0 | 9 files, 485,523 B |
| `render_volumetric` | `v220_volumetric.glaze`, 256 px CPU, all 7 maps, no preview | 331.183 | 371.067, 330.903, 331.183 | 30.3 | 9 files, 406,300 B |

Notes and limits: all numbers are wall-clock on this VM only; no hardware-GPU, other-machine or competitor claims are made. Workers evaluate the material and return tile pixels, so a small 4-job queue is slower with 1 worker and with TLS+secret than sequential; resume is fast because it reuses finished state. The two render rows are separate 256 px materials and are not a speed comparison. The TLS+secret row uses a generated self-signed certificate and the secret is redacted in the committed JSON. No hardware GPU was available.

## v2.3.0: mesh AO, filters, engine presets and queue hardening (VM `goooxv2034`, software Vulkan, no hardware GPU)

Measured with `scripts/bench_v230.sh` / `scripts/bench_v230.py` in a release build, 3 runs per case, on VM `goooxv2034` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU, llvmpipe software Vulkan). All numbers are wall-clock on this VM only; no hardware-GPU or other-machine claim is made, and no speedup over any other tool is claimed.

| Case | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | ---: | --- | ---: | --- |
| `mesh_ao_bake_64` | 115.341 | 167.892, 105.555, 115.341 | 19.0 | 105 vertices, 128 triangles, 64 rays, 47,695 B |
| `mesh_ao_bake_256` | 108.042 | 98.430, 108.042, 128.573 | 19.0 | 105 vertices, 128 triangles, 256 rays, 47,643 B |
| `render_v230_filters` | 85.995 | 107.161, 85.995, 79.484 | 36.4 | 7 maps + previews, 9 files, 391,851 B |
| `render_v230_mesh_bake` | 150.505 | 150.317, 158.843, 150.505 | 29.4 | 9 files, 311,903 B |
| `preset_unreal_mesh_256` | 177.196 | 171.243, 191.182, 177.196 | 22.8 | 3 maps + OBJ/MTL, 9 files, 1,034,421 B |
| `preset_unity_mesh_256` | 177.375 | 177.375, 162.504, 196.393 | 22.7 | 4 maps + OBJ/MTL, 10 files, 1,058,546 B |
| `preset_gltf_mesh_256` | 198.553 | 188.103, 199.061, 198.553 | 22.4 | 3 maps + OBJ/MTL, 9 files, 1,034,826 B |
| `queue_priority_sequential` | 90.116 | 81.384, 90.116, 97.428 | 19.0 | 4 ok |
| `queue_drain_2_workers` | 247.269 | 236.667, 266.753, 247.269 | 28.8 | 4 ok, 2 workers stopped, 16/16 tiles |

The 64-ray and 256-ray mesh AO rows are within run-to-run noise on this small 105-vertex/128-triangle mesh and are not a speed comparison; the first 64-ray run includes cold file cache. Render rows use 256 px CPU evaluation, all seven maps, no lit preview. Preset rows include `preset.json` and the displaced OBJ + MTL mesh (4,753 vertices, 9,216 triangles). The drain row uses worker heartbeats, a 5000 ms stale-worker timeout and stops its workers at the end. JSON is committed in `benchmarks/v230.json`.

## v2.4.0: texture-set bake and queue auth token/TLS (VM `nei3k2ikg0`, no hardware GPU)

Measured with `scripts/bench_v240.sh` / `scripts/bench_v240.py` in a release build, on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU, llvmpipe software Vulkan). All numbers are wall-clock on this VM only; no hardware-GPU or other-machine claim is made. Every row runs in its own fresh helper process so peak RSS is per row. Bakes use `examples/materials/enamel_paint.glaze` and write five lossless PNGs + five half-float EXR files (64x64 tile blocks, RLE `FAST_LOSSLESS`) + `bake.json` at `--format both`. `eval_ms` and `encode_ms` come from the bake report of the last run and are not medians; `median_wall_ms` includes process start, graph load, evaluation, encoding and disk writes. Runs: 5 for 256 and 512 px, 3 for 1024 px and 2 for 2048 px (2048 px runs about 6.7 s each).

| Case | Runs | Wall ms (runs) | Median wall ms | Peak RSS MB | eval / encode ms | Map bytes (files) | Manifest B |
| --- | ---: | --- | ---: | ---: | --- | ---: | ---: |
| `bake_256_draft` | 5 | 93.983, 84.616, 96.647, 112.676, 45.764 | 93.983 | 21.9 | 25.7 / 15.5 | 1,016,660 (10) | 4,445 |
| `bake_512_game` | 5 | 244.038, 280.914, 248.370, 258.701, 214.252 | 248.370 | 57.7 | 136.7 / 65.9 | 3,595,379 (10) | 4,446 |
| `bake_1024_hero` | 3 | 1214.117, 1240.179, 1382.629 | 1,240.179 | 198.6 | 742.6 / 565.3 | 12,429,821 (10) | 4,470 |
| `bake_2048_film` | 2 | 6860.358, 6588.677 | 6,724.517 | 653.2 | 5208.6 / 1300.2 | 42,808,024 (10) | 4,482 |
| `queue_auth_token_drain_2_workers` | 3 | 348.505, 558.065, 366.491 | 366.491 | 32.7 | n/a | 314,195 (4 jobs ok, 2 workers stopped, 16/16 tiles) | n/a |

Per-map combined PNG+EXR bytes at 512 px (`game`): basecolor 1,607,633; normal 1,569,560; roughness 13,719; metalness 12,823; AO 391,644. At 2048 px (`film`): basecolor 18,719,082; normal 19,901,011; roughness 191,703; metalness 186,583; AO 3,809,645. At 256 px (`draft`): basecolor 469,496; normal 410,599; roughness 4,215; metalness 3,799; AO 128,551.

`queue_auth_token_drain_2_workers` drains the 4-job example queue with 2 local socket workers, TLS, a shared secret, an auth token, 4 retry attempts with 25 ms base backoff, 16 px tiles, worker heartbeats and a 5000 ms stale-worker timeout, and stops its workers when the queue is empty. The queue is tiny and TLS plus auth adds handshake/check cost; the numbers are reported as measured.

Committed in [`benchmarks/v240.json`](../benchmarks/v240.json).

## v2.5.0: image input, channel pack and bake-to-mesh UVs (VM `nei3k2ikg0`, no hardware GPU)

Measured with `scripts/bench_v250.sh` / `scripts/bench_v250.py` in a release build on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU, llvmpipe software Vulkan). All numbers are wall-clock on this VM only; no hardware-GPU, other-machine or competitor claim is made. Every row runs in its own fresh helper process. 3 runs for 1024 px rows and 2 runs for 2048 px rows; `eval_ms`, `raster_ms` and `encode_ms` come from the tool output of the last run and are not medians.

| Case | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | ---: | --- | ---: | --- |
| `image_eval_1024` | 287.392 | 512.533, 270.287, 287.392 | 246.0 | eval 260.6 ms, 6 nodes, CPU, full mode |
| `image_eval_2048` | 1,204.985 | 1,218.056, 1,191.914 | 699.5 | eval 1,119.7 ms, streaming |
| `channel_pack_render_1024` | 1,446.173 | 1,446.173, 1,319.425, 1,526.280 | 442.0 | 16-bit RGBA PNG, 4,327,642 bytes |
| `bake_mesh_1024` | 1,873.882 | 1,682.151, 1,873.882, 2,046.373 | 570.4 | 5 maps, 43.45% coverage, 455,625 covered px, 23,720 dilated px, raster 636.9 ms, encode 119.1 ms, 1,111,917 bytes |
| `bake_mesh_2048` | 10,471.025 | 11,142.403, 9,799.647 | 1,449.9 | 5 maps, 43.65% coverage, 1,830,609 covered px, 47,224 dilated px, raster 2,536.0 ms, encode 839.2 ms, 3,364,918 bytes |

Notes: image rows evaluate `examples/materials/v250_image_input.glaze` whose two image nodes decode `examples/textures/v250_pattern.png` each pass; the channel pack row writes the saved 16-bit pack of `examples/materials/v250_channel_pack.glaze`; mesh rows evaluate `brick_wall.glaze` at the same resolution and rasterise the 128-triangle UV layout of `examples/meshes/v230_notched_block.obj` with 4 px padding. The first `image_eval_1024` run includes cold file cache. JSON is committed in `benchmarks/v250.json`.


## v2.6.0 (CPU timings on VM `nei3k2ikg0`)

Measured with `scripts/bench_v260.sh` / `benchmarks/v260.json` on `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs,
kernel 7.0.0-38-generic, no hardware GPU, llvmpipe only for previews; all numbers below are CPU wall times on that VM):

- plugin pack import (strict validation + install + registry reload): median 9.963 ms, peak RSS 22.9 MB.
- plugin pack registry list (`glaze plugins pack-list`): median 2.811 ms, peak RSS 23.0 MB.
- deterministic plugin pack export: median 11.198 ms, peak RSS 22.8 MB (5,991,790 bytes in 8 files).
- relative image evaluation (`v260_image_relative.glaze`, 1024 px CPU): median 244.552 ms, peak RSS 183.2 MB, image_decodes=1, image_cache_hits=0.
- shared-decode image evaluation (three image nodes reading one PNG, 1024 px CPU): median 255.545 ms, peak RSS 226.9 MB, image_decodes=1, image_cache_hits=2.
- layer flatten (`layered_stone_wall.glaze`): median 3.815 ms, peak RSS 22.8 MB; nodes 27 -> 1.
- layer flatten plus byte-equal map export at 256 px (`diff -r` of exported folders): median 236.735 ms, peak RSS 46.0 MB, 7 maps byte-identical.

No hardware GPU was used and no speed comparison with other tools is claimed. The per-run image decode cache is
dropped after each evaluation run; it is not a cross-run cache. See [BENCHMARKS.md](BENCHMARKS.md) and
[benchmarks/v260.json](../benchmarks/v260.json).

## v2.7.0: 4096 px streaming/tiled rendering and batch resume (CPU timings on VM `nei3k2ikg0`)

Measured with `scripts/bench_v270.sh` / `scripts/bench_v270.py` (JSON: [benchmarks/v270.json](../benchmarks/v270.json)) on VM `nei3k2ikg0`: AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU (all map evaluation is CPU-only; llvmpipe is used only for previews, and these cases pass `--no-previews`). Release build; every run is a fresh CLI process so peak RSS is that process alone (Linux `ru_maxrss`), including evaluation, PNG encoding and output writing. One run per 4096 px case; 3 runs per batch case. No hardware-GPU, other-machine or competitor claim is made.

| Case | Wall (ms) | Peak RSS (MB) | Eval (s) | Mode | Result |
| --- | ---: | ---: | ---: | --- | --- |
| `render_painted_metal_4096_tiled` | 95,597.0 | 5001.9 | 93.68 | streaming+tiled | 41 nodes, 2 layers, 7 maps + 8192x8192 preview, final maps 1024.0 MiB |
| `render_engine_trim_4096_tiled` | 96,279.6 | 5002.0 | 94.26 | streaming+tiled | 41 nodes, 2 layers, 7 maps + 8192x8192 preview, final maps 1024.0 MiB |
| `render_laminated_floor_4096_tiled` | 53,692.2 | 5130.4 | 52.12 | streaming+tiled | 38 nodes, 2 layers, 7 maps + 8192x8192 preview, final maps 1024.0 MiB |
| `render_brick_wall_4096_single_pass` | 38,416.8 | 4873.7 | 36.13 | standard | 7 maps + preview, all buffers retained to export |
| `render_brick_wall_4096_tiled` | 36,752.9 | 3274.0 | 34.49 | streaming+tiled | 8 files SHA-256 equal to single pass; saves 1599.7 MB peak RSS |
| `render_layered_stone_wall_4096_single_pass` | 84,927.9 | 7881.7 | 83.00 | standard | 7 maps + preview, all buffers retained to export |
| `render_layered_stone_wall_4096_tiled` | 88,547.2 | 4431.5 | 86.90 | streaming+tiled | 8 files SHA-256 equal to single pass; saves 3450.2 MB peak RSS |
| `batch_first_run` | 48.7 | 22.8 | - | CPU | 3 jobs at 64 px, 3 ok, 0 resumed, 3 log files, report wall 42 ms |
| `batch_resume_run` | 6.0 | 22.8 | - | CPU | 3 jobs, 3 ok, 3 resumed from previous report, 3 log files, output hashes equal |

Notes:

- Heavy presets run with `GLAZE_EVAL_STREAMING=1` (the same path auto selects at 4096 px). In streaming+tiled mode all intermediate outputs are released and none are retained; material and layer outputs are moved rather than cloned, and the tiled preview is streamed row by row. The single pass is not run for the three heaviest presets because it does not fit a low-memory VM; it is compared for brick_wall and layered_stone_wall, where it fits on this 15,988 MiB VM.
- SHA-256 equality covers `basecolor.png`, `height.png`, `normal.png`, `roughness.png`, `metallic.png`, `ao.png`, `orm.png` and `preview_tiled.png` for brick_wall and layered_stone_wall at 4096 px. The release test also pins SHA-256 of all seven maps for the three heaviest presets at 4096 px.
- Relative to the v2.6.0 binary on the same VM, painted_metal at 4096 px (`--no-previews`) went from 148.23 s wall and 7088.5 MB peak RSS to 95.60 s and 5001.9 MB; the v2.6.0 number was measured with a helper loop on the same host during development, not stored in `benchmarks/v260.json`.
- The batch cases use the 3-job example manifest at 64 px with a custom log folder; the resume run reuses all three ok jobs and the exported file hashes match the first run.
- Peak RSS includes evaluation and encoding. Final f32 maps total 1024.0 MiB at 4096 px (three RGBA maps at 256 MiB plus four gray maps at 64 MiB). `MemoryReport.peak_rss_kb` is the process high-water mark (Linux `VmHWM`), not a per-evaluation allocation counter, and is `null` elsewhere.

## v2.8.0: streamed final map output and image decode cache (CPU timings on VM `nei3k2ikg0`)

Measured with `scripts/bench_v280.sh` / `scripts/bench_v280.py` (JSON: [benchmarks/v280.json](../benchmarks/v280.json)) on VM `nei3k2ikg0`: AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU. Release build; every measured command is a fresh helper process, peak RSS is that process alone (Linux `ru_maxrss`), including evaluation, spill files, PNG encoding and writing every output. One run per 4096 px case (no lit previews), 3 runs each for the cold/warm image cache cases. All timings are CPU timings on this VM; no hardware GPU timing or comparison to other tools is claimed.

| Case | Wall ms | Eval s | Peak RSS MB | v2.7.0 peak MB | Saved MB | Output |
| --- | ---: | ---: | ---: | ---: | ---: | --- |
| `render_painted_metal_4096_streamed` | 130,480.7 | 125.3 | 2825.6 | 5001.9 | 2176.3 | 8 files SHA-256 equal to v2.7.0 |
| `render_engine_trim_4096_streamed` | 126,306.5 | 121.1 | 2825.9 | 5002.0 | 2176.1 | 8 files SHA-256 equal to v2.7.0 |
| `render_laminated_floor_4096_streamed` | 85,066.4 | 77.0 | 2122.0 | 5130.4 | 3008.4 | 8 files SHA-256 equal to v2.7.0 |

- `render_*_4096_streamed` runs `glaze render <preset>.glaze --size 4096 --no-previews --out <dir>` with `GLAZE_EVAL_STREAMING=1`. Each preset evaluates one material subgraph at a time, spills its material rows to temporary files and encodes every canonical map plus the packed/ORM map and `preview_tiled.png` from row generators; no whole final f32 map buffer is allocated (`outputs_retained=0`, `material_map_bytes=0`). All 8 files per preset match the v2.7.0 `benchmarks/v270.json` SHA-256 values, including `preview_tiled.png`.
- Peak RSS saved against v2.7.0: 2176.3 MB (43.5%) for painted_metal, 2176.1 MB (43.5%) for engine_trim and 3008.4 MB (58.6%) for laminated_floor. Wall time includes writing the temporary spill files; the benchmark measures wall time and memory as observed, not a speed claim.
- JSON details, including per-run arrays, memory line fields and map hashes, are in `benchmarks/v280.json`.

### Image decode cache timings

`examples/materials/v260_image_relative.glaze` at 128 px with `glaze eval ... --json` and a fresh cache folder; 3 cold runs (cache folder removed before each) and 3 warm runs (same populated folder):

| State | Median wall ms | Disk cache timing ms (median) | Disk hits / misses per run | Cache entries after |
| --- | ---: | ---: | --- | --- |
| Cold (decode miss) | 21.5 | 5.042 (miss) | 0 hits / 1 miss | 1 entry, 1,048,610 bytes |
| Warm (on-disk hit) | 19.2 | 1.244 (hit) | 1 hit / 0 misses | 1 entry, 1,048,610 bytes |

Cold vs warm saves 2.3 ms wall time in this tiny 128 px evaluation; the disk timing difference (miss 5.042 ms vs hit 1.244 ms, 3.798 ms saved) is the CLI's measured cache lookup plus decode vs cached row read. `glaze eval --json` exposes the per-run `image_disk_cache` object (`hits`, `misses`, `hit_ms`, `miss_ms`). Default cache folder is the platform cache `glaze/image-cache`, default cap 512 MiB, overridable with `GLAZE_IMAGE_CACHE_DIR` and `GLAZE_IMAGE_CACHE_MAX_MB`.

### Peak RSS platform definitions

- Linux: `VmHWM` from `/proc/self/status`; if `/proc` is unavailable, unix `getrusage(RUSAGE_SELF).ru_maxrss` (KiB).
- macOS: `getrusage(RUSAGE_SELF).ru_maxrss` (bytes) converted to KiB.
- Windows: `K32GetProcessMemoryInfo(GetCurrentProcess()).PeakWorkingSetSize` (bytes) converted to KiB.
- `MemoryReport.peak_rss_kb` is `null` only where the OS gives no value; it is a process-wide high-water mark.

## v3.0.0: parallel branches and incremental re-render (CPU timings on VM `nei3k2ikg0`)

`python3 scripts/bench_v300.py` writes `benchmarks/v300.json` on VM `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core,
4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU. Every timing is CPU only; no
hardware GPU timing and no comparison to other tools is claimed. The serial baseline uses `--threads 1` and
`GLAZE_INCREMENTAL_CACHE=0`; the parallel path uses `--threads 4` and `GLAZE_INCREMENTAL_CACHE=0`; the
incremental rerun uses the disk cache after one uniform parameter edit and is compared with a fresh serial render
of the edited project. Every PNG map and `packed.png` is SHA-256 compared against the serial render. See
[BENCHMARKS.md](BENCHMARKS.md) for the measured table.

## v2.9.0: streamed batch, queue and export (CPU timings on VM `nei3k2ikg0`)

`bash scripts/bench_v290.sh` / `python3 scripts/bench_v290.py` writes `benchmarks/v290.json`. Benchmark VM:
`nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no
hardware GPU. Measured cases: streamed batch job at 4096 px (painted_metal, seven generic PNG8 maps), streamed
queue job at 4096 px (painted_metal, basecolor generic PNG8), streamed export at 2048 px (painted_metal,
basecolor generic PNG8, custom spill folder) and real queue log writing on the four-job example queue at
128 px (3 runs). All numbers are CPU wall-clock timings in fresh helper processes with peak RSS from Linux
`ru_maxrss`; no hardware-GPU timing and no comparison to other tools is claimed. See [BENCHMARKS.md](BENCHMARKS.md)
for the measured table.

## v3.1.0 live editor evaluation and namespaced cache (CPU timings on VM `nei3k2ikg0`)

Measured by `scripts/bench_v310.py` on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, 15,988 MiB RAM, no hardware GPU), CPU timings only; full JSON in [`benchmarks/v310.json`](../benchmarks/v310.json) and [BENCHMARKS.md](BENCHMARKS.md).

- The editor UI update loop averaged 1.753 ms (p95 3.307 ms) across 5,641 updates while the background refine worker ran a cold 4096 px painted_metal render (101,647.1 ms), so the UI thread is not blocked by evaluation.
- After the `base_metal` value -0.2 edit, the 128 px preview completed in 60.1 ms on the warm cache; the 2048 px refine took 3,673.1 ms with 38 cache hits and 3 misses against 16,854.4 ms cold (4.589x).
- A second render of the same project was served entirely from the project namespace (51 hits, 0 misses, 100% hit rate), 3,141.0 ms wall against 22,125.7 ms first run.
- Each project keeps its own namespace and cap: engine_trim wrote a separate namespace and painted_metal stayed at 41 files and 131,073,077 bytes.
- Cached parallel 2048 px export matched the fresh serial render by SHA-256 on all eight outputs (seven maps plus `packed.png`), 4,197.9 ms cached vs 22,403.9 ms fresh serial. No hardware GPU timing or other-tool comparison is claimed.


## v3.2.0 prompt-to-graph timings (CPU timings on VM `nei3k2ikg0`)

`scripts/bench_v320.py` wrote `benchmarks/v320.json` on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MiB RAM, no hardware GPU), release build, CPU timings only. No hardware GPU timing and no comparison to other tools is claimed.

- Prompt `rusty iron plate` to inserted graph in the real Editor model (parse, three-variant generation, strict validation, one undoable insertion; 9 runs with first discarded): median 0.5 ms, mean 0.585 ms, min 0.456 ms, max 1.29 ms; 24 nodes and 33 links.
- Generated variant 1 render with gate-quality maps plus tiled preview on CPU (4 threads, cache off): 1.03 s at 1024 px and 4.925 s at 2048 px. All three variants in one CLI design run: 3.555 s wall at 1024 px and 16.638 s wall at 2048 px.
- Byte-identical rerenders: every generated `.glaze` and every rendered PNG map matched by SHA-256 between two independent runs at both 1024 px and 2048 px.
