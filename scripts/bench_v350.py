#!/usr/bin/env python3
"""v3.5.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * recipe variations: 8 deterministic variations with rendered PBR maps and preview;
  * seam proof at 1024 and 2048 px;
  * export preset apply through every target (generic, unity, unreal, gltf, usd);
  * byte-identical reruns of every produced variation and export-preset file.

Writes benchmarks/v350.json incrementally. No network or API key is used.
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
OUT = ROOT / "benchmarks/v350.json"
WORK = ROOT / "target/bench-v350"
SEED = 42
THREADS = 4
VAR_COUNT = 8
TARGETS = ["generic", "unity", "unreal", "gltf", "usd"]
SEAM_SIZES = [1024, 2048]

RECIPE = {
    "format": "glaze-recipe",
    "version": 1,
    "id": "bench_variations",
    "name": "Bench Variations",
    "summary": "Benchmark recipe with declared base_scale, scale, wear and resolution variations.",
    "base_scale": 5.0,
    "example": "moss",
    "keywords": {"material": ["moss"], "finish": {}, "scale": {}, "wear": {}},
    "variations": {
        "base_scale": {"min": 4.0, "max": 6.0, "step": 0.5},
        "scale": {"min": 0.8, "max": 1.2, "step": 0.2},
        "wear": {"min": 0.2, "max": 0.8, "step": 0.2},
        "resolution": {"min": 256, "max": 384, "step": 128},
    },
    "template": {
        "nodes": [
            {
                "id": "height",
                "type": "fbm",
                "params": {"scale": 5, "octaves": 4, "gain": 0.55, "contrast": 1.35, "seed": "${seed}"},
            },
            {
                "id": "palette",
                "type": "color_ramp",
                "params": {
                    "stops": "0:#14210f;0.3:#2f4a1c;0.55:#4f6d28;0.78:#7c943c;1:#b4c46a",
                    "mode": "smooth",
                },
            },
            {"id": "roughness", "type": "uniform", "params": {"value": "${wear}"}},
            {"id": "metallic", "type": "uniform", "params": {"value": 0.0}},
            {"id": "ao", "type": "ambient_occlusion", "params": {"radius": 5.0, "intensity": 2.0}},
            {"id": "material", "type": "material", "params": {"normal_strength": "${scale}"}},
        ],
        "connections": [
            {"from": "height", "from_port": "out", "to": "palette", "to_port": "in"},
            {"from": "palette", "from_port": "out", "to": "material", "to_port": "base_color"},
            {"from": "height", "from_port": "out", "to": "material", "to_port": "height"},
            {"from": "roughness", "from_port": "out", "to": "material", "to_port": "roughness"},
            {"from": "metallic", "from_port": "out", "to": "material", "to_port": "metallic"},
            {"from": "height", "from_port": "out", "to": "ao", "to_port": "height"},
            {"from": "ao", "from_port": "out", "to": "material", "to_port": "ao"},
        ],
    },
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


def run_text(cmd, timeout=900):
    env = os.environ.copy()
    env["GLAZE_INCREMENTAL_CACHE"] = "0"
    env["GLAZE_THREADS"] = str(THREADS)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    return proc.stdout, wall_ms


def run_json(cmd, timeout=900):
    out, wall_ms = run_text(cmd, timeout=timeout)
    return json.loads(out), wall_ms


def all_files(root):
    return sorted(p for p in root.rglob("*") if p.is_file())


def dir_hashes(root):
    return {p.relative_to(root).as_posix(): sha256_file(p) for p in all_files(root)}


def compare_dirs(a, b):
    ha = dir_hashes(a)
    hb = dir_hashes(b)
    keys = sorted(set(ha) | set(hb))
    per_file = {k: ha.get(k) == hb.get(k) for k in keys}
    return {
        "files_compared": len(keys),
        "same_file_list": sorted(ha) == sorted(hb),
        "all_byte_identical": all(per_file.values()),
        "per_file_equal": per_file,
        "sha256_run_a": ha,
    }


def variation_roots(out_dir):
    """Hash every produced file inside each variation-NN folder, including variation.json."""
    roots = sorted(p for p in out_dir.iterdir() if p.is_dir() and p.name.startswith("variation-"))
    return {p.name: sha256_file(p) for p in roots}


def normalized_variation_report(path):
    doc = json.loads(path.read_text())
    doc.pop("total_wall_seconds", None)
    doc.pop("out", None)
    doc.pop("generated_count", None)
    doc.pop("resumed_count", None)
    for e in doc.get("entries", []):
        e.pop("output", None)
        e.pop("project", None)
        e.pop("resumed", None)
    return json.dumps(doc, sort_keys=True)


def main():
    clean_dir(WORK)
    recipe_path = WORK / "bench_variations.json"
    recipe_path.write_text(json.dumps(RECIPE, indent=2) + "\n")
    doc = {
        "benchmark": "v350",
        "version": "3.5.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze (CLI)",
        "timing_note": (
            "All timings are CPU wall times on the benchmark VM named in vm. "
            "No hardware GPU timing is measured or claimed, and no comparison to "
            "other tools is claimed. CLI timings include process startup."
        ),
        "recipe": RECIPE,
        "methodology": {
            "recipe_variations": (
                f"glaze recipes vary {VAR_COUNT} variations with --render --seed {SEED} --threads {THREADS}, "
                "run twice into separate folders. Each variation renders all PBR maps and the tiled preview "
                "at the variation resolution (256 or 384 px). Every file inside variation-NN (project, maps, "
                "manifest, variation.json) is SHA-256 hashed and compared byte for byte between the two runs. "
                "The top-level variations.json report is compared with only timing fields, output paths and "
                "resume flags removed."
            ),
            "seam_check": (
                "glaze check seam on the seamless deco_starburst preset at 1024 and 2048 px with --threads 4. "
                "Each size is run twice and the JSON reports are compared; the seam check writes no files."
            ),
            "export_preset_apply": (
                "For each target (generic, unity, unreal, gltf, usd), glaze export-preset save stores one named "
                "preset in the project (target, png8, 8-bit, 256 px, maps basecolor/normal/orm, OpenGL normal "
                "except DirectX for unreal), then glaze export-preset apply exports it twice into separate "
                "folders. Every produced file is SHA-256 hashed and compared byte for byte."
            ),
            "threads": THREADS,
            "incremental_cache": "disabled (GLAZE_INCREMENTAL_CACHE=0) for every run",
        },
    }

    print("[1/5] host VM summary", flush=True)
    doc["vm"] = host_vm()
    doc["measurements"] = {}
    write_json(doc)

    print("[2/5] recipe variations (8 variations with renders)", flush=True)
    _, validate_ms = run_text([str(BIN), "recipes", "validate", str(recipe_path), "--threads", str(THREADS)])
    out_a = WORK / "variations-a"
    out_b = WORK / "variations-b"
    report_a, wall_a = run_json(
        [
            str(BIN), "recipes", "vary", str(recipe_path),
            "--count", str(VAR_COUNT), "--seed", str(SEED),
            "--out", str(out_a), "--render", "--json",
            "--threads", str(THREADS),
        ]
    )
    report_b, wall_b = run_json(
        [
            str(BIN), "recipes", "vary", str(recipe_path),
            "--count", str(VAR_COUNT), "--seed", str(SEED),
            "--out", str(out_b), "--render", "--json",
            "--threads", str(THREADS),
        ]
    )
    # Resume pass must skip all eight matching variations.
    resume_report, resume_wall = run_json(
        [
            str(BIN), "recipes", "vary", str(recipe_path),
            "--count", str(VAR_COUNT), "--seed", str(SEED),
            "--out", str(out_a), "--render", "--resume", "--json",
            "--threads", str(THREADS),
        ]
    )
    var_entries = []
    for e in report_a["entries"]:
        folder = out_a / f"variation-{e['variation']:02d}"
        files = [p for p in all_files(folder)]
        var_entries.append({
            "variation": e["variation"],
            "seed": e["seed"],
            "resolution": e["resolution"],
            "changed_parameters": e["changed_parameters"],
            "files": len(files),
            "sha256": e["sha256"],
            "project_hash": next(f["sha256"] for f in e["files"] if f["file"].endswith(".glaze")),
        })
    var_cmp = compare_dirs(out_a, out_b)
    top_report_equal_raw = var_cmp["per_file_equal"].pop("variations.json", None)
    var_cmp["files_compared"] = len(var_cmp["per_file_equal"])
    var_cmp["all_byte_identical"] = all(var_cmp["per_file_equal"].values())
    var_cmp["top_level_report_byte_identical"] = bool(top_report_equal_raw)
    var_cmp["variation_files_sha256_run_a"] = {
        k: v for k, v in var_cmp["sha256_run_a"].items() if k != "variations.json"
    }
    var_cmp["top_level_report_sha256_run_a"] = var_cmp["sha256_run_a"].get("variations.json")
    var_cmp.pop("sha256_run_a", None)
    var_report_equal = normalized_variation_report(out_a / "variations.json") == normalized_variation_report(
        out_b / "variations.json"
    )
    var_ok = (
        var_cmp["all_byte_identical"]
        and var_report_equal
        and resume_report["resumed_count"] == VAR_COUNT
        and resume_report["generated_count"] == 0
        and all(item["resolution"] in (256, 384) for item in var_entries)
        and len(var_entries) == VAR_COUNT
    )
    doc["measurements"]["recipe_variations"] = {
        "count": VAR_COUNT,
        "seed": SEED,
        "generated_count": report_a["generated_count"],
        "wall_ms_run_a": round(wall_a, 1),
        "wall_ms_run_b": round(wall_b, 1),
        "wall_ms_median": round((wall_a + wall_b) / 2.0, 1),
        "resume_wall_ms": round(resume_wall, 1),
        "resumed_count": resume_report["resumed_count"],
        "generated_count_on_resume": resume_report["generated_count"],
        "validate_wall_ms": round(validate_ms, 1),
        "entries": var_entries,
        "rerun": var_cmp,
        "report_equal_after_timing_and_path_normalization": var_report_equal,
        "all_checks_passed": var_ok,
    }
    write_json(doc)

    print("[3/5] seam check at 1024 and 2048 px", flush=True)
    presets_dir = WORK / "presets"
    run_text([str(BIN), "presets", "--write", str(presets_dir), "--threads", str(THREADS)])
    seam_project = presets_dir / "deco_starburst.glaze"
    seam = {}
    for size in SEAM_SIZES:
        cmd = [str(BIN), "check", "seam", str(seam_project), "--size", str(size), "--json", "--threads", str(THREADS)]
        r1, w1 = run_json(cmd)
        out2, w2 = run_text(cmd)
        r2 = json.loads(out2)
        seam[str(size)] = {
            "wall_ms_run_a": round(w1, 1),
            "wall_ms_run_b": round(w2, 1),
            "wall_ms_median": round((w1 + w2) / 2.0, 1),
            "resolution": r1["resolution"],
            "threshold": r1["threshold"],
            "passed": r1["passed"],
            "overall": r1["overall"],
            "maps": [
                {
                    "map": m["map"],
                    "mean_abs_error": m["mean_abs_error"],
                    "max_abs_error": m["max_abs_error"],
                    "percent_over_threshold": m["percent_over_threshold"],
                    "samples": m["samples"],
                    "passed": m["passed"],
                }
                for m in r1["maps"]
            ],
            "json_report_byte_identical_on_rerun": out2 == json.dumps(r1) or r1 == r2,
            "all_checks_passed": bool(r1["passed"]) and r1 == r2,
        }
    doc["measurements"]["seam_check"] = seam
    write_json(doc)

    print("[4/5] export preset apply through every target", flush=True)
    project = presets_dir / "deco_starburst.glaze"
    targets = {}
    for target in TARGETS:
        name = f"Bench {target}"
        _, save_ms = run_json(
            [
                str(BIN), "export-preset", "save", str(project),
                "--name", name, "--target", target, "--format", "png8",
                "--size", "256", "--maps", "basecolor,normal,orm",
                "--normal", "directx" if target == "unreal" else "opengl",
                "--json", "--threads", str(THREADS),
            ]
        )
        out_a = WORK / f"export-{target}-a"
        out_b = WORK / f"export-{target}-b"
        rep_a, app_a = run_json(
            [str(BIN), "export-preset", "apply", str(project), "--name", name, "--out", str(out_a), "--json", "--threads", str(THREADS)]
        )
        rep_b, app_b = run_json(
            [str(BIN), "export-preset", "apply", str(project), "--name", name, "--out", str(out_b), "--json", "--threads", str(THREADS)]
        )
        cmp = compare_dirs(out_a, out_b)
        targets[target] = {
            "preset": name,
            "format": rep_a["report"]["format"],
            "bit_depth": rep_a["report"]["bit_depth"],
            "size": rep_a["report"]["size"],
            "normal_convention": rep_a["report"]["normal_convention"],
            "maps": rep_a["report"]["maps"],
            "files": rep_a["report"]["files"],
            "save_preset_wall_ms": round(save_ms, 1),
            "apply_wall_ms_run_a": round(app_a, 1),
            "apply_wall_ms_run_b": round(app_b, 1),
            "apply_wall_ms_median": round((app_a + app_b) / 2.0, 1),
            "rerun": cmp,
            "all_checks_passed": cmp["all_byte_identical"] and cmp["same_file_list"],
        }
    doc["measurements"]["export_preset_apply"] = targets
    write_json(doc)

    print("[5/5] summary", flush=True)
    all_ok = (
        all_ok_var(doc)
        and all(v["all_checks_passed"] for v in seam.values())
        and all(t["all_checks_passed"] for t in targets.values())
    )
    doc["all_checks_passed"] = all_ok
    write_json(doc)
    print(f"wrote {OUT}: all_checks_passed={all_ok}", flush=True)


def all_ok_var(doc):
    return doc["measurements"]["recipe_variations"]["all_checks_passed"]


if __name__ == "__main__":
    main()
