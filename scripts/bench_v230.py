#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.3.0.

Measures wall time and peak RSS (Linux ru_maxrss) on the current VM for real
3D mesh AO baking (BVH rays), the v2.3 Designer filter material, the mesh-bake
material, Unreal/Unity/glTF preset exports with displaced OBJ mesh and an
attached mesh, queue job priority and queue drain with worker heartbeats.
Writes benchmarks/v230.json and prints a Markdown table. Run from the
repository root:

    python3 scripts/bench_v230.py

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
MESH = ROOT / "examples/meshes/v230_notched_block.obj"
FILTERS_MAT = ROOT / "examples/materials/v230_filters.glaze"
MESH_MAT = ROOT / "examples/materials/v230_mesh_bake.glaze"
JOBS_FILE = ROOT / "examples/queue/jobs.json"
BENCH_TMP = Path("/tmp/glaze-bench-v230")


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
    result = measure(argv)
    print(json.dumps(result))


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


def write_priority_queue(path, priorities):
    """Copy the 4-job example queue with absolute material paths and priorities."""
    raw = json.loads(JOBS_FILE.read_text())
    out_dir = BENCH_TMP / "queue-out"
    for job, prio in zip(raw["jobs"], priorities):
        doc = (JOBS_FILE.parent / job["document"]).resolve()
        job["document"] = str(doc)
        job["out"] = str(out_dir / job["id"])
        job["priority"] = prio
    raw["description"] = "v2.3.0 benchmark priority queue"
    path.write_text(json.dumps(raw, indent=2))


def clean_queue():
    shutil.rmtree(BENCH_TMP / "queue-out", ignore_errors=True)
    state = BENCH_TMP / "jobs.state.json"
    if state.exists():
        state.unlink()


def clean_dir(name):
    shutil.rmtree(BENCH_TMP / name, ignore_errors=True)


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

    runs = int(os.environ.get("GLAZE_BENCH_RUNS", "3"))
    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    PQ_FILE = BENCH_TMP / "jobs.json"
    write_priority_queue(PQ_FILE, [5, 2, -1, 0])

    cases = [
        {
            "id": "mesh_ao_bake_64",
            "description": "Bake 3D mesh AO from examples/meshes/v230_notched_block.obj (105 vertices, 128 triangles), 512 px, 64 rays per vertex, distance 0.5, bias 0.001",
            "argv": [str(BIN), "mesh-ao", str(MESH), "--out", str(BENCH_TMP / "ao64.png"), "--size", "512", "--samples", "64", "--distance", "0.5", "--bias", "0.001", "--json"],
            "clean": True,
            "kind": "mesh_ao",
        },
        {
            "id": "mesh_ao_bake_256",
            "description": "Bake 3D mesh AO from examples/meshes/v230_notched_block.obj, 512 px, 256 rays per vertex, distance 0.5, bias 0.001",
            "argv": [str(BIN), "mesh-ao", str(MESH), "--out", str(BENCH_TMP / "ao256.png"), "--size", "512", "--samples", "256", "--distance", "0.5", "--bias", "0.001", "--json"],
            "clean": True,
            "kind": "mesh_ao",
        },
        {
            "id": "render_v230_filters",
            "description": "Render v230_filters.glaze (auto_levels, histogram_scan, distance out+angle, flood_fill, flood_fill_random_grayscale, warp, value_processor, splatter_circular) at 256 px, all seven maps, no lit preview, CPU",
            "argv": [str(BIN), "render", str(FILTERS_MAT), "--out", str(BENCH_TMP / "filters"), "--size", "256", "--no-previews", "--device", "cpu"],
            "clean": True,
            "kind": "render",
        },
        {
            "id": "render_v230_mesh_bake",
            "description": "Render v230_mesh_bake.glaze (mesh_ao in mesh mode on v230_notched_block.obj) at 256 px, all seven maps, no lit preview, CPU",
            "argv": [str(BIN), "render", str(MESH_MAT), "--out", str(BENCH_TMP / "mesh_bake"), "--size", "256", "--no-previews", "--device", "cpu"],
            "clean": True,
            "kind": "render",
        },
        {
            "id": "preset_unreal_mesh_256",
            "description": "Unreal ORM preset export of v230_mesh_bake.glaze at 256 px with displaced OBJ+MTL mesh attached and recorded in preset.json",
            "argv": [str(BIN), "preset", str(MESH_MAT), "--out", str(BENCH_TMP / "unreal"), "--preset", "unreal", "--size", "256", "--name", "NotchedBlock", "--json"],
            "clean": True,
            "kind": "preset",
        },
        {
            "id": "preset_unity_mesh_256",
            "description": "Unity URP/HDRP metallic-smoothness preset export of v230_mesh_bake.glaze at 256 px with displaced OBJ+MTL mesh attached",
            "argv": [str(BIN), "preset", str(MESH_MAT), "--out", str(BENCH_TMP / "unity"), "--preset", "unity", "--size", "256", "--name", "NotchedBlock", "--json"],
            "clean": True,
            "kind": "preset",
        },
        {
            "id": "preset_gltf_mesh_256",
            "description": "glTF metallic-roughness preset export of v230_mesh_bake.glaze at 256 px with displaced OBJ+MTL mesh attached",
            "argv": [str(BIN), "preset", str(MESH_MAT), "--out", str(BENCH_TMP / "gltf"), "--preset", "gltf", "--size", "256", "--name", "NotchedBlock", "--json"],
            "clean": True,
            "kind": "preset",
        },
        {
            "id": "queue_priority_sequential",
            "description": "Render queue with job priorities 5, 2, -1, 0, 4 jobs at 128 px, sequential (highest priority first)",
            "argv": [str(BIN), "queue", "run", str(PQ_FILE), "--json"],
            "clean": True,
            "kind": "queue",
        },
        {
            "id": "queue_drain_2_workers",
            "description": "Queue drain with 2 local socket workers, 16 px tiles, worker heartbeats and 5000 ms stale-worker timeout, 4 jobs at 128 px, workers stopped at the end",
            "argv": [str(BIN), "queue", "drain", str(PQ_FILE), "--workers", "2", "--stale-timeout-ms", "5000", "--json"],
            "clean": True,
            "kind": "queue",
        },
    ]

    results = []
    for case in cases:
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if case["kind"] == "queue":
                clean_queue()
            elif case["kind"] == "render" and case["clean"]:
                clean_dir("filters" if case["id"] == "render_v230_filters" else "mesh_bake")
            elif case["kind"] == "preset" and case["clean"]:
                clean_dir(case["id"].removeprefix("preset_").removesuffix("_mesh_256"))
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
        try:
            payload = json.loads(last["stdout"])
        except json.JSONDecodeError:
            payload = {}
        if case["kind"] == "mesh_ao":
            st = payload.get("stats", {})
            entry.update({
                "vertices": st.get("vertices"),
                "triangles": st.get("triangles"),
                "samples": st.get("samples"),
                "occluded_vertices": st.get("occluded_vertices"),
                "mean_vertex_ao": st.get("mean_vertex_ao"),
                "output_bytes": payload.get("bytes"),
            })
        elif case["kind"] == "render":
            out_dir = BENCH_TMP / ("filters" if case["id"] == "render_v230_filters" else "mesh_bake")
            files = [p for p in out_dir.rglob("*") if p.is_file()] if out_dir.exists() else []
            entry.update({
                "output_files": len(files),
                "output_bytes": sum(p.stat().st_size for p in files),
            })
        elif case["kind"] == "preset":
            key = case["id"].removeprefix("preset_").removesuffix("_mesh_256")
            out_dir = BENCH_TMP / key
            files = [p for p in out_dir.rglob("*") if p.is_file()] if out_dir.exists() else []
            report = payload.get("report", {})
            mesh = report.get("mesh") or {}
            entry.update({
                "engine": report.get("engine"),
                "normal_flips_green": report.get("normal_flips_green"),
                "map_files": len(report.get("files", [])),
                "mesh_vertices": mesh.get("vertices"),
                "mesh_triangles": mesh.get("triangles"),
                "output_files": len(files),
                "output_bytes": sum(p.stat().st_size for p in files),
            })
        elif case["kind"] == "queue":
            entry.update({
                "jobs_ok": payload.get("ok"),
                "jobs_failed": payload.get("failed"),
                "workers_stopped": len(payload.get("workers", [])),
                "tiles_total": payload.get("tiles_total", 0),
                "tiles_done": payload.get("tiles_done", 0),
                "requeues": payload.get("requeues", 0),
                "drained": payload.get("drained"),
                "export_ms": payload.get("total_export_ms"),
                "output_bytes": payload.get("total_output_bytes"),
            })
        results.append(entry)

    clean_queue()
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
        "benchmark": "v230",
        "version": "2.3.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "runs_per_case": runs,
        "vm": vm,
        "cases": results,
        "notes": [
            "All numbers are wall-clock times measured on this VM only; no hardware-GPU, other-machine or competitor claims are made.",
            "Peak memory is the maximum RSS (ru_maxrss) of the measured process tree for each run, reported as the highest of the runs.",
            "Mesh AO cases parse the OBJ, build a BVH over its triangles, trace hemisphere rays per vertex and rasterise the UV-space AO map on the CPU.",
            "Render rows evaluate and export all seven maps at 256 px on the CPU with no lit preview.",
            "Preset rows evaluate the material, write the engine maps and preset.json, and also export the displaced OBJ mesh (4,753 vertices, 9,216 triangles) with its MTL next to the maps.",
            "Queue rows use local worker processes over loopback sockets with 16 px tiles. The drain row uses worker heartbeats, a 5000 ms stale-worker timeout and stops its workers when the queue is empty.",
        ],
    }
    out_path = ROOT / "benchmarks/v230.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Command | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |")
    print("| --- | --- | ---: | --- | ---: | --- |")
    for e in results:
        if e["id"].startswith("queue"):
            result = (
                f"{e.get('jobs_ok')} ok, {e.get('workers_stopped')} worker(s) stopped, "
                f"{e.get('tiles_done')}/{e.get('tiles_total')} tiles"
            )
        elif e["id"].startswith("render"):
            result = f"{e.get('output_files')} files, {e.get('output_bytes')} bytes"
        elif e["id"].startswith("preset"):
            result = (
                f"{e.get('engine')}, {e.get('map_files')} maps + mesh, "
                f"{e.get('output_files')} files, {e.get('output_bytes')} bytes"
            )
        else:
            result = (
                f"{e.get('vertices')} vertices, {e.get('triangles')} tris, "
                f"{e.get('samples')} samples, {e.get('output_bytes')} bytes"
            )
        cmd = e["command"].replace(str(BIN).replace(str(ROOT) + "/", ""), "glaze")
        print(
            f"| {e['id']} | `{cmd}` | {e['median_wall_ms']:.3f} | "
            f"{', '.join(f'{w:.3f}' for w in e['wall_ms_runs'])} | {e['peak_rss_mb']:.1f} | {result} |"
        )
    print()
    print(
        f"VM `{vm['hostname']}`: {vm['cpu_count']} logical CPUs ({vm['cpu_model']}), "
        f"kernel {vm['kernel']}, no hardware GPU (llvmpipe software Vulkan)."
    )


if __name__ == "__main__":
    main()
