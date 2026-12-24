#!/usr/bin/env python3
"""One-command benchmark harness for Glaze v2.7.0.

Measures wall time and peak RSS on the current VM for the v2.7.0 big-map paths:

  - 4096 px renders of the three heaviest built-in presets (painted_metal,
    engine_trim, laminated_floor) with the memory-aware streaming evaluator and
    the row-streamed 2x2 tiled preview,
  - brick_wall at 4096 px with the single pass (GLAZE_EVAL_STREAMING=0) and with
    the streaming/tiled path, comparing SHA-256 of every exported map and of the
    tiled preview,
  - batch farm first run and --resume run with per-job logs, including the job
    count reused from the previous report and shuffled output hashes.

Writes benchmarks/v270.json and prints a Markdown table. Run from the repository
root:

    python3 scripts/bench_v270.py

Every measured command runs in its own fresh helper process, so peak RSS comes
from that process alone (Linux ru_maxrss). All timings are CPU timings on this
VM; no hardware GPU is used or claimed.
"""
import hashlib
import json
import os
import platform
import re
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
BENCH_TMP = Path("/tmp/glaze-bench-v270")
HEAVY = ["painted_metal", "engine_trim", "laminated_floor"]
MAPS = ["basecolor.png", "height.png", "normal.png", "roughness.png", "metallic.png", "ao.png", "orm.png", "preview_tiled.png"]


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
    proc = subprocess.run(
        [*wrapped, *argv],
        cwd=ROOT,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
    )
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


def png_hashes(folder):
    out = {}
    for name in MAPS:
        p = folder / name
        out[name] = hashlib.sha256(p.read_bytes()).hexdigest() if p.is_file() else None
    return out


def parse_memory(stdout):
    m = re.search(
        r"Memory: (\S+) mode: (\d+) intermediate buffer\(s\) released, (\d+) retained of (\d+) output\(s\), final maps ([\d.]+) MiB, ([\d.]+) MiB peak process RSS",
        stdout,
    )
    if not m:
        return {}
    return {
        "memory_mode": m.group(1),
        "intermediates_released": int(m.group(2)),
        "outputs_retained": int(m.group(3)),
        "outputs_total": int(m.group(4)),
        "final_maps_mib": float(m.group(5)),
        "cli_reported_peak_rss_mb": float(m.group(6)),
    }


def eval_seconds(stdout):
    m = re.search(r"in ([\d.]+)s \(eval\)", stdout)
    return float(m.group(1)) if m else None


def batch_manifest():
    batch_dir = BENCH_TMP / "batch"
    batch_dir.mkdir(parents=True, exist_ok=True)
    jobs_src = json.loads((ROOT / "examples/batch/jobs.json").read_text())
    for job in jobs_src["jobs"]:
        job["project"] = str((ROOT / "examples/materials" / Path(job["project"]).name).resolve())
        job["out"] = str(batch_dir / "out" / job["id"])
    manifest = batch_dir / "jobs.json"
    manifest.write_text(json.dumps(jobs_src, indent=2) + "\n")
    return manifest, batch_dir


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "--measure":
        helper_measure(sys.argv[2:])
        return
    if not BIN.is_file():
        sys.exit(f"release binary not found at {BIN}; run `cargo build --release -p glaze-cli --locked` first")

    shutil.rmtree(BENCH_TMP, ignore_errors=True)
    BENCH_TMP.mkdir(parents=True, exist_ok=True)
    results = []

    def record(case_id, description, argv, runs, env_extra, extra, cleanup=None):
        walls = []
        rss = []
        last = None
        for _ in range(runs):
            if cleanup:
                cleanup()
            measured = run_measure(argv, env_extra)
            if measured["returncode"] != 0:
                raise RuntimeError(f"{case_id} failed: {measured['stderr']}")
            walls.append(measured["wall_ms"])
            rss.append(measured["peak_rss_kb"])
            last = measured
        shown = (" ".join(f"{k}={v} " for k, v in (env_extra or {}).items())) + " ".join(
            str(a).replace(str(ROOT) + "/", "") for a in argv
        )
        entry = {
            "id": case_id,
            "description": description,
            "command": shown.strip(),
            "runs": runs,
            "wall_ms_runs": walls,
            "median_wall_ms": round(statistics.median(walls), 3),
            "peak_rss_kb": max(rss),
            "peak_rss_mb": round(max(rss) / 1024.0, 1),
            "peak_rss_kb_runs": rss,
            "timing": "CPU wall time on the benchmark VM; no hardware GPU used",
        }
        entry.update(extra(last))
        results.append(entry)

    # Heaviest presets at 4096 px with streaming evaluation and tiled preview output.
    for pid in HEAVY:
        out = BENCH_TMP / f"{pid}-4096"
        src = ROOT / "examples/materials" / f"{pid}.glaze"
        argv = [str(BIN), "render", str(src), "--size", "4096", "--no-previews", "--out", str(out)]

        def extra(m, out=out):
            d = parse_memory(m["stdout"])
            d["eval_seconds"] = eval_seconds(m["stdout"])
            d["maps_sha256"] = png_hashes(out)
            return d

        record(
            f"render_{pid}_4096_tiled",
            f"Render {pid}.glaze at 4096 px with the memory-aware streaming evaluator and row-streamed 2x2 tiled preview (GLAZE_EVAL_STREAMING=1), no lit preview",
            argv,
            1,
            {"GLAZE_EVAL_STREAMING": "1"},
            extra,
            cleanup=lambda out=out: shutil.rmtree(out, ignore_errors=True),
        )

    # Single pass versus streaming/tiled at 4096 px where the single pass fits.
    for pid in ["brick_wall", "layered_stone_wall"]:
        src = ROOT / "examples/materials" / f"{pid}.glaze"
        full_dir = BENCH_TMP / f"{pid}-full"
        stream_dir = BENCH_TMP / f"{pid}-tiled"
        run_measure_dirs = {}
        for mode, env, out, case_id in [
            ("single_pass", {"GLAZE_EVAL_STREAMING": "0"}, full_dir, f"render_{pid}_4096_single_pass"),
            ("tiled", {"GLAZE_EVAL_STREAMING": "1"}, stream_dir, f"render_{pid}_4096_tiled"),
        ]:
            argv = [str(BIN), "render", str(src), "--size", "4096", "--no-previews", "--out", str(out)]

            def extra(m, out=out):
                d = parse_memory(m["stdout"])
                d["eval_seconds"] = eval_seconds(m["stdout"])
                d["maps_sha256"] = png_hashes(out)
                return d

            record(
                case_id,
                f"Render {pid}.glaze at 4096 px with the {'single-pass retained-output' if mode == 'single_pass' else 'streaming/tiled'} path (GLAZE_EVAL_STREAMING={'0' if mode == 'single_pass' else '1'}), no lit preview",
                argv,
                1,
                env,
                extra,
                cleanup=lambda out=out: shutil.rmtree(out, ignore_errors=True),
            )
            run_measure_dirs[mode] = results[-1]
        a = run_measure_dirs["single_pass"]["maps_sha256"]
        b = run_measure_dirs["tiled"]["maps_sha256"]
        equal = a == b and all(v is not None for v in a.values())
        delta_mb = run_measure_dirs["single_pass"]["peak_rss_mb"] - run_measure_dirs["tiled"]["peak_rss_mb"]
        run_measure_dirs["tiled"]["maps_equal_single_pass"] = equal
        run_measure_dirs["tiled"]["maps_compared"] = sum(1 for v in a.values() if v is not None)
        run_measure_dirs["tiled"]["maps_equal_to"] = f"render_{pid}_4096_single_pass"
        run_measure_dirs["tiled"]["peak_rss_saved_mb"] = round(delta_mb, 1)
        if not equal:
            raise RuntimeError(f"{pid}: single-pass and tiled SHA-256 differ: {a} vs {b}")
        shutil.rmtree(full_dir, ignore_errors=True)
        shutil.rmtree(stream_dir, ignore_errors=True)

    # Batch farm resume timing with per-job logs.
    manifest, batch_dir = batch_manifest()
    logs = batch_dir / "logs"
    report_path = batch_dir / "batch-report.json"

    def batch_extra(m, expect_resumed):
        report = json.loads(report_path.read_text())
        output_hashes = {}
        for job in report["jobs"]:
            out_dir = batch_dir / "out" / job["id"]
            if out_dir.is_dir():
                output_hashes[job["id"]] = {
                    p.name: hashlib.sha256(p.read_bytes()).hexdigest()
                    for p in sorted(out_dir.iterdir())
                    if p.is_file()
                }
        return {
            "jobs": report["total_jobs"],
            "ok": report["ok"],
            "resumed_jobs": sum(1 for j in report["jobs"] if j.get("resumed")),
            "expected_resumed": expect_resumed,
            "report_total_wall_ms": report["total_wall_ms"],
            "log_files": len(list(logs.glob("*.log"))) if logs.is_dir() else 0,
            "output_hashes": output_hashes,
        }

    first_argv = [str(BIN), "batch", "run", str(manifest), "--logs", str(logs)]
    record(
        "batch_first_run",
        "Run the 3-job example batch farm at 64 px with per-job logs; every job evaluates and exports and writes batch-report.json",
        first_argv,
        3,
        {},
        lambda m: batch_extra(m, 0),
        cleanup=lambda: (shutil.rmtree(batch_dir / "out", ignore_errors=True), shutil.rmtree(logs, ignore_errors=True), report_path.unlink(missing_ok=True)),
    )
    first_hashes = results[-1]["output_hashes"]
    resumed_argv = [str(BIN), "batch", "run", str(manifest), "--logs", str(logs), "--resume"]
    record(
        "batch_resume_run",
        "Run the same 3-job batch farm again with --resume and per-job logs; all 3 ok jobs are reused from the previous report and their output hashes must match",
        resumed_argv,
        3,
        {},
        lambda m: batch_extra(m, 3),
        cleanup=None,
    )
    resumed = results[-1]
    resumed["output_hashes_match_first_run"] = resumed["output_hashes"] == first_hashes
    if not resumed["output_hashes_match_first_run"]:
        raise RuntimeError("batch resume output hashes differ from the first run")

    shutil.rmtree(BENCH_TMP, ignore_errors=True)

    vm = {
        "hostname": platform.node(),
        "cpu_count": os.cpu_count() or 0,
        "cpu_model": cpu_model(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": mem_total_kb(),
        "hardware_gpu": False,
        "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
    }
    report = {
        "benchmark": "v270",
        "version": "2.7.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "binary": "target/release/glaze",
        "timing_note": "All timings are CPU wall times and peak RSS on the benchmark VM named in vm. No hardware GPU timing is measured or claimed, and no comparison to other tools is claimed.",
        "runs_per_case": {e["id"]: e["runs"] for e in results},
        "vm": vm,
        "cases": results,
        "notes": [
            "Heavy 4096 px renders use GLAZE_EVAL_STREAMING=1 (same path as auto at 4096 px): intermediates are released after their last consumer, material and layer outputs are taken rather than cloned, and preview_tiled.png is written as 2x2 tiles row by row through a streaming PNG writer.",
            "peak_rss_mb is the whole process peak RSS (Linux ru_maxrss) of one fresh CLI process, including evaluation, PNG encoding and writing every output.",
            "render_brick_wall_4096_tiled and render_layered_stone_wall_4096_tiled compare SHA-256 of all seven maps and preview_tiled.png against the single-pass render of the same preset at the same size.",
            "The three heaviest presets (41, 41 and 38 nodes with two layers) are recorded with the tiled path only; the single pass is not run for them in this harness.",
            "Batch cases use the 3-job example manifest at 64 px with per-job logs and compare every exported output file hash between the first run and the --resume run.",
        ],
    }
    out_path = ROOT / "benchmarks/v270.json"
    out_path.write_text(json.dumps(report, indent=2) + "\n")
    print(f"Wrote {out_path.relative_to(ROOT)}")
    print()
    print("| Benchmark | Wall (ms) | Peak RSS (MB) | Result |")
    print("| --- | ---: | ---: | --- |")
    for e in results:
        ident = e["id"]
        if ident.startswith("render_"):
            result = f"eval {e.get('eval_seconds')} s, {e.get('memory_mode')} mode, maps {e.get('final_maps_mib')} MiB"
            if "maps_equal_single_pass" in e:
                result += f", {e['maps_compared']} files SHA-256 equal={e['maps_equal_single_pass']}, saves {e['peak_rss_saved_mb']} MB"
        else:
            result = f"{e['jobs']} jobs, {e['ok']} ok, {e['resumed_jobs']} resumed, {e['log_files']} log file(s), report wall {e['report_total_wall_ms']} ms"
            if ident == "batch_resume_run":
                result += f", hashes equal={e['output_hashes_match_first_run']}"
        print(f"| `{ident}` | {e['median_wall_ms']:.1f} | {e['peak_rss_mb']:.1f} | {result} |")
    print()
    print(f"VM: {vm['hostname']}, {vm['cpu_model']}, {vm['cpu_count']} CPUs, kernel {vm['kernel']}, {vm['memory_total_kb'] // 1024} MiB RAM, no hardware GPU. All timings are CPU timings.")


if __name__ == "__main__":
    main()
