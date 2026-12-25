#!/usr/bin/env python3
"""v3.9.0 node profiler benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * per-node profiling from the real evaluator on layered presets at 128 and 512 px;
  * thread scaling (1 vs 4 CPU threads) and parallel share;
  * byte-identical maps with and without profiling at 64 and 512 px;
  * CLI `glaze profile --json` cold vs warm cache runs, stable reruns apart from
    timings and pinned map hashes.

Writes benchmarks/v390.json. No network or API key is used.
"""
import json
import os
import platform
import shutil
import statistics
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
EX_BIN = ROOT / "target/release/examples/bench_v390"
OUT = ROOT / "benchmarks/v390.json"
WORK = ROOT / "target/bench-v390"
THREADS = 4
PRESETS = ["painted_metal", "engine_trim", "layered_stone_wall"]
TIMING_KEYS = {
    "graph_total_ms",
    "node_total_ms",
    "parallel_share_percent",
    "cache_hit_ms",
    "cache_store_ms",
    "time_ms",
    "share_percent",
    "suggestion",
    "suggestions",
}


def host_vm():
    def cmd(args):
        try:
            return subprocess.check_output(args, text=True).strip()
        except Exception:
            return ""

    lscpu = cmd(["lscpu"])
    model = ""
    cpus = ""
    for line in lscpu.splitlines():
        if line.startswith("Model name:"):
            model = line.split(":", 1)[1].strip()
        if line.startswith("CPU(s):"):
            cpus = line.split(":", 1)[1].strip()
    mem_kb = None
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                mem_kb = int(line.split()[1])
                break
    except Exception:
        pass
    return {
        "hostname": "nei3k2ikg0" if platform.node() == "nei3k2ikg0" else platform.node(),
        "vm": "nei3k2ikg0",
        "cpu_model": model,
        "cpu_count": int(cpus) if cpus.isdigit() else os.cpu_count(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": mem_kb,
        "hardware_gpu": False,
        "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
        "threads": THREADS,
    }


def round3(value):
    return round(float(value), 3)


def run_env(cmd, env_extra, timeout=1800):
    env = os.environ.copy()
    env["GLAZE_THREADS"] = str(THREADS)
    env.update(env_extra)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    elapsed_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n"
            f"{proc.stderr}\n{proc.stdout}"
        )
    return proc.stdout, elapsed_ms


def strip_timings(value):
    if isinstance(value, dict):
        return {
            k: strip_timings(v)
            for k, v in value.items()
            if k not in TIMING_KEYS
        }
    if isinstance(value, list):
        return [strip_timings(v) for v in value]
    return value


def median(values):
    return round(statistics.median(values), 3)


def summarize_runs(runs):
    by_config = {}
    for row in runs:
        key = (row["resolution"], row["threads"])
        by_config.setdefault(key, []).append(row)
    out = []
    for (resolution, threads), rows in sorted(by_config.items()):
        out.append({
            "resolution": resolution,
            "threads": threads,
            "runs": len(rows),
            "elapsed_ms_median": median([r["elapsed_ms"] for r in rows]),
            "elapsed_ms_all": [r["elapsed_ms"] for r in rows],
            "graph_total_ms_median": median([r["graph_total_ms"] for r in rows]),
            "graph_total_ms_all": [r["graph_total_ms"] for r in rows],
            "node_total_ms_median": median([r["node_total_ms"] for r in rows]),
            "parallel_share_percent_median": median([r["parallel_share_percent"] for r in rows]),
            "parallel_share_percent_all": [r["parallel_share_percent"] for r in rows],
            "parallel_waves": rows[0]["parallel_waves"],
            "max_parallelism": rows[0]["max_parallelism"],
            "total_nodes": rows[0]["total_nodes"],
            "evaluated_nodes": rows[0]["evaluated_nodes"],
            "cached_nodes": rows[0]["cached_nodes"],
            "hotspots": rows[-1]["hotspots"],
        })
    return out


def measure_cli_profile(preset):
    work = WORK / preset
    cache_dir = work / "incremental-cache"
    shutil.rmtree(work, ignore_errors=True)
    cache_dir.mkdir(parents=True, exist_ok=True)
    file = ROOT / "examples/materials" / f"{preset}.glaze"
    env = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(cache_dir),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": "256",
        "GLAZE_EVAL_STREAMING": "0",
    }
    cmd = [
        str(BIN),
        "--threads", str(THREADS),
        "profile", str(file),
        "--size", "512", "--top", "5", "--json",
    ]
    cold_out, cold_ms = run_env(cmd, env)
    warm_out, warm_ms = run_env(cmd, env)
    warm2_out, warm2_ms = run_env(cmd, env)
    cold = json.loads(cold_out)
    warm = json.loads(warm_out)
    warm2 = json.loads(warm2_out)
    return {
        "preset": preset,
        "project": cold["project"],
        "resolution": cold["resolution"],
        "threads": cold["threads"],
        "cold_wall_ms": round3(cold_ms),
        "warm_wall_ms": round3(warm_ms),
        "warm_rerun_wall_ms": round3(warm2_ms),
        "cold_graph_total_ms": round3(cold["graph_total_ms"]),
        "cold_node_total_ms": round3(cold["node_total_ms"]),
        "cold_parallel_share_percent": round3(cold["parallel_share_percent"]),
        "cold_evaluated_nodes": cold["evaluated_nodes"],
        "cold_cached_nodes": cold["cached_nodes"],
        "warm_graph_total_ms": round3(warm["graph_total_ms"]),
        "warm_node_total_ms": round3(warm["node_total_ms"]),
        "warm_evaluated_nodes": warm["evaluated_nodes"],
        "warm_cached_nodes": warm["cached_nodes"],
        "warm_cache_hits": warm["cache_hits"],
        "warm_cache_hit_ms": round3(warm["cache_hit_ms"]),
        "total_nodes": cold["total_nodes"],
        "parallel_waves": cold["parallel_waves"],
        "max_parallelism": cold["max_parallelism"],
        "hotspots": cold["hotspots"],
        "suggestions": cold["suggestions"],
        "map_count": len(cold["map_hashes"]),
        "map_hashes": cold["map_hashes"],
        "reruns_identical_apart_from_timings": strip_timings(warm) == strip_timings(warm2),
        "map_hashes_identical_cold_warm": cold["map_hashes"] == warm["map_hashes"] == warm2["map_hashes"],
        "warm_all_nodes_cached": warm["evaluated_nodes"] == 0 and warm["cached_nodes"] == warm["total_nodes"],
    }


def main():
    if not BIN.is_file():
        raise SystemExit("build target/release/glaze first")
    if not EX_BIN.is_file():
        raise SystemExit("build target/release/examples/bench_v390 first")
    shutil.rmtree(WORK, ignore_errors=True)
    WORK.mkdir(parents=True, exist_ok=True)
    example_stdout, example_wall_ms = run_env(
        [str(EX_BIN)], {"GLAZE_INCREMENTAL_CACHE": "0"}
    )
    measured = json.loads(example_stdout)
    profiles = []
    for row in measured["profiles"]:
        profiles.append({
            "preset": row["preset"],
            "project": row["project"],
            "baseline_eval_512_ms": row["baseline_eval_512_ms"],
            "profiled_eval_512_ms": row["profiled_eval_512_ms"],
            "maps_identical_64": row["maps_identical_64"],
            "maps_identical_512": row["maps_identical_512"],
            "sample_map_hashes_512": row["sample_map_hashes_512"],
            "configs": summarize_runs(row["runs"]),
        })
    cli = [measure_cli_profile(p) for p in PRESETS]
    doc = {
        "version": "3.9.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": host_vm(),
        "benchmark_helper_wall_ms": round3(example_wall_ms),
        "profiles": profiles,
        "cli_profile_512": cli,
        "byte_identical": {
            "all_profiled_maps_identical_64": measured["all_profiled_maps_identical_64"],
            "all_profiled_maps_identical_512": measured["all_profiled_maps_identical_512"],
            "cli_map_hashes_identical_cold_warm": all(
                c["map_hashes_identical_cold_warm"] for c in cli
            ),
            "cli_reruns_identical_apart_from_timings": all(
                c["reruns_identical_apart_from_timings"] for c in cli
            ),
            "cli_warm_all_nodes_cached": all(c["warm_all_nodes_cached"] for c in cli),
        },
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(doc, indent=2) + "\n")
    print(json.dumps(doc, indent=2))


if __name__ == "__main__":
    main()
