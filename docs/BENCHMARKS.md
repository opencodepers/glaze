# Glaze benchmarks

This page publishes the reproducible benchmark suite, the committed baseline and the measured 4K run. Every number below was measured on the benchmark VM; nothing is estimated, and no comparison with another tool is claimed.

## How to run

```sh
# Build the release CLI once, then:
scripts/benchmark.sh           # CPU evaluation + lit preview -> benchmarks/latest.json
scripts/benchmark.sh --check   # compare CPU evaluation with benchmarks/baseline.json (CI gate)
scripts/benchmark.sh --4k      # one 4096x4096 render -> benchmarks/4k.json
```

Environment overrides: `GLAZE_BIN`, `GLAZE_BENCH_SIZES` (default `512,1024`), `GLAZE_BENCH_PRESETS` (default `brick_wall,engine_trim`), `GLAZE_BENCH_PREVIEW_SIZE` (default `128`).

The script writes a `renderer` block from the wgpu adapter and a derived `hardware` / `label` field. `hardware: false` means a software rasteriser (Mesa llvmpipe on the VM and in headless CI); `hardware: true` means a hardware GPU. CPU evaluation timings do not use the GPU at all; only `lit_preview_seconds` uses wgpu.

## Benchmark VM

- Host: `358t8yl4um` (the project benchmark VM; 2 vCPU class requested, observed 4 vCPU)
- CPU: Intel Xeon E-2386G @ 3.50 GHz, 4 vCPU observed
- RAM: 7.8 GiB, no swap
- OS: Ubuntu 24.04.5 LTS, Linux 7.0.0-38-generic x86_64, glibc 2.39
- GPU: none. wgpu adapter: `llvmpipe (LLVM 17.0.6, 256 bits)`, backend Vulkan, device type Cpu, **software rasteriser**
- Build: release, Glaze 1.0.0, single run per row (the CLI warms up wgpu once before timing)

## Committed baseline (`benchmarks/baseline.json`)

Label: **software rasteriser** (llvmpipe, CPU Vulkan). CPU evaluation is single-threaded.

| Preset | Size | CPU eval | Lit preview 128 px |
|---|---:|---:|---:|
| `brick_wall` | 512 | 337 ms | 45 ms |
| `brick_wall` | 1024 | 966 ms | 98 ms |
| `engine_trim` | 512 | 451 ms | 38 ms |
| `engine_trim` | 1024 | 2,485 ms | 104 ms |

These are single runs and vary with machine load. `benchmarks/latest.json` holds the full JSON from the run that produced the baseline.

## CI regression gate

The `benchmark` job in `.github/workflows/ci.yml` builds the release CLI, installs Mesa Vulkan (llvmpipe) and runs `scripts/benchmark.sh --check`. It compares each CPU evaluation row with the same preset and resolution in `benchmarks/baseline.json` and fails only when the new time is more than **2.5x** the committed baseline. Lit preview time depends on the wgpu adapter and is printed and labelled, not gated. A hardware-GPU runner is faster on CPU and passes the upper bound; its output is labelled `hardware GPU`.

To refresh the baseline deliberately, run `scripts/benchmark.sh`, inspect `benchmarks/latest.json`, then copy it to `benchmarks/baseline.json` in the same change.

## Measured 4K target (`benchmarks/4k.json`)

Command: `scripts/benchmark.sh --4k` → `glaze render examples/materials/enamel_paint.glaze --out <tmp> --size 4096 --no-previews` on the VM above, release build.

- Preset: `enamel_paint` (6 nodes, 7 connections; simplest built-in paint preset)
- Resolution: 4096×4096 for all seven maps, plus the 2×2 tiled preview image the render command writes
- Output: about 85 MB across basecolour, height, normal, roughness, metallic, AO, ORM, tiled preview and manifest
- **CPU evaluation: 16.40 s** (CLI report)
- **Total wall time: 20,171 ms** including map generation, PNG encoding and writing

Limits on this measurement, stated plainly:

- This VM has no hardware GPU, so 4K evaluation ran on one CPU thread and PNG encoding on the CPU. No GPU acceleration is claimed.
- The 21-node `brick_wall` preset at 4096×4096 was **killed by memory pressure** on this 7.8 GiB VM (exit 137, OOM) and is not reported as a completed run. The 4K target was measured on the six-node preset instead.
- No multi-threaded inside-job evaluation or GPU compute path shipped in v1.0.0; both are on the "After v1.0.0" list in [ROADMAP.md](ROADMAP.md).
- Numbers are single runs on this VM, not a guarantee for other machines.
