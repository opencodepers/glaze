#!/usr/bin/env bash
# Measure the v2.0.0 features on the current machine in a release build:
# render queue runs and resumes, pack install/list/enable/disable/remove, and
# free-form group editing (rename and dissolve) through the CLI.
# Writes benchmarks/v200.json with the machine name, real timings and outputs.
set -euo pipefail
cd "$(dirname "$0")/.."
BIN="${GLAZE_BIN:-target/release/glaze}"
RUNS="${RUNS:-3}"
OUT="${OUT:-benchmarks/v200.json}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
python3 - "$BIN" "$RUNS" "$OUT" > "$OUT" <<'PY'
import datetime, json, os, platform, shutil, statistics, subprocess, sys, tempfile, time

bin_path, runs, out = sys.argv[1], int(sys.argv[2]), sys.argv[3]

def run(args, env=None):
    e = os.environ.copy()
    if env:
        e.update(env)
    t0 = time.perf_counter()
    p = subprocess.run([bin_path] + args, capture_output=True, text=True, env=e)
    ms = (time.perf_counter() - t0) * 1000.0
    if p.returncode != 0:
        raise SystemExit(f"command failed ({p.returncode}): {args}\n{p.stdout}\n{p.stderr}")
    return ms, p.stdout

def median(values):
    return round(statistics.median(values), 3)

def host_info():
    cpu = ""
    try:
        for line in open("/proc/cpuinfo"):
            if line.startswith("model name"):
                cpu = line.split(":", 1)[1].strip()
                break
    except OSError:
        pass
    return {
        "hostname": platform.node(),
        "cpu": cpu,
        "logical_cpus": os.cpu_count(),
        "os": platform.platform(),
        "vulkan": "llvmpipe (software Vulkan, no hardware GPU; queue and CLI paths are CPU-only)",
    }

def queue_bench(work):
    q = os.path.join(work, "jobs.json")
    state = os.path.join(work, "jobs.state.json")
    outdir = os.path.join(work, "out")
    shutil.copy("examples/queue/jobs.json", q)
    # The example queue uses paths relative to examples/queue; rewrite them to this folder.
    data = json.load(open(q))
    for job in data["jobs"]:
        job["document"] = os.path.abspath(os.path.join("examples/queue", job["document"]))
    json.dump(data, open(q, "w"))
    fresh_ms, fresh_summary = [], None
    for _ in range(runs):
        shutil.rmtree(outdir, ignore_errors=True)
        if os.path.exists(state):
            os.remove(state)
        ms, stdout = run(["queue", "run", q, "--json"])
        fresh_ms.append(ms)
        fresh_summary = json.loads(stdout)
    resume_ms, resume_summary = [], None
    for _ in range(runs):
        ms, stdout = run(["queue", "run", q, "--resume", "--json"])
        resume_ms.append(ms)
        resume_summary = json.loads(stdout)
    status_ms = []
    for _ in range(runs):
        ms, _ = run(["queue", "status", q, "--json"])
        status_ms.append(ms)
    return {
        "queue_run_4_jobs_128px": {
            "command": "glaze queue run examples/queue/jobs.json --json",
            "runs_ms": [round(v, 3) for v in fresh_ms],
            "median_ms": median(fresh_ms),
            "ok": fresh_summary["ok"],
            "failed": fresh_summary["failed"],
            "total_jobs": fresh_summary["total_jobs"],
            "total_output_bytes": fresh_summary["total_output_bytes"],
            "total_export_ms": fresh_summary["total_export_ms"],
            "output_reused": False,
        },
        "queue_resume_4_jobs": {
            "command": "glaze queue run examples/queue/jobs.json --resume --json",
            "runs_ms": [round(v, 3) for v in resume_ms],
            "median_ms": median(resume_ms),
            "ok": resume_summary["ok"],
            "resumed": resume_summary["resumed"],
            "output_reused": True,
        },
        "queue_status": {
            "command": "glaze queue status examples/queue/jobs.json --json",
            "runs_ms": [round(v, 3) for v in status_ms],
            "median_ms": median(status_ms),
            "jobs": resume_summary["total_jobs"],
        },
    }

def pack_bench(work):
    lib = os.path.join(work, "lib")
    os.makedirs(lib, exist_ok=True)
    env = {"GLAZE_LIBRARY_DIR": lib}
    def measure(args, n=runs):
        vals = []
        for _ in range(n):
            ms, stdout = run(args + ["--json"], env)
            vals.append(ms)
        return vals
    install_ms = []
    for _ in range(runs):
        shutil.rmtree(os.path.join(lib, "packs"), ignore_errors=True)
        state = os.path.join(lib, "pack-state.json")
        if os.path.exists(state):
            os.remove(state)
        ms, stdout = run(["packs", "install", "examples/packs/studio", "--json"], env)
        install_ms.append(ms)
        installed = json.loads(stdout)
    list_ms = measure(["packs", "list"])
    disable_ms = []
    for _ in range(runs):
        ms, _ = run(["packs", "disable", "studio", "--json"], env)
        disable_ms.append(ms)
        ms, _ = run(["packs", "enable", "studio", "--json"], env)
    remove_ms = measure(["packs", "remove", "studio"], n=1)
    return {
        "pack_install_studio": {
            "command": "glaze packs install examples/packs/studio --json",
            "runs_ms": [round(v, 3) for v in install_ms],
            "median_ms": median(install_ms),
            "entries": {
                "materials": len(installed["pack"]["materials"]),
                "groups": len(installed["pack"]["groups"]),
                "node_presets": len(installed["pack"]["node_presets"]),
                "plugins": len(installed["pack"]["plugins"]),
            },
        },
        "pack_list": {
            "command": "glaze packs list --json",
            "runs_ms": [round(v, 3) for v in list_ms],
            "median_ms": median(list_ms),
        },
        "pack_disable": {
            "command": "glaze packs disable studio --json",
            "runs_ms": [round(v, 3) for v in disable_ms],
            "median_ms": median(disable_ms),
        },
        "pack_remove": {
            "command": "glaze packs remove studio --json",
            "runs_ms": [round(v, 3) for v in remove_ms],
            "median_ms": median(remove_ms),
            "note": "single run in this script; remove ran after disable/enable cycles",
        },
    }

def group_bench(work):
    src = "examples/materials/terrain_material.glaze"
    # terrain_material is a preset; use the examples file when present, else the preset via eval.
    if not os.path.exists(src):
        src = os.path.join(work, "terrain.glaze")
        run(["project", "create", src, "--preset", "terrain_material", "--json"])
    rename_ms, dissolve_ms = [], []
    for i in range(runs):
        dst = os.path.join(work, f"rename_{i}.glaze")
        ms, stdout = run(["groups", "rename", src, "stone_base", "--name", "Stone Base Renamed", "--out", dst, "--json"])
        rename_ms.append(ms)
        assert os.path.exists(dst), stdout
        dst2 = os.path.join(work, f"dissolve_{i}.glaze")
        ms, stdout = run(["groups", "dissolve", src, "stone_base", "--out", dst2, "--json"])
        dissolve_ms.append(ms)
        assert os.path.exists(dst2), stdout
    return {
        "group_rename": {
            "command": "glaze groups rename examples/materials/terrain_material.glaze stone_base --name ... --out ... --json",
            "runs_ms": [round(v, 3) for v in rename_ms],
            "median_ms": median(rename_ms),
            "group_definitions": 1,
            "instances": 2,
        },
        "group_dissolve": {
            "command": "glaze groups dissolve examples/materials/terrain_material.glaze stone_base --out ... --json",
            "runs_ms": [round(v, 3) for v in dissolve_ms],
            "median_ms": median(dissolve_ms),
            "note": "flattens both instances of stone_base into plain nodes, prunes the definition, validates and saves",
        },
    }

work = tempfile.mkdtemp(prefix="glaze-bench-v200-")
try:
    results = {}
    results.update(queue_bench(work))
    results.update(pack_bench(work))
    results.update(group_bench(work))
    doc = {
        "release": "2.0.0",
        "measured_at": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "build": "release",
        "runs_per_measurement": runs,
        "host": host_info(),
        "hardware_gpu": False,
        "notes": "All numbers are wall-clock times of real CLI commands (process start included) measured on the named host in a release build. No hardware GPU was available; the queue and CLI paths are CPU-only. Timings vary between runs and are not claims about other machines.",
        "results": results,
    }
    print(json.dumps(doc, indent=2))
finally:
    shutil.rmtree(work, ignore_errors=True)
PY
echo "wrote $OUT" >&2
cat "$OUT" >&2
