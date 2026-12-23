#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.4.0.

Measures wall time and peak RSS (Linux ru_maxrss) on the current VM for real
texture-set bakes at 256, 512, 1024 and 2048 px (basecolor, normal, roughness,
metalness, AO as lossless PNG and 64x64 tiled half-float EXR), plus a remote
queue drain with TLS, shared secret, auth token and retry/backoff settings.
Writes benchmarks/v240.json and prints a Markdown table. Run from the
repository root:

    python3 scripts/bench_v240.py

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
BAKE_MAT = ROOT / "examples/materials/enamel_paint.glaze"
JOBS_FILE = ROOT / "examples/queue/jobs.json"
BENCH_TMP = Path("/tmp/glaze-bench-v240")

SIZES = [
    (256, "draft", 5),
    (512, "game", 5),
    (1024, "hero", 3),
    (2048, "film", 2),
]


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


def write_queue(path):
    """Copy the 4-job example queue with absolute material paths and priorities."""
    raw = json.loads(JOBS_FILE.read_text())
    out_dir = BENCH_TMP / "queue-out"
    for job, prio in zip(raw["jobs"], [5, 2, -1, 0]):
        doc = (JOBS_FILE.parent / job["document"]).resolve()
        job["document"] = str(doc)
        job["out"] = str(out_dir / job["id"])
        job["priority"] = prio
    raw["description"] = "v2.4.0 benchmark auth/TLS queue"
    path.write_text(json.dumps(raw, indent=2))


def clean_queue():
    shutil.rmtree(BENCH_TMP / "queue-out", ignore_errors=True)
    state = BENCH_TMP / "jobs.state.json"
    if state.exists():
        state.unlink()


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

    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    Q_FILE = BENCH_TMP / "jobs.json"
    write_queue(Q_FILE)

    tls_dir = BENCH_TMP / "tls"
    cert = tls_dir / "cert.pem"
    key = tls_dir / "key.pem"
    cert_out = subprocess.run(
        [str(BIN), "queue", "cert", "--out", str(tls_dir), "--host", "localhost"],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
    if cert_out.returncode != 0:
        raise RuntimeError("queue cert failed: " + cert_out.stderr.decode("utf-8", "replace"))
    assert cert.is_file() and key.is_file()

    cases = []
    for size, preset, runs in SIZES:
        out_dir = BENCH_TMP / f"bake-{size}"
        cases.append({
            "id": f"bake_{size}_{preset}",
            "kind": "bake",
            "size": size,
            "preset": preset,
            "runs": runs,
            "description": (
                f"Bake 5 maps (basecolor, normal, roughness, metalness, ao) from "
                f"enamel_paint.glaze at {size} px as lossless PNG + 64x64 tiled half-float EXR"
            ),
            "argv": [
                str(BIN), "bake", str(BAKE_MAT), "--out", str(out_dir),
                "--size", str(size), "--format", "both", "--json",
            ],
            "clean_dir": out_dir,
        })
    cases.append({
        "id": "queue_auth_token_drain_2_workers",
        "kind": "queue",
        "runs": 3,
        "description": (
            "Queue drain with 2 local socket workers, auth token, shared secret, "
            "TLS, 4 retry attempts with 25 ms base backoff, 4 jobs at 128 px"
        ),
        "argv": [
            str(BIN), "queue", "drain", str(Q_FILE), "--workers", "2",
            "--secret", "bench-secret", "--auth-token", "bench-token",
            "--tls-cert", str(cert), "--tls-key", str(key),
            "--tls-server-name", "localhost",
            "--retry-attempts", "4", "--retry-base-ms", "25",
            "--stale-timeout-ms", "5000", "--json",
        ],
        "clean_dir": None,
    })

    results = []
    for case in cases:
        runs = case["runs"]
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if case["kind"] == "queue":
                clean_queue()
            elif case["clean_dir"] is not None:
                shutil.rmtree(case["clean_dir"], ignore_errors=True)
            measured = run_measure(case["argv"])
            if measured["returncode"] != 0:
                raise RuntimeError(f"{case['id']} failed ({measured['returncode']}): {measured['stderr']}")
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        shown_argv = [str(a) for a in case["argv"]]
        entry = {
            "id": case["id"],
            "description": case["description"],
            "command": " ".join(a.replace(str(ROOT) + "/", "") for a in shown_argv),
            "runs": runs,
            "wall_ms_runs": walls,
            "median_wall_ms": round(statistics.median(walls), 3),
            "peak_rss_kb": max(rss),
            "peak_rss_mb": round(max(rss) / 1024.0, 1),
            "peak_rss_kb_runs": rss,
        }
        payload = json.loads(last["stdout"])
        if case["kind"] == "bake":
            report = payload["report"]
            out_dir = case["clean_dir"]
            disk_files = [p for p in out_dir.rglob("*") if p.is_file()] if out_dir.exists() else []
            entry.update({
                "preset": report.get("preset") or case["preset"],
                "resolution": report["resolution"],
                "files": len(report["files"]),
                "output_files_on_disk": len(disk_files),
                "total_bytes": report["total_bytes"],
                "manifest_bytes": report["manifest_bytes"],
                "output_bytes": report["output_bytes"],
                "eval_ms": report["eval_ms"],
                "encode_ms": report["encode_ms"],
                "report_total_ms": report["total_ms"],
                "exr_tiled": report["exr_tiled"],
                "exr_tile_size": report["exr_tile_size"],
                "map_bytes": {m["map"]: m["bytes"] for m in report["maps_info"]},
            })
        elif case["kind"] == "queue":
            entry.update({
                "jobs_ok": payload.get("ok"),
                "jobs_failed": payload.get("failed"),
                "workers_stopped": len(payload.get("workers", [])),
                "tiles_total": payload.get("tiles_total", 0),
                "tiles_done": payload.get("tiles_done", 0),
                "requeues": payload.get("requeues", 0),
                "drained": payload.get("drained"),
                "export_ms": payload.get("total_export_ms"),
                "output_bytes": payload.get("total_output_bytes"),
            })
        results.append(entry)

    clean_queue()
    shutil.rmtree(BENCH_TMP, ignore_errors=True)

    vm = {
        "hostname": platform.node(),
        "cpu_count": os.cpu_count() or 0,
        "cpu_model": cpu_model(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": 0,
        "hardware_gpu": False,
        "vulkan_adapter": "llvmpipe (software Vulkan, no hardware GPU)",
    }
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                vm["memory_total_kb"] = int(line.split()[1])
                break
    except OSError:
        pass

    report = {
        "benchmark": "v240",
        "version": "2.4.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "runs_per_case": {c["id"]: c["runs"] for c in cases},
        "vm": vm,
        "cases": results,
        "notes": [
            "All numbers are wall-clock times measured on this VM only; no hardware-GPU, other-machine or competitor claims are made.",
            "Peak memory is the maximum RSS (ru_maxrss) of the measured process tree for each run, reported as the highest of the runs.",
            "Bake rows evaluate the material graph on the CPU for all five maps, rasterise them at the given size, and write five lossless 8-bit PNGs plus five half-float EXR files in 64x64 tiled blocks (RLE, FAST_LOSSLESS) with a bake.json manifest.",
            "eval_ms, encode_ms and report_total_ms come from the bake report itself; median_wall_ms includes process start, graph load, evaluation, encoding and disk writes.",
            "map_bytes is the combined PNG + EXR size for each map from the bake report; total_bytes is the sum of the ten map files.",
            "The queue row uses local worker processes over loopback with TLS, a shared secret, an auth token, 4 retry attempts with a 25 ms base backoff, 16 px tiles, worker heartbeats and a 5000 ms stale-worker timeout, and stops its workers when the queue is empty.",
        ],
    }
    out_path = ROOT / "benchmarks/v240.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Command | Median wall (ms) | Runs (ms) | Peak RSS (MB) | Result |")
    print("| --- | --- | ---: | --- | ---: | --- |")
    for e in results:
        if case_kind(e):
            result = (
                f"{e.get('jobs_ok')} ok, {e.get('workers_stopped')} worker(s) stopped, "
                f"{e.get('tiles_done')}/{e.get('tiles_total')} tiles, {e.get('output_bytes')} bytes"
            )
        else:
            result = (
                f"{e.get('files')} maps/files, {e.get('total_bytes')} map bytes "
                f"(+{e.get('manifest_bytes')} manifest), eval {e.get('eval_ms'):.1f} ms, "
                f"encode {e.get('encode_ms'):.1f} ms"
            )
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


def case_kind(entry):
    return entry["id"].startswith("queue")


if __name__ == "__main__":
    main()
