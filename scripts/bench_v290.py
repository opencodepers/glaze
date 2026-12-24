#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.9.0.

Measures wall time, peak RSS, spill bytes written, peak spill size and output
SHA-256 on the current CPU-only VM for the v2.9.0 paths:

  - batch farm job at 4096 px (painted_metal, seven maps, generic PNG8) with
    per-job logs and memory report in batch-report.json.
  - render queue at 4096 px (painted_metal, basecolor, generic PNG8) through the
    queue CLI with --queue-log-dir and the streamed coordinator path.
  - export at 2048 px (painted_metal, basecolor, generic PNG8) through the
    streamed export path with --spill-dir.
  - queue log writing on the four-job example queue at 128 px (3 runs).

Every measured command runs in its own fresh helper process, so peak RSS comes
from that process alone (Linux ru_maxrss). All timings are CPU timings on this
VM; no hardware GPU is used or claimed. Writes benchmarks/v290.json.
"""
import hashlib
import json
import os
import platform
import resource
import shutil
import socket
import statistics
import subprocess
import sys
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
BENCH_TMP = Path("/tmp/glaze-bench-v290")
MAPS = ["basecolor.png", "height.png", "normal.png", "roughness.png",
        "metallic.png", "ao.png", "orm.png"]
GOLDEN = {
    "basecolor.png": "51ec47478bf104b5bbd8c11b8f1a70954c101d46bbad938470ef53a27bdcd864",
    "height.png": "dd08a1f7e3abe5cdc32a7651eabe98225f2d6f3cbd4282b2fcfbf627f151e0bc",
    "normal.png": "5e33b7f1ea42de4bd6afa1f1997a68a24ec20f9a43bc6c27f31a334104eefb53",
    "roughness.png": "d08c281fa6e4bc60b439fe8624650415fc98ba430018975a68f2b64d52695d19",
    "metallic.png": "4d5a91dcc49c64b1529d574e1642a273a223a70be852c762cbc0b6243bbffa1d",
    "ao.png": "a549257907fdf0fcd200741d22c17253870ee6963ffd35a503ebfcc1be3cb051",
    "orm.png": "24282ceeae9a628c687833aa86d339d861c7437cb75d169bf943cabb39bcf114",
}


def measure(argv, env_extra=None):
    env = os.environ.copy()
    env.update(env_extra or {})
    start = time.perf_counter()
    proc = subprocess.run(argv, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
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
    env = {}
    args = argv
    if argv and argv[0] == "--env":
        for kv in argv[1].split(","):
            k, v = kv.split("=", 1)
            env[k] = v
        args = argv[2:]
    print(json.dumps(measure(args, env)))


def run_measure(argv, env_extra=None):
    wrapped = [sys.executable, str(Path(__file__).resolve()), "--measure"]
    if env_extra:
        wrapped += ["--env", ",".join(f"{k}={v}" for k, v in env_extra.items())]
    proc = subprocess.run([*wrapped, *argv], cwd=ROOT, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if proc.returncode != 0:
        raise RuntimeError(proc.stderr.decode("utf-8", "replace"))
    return json.loads(proc.stdout.decode("utf-8"))


def cpu_model():
    try:
        for line in Path("/proc/cpuinfo").read_text().splitlines():
            if line.lower().startswith("model name"):
                return line.split(":", 1)[1].strip()
    except OSError:
        pass
    return platform.processor() or "unknown"


def mem_total_kb():
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                return int(line.split()[1])
    except OSError:
        pass
    return 0


def sha256_file(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def base_entry(case_id, category, description, command, runs, walls, rss):
    return {
        "id": case_id,
        "category": category,
        "description": description,
        "command": command,
        "runs": runs,
        "wall_ms_runs": walls,
        "median_wall_ms": round(statistics.median(walls), 3),
        "peak_rss_kb": max(rss),
        "peak_rss_mb": round(max(rss) / 1024.0, 1),
        "peak_rss_kb_runs": rss,
        "timing": "CPU wall time on the benchmark VM; no hardware GPU used",
    }


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first")
    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    cases = []

    # 1. Batch farm job at 4096 px: all seven maps + logs + memory report.
    batch_dir = BENCH_TMP / "batch-4096"
    batch_dir.mkdir(parents=True, exist_ok=True)
    batch_out = batch_dir / "out"
    batch_logs = batch_dir / "logs"
    batch_jobs = batch_dir / "jobs.json"
    batch_jobs.write_text(json.dumps({
        "jobs": [{
            "id": "painted_4096",
            "project": str(ROOT / "examples/materials/painted_metal.glaze"),
            "out": str(batch_out),
            "target": "generic",
            "format": "png8",
            "size": 4096,
            "maps": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"],
        }]
    }, indent=2))
    batch_argv = [str(BIN), "batch", "run", str(batch_jobs), "--logs", str(batch_logs)]
    m = run_measure(batch_argv)
    if m["returncode"] != 0:
        raise RuntimeError(f"batch 4096 failed: {m['stderr']}")
    report = json.loads((batch_dir / "batch-report.json").read_text())
    job = report["jobs"][0]
    memory = job.get("memory") or {}
    hashes = {n: sha256_file(batch_out / n) if (batch_out / n).is_file() else None for n in MAPS}
    log_file = Path(job.get("log") or "")
    cases.append({
        **base_entry(
            "batch_painted_metal_4096_streamed",
            "batch",
            "Batch farm job: painted_metal.glaze at 4096 px, seven generic PNG8 maps, one job, per-job log and per-job MemoryReport in batch-report.json",
            "glaze batch run jobs.json --logs <dir>",
            1, [m["wall_ms"]], [m["peak_rss_kb"]],
        ),
        "job_status": job["status"],
        "job_wall_ms": job["wall_ms"],
        "job_export_ms": job["export_ms"],
        "maps_sha256": hashes,
        "maps_equal_v280_golden": all(hashes[n] == GOLDEN[n] for n in MAPS),
        "memory_mode": memory.get("mode"),
        "final_maps_streamed": memory.get("streamed_maps"),
        "intermediates_released": memory.get("intermediates_released"),
        "outputs_retained": memory.get("outputs_retained"),
        "outputs_total": memory.get("outputs_total"),
        "cli_reported_peak_rss_kb": memory.get("peak_rss_kb"),
        "spill_bytes_written": memory.get("spill_bytes_written"),
        "peak_spill_bytes": memory.get("peak_spill_bytes"),
        "spill_bytes_written_mb": round((memory.get("spill_bytes_written") or 0) / (1024 * 1024), 1),
        "peak_spill_mb": round((memory.get("peak_spill_bytes") or 0) / (1024 * 1024), 1),
        "log_written": bool(job.get("log")) and log_file.is_file(),
        "output_bytes": job.get("output_bytes"),
    })
    if not cases[-1]["maps_equal_v280_golden"]:
        raise RuntimeError("batch 4096 output does not match the pinned v2.8.0 SHA-256 values")
    if not cases[-1]["log_written"]:
        raise RuntimeError("batch 4096 job log was not written")

    # 2. Queue CLI at 4096 px through the streamed coordinator path with logs.
    queue_dir = BENCH_TMP / "queue-4096"
    queue_dir.mkdir(parents=True, exist_ok=True)
    queue_file = queue_dir / "queue.json"
    queue_out = queue_dir / "out"
    queue_logs = queue_dir / "logs"
    queue_file.write_text(json.dumps({
        "format": "glaze-queue",
        "version": 1,
        "jobs": [{
            "id": "painted_queue_4096",
            "document": str(ROOT / "examples/materials/painted_metal.glaze"),
            "out": str(queue_out),
            "target": "generic",
            "format": "png8",
            "size": 4096,
            "maps": ["basecolor"],
        }]
    }, indent=2))
    queue_argv = [str(BIN), "queue", "run", str(queue_file), "--queue-log-dir", str(queue_logs), "--json"]
    m = run_measure(queue_argv)
    if m["returncode"] != 0:
        raise RuntimeError(f"queue 4096 failed: {m['stderr']}")
    summary = json.loads(m["stdout"])
    rec = summary["jobs"][0]
    qmem = rec.get("memory") or {}
    qlog = Path(rec.get("log") or "")
    cases.append({
        **base_entry(
            "queue_painted_metal_4096_streamed",
            "queue",
            "Queue CLI job: painted_metal.glaze at 4096 px, basecolor generic PNG8, streamed coordinator path with --queue-log-dir, per-job log and MemoryReport in the queue report",
            "glaze queue run queue.json --queue-log-dir <dir> --json",
            1, [m["wall_ms"]], [m["peak_rss_kb"]],
        ),
        "ok": summary.get("ok"),
        "job_status": rec["status"],
        "job_wall_ms": rec["wall_ms"],
        "job_export_ms": rec["export_ms"],
        "basecolor_sha256": sha256_file(queue_out / "basecolor.png"),
        "basecolor_equal_v280_golden": sha256_file(queue_out / "basecolor.png") == GOLDEN["basecolor.png"],
        "memory_mode": qmem.get("mode"),
        "final_maps_streamed": qmem.get("streamed_maps"),
        "cli_reported_peak_rss_kb": qmem.get("peak_rss_kb"),
        "spill_bytes_written": qmem.get("spill_bytes_written"),
        "peak_spill_bytes": qmem.get("peak_spill_bytes"),
        "spill_bytes_written_mb": round((qmem.get("spill_bytes_written") or 0) / (1024 * 1024), 1),
        "peak_spill_mb": round((qmem.get("peak_spill_bytes") or 0) / (1024 * 1024), 1),
        "log_written": bool(rec.get("log")) and qlog.is_file(),
        "output_bytes": rec.get("output_bytes"),
    })
    if not cases[-1]["basecolor_equal_v280_golden"] or not cases[-1]["log_written"]:
        raise RuntimeError("queue 4096 output or log check failed")

    # 3. Streamed export CLI at 2048 px with a custom spill directory.
    export_dir = BENCH_TMP / "export-2048"
    export_out = export_dir / "out"
    export_spill = export_dir / "spill"
    export_argv = [
        str(BIN), "export", str(ROOT / "examples/materials/painted_metal.glaze"),
        "--target", "generic", "--format", "png8", "--size", "2048",
        "--maps", "basecolor", "--out", str(export_out),
        "--spill-dir", str(export_spill), "--json",
    ]
    m = run_measure(export_argv)
    if m["returncode"] != 0:
        raise RuntimeError(f"export 2048 failed: {m['stderr']}")
    exp = json.loads(m["stdout"])
    emem = exp.get("memory") or {}
    exp_leftovers = [p.name for p in export_spill.iterdir()] if export_spill.is_dir() else []
    cases.append({
        **base_entry(
            "export_painted_metal_2048_streamed",
            "export",
            "glaze export: painted_metal.glaze at 2048 px, basecolor generic PNG8, custom --spill-dir, streamed evaluation and row-streamed export",
            "glaze export painted_metal.glaze --target generic --format png8 --size 2048 --maps basecolor --out <dir> --spill-dir <dir> --json",
            1, [m["wall_ms"]], [m["peak_rss_kb"]],
        ),
        "eval_seconds": exp.get("eval_seconds"),
        "export_seconds": exp.get("export_seconds"),
        "basecolor_sha256": sha256_file(export_out / "basecolor.png"),
        "memory_mode": emem.get("mode"),
        "final_maps_streamed": emem.get("streamed_maps"),
        "spill_bytes_written": emem.get("spill_bytes_written"),
        "peak_spill_bytes": emem.get("peak_spill_bytes"),
        "spill_bytes_written_mb": round((emem.get("spill_bytes_written") or 0) / (1024 * 1024), 1),
        "peak_spill_mb": round((emem.get("peak_spill_bytes") or 0) / (1024 * 1024), 1),
        "spill_dir_created": export_spill.is_dir(),
        "spill_leftovers_after_export": exp_leftovers,
    })
    if exp_leftovers:
        raise RuntimeError(f"export left spill files behind: {exp_leftovers}")

    # 4. Queue logs on the example queue at 128 px (3 runs).
    walls, rss, log_counts, run_ms = [], [], [], []
    for i in range(3):
        qdir = BENCH_TMP / f"queue-128-{i}"
        logs = qdir / "logs"
        state = qdir / "state.json"
        argv = [
            str(BIN), "queue", "run", str(ROOT / "examples/queue/jobs.json"),
            "--state", str(state), "--queue-log-dir", str(logs), "--json",
        ]
        m = run_measure(argv)
        if m["returncode"] != 0:
            raise RuntimeError(f"queue 128 run {i + 1} failed: {m['stderr']}")
        s = json.loads(m["stdout"])
        walls.append(m["wall_ms"])
        rss.append(m["peak_rss_kb"])
        jobs = s["jobs"]
        log_counts.append(sum(1 for j in jobs if j.get("log") and Path(j["log"]).is_file()))
        run_ms.append(s["total_wall_ms"])
    if any(c != 4 for c in log_counts):
        raise RuntimeError(f"queue 128 log count mismatch: {log_counts}")
    cases.append({
        **base_entry(
            "queue_example_128_logs",
            "queue_logs",
            "glaze queue run on examples/queue/jobs.json at 128 px with --queue-log-dir and a separate state file; four jobs, four real job log files",
            "glaze queue run examples/queue/jobs.json --state <state.json> --queue-log-dir <dir> --json",
            3, walls, rss,
        ),
        "job_count": 4,
        "log_files_written_per_run": log_counts,
        "queue_reported_total_wall_ms_runs": run_ms,
        "log_file_count_each_run": 4,
    })

    report = {
        "benchmark": "v290",
        "version": "2.9.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "timing_note": "All timings are CPU wall times and peak RSS on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "runs_per_case": {c["id"]: c["runs"] for c in cases},
        "vm": {
            "hostname": socket.gethostname(),
            "cpu_count": os.cpu_count(),
            "cpu_model": cpu_model(),
            "kernel": platform.release(),
            "machine": platform.machine(),
            "memory_total_kb": mem_total_kb(),
            "hardware_gpu": False,
            "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
        },
        "cases": cases,
    }
    out_path = ROOT / "benchmarks/v290.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")

    print("## v2.9.0 streamed batch, queue and export (CPU only)\n")
    print("| Case | Runs | Median wall ms | Peak RSS MB | Spill written MB | Peak spill MB | Streamed maps | SHA-256 pinned |")
    print("| --- | ---: | ---: | ---: | ---: | ---: | --- | --- |")
    for c in cases:
        pinned = c.get("maps_equal_v280_golden", c.get("basecolor_equal_v280_golden", "-"))
        print(
            f"| `{c['id']}` | {c['runs']} | {c['median_wall_ms']:.1f} | {c['peak_rss_mb']:.1f} | "
            f"{c.get('spill_bytes_written_mb', '-')} | {c.get('peak_spill_mb', '-')} | "
            f"{c.get('final_maps_streamed', '-')} | {pinned} |"
        )
    print(f"\nWrote {out_path.relative_to(ROOT)} on {report['vm']['hostname']}.")


if __name__ == "__main__":
    main()
