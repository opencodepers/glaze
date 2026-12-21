#!/usr/bin/env bash
# Measure the v1.7.0 features on a headless Linux runner: displaced 3D preview,
# animation to PNG/MP4/GIF, displaced mesh export (OBJ + glTF) and TOML batch runs.
# Writes benchmarks/v170.json with the machine, wgpu adapter and every run.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
OUT="$(mktemp -d)"
trap 'rm -rf "$OUT"' EXIT
mkdir -p "$OUT" benchmarks

echo "== Displaced 3D preview: brick_wall, plane, strength 0.08, density 64 (3 runs)" >&2
for i in 1 2 3; do
  "$BIN" preview3d examples/materials/brick_wall.glaze \
    --out "$OUT/displaced_${i}.png" --mesh plane --env studio \
    --displacement 0.08 --midlevel 0.5 --density 64 \
    --size 256 --preview-size 512 --json > "$OUT/displaced_${i}.json"
done

echo "== Reference 3D preview: engine_trim, sphere, no displacement (2 runs)" >&2
for i in 1 2; do
  "$BIN" preview3d examples/materials/engine_trim.glaze \
    --out "$OUT/reference_${i}.png" --mesh sphere --env studio \
    --size 256 --preview-size 768 --json > "$OUT/reference_${i}.json"
done

echo "== Animation: animated_ceramic, 12 PNG frames at 384 px (1 run)" >&2
"$BIN" animate examples/materials/animated_ceramic.glaze \
  --out "$OUT/anim_png" --format png --frames 12 --preview-size 384 --size 256 --json > "$OUT/anim_png.json"

if command -v ffmpeg >/dev/null 2>&1; then
  echo "== Animation: animated_ceramic, 24 frames to PNG + MP4 + GIF (1 run)" >&2
  "$BIN" animate examples/materials/animated_ceramic.glaze \
    --out "$OUT/anim_all" --format all --frames 24 --preview-size 384 --size 256 --json > "$OUT/anim_all.json"
  echo "ffmpeg=yes" > "$OUT/ffmpeg.txt"
else
  echo "ffmpeg not found; skipping MP4/GIF bench" >&2
  echo "ffmpeg=no" > "$OUT/ffmpeg.txt"
fi

echo "== Mesh export: engine_trim sphere, density 48, size 512, OBJ + glTF" >&2
python3 - "$BIN" "$OUT" <<'PY'
import subprocess, sys, time, pathlib
bin_, out = sys.argv[1], pathlib.Path(sys.argv[2])
t0 = time.monotonic()
r = subprocess.run([bin_, "mesh", "examples/materials/engine_trim.glaze", "--out", str(out / "mesh"),
                    "--format", "both", "--mesh", "sphere", "--displacement", "0.08",
                    "--midlevel", "0.5", "--density", "48", "--size", "512", "--json"],
                   check=True, capture_output=True, text=True)
(out / "mesh.json").write_text(r.stdout)
(out / "mesh_wall_seconds.txt").write_text(str(time.monotonic() - t0))
PY

echo "== Batch: 4 materials, TOML manifest, unity preset at 512, 2 workers" >&2
cat > "$OUT/jobs.toml" <<TOML
workers = 2
[[jobs]]
id = "brick_unity"
project = "$PWD/examples/materials/brick_wall.glaze"
out = "batch_out/brick_unity"
preset = "unity"
resolution = 512
channels = ["basecolor", "normal", "orm"]

[[jobs]]
id = "painted_unity"
project = "$PWD/examples/materials/painted_metal.glaze"
out = "batch_out/painted_unity"
preset = "unity"
resolution = 512
channels = ["basecolor", "normal", "orm"]

[[jobs]]
id = "engine_unity"
project = "$PWD/examples/materials/engine_trim.glaze"
out = "batch_out/engine_unity"
preset = "unity"
resolution = 512
channels = ["basecolor", "normal", "orm"]

[[jobs]]
id = "brushed_unity"
project = "$PWD/examples/materials/brushed_steel.glaze"
out = "batch_out/brushed_unity"
preset = "unity"
resolution = 512
channels = ["basecolor", "normal", "orm"]
TOML
python3 - "$BIN" "$OUT" <<'PY'
import subprocess, sys, time, pathlib
bin_, out = sys.argv[1], pathlib.Path(sys.argv[2])
t0 = time.monotonic()
r = subprocess.run([bin_, "batch", "run", str(out / "jobs.toml"),
                    "--jobs", "2", "--no-logs"],
                   check=True, capture_output=True, text=True)
(out / "batch.json").write_text((out / "batch-report.json").read_text())
(out / "batch_wall_seconds.txt").write_text(str(time.monotonic() - t0))
PY

python3 - "$OUT" > benchmarks/v170.json <<'PY'
import json, platform, statistics, subprocess, sys, pathlib, datetime, os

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

displaced = [json.loads((out / f"displaced_{i}.json").read_text()) for i in (1, 2, 3)]
reference = [json.loads((out / f"reference_{i}.json").read_text()) for i in (1, 2)]
d_total = [p["eval_seconds"] + p["render_seconds"] for p in displaced]
d_eval = [p["eval_seconds"] for p in displaced]
d_render = [p["render_seconds"] for p in displaced]
r_total = [p["eval_seconds"] + p["render_seconds"] for p in reference]

anim_png = json.loads((out / "anim_png.json").read_text())
anim_all = json.loads((out / "anim_all.json").read_text()) if (out / "anim_all.json").exists() else None
ffmpeg = (out / "ffmpeg.txt").read_text().strip() == "ffmpeg=yes"

mesh = json.loads((out / "mesh.json").read_text())
mesh_wall = float((out / "mesh_wall_seconds.txt").read_text())
mesh_dir = out / "mesh"
mesh_bytes = sum(f.stat().st_size for f in mesh_dir.iterdir() if f.is_file())

batch = json.loads((out / "batch.json").read_text())
batch_wall = float((out / "batch_wall_seconds.txt").read_text())

adapter = displaced[0].get("adapter")
software = bool(displaced[0].get("software"))

def anim_block(a):
    if not a:
        return None
    sizes = {}
    for key in ("mp4", "gif"):
        p = a.get(key)
        if p and pathlib.Path(p).exists():
            sizes[key] = pathlib.Path(p).stat().st_size
    return {
        "frames": a["frames"],
        "fps": a["fps"],
        "duration": a["duration"],
        "preview_size": a["preview_size"],
        "eval_seconds": round(a["eval_seconds"], 4),
        "render_seconds": round(a["render_seconds"], 4),
        "total_seconds": round(a["total_seconds"], 4),
        "per_frame_seconds": round(a["total_seconds"] / max(1, a["frames"]), 4),
        "output_bytes": sizes,
        "files": len(a.get("files", [])),
    }

data = {
    "release": "1.7.0",
    "measured_utc": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
    "machine": {
        "host": platform.node(),
        "cpu_model": cpu_model,
        "logical_cpus": int(run(["nproc"]) or 0) or None,
        "platform": platform.platform(),
        "wgpu_adapter": adapter,
        "wgpu_backend": "Vulkan (llvmpipe, CPU)" if software else "Vulkan (hardware)",
        "software_rasteriser": software,
        "ffmpeg_available": ffmpeg,
        "note": "Headless GitHub Actions Ubuntu runner. wgpu previews and animation frames use Mesa llvmpipe (software Vulkan, CPU) when software_rasteriser is true; CPU evaluation does not use the GPU. One graph per measurement; not a hardware GPU claim.",
    },
    "displaced_preview": {
        "graph": "examples/materials/brick_wall.glaze",
        "mesh": "plane",
        "environment": "studio",
        "displacement_strength": 0.08,
        "displacement_midlevel": 0.5,
        "mesh_density": 64,
        "map_resolution": 256,
        "preview_size": 512,
        "runs": 3,
        "total_seconds": [round(v, 4) for v in d_total],
        "eval_seconds": [round(v, 4) for v in d_eval],
        "render_seconds": [round(v, 4) for v in d_render],
        "median_total_seconds": round(statistics.median(d_total), 4),
        "median_eval_seconds": round(statistics.median(d_eval), 4),
        "median_render_seconds": round(statistics.median(d_render), 4),
    },
    "reference_preview": {
        "graph": "examples/materials/engine_trim.glaze",
        "mesh": "sphere",
        "environment": "studio",
        "displacement_strength": 0.0,
        "map_resolution": 256,
        "preview_size": 768,
        "runs": 2,
        "total_seconds": [round(v, 4) for v in r_total],
        "median_total_seconds": round(statistics.median(r_total), 4),
    },
    "animation_png_only": anim_block(anim_png),
    "animation_all_ffmpeg": anim_block(anim_all),
    "mesh_export": {
        "graph": "examples/materials/engine_trim.glaze",
        "mesh": "sphere",
        "displacement_strength": 0.08,
        "displacement_midlevel": 0.5,
        "mesh_density": 48,
        "map_resolution": 512,
        "formats": [r.get("format") for r in mesh.get("reports", [])],
        "vertices": [r.get("vertices") for r in mesh.get("reports", [])],
        "triangles": [r.get("triangles") for r in mesh.get("reports", [])],
        "wall_seconds": round(mesh_wall, 4),
        "output_bytes": mesh_bytes,
        "files": len([f for f in mesh_dir.iterdir() if f.is_file()]),
    },
    "batch": {
        "manifest": "TOML, 4 materials, unity preset, 512 px, basecolor/normal/orm",
        "workers": 2,
        "wall_seconds": round(batch_wall, 4),
        "report": {
            "total_jobs": batch.get("total_jobs", batch.get("report", {}).get("total_jobs")),
            "ok": batch.get("ok", batch.get("report", {}).get("ok")),
            "failed": batch.get("failed", batch.get("report", {}).get("failed")),
        },
        "output_bytes": sum(f.stat().st_size for f in (out / "batch_out").rglob("*") if f.is_file()),
    },
}
print(json.dumps(data, indent=2))
PY
echo "wrote benchmarks/v170.json" >&2
cat benchmarks/v170.json >&2
