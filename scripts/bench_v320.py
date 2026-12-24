#!/usr/bin/env python3
"""v3.2.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * prompt to inserted graph time in the real Editor model (recipe parse +
    graph generation + strict validation + one undoable insertion);
  * render time of generated variants at 1024 px and 2048 px on CPU;
  * byte-identical rerenders (SHA-256 equality of every map and project file
    across two independent runs).

No hardware GPU timing is measured or claimed, and no invented numbers or
comparisons to other tools are included. Writes benchmarks/v320.json
incrementally after every measurement.
"""
import hashlib
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
APP = ROOT / "target/release/glaze-app"
OUT = ROOT / "benchmarks/v320.json"
WORK = ROOT / "target/bench-v320"
PROMPT = "rusty iron plate"
SEED = 42
VARIANTS = 3
THREADS = 4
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


def write_json(doc):
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(doc, indent=2) + "\n")


def clean_dir(path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)


def run_json(cmd, timeout=600):
    env = os.environ.copy()
    env["GLAZE_INCREMENTAL_CACHE"] = "0"
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    return json.loads(proc.stdout), wall_ms


def design_render(out_dir, size, timeout=600):
    payload, wall_ms = run_json(
        [
            str(BIN),
            "design",
            PROMPT,
            "--variants",
            str(VARIANTS),
            "--seed",
            str(SEED),
            "--out",
            str(out_dir),
            "--render",
            "--size",
            str(size),
            "--threads",
            str(THREADS),
            "--json",
        ],
        timeout=timeout,
    )
    return payload, wall_ms


def map_hashes(out_dir, size, variants):
    result = {}
    for n in range(1, variants + 1):
        vdir = out_dir / f"variant-{n}"
        entry = {"project_glaze": sha256_file(out_dir / f"variant-{n}.glaze")}
        for name in MAPS:
            p = vdir / name
            entry[name] = sha256_file(p) if p.is_file() else None
        result[f"variant-{n}"] = entry
    return result


def main():
    clean_dir(WORK)
    doc = {
        "benchmark": "v320",
        "version": "3.2.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze and target/release/glaze-app",
        "timing_note": (
            "All timings are CPU wall times on the benchmark VM named in vm. "
            "No hardware GPU timing is measured or claimed, and no comparison to "
            "other tools is claimed."
        ),
        "prompt": {
            "text": PROMPT,
            "seed": SEED,
            "variants": VARIANTS,
            "engine": "offline local recipe engine (not a language model)",
        },
        "methodology": {
            "prompt_to_inserted_graph": (
                "glaze-app --bench-design-json runs the real Editor model on the "
                "prompt: recipe parse, three-variant graph generation, strict "
                "validation of the first variant and one undoable insertion, "
                "repeated 9 times with the first run discarded as a warmup; the "
                "reported median and mean are CPU wall times of that pipeline."
            ),
            "variant_render_1024_and_2048": (
                "glaze design '<prompt>' --variants 3 --seed 42 --render --size N "
                "--threads 4 --json renders every generated variant map set on CPU "
                "(basecolor, height, normal, roughness, metallic, ao, orm, tiled "
                "preview) through the CLI export path. Per-variant seconds are the "
                "render phase (evaluation plus PNG export) reported by the CLI; "
                "wall_seconds covers the whole design and render command."
            ),
            "byte_identical_rerenders": (
                "The same design + render command is run twice into separate "
                "folders at 1024 px and at 2048 px. Every generated variant "
                ".glaze project file and every rendered PNG map is SHA-256 hashed "
                "and compared for exact byte equality between the two runs."
            ),
            "maps": MAPS,
            "threads": THREADS,
            "incremental_cache": "disabled (GLAZE_INCREMENTAL_CACHE=0) for every run",
        },
    }

    print("[1/4] host VM summary", flush=True)
    doc["vm"] = host_vm()
    doc["measurements"] = {}
    write_json(doc)

    print("[2/4] prompt to inserted graph", flush=True)
    ins, ins_wall = run_json([str(APP), "--bench-design-json", "--design-prompt", PROMPT])
    ins["command_wall_ms"] = round(ins_wall, 1)
    doc["measurements"]["prompt_to_inserted_graph"] = ins
    write_json(doc)

    print("[3/4] generated variant render at 1024 px on CPU", flush=True)
    out1024_a = WORK / "render-1024-a"
    out1024_b = WORK / "render-1024-b"
    payload_1024_a, wall_1024_a = design_render(out1024_a, 1024)
    payload_1024_b, wall_1024_b = design_render(out1024_b, 1024)
    hashes_1024_a = map_hashes(out1024_a, 1024, VARIANTS)
    hashes_1024_b = map_hashes(out1024_b, 1024, VARIANTS)
    identical_1024 = hashes_1024_a == hashes_1024_b
    doc["measurements"]["render_1024"] = {
        "size": 1024,
        "device": "cpu",
        "threads": THREADS,
        "wall_seconds_run_a": round(wall_1024_a / 1000.0, 3),
        "wall_seconds_run_b": round(wall_1024_b / 1000.0, 3),
        "variant_render_seconds_run_a": [
            r["seconds"] for r in payload_1024_a["renders"]
        ],
        "variant_render_seconds_run_b": [
            r["seconds"] for r in payload_1024_b["renders"]
        ],
        "variant_1_render_seconds": payload_1024_a["renders"][0]["seconds"],
        "variants_rendered": len(payload_1024_a["renders"]),
        "byte_identical_rerenders": identical_1024,
        "sha256_run_a": hashes_1024_a,
    }
    write_json(doc)
    if not identical_1024:
        raise RuntimeError("1024 px rerenders are not byte-identical")

    print("[4/4] generated variant render at 2048 px on CPU", flush=True)
    out2048_a = WORK / "render-2048-a"
    out2048_b = WORK / "render-2048-b"
    payload_2048_a, wall_2048_a = design_render(out2048_a, 2048)
    payload_2048_b, wall_2048_b = design_render(out2048_b, 2048)
    hashes_2048_a = map_hashes(out2048_a, 2048, VARIANTS)
    hashes_2048_b = map_hashes(out2048_b, 2048, VARIANTS)
    identical_2048 = hashes_2048_a == hashes_2048_b
    doc["measurements"]["render_2048"] = {
        "size": 2048,
        "device": "cpu",
        "threads": THREADS,
        "wall_seconds_run_a": round(wall_2048_a / 1000.0, 3),
        "wall_seconds_run_b": round(wall_2048_b / 1000.0, 3),
        "variant_render_seconds_run_a": [
            r["seconds"] for r in payload_2048_a["renders"]
        ],
        "variant_render_seconds_run_b": [
            r["seconds"] for r in payload_2048_b["renders"]
        ],
        "variant_1_render_seconds": payload_2048_a["renders"][0]["seconds"],
        "variants_rendered": len(payload_2048_a["renders"]),
        "byte_identical_rerenders": identical_2048,
        "sha256_run_a": hashes_2048_a,
    }
    write_json(doc)
    if not identical_2048:
        raise RuntimeError("2048 px rerenders are not byte-identical")

    # Compact summary mirrors the headline numbers for docs and release notes.
    doc["summary"] = {
        "prompt_to_inserted_graph_median_ms": ins["median_ms"],
        "prompt_to_inserted_graph_mean_ms": ins["mean_ms"],
        "variant_1_render_1024_seconds": payload_1024_a["renders"][0]["seconds"],
        "variant_1_render_2048_seconds": payload_2048_a["renders"][0]["seconds"],
        "byte_identical_rerenders_1024": identical_1024,
        "byte_identical_rerenders_2048": identical_2048,
        "all_render_timings_cpu_only": True,
    }
    write_json(doc)
    print(json.dumps(doc["summary"], indent=2), flush=True)
    print(f"wrote {OUT}", flush=True)


if __name__ == "__main__":
    try:
        main()
    except Exception as exc:
        print(f"bench_v320 failed: {exc}", file=sys.stderr)
        sys.exit(1)
