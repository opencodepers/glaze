#!/usr/bin/env python3
"""v3.0.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM:
  * serial (--threads 1) against parallel (--threads 4) export for painted_metal
    and engine_trim at 2048 and 4096 px, with every map and the packed map
    SHA-256 compared against the serial output;
  * an incremental rerun on disk cache after one uniform parameter edit, with
    unchanged branches served from cache and output SHA-256 compared against a
    fresh serial render of the edited project;
  * peak RSS per case from MemoryReport.peak_rss_kb.

Writes benchmarks/v300.json incrementally after every case.
"""
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
OUT = ROOT / "benchmarks/v300.json"
WORK = ROOT / "target/bench-v300"
SPILL = WORK / "spill"
MAPS = "basecolor,height,normal,roughness,metallic,ao,orm"
PROJECTS = ["painted_metal", "engine_trim"]
SIZES = [2048, 4096]
SERIAL_THREADS = 1
PARALLEL_THREADS = 4
EDIT_NODE = "base_metal"
EDIT_DELTA = -0.2
CACHE_CAP_MB = "12288"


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
        "hostname": platform.node(),
        "cpu_model": model,
        "cpu_count": int(cpus) if cpus.isdigit() else os.cpu_count(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": mem_kb,
        "hardware_gpu": False,
        "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
    }


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def base_project(name):
    src = ROOT / "examples/materials" / f"{name}.glaze"
    data = json.loads(src.read_text())
    data["channel_pack"] = {
        "enabled": True,
        "bit_depth": 8,
        "r": {"source": "basecolor", "invert": False},
        "g": {"source": "roughness", "invert": False},
        "b": {"source": "metallic", "invert": False},
        "a": {"source": "ao", "invert": False},
    }
    dst = WORK / f"{name}_benchmark.glaze"
    dst.write_text(json.dumps(data, indent=2))
    return dst, data


def edited_project(name, data):
    edited = json.loads(json.dumps(data))
    node = next(n for n in edited["nodes"] if n.get("id") == EDIT_NODE)
    old = float(node["params"].get("value", 0.5))
    new = max(0.0, min(1.0, round(old + EDIT_DELTA, 4)))
    node["params"]["value"] = new
    dst = WORK / f"{name}_benchmark_edited.glaze"
    dst.write_text(json.dumps(edited, indent=2))
    return dst, old, new


def clean_dir(path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)


def run_export(project_path, size, out_dir, threads, env_extra):
    clean_dir(out_dir)
    env = os.environ.copy()
    env.update(env_extra)
    cmd = [
        str(BIN), "export", str(project_path),
        "--target", "generic", "--format", "png8",
        "--size", str(size), "--maps", MAPS,
        "--out", str(out_dir),
        "--threads", str(threads),
        "--spill-dir", str(SPILL),
        "--json",
    ]
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(f"command failed ({proc.returncode}): {' '.join(cmd)}\n{proc.stderr}\n{proc.stdout}")
    payload = json.loads(proc.stdout)
    memory = payload.get("memory", {})
    pngs = sorted(p for p in out_dir.iterdir() if p.suffix.lower() == ".png")
    hashes = {p.name: sha256_file(p) for p in pngs}
    expected = {"basecolor.png", "height.png", "normal.png", "roughness.png", "metallic.png", "ao.png", "orm.png", "packed.png"}
    if not expected.issubset(hashes):
        raise RuntimeError(f"missing outputs from export: {sorted(expected - set(hashes))}")
    result = {
        "wall_ms": round(wall_ms, 1),
        "eval_ms": round(payload.get("eval_seconds", 0.0) * 1000.0, 1),
        "export_ms": round(payload.get("export_seconds", 0.0) * 1000.0, 1),
        "peak_rss_kb": memory.get("peak_rss_kb"),
        "peak_rss_mb": round((memory.get("peak_rss_kb") or 0) / 1024.0, 1),
        "threads_used": memory.get("threads_used"),
        "cache_hits": memory.get("cache_hits", 0),
        "cache_misses": memory.get("cache_misses", 0),
        "cache_hit_ms": memory.get("cache_hit_ms", 0.0),
        "cache_store_ms": memory.get("cache_store_ms", 0.0),
        "memory_mode": memory.get("mode"),
        "streamed_maps": memory.get("streamed_maps"),
        "spill_bytes_written": memory.get("spill_bytes_written", 0),
        "spill_mb": round((memory.get("spill_bytes_written", 0) or 0) / (1024.0 * 1024.0), 1),
        "maps_sha256": hashes,
    }
    # Keep only the hash list after hashing to save disk space on the VM.
    shutil.rmtree(out_dir, ignore_errors=True)
    return result, cmd


def main():
    if not BIN.is_file():
        sys.exit(f"missing release binary {BIN}")
    clean_dir(WORK)
    SPILL.mkdir(parents=True, exist_ok=True)
    vm = host_vm()
    doc = {
        "benchmark": "v300",
        "version": "3.0.0",
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "binary": "target/release/glaze",
        "timing_note": "All timings are CPU wall times and peak RSS on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "methodology": {
            "projects": "copies of examples/materials/painted_metal.glaze and engine_trim.glaze with the default channel_pack enabled so packed.png is exported beside the seven maps",
            "maps": ["basecolor.png", "height.png", "normal.png", "roughness.png", "metallic.png", "ao.png", "orm.png", "packed.png"],
            "serial": f"--threads {SERIAL_THREADS}, GLAZE_INCREMENTAL_CACHE=0 (fresh evaluation)",
            "parallel": f"--threads {PARALLEL_THREADS}, GLAZE_INCREMENTAL_CACHE=0 (fresh evaluation)",
            "incremental": f"cold run populates the disk cache with --threads {PARALLEL_THREADS}; rerun uses the edited project (node {EDIT_NODE} value {EDIT_DELTA:+}) with the same cache; fresh serial render of the edited project has GLAZE_INCREMENTAL_CACHE=0 and --threads {SERIAL_THREADS}",
            "incremental_cache_cap_mb": int(CACHE_CAP_MB),
            "peak_rss": "MemoryReport.peak_rss_kb (process high-water RSS reported by the CLI)",
            "benchmark_fixture_project": "generated from the shipped example project with only channel_pack enabled; the timing measures the full engine path including spill and row-streamed export",
        },
        "runs_per_case": {},
        "vm": vm,
        "cases": [],
    }
    OUT.write_text(json.dumps(doc, indent=2) + "\n")

    def save():
        doc["generated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        OUT.write_text(json.dumps(doc, indent=2) + "\n")

    fresh_env = {"GLAZE_INCREMENTAL_CACHE": "0"}
    for project in PROJECTS:
        project_path, data = base_project(project)
        edit_path, old_val, new_val = edited_project(project, data)
        for size in SIZES:
            case_id = f"{project}_{size}"
            print(f"[bench] parallel case {case_id}", flush=True)
            serial_out = WORK / f"{case_id}-serial"
            parallel_out = WORK / f"{case_id}-parallel"
            serial, serial_cmd = run_export(project_path, size, serial_out, SERIAL_THREADS, fresh_env)
            parallel, parallel_cmd = run_export(project_path, size, parallel_out, PARALLEL_THREADS, fresh_env)
            match = {
                name: serial["maps_sha256"].get(name) == digest
                for name, digest in parallel["maps_sha256"].items()
            }
            all_equal = len(match) == 8 and all(match.values())
            case = {
                "id": f"{project}_{size}_parallel",
                "category": "parallel",
                "project": project,
                "resolution": size,
                "serial_threads": SERIAL_THREADS,
                "parallel_threads": PARALLEL_THREADS,
                "command": "glaze export <benchmark project> --size %d --maps %s --threads N --json (GLAZE_INCREMENTAL_CACHE=0)" % (size, MAPS),
                "serial": serial,
                "parallel": parallel,
                "serial_eval_ms": serial["eval_ms"],
                "parallel_eval_ms": parallel["eval_ms"],
                "eval_speedup": round(serial["eval_ms"] / parallel["eval_ms"], 3) if parallel["eval_ms"] else None,
                "wall_speedup": round(serial["wall_ms"] / parallel["wall_ms"], 3) if parallel["wall_ms"] else None,
                "peak_rss_kb": parallel["peak_rss_kb"],
                "serial_peak_rss_kb": serial["peak_rss_kb"],
                "outputs_sha256_equal_to_serial": all_equal,
                "sha256_match": match,
                "maps_checked": len(match),
                "sha256_note": "SHA-256 of every PNG output (seven maps plus packed.png) equals the serial render",
            }
            doc["cases"].append(case)
            doc["runs_per_case"][case["id"]] = 1
            save()
            print(f"[bench] {case_id}: serial {serial['eval_ms']} ms, parallel {parallel['eval_ms']} ms, speedup {case['eval_speedup']}x, equal={all_equal}", flush=True)

            # Incremental rerun after one parameter edit.
            inc_id = f"{project}_{size}_incremental_edit"
            print(f"[bench] incremental case {inc_id}", flush=True)
            cache_dir = WORK / f"{inc_id}-cache"
            clean_dir(cache_dir)
            inc_env = {
                "GLAZE_INCREMENTAL_CACHE_DIR": str(cache_dir),
                "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
            }
            cold_out = WORK / f"{inc_id}-cold"
            cold, cold_cmd = run_export(project_path, size, cold_out, PARALLEL_THREADS, inc_env)
            rerun_out = WORK / f"{inc_id}-rerun"
            rerun, rerun_cmd = run_export(edit_path, size, rerun_out, PARALLEL_THREADS, inc_env)
            fresh_out = WORK / f"{inc_id}-fresh"
            fresh, fresh_cmd = run_export(edit_path, size, fresh_out, SERIAL_THREADS, fresh_env)
            match_inc = {
                name: fresh["maps_sha256"].get(name) == digest
                for name, digest in rerun["maps_sha256"].items()
            }
            inc_equal = len(match_inc) == 8 and all(match_inc.values())
            edits = {
                "node": EDIT_NODE,
                "parameter": "value",
                "old_value": old_val,
                "new_value": new_val,
            }
            inc_case = {
                "id": inc_id,
                "category": "incremental",
                "project": project,
                "resolution": size,
                "edit": edits,
                "incremental_threads": PARALLEL_THREADS,
                "fresh_threads": SERIAL_THREADS,
                "cold": cold,
                "rerun": rerun,
                "fresh_edited_serial": fresh,
                "cold_eval_ms": cold["eval_ms"],
                "rerun_eval_ms": rerun["eval_ms"],
                "fresh_edited_serial_eval_ms": fresh["eval_ms"],
                "incremental_eval_speedup_vs_fresh_serial": round(fresh["eval_ms"] / rerun["eval_ms"], 3) if rerun["eval_ms"] else None,
                "rerun_cache_hits": rerun["cache_hits"],
                "rerun_cache_misses": rerun["cache_misses"],
                "rerun_cache_hit_ms": rerun["cache_hit_ms"],
                "rerun_cache_store_ms": rerun["cache_store_ms"],
                "peak_rss_kb": rerun["peak_rss_kb"],
                "outputs_sha256_equal_to_fresh_serial": inc_equal,
                "sha256_match": match_inc,
                "maps_checked": len(match_inc),
                "sha256_note": "SHA-256 of every PNG output (seven maps plus packed.png) equals a fresh serial render of the edited project",
            }
            doc["cases"].append(inc_case)
            doc["runs_per_case"][inc_id] = 1
            save()
            print(
                f"[bench] {inc_id}: cold {cold['eval_ms']} ms, rerun {rerun['eval_ms']} ms, fresh serial {fresh['eval_ms']} ms, hits {rerun['cache_hits']}, misses {rerun['cache_misses']}, equal={inc_equal}",
                flush=True,
            )
            shutil.rmtree(cache_dir, ignore_errors=True)

    shutil.rmtree(WORK, ignore_errors=True)
    save()
    print(f"[bench] wrote {OUT}", flush=True)


if __name__ == "__main__":
    main()
