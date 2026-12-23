#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.5.0.

Measures wall time and peak RSS (Linux ru_maxrss) on the current VM for:
  - image node evaluation at 1024 and 2048 px (PNG source, sRGB + linear nodes),
  - channel pack render at 1024 px (8-bit RGBA PNG),
  - bake-to-mesh-UVs at 1024 and 2048 px (five PBR maps + coverage report).
Writes benchmarks/v250.json and prints a Markdown table. Run from the
repository root:

    python3 scripts/bench_v250.py

The helper mode `--measure` is used internally so every measured command runs
in its own fresh process and gets its own peak RSS value.
"""
import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
IMAGE_MAT = ROOT / "examples/materials/v250_image_input.glaze"
PACK_MAT = ROOT / "examples/materials/v250_channel_pack.glaze"
BAKE_MAT = ROOT / "examples/materials/brick_wall.glaze"
MESH = ROOT / "examples/meshes/v230_notched_block.obj"
BENCH_TMP = Path("/tmp/glaze-bench-v250")


def measure(argv):
    """Run one command and return wall ms, peak RSS KiB, exit code and output."""
    start = time.perf_counter()
    proc = subprocess.run(argv, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    wall_ms = (time.perf_counter() - start) * 1000.0
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return {
        "wall_ms": round(wall_ms, 3),
        "peak_rss_kb": int(usage.ru_maxrss),
        "returncode": proc.returncode,
        "stdout": proc.stdout.decode("utf-8", "replace"),
        "stderr": proc.stderr.decode("utf-8", "replace"),
    }


def helper_measure(argv):
    print(json.dumps(measure(argv)))


def run_measure(argv):
    proc = subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), "--measure", *argv],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.decode("utf-8", "replace"))
    return json.loads(proc.stdout.decode("utf-8"))


def cpu_model():
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first")

    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)

    cases = [
        {
            "id": "image_eval_1024",
            "kind": "image",
            "size": 1024,
            "runs": 3,
            "description": "Evaluate v250_image_input.glaze at 1024 px: two image nodes read a 256x256 PNG (sRGB + linear, tileable wrap) and drive base colour and height",
            "argv": [str(BIN), "eval", str(IMAGE_MAT), "--size", "1024", "--device", "cpu", "--json"],
            "out": None,
        },
        {
            "id": "image_eval_2048",
            "kind": "image",
            "size": 2048,
            "runs": 2,
            "description": "Evaluate v250_image_input.glaze at 2048 px with streaming evaluation",
            "argv": [str(BIN), "eval", str(IMAGE_MAT), "--size", "2048", "--device", "cpu", "--json"],
            "out": None,
        },
        {
            "id": "channel_pack_render_1024",
            "kind": "pack",
            "size": 1024,
            "runs": 3,
            "description": "Render the saved 16-bit channel pack of v250_channel_pack.glaze at 1024 px (R=basecolor, G=roughness, B=metallic inverted, A=ao:out) to RGBA PNG",
            "argv": [str(BIN), "channel-pack", str(PACK_MAT), "--out", str(BENCH_TMP / "pack.png"), "--size", "1024", "--json"],
            "out": BENCH_TMP / "pack.png",
        },
        {
            "id": "bake_mesh_1024",
            "kind": "mesh",
            "size": 1024,
            "runs": 3,
            "description": "Bake 5 PBR maps of brick_wall.glaze into the UV layout of v230_notched_block.obj at 1024 px with 4 px padding and UV island dilation",
            "argv": [str(BIN), "bake-mesh", str(BAKE_MAT), "--mesh", str(MESH), "--out", str(BENCH_TMP / "uv1024"), "--size", "1024", "--padding", "4", "--json"],
            "out": BENCH_TMP / "uv1024",
        },
        {
            "id": "bake_mesh_2048",
            "kind": "mesh",
            "size": 2048,
            "runs": 2,
            "description": "Bake 5 PBR maps of brick_wall.glaze into the UV layout of v230_notched_block.obj at 2048 px with 4 px padding and UV island dilation",
            "argv": [str(BIN), "bake-mesh", str(BAKE_MAT), "--mesh", str(MESH), "--out", str(BENCH_TMP / "uv2048"), "--size", "2048", "--padding", "4", "--json"],
            "out": BENCH_TMP / "uv2048",
        },
    ]

    results = []
    for case in cases:
        runs = case["runs"]
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if case["kind"] == "mesh":
                shutil.rmtree(case["out"], ignore_errors=True)
            elif case["kind"] == "pack":
                if case["out"].exists():
                    case["out"].unlink()
            measured = run_measure(case["argv"])
            if measured["returncode"] != 0:
                raise RuntimeError(f"{case['id']} failed ({measured['returncode']}): {measured['stderr']}")
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        shown_argv = [str(a) for a in case["argv"]]
        entry = {
            "id": case["id"],
            "description": case["description"],
            "command": " ".join(a.replace(str(ROOT) + "/", "") for a in shown_argv),
            "runs": runs,
            "wall_ms_runs": walls,
            "median_wall_ms": round(statistics.median(walls), 3),
            "peak_rss_kb": max(rss),
            "peak_rss_mb": round(max(rss) / 1024.0, 1),
            "peak_rss_kb_runs": rss,
        }
        payload = json.loads(last["stdout"])
        if case["kind"] == "image":
            passes = payload.get("passes", [])
            entry.update({
                "resolution": payload.get("size"),
                "device_used": payload.get("device", {}).get("used"),
                "eval_ms": passes[0].get("ms") if passes else None,
                "nodes_evaluated": passes[0].get("evaluated_nodes") if passes else None,
                "total_nodes": passes[0].get("total_nodes") if passes else None,
                "mode": payload.get("mode"),
            })
        elif case["kind"] == "pack":
            entry.update({
                "resolution": payload.get("resolution"),
                "bit_depth": payload.get("bit_depth"),
                "bytes": payload.get("bytes"),
                "channels": [
                    {"channel": c["channel"], "source": c["source"], "invert": c["invert"]}
                    for c in payload.get("channels", [])
                ],
            })
        elif case["kind"] == "mesh":
            report = payload["report"]
            entry.update({
                "resolution": report.get("size"),
                "padding": report.get("padding"),
                "triangles": report.get("triangles"),
                "coverage_percent": report.get("coverage_percent"),
                "rasterised_pixels": report.get("rasterised_pixels"),
                "dilated_pixels": report.get("dilated_pixels"),
                "raster_ms": report.get("raster_ms"),
                "encode_ms": report.get("encode_ms"),
                "report_total_ms": report.get("total_ms"),
                "eval_ms": payload.get("eval_ms"),
                "output_bytes": report.get("output_bytes"),
                "files": len(report.get("files", [])),
            })
        results.append(entry)

    shutil.rmtree(BENCH_TMP, ignore_errors=True)

    vm = {
        "hostname": platform.node(),
        "cpu_count": os.cpu_count() or 0,
        "cpu_model": cpu_model(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": 0,
        "hardware_gpu": False,
        "vulkan_adapter": "llvmpipe (software Vulkan, no hardware GPU)",
    }
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                vm["memory_total_kb"] = int(line.split()[1])
                break
    except OSError:
        pass

    report = {
        "benchmark": "v250",
        "version": "2.5.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "runs_per_case": {c["id"]: c["runs"] for c in cases},
        "vm": vm,
        "cases": results,
        "notes": [
            "All numbers are wall-clock times measured on this VM only; no hardware-GPU, other-machine or competitor claims are made.",
            "Peak memory is the maximum RSS (ru_maxrss) of the measured process tree for each run, reported as the highest of the runs.",
            "image_eval rows use the CPU evaluator on examples/materials/v250_image_input.glaze, whose two image nodes decode examples/textures/v250_pattern.png each evaluation; eval_ms comes from the eval JSON pass and median_wall_ms includes process start and graph load.",
            "channel_pack_render_1024 writes a 16-bit RGBA PNG from the saved channel pack (R=basecolor, G=roughness, B=metallic inverted, A=ao:out) at 1024 px.",
            "bake_mesh rows evaluate brick_wall.glaze at the same resolution, rasterise the 128-triangle UV layout of examples/meshes/v230_notched_block.obj with 4 px padding and island dilation, and write five 8-bit PNG maps plus mesh-bake.json; coverage_percent, rasterised_pixels, raster_ms and encode_ms come from that report.",
        ],
    }
    out_path = ROOT / "benchmarks/v250.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |")
    print("| --- | ---: | --- | ---: | --- |")
    for e in results:
        if e["id"].startswith("image"):
            result = (
                f"eval {e['eval_ms']:.1f} ms at {e['resolution']} px, {e['nodes_evaluated']} nodes, "
                f"device {e['device_used']}"
            )
        elif e["id"].startswith("channel"):
            result = f"{e['resolution']} px, {e['bit_depth']}-bit RGBA, {e['bytes']} bytes"
        else:
            result = (
                f"{e['resolution']} px, {e['files']} maps, {e['coverage_percent']:.2f}% coverage, "
                f"{e['rasterised_pixels']} covered px, {e['dilated_pixels']} dilated px, "
                f"raster {e['raster_ms']:.1f} ms, encode {e['encode_ms']:.1f} ms"
            )
        print(
            f"| {e['id']} | {e['median_wall_ms']:.3f} | "
            f"{', '.join(f'{w:.3f}' for w in e['wall_ms_runs'])} | {e['peak_rss_mb']:.1f} | {result} |"
        )
    print()
    print(
        f"VM `{vm['hostname']}`: {vm['cpu_count']} logical CPUs ({vm['cpu_model']}), "
        f"kernel {vm['kernel']}, no hardware GPU (llvmpipe software Vulkan)."
    )


if __name__ == "__main__":
    main()
