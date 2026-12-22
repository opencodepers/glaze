#!/usr/bin/env bash
# Measure the v1.8.0 features on a headless Linux runner: curve/path node evaluation,
# 2D exported map-set evaluation and rendering, and reusable material/graph presets
# (save + apply). CPU only; writes benchmarks/v180.json with the machine and every run.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT" benchmarks

echo "== Evaluate the curve/path example material (curve_gradient, spline_warp, shape_path, tile_sampler) at 512 px, 3 runs" >&2
for i in 1 2 3; do
  "$BIN" eval examples/materials/curve_paths.glaze --size 512 --json > "$OUT/eval_${i}.json"
done

echo "== 2D exported map set: curve_paths, 256 px, seven maps, 3 runs" >&2
for i in 1 2 3; do
  python3 - "$BIN" "$OUT" "$i" <<'PY'
import subprocess, sys, time, pathlib
bin_, out, i = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3]
target = out / f"maps_{i}"
t0 = time.monotonic()
subprocess.run([bin_, "render", "examples/materials/curve_paths.glaze", "--out", str(target),
                "--size", "256", "--bit-depth", "8", "--no-previews"],
               check=True, capture_output=True, text=True)
(out / f"maps_{i}_wall.txt").write_text(str(time.monotonic() - t0))
PY
done

echo "== Reusable presets: save material preset from curve_paths, 3 runs" >&2
mkdir -p "$OUT/reuse"
for i in 1 2 3; do
  python3 - "$BIN" "$OUT" "$i" <<'PY'
import subprocess, sys, time, pathlib, os
bin_, out, i = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3]
env = dict(os.environ, GLAZE_REUSE_DIR=str(out / "reuse"))
t0 = time.monotonic()
r = subprocess.run([bin_, "reuse", "save", "examples/materials/curve_paths.glaze", "--node", "material",
                    "--name", "Curve Paths Tile", "--description", "benchmark",
                    "--out", str(out / f"saved_{i}.glazepreset"), "--json"],
                   check=True, capture_output=True, text=True, env=env)
(out / f"save_{i}.json").write_text(r.stdout)
(out / f"save_{i}_wall.txt").write_text(str(time.monotonic() - t0))
PY
done

echo "== Reusable presets: apply material preset to enamel_paint, 3 runs" >&2
for i in 1 2 3; do
  cp examples/materials/enamel_paint.glaze "$OUT/apply_${i}.glaze"
  python3 - "$BIN" "$OUT" "$i" <<'PY'
import subprocess, sys, time, pathlib, os
bin_, out, i = sys.argv[1], pathlib.Path(sys.argv[2]), sys.argv[3]
env = dict(os.environ, GLAZE_REUSE_DIR=str(out / "reuse"))
target = out / f"apply_{i}.glaze"
t0 = time.monotonic()
r = subprocess.run([bin_, "reuse", "apply", "Curve Paths Tile", str(target), "--out", str(target), "--json"],
                   check=True, capture_output=True, text=True, env=env)
(out / f"apply_{i}.json").write_text(r.stdout)
(out / f"apply_{i}_wall.txt").write_text(str(time.monotonic() - t0))
PY
done

python3 - "$OUT" > benchmarks/v180.json <<'PY'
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

eval_runs = [json.loads((out / f"eval_{i}.json").read_text())["passes"][0]["ms"] for i in (1, 2, 3)]
map_walls = [float((out / f"maps_{i}_wall.txt").read_text()) for i in (1, 2, 3)]
map_files = sorted(f for f in (out / "maps_3").iterdir() if f.is_file())
map_bytes = sum(f.stat().st_size for f in map_files)
save_walls = [float((out / f"save_{i}_wall.txt").read_text()) for i in (1, 2, 3)]
apply_walls = [float((out / f"apply_{i}_wall.txt").read_text()) for i in (1, 2, 3)]
apply_reports = [json.loads((out / f"apply_{i}.json").read_text()) for i in (1, 2, 3)]
preset_bytes = (out / "saved_3.glazepreset").stat().st_size

data = {
    "release": "1.8.0",
    "measured_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "machine": {
        "host": platform.node(),
        "cpu_model": cpu_model,
        "logical_cpus": int(run(["nproc"]) or 0) or None,
        "platform": platform.platform(),
        "cpu_only": True,
        "note": "Headless GitHub Actions Ubuntu runner. These v1.8.0 measurements cover CPU evaluation, map-set rendering and preset file operations only; no GPU or wgpu device is used here. One graph per measurement; timings vary with runner load.",
    },
    "curve_path_eval": {
        "graph": "examples/materials/curve_paths.glaze",
        "nodes": 13,
        "resolution": 512,
        "runs": 3,
        "eval_ms": [round(v, 2) for v in eval_runs],
        "median_ms": round(statistics.median(eval_runs), 2),
        "median_seconds": round(statistics.median(eval_runs) / 1000.0, 4),
        "exercises": ["curve_gradient", "spline_warp", "shape_path", "tile_sampler"],
    },
    "map_set_2d": {
        "graph": "examples/materials/curve_paths.glaze",
        "resolution": 256,
        "maps": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"],
        "runs": 3,
        "wall_seconds": [round(v, 4) for v in map_walls],
        "median_wall_seconds": round(statistics.median(map_walls), 4),
        "files": len(map_files),
        "output_bytes": map_bytes,
        "note": "Same seven maps the editor 2D preview shows, rendered to PNG at 256 px with no lit previews.",
    },
    "preset_save": {
        "source": "examples/materials/curve_paths.glaze",
        "kind": "material",
        "runs": 3,
        "wall_seconds": [round(v, 4) for v in save_walls],
        "median_wall_seconds": round(statistics.median(save_walls), 4),
        "preset_bytes": preset_bytes,
    },
    "preset_apply": {
        "target": "examples/materials/enamel_paint.glaze",
        "kind": "material",
        "replace": True,
        "runs": 3,
        "wall_seconds": [round(v, 4) for v in apply_walls],
        "median_wall_seconds": round(statistics.median(apply_walls), 4),
        "inserted_nodes": apply_reports[-1]["report"]["inserted_nodes"],
        "inserted_connections": apply_reports[-1]["report"]["inserted_connections"],
    },
}
print(json.dumps(data, indent=2))
PY
echo "wrote benchmarks/v180.json" >&2
cat benchmarks/v180.json >&2
