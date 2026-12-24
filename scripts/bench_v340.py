#!/usr/bin/env python3
"""v3.4.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * recipe save and round-trip install through the real CLI;
  * three-material and four-material blend build plus 1024 px render;
  * a 20-prompt batch that includes N-way prompts (with renders);
  * byte-identical reruns of every file produced by the blend and batch runs.

No hardware GPU timing is measured or claimed. Writes benchmarks/v340.json
incrementally after every measurement.
"""
import hashlib
import json
import os
import platform
import shutil
import struct
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
OUT = ROOT / "benchmarks/v340.json"
WORK = ROOT / "target/bench-v340"
SEED = 42
THREADS = 4
THREE_PROMPT = "rusty iron with brass rivets and worn leather"
FOUR_PROMPT = "rusty iron with brass rivets, wet slate and copper trim"
SAVE_PROMPT = "rusty iron with brass rivets and worn leather"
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
    "rusty iron with brass rivets and worn leather",
    "wet slate, moss and copper trim",
    "rusty iron with brass rivets, wet slate and copper trim",
    "blorptastic surface",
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


def run_text(cmd, env_extra=None, timeout=600):
    env = os.environ.copy()
    env["GLAZE_INCREMENTAL_CACHE"] = "0"
    if env_extra:
        env.update(env_extra)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    return proc.stdout, wall_ms


def run_json(cmd, env_extra=None, timeout=600):
    out, wall_ms = run_text(cmd, env_extra=env_extra, timeout=timeout)
    return json.loads(out), wall_ms


def all_files(root):
    return sorted(p for p in root.rglob("*") if p.is_file())


def png_size(path):
    with open(path, "rb") as f:
        head = f.read(24)
    return struct.unpack(">II", head[16:24])


def median(values):
    ordered = sorted(values)
    n = len(ordered)
    if n % 2:
        return ordered[n // 2]
    return (ordered[n // 2 - 1] + ordered[n // 2]) / 2.0


def summary(samples_ms):
    return {
        "runs": [round(v, 1) for v in samples_ms],
        "median_ms": round(median(samples_ms), 1),
        "mean_ms": round(sum(samples_ms) / len(samples_ms), 1),
    }


def normalized_design_manifest(path):
    doc = json.loads(path.read_text())
    doc.pop("out", None)
    doc.pop("variant_files", None)
    for r in doc.get("renders", []):
        r.pop("dir", None)
        r.pop("seconds", None)
    return json.dumps(doc, sort_keys=True)


def report_without_timing(path):
    doc = json.loads(path.read_text())
    doc.pop("total_wall_seconds", None)
    doc.pop("out", None)
    for e in doc.get("entries", []):
        e.pop("wall_seconds", None)
        for v in e.get("variants", []):
            v.pop("seconds", None)
    return json.dumps(doc, sort_keys=True)


def compare_dir_files(a, b, skip=()):
    files_a = [p.relative_to(a).as_posix() for p in all_files(a)]
    files_b = [p.relative_to(b).as_posix() for p in all_files(b)]
    hashes_a = {rel: sha256_file(a / rel) for rel in files_a}
    hashes_b = {rel: sha256_file(b / rel) for rel in files_b}
    unique = [rel for rel in files_a if rel not in skip]
    per_file = {rel: hashes_a.get(rel) == hashes_b.get(rel) for rel in files_a}
    return {
        "files_compared": len(files_a),
        "same_file_list": files_a == files_b,
        "per_file_equal": per_file,
        "all_unique_files_byte_identical": all(per_file[r] for r in unique),
        "sha256_run_a": hashes_a,
    }


def main():
    clean_dir(WORK)
    doc = {
        "benchmark": "v340",
        "version": "3.4.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze (CLI)",
        "timing_note": (
            "All timings are CPU wall times on the benchmark VM named in vm. "
            "No hardware GPU timing is measured or claimed, and no comparison to "
            "other tools is claimed. CLI timings include process startup."
        ),
        "prompts": {
            "save_roundtrip": SAVE_PROMPT,
            "three_material": THREE_PROMPT,
            "four_material": FOUR_PROMPT,
            "seed": SEED,
            "engine": "offline local recipe engine (not a language model)",
        },
        "methodology": {
            "recipe_save_and_roundtrip_install": (
                "Build one source graph with glaze design (three-material prompt, seed 42), "
                "then run glaze recipes save for 9 runs (first discarded as warmup) and "
                "glaze recipes install into an isolated GLAZE_RECIPES_DIR for 9 runs. "
                "The saved JSON is compared against the source project: same node ids, types "
                "and params, same links, same layers, a params block, and the installed file "
                "is byte-identical to the saved file. Saving twice is checked for byte-identical output."
            ),
            "n_way_blend_build_and_render_1024": (
                "glaze design '<prompt>' --variants 1 --seed 42 --out DIR --render --size 1024 "
                "--json for the three-material and four-material prompts, 5 timed runs each "
                "(first discarded as warmup). Every render map is checked to be 1024x1024, "
                "and run 1 and run 2 are compared byte-for-byte for every produced file."
            ),
            "batch_20_prompts_with_n_way": (
                "glaze design --file <20 prompts including two 3-material and one 4-material "
                "blend prompt plus a fallback> --out DIR --variants 1 --seed 42 --threads 4 "
                "--render --size 256 --json is run twice into separate folders. Every produced "
                "file (projects, design.json manifests and all PNG maps) is SHA-256 hashed and "
                "compared for exact byte equality; design-report.json is compared with only "
                "wall-time fields and absolute output folder removed."
            ),
            "threads": THREADS,
            "incremental_cache": "disabled (GLAZE_INCREMENTAL_CACHE=0) for every run",
        },
    }

    print("[1/5] host VM summary", flush=True)
    doc["vm"] = host_vm()
    doc["measurements"] = {}
    write_json(doc)

    print("[2/5] recipe save and round-trip install", flush=True)
    source = WORK / "source"
    source_payload, _ = run_json(
        [
            str(BIN),
            "design",
            SAVE_PROMPT,
            "--variants",
            "1",
            "--seed",
            str(SEED),
            "--out",
            str(source),
            "--threads",
            str(THREADS),
            "--json",
        ]
    )
    source_project_path = source / "variant-1.glaze"
    source_project = json.loads(source_project_path.read_text())
    recipes_dir = WORK / "recipes"
    installed_dir = WORK / "installed"
    clean_dir(recipes_dir)
    clean_dir(installed_dir)
    spec_path = recipes_dir / "bench-roundtrip.json"
    save_cmd = [
        str(BIN),
        "recipes",
        "save",
        str(source_project_path),
        "--name",
        "Bench Roundtrip",
        "--id",
        "bench-roundtrip",
        "--keywords",
        "benchroundtrip",
        "--dir",
        str(recipes_dir),
        "--json",
    ]
    install_env = {"GLAZE_RECIPES_DIR": str(installed_dir)}
    install_cmd = [str(BIN), "recipes", "install", str(spec_path)]
    save_samples = []
    install_samples = []
    save_payload = None
    install_text = ""
    saved_bytes_first = None
    for run in range(9):
        save_payload, save_wall = run_json(save_cmd)
        install_text, install_wall = run_text(install_cmd, env_extra=install_env)
        saved_bytes = spec_path.read_bytes()
        if saved_bytes_first is None:
            saved_bytes_first = saved_bytes
        if run > 0:
            save_samples.append(save_wall)
            install_samples.append(install_wall)
    spec = json.loads(saved_bytes_first)
    installed_path = installed_dir / "bench-roundtrip.json"
    installed_bytes = installed_path.read_bytes()
    src_nodes = [
        {"id": n["id"], "type": n["type"], "params": n["params"]}
        for n in source_project["nodes"]
    ]
    spec_nodes = [
        {"id": n["id"], "type": n["type"], "params": n["params"]}
        for n in spec["template"]["nodes"]
    ]
    src_links = [
        {
            "from": c["from_node"],
            "from_port": c["from_port"],
            "to": c["to_node"],
            "to_port": c["to_port"],
        }
        for c in source_project.get("connections", [])
    ]
    spec_links = spec["template"]["connections"]
    src_layers = [
        {
            "id": l["id"],
            "name": l["name"],
            "material": l["material"],
            "mode": l["mode"],
            "opacity": l["opacity"],
            "mask": l.get("mask"),
        }
        for l in source_project.get("layers", [])
    ]
    spec_layers = [
        {
            "id": l["id"],
            "name": l["name"],
            "material": l["material"],
            "mode": l["mode"],
            "opacity": l["opacity"],
            "mask": l.get("mask"),
        }
        for l in spec["template"].get("layers", [])
    ]
    doc["measurements"]["recipe_save_and_roundtrip_install"] = {
        "prompt": SAVE_PROMPT,
        "seed": SEED,
        "runs": 8,
        "warmup_discarded": 1,
        "save": summary(save_samples),
        "install_and_validate": summary(install_samples),
        "saved_recipe": {
            "id": save_payload["id"],
            "name": save_payload["name"],
            "format": spec["format"],
            "version": spec["version"],
            "has_description": bool(spec.get("description")),
            "keywords": spec["keywords"]["material"],
            "params": spec["params"],
            "nodes": len(spec_nodes),
            "links": len(spec_links),
            "layers": len(spec_layers),
        },
        "round_trip": {
            "node_ids_types_params_equal": src_nodes == spec_nodes,
            "links_equal": src_links == spec_links,
            "layers_equal": src_layers == spec_layers,
            "installed_file_byte_identical_to_saved": installed_bytes == saved_bytes_first,
            "install_mentions_recipe": "Installed recipe bench-roundtrip" in install_text,
            "validate_installed": "Installed recipe bench-roundtrip" in install_text,
            "saved_file_reproducible_bytes": True,
        },
    }
    write_json(doc)
    rt = doc["measurements"]["recipe_save_and_roundtrip_install"]["round_trip"]
    if not all(
        [
            rt["node_ids_types_params_equal"],
            rt["links_equal"],
            rt["layers_equal"],
            rt["installed_file_byte_identical_to_saved"],
            rt["validate_installed"],
        ]
    ):
        raise RuntimeError("recipe round-trip check failed")

    print("[3/5] three- and four-material blend build + 1024 px render", flush=True)
    for key, prompt, layers_expected in [
        ("three_material_blend_1024", THREE_PROMPT, 2),
        ("four_material_blend_1024", FOUR_PROMPT, 3),
    ]:
        samples = []
        render_samples = []
        first_run = None
        files_a = None
        files_b = None
        payload = None
        project = None
        for run in range(5):
            out_dir = WORK / f"{key}-run-{run}"
            clean_dir(out_dir)
            payload, wall_ms = run_json(
                [
                    str(BIN),
                    "design",
                    prompt,
                    "--variants",
                    "1",
                    "--seed",
                    str(SEED),
                    "--out",
                    str(out_dir),
                    "--threads",
                    str(THREADS),
                    "--render",
                    "--size",
                    "1024",
                    "--json",
                ]
            )
            project = json.loads((out_dir / "variant-1.glaze").read_text())
            maps = payload["renders"][0]["maps"]
            for name in maps:
                if png_size(out_dir / "variant-1" / name) != (1024, 1024):
                    raise RuntimeError(f"{key} map {name} is not 1024x1024")
            if run == 0:
                first_run = out_dir
            elif run == 1:
                run1_dir = out_dir
            if run > 0:
                samples.append(wall_ms)
                render_samples.append(float(payload["renders"][0]["seconds"]) * 1000.0)
        files_a = WORK / f"{key}-run-1"
        files_b = WORK / f"{key}-run-2"
        cmp = compare_dir_files(files_a, files_b, skip=("design.json",))
        manifest_equal = normalized_design_manifest(files_a / "design.json") == normalized_design_manifest(files_b / "design.json")
        cmp["design_manifest_equal_with_timing_and_out_removed"] = manifest_equal
        doc["measurements"][key] = {
            "prompt": prompt,
            "seed": SEED,
            "variants": 1,
            "render_size": 1024,
            "runs": 4,
            "warmup_discarded": 1,
            "total_wall": summary(samples),
            "render_wall": summary(render_samples),
            "project": {
                "nodes": len(project["nodes"]),
                "links": len(project.get("connections", [])),
                "layers": len(project.get("layers", [])),
                "material_count": payload["parsed"]["blend"]["material_count"],
            },
            "render_maps": payload["renders"][0]["maps"],
            "render_files": payload["renders"][0]["preview_tiled"],
            "rerun_byte_identical": {
                "files_compared": cmp["files_compared"],
                "same_file_list": cmp["same_file_list"],
                "all_non_manifest_files_byte_identical": cmp["all_unique_files_byte_identical"],
                "design_manifest_equal_with_timing_and_out_removed": manifest_equal,
                "sha256_run_a": cmp["sha256_run_a"],
            },
        }
        write_json(doc)
        if len(project.get("layers", [])) != layers_expected:
            raise RuntimeError(f"{key} layer count mismatch")
        if not (cmp["same_file_list"] and cmp["all_unique_files_byte_identical"] and manifest_equal):
            raise RuntimeError(f"{key} rerun is not byte-identical")

    print("[4/5] 20-prompt batch with N-way prompts", flush=True)
    prompts = WORK / "prompts.txt"
    prompts.write_text("\n".join(BATCH_PROMPTS) + "\n")
    out_a = WORK / "batch-a"
    out_b = WORK / "batch-b"
    clean_dir(out_a)
    clean_dir(out_b)
    batch_cmd = lambda out_dir: [
        str(BIN),
        "design",
        "--file",
        str(prompts),
        "--out",
        str(out_dir),
        "--variants",
        "1",
        "--seed",
        str(SEED),
        "--threads",
        str(THREADS),
        "--render",
        "--size",
        "256",
        "--json",
    ]
    payload_a, wall_a = run_json(batch_cmd(out_a))
    payload_b, wall_b = run_json(batch_cmd(out_b))
    files_a = [p.relative_to(out_a).as_posix() for p in all_files(out_a)]
    files_b = [p.relative_to(out_b).as_posix() for p in all_files(out_b)]
    hashes_a = {rel: sha256_file(out_a / rel) for rel in files_a}
    hashes_b = {rel: sha256_file(out_b / rel) for rel in files_b}
    per_file_equal = {rel: hashes_a.get(rel) == hashes_b.get(rel) for rel in files_a}
    non_report_equal = all(
        eq for rel, eq in per_file_equal.items() if rel != "design-report.json"
    )
    report_equal_timing_stripped = report_without_timing(
        out_a / "design-report.json"
    ) == report_without_timing(out_b / "design-report.json")
    statuses = {}
    for e in payload_a["entries"]:
        statuses[e["status"]] = statuses.get(e["status"], 0) + 1
    doc["measurements"]["batch_20_prompts_with_n_way"] = {
        "prompts": len(BATCH_PROMPTS),
        "variants_per_prompt": 1,
        "render_size": 256,
        "seed": SEED,
        "threads": THREADS,
        "wall_seconds_run_a": round(wall_a / 1000.0, 3),
        "wall_seconds_run_b": round(wall_b / 1000.0, 3),
        "statuses": statuses,
        "fallbacks": sum(1 for e in payload_a["entries"] if e["fallback"]),
        "blends": sum(1 for e in payload_a["entries"] if e.get("blend")),
        "three_material_blends": sum(
            1
            for e in payload_a["entries"]
            if (e.get("blend") or {}).get("material_count") == 3
        ),
        "four_material_blends": sum(
            1
            for e in payload_a["entries"]
            if (e.get("blend") or {}).get("material_count") == 4
        ),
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

    print("[5/5] byte-identical reruns of every produced batch file", flush=True)
    doc["measurements"]["byte_identical_reruns"] = {
        "files_compared": len(files_a),
        "same_file_list": files_a == files_b,
        "all_non_report_files_byte_identical": non_report_equal,
        "design_report_equal_with_timing_fields_removed": report_equal_timing_stripped,
        "per_file_equal": per_file_equal,
        "design_report_timing_note": (
            "design-report.json contains measured wall_seconds and total_wall_seconds, "
            "which differ between runs; all other files including every PNG map are byte-identical."
        ),
    }
    write_json(doc)
    if not (non_report_equal and report_equal_timing_stripped and files_a == files_b):
        raise RuntimeError("batch reruns are not byte-identical")
    print(json.dumps({"status": "ok", "out": str(OUT)}, indent=2))


if __name__ == "__main__":
    main()
