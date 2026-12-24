#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.8.0.

Measures wall time and peak RSS on the current VM for the v2.8.0 paths:

  - 4096 px renders of the three heaviest built-in presets (painted_metal,
    engine_trim, laminated_floor) with the row-streamed map output plan. Each
    run's map SHA-256 values are compared with the v2.7.0 baseline in
    benchmarks/v270.json, and peak RSS is compared with the v2.7.0 peak.
  - Image decode cache: cold cache (decode miss) versus warm cache (on-disk
    hit) for examples/materials/v260_image_relative.glaze at 128 px, reporting
    wall time and the CLI's measured miss/hit timings.

Writes benchmarks/v280.json and prints Markdown tables. Run from the repository
root after building the release CLI:

    python3 scripts/bench_v280.py

Every measured command runs in its own fresh helper process, so peak RSS comes
from that process alone (Linux ru_maxrss). All timings are CPU timings on this
VM; no hardware GPU is used or claimed.
"""
import hashlib
import json
import os
import platform
import re
import resource
import shutil
import socket
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
BENCH_TMP = Path("/tmp/glaze-bench-v280")
HEAVY = ["painted_metal", "engine_trim", "laminated_floor"]
MAPS = [
    "basecolor.png",
    "height.png",
    "normal.png",
    "roughness.png",
    "metallic.png",
    "ao.png",
    "orm.png",
    "preview_tiled.png",
]
CACHE_PROJECT = "examples/materials/v260_image_relative.glaze"


def measure(argv, env_extra=None):
    env = os.environ.copy()
    env.update(env_extra or {})
    start = time.perf_counter()
    proc = subprocess.run(
        argv, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE
    )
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
    env = {}
    args = argv
    if argv and argv[0] == "--env":
        for kv in argv[1].split(","):
            k, v = kv.split("=", 1)
            env[k] = v
        args = argv[2:]
    print(json.dumps(measure(args, env)))


def run_measure(argv, env_extra=None):
    wrapped = [sys.executable, str(Path(__file__).resolve()), "--measure"]
    if env_extra:
        wrapped += ["--env", ",".join(f"{k}={v}" for k, v in env_extra.items())]
    proc = subprocess.run(
        [*wrapped, *argv],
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


def png_hashes(folder):
    out = {}
    for name in MAPS:
        p = folder / name
        out[name] = hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else None
    return out


def parse_memory(stdout):
    m = re.search(
        r"Memory: (\S+) mode: (\d+) intermediate buffer\(s\) released, (\d+) retained of (\d+) output\(s\), final maps encoded from streamed rows \(no whole f32 map buffers\), ([\d.]+) MiB peak process RSS",
        stdout,
    )
    if not m:
        return {}
    return {
        "memory_mode": m.group(1),
        "intermediates_released": int(m.group(2)),
        "outputs_retained": int(m.group(3)),
        "outputs_total": int(m.group(4)),
        "final_maps_streamed": True,
        "cli_reported_peak_rss_mb": float(m.group(5)),
    }


def eval_seconds(stdout):
    m = re.search(r"in ([\d.]+)s \(eval\)", stdout)
    return float(m.group(1)) if m else None


def load_baseline():
    path = ROOT / "benchmarks/v270.json"
    if not path.is_file():
        return {}
    data = json.loads(path.read_text())
    return {c["id"]: c for c in data.get("cases", [])}


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(
            f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first"
        )

    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    baseline = load_baseline()
    results = []

    def record(
        case_id,
        description,
        argv,
        runs,
        env_extra,
        extra,
        cleanup=None,
        category="render",
    ):
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if cleanup:
                cleanup()
            measured = run_measure(argv, env_extra)
            if measured["returncode"] != 0:
                raise RuntimeError(f"{case_id} failed: {measured['stderr']}")
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        shown = (" ".join(f"{k}={v} " for k, v in (env_extra or {}).items())) + " ".join(
            str(a).replace(str(ROOT) + "/", "") for a in argv
        )
        entry = {
            "id": case_id,
            "category": category,
            "description": description,
            "command": shown.strip(),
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
        return entry

    render_cases = []
    for pid in HEAVY:
        out = BENCH_TMP / f"{pid}-4096"
        src = ROOT / "examples/materials" / f"{pid}.glaze"
        argv = [
            str(BIN),
            "render",
            str(src),
            "--size",
            "4096",
            "--no-previews",
            "--out",
            str(out),
        ]

        def extra(m, out=out, pid=pid):
            d = parse_memory(m["stdout"])
            d["eval_seconds"] = eval_seconds(m["stdout"])
            hashes = png_hashes(out)
            d["maps_sha256"] = hashes
            base = baseline.get(f"render_{pid}_4096_tiled")
            if base:
                d["baseline_v270_peak_rss_mb"] = base.get("peak_rss_mb")
                d["baseline_v270_peak_rss_kb"] = base.get("peak_rss_kb")
                base_hashes = base.get("maps_sha256", {})
                d["maps_equal_v270"] = hashes == base_hashes
            return d

        entry = record(
            f"render_{pid}_4096_streamed",
            f"Render {pid}.glaze at 4096 px with the v2.8.0 row-streamed map output plan (GLAZE_EVAL_STREAMING=1), no whole final f32 maps, no lit preview",
            argv,
            1,
            {"GLAZE_EVAL_STREAMING": "1"},
            extra,
            cleanup=lambda out=out: shutil.rmtree(out, ignore_errors=True),
        )
        # Compare against v2.7.0 baseline hashes and peaks.
        base = baseline.get(f"render_{pid}_4096_tiled")
        if base:
            equal = entry["maps_sha256"] == base.get("maps_sha256")
            entry["maps_equal_v270"] = equal
            entry["maps_compared"] = sum(1 for v in entry["maps_sha256"].values() if v)
            entry["baseline_v270_peak_rss_mb"] = base.get("peak_rss_mb")
            entry["peak_rss_saved_mb"] = round(
                base.get("peak_rss_mb", 0.0) - entry["peak_rss_mb"], 1
            )
            entry["peak_rss_reduction_percent"] = round(
                100.0
                * (base.get("peak_rss_mb", 0.0) - entry["peak_rss_mb"])
                / base.get("peak_rss_mb", 1.0),
                1,
            )
            if not equal:
                raise RuntimeError(
                    f"{pid}: streamed map SHA-256 differs from v2.7.0 baseline: "
                    f"{entry['maps_sha256']} vs {base.get('maps_sha256')}"
                )
        render_cases.append(entry)

    # Image decode cache: cold miss versus warm hit on one image-node project.
    cache_dir = BENCH_TMP / "image-cache"
    base_env = {"GLAZE_IMAGE_CACHE_DIR": str(cache_dir)}
    cold_entries = []
    warm_entries = []
    for i in range(3):
        def clear_cache():
            shutil.rmtree(cache_dir, ignore_errors=True)

        def extra_cold(m):
            data = json.loads(m["stdout"])
            disk = data.get("image_disk_cache", {})
            pass0 = data.get("passes", [{}])[0]
            return {
                "image_disk_cache_hits": disk.get("hits"),
                "image_disk_cache_misses": disk.get("misses"),
                "disk_hit_ms": disk.get("hit_ms"),
                "disk_miss_ms": disk.get("miss_ms"),
                "image_decodes": pass0.get("image_decodes"),
                "image_cache_hits_memory": pass0.get("image_cache_hits"),
                "eval_ms": pass0.get("ms"),
            }

        e = record(
            f"image_cache_cold_miss_{i + 1}",
            "Evaluate the image-node project with an empty image decode cache (cold decode miss)",
            [str(BIN), "eval", CACHE_PROJECT, "--size", "128", "--json"],
            1,
            base_env,
            extra_cold,
            cleanup=clear_cache,
            category="image_cache",
        )
        if e["image_disk_cache_misses"] != 1 or e["image_disk_cache_hits"] != 0:
            raise RuntimeError(f"cold cache run did not miss exactly once: {e}")
        cold_entries.append(e)

        def extra_warm(m):
            data = json.loads(m["stdout"])
            disk = data.get("image_disk_cache", {})
            pass0 = data.get("passes", [{}])[0]
            return {
                "image_disk_cache_hits": disk.get("hits"),
                "image_disk_cache_misses": disk.get("misses"),
                "disk_hit_ms": disk.get("hit_ms"),
                "disk_miss_ms": disk.get("miss_ms"),
                "image_decodes": pass0.get("image_decodes"),
                "image_cache_hits_memory": pass0.get("image_cache_hits"),
                "eval_ms": pass0.get("ms"),
            }

        e = record(
            f"image_cache_warm_hit_{i + 1}",
            "Evaluate the same image-node project again with the populated on-disk image decode cache (warm hit)",
            [str(BIN), "eval", CACHE_PROJECT, "--size", "128", "--json"],
            1,
            base_env,
            extra_warm,
            category="image_cache",
        )
        if e["image_disk_cache_hits"] != 1 or e["image_disk_cache_misses"] != 0:
            raise RuntimeError(f"warm cache run did not hit exactly once: {e}")
        warm_entries.append(e)

    info_argv = [str(BIN), "cache", "info", "--json"]
    info_measured = run_measure(info_argv, base_env)
    cache_info = json.loads(info_measured["stdout"])
    cold_wall = round(statistics.median([e["median_wall_ms"] for e in cold_entries]), 3)
    warm_wall = round(statistics.median([e["median_wall_ms"] for e in warm_entries]), 3)
    cache_summary = {
        "project": CACHE_PROJECT,
        "size": 128,
        "runs_each": 3,
        "cache_dir": str(cache_dir),
        "cache_info_after": cache_info,
        "cold_wall_ms_runs": [e["median_wall_ms"] for e in cold_entries],
        "warm_wall_ms_runs": [e["median_wall_ms"] for e in warm_entries],
        "median_cold_wall_ms": cold_wall,
        "median_warm_wall_ms": warm_wall,
        "wall_time_saved_ms": round(cold_wall - warm_wall, 3),
        "wall_time_speedup": round(cold_wall / warm_wall, 2) if warm_wall > 0 else None,
        "cold_disk_miss_ms_runs": [e["disk_miss_ms"] for e in cold_entries],
        "warm_disk_hit_ms_runs": [e["disk_hit_ms"] for e in warm_entries],
        "median_cold_disk_miss_ms": round(
            statistics.median([e["disk_miss_ms"] for e in cold_entries]), 4
        ),
        "median_warm_disk_hit_ms": round(
            statistics.median([e["disk_hit_ms"] for e in warm_entries]), 4
        ),
        "disk_time_saved_ms": round(
            statistics.median([e["disk_miss_ms"] for e in cold_entries])
            - statistics.median([e["disk_hit_ms"] for e in warm_entries]),
            4,
        ),
        "note": "disk_miss_ms and disk_hit_ms are the CLI's measured time for the on-disk cache lookup plus decode on a miss or row decode on a hit; cold and warm wall times include graph evaluation and process start.",
    }

    report = {
        "benchmark": "v280",
        "version": "2.8.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "timing_note": "All timings are CPU wall times and peak RSS on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "baseline": "benchmarks/v270.json (same VM class; v2.7.0 streaming/tiled renders)",
        "runs_per_case": {e["id"]: e["runs"] for e in results},
        "vm": {
            "hostname": socket.gethostname(),
            "cpu_count": os.cpu_count(),
            "cpu_model": cpu_model(),
            "kernel": platform.release(),
            "machine": platform.machine(),
            "memory_total_kb": mem_total_kb(),
            "hardware_gpu": False,
            "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
        },
        "cases": results,
        "render_summary": [
            {
                "id": e["id"],
                "median_wall_ms": e["median_wall_ms"],
                "eval_seconds": e["eval_seconds"],
                "peak_rss_mb": e["peak_rss_mb"],
                "peak_rss_kb": e["peak_rss_kb"],
                "baseline_v270_peak_rss_mb": e.get("baseline_v270_peak_rss_mb"),
                "peak_rss_saved_mb": e.get("peak_rss_saved_mb"),
                "peak_rss_reduction_percent": e.get("peak_rss_reduction_percent"),
                "maps_equal_v270": e.get("maps_equal_v270"),
                "maps_compared": e.get("maps_compared", len(MAPS)),
                "final_maps_streamed": e.get("final_maps_streamed"),
                "outputs_retained": e.get("outputs_retained"),
            }
            for e in render_cases
        ],
        "image_cache": cache_summary,
    }
    out_path = ROOT / "benchmarks/v280.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")

    print("## 4096 px streamed map output (CPU only)\n")
    print("| Preset | Wall ms | Eval s | Peak RSS MB | v2.7.0 peak MB | Saved MB | Maps equal v2.7.0 |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | --- |")
    for e in report["render_summary"]:
        print(
            f"| `{e['id']}` | {e['median_wall_ms']:.1f} | {e['eval_seconds']:.1f} | {e['peak_rss_mb']:.1f} | {e['baseline_v270_peak_rss_mb']:.1f} | {e['peak_rss_saved_mb']:.1f} | {e['maps_equal_v270']} ({e['maps_compared']} files) |"
        )
    print("\n## Image decode cache (image-node project, 128 px)\n")
    print(
        f"- Cold (miss) median wall: {cache_summary['median_cold_wall_ms']:.1f} ms; disk miss timing median: {cache_summary['median_cold_disk_miss_ms']:.3f} ms"
    )
    print(
        f"- Warm (hit) median wall: {cache_summary['median_warm_wall_ms']:.1f} ms; disk hit timing median: {cache_summary['median_warm_disk_hit_ms']:.3f} ms"
    )
    print(f"- Wall time saved: {cache_summary['wall_time_saved_ms']:.1f} ms; cache entries after: {cache_info.get('files')} ({cache_info.get('bytes')} bytes)")
    print(f"\nWrote {out_path.relative_to(ROOT)} on {report['vm']['hostname']}.")


if __name__ == "__main__":
    main()
