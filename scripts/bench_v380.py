#!/usr/bin/env python3
"""v3.8.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * whole layer-stack flatten into plain nodes for every layered preset,
    with before/after map equality at 64 and 512 px;
  * free-form group definition edits through the editor (add, connect, move,
    delete) with one undo step per edit;
  * CLI `glaze layers flatten --json` wall time and byte-identical reruns;
  * CLI 512 px export hashes before and after flatten.

Writes benchmarks/v380.json. No network or API key is used.
"""
import hashlib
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
EX_BIN = ROOT / "target/release/examples/bench_v380"
OUT = ROOT / "benchmarks/v380.json"
WORK = ROOT / "target/bench-v380"
THREADS = 4
PRESETS = ["painted_metal", "engine_trim", "laminated_floor", "layered_stone_wall"]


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


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def sha256_bytes(data):
    return hashlib.sha256(data).hexdigest()


def run_env(cmd, env_extra, timeout=1800):
    env = os.environ.copy()
    env["GLAZE_THREADS"] = str(THREADS)
    env.update(env_extra)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    return proc.stdout, wall_ms


def dir_hashes(root):
    out = {}
    for p in sorted(root.rglob("*.png")):
        if p.is_file():
            out[p.name] = sha256_file(p)
    return out


def measure_cli_flatten(preset, runs=3):
    work = WORK / f"cli-{preset}"
    if work.exists():
        shutil.rmtree(work)
    work.mkdir(parents=True, exist_ok=True)
    src = ROOT / "examples/materials" / f"{preset}.glaze"
    times = []
    outputs = []
    flat_path = work / "flat.glaze"
    for _ in range(runs):
        if flat_path.exists():
            flat_path.unlink()
        out, ms = run_env(
            [
                str(BIN),
                "layers",
                "flatten",
                str(src),
                "--out",
                str(flat_path),
                "--json",
            ],
            {"GLAZE_INCREMENTAL_CACHE": "0"},
        )
        times.append(ms)
        outputs.append(out)
    identical = all(o == outputs[0] for o in outputs)
    report = json.loads(outputs[0])
    # Export 512 px maps for the live stack and the flattened file.
    live_dir = work / "live"
    flat_dir = work / "flat"
    _, live_ms = run_env(
        [str(BIN), "export", str(src), "--out", str(live_dir), "--size", "512", "--json"],
        {"GLAZE_INCREMENTAL_CACHE": "0"},
    )
    _, flat_ms = run_env(
        [str(BIN), "export", str(flat_path), "--out", str(flat_dir), "--size", "512", "--json"],
        {"GLAZE_INCREMENTAL_CACHE": "0"},
    )
    live_hashes = dir_hashes(live_dir)
    flat_hashes = dir_hashes(flat_dir)
    return {
        "preset": preset,
        "runs_ms": [round(t, 2) for t in times],
        "min_ms": round(min(times), 2),
        "median_ms": round(statistics.median(times), 2),
        "mean_ms": round(statistics.mean(times), 2),
        "reruns_byte_identical": identical,
        "json_sha256": sha256_bytes(outputs[0].encode("utf-8")),
        "report": report["report"],
        "export_512": {
            "maps": len(live_hashes),
            "live_ms": round(live_ms, 2),
            "flattened_ms": round(flat_ms, 2),
            "all_png_hashes_identical": live_hashes == flat_hashes and len(live_hashes) == 7,
            "live_hashes": live_hashes,
            "flattened_hashes": flat_hashes,
        },
    }


def main():
    if not BIN.is_file():
        raise SystemExit("build target/release/glaze first")
    if not EX_BIN.is_file():
        raise SystemExit("build target/release/examples/bench_v380 first")
    env = {"GLAZE_INCREMENTAL_CACHE": "0"}
    example_stdout, example_wall_ms = run_env([str(EX_BIN)], env)
    measured = json.loads(example_stdout)
    example_again, _ = run_env([str(EX_BIN)], env)
    measured_again = json.loads(example_again)

    def stable(section):
        a, b = measured[section], measured_again[section]
        if isinstance(a, list):
            return [
                {k: v for k, v in row.items() if not k.endswith("_ms")}
                for row in a
            ] == [
                {k: v for k, v in row.items() if not k.endswith("_ms")}
                for row in b
            ]
        return {k: v for k, v in a.items() if not k.endswith("_ms")} == {
            k: v for k, v in b.items() if not k.endswith("_ms")
        }

    cli = [measure_cli_flatten(p) for p in PRESETS]
    doc = {
        "version": "3.8.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": host_vm(),
        "benchmark_helper_wall_ms": round(example_wall_ms, 2),
        "flatten_stack": measured["flatten_stack"],
        "group_edits": measured["group_edits"],
        "cli_layers_flatten": cli,
        "byte_identical": {
            "helper_flatten_fields_identical": stable("flatten_stack"),
            "helper_group_fields_identical": stable("group_edits"),
            "cli_flatten_reruns_identical": all(c["reruns_byte_identical"] for c in cli),
            "all_preset_flatten_maps_identical_64": all(
                r["maps_identical_64"] for r in measured["flatten_stack"]
            ),
            "all_preset_flatten_maps_identical_512": all(
                r["maps_identical_512"] for r in measured["flatten_stack"]
            ),
            "all_preset_export_512_png_identical": all(
                c["export_512"]["all_png_hashes_identical"] for c in cli
            ),
        },
    }
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(doc, indent=2) + "\n")
    print(json.dumps(doc, indent=2))


if __name__ == "__main__":
    main()
