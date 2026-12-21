#!/usr/bin/env bash
# Measure the v1.6.0 3D PBR preview (llvmpipe on headless CI) and a 4096 preset export.
# Writes benchmarks/preview3d-v1.6.0.json with the machine, adapter and every run.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT" benchmarks

echo "== 3D preview: engine_trim, sphere/studio, 256 px maps, 768 px image (3 runs)" >&2
for i in 1 2 3; do
  "$BIN" preview3d examples/materials/engine_trim.glaze \
    --out "$OUT/preview3d_${i}.png" \
    --mesh sphere --env studio --size 256 --preview-size 768 --json > "$OUT/preview3d_${i}.json"
done

echo "== 4096 preset export: engine_trim, unity (1 run)" >&2
"$BIN" preset examples/materials/engine_trim.glaze \
  --preset unity --size 4096 --out "$OUT/unity_4096" --json > "$OUT/preset_4096.json"

python3 - "$OUT" > benchmarks/preview3d-v1.6.0.json <<'PY'
import json, platform, statistics, subprocess, sys, pathlib, datetime

out = pathlib.Path(sys.argv[1])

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

previews = [json.loads((out / f"preview3d_{i}.json").read_text()) for i in (1, 2, 3)]
preset = json.loads((out / "preset_4096.json").read_text())

p_totals = [p["eval_seconds"] + p["render_seconds"] for p in previews]
p_evals = [p["eval_seconds"] for p in previews]
p_renders = [p["render_seconds"] for p in previews]
preset_files = list((out / "unity_4096").glob("*"))
preset_bytes = sum(f.stat().st_size for f in preset_files if f.is_file())

data = {
    "release": "1.6.0",
    "measured_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "machine": {
        "host": platform.node(),
        "cpu_model": cpu_model,
        "logical_cpus": int(run(["nproc"]) or 0) or None,
        "platform": platform.platform(),
        "wgpu_adapter": previews[0].get("adapter"),
        "wgpu_backend": "Vulkan (llvmpipe, CPU)" if previews[0].get("software") else "Vulkan (hardware)",
        "software_rasteriser": bool(previews[0].get("software")),
        "note": "Headless GitHub Actions Ubuntu runner. wgpu previews use Mesa llvmpipe (software Vulkan, CPU) unless software is false; CPU evaluation does not use the GPU. One preset/graph; not a hardware GPU claim.",
    },
    "preview_3d": {
        "graph": "examples/materials/engine_trim.glaze",
        "mesh": "sphere",
        "environment": "studio",
        "map_resolution": 256,
        "preview_size": 768,
        "runs": 3,
        "total_seconds": [round(v, 4) for v in p_totals],
        "eval_seconds": [round(v, 4) for v in p_evals],
        "render_seconds": [round(v, 4) for v in p_renders],
        "median_total_seconds": round(statistics.median(p_totals), 4),
        "median_eval_seconds": round(statistics.median(p_evals), 4),
        "median_render_seconds": round(statistics.median(p_renders), 4),
    },
    "preset_4096": {
        "graph": "examples/materials/engine_trim.glaze",
        "preset": "unity",
        "map_resolution": 4096,
        "runs": 1,
        "eval_seconds": round(preset["eval_seconds"], 4),
        "export_seconds": round(preset["export_seconds"], 4),
        "total_seconds": round(preset["eval_seconds"] + preset["export_seconds"], 4),
        "files": len([f for f in preset_files if f.is_file()]),
        "output_bytes": preset_bytes,
        "memory_path": preset["report"].get("memory_path"),
    },
}
print(json.dumps(data, indent=2))
PY
echo "wrote benchmarks/preview3d-v1.6.0.json" >&2
cat benchmarks/preview3d-v1.6.0.json >&2
