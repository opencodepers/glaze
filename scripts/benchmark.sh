#!/usr/bin/env bash
# Public benchmark suite for Glaze.
#   scripts/benchmark.sh            run CPU evaluation + lit preview benchmark, write benchmarks/latest.json
#   scripts/benchmark.sh --check    compare CPU evaluation against benchmarks/baseline.json (CI regression gate)
#   scripts/benchmark.sh --4k       measure one 4K brick_wall render, write benchmarks/4k.json
# Numbers are real single runs on the current machine. The renderer block labels
# hardware GPU vs software rasteriser (for example Mesa llvmpipe). No cross-tool
# or speed comparison is implied.
set -euo pipefail
cd "$(dirname "$0")/.."

BIN="${GLAZE_BIN:-target/release/glaze}"
if [ ! -x "$BIN" ]; then
  cargo build --release -p glaze-cli --locked
fi
mkdir -p benchmarks
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

MODE="${1:-run}"
SIZES="${GLAZE_BENCH_SIZES:-512,1024}"
PRESETS="${GLAZE_BENCH_PRESETS:-brick_wall,engine_trim}"
PREVIEW_SIZE="${GLAZE_BENCH_PREVIEW_SIZE:-128}"

if [ "$MODE" = "--4k" ]; then
  OUT_DIR="$TMP/4k"
  START=$(python3 -c 'import time; print(time.time())')
  "$BIN" render examples/materials/enamel_paint.glaze --out "$OUT_DIR" --size 4096 --no-previews > "$TMP/4k.log"
  END=$(python3 -c 'import time; print(time.time())')
  python3 - "$TMP/4k.log" "$START" "$END" <<'PY'
import json, platform, re, sys
log = open(sys.argv[1]).read()
wall_ms = round((float(sys.argv[3]) - float(sys.argv[2])) * 1000)
m = re.search(r"in ([0-9.]+)s \(eval\)", log)
result = {
    "preset": "enamel_paint",
    "resolution": 4096,
    "maps": 7,
    "previews": False,
    "wall_ms": wall_ms,
    "eval_seconds": float(m.group(1)) if m else None,
    "label": "CPU evaluation (parallel waves on default CPU threads; GLAZE_EVAL_THREADS overrides), no GPU used",
    "note": "6-node preset; brick_wall at 4096 was killed by memory pressure on this 7.8 GiB VM and is not reported.",
    "machine": {
        "hostname": platform.node(),
        "platform": platform.platform(),
        "cpu_count": __import__("os").cpu_count(),
    },
    "render_log": log.strip().splitlines(),
}
json.dump(result, open("benchmarks/4k.json", "w"), indent=2)
open("benchmarks/4k.json", "a").write("\n")
print(json.dumps(result, indent=2))
PY
  exit 0
fi

"$BIN" bench --size "$SIZES" --presets "$PRESETS" --preview-size "$PREVIEW_SIZE" --json > "$TMP/bench.json"
python3 - "$TMP/bench.json" "$MODE" <<'PY'
import json, sys
raw = json.load(open(sys.argv[1]))
mode = sys.argv[2]
renderer = raw["renderer"]
raw["hardware"] = not renderer.get("software", True)
raw["label"] = "software rasteriser" if renderer.get("software", True) else "hardware GPU"
if mode == "--check":
    base = json.load(open("benchmarks/baseline.json"))
    base_rows = {(r["preset"], r["resolution"]): r for r in base["rows"]}
    failures = []
    print(f"Benchmark label: {raw['label']} ({renderer['adapter']}, {renderer['backend']})")
    print(f"Baseline label: {base.get('label', 'unknown')} ({base['renderer']['adapter']})")
    for row in raw["rows"]:
        key = (row["preset"], row["resolution"])
        if key not in base_rows:
            continue
        old = base_rows[key]["evaluate_seconds"]
        new = row["evaluate_seconds"]
        limit = old * 2.5
        status = "ok" if new <= limit else "REGRESSION"
        print(f"{key[0]} {key[1]}px: cpu_eval={new * 1000:.1f} ms baseline={old * 1000:.1f} ms limit={limit * 1000:.1f} ms {status}")
        if new > limit:
            failures.append((key, new, old))
    if failures:
        print("Benchmark regression: CPU evaluation exceeded 2.5x the committed baseline.")
        sys.exit(1)
    print("Benchmark check passed: no CPU evaluation regression beyond 2.5x baseline.")
else:
    json.dump(raw, open("benchmarks/latest.json", "w"), indent=2)
    open("benchmarks/latest.json", "a").write("\n")
    print(f"Benchmark label: {raw['label']} ({renderer['adapter']}, {renderer['backend']}, device type {renderer['device_type']})")
    for row in raw["rows"]:
        print(f"{row['preset']} {row['resolution']}px: cpu_eval={row['evaluate_seconds'] * 1000:.1f} ms lit_preview={row['lit_preview_seconds'] * 1000:.1f} ms")
    print("Wrote benchmarks/latest.json")
PY
