# Performance on the benchmark VM

All numbers in this file were measured on the Freebuff cloud VM that built Glaze v0.1.0. **The VM has no hardware GPU.** wgpu ran on Mesa llvmpipe, a software rasteriser on the CPU. None of these numbers are hardware GPU numbers, and they must not be quoted as such.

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
- Performance work (multi-threaded evaluation, optional GPU compute) is a v1.0.0 roadmap item, not part of v0.1.0.
