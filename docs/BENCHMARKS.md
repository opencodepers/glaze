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
- Build: release, Glaze 1.0.0 baseline (kept for the CI gate), single run per row (the CLI warms up wgpu once before timing)

## Committed baseline (`benchmarks/baseline.json`)

Label: **software rasteriser** (llvmpipe, CPU Vulkan). The committed baseline was measured on v1.0.0 with single-threaded CPU evaluation and stays as the regression gate; since v1.1.0 the evaluator runs independent graph nodes on available CPU threads by default.

| Preset | Size | CPU eval | Lit preview 128 px |
|---|---:|---:|---:|
| `brick_wall` | 512 | 337 ms | 45 ms |
| `brick_wall` | 1024 | 966 ms | 98 ms |
| `engine_trim` | 512 | 451 ms | 38 ms |
| `engine_trim` | 1024 | 2,485 ms | 104 ms |

These are single runs and vary with machine load. `benchmarks/latest.json` holds the full JSON from the run that produced the baseline.

## v1.1.0 parallel evaluation measurements

Measured separately from the committed baseline with release `glaze` 1.1.0 on VM `358t8yl4um` using `glaze render --no-previews` on 2026-12-20 (three runs per thread count; 4K one run). The script below still runs `glaze bench`, which measures single-run evaluation at the default thread count.

| Preset | Size | 1 thread CPU eval | 4 threads CPU eval |
|---|---:|---:|---:|
| `brick_wall` | 1024 | 1,310 ms median (1,300–1,380) | 960 ms median (920–1,060) |
| `engine_trim` | 1024 | 3,640 ms median (3,380–3,650) | 1,890 ms median (1,860–1,930) |
| `enamel_paint` | 4096 | 28,810 ms eval / 32,369 ms wall | 28,800 ms eval / 32,388 ms wall |

`GLAZE_EVAL_THREADS=1` forces serial evaluation; default uses available CPU threads. Parallel waves help graphs with independent branches; a serial chain such as the six-node `enamel_paint` graph does not get shorter. These runs vary with shared-VM load. No comparison with another tool is made.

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
- Multi-threaded inside-job evaluation shipped in v1.1.0 for independent graph nodes; serial chains and layer blending stay serial. An optional GPU compute path with CPU fallback is still open on the "After v1.1.0" list in [ROADMAP.md](ROADMAP.md).
- Numbers are single runs on this VM, not a guarantee for other machines.

## v1.6.0 3D preview and 4096 preset export

`scripts/bench_v160.sh` ran on the GitHub Actions `ubuntu-latest` runner `ip-10-0-139-54` on 2026-12-21: Intel Xeon 6975P-C, 4 logical CPUs, Linux 7.0.0-1021-aws x86_64 with glibc 2.43, no hardware GPU; the wgpu adapter is `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)`, a Mesa software Vulkan rasteriser. Release build (`cargo build --release -p glaze-cli --locked`). Results are committed in [`benchmarks/preview3d-v1.6.0.json`](../benchmarks/preview3d-v1.6.0.json).

| Measurement | Command | Runs | Result |
|---|---|---|---|
| 3D preview, 256 px maps to 768 px PNG, sphere/studio | `glaze preview3d examples/materials/engine_trim.glaze --mesh sphere --env studio --size 256 --preview-size 768 --json` | 3 | Total 3.5981 s / 0.1598 s / 0.1547 s; **median 0.1598 s** = 0.0751 s evaluation + 0.0809 s wgpu render |
| 4096 Unity preset | `glaze preset examples/materials/engine_trim.glaze --preset unity --size 4096 --out DIR --json` | 1 | **56.9635 s** = 55.634 s streaming evaluation + 1.3295 s export; 4 files, 33,763,925 bytes |

Limits: the first preview run includes wgpu adapter/device initialisation (3.60 s); the median reflects a warm process. The 3D preview evaluates the channel set with the CPU evaluator and only the final mesh rasterisation uses wgpu (llvmpipe on CPU here). The 4096 preset uses `evaluate_auto` streaming (`streaming evaluation (intermediates released)`) but still holds the final maps and PNG encode buffers. One graph and one runner only: these are not hardware GPU claims and not a comparison with another tool.

<!-- v1.7.0-bench -->
## v1.7.0 measured benchmark (displacement, animation, mesh, batch)

`scripts/bench_v170.sh`, GitHub Actions Ubuntu runner `ip-10-0-130-65` (Intel(R) Xeon(R) 6975P-C, 4 logical CPUs, Linux-7.0.0-1021-aws-x86_64-with-glibc2.43, wgpu adapter `llvmpipe (LLVM 22.1.2, 256 bits) (Vulkan, Cpu)` — software rasteriser, no hardware GPU), measured 2026-12-21T17:34:35Z in a release build.

- **Displaced 3D preview** (`examples/materials/brick_wall.glaze`, plane mesh, displacement 0.08, midlevel 0.5, density 64, 256 px maps to a 512 px PNG, studio environment), 3 runs: 3.3023 s, 0.1147 s, 0.1165 s; **median 0.1165 s** = 0.0436 s CPU evaluation + 0.0726 s wgpu render (the first run includes wgpu adapter/device initialisation).
- Reference 3D preview (`examples/materials/engine_trim.glaze`, sphere mesh, no displacement, 256 px maps to a 768 px PNG), 2 runs: 0.1622 s, 0.1618 s; median 0.1620 s.
- Animation, PNG frames only (`glaze animate`, 12 frames at 24 fps over 4.0 s, 384 px): **0.787 s total** = 0.2252 s evaluation + 0.5603 s render; 0.0656 s per frame; PNG sequence under frames/.
- Animation, PNG + MP4 + GIF (all 24 frames at 24 fps, 384 px, ffmpeg): **1.8098 s total** = 0.4450 s evaluation + 1.1330 s render; 0.0754 s per frame; MP4 12,955 B, GIF 309,363 B, 2 files.
- Displaced mesh export (`examples/materials/engine_trim.glaze`, sphere mesh, displacement 0.08, midlevel 0.5, density 48, 512 px maps, OBJ and glTF in one run): 0.3571 s; 4,753 vertices and 9,216 triangles per file; 7 files, 2,097,540 B.
- Batch (TOML, 4 materials, unity preset, 512 px, basecolor/normal/orm, 2 workers): 0.7932 s wall; 4/4 jobs ok, 0 failed; 4,603,306 B output.

Limits: one graph per measurement on one shared CI runner; CPU evaluation does not use the GPU and wgpu rendering here used Mesa llvmpipe (software Vulkan on the CPU). The first displaced preview run includes wgpu adapter and device setup. The MP4/GIF run uses ffmpeg. Committed in [`benchmarks/v170.json`](../benchmarks/v170.json); this is not a hardware GPU claim and not a comparison with another tool.

<!-- v1.8.0-bench -->
## v1.8.0 measured benchmark (curve/path nodes, 2D map set, reusable presets)

`scripts/bench_v180.sh`, release build, CPU only (no wgpu device), measured 2026-12-22T04:26:47Z. Machine: GitHub Actions Ubuntu runner `runnervmee2he`, AMD EPYC 7763 64-Core Processor, 4 logical CPUs, `Linux-7.0.0-1024-azure-x86_64-with-glibc2.43`. Committed artifact: [`benchmarks/v180.json`](../benchmarks/v180.json). One graph per measurement on a shared runner; timings vary with runner load.

| Path | Graph / setup | Runs | Result |
|---|---|---|---|
| Curve/path node evaluation | `examples/materials/curve_paths.glaze` (13 nodes: `curve_gradient`, `spline_warp`, `shape_path`, `tile_sampler`), 512 px | 3 | 755.45 ms, 737.41 ms, 738.45 ms; **median 738.45 ms (0.7384 s)** |
| 2D exported map set | `curve_paths`, 256 px, seven maps + manifest, no lit previews | 3 | 0.2025 s, 0.2235 s, 0.2024 s wall; **median 0.2025 s**; 9 files, 972,937 B |
| Reusable preset save | `curve_paths` material node → `Curve Paths Tile` | 3 | 0.0030 s, 0.0030 s, 0.0034 s; **median 0.0030 s**; preset 5,192 B |
| Reusable preset apply | `Curve Paths Tile` replaces `enamel_paint.glaze` | 3 | 0.0030 s, 0.0032 s, 0.0029 s; **median 0.0030 s**; 13 nodes, 15 connections |

Limits: these are CPU-only measurements (no GPU or wgpu device is used in this script). The 2D map set is the same set the editor 2D preview shows, rendered to PNG at 256 px. Preset timings are file operations on a small flat store folder. Not a hardware GPU claim and not a comparison with another tool.

## v1.9.0 measured benchmark: CPU against GPU on the same machine

`scripts/bench_v190.sh`, release build, 2 runs per cell, measured 2026-12-22T05:29:48Z.
Method: `glaze eval examples/materials/<preset>.glaze --size N --device cpu|gpu --json`, value is `passes[0].ms`. Committed artifact: [`benchmarks/v190.json`](../benchmarks/v190.json).

- Machine: host `p025s2ywg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs visible, `Linux-7.0.0-38-generic-x86_64-with-glibc2.39`.
- Adapter (GPU rows): `llvmpipe (LLVM 17.0.6, 256 bits)`, backend Vulkan, device type `Cpu`, driver `llvmpipe`, Mesa 24.0.5-1ubuntu1, **software rasteriser** (`software: true`). The host has no GPU hardware.
- Tolerance for the accompanying GPU-vs-CPU comparison test: float <= 1e-5, 8-bit <= 1/255 (observed 1.19e-7 and 0/255 on this adapter).

| Preset | Size | CPU median ms (runs) | GPU software median ms (runs) | GPU / CPU |
|---|---|---|---|---|
| `enamel_paint` | 1024 | 610.78 (645.95, 575.62) | 1071.06 (1070.76, 1071.36) | 1.75x |
| `enamel_paint` | 2048 | 4032.92 (4127.54, 3938.30) | 5475.42 (5416.90, 5533.94) | 1.36x |
| `marble` | 1024 | 635.31 (623.17, 647.45) | 954.45 (969.76, 939.13) | 1.50x |
| `marble` | 2048 | 3880.46 (3648.49, 4112.44) | 5615.94 (5387.04, 5844.83) | 1.45x |
| `velvet` | 1024 | 757.62 (704.79, 810.45) | 1277.05 (1228.91, 1325.20) | 1.69x |
| `velvet` | 2048 | 4146.15 (4167.80, 4124.49) | 5761.57 (5653.56, 5869.59) | 1.39x |
| `animated_ceramic` (example) | 1024 | 512.13 (496.42, 527.83) | 915.56 (947.28, 883.83) | 1.79x |
| `animated_ceramic` (example) | 2048 | 2564.07 (2613.01, 2515.13) | 3901.89 (3814.61, 3989.17) | 1.52x |

Limits: the only wgpu adapter on this host is a software Vulkan rasteriser running on the CPU, so the GPU rows are **slower** than the CPU rows (1.36x to 1.79x the CPU median). This is not a hardware GPU measurement and no hardware acceleration claim is made; it is the reason `Auto` does not select a software adapter. Two runs per cell on one host; timings vary with host load. No comparison with another tool is made.


## v2.0.0 measured benchmark: packs, nested groups and render queue on the software Vulkan VM

Host `p025s2ywg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, Linux 7.0.0, software Vulkan
llvmpipe, **no hardware GPU**), release build, 3 runs per measurement, wall-clock CLI time
including process start (`benchmarks/v200.json`, script `scripts/bench_v200.sh`). These
paths are CPU-only; no competitor comparison and no unmeasured speed claim is made.

| Command | Runs (ms) | Median (ms) | Detail |
| --- | --- | --- | --- |
| `glaze queue run examples/queue/jobs.json --json` | 71.221, 80.660, 60.460 | 71.221 | 4 jobs ok at 128 px, 314,195 B output, 6 ms export |
| `glaze queue run examples/queue/jobs.json --resume --json` | 2.604, 2.259, 2.125 | 2.259 | 4 jobs reused (`resumed: 4`) |
| `glaze queue status examples/queue/jobs.json --json` | 1.858, 1.731, 2.043 | 1.858 | 4 job records |
| `glaze packs install examples/packs/studio --json` | 4.591, 4.686, 4.590 | 4.591 | 2 materials, 1 group preset, 1 node preset, 1 plugin spec |
| `glaze packs list --json` | 1.909, 1.529, 1.455 | 1.529 | 1 pack listed |
| `glaze packs disable studio --json` | 1.541, 1.686, 1.526 | 1.541 | state written to `pack-state.json` |
| `glaze packs remove studio --json` | 1.975 | 1.975 | single run |
| `glaze groups rename ... terrain_material ...` | 1.649, 1.598, 1.574 | 1.598 | load, validate, save |
| `glaze groups dissolve ... terrain_material ...` | 1.892, 1.875, 1.870 | 1.875 | flatten 2 instances, prune, validate, save |

Limits: all numbers come from one VM with no hardware GPU; process start dominates the
small pack/group commands, so treat them as upper bounds for in-process API calls. The
committed artifact is [`benchmarks/v200.json`](../benchmarks/v200.json).


## v2.1.0 measured benchmark: distributed queue, pack verify and peak memory

Measured with `bash scripts/bench_v210.sh` (Python harness `scripts/bench_v210.py`) in a
release build on VM `p025s2ywg0` — **AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs,
Linux 7.0.0-38-generic x86_64, no hardware GPU (llvmpipe software Vulkan)** — on
2026-12-22, 3 runs per case. Each measured command runs in a fresh helper process that
reads peak RSS with Linux `getrusage(RUSAGE_CHILDREN).ru_maxrss`; results are saved in
[`benchmarks/v210.json`](../benchmarks/v210.json). Queue cases use the same four-job
128 px set (`examples/queue/jobs.json`), with 2x2 pixel tiles (16 tiles total) for the
worker runs.

Wrote benchmarks/v210.json

| Benchmark | Command | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | --- | ---: | --- | ---: | --- |
| queue_sequential | `glaze queue run examples/queue/jobs.json --json` | 69.099 | 70.463, 69.099, 65.099 | 18.8 | 4 ok, 0 worker(s), 0/0 tiles |
| queue_1_worker | `glaze queue run examples/queue/jobs.json --workers 1 --json` | 98.280 | 85.677, 103.709, 98.280 | 18.7 | 4 ok, 1 worker(s), 16/16 tiles |
| queue_2_workers | `glaze queue run examples/queue/jobs.json --workers 2 --json` | 89.279 | 89.279, 99.516, 88.798 | 18.8 | 4 ok, 2 worker(s), 16/16 tiles |
| queue_resume_2_workers | `glaze queue run examples/queue/jobs.json --workers 2 --resume --json` | 3.735 | 3.393, 3.735, 3.872 | 18.8 | 4 ok, 0 worker(s), 0/0 tiles |
| packs_verify | `glaze packs verify examples/packs/studio --json` | 5.220 | 5.593, 4.898, 5.220 | 18.8 | valid=True, 8 files |

VM `p025s2ywg0`: 4 logical CPUs (AMD Ryzen 7 3800X 8-Core Processor), kernel 7.0.0-38-generic, no hardware GPU (llvmpipe software Vulkan).

- **One worker vs two workers side by side (real wall times):** 1 worker median
  **98.280 ms** (runs 85.677 / 103.709 / 98.280), 2 workers median **89.279 ms** (runs
  89.279 / 99.516 / 88.798). Both runs finished 4/4 jobs and 16/16 tiles at 128 px with
  no requeues. The 4-job set is very small, so worker process startup and JSON tile
  transfer dominate and the 2-worker gain is modest; no linear speedup is claimed.
- Sequential in-process queue on the same set: median **69.099 ms** (no worker startup
  overhead). Resume after the 2-worker run reuses all 4 jobs in **3.735 ms**. Pack
  verification of `examples/packs/studio` takes **5.220 ms** and reports 8 files valid.
- Peak RSS is **18.8 MB** for every case (highest of the three runs). All numbers are
  measured on this VM only; no hardware-GPU, other-machine or competitor claims are made.

## v2.2.0 measured benchmark: queue security, scripting and volumetric nodes

Command: `bash scripts/bench_v220.sh` (or `python3 scripts/bench_v220.py`), writing `benchmarks/v220.json` and printing the table below. Release build, 3 runs per case, fresh helper process per run, peak RSS via Linux `ru_maxrss`.

VM: `p025s2ywg0`, AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU (llvmpipe software Vulkan where rendering needs an adapter). Measured 2026-12-22.

| Benchmark | Command summary | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | --- | ---: | --- | ---: | --- |
| `queue_sequential` | `glaze queue run examples/queue/jobs.json --json` | 57.321 | 57.644, 56.453, 57.321 | 18.9 | 4 ok |
| `queue_1_worker` | same, `--workers 1` | 106.301 | 99.845, 107.253, 106.301 | 19.0 | 4 ok, 1 worker, 16/16 tiles |
| `queue_2_workers` | same, `--workers 2` | 86.529 | 85.370, 86.529, 86.779 | 18.9 | 4 ok, 2 workers, 16/16 tiles |
| `queue_resume_2_workers` | same, `--workers 2 --resume` | 3.335 | 3.532, 3.335, 3.281 | 19.0 | 4 ok, resumed |
| `queue_tls_secret_2_workers` | same, `--workers 2 --secret <redacted> --tls-cert/--tls-key/--tls-ca` generated self-signed cert | 139.686 | 133.532, 139.686, 145.779 | 18.9 | 4 ok, 2 workers, 16/16 tiles |
| `packs_verify` | `glaze packs verify examples/packs/studio --json` | 4.749 | 4.973, 4.749, 4.643 | 18.9 | valid, 8 files |
| `render_scripted_cells` | `v220_scripted_cells.glaze`, 256 px, CPU, all 7 maps, no preview | 188.551 | 188.551, 165.156, 189.162 | 45.0 | 9 files, 485,523 B |
| `render_volumetric` | `v220_volumetric.glaze`, 256 px, CPU, all 7 maps, no preview | 331.183 | 371.067, 330.903, 331.183 | 30.3 | 9 files, 406,300 B |

Limits: wall-clock numbers on this VM only; no hardware-GPU, other-machine or competitor claims. Workers re-evaluate each material and return tile pixels, so 1-worker and TLS rows are slower than sequential on this small 4-job/128 px queue; no linear speedup is claimed. TLS+secret uses a generated self-signed certificate and the benchmark report redacts the secret. The render rows evaluate and export all seven maps of two separate 256 px example materials. No hardware GPU was available.

## v2.3.0: mesh AO, filters, engine presets and queue hardening (VM `goooxv2034`, software Vulkan, no hardware GPU)

`scripts/bench_v230.sh` / `scripts/bench_v230.py`, release build, 3 runs per case, VM `goooxv2034` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU, llvmpipe software Vulkan). Committed in `benchmarks/v230.json`.

VM `goooxv2034` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU, llvmpipe software Vulkan), release build, 3 runs per case: `mesh_ao_bake_64` median 115.341 ms (peak RSS 19.0 MB; 105 vertices, 128 triangles, 64 samples, 47,695 B); `mesh_ao_bake_256` 108.042 ms (19.0 MB, 47,643 B); `render_v230_filters` 256 px CPU all seven maps 85.995 ms (36.4 MB, 9 files, 391,851 B); `render_v230_mesh_bake` 150.505 ms (29.4 MB, 9 files, 311,903 B); `preset_unreal_mesh_256` 177.196 ms (22.8 MB, 3 maps + mesh, 9 files, 1,034,421 B); `preset_unity_mesh_256` 177.375 ms (22.7 MB, 4 maps + mesh, 10 files, 1,058,546 B); `preset_gltf_mesh_256` 198.553 ms (22.4 MB, 3 maps + mesh, 9 files, 1,034,826 B); `queue_priority_sequential` 90.116 ms (19.0 MB, 4 ok); `queue_drain_2_workers` 247.269 ms (28.8 MB, 4 ok, 2 workers stopped, 16/16 tiles, 5000 ms stale timeout). All numbers are wall-clock on this VM only; the first mesh AO run includes cold file cache and no speed claim is made.

The 64-ray and 256-ray mesh AO rows are within run-to-run noise on the 105-vertex, 128-triangle example mesh; no speed claim is made. Preset rows include the engine maps, `preset.json` and the displaced OBJ + MTL mesh. The drain row uses worker heartbeats, a 5000 ms stale-worker timeout and stops its workers when the queue is empty.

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


## v2.6.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`bash scripts/bench_v260.sh` / `python3 scripts/bench_v260.py` writes `benchmarks/v260.json` and prints a Markdown table.
Benchmark VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MB RAM, no hardware GPU. All timings are CPU wall-clock timings on this VM (release build, fresh helper process per run, 5 runs for plugin pack cases, 3 runs for image and layer cases); no hardware-GPU timing and no comparison to other tools is claimed.

| Case | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |
| --- | ---: | --- | ---: | --- |
| `plugin_pack_import` | 9.963 | 9.963, 12.479, 8.750, 9.587, 15.284 | 22.9 | pack studio v1.0.0, 1 plugin(s) loaded, 0 skipped |
| `plugin_pack_registry_list` | 2.811 | 5.975, 2.811, 2.511, 6.287, 2.650 | 23.0 | 1 pack(s), 1 plugin(s) loaded, 0 skipped |
| `plugin_pack_export` | 11.198 | 10.961, 10.652, 11.198, 19.784, 14.954 | 22.8 | 8 files, 5,991,790 bytes, manifest 1,674 bytes, valid=true |
| `plugin_pack_import_exported` | 10.839 | 19.585, 10.839, 11.248, 9.287, 9.626 | 22.8 | pack studio v1.0.0 from exported folder, 1 plugin(s) loaded |
| `image_relative_eval_1024` | 244.552 | 244.552, 242.931, 252.520 | 183.2 | eval 236.9 ms at 1024 px, 4 nodes, image_decodes=1, image_cache_hits=0 |
| `image_shared_decode_1024` | 255.545 | 254.776, 269.453, 255.545 | 226.9 | eval 240.1 ms at 1024 px, 5 nodes, image_decodes=1, image_cache_hits=2 |
| `layer_flatten` | 3.815 | 4.479, 3.815, 3.249 | 22.8 | 1 layer(s) (1 active), nodes 27 -> 1, connections 37 -> 0, stack 6,527 bytes |
| `layer_flatten_byte_equal_256` | 236.735 | 232.427, 250.413, 236.735 | 46.0 | 7 maps compared, byte-identical=true |

Notes: plugin pack rows import/export/list `examples/packs/studio` (2 materials, 1 group preset, 1 node preset and the
`studio_tiles` plugin spec) into a fresh library; export deletes its output folder before every run and writes 8 files
including a canonical sorted `pack.json` of 1,674 bytes. `image_relative_eval_1024` evaluates
`examples/materials/v260_image_relative.glaze` (path `../textures/v250_pattern.png` resolved from the project file);
`image_shared_decode_1024` evaluates a project whose three image nodes all read `images/shared.png`, and the per-run
decode cache reports `image_decodes=1` and `image_cache_hits=2`. `layer_flatten` runs `glaze layer flatten` on
`examples/materials/layered_stone_wall.glaze`; `layer_flatten_byte_equal_256` exports all seven PBR maps plus
`manifest.json` of the live stack and of the flattened project at 256 px and compares the folders with `diff -r`
(byte-identical). JSON is committed in `benchmarks/v260.json`.

## v2.5.0 benchmark (VM `nei3k2ikg0`)

`scripts/bench_v250.sh` / `scripts/bench_v250.py` record wall time and peak RSS per fresh helper process in `benchmarks/v250.json`. Environment: VM `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, no hardware GPU (llvmpipe software Vulkan for previews only), release build. No comparison with another tool and no hardware-GPU claim is made.

| Case | Runs | Median wall (ms) | Peak RSS (MB) | Result |
| --- | ---: | ---: | ---: | --- |
| `image_eval_1024` | 3 | 287.392 | 246.0 | Image node evaluation at 1024 px: eval 260.6 ms, 6 nodes, CPU |
| `image_eval_2048` | 2 | 1,204.985 | 699.5 | Image node evaluation at 2048 px: eval 1,119.7 ms, streaming |
| `channel_pack_render_1024` | 3 | 1,446.173 | 442.0 | Channel pack render at 1024 px: 16-bit RGBA PNG, 4,327,642 bytes |
| `bake_mesh_1024` | 3 | 1,873.882 | 570.4 | Bake to mesh UVs at 1024 px: 5 maps, 43.45% coverage, 455,625 covered px, 23,720 dilated px, 1,111,917 bytes |
| `bake_mesh_2048` | 2 | 10,471.025 | 1,449.9 | Bake to mesh UVs at 2048 px: 5 maps, 43.65% coverage, 1,830,609 covered px, 47,224 dilated px, 3,364,918 bytes |

See [PERFORMANCE.md](PERFORMANCE.md) for command details and notes.

## v2.7.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`bash scripts/bench_v270.sh` / `python3 scripts/bench_v270.py` writes [`benchmarks/v270.json`](../benchmarks/v270.json) and prints the table below. Benchmark VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MiB RAM, no hardware GPU. All numbers are CPU wall times on that VM (release build, fresh helper process per measured command, one run per 4096 px case and 3 runs per batch case); no hardware-GPU timing and no comparison to other tools is claimed.

| Case | Wall (ms) | Peak RSS (MB) | Result |
| --- | ---: | ---: | --- |
| `render_painted_metal_4096_tiled` | 95,597.0 | 5001.9 | eval 93.68 s, streaming+tiled mode, final maps 1024.0 MiB |
| `render_engine_trim_4096_tiled` | 96,279.6 | 5002.0 | eval 94.26 s, streaming+tiled mode, final maps 1024.0 MiB |
| `render_laminated_floor_4096_tiled` | 53,692.2 | 5130.4 | eval 52.12 s, streaming+tiled mode, final maps 1024.0 MiB |
| `render_brick_wall_4096_single_pass` | 38,416.8 | 4873.7 | eval 36.13 s, standard mode |
| `render_brick_wall_4096_tiled` | 36,752.9 | 3274.0 | eval 34.49 s, streaming+tiled mode, 8 files SHA-256 equal, saves 1599.7 MB |
| `render_layered_stone_wall_4096_single_pass` | 84,927.9 | 7881.7 | eval 83.00 s, standard mode |
| `render_layered_stone_wall_4096_tiled` | 88,547.2 | 4431.5 | eval 86.90 s, streaming+tiled mode, 8 files SHA-256 equal, saves 3450.2 MB |
| `batch_first_run` | 48.7 | 22.8 | 3 jobs, 3 ok, 0 resumed, 3 log files, report wall 42 ms |
| `batch_resume_run` | 6.0 | 22.8 | 3 jobs, 3 ok, 3 resumed, 3 log files, report wall 1 ms, output hashes equal |

Notes: the three heavy presets run at 4096 px with `GLAZE_EVAL_STREAMING=1` and `--no-previews`; the JSON records the SHA-256 of all seven maps and `preview_tiled.png` for every 4096 px case. Single-pass and tiled runs are compared file by file for brick_wall and layered_stone_wall. Batch cases use the 3-job example manifest at 64 px with per-job logs and compare exported file hashes between the first and resumed runs. The v2.6.0 benchmark remains in [`benchmarks/v260.json`](../benchmarks/v260.json).

## v2.8.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`bash scripts/bench_v280.sh` / `python3 scripts/bench_v280.py` writes `benchmarks/v280.json` and prints Markdown tables. Benchmark VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU. All timings are CPU wall-clock timings on this VM (release build, fresh helper process per run, peak RSS = Linux `ru_maxrss` of that process alone); no hardware-GPU timing and no comparison to other tools is claimed.

| Case | Runs | Wall ms (runs) | Median wall ms | Peak RSS MB | v2.7.0 peak MB | Saved MB | Maps equal v2.7.0 |
| --- | ---: | --- | ---: | ---: | ---: | ---: | --- |
| `render_painted_metal_4096_streamed` | 1 | 130,480.7 | 130,480.7 | 2825.6 | 5001.9 | 2176.3 | true (8 files) |
| `render_engine_trim_4096_streamed` | 1 | 126,306.5 | 126,306.5 | 2825.9 | 5002.0 | 2176.1 | true (8 files) |
| `render_laminated_floor_4096_streamed` | 1 | 85,066.4 | 85,066.4 | 2122.0 | 5130.4 | 3008.4 | true (8 files) |

Image decode cache on `examples/materials/v260_image_relative.glaze` at 128 px (3 runs each; fresh cache folder for cold, same folder for warm):

| Case | Runs | Wall ms (runs) | Median wall ms | Disk timing median ms | Disk hits / misses |
| --- | ---: | --- | ---: | ---: | --- |
| `image_cache_cold_miss` | 3 | 24.886, 13.226, 21.542 | 21.5 | 5.042 (miss) | 0 / 1 |
| `image_cache_warm_hit` | 3 | 13.426, 19.231, 22.313 | 19.2 | 1.244 (hit) | 1 / 0 |

Notes: the 4096 px cases run `glaze render <preset>.glaze --size 4096 --no-previews --out <dir>` with `GLAZE_EVAL_STREAMING=1`; all 8 files per preset (`basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`, `preview_tiled.png`) match the v2.7.0 SHA-256 values in `benchmarks/v270.json`. Saved MB is the peak difference against `benchmarks/v270.json` (painted_metal 5001.9, engine_trim 5002.0, laminated_floor 5130.4 MB). The cache cases run `glaze eval examples/materials/v260_image_relative.glaze --size 128 --json` and read the `image_disk_cache` object; cold vs warm saves 2.3 ms wall, disk timing saves 3.798 ms. JSON is committed in `benchmarks/v280.json`.

## v2.9.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`bash scripts/bench_v290.sh` / `python3 scripts/bench_v290.py` writes [`benchmarks/v290.json`](../benchmarks/v290.json).
VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64,
15,988 MiB RAM, no hardware GPU. All timings are CPU wall-clock timings on this VM (release build, fresh helper
process per run, peak RSS = Linux `ru_maxrss` of that process alone); no hardware-GPU timing and no comparison
to other tools is claimed. Cases: streamed batch at 4096 px (painted_metal, seven generic PNG8 maps, per-job log
and MemoryReport), streamed queue at 4096 px (painted_metal, basecolor generic PNG8, `--queue-log-dir`), streamed
export at 2048 px (painted_metal, basecolor generic PNG8, custom `--spill-dir`) and queue logs on the four-job
example queue at 128 px (3 runs).
| Case | Runs | Median wall ms | Peak RSS MB | Spill written MB | Peak spill MB | Streamed maps | SHA-256 pinned |
| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |
| `batch_painted_metal_4096_streamed` | 1 | 178801.8 | 2826.3 | 3072.0 | 3072.0 | True | True |
| `queue_painted_metal_4096_streamed` | 1 | 207578.3 | 2825.8 | 3072.0 | 3072.0 | True | True |
| `export_painted_metal_2048_streamed` | 1 | 28605.9 | 810.0 | 768.0 | 768.0 | True | - |
| `queue_example_128_logs` | 3 | 103.9 | 23.1 | - | - | - | - |

All values are CPU wall timings and peak RSS on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, 15,988 MiB RAM, no hardware GPU). No hardware GPU timing and no comparison to other tools is claimed. JSON: `benchmarks/v290.json`.

## v3.0.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`python3 scripts/bench_v300.py` wrote `benchmarks/v300.json`. VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor,
4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU. All timings are CPU wall-clock
measurements from the CLI JSON reports (`eval_ms`, `export_ms`, `wall_ms`) and `peak_rss_kb` is
`MemoryReport.peak_rss_kb`; no hardware-GPU timing and no comparison to other tools is claimed. The benchmark
projects are copies of `examples/materials/painted_metal.glaze` and `engine_trim.glaze` with the default channel
pack enabled so all seven maps plus `packed.png` are exported and SHA-256 compared. Serial uses `--threads 1` and
`GLAZE_INCREMENTAL_CACHE=0`; parallel uses `--threads 4` and `GLAZE_INCREMENTAL_CACHE=0`; the incremental case
populates the disk cache with `--threads 4`, edits `base_metal` `value` by −0.2, reruns with the same cache, and
compares every output SHA-256 with a fresh serial render of the edited project. No hardware GPU timing is measured
or claimed.

**Parallel evaluation (fresh render, disk cache off)**

| Case | Serial eval ms (1 thread) | Parallel eval ms (4 threads) | Eval speedup | Serial wall ms | Parallel wall ms | Serial peak RSS MB | Parallel peak RSS MB | Outputs SHA-256 equal |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `painted_metal 2048 px` | 23,857.7 | 17,658.1 | 1.351x | 25,424.6 | 19,579.8 | 1,194.0 | 1,226.2 | 8/8 true |
| `painted_metal 4096 px` | 184,087.0 | 137,341.2 | 1.340x | 192,863.7 | 144,513.8 | 4,746.1 | 4,554.3 | 8/8 true |
| `engine_trim 2048 px` | 24,499.1 | 18,547.7 | 1.321x | 26,323.8 | 20,219.5 | 1,193.9 | 1,178.1 | 8/8 true |
| `engine_trim 4096 px` | 156,768.8 | 120,145.0 | 1.305x | 163,234.0 | 127,479.5 | 4,745.9 | 4,554.3 | 8/8 true |

**Incremental rerun after one edit (`base_metal` `value` 0.94 → 0.74)**

| Case | Cold eval ms | Rerun eval ms | Fresh serial eval ms | Rerun speedup vs fresh serial | Hits | Misses | Cache load ms | Cache store ms | Rerun peak RSS MB | Fresh serial peak RSS MB | Rerun wall ms | Outputs SHA-256 equal |
| --- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | --- |
| `painted_metal 2048 px` | 29,512.6 | 8,347.3 | 26,356.7 | 3.158x | 38 | 3 | 1,827.8 | 3,746.0 | 1,001.6 | 1,194.1 | 10,756.4 | 8/8 true |
| `painted_metal 4096 px` | 164,449.4 | 28,938.9 | 168,539.2 | 5.824x | 38 | 3 | 19,157.6 | 3,960.2 | 3,977.6 | 4,746.1 | 37,692.4 | 8/8 true |
| `engine_trim 2048 px` | 22,225.2 | 5,352.0 | 25,738.3 | 4.809x | 38 | 3 | 1,860.1 | 2,430.8 | 1,001.6 | 1,193.9 | 7,475.0 | 8/8 true |
| `engine_trim 4096 px` | 155,819.3 | 28,209.0 | 157,800.5 | 5.594x | 38 | 3 | 17,615.3 | 4,309.2 | 3,977.7 | 4,746.0 | 37,102.6 | 8/8 true |

All four parallel cases used 4 threads (`threads_used` = 4) and wrote the same spill volume as serial (768.0 MB at 2048 px, 3072.0 MB at 4096 px); streamed spill folders were cleaned after each run. Every one of the eight outputs (seven maps plus `packed.png`) matched the serial render by SHA-256 in all four parallel cases and matched the fresh serial edited render by SHA-256 in all four incremental cases. Incremental reruns loaded 38 cached node outputs and evaluated 3 (`cache_hits` = 38, `cache_misses` = 3); cache load time was 1,827.8 ms / 19,157.6 ms / 1,860.1 ms / 17,615.3 ms and cache store time was 3,746.0 ms / 3,960.2 ms / 2,430.8 ms / 4,309.2 ms for painted_metal 2048 / 4096 and engine_trim 2048 / 4096. Parallel speedup is limited by the sequential depth of each material graph and by the 4 logical CPUs of the VM; it is a CPU-only measurement. No hardware GPU timing and no comparison to other tools is claimed. JSON: `benchmarks/v300.json`.

## v3.1.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`scripts/bench_v310.py` wrote [`benchmarks/v310.json`](../benchmarks/v310.json) on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MiB RAM, no hardware GPU), release build, CPU timings only. No hardware GPU timing, no comparison to other tools.

| Measurement | Result |
| --- | --- |
| Editor UI frame time during a cold 4096 px painted_metal refine (`GlazeApp::update_ui`, headless egui loop at 1440x900, 60 Hz pacing) | 5,641 updates, average 1.753 ms, p50 1.447 ms, p95 3.307 ms, max 93.147 ms; refine 101,647.1 ms with 41 misses |
| Time to first 128 px preview after `base_metal` value -0.2 edit | 60.1 ms warm, 150.6 ms cold |
| 2048 px refine after the edit | 3,673.1 ms warm (38 cache hits, 3 misses) vs 16,854.4 ms cold (4.589x) |
| Second painted_metal 2048 px render in the same project | 51 hits, 0 misses, hit rate 100%; wall 3,141.0 ms vs 22,125.7 ms first run |
| Second project namespace isolation | engine_trim wrote `engine_trim-d55ad553`; painted_metal stayed at 41 files / 131,073,077 bytes; no eviction |
| Cached parallel export 2048 px (painted_metal, channel_pack enabled) | 4,197.9 ms wall, 41 hits, 0 misses; all 8 SHA-256 outputs equal to fresh serial |
| Cold parallel export 2048 px | 18,101.7 ms wall, 41 misses; all 8 SHA-256 outputs equal to fresh serial |
| Fresh serial export 2048 px (`--threads 1`, cache off) | 22,403.9 ms wall, eval 21,017.5 ms, peak RSS 1194.0 MB |

The editor UI frame timing drives the real `GlazeApp::update_ui` code in a headless egui loop (the VM has no display server) while the real background refine worker runs; the ladder rows drive the real live workers on a warmed standard-mode cache. All eight outputs means the seven maps plus `packed.png`.


## v3.2.0 benchmarks (CPU timings, VM `nei3k2ikg0`)

`scripts/bench_v320.py` wrote [`benchmarks/v320.json`](../benchmarks/v320.json) on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 15,988 MiB RAM, no hardware GPU), release build, CPU timings only. No hardware GPU timing and no comparison to other tools.

Prompt `rusty iron plate`, seed 42, three variants; incremental cache disabled (`GLAZE_INCREMENTAL_CACHE=0`) for every run.

| Measurement | Result |
| --- | --- |
| Prompt to inserted graph (real Editor model: parse, three-variant generation, strict validation, one undoable insertion; 9 runs, first discarded) | median 0.5 ms, mean 0.585 ms, min 0.456 ms, max 1.29 ms; 24 nodes, 33 links |
| Generated variant 1 render at 1024 px on CPU (4 threads) | 1.03 s run A / 1.194 s run B; all three variants 3.555 s / 3.459 s wall |
| Generated variant 1 render at 2048 px on CPU (4 threads) | 4.925 s run A / 5.871 s run B; all three variants 16.638 s / 16.972 s wall |
| Byte-identical rerenders at 1024 px | true; every `.glaze` and all 8 PNG outputs per variant match by SHA-256 across two runs |
| Byte-identical rerenders at 2048 px | true; every `.glaze` and all 8 PNG outputs per variant match by SHA-256 across two runs |

Per-variant render seconds include CPU evaluation plus PNG map export (basecolor, height, normal, roughness, metallic, ao, orm and tiled preview). `glaze-app --bench-design-json` measures prompt-to-inserted-graph time in the real `Editor` model. JSON includes the SHA-256 hashes for both runs and sizes.


## v3.3.0 benchmark (custom recipes, blends and batch design)

`python3 scripts/bench_v330.py` writes [`benchmarks/v330.json`](../benchmarks/v330.json). VM: `nei3k2ikg0`, AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, no hardware GPU. All timings are CPU wall times on this VM (release build, incremental cache disabled); no hardware-GPU timing and no comparison to other tools is claimed.

| Measurement | Result |
|---|---|
| Prompt `rusty iron plate` to inserted graph (Editor model: parse, 3 variants, strict validation, one undoable insert; 9 iterations, 1 warmup discarded) | median **0.701 ms**, mean 0.697 ms (min 0.65 ms, max 0.759 ms); 24 nodes, 33 links |
| Two-material blend prompt `rusty iron with brass rivets` to inserted graph | median **1.195 ms**, mean 1.227 ms (min 1.155 ms, max 1.541 ms); 50 nodes, 67 links |
| 20-prompt batch, default variants (3), `glaze design --file prompts.txt --out DIR --seed 42 --threads 4 --json` | **0.034 s** wall run A, 0.032 s run B; statuses: 19 done, 1 fallback; 6 blends; 60 variant projects; 81 files |
| Byte-identical reruns of every produced file | 80 non-report files (60 `.glaze` projects + 20 `design.json` manifests) byte-identical by SHA-256; `design-report.json` equal with only wall-time fields and the absolute output folder removed |

The 20 batch prompts cover all 12 built-in recipes, both shipped user-supplied recipes (`terracotta`, `moss`), three blend prompts, one unblendable fallback prompt, scale words and wear words. `design-report.json` carries measured wall times, so its timing fields differ between runs by nature.

## v3.4.0 CPU benchmark on VM `nei3k2ikg0`

`python3 scripts/bench_v340.py` ran the release CLI on **VM `nei3k2ikg0`** (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, x86_64, 15,988 MiB RAM, **no hardware GPU**; CPU timings only, no GPU timing and no other-tool comparison is claimed). The machine-readable results are in [`benchmarks/v340.json`](../benchmarks/v340.json). All timings are CLI wall-clock times on that VM including process start; the first run of each loop is discarded as a warmup, and the incremental cache is disabled.

| Measurement | Command / workload | Runs | Result |
|---|---|---|---|
| Recipe save | `glaze recipes save` on a 3-material 1024 px graph (97 nodes, 134 links, 2 layers) | 8 | Median **5.5 ms**, mean 5.9 ms |
| Round-trip install | `glaze recipes install` of the saved spec into an isolated recipes folder | 8 | Median **6.0 ms**, mean 5.9 ms; installed file byte-identical to saved; nodes/links/layers/params equal source |
| Three-material blend build + render at 1024 px | `glaze design "rusty iron with brass rivets and worn leather" --variants 1 --seed 42 --render --size 1024 --json` | 4 | Total median **2,637.6 ms** (mean 2,648.9), render median **2,540.0 ms**; 97 nodes, 134 links, 2 layers, 3 materials; 11 produced files byte-identical on rerun |
| Four-material blend build + render at 1024 px | `glaze design "rusty iron with brass rivets, wet slate and copper trim" --variants 1 --seed 42 --render --size 1024 --json` | 4 | Total median **3,198.6 ms** (mean 3,168.1), render median **3,100.5 ms**; 126 nodes, 171 links, 3 layers, 4 materials; 11 produced files byte-identical on rerun |
| 20-prompt batch with N-way prompts | `glaze design --file prompts.txt --out DIR --variants 1 --seed 42 --threads 4 --render --size 256 --json` (includes 2 three-material, 1 four-material and 1 fallback prompt) | 2 independent runs | Run A **1.735 s**, run B **1.673 s**; 20 variants, 221 files, 19 done / 1 fallback, 9 blends (2 three-material, 1 four-material), 1 user-supplied recipe; all 220 non-report files including PNG maps byte-identical by SHA-256; `design-report.json` equal with timing fields and output folder removed |

Recipe round-trip checks in the benchmark compare the saved JSON against the source project: node ids, types and parameter values equal, links equal, layers equal, a params block present, and the installed file byte-identical to the saved file. Saving twice is also checked for reproducible bytes. Blend reruns compare every `.glaze`, PNG map, tiled preview and manifest (all except `design.json`, which records the output folder and render seconds; its other fields are equal).

## v3.5.0 recipe variations, seam proof and export presets

`python3 scripts/bench_v350.py` ran on VM `nei3k2ikg0` on 2026-12-24 with release Glaze 3.5.0: AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16,371,860 kB RAM, no hardware GPU. All timings are CPU wall times on that VM (CLI process startup included, incremental cache disabled, 4 threads); no hardware GPU timing is measured or claimed. Results are committed in [`benchmarks/v350.json`](../benchmarks/v350.json).

| Measurement | Command | Runs | Result |
|---|---|---|---|
| Recipe variations, 8 variations with renders | `glaze recipes vary bench_variations.json --count 8 --seed 42 --out DIR --render --json` | 2 | Median **359.8 ms** (run A 363.5 ms, run B 356.2 ms); 8 `variation-NN` folders with `.glaze`, 7 PBR maps, `preview_tiled.png`, `manifest.json` and `variation.json` (11 files each, 88 files compared); every file byte-identical on rerun. `recipes validate` 4.4 ms. Resume pass: **22.2 ms**, 8 resumed, 0 generated. |
| Seam proof at 1024 px | `glaze check seam deco_starburst.glaze --size 1024 --json` | 2 | Median **598.2 ms**; 7 maps, 14,336 boundary pixels, mean absolute error 0.000098, max 0.001028, 0.00% over threshold 0.06, PASS. JSON identical on rerun. |
| Seam proof at 2048 px | `glaze check seam deco_starburst.glaze --size 2048 --json` | 2 | Median **3,668.2 ms**; 7 maps, 28,672 boundary pixels, mean absolute error 0.000049, max 0.000501, 0.00% over threshold 0.06, PASS. JSON identical on rerun. |
| Export preset save | `glaze export-preset save ... --name "Bench <target>" --target <target> --format png8 --size 256 --maps basecolor,normal,orm --json` | 1 per target | 2.5 ms generic, 2.4 ms unity, 2.5 ms unreal, 2.5 ms gltf, 5.8 ms usd (upserting into the same project). |
| Export preset apply through every target | `glaze export-preset apply ... --name "Bench <target>" --out DIR --json` | 2 per target | Median: generic **43.6 ms** (4 files), unity **40.0 ms** (4), unreal **38.3 ms** (4), gltf **37.3 ms** (5), usd **33.7 ms** (5). Every produced file was byte-identical on the rerun for all five targets. |

Variation seeds were deterministic: 42, 779908, 635141, 415006, 270239, 125472, 905338, 760571. Resolutions were 384 px for variations 1 and 4 and 256 px for the others; changed parameters covered `seed`, `base_scale`, `scale`, `wear` and `resolution` from the declared block only. The top-level `variations.json` report matched across reruns after removing timing, absolute output paths and resume flags; all 88 files inside the `variation-NN` folders matched byte for byte. Every run had `all_checks_passed: true`.

## v3.6.0 graph tools and curve-edited render

`python3 scripts/bench_v360.py` ran on VM `nei3k2ikg0` on 2026-12-24 with release Glaze 3.6.0: AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16,371,860 kB RAM, no hardware GPU. All timings are CPU wall times on that VM (CLI process startup included, incremental cache disabled, 4 threads); no hardware GPU timing is measured or claimed. Results are committed in [`benchmarks/v360.json`](../benchmarks/v360.json).

| Measurement | Command | Runs | Result |
|---|---|---|---|
| Graph tidy on the largest shipped example `examples/materials/painted_metal.glaze` (41 nodes) | `glaze graph tidy DIR/painted_metal.glaze --in-place --json` | 3 | Median **3.7 ms** (run A 3.7 ms, run B 3.8 ms, run C 3.7 ms); 7 dependency layers, 41 nodes moved, 1980x1470 canvas. Second tidy on the same file: **3.5 ms**, 0 moved. Independently tidied fresh copies are byte-identical. |
| Unused-node scan | `glaze graph unused DIR/painted_metal.glaze --json` | 3 | Median **2.8 ms** (2.6 / 2.8 / 2.8 ms); 7 unused nodes in painted_metal. On the 60-node selection fixture (rusted_metal plus unused noise nodes): 33 unused, **2.7 ms**. |
| Collapse round trip on a 60-node selection | `glaze graph collapse FILE --nodes <60 ids> --name "Bench 60" --json` then `glaze groups expand FILE --out OUT` | 2 | Collapse median **6.4 ms** (6.3 / 6.6 ms); expand median **3.6 ms** (3.1 / 4.1 ms). 60 nodes collapsed into one group, 0 exposed inputs, 5 exposed outputs, 36 internal links, 2 remaining top-level nodes; expanded graph has 61 nodes, 41 connections, 0 groups, identical node ids and connection set to the input. |
| Curve-edited graph render | `glaze render curve-edited.glaze --out DIR --size 256 --no-previews` with `curve_gradient.curve = 0,0;0.25,0.08;0.75,0.92;1,1` | 2 | Median **19.0 ms** (run A 19.5 ms, run B 18.5 ms); all **9** produced files (7 maps, `manifest.json`, `preview_tiled.png`) byte-identical by SHA-256 on rerun, same file list. |

Every measurement had `all_checks_passed: true`. The 60-node fixture has no layer stack so all 60 non-terminal nodes can be collapsed into a valid group.

## v3.7.0 node previews, levels editor and histograms (VM `nei3k2ikg0`, CPU only)

Measured on 2026-12-24 on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16,371,860 kB RAM, no hardware GPU), release build, 4 threads, CPU timings only. `scripts/bench_v370.py` drives `cargo run --release -p glaze-app --example bench_v370` and the release `glaze` binary; JSON is committed in `benchmarks/v370.json`.

| Measurement | Runs | Result |
|---|---|---|
| Canvas previews on 120-node `brick_wall` graph at 96 px | 1 cold + 1 warm | Cold **27.415 ms**, 120 evaluated, 0 cached; warm **7.279 ms**, 120 cached, 0 evaluated, outputs byte-identical. All 120 previews ready, 128 connections. |
| Throttled preview path vs direct edit | 12 submits | 12 submits in **0.194 ms** total (avg **0.016 ms**), 1 worker completion after 99.299 ms settle; a direct synchronous edit took **22.715 ms** (110 evaluated, 10 cached). |
| Levels editor | 1 input histogram + 1 apply | Input histogram at 128 px, 96 bins, 16,384 pixels: **0.504 ms**; apply: **5.651 ms** (3 evaluated, 18 cached); Auto levels from real percentiles gives low 0.4180, high 1.0. |
| CLI histogram over 7 maps, 32 bins | 3 runs per size | 1024 px median **1255.81 ms** (1,273.34 / 1,255.81 / 1,139.25 ms); 2048 px median **6004.27 ms** (5,977.44 / 6,004.27 / 6,342.28 ms). Reruns byte-identical (JSON SHA-256 `e2ca4256…` at 1024 and `fcfd3b35…` at 2048). |
| Render reruns | 2 | 9 files byte-identical, manifest SHA-256 `e76d533d0bb18cc3c580383bfb4ff6a061ee10414632425bd1c0f01e0e251f0f`. |

All rerun checks (`histogram_1024_reruns_identical`, `histogram_2048_reruns_identical`, `render_reruns_identical`, `warm_outputs_byte_identical`) were true.

## v3.8.0 layer stack flatten and free-form groups (VM `nei3k2ikg0`, CPU only)

Measured on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core, 4 logical CPUs, kernel 7.0.0-38-generic, 16371860 kB RAM, no hardware GPU), release build, `GLAZE_THREADS=4`, incremental cache disabled, CPU timings only; no hardware GPU claim. Harness `scripts/bench_v380.py`, helper `crates/glaze-app/examples/bench_v380.rs`, JSON `benchmarks/v380.json`.

| Measurement | Result |
|---|---|
| Flatten `painted_metal` (2 layers, 41 -> 43 nodes, 52 -> 70 connections, 3 pruned, 5 new ids) | 0.548 ms; maps identical at 64 and 512 px |
| Flatten `engine_trim` (2 layers, 41 -> 43 nodes, 3 pruned, 5 new ids) | 0.655 ms; maps identical at 64 and 512 px |
| Flatten `laminated_floor` (2 layers, 38 -> 41 nodes, 3 pruned, 6 new ids) | 0.451 ms; maps identical at 64 and 512 px |
| Flatten `layered_stone_wall` (1 layer, 27 -> 29 nodes, 2 pruned, 4 new ids) | 0.402 ms; maps identical at 64 and 512 px |
| CLI `glaze layers flatten --json` median (painted_metal / engine_trim / laminated_floor / layered_stone_wall) | 3.25 / 5.47 / 4.23 / 2.79 ms; JSON reruns byte-identical |
| 512 px export, live vs flattened, all seven PNG hashes identical | all four presets |
| Group definition edits in `terrain_material` (`stone_base`, 2 instances): add, connect, move, delete | 0.133 ms total, 0.033 ms average; 4 undo steps restore baseline; both instances updated |

Deterministic fields matched between two helper runs; CLI flatten JSON reruns and all 512 px PNG hashes matched.


## v3.9.0 node profiler (VM `nei3k2ikg0`, CPU only)

Measured on VM `nei3k2ikg0` (AMD Ryzen 7 3800X 8-Core Processor, 4 logical CPUs, x86_64, kernel 7.0.0-38-generic, 16371860 kB RAM, no hardware GPU), release build, CPU timings only, incremental cache disabled for the helper, `GLAZE_THREADS=4` for CLI runs. No GPU numbers are recorded and no claims are made about other tools. JSON: `benchmarks/v390.json`; helper: `crates/glaze-app/examples/bench_v390.rs`, `scripts/bench_v390.py`.

- **Byte identity:** maps rendered with profiling are identical to maps rendered without profiling at 64 and 512 px for `painted_metal`, `engine_trim` and `layered_stone_wall` (raw hashes and PNG bytes), and CLI cold/warm runs pin the same seven map hashes.
- **Profile helper medians (3 runs per config, 512 px):**
  - `painted_metal`: 4 threads graph 425.391 ms, node total 796.282 ms, parallel share 46.58%, 6 parallel waves, max parallelism 4; 1 thread graph 725.714 ms, share 0.0%.
  - `engine_trim`: 4 threads graph 529.979 ms, node total 1019.526 ms, parallel share 46.6%, 6 parallel waves, max 4; 1 thread graph 750.126 ms, share 0.0%.
  - `layered_stone_wall`: 4 threads graph 376.782 ms, node total 679.127 ms, parallel share 45.33%, 5 parallel waves, max 4; 1 thread graph 507.71 ms, share 0.0%.
  - Single-run plain vs profiled 512 px helper evaluation: `painted_metal` 549.602 vs 501.469 ms, `engine_trim` 486.634 vs 562.103 ms, `layered_stone_wall` 356.561 vs 366.513 ms (profiling adds timing and map-hash work).
- **CLI `glaze profile --size 512 --top 5 --json` (4 threads):** cold / warm wall time: `painted_metal` 676.772 / 206.062 ms, `engine_trim` 853.006 / 256.6 ms, `layered_stone_wall` 531.553 / 202.046 ms. Cold runs evaluated 41 / 41 / 27 nodes; warm runs cached all 41 / 41 / 27 nodes with 41 / 41 / 27 cache hits and 0 evaluated nodes. Warm reruns were identical apart from timings; cold and warm map hashes were identical; all seven canonical map hashes were pinned.
