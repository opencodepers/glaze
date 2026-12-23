#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.6.0.

Measures wall time and peak RSS (Linux ru_maxrss) on the current VM for the new
v2.6.0 paths, all on the CPU:

  - plugin pack import (strict validation, install, registry reload),
  - plugin pack registry list,
  - deterministic plugin pack export,
  - relative image node evaluation at 1024 px,
  - three image nodes sharing one decoded image in one evaluation run,
  - layer stack flatten into one baked material node at 256 px, with a byte
    comparison of the exported maps before and after flatten.

Writes benchmarks/v260.json and prints a Markdown table. Run from the repository
root:

    python3 scripts/bench_v260.py

The helper mode `--measure` is used internally so every measured command runs in
its own fresh process and gets its own peak RSS value. All timings are CPU
timings on this VM; no hardware GPU is used or claimed.
"""
import hashlib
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
STUDIO_PACK = ROOT / "examples/packs/studio"
REL_IMAGE_MAT = ROOT / "examples/materials/v260_image_relative.glaze"
LAYER_MAT = ROOT / "examples/materials/layered_stone_wall.glaze"
PATTERN = ROOT / "examples/textures/v250_pattern.png"
BENCH_TMP = Path("/tmp/glaze-bench-v260")


def measure(argv):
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


def mem_total_kb():
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1])
    except OSError:
        pass
    return 0


def shared_project(size=1024):
    """Project with three image nodes reading the same PNG in one evaluation run."""
    proj_dir = BENCH_TMP / "shared"
    images = proj_dir / "images"
    images.mkdir(parents=True, exist_ok=True)
    shutil.copy(PATTERN, images / "shared.png")
    project = {
        "format": "glaze",
        "version": 5,
        "name": "Shared Image Cache",
        "resolution": size,
        "nodes": [
            {"id": "tex_a", "type": "image", "params": {"path": "images/shared.png", "color_space": "srgb", "wrap": "tile"}},
            {"id": "tex_b", "type": "image", "params": {"path": "images/shared.png", "color_space": "srgb", "wrap": "tile"}},
            {"id": "tex_c", "type": "image", "params": {"path": "images/shared.png", "color_space": "srgb", "wrap": "tile"}},
            {"id": "metal", "type": "uniform", "params": {"value": 0.0}},
            {"id": "material", "type": "material"},
        ],
        "connections": [
            {"from_node": "tex_a", "from_port": "color", "to_node": "material", "to_port": "base_color"},
            {"from_node": "tex_b", "from_port": "gray", "to_node": "material", "to_port": "height"},
            {"from_node": "tex_c", "from_port": "alpha", "to_node": "material", "to_port": "roughness"},
            {"from_node": "metal", "from_port": "out", "to_node": "material", "to_port": "metallic"},
            {"from_node": "tex_c", "from_port": "alpha", "to_node": "material", "to_port": "ao"},
        ],
    }
    path = proj_dir / "scene.glaze"
    path.write_text(json.dumps(project, indent=2) + "\n")
    return path


def png_hashes(folder):
    out = {}
    for p in sorted(folder.glob("*.png")):
        out[p.name] = hashlib.sha256(p.read_bytes()).hexdigest()
    return out


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first")

    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    lib = BENCH_TMP / "library"
    lib2 = BENCH_TMP / "library2"
    export_dir = BENCH_TMP / "export"
    shared = shared_project()

    results = []

    def record(case_id, description, argv, runs, extra):
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if case_id == "plugin_pack_import":
                shutil.rmtree(lib, ignore_errors=True)
                shutil.rmtree(lib2, ignore_errors=True)
                shutil.rmtree(export_dir, ignore_errors=True)
            if case_id == "plugin_pack_export":
                shutil.rmtree(export_dir, ignore_errors=True)
            measured = run_measure(argv)
            if measured["returncode"] != 0:
                raise RuntimeError(f"{case_id} failed: {measured['stderr']}")
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        shown = " ".join(str(a).replace(str(ROOT) + "/", "") for a in argv)
        entry = {
            "id": case_id,
            "description": description,
            "command": shown,
            "runs": runs,
            "wall_ms_runs": walls,
            "median_wall_ms": round(statistics.median(walls), 3),
            "peak_rss_kb": max(rss),
            "peak_rss_mb": round(max(rss) / 1024.0, 1),
            "peak_rss_kb_runs": rss,
            "timing": "CPU wall time on the benchmark VM; no hardware GPU used",
        }
        entry.update(extra(last))
        results.append(entry)

    # Prepare a library with the studio pack for list/export measurements.
    import_out = run_measure([str(BIN), "plugins", "pack-import", str(STUDIO_PACK), "--library", str(lib), "--json"])
    assert import_out["returncode"] == 0, import_out["stderr"]

    record(
        "plugin_pack_import",
        "Strictly validate, install and load the studio pack (pack.json with 2 materials, 1 group preset, 1 node preset and the studio_tiles plugin spec) into a fresh library, then rebuild the plugin registry",
        [str(BIN), "plugins", "pack-import", str(STUDIO_PACK), "--library", str(lib), "--json"],
        5,
        lambda m: (lambda p: {
            "pack_id": p["pack"]["id"],
            "version": p["pack"]["version"],
            "plugins_loaded": sum(1 for x in p["registry_entry"]["plugins"] if x["loaded"]),
            "skipped": len(p["skipped"]),
        })(json.loads(m["stdout"])),
    )

    record(
        "plugin_pack_registry_list",
        "List the installed plugin pack registry for the library (pack source and version, enabled state, entry counts and each plugin spec with loaded state and node ids), which also rebuilds the plugin registry from the plugins folder and enabled packs",
        [str(BIN), "plugins", "pack-list", "--library", str(lib), "--json"],
        5,
        lambda m: (lambda p: {
            "pack_count": p["pack_count"],
            "plugins_loaded": sum(1 for x in p["packs"][0]["plugins"] if x["loaded"]),
            "skipped": len(p["skipped"]),
        })(json.loads(m["stdout"])),
    )

    # Export output is deleted before every run; re-import the exported folder is measured separately.
    record(
        "plugin_pack_export",
        "Export the installed studio pack to a portable folder with deterministic sorted files (data files in sorted relative path order plus a canonical pack.json sorted by id) and verify the result",
        [str(BIN), "plugins", "pack-export", "studio", str(export_dir), "--library", str(lib), "--json"],
        5,
        lambda m: (lambda p: {
            "files": len(p["files"]),
            "total_bytes": p["total_bytes"],
            "manifest_bytes": p["manifest_bytes"],
            "valid": p["valid"],
            "version": p["version"],
        })(json.loads(m["stdout"])),
    )

    record(
        "plugin_pack_import_exported",
        "Import the previously exported studio pack folder into a second library and load its registry entry",
        [str(BIN), "plugins", "pack-import", str(export_dir), "--library", str(lib2), "--json"],
        5,
        lambda m: (lambda p: {
            "pack_id": p["pack"]["id"],
            "version": p["pack"]["version"],
            "plugins_loaded": sum(1 for x in p["registry_entry"]["plugins"] if x["loaded"]),
            "skipped": len(p["skipped"]),
        })(json.loads(m["stdout"])),
    )

    record(
        "image_relative_eval_1024",
        "Evaluate v260_image_relative.glaze at 1024 px on the CPU: one image node loads ../textures/v250_pattern.png relative to the project file (with cwd fallback) and drives base colour, height and AO",
        [str(BIN), "eval", str(REL_IMAGE_MAT), "--size", "1024", "--device", "cpu", "--json"],
        3,
        lambda m: (lambda p: (lambda r: {
            "resolution": p.get("size"),
            "device_used": p.get("device", {}).get("used"),
            "eval_ms": r.get("ms"),
            "nodes_evaluated": r.get("evaluated_nodes"),
            "image_decodes": r.get("image_decodes"),
            "image_cache_hits": r.get("image_cache_hits"),
        })(p["passes"][0]))(json.loads(m["stdout"])),
    )

    record(
        "image_shared_decode_1024",
        "Evaluate a project with three image nodes that all read images/shared.png (relative to the project file) at 1024 px on the CPU: the per-run decode cache decodes the file once and serves the other two nodes from cache (image_decodes=1, image_cache_hits=2)",
        [str(BIN), "eval", str(shared), "--size", "1024", "--device", "cpu", "--json"],
        3,
        lambda m: (lambda p: (lambda r: {
            "resolution": p.get("size"),
            "device_used": p.get("device", {}).get("used"),
            "eval_ms": r.get("ms"),
            "nodes_evaluated": r.get("evaluated_nodes"),
            "image_decodes": r.get("image_decodes"),
            "image_cache_hits": r.get("image_cache_hits"),
        })(p["passes"][0]))(json.loads(m["stdout"])),
    )

    flat_out = BENCH_TMP / "flat_layers.glaze"
    record(
        "layer_flatten",
        "Flatten the layer stack of layered_stone_wall.glaze into one baked_material node (one document operation; CLI glaze layer flatten) and write the flat project",
        [str(BIN), "layer", "flatten", str(LAYER_MAT), "--out", str(flat_out), "--json"],
        3,
        lambda m: (lambda p: (lambda r: {
            "layer_count": r["layer_count"],
            "active_layers": r["active_layers"],
            "nodes_before": r["nodes_before"],
            "nodes_after": r["nodes_after"],
            "connections_before": r["connections_before"],
            "connections_after": r["connections_after"],
            "stack_bytes": r["stack_bytes"],
        })(p["report"]))(json.loads(m["stdout"])),
    )

    # Byte-equality proof through real exported PNG files before and after flatten.
    before_dir = BENCH_TMP / "maps_before"
    after_dir = BENCH_TMP / "maps_after"
    shutil.rmtree(flat_out, ignore_errors=True)
    eq_script = (
        f"set -euo pipefail; "
        f"'{BIN}' layer flatten '{LAYER_MAT}' --out '{flat_out}' --json > /dev/null; "
        f"rm -rf '{before_dir}' '{after_dir}'; "
        f"'{BIN}' export '{LAYER_MAT}' --out '{before_dir}' --size 256 --format png8 > /dev/null; "
        f"'{BIN}' export '{flat_out}' --out '{after_dir}' --size 256 --format png8 > /dev/null; "
        f"diff -r '{before_dir}' '{after_dir}'"
    )
    record(
        "layer_flatten_byte_equal_256",
        "Flatten layered_stone_wall.glaze, export every PBR map of the live stack and of the flattened project at 256 px as 8-bit PNG, and compare the exported folders byte for byte with diff -r (plus manifest.json)",
        ["bash", "-c", eq_script],
        3,
        lambda m: {"maps_equal": m["returncode"] == 0, "maps_compared": len(png_hashes(after_dir))},
    )

    shutil.rmtree(BENCH_TMP, ignore_errors=True)

    vm = {
        "hostname": platform.node(),
        "cpu_count": os.cpu_count() or 0,
        "cpu_model": cpu_model(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": mem_total_kb(),
        "hardware_gpu": False,
        "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
    }
    report = {
        "benchmark": "v260",
        "version": "2.6.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "timing_note": "All timings are CPU wall times and peak RSS on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "runs_per_case": {e["id"]: e["runs"] for e in results},
        "vm": vm,
        "cases": results,
        "notes": [
            "plugin_pack_import and plugin_pack_import_exported measure strict pack validation, install, registry reload and JSON reporting for the studio pack (2 materials, 1 group preset, 1 node preset, 1 plugin spec).",
            "plugin_pack_export is deterministic: every run deletes the output folder first; two exports of the same pack are byte-identical (checked by tests and CI diff -r).",
            "image_relative_eval_1024 and image_shared_decode_1024 use CPU evaluation (glaze eval --device cpu) and report the image decode cache counters from the same run.",
            "layer_flatten and layer_flatten_byte_equal_256 measure the CLI layer flatten operation; equality is checked through exported PNG files and manifest.json with diff -r.",
        ],
    }
    out_path = ROOT / "benchmarks/v260.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |")
    print("| --- | ---: | --- | ---: | --- |")
    for e in results:
        ident = e["id"]
        if ident == "plugin_pack_import":
            result = f"pack {e['pack_id']} v{e['version']}, {e['plugins_loaded']} plugin(s) loaded, {e['skipped']} skipped"
        elif ident == "plugin_pack_registry_list":
            result = f"{e['pack_count']} pack(s), {e['plugins_loaded']} plugin(s) loaded, {e['skipped']} skipped"
        elif ident == "plugin_pack_export":
            result = f"{e['files']} files, {e['total_bytes']} bytes, manifest {e['manifest_bytes']} bytes, valid={e['valid']}"
        elif ident == "plugin_pack_import_exported":
            result = f"pack {e['pack_id']} v{e['version']} from exported folder, {e['plugins_loaded']} plugin(s) loaded"
        elif ident.startswith("image_"):
            result = (
                f"eval {e['eval_ms']:.1f} ms at {e['resolution']} px, {e['nodes_evaluated']} nodes, "
                f"image_decodes={e['image_decodes']}, image_cache_hits={e['image_cache_hits']}"
            )
        elif ident == "layer_flatten":
            result = (
                f"{e['layer_count']} layer(s) ({e['active_layers']} active), nodes {e['nodes_before']} -> {e['nodes_after']}, "
                f"connections {e['connections_before']} -> {e['connections_after']}, stack {e['stack_bytes']} bytes"
            )
        else:
            result = f"{e['maps_compared']} maps compared, byte-identical={e['maps_equal']}"
        print(f"| `{ident}` | {e['median_wall_ms']:.1f} | {', '.join(f'{w:.1f}' for w in e['wall_ms_runs'])} | {e['peak_rss_mb']:.1f} | {result} |")
    print()
    print(f"VM: {vm['hostname']}, {vm['cpu_model']}, {vm['cpu_count']} CPUs, {vm['kernel']}. All timings are CPU timings; no hardware GPU was used.")


if __name__ == "__main__":
    main()
