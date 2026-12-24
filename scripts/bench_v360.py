#!/usr/bin/env python3
"""v3.6.0 benchmark harness (CPU only, no hardware GPU claim).

Measures on the host VM named in the output:
  * graph tidy on the largest shipped example project (painted_metal, 41 nodes);
  * unused-node scan on that project and on a 60-node selection fixture;
  * collapse round trip on a 60-node selection (collapse then expand);
  * byte-identical reruns of a rendered project whose curve was edited.

Writes benchmarks/v360.json incrementally. No network or API key is used.
"""
import hashlib
import json
import os
import platform
import shutil
import subprocess
import time
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
BIN = ROOT / "target/release/glaze"
OUT = ROOT / "benchmarks/v360.json"
WORK = ROOT / "target/bench-v360"
THREADS = 4
LARGEST = ROOT / "examples/materials/painted_metal.glaze"
CURVE_EXAMPLE = ROOT / "examples/nodes/curve_gradient.glaze"
EDITED_CURVE = "0,0;0.25,0.08;0.75,0.92;1,1"


def host_vm():
    def cmd(args):
        try:
            return subprocess.check_output(args, text=True).strip()
        except Exception:
            return ""

    lscpu = cmd(["lscpu"])
    model = ""
    cpus = ""
    for line in lscpu.splitlines():
        if line.startswith("Model name:"):
            model = line.split(":", 1)[1].strip()
        if line.startswith("CPU(s):"):
            cpus = line.split(":", 1)[1].strip()
    mem_kb = None
    try:
        for line in Path("/proc/meminfo").read_text().splitlines():
            if line.startswith("MemTotal:"):
                mem_kb = int(line.split()[1])
                break
    except Exception:
        pass
    return {
        "hostname": "nei3k2ikg0" if platform.node() == "nei3k2ikg0" else platform.node(),
        "vm": "nei3k2ikg0",
        "cpu_model": model,
        "cpu_count": int(cpus) if cpus.isdigit() else os.cpu_count(),
        "kernel": platform.release(),
        "machine": platform.machine(),
        "memory_total_kb": mem_kb,
        "hardware_gpu": False,
        "vulkan_adapter": "none used (all timings are CPU timings on this VM)",
        "threads": THREADS,
    }


def sha256_file(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def write_json(doc):
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(json.dumps(doc, indent=2) + "\n")


def clean_dir(path):
    if path.exists():
        shutil.rmtree(path)
    path.mkdir(parents=True, exist_ok=True)


def run_text(cmd, timeout=900):
    env = os.environ.copy()
    env["GLAZE_INCREMENTAL_CACHE"] = "0"
    env["GLAZE_THREADS"] = str(THREADS)
    started = time.monotonic()
    proc = subprocess.run(cmd, cwd=ROOT, env=env, text=True, capture_output=True, timeout=timeout)
    wall_ms = (time.monotonic() - started) * 1000.0
    if proc.returncode != 0:
        raise RuntimeError(
            f"command failed ({proc.returncode}): {' '.join(map(str, cmd))}\n{proc.stderr}\n{proc.stdout}"
        )
    return proc.stdout, wall_ms


def run_json(cmd, timeout=900):
    out, wall_ms = run_text(cmd, timeout)
    return json.loads(out), wall_ms


def dir_hashes(root):
    out = {}
    for p in sorted(root.rglob("*")):
        if p.is_file():
            out[p.relative_to(root).as_posix()] = sha256_file(p)
    return out


def compare_dirs(a, b):
    ha = dir_hashes(a)
    hb = dir_hashes(b)
    keys = sorted(set(ha) | set(hb))
    per_file = {k: ha.get(k) == hb.get(k) for k in keys}
    return {
        "files_compared": len(keys),
        "same_file_list": sorted(ha) == sorted(hb),
        "all_byte_identical": all(per_file.values()) and bool(keys),
        "per_file_equal": per_file,
        "sha256_run_a": ha,
    }


def make_sixty_node_project():
    """rusted_metal plus unused uniform nodes so selecting every node except the
    output/terminal nodes gives exactly 60 selected nodes."""
    # rusted_metal has no layer stack, so every non-terminal node can be grouped.
    data = json.loads((ROOT / "examples/materials/rusted_metal.glaze").read_text())
    data.pop("layers", None)
    template = next(n for n in data["nodes"] if n["type"] == "value_noise")
    output_types = {"material", "baked_material", "channel", "map_splitter"}
    existing = len(data["nodes"])
    groupable = existing - sum(1 for n in data["nodes"] if n["type"] in output_types)
    for i in range(60 - groupable):
        node = json.loads(json.dumps(template))
        node["id"] = f"bench_extra_{i:02d}"
        node["position"] = [40.0 + (i % 8) * 260.0, 1400.0 + (i // 8) * 130.0]
        data["nodes"].append(node)
    selected = [n["id"] for n in data["nodes"] if n["type"] not in output_types]
    assert len(selected) == 60, len(selected)
    path = WORK / "sixty-node.glaze"
    path.write_text(json.dumps(data, indent=2) + "\n")
    return path, selected


def main():
    clean_dir(WORK)
    doc = {
        "version": "3.6.0",
        "generated_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "host": host_vm(),
        "measurements": {},
        "all_checks_passed": False,
    }
    write_json(doc)

    print("[1/4] graph tidy on largest shipped example", flush=True)
    fresh = WORK / "tidy-input.glaze"
    shutil.copy(CURVE_EXAMPLE.parent / "../materials/painted_metal.glaze", fresh)
    runs = []
    for _ in range(3):
        shutil.copy(LARGEST, fresh)
        rep, wall = run_json(
            [str(BIN), "graph", "tidy", str(fresh), "--in-place", "--json", "--threads", str(THREADS)]
        )
        runs.append({"wall_ms": round(wall, 1), "report": rep})
    tidy_bytes = fresh.read_bytes()
    second_rep, second_wall = run_json(
        [str(BIN), "graph", "tidy", str(fresh), "--in-place", "--json", "--threads", str(THREADS)]
    )
    # Determinism: a second fresh file tidied independently is byte-identical.
    other = WORK / "tidy-input-b.glaze"
    shutil.copy(LARGEST, other)
    run_json([str(BIN), "graph", "tidy", str(other), "--in-place", "--json", "--threads", str(THREADS)])
    tidy_ok = (
        all(r["report"]["positions"] == runs[0]["report"]["positions"] for r in runs)
        and second_rep["moved"] == 0
        and tidy_bytes == other.read_bytes()
    )
    walls = sorted(r["wall_ms"] for r in runs)
    doc["measurements"]["graph_tidy"] = {
        "project": LARGEST.relative_to(ROOT).as_posix(),
        "project_nodes": runs[0]["report"]["nodes"],
        "layers": runs[0]["report"]["layers"],
        "moved": runs[0]["report"]["moved"],
        "canvas_width": runs[0]["report"]["width"],
        "canvas_height": runs[0]["report"]["height"],
        "wall_ms_runs": [r["wall_ms"] for r in runs],
        "wall_ms_median": walls[1],
        "second_tidy_moved": second_rep["moved"],
        "second_tidy_wall_ms": round(second_wall, 1),
        "fresh_file_output_byte_identical": tidy_bytes == other.read_bytes(),
        "all_checks_passed": tidy_ok,
    }
    write_json(doc)

    print("[2/4] unused-node scan", flush=True)
    unused_runs = []
    for _ in range(3):
        rep, wall = run_json(
            [str(BIN), "graph", "unused", str(LARGEST), "--json", "--threads", str(THREADS)]
        )
        unused_runs.append({"wall_ms": round(wall, 1), "count": rep["count"]})
    sixty, selected = make_sixty_node_project()
    sixty_rep, sixty_wall = run_json(
        [str(BIN), "graph", "unused", str(sixty), "--json", "--threads", str(THREADS)]
    )
    uwalls = sorted(r["wall_ms"] for r in unused_runs)
    doc["measurements"]["unused_scan"] = {
        "project": LARGEST.relative_to(ROOT).as_posix(),
        "unused_count": unused_runs[0]["count"],
        "wall_ms_runs": [r["wall_ms"] for r in unused_runs],
        "wall_ms_median": uwalls[1],
        "sixty_node_project_unused_count": sixty_rep["count"],
        "sixty_node_wall_ms": round(sixty_wall, 1),
        "all_checks_passed": len({r["count"] for r in unused_runs}) == 1,
    }
    write_json(doc)

    print("[3/4] collapse round trip on a 60-node selection", flush=True)
    ids = ",".join(selected)
    collapse_runs = []
    expanded_doc = None
    for run in range(2):
        proj = WORK / f"collapse-{run}.glaze"
        shutil.copy(sixty, proj)
        rep, wall = run_json(
            [
                str(BIN), "graph", "collapse", str(proj),
                "--nodes", ids, "--name", "Bench 60", "--json", "--threads", str(THREADS),
            ]
        )
        expanded_path = WORK / f"expanded-{run}.glaze"
        _, expand_wall = run_text(
            [str(BIN), "groups", "expand", str(proj), "--out", str(expanded_path), "--threads", str(THREADS)]
        )
        expanded = json.loads(expanded_path.read_text())
        before = json.loads(sixty.read_text())
        node_ids_equal = sorted(n["id"] for n in expanded["nodes"]) == sorted(n["id"] for n in before["nodes"])
        links = lambda d: sorted(
            (c["from"], c.get("from_port"), c["to"], c.get("to_port"))
            if "from" in c
            else (c["from_node"], c["from_port"], c["to_node"], c["to_port"])
            for c in d["connections"]
        )
        collapse_runs.append({
            "collapse_wall_ms": round(wall, 1),
            "expand_wall_ms": round(expand_wall, 1),
            "report": rep,
            "expanded_nodes": len(expanded["nodes"]),
            "expanded_connections": len(expanded["connections"]),
            "roundtrip_node_ids_equal": node_ids_equal,
            "roundtrip_connections_equal": links(expanded) == links(before),
            "expanded_groups": len(expanded.get("groups", [])),
        })
        expanded_doc = expanded
    ok_round = all(
        r["roundtrip_node_ids_equal"] and r["roundtrip_connections_equal"] and r["expanded_groups"] == 0
        for r in collapse_runs
    )
    doc["measurements"]["collapse_round_trip"] = {
        "selected_nodes": len(selected),
        "collapse_wall_ms_runs": [r["collapse_wall_ms"] for r in collapse_runs],
        "collapse_wall_ms_median": round(sum(r["collapse_wall_ms"] for r in collapse_runs) / 2.0, 1),
        "expand_wall_ms_runs": [r["expand_wall_ms"] for r in collapse_runs],
        "expand_wall_ms_median": round(sum(r["expand_wall_ms"] for r in collapse_runs) / 2.0, 1),
        "runs": collapse_runs,
        "all_checks_passed": ok_round,
    }
    write_json(doc)

    print("[4/4] curve-edited graph render byte-identical rerun", flush=True)
    curve_proj = WORK / "curve-edited.glaze"
    data = json.loads(CURVE_EXAMPLE.read_text())
    ramp = next(n for n in data["nodes"] if n["type"] == "curve_gradient")
    ramp.setdefault("params", {})["curve"] = EDITED_CURVE
    curve_proj.write_text(json.dumps(data, indent=2) + "\n")
    renders = []
    for run in range(2):
        out_dir = WORK / f"curve-render-{run}"
        _, wall = run_text(
            [
                str(BIN), "render", str(curve_proj), "--out", str(out_dir),
                "--size", "256", "--no-previews", "--threads", str(THREADS),
            ]
        )
        renders.append((out_dir, round(wall, 1)))
    cmp = compare_dirs(renders[0][0], renders[1][0])
    doc["measurements"]["curve_edited_render"] = {
        "project": CURVE_EXAMPLE.relative_to(ROOT).as_posix(),
        "edited_parameter": "curve_gradient.curve",
        "edited_curve": EDITED_CURVE,
        "size": 256,
        "wall_ms_runs": [renders[0][1], renders[1][1]],
        "wall_ms_median": round((renders[0][1] + renders[1][1]) / 2.0, 1),
        "rerun": cmp,
        "all_checks_passed": cmp["all_byte_identical"] and cmp["same_file_list"],
    }
    doc["all_checks_passed"] = all(v["all_checks_passed"] for v in doc["measurements"].values())
    write_json(doc)
    print(f"wrote {OUT}: all_checks_passed={doc['all_checks_passed']}", flush=True)


if __name__ == "__main__":
    main()
