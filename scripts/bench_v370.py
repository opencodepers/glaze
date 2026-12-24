#!/usr/bin/env python3
"""v3.7.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * canvas node previews on a 120-node graph, cold and warm incremental cache;
  * throttled edit path: submit call cost vs direct unthrottled evaluation;
  * levels editor input histogram and apply;
  * CLI histogram wall time at 1024 and 2048 px;
  * byte-identical reruns (histogram JSON and a rendered map set).

Writes benchmarks/v370.json. No network or API key is used.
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
EX_BIN = ROOT / "target/release/examples/bench_v370"
OUT = ROOT / "benchmarks/v370.json"
WORK = ROOT / "target/bench-v370"
THREADS = 4
HIST_PROJECT = ROOT / "examples/materials/brick_wall.glaze"
RENDER_PROJECT = ROOT / "examples/materials/painted_metal.glaze"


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


def write_json(doc):
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(doc, indent=2) + "\n")


def dir_hashes(root):
    out = {}
    for p in sorted(root.rglob("*")):
        if p.is_file():
            out[p.relative_to(root).as_posix()] = sha256_file(p)
    return out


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


def measure_hist(size, runs=3):
    cmd = [
        str(BIN),
        "histogram",
        str(HIST_PROJECT),
        "--size",
        str(size),
        "--bins",
        "32",
        "--json",
    ]
    times = []
    outputs = []
    for _ in range(runs):
        out, ms = run_env(cmd, {"GLAZE_INCREMENTAL_CACHE": "0"})
        times.append(ms)
        outputs.append(out)
    identical = all(o == outputs[0] for o in outputs)
    report = json.loads(outputs[0])
    return {
        "size": size,
        "bins": report["bins"],
        "maps": len(report["maps"]),
        "pixels_per_map": size * size,
        "runs_ms": [round(t, 2) for t in times],
        "min_ms": round(min(times), 2),
        "median_ms": round(statistics.median(times), 2),
        "mean_ms": round(statistics.mean(times), 2),
        "reruns_byte_identical": identical,
        "json_sha256": sha256_bytes(outputs[0].encode("utf-8")),
    }


def main():
    if not BIN.is_file():
        raise SystemExit("build target/release/glaze first")
    if not EX_BIN.is_file():
        raise SystemExit("build target/release/examples/bench_v370 first")

    env = {"GLAZE_INCREMENTAL_CACHE": "0"}
    example_stdout, example_wall_ms = run_env([str(EX_BIN)], env)
    measured = json.loads(example_stdout)
    # Rerun the benchmark helper to show the deterministic fields are identical.
    example_again, _ = run_env([str(EX_BIN)], env)
    measured_again = json.loads(example_again)
    deterministic_fields = [
        "project",
        "canvas_previews",
        "throttle",
        "levels_editor",
    ]
    stable = all(
        {sk: measured[k].get(sk) for sk in measured[k] if not sk.endswith("_ms")}
        == {sk: measured_again[k].get(sk) for sk in measured_again[k] if not sk.endswith("_ms")}
        for k in deterministic_fields
    )

    hist_1024 = measure_hist(1024)
    hist_2048 = measure_hist(2048)

    # Byte-identical rendered map set reruns.
    render_dirs = []
    for tag in ("a", "b"):
        d = WORK / f"render-{tag}"
        if d.exists():
            shutil.rmtree(d)
        d.mkdir(parents=True, exist_ok=True)
        run_env(
            [
                str(BIN),
                "render",
                str(RENDER_PROJECT),
                "--size",
                "128",
                "--out",
                str(d),
                "--no-previews",
            ],
            env,
        )
        render_dirs.append(d)
    hashes_a = dir_hashes(render_dirs[0])
    hashes_b = dir_hashes(render_dirs[1])
    render_identical = hashes_a == hashes_b and len(hashes_a) > 0

    doc = {
        "version": "3.7.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": host_vm(),
        "benchmark_helper_wall_ms": round(example_wall_ms, 2),
        "canvas_previews": measured["canvas_previews"],
        "preview_project": measured["project"],
        "throttle": measured["throttle"],
        "levels_editor": measured["levels_editor"],
        "histogram": {
            "1024": hist_1024,
            "2048": hist_2048,
        },
        "byte_identical": {
            "helper_deterministic_fields_identical": stable,
            "histogram_1024_reruns_identical": hist_1024["reruns_byte_identical"],
            "histogram_2048_reruns_identical": hist_2048["reruns_byte_identical"],
            "render_reruns_identical": render_identical,
            "render_files": len(hashes_a),
            "render_manifest_sha256": hashes_a.get("manifest.json"),
        },
    }
    write_json(doc)
    print(json.dumps(doc, indent=2))


if __name__ == "__main__":
    main()
