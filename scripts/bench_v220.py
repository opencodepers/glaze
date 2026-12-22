#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.2.0.

Measures wall time and peak RSS (Linux ru_maxrss) for the distributed render
queue (64 px tiles), sequential queue, resume, pack verification and a baseline
render on the current VM. Writes benchmarks/v220.json and prints a Markdown
table. Run from the repository root:

    python3 scripts/bench_v220.py

The helper mode `--measure` is used internally so every measured command runs
in its own fresh process and gets its own peak RSS value.
"""
import json
import os
import platform
import resource
import shutil
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
QUEUE_FILE = ROOT / "examples/queue/jobs.json"
OUT_DIR = ROOT / "examples/queue/out"
STATE_FILE = ROOT / "examples/queue/jobs.state.json"
STUDIO_PACK = ROOT / "examples/packs/studio"
BENCH_TMP = Path("/tmp/glaze-bench-v220")
CERT_DIR = BENCH_TMP / "cert"
SCRIPTED_MAT = ROOT / "examples/materials/v220_scripted_cells.glaze"
VOLUMETRIC_MAT = ROOT / "examples/materials/v220_volumetric.glaze"


def measure(argv):
    """Run one command and return wall ms, peak RSS KiB, exit code and output."""
    start = time.perf_counter()
    proc = subprocess.run(argv, cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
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
    result = measure(argv)
    print(json.dumps(result))


def run_measure(argv):
    proc = subprocess.run(
        [sys.executable, str(Path(__file__).resolve()), "--measure", *argv],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.decode("utf-8", "replace"))
    return json.loads(proc.stdout.decode("utf-8"))


def clean_queue_outputs():
    shutil.rmtree(OUT_DIR, ignore_errors=True)
    if STATE_FILE.exists():
        STATE_FILE.unlink()


def clean_render_outputs(name):
    shutil.rmtree(BENCH_TMP / name, ignore_errors=True)


def cpu_model():
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first")

    runs = int(os.environ.get("GLAZE_BENCH_RUNS", "3"))
    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    CERT_DIR.mkdir(parents=True, exist_ok=True)
    cert_proc = subprocess.run(
        [str(BIN), "queue", "cert", "--out", str(CERT_DIR), "--host", "localhost"],
        cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
    )
    if cert_proc.returncode != 0:
        sys.exit(f"queue cert failed: {cert_proc.stderr.decode('utf-8', 'replace')}")
    CERT_FILE = str(CERT_DIR / "cert.pem")
    KEY_FILE = str(CERT_DIR / "key.pem")
    SECRET = "bench-v220-secret"
    cases = [
        {
            "id": "queue_sequential",
            "description": "Render queue, 4 jobs at 128 px, sequential (no workers)",
            "argv": [str(BIN), "queue", "run", str(QUEUE_FILE), "--json"],
            "clean": True,
            "kind": "queue",
        },
        {
            "id": "queue_1_worker",
            "description": "Distributed render queue, 4 jobs at 128 px, 1 worker, 16 px tiles (2x2 per job)",
            "argv": [str(BIN), "queue", "run", str(QUEUE_FILE), "--workers", "1", "--json"],
            "clean": True,
            "kind": "queue",
        },
        {
            "id": "queue_2_workers",
            "description": "Distributed render queue, 4 jobs at 128 px, 2 workers, 16 px tiles (2x2 per job)",
            "argv": [str(BIN), "queue", "run", str(QUEUE_FILE), "--workers", "2", "--json"],
            "clean": True,
            "kind": "queue",
        },
        {
            "id": "queue_resume_2_workers",
            "description": "Resume after the 2-worker run: 4 ok jobs reused, no tile work",
            "argv": [str(BIN), "queue", "run", str(QUEUE_FILE), "--workers", "2", "--resume", "--json"],
            "clean": False,
            "kind": "queue",
        },
        {
            "id": "queue_tls_secret_2_workers",
            "description": "Distributed render queue with TLS and shared secret, 4 jobs at 128 px, 2 workers, 16 px tiles",
            "argv": [str(BIN), "queue", "run", str(QUEUE_FILE), "--workers", "2", "--secret", SECRET, "--tls-cert", CERT_FILE, "--tls-key", KEY_FILE, "--tls-ca", CERT_FILE, "--json"],
            "clean": True,
            "kind": "queue",
        },
        {
            "id": "packs_verify",
            "description": "Pack safety verification of examples/packs/studio",
            "argv": [str(BIN), "packs", "verify", str(STUDIO_PACK), "--json"],
            "clean": False,
            "kind": "verify",
        },
        {
            "id": "render_scripted_cells",
            "description": "Render v220_scripted_cells.glaze (pixel_script, graph_iterate, scatter_shape and new shape nodes) at 256 px, all seven maps, no lit preview",
            "argv": [str(BIN), "render", str(SCRIPTED_MAT), "--out", str(BENCH_TMP / "scripted"), "--size", "256", "--no-previews", "--device", "cpu"],
            "clean": True,
            "kind": "render",
        },
        {
            "id": "render_volumetric",
            "description": "Render v220_volumetric.glaze (volume_noise, volume_sphere, volume_fog, mesh_ao) at 256 px, all seven maps, no lit preview",
            "argv": [str(BIN), "render", str(VOLUMETRIC_MAT), "--out", str(BENCH_TMP / "volumetric"), "--size", "256", "--no-previews", "--device", "cpu"],
            "clean": True,
            "kind": "render",
        },
    ]

    results = []
    queue_two_last = None
    for case in cases:
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if case["clean"] and case["kind"] == "queue":
                clean_queue_outputs()
            if case["clean"] and case["kind"] == "render":
                clean_render_outputs("scripted" if case["id"] == "render_scripted_cells" else "volumetric")
            if case["id"] == "queue_resume_2_workers":
                # Make sure there is finished 2-worker state/output to resume.
                if queue_two_last is None:
                    clean_queue_outputs()
                    queue_two_last = run_measure([
                        str(BIN), "queue", "run", str(QUEUE_FILE), "--workers", "2", "--json"
                    ])
            measured = run_measure(case["argv"])
            if measured["returncode"] != 0:
                raise RuntimeError(
                    f"{case['id']} failed ({measured['returncode']}): {measured['stderr']}"
                )
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        if case["id"] == "queue_2_workers":
            queue_two_last = last
        shown_argv = [("<secret>" if a == SECRET else a) for a in case["argv"]]
        entry = {
            "id": case["id"],
            "description": case["description"],
            "command": " ".join(
                a.replace(str(ROOT) + "/", "") if isinstance(a, str) else str(a)
                for a in shown_argv
            ),
            "runs": runs,
            "wall_ms_runs": walls,
            "median_wall_ms": round(statistics.median(walls), 3),
            "peak_rss_kb": max(rss),
            "peak_rss_mb": round(max(rss) / 1024.0, 1),
            "peak_rss_kb_runs": rss,
        }
        try:
            payload = json.loads(last["stdout"])
        except json.JSONDecodeError:
            payload = {}
        if case["kind"] == "queue":
            entry.update({
                "jobs_ok": payload.get("ok"),
                "workers": payload.get("workers", []),
                "tiles_total": payload.get("tiles_total", 0),
                "tiles_done": payload.get("tiles_done", 0),
                "requeues": payload.get("requeues", 0),
                "export_ms": payload.get("total_export_ms"),
                "output_bytes": payload.get("total_output_bytes"),
                "resumed": payload.get("resumed", 0),
            })
        elif case["kind"] == "verify":
            entry.update({
                "valid": payload.get("valid"),
                "pack_files": payload.get("files"),
                "pack_bytes": payload.get("total_bytes"),
            })
        elif case["kind"] == "render":
            out_dir = BENCH_TMP / ("scripted" if case["id"] == "render_scripted_cells" else "volumetric")
            files = [p for p in out_dir.rglob("*") if p.is_file()] if out_dir.exists() else []
            entry.update({
                "exit_code": last.get("returncode"),
                "output_files": len(files),
                "output_bytes": sum(p.stat().st_size for p in files),
            })
        results.append(entry)

    # Leave the example folder and temporary folder clean after measuring.
    clean_queue_outputs()
    shutil.rmtree(BENCH_TMP, ignore_errors=True)

    steps = os.environ.get("RUNNER_NAME") or platform.node()
    vm = {
        "hostname": platform.node(),
        "cpu_count": os.cpu_count() or 0,
        "cpu_model": cpu_model(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": 0,
        "hardware_gpu": False,
        "vulkan_adapter": "llvmpipe (software Vulkan, no hardware GPU)",
        "runner": steps,
    }
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                vm["memory_total_kb"] = int(line.split()[1])
                break
    except OSError:
        pass

    report = {
        "benchmark": "v220",
        "version": "2.2.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "runs_per_case": runs,
        "vm": vm,
        "cases": results,
        "notes": [
            "All numbers are wall-clock times measured on this VM only; no hardware-GPU, other-machine or competitor claims are made.",
            "Peak memory is the maximum RSS (ru_maxrss) of the measured process tree for each run, reported as the highest of the runs.",
            "Distributed workers run as local child processes over a loopback TCP socket; jobs are split into 2x2 pixel tiles. The TLS+secret row uses a generated self-signed certificate and a shared secret; the secret is redacted in this report.",
            "Render rows evaluate and export all seven maps at 256 px on the CPU with no lit preview; they are separate materials and are not a speed comparison with any other tool.",
            "Each tile worker evaluates the material and returns tile pixels; the coordinator assembles the maps and writes the export.",
        ],
    }
    out_path = ROOT / "benchmarks/v220.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Command | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |")
    print("| --- | --- | ---: | --- | ---: | --- |")
    for e in results:
        if e["id"].startswith("queue"):
            result = (
                f"{e.get('jobs_ok')} ok, {len(e.get('workers', []))} worker(s), "
                f"{e.get('tiles_done')}/{e.get('tiles_total')} tiles"
            )
        elif e["id"].startswith("render"):
            result = f"{e.get('output_files')} files, {e.get('output_bytes')} bytes"
        else:
            result = f"valid={e.get('valid')}, {e.get('pack_files')} files"
        cmd = e["command"].replace(str(BIN).replace(str(ROOT) + "/", ""), "glaze")
        print(
            f"| {e['id']} | `{cmd}` | {e['median_wall_ms']:.3f} | "
            f"{', '.join(f'{w:.3f}' for w in e['wall_ms_runs'])} | {e['peak_rss_mb']:.1f} | {result} |"
        )
    print()
    print(
        f"VM `{vm['hostname']}`: {vm['cpu_count']} logical CPUs ({vm['cpu_model']}), "
        f"kernel {vm['kernel']}, no hardware GPU (llvmpipe software Vulkan)."
    )


if __name__ == "__main__":
    main()
