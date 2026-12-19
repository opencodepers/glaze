# Performance on the benchmark VM

All numbers in this file were measured on the Freebuff cloud VM that built Glaze v0.1.0, v0.2.0, v0.3.0 and v0.4.0. **The VM has no hardware GPU.** wgpu ran on Mesa llvmpipe, a software rasteriser on the CPU. None of these numbers are hardware GPU numbers, and they must not be quoted as such.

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
- Performance work (multi-threaded evaluation, optional GPU compute) is a v1.0.0 roadmap item, not part of v0.2.0.
