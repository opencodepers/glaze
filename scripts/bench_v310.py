#!/usr/bin/env python3
"""v3.1.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * editor UI frame time in the real GlazeApp update loop while the background
    refine worker runs a 4096 px painted_metal render;
  * time to first 128 px preview after one parameter edit, and refine time at
    2048 px with cache reuse against a cold cache render;
  * cache hit rate of a second render of the same project;
  * namespace isolation proof for a second project (no eviction of the first);
  * SHA-256 equality of every map plus packed.png from the cached parallel
    render against a fresh serial (--threads 1, cache off) render.

Writes benchmarks/v310.json incrementally after every measurement.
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
APP = ROOT / "target/release/glaze-app"
OUT = ROOT / "benchmarks/v310.json"
WORK = ROOT / "target/bench-v310"
SPILL = WORK / "spill"
MAPS = "basecolor,height,normal,roughness,metallic,ao,orm"
EDIT_NODE = "base_metal"
EDIT_DELTA = -0.2
THREADS = 4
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


def clean_dir(path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)


def run_json(cmd, env_extra, timeout=420):
    env = os.environ.copy()
    env.update(env_extra)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    payload = json.loads(proc.stdout)
    return payload, wall_ms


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


def run_export(project_path, size, out_dir, threads, env_extra):
    clean_dir(out_dir)
    cmd = [
        str(BIN), "export", str(project_path),
        "--target", "generic", "--format", "png8",
        "--size", str(size), "--maps", MAPS,
        "--out", str(out_dir),
        "--threads", str(threads),
        "--spill-dir", str(SPILL),
        "--json",
    ]
    payload, wall_ms = run_json(cmd, env_extra)
    memory = payload.get("memory", {})
    pngs = sorted(p for p in out_dir.iterdir() if p.suffix.lower() == ".png")
    hashes = {p.name: sha256_file(p) for p in pngs}
    expected = {"basecolor.png", "height.png", "normal.png", "roughness.png",
                "metallic.png", "ao.png", "orm.png", "packed.png"}
    if not expected.issubset(hashes):
        raise RuntimeError(f"missing outputs from export: {sorted(expected - set(hashes))}")
    result = {
        "wall_ms": round(wall_ms, 1),
        "eval_ms": round(payload.get("eval_seconds", 0.0) * 1000.0, 1),
        "export_ms": round(payload.get("export_seconds", 0.0) * 1000.0, 1),
        "threads_used": memory.get("threads_used"),
        "cache_hits": memory.get("cache_hits", 0),
        "cache_misses": memory.get("cache_misses", 0),
        "cache_hit_ms": memory.get("cache_hit_ms", 0.0),
        "cache_store_ms": memory.get("cache_store_ms", 0.0),
        "peak_rss_mb": round((memory.get("peak_rss_kb") or 0) / 1024.0, 1),
        "maps_sha256": hashes,
    }
    shutil.rmtree(out_dir, ignore_errors=True)
    return result


def eval_memory(project, size, env_extra):
    cmd = [
        str(BIN), "eval", str(project), "--size", str(size),
        "--threads", str(THREADS), "--device", "cpu", "--json",
    ]
    payload, wall_ms = run_json(cmd, env_extra)
    memory = payload.get("memory", {})
    return {
        "wall_ms": round(wall_ms, 1),
        "eval_ms": round(payload.get("eval_seconds", 0.0) * 1000.0, 1),
        "cache_hits": memory.get("cache_hits", 0),
        "cache_misses": memory.get("cache_misses", 0),
        "cache_hit_ms": memory.get("cache_hit_ms", 0.0),
        "cache_store_ms": memory.get("cache_store_ms", 0.0),
        "threads_used": memory.get("threads_used"),
    }


def cache_list(env_extra):
    payload, _ = run_json([str(BIN), "cache", "list", "--json"], env_extra)
    return payload


def main():
    if not BIN.is_file() or not APP.is_file():
        sys.exit("missing release binaries target/release/glaze and target/release/glaze-app")
    clean_dir(WORK)
    SPILL.mkdir(parents=True, exist_ok=True)
    vm = host_vm()
    doc = {
        "benchmark": "v310",
        "version": "3.1.0",
        "generated_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime()),
        "binary": "target/release/glaze and target/release/glaze-app",
        "timing_note": "All timings are CPU wall times on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "methodology": {
            "editor_ui_frame_time": "glaze-app --preset painted_metal --bench-ui-json drives the real GlazeApp::update_ui code in a headless egui loop at 1440x900 with 16 ms between frames (60 Hz pacing) while the background refine worker renders painted_metal at 4096 px with a cold project cache; update time is the CPU wall time of one UI update call.",
            "time_to_first_preview": "glaze-app --preset painted_metal --bench-ladder-json applies the base_metal value -0.2 edit, submits a 128 px preview and a 2048 px refine to the real live worker threads, and reports wall time from submit to each Done message; preview_ms is the time to first preview after the edit on the warm cache.",
            "refine_cache_reuse_vs_cold": "the same ladder run uses a cache warmed by one earlier 2048 px eval of the unedited project; the cold case uses a new empty cache directory. Both render the same 2048 px edited project through the refine worker.",
            "second_render_hit_rate": "two glaze eval runs of the same unedited painted_metal project at 2048 px in the same project cache; the second run reports cache_hits, cache_misses and hit_rate = hits / (hits + misses).",
            "second_project_namespace": "engine_trim at 512 px is rendered in the same cache root as painted_metal; cache list --json before and after shows two namespaces, and the painted_metal namespace entry count and bytes are compared before and after.",
            "sha256_equality": "cached parallel export (--threads 4, warm project cache after a cold run) of painted_metal at 2048 px with channel_pack enabled against a fresh serial export (--threads 1, GLAZE_INCREMENTAL_CACHE=0); every PNG including packed.png is SHA-256 compared.",
            "maps": ["basecolor.png", "height.png", "normal.png", "roughness.png", "metallic.png", "ao.png", "orm.png", "packed.png"],
            "incremental_cache_cap_mb": int(CACHE_CAP_MB),
        },
        "vm": vm,
        "measurements": {},
    }
    OUT.write_text(json.dumps(doc, indent=2) + "\n")

    def save():
        doc["generated_at"] = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        OUT.write_text(json.dumps(doc, indent=2) + "\n")

    # 1. Editor UI frame time during a 4096 px render (cold project cache).
    print("[bench] editor UI frame time during 4096 px refine", flush=True)
    ui_cache = WORK / "ui-cache"
    clean_dir(ui_cache)
    env_ui = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(ui_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
    }
    ui, _ = run_json(
        [str(APP), "--preset", "painted_metal", "--bench-ui-json"],
        env_ui,
        timeout=420,
    )
    doc["measurements"]["editor_ui_frame_time_4096"] = ui
    save()
    print(f"[bench] UI: frames={ui['frames_during_render']} avg={ui['avg_update_ms']} ms p95={ui['p95_update_ms']} ms refine={ui['refine_ms']} ms", flush=True)
    shutil.rmtree(ui_cache, ignore_errors=True)

    # 2. Ladder: first preview after edit, refine warm vs cold; second render hit rate.
    print("[bench] ladder and second-render hit rate", flush=True)
    ladder_cache = WORK / "ladder-cache"
    clean_dir(ladder_cache)
    env_ladder = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(ladder_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
    }
    painted_src = ROOT / "examples/materials/painted_metal.glaze"
    first = eval_memory(painted_src, 2048, env_ladder)
    second = eval_memory(painted_src, 2048, env_ladder)
    total = second["cache_hits"] + second["cache_misses"]
    second["hit_rate"] = round(second["cache_hits"] / total, 4) if total else 0.0
    warm_cache = WORK / "ladder-warm-editor-cache"
    clean_dir(warm_cache)
    env_warm = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(warm_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
        "GLAZE_BENCH_WARM": "1",
    }
    warm, _ = run_json(
        [str(APP), "--preset", "painted_metal", "--bench-ladder-json"],
        env_warm,
        timeout=420,
    )
    cold_cache = WORK / "ladder-cold-cache"
    clean_dir(cold_cache)
    env_cold = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(cold_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
    }
    cold, _ = run_json(
        [str(APP), "--preset", "painted_metal", "--bench-ladder-json"],
        env_cold,
        timeout=420,
    )
    doc["measurements"]["ladder"] = {
        "first_render_cold": first,
        "second_render_same_project": second,
        "preview_after_edit_warm_ms": warm["preview_ms"],
        "refine_warm_ms": warm["refine_ms"],
        "refine_warm": warm,
        "preview_after_edit_cold_ms": cold["preview_ms"],
        "refine_cold_ms": cold["refine_ms"],
        "refine_cold": cold,
        "refine_cache_reuse_speedup": round(cold["refine_ms"] / warm["refine_ms"], 3) if warm["refine_ms"] else None,
    }
    save()
    print(f"[bench] preview {warm['preview_ms']} ms, refine warm {warm['refine_ms']} ms (hits {warm['cache_hits']}) vs cold {cold['refine_ms']} ms, second render hit rate {second['hit_rate']}", flush=True)
    shutil.rmtree(ladder_cache, ignore_errors=True)
    shutil.rmtree(cold_cache, ignore_errors=True)

    # 3. Second project namespace isolation proof.
    print("[bench] namespace isolation", flush=True)
    ns_cache = WORK / "ns-cache"
    clean_dir(ns_cache)
    env_ns = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(ns_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
    }
    eval_memory(painted_src, 512, env_ns)
    before = cache_list(env_ns)
    painted_before = next(n for n in before["namespaces"] if "Painted" in n["project"])
    engine_src = ROOT / "examples/materials/engine_trim.glaze"
    eval_memory(engine_src, 512, env_ns)
    after = cache_list(env_ns)
    painted_after = next((n for n in after["namespaces"] if n["id"] == painted_before["id"]), None)
    engine_after = next((n for n in after["namespaces"] if "Engine" in n["project"]), None)
    doc["measurements"]["namespace_isolation"] = {
        "before_second_project": before,
        "after_second_project": after,
        "painted_namespace_before": painted_before,
        "painted_namespace_after": painted_after,
        "engine_namespace": engine_after,
        "second_project_has_own_namespace": engine_after is not None and engine_after["id"] != painted_before["id"],
        "first_project_not_evicted": (
            painted_after is not None
            and painted_after["files"] == painted_before["files"]
            and painted_after["bytes"] == painted_before["bytes"]
            and painted_after["files"] > 0
        ),
    }
    save()
    print(f"[bench] namespaces before={len(before['namespaces'])} after={len(after['namespaces'])} painted preserved={doc['measurements']['namespace_isolation']['first_project_not_evicted']}", flush=True)
    shutil.rmtree(ns_cache, ignore_errors=True)

    # 4. SHA-256 equality cached parallel vs fresh serial at 2048 px.
    print("[bench] SHA-256 equality cached vs fresh serial at 2048 px", flush=True)
    project_path, _data = base_project("painted_metal")
    sha_cache = WORK / "sha-cache"
    clean_dir(sha_cache)
    env_sha = {
        "GLAZE_INCREMENTAL_CACHE_DIR": str(sha_cache),
        "GLAZE_INCREMENTAL_CACHE_MAX_MB": CACHE_CAP_MB,
    }
    cold_out = WORK / "sha-cold"
    warm_out = WORK / "sha-warm"
    fresh_out = WORK / "sha-fresh"
    cold_exp = run_export(project_path, 2048, cold_out, THREADS, env_sha)
    warm_exp = run_export(project_path, 2048, warm_out, THREADS, env_sha)
    fresh_exp = run_export(project_path, 2048, fresh_out, 1, {"GLAZE_INCREMENTAL_CACHE": "0"})
    match = {name: fresh_exp["maps_sha256"].get(name) == digest for name, digest in warm_exp["maps_sha256"].items()}
    all_equal = len(match) == 8 and all(match.values())
    doc["measurements"]["sha256_equality_2048"] = {
        "project": "painted_metal (channel_pack enabled)",
        "resolution": 2048,
        "cold_parallel": cold_exp,
        "cached_parallel": warm_exp,
        "fresh_serial": fresh_exp,
        "sha256_match": match,
        "maps_checked": len(match),
        "all_equal": all_equal,
        "cached_parallel_hits": warm_exp["cache_hits"],
    }
    save()
    print(f"[bench] SHA equality={all_equal}, cached hits={warm_exp['cache_hits']}", flush=True)

    shutil.rmtree(WORK, ignore_errors=True)
    save()
    print(f"[bench] wrote {OUT}", flush=True)


if __name__ == "__main__":
    main()
