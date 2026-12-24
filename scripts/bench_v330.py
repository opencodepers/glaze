#!/usr/bin/env python3
"""v3.3.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * prompt to inserted graph time in the real Editor model;
  * two-material blend prompt to inserted graph time;
  * a 20-prompt batch design run at the default variant count (3);
  * byte-identical reruns of every file produced by the batch run.

No hardware GPU timing is measured or claimed. Writes benchmarks/v330.json
incrementally after every measurement.
"""
import hashlib
import json
import os
import platform
import shutil
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
APP = ROOT / "target/release/glaze-app"
OUT = ROOT / "benchmarks/v330.json"
WORK = ROOT / "target/bench-v330"
PROMPT = "rusty iron plate"
BLEND_PROMPT = "rusty iron with brass rivets"
SEED = 42
THREADS = 4
BATCH_PROMPTS = [
    "rusty iron plate",
    "wet slate roof",
    "worn brass handle",
    "painted wood panel",
    "fine concrete floor",
    "large stone wall",
    "polished marble counter",
    "heavy asphalt road",
    "worn leather pouch",
    "fine fabric curtain",
    "terracotta planter",
    "wet moss",
    "rusty iron with brass rivets",
    "wet slate with moss",
    "worn leather with painted trim",
    "painted steel with worn brass",
    "blorptastic surface",
    "galvanized copper pipe",
    "weathered brick arch",
    "light wear concrete slab",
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


def all_files(root):
    return sorted(p for p in root.rglob("*") if p.is_file())


def report_without_timing(path):
    doc = json.loads(path.read_text())
    doc.pop("total_wall_seconds", None)
    doc.pop("out", None)
    for e in doc.get("entries", []):
        e.pop("wall_seconds", None)
        for v in e.get("variants", []):
            v.pop("seconds", None)
    return json.dumps(doc, sort_keys=True)


def main():
    clean_dir(WORK)
    doc = {
        "benchmark": "v330",
        "version": "3.3.0",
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
            "variants": 3,
            "engine": "offline local recipe engine (not a language model)",
        },
        "blend_prompt": {
            "text": BLEND_PROMPT,
            "seed": SEED,
            "variants": 3,
            "engine": "offline local recipe engine (not a language model)",
        },
        "methodology": {
            "prompt_to_inserted_graph": (
                "glaze-app --bench-design-json --design-prompt '<prompt>' runs the real "
                "Editor model on the prompt: recipe parse, three-variant graph generation, "
                "strict validation of the first variant and one undoable insertion, "
                "repeated 9 times with the first run discarded as a warmup; the reported "
                "median and mean are CPU wall times of that pipeline."
            ),
            "blend_prompt_to_inserted_graph": (
                "Same Editor pipeline with the two-material prompt 'rusty iron with brass "
                "rivets': the engine builds a layered project with a real blend mask and "
                "inserts it as one undo step."
            ),
            "batch_20_prompts_default_variants": (
                "glaze design --file <20 prompts> --out DIR --seed 42 --threads 4 --json "
                "uses the default variant count (3) and writes one project folder per "
                "prompt plus design-report.json. The report lists per-prompt status, "
                "chosen recipe, fallback flag, variant count, wall seconds and SHA-256 "
                "hashes of every produced .glaze project and design.json manifest."
            ),
            "byte_identical_reruns": (
                "The same 20-prompt batch command is run twice into separate folders. "
                "Every file produced by the batch (every project, every design.json "
                "manifest and every rendered file, if any) is SHA-256 hashed and compared "
                "for exact byte equality. design-report.json is also compared with only "
                "its wall-time fields and absolute output folder removed, because wall times and output paths differ by nature."
            ),
            "threads": THREADS,
            "incremental_cache": "disabled (GLAZE_INCREMENTAL_CACHE=0) for every run",
        },
    }

    print("[1/4] host VM summary", flush=True)
    doc["vm"] = host_vm()
    doc["measurements"] = {}
    write_json(doc)

    print("[2/4] prompt and two-material blend prompt to inserted graph", flush=True)
    ins, ins_wall = run_json([str(APP), "--bench-design-json", "--design-prompt", PROMPT])
    ins["command_wall_ms"] = round(ins_wall, 1)
    doc["measurements"]["prompt_to_inserted_graph"] = ins
    write_json(doc)

    blend, blend_wall = run_json(
        [str(APP), "--bench-design-json", "--design-prompt", BLEND_PROMPT]
    )
    blend["command_wall_ms"] = round(blend_wall, 1)
    doc["measurements"]["blend_prompt_to_inserted_graph"] = blend
    write_json(doc)

    print("[3/4] 20-prompt batch at default variants", flush=True)
    prompts = WORK / "prompts.txt"
    prompts.write_text("\n".join(BATCH_PROMPTS) + "\n")
    out_a = WORK / "batch-a"
    out_b = WORK / "batch-b"
    payload_a, wall_a = run_json(
        [
            str(BIN),
            "design",
            "--file",
            str(prompts),
            "--out",
            str(out_a),
            "--seed",
            str(SEED),
            "--threads",
            str(THREADS),
            "--json",
        ]
    )
    payload_b, wall_b = run_json(
        [
            str(BIN),
            "design",
            "--file",
            str(prompts),
            "--out",
            str(out_b),
            "--seed",
            str(SEED),
            "--threads",
            str(THREADS),
            "--json",
        ]
    )
    files_a = [p.relative_to(out_a).as_posix() for p in all_files(out_a)]
    files_b = [p.relative_to(out_b).as_posix() for p in all_files(out_b)]
    hashes_a = {rel: sha256_file(out_a / rel) for rel in files_a}
    hashes_b = {rel: sha256_file(out_b / rel) for rel in files_b}
    per_file_equal = {
        rel: (hashes_a.get(rel) == hashes_b.get(rel)) for rel in files_a
    }
    non_report_equal = all(
        eq for rel, eq in per_file_equal.items() if rel != "design-report.json"
    )
    report_equal_timing_stripped = report_without_timing(
        out_a / "design-report.json"
    ) == report_without_timing(out_b / "design-report.json")
    statuses = {}
    for e in payload_a["entries"]:
        statuses[e["status"]] = statuses.get(e["status"], 0) + 1
    doc["measurements"]["batch_20_prompts"] = {
        "prompts": len(BATCH_PROMPTS),
        "variants_per_prompt": 3,
        "seed": SEED,
        "threads": THREADS,
        "wall_seconds_run_a": round(wall_a / 1000.0, 3),
        "wall_seconds_run_b": round(wall_b / 1000.0, 3),
        "statuses": statuses,
        "fallbacks": sum(1 for e in payload_a["entries"] if e["fallback"]),
        "blends": sum(1 for e in payload_a["entries"] if e.get("blend")),
        "user_supplied_recipes": sum(
            1 for e in payload_a["entries"] if e.get("user_supplied")
        ),
        "variants_total": sum(len(e["variants"]) for e in payload_a["entries"]),
        "files_produced": len(files_a),
        "per_prompt_wall_seconds": [
            round(e["wall_seconds"], 4) for e in payload_a["entries"]
        ],
        "sha256_run_a": hashes_a,
    }
    write_json(doc)

    print("[4/4] byte-identical reruns of every produced file", flush=True)
    doc["measurements"]["byte_identical_reruns"] = {
        "files_compared": len(files_a),
        "same_file_list": files_a == files_b,
        "all_non_report_files_byte_identical": non_report_equal,
        "design_report_equal_with_timing_fields_removed": report_equal_timing_stripped,
        "per_file_equal": per_file_equal,
        "design_report_timing_note": (
            "design-report.json contains measured wall_seconds and total_wall_seconds, "
            "which differ between runs; all other files are byte-identical."
        ),
    }
    write_json(doc)
    if not (non_report_equal and report_equal_timing_stripped and files_a == files_b):
        raise RuntimeError("batch reruns are not byte-identical")
    print(json.dumps({"status": "ok", "out": str(OUT)}, indent=2))


if __name__ == "__main__":
    main()
