#!/usr/bin/env bash
# Measure the v1.9.0 optional GPU compute path against the CPU path on the same
# machine: `glaze eval <graph> --size N --device cpu|gpu --json` for several
# presets at 1024 and 2048 px, 2 runs each. Writes benchmarks/v190.json with the
# machine, the wgpu adapter actually used and every run.
#
# Run with a Vulkan/other wgpu ICD available for the GPU rows. Without one the
# `--device gpu` rows fall back to the CPU and the JSON records the reason.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT" benchmarks

GRAPHS=(enamel_paint marble velvet animated_ceramic)
SIZES=(1024 2048)
RUNS=2

for g in "${GRAPHS[@]}"; do
  for sz in "${SIZES[@]}"; do
    for dev in cpu gpu; do
      echo "== $g @ ${sz}px device=$dev, ${RUNS} runs" >&2
      for i in $(seq 1 "$RUNS"); do
        "$BIN" eval "examples/materials/${g}.glaze" --size "$sz" --device "$dev" --json \
          > "$OUT/${g}_${sz}_${dev}_${i}.json"
      done
    done
  done
done

python3 - "$OUT" "$RUNS" > benchmarks/v190.json <<'PY'
import datetime, json, platform, pathlib, statistics, subprocess, sys

out = pathlib.Path(sys.argv[1])
runs = int(sys.argv[2])
graphs = ["enamel_paint", "marble", "velvet", "animated_ceramic"]
sizes = [1024, 2048]
devices = ["cpu", "gpu"]

def run(cmd):
    try:
        return subprocess.check_output(cmd, text=True, stderr=subprocess.DEVNULL).strip()
    except Exception:
        return ""

cpu_model = ""
try:
    for line in pathlib.Path("/proc/cpuinfo").read_text().splitlines():
        if line.lower().startswith("model name"):
            cpu_model = line.split(":", 1)[1].strip()
            break
except Exception:
    cpu_model = platform.processor()

adapter = None
results = {}
for g in graphs:
    per_size = {}
    for sz in sizes:
        per_dev = {}
        for dev in devices:
            docs = [json.loads((out / f"{g}_{sz}_{dev}_{i}.json").read_text()) for i in range(1, runs + 1)]
            ms = [d["passes"][0]["ms"] for d in docs]
            backend = docs[-1]["device"]
            if dev == "gpu" and backend.get("used") == "gpu":
                adapter = {
                    "adapter": backend.get("adapter"),
                    "backend": backend.get("backend"),
                    "device_type": backend.get("device_type"),
                    "driver": backend.get("driver"),
                    "driver_info": backend.get("driver_info"),
                    "software": backend.get("software"),
                }
            per_dev[dev] = {
                "runs_ms": [round(v, 2) for v in ms],
                "median_ms": round(statistics.median(ms), 2),
                "median_seconds": round(statistics.median(ms) / 1000.0, 4),
                "used": backend.get("used"),
                "requested": backend.get("requested"),
                "adapter": backend.get("adapter") if backend.get("used") == "gpu" else None,
                "software": backend.get("software") if backend.get("used") == "gpu" else False,
                "fallback_reason": backend.get("fallback_reason"),
            }
        cpu_ms = per_dev["cpu"]["median_ms"]
        gpu_ms = per_dev["gpu"]["median_ms"]
        if per_dev["gpu"]["used"] == "gpu" and gpu_ms > 0:
            per_dev["gpu_over_cpu_ratio"] = round(gpu_ms / cpu_ms, 3)
        per_size[str(sz)] = per_dev
    results[g] = {"graph": f"examples/materials/{g}.glaze", "sizes": per_size}

software = bool(adapter and adapter.get("software"))
if adapter is None:
    note = (
        "No wgpu GPU adapter ran in this environment; every --device gpu row fell back to the CPU "
        "path and records its fallback_reason."
    )
elif software:
    note = (
        "The only wgpu adapter available on this machine is a software rasteriser (see adapter.software); "
        "the GPU rows ran on that software Vulkan adapter, not on GPU hardware. Numbers compare the CPU "
        "path against the software GPU path on the same host."
    )
else:
    note = (
        "The GPU rows ran on the hardware wgpu adapter named in adapter on the same host as the CPU rows."
    )

data = {
    "release": "1.9.0",
    "measured_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "machine": {
        "host": platform.node(),
        "cpu_model": cpu_model,
        "logical_cpus": int(run(["nproc"]) or 0) or None,
        "platform": platform.platform(),
        "cpu_only": software or adapter is None,
        "note": note,
    },
    "adapter": adapter,
    "method": {
        "command": "glaze eval <graph> --size N --device cpu|gpu --json",
        "runs_per_cell": runs,
        "metric": "passes[0].ms from the CLI (wall clock of evaluate_project including GPU setup and read-back wall clock, excluding process start)",
        "sizes": sizes,
        "presets": graphs,
        "gpu_path_limit_px": 2048,
        "tolerance": {
            "float_max_abs": 1e-5,
            "u8_max_abs": "1/255",
            "test": "crates/glaze-render/tests/v190_compute.rs",
        },
    },
    "results": results,
}
print(json.dumps(data, indent=2))
PY
echo "wrote benchmarks/v190.json" >&2
cat benchmarks/v190.json >&2
