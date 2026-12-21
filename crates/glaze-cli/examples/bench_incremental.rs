//! Scripted benchmark: full evaluation against incremental evaluation on one
//! realistic multi-branch graph. Run through `scripts/bench_incremental.sh`.
use glaze_core::eval::{evaluate, IncrementalEvaluator};
use glaze_core::graph::{Node, Project};
use std::time::Instant;

fn bench_graph(size: usize) -> Project {
    let mut p = Project::empty("incremental-bench");
    p.resolution = size as u32;
    let kinds = [
        "perlin",
        "simplex",
        "value_noise",
        "voronoi",
        "fbm",
        "ridged",
        "turbulence",
        "clouds",
    ];
    let mut prev = String::new();
    let branches = 12usize;
    for b in 0..branches {
        let kind = kinds[b % kinds.len()];
        let noise = format!("b{b}_noise");
        let blur = format!("b{b}_blur");
        let lev = format!("b{b}_levels");
        p.add_node(Node::new(&noise, kind).with_param("scale", 4 + b as i64));
        p.add_node(Node::new(&blur, "blur").with_param("radius", 1.5));
        p.add_node(Node::new(&lev, "levels"));
        p.connect(&noise, "out", &blur, "in");
        p.connect(&blur, "out", &lev, "in");
        if b == 0 {
            prev = lev;
        } else {
            let blend = format!("blend_{b}");
            p.add_node(Node::new(&blend, "blend_gray"));
            p.connect(&prev, "out", &blend, "a");
            p.connect(&lev, "out", &blend, "b");
            prev = blend;
        }
    }
    p.add_node(Node::new("rough", "uniform").with_param("value", 0.45));
    p.add_node(Node::new("tint", "uniform").with_param("value", 0.5));
    p.add_node(Node::new("mat", "material"));
    p.connect(&prev, "out", "mat", "height");
    p.connect("rough", "out", "mat", "roughness");
    p.connect("tint", "out", "mat", "metallic");
    p.connect("tint", "out", "mat", "ao");
    p.connect(&prev, "out", "mat", "base_color");
    p
}

fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    v[v.len() / 2]
}

fn main() {
    let mut size = 512usize;
    let mut runs = 7usize;
    let args: Vec<String> = std::env::args().collect();
    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--size" if i + 1 < args.len() => {
                size = args[i + 1].parse().unwrap_or(512);
                i += 2;
            }
            "--runs" if i + 1 < args.len() => {
                runs = args[i + 1].parse().unwrap_or(7).max(1);
                i += 2;
            }
            _ => i += 1,
        }
    }
    let project = bench_graph(size);
    project.validate_strict().expect("bench graph validates");
    let edited_rough = {
        let mut q = project.clone();
        // The roughness value is the node's only parameter; change it so only the
        // uniform node and the material node need to run.
        let uniform = q.nodes.iter_mut().find(|n| n.id == "rough").unwrap();
        uniform
            .params
            .insert("value".to_string(), serde_json::json!(0.8));
        q
    };

    // Warm up both code paths.
    let _ = evaluate(&project, None).unwrap();
    let mut inc_warm = IncrementalEvaluator::new();
    let _ = inc_warm.evaluate(&project, None).unwrap();
    let _ = inc_warm.evaluate(&edited_rough, None).unwrap();

    let mut full_ms = Vec::new();
    let mut inc_ms = Vec::new();
    for _ in 0..runs {
        let t = Instant::now();
        let full = evaluate(&edited_rough, None).unwrap();
        full_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(full.material.height.width);

        let mut inc = IncrementalEvaluator::new();
        inc.evaluate(&project, None).unwrap();
        let t = Instant::now();
        let partial = inc.evaluate(&edited_rough, None).unwrap();
        inc_ms.push(t.elapsed().as_secs_f64() * 1000.0);
        std::hint::black_box(partial.material.height.width);
        std::hint::black_box(inc.stats());
    }
    let mut inc = IncrementalEvaluator::new();
    inc.evaluate(&project, None).unwrap();
    inc.evaluate(&edited_rough, None).unwrap();
    let stats = inc.stats();
    let full_med = median(full_ms.clone());
    let inc_med = median(inc_ms.clone());
    let hostname = std::process::Command::new("hostname")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| "unknown".to_string());
    let cpu = std::fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|s| {
            s.lines()
                .find(|l| l.starts_with("model name"))
                .and_then(|l| l.split_once(':'))
                .map(|(_, v)| v.trim().to_string())
        })
        .unwrap_or_else(|| "unknown".to_string());
    let out = serde_json::json!({
        "benchmark": "incremental-evaluation-v1",
        "version": env!("CARGO_PKG_VERSION"),
        "machine": hostname,
        "cpu": cpu,
        "cpu_threads": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        "resolution": size,
        "graph_nodes": stats.total,
        "changed_node": "rough",
        "recomputed_nodes": stats.evaluated,
        "cached_nodes": stats.cached,
        "runs": runs,
        "full_eval_ms_median": full_med,
        "incremental_eval_ms_median": inc_med,
        "speedup": full_med / inc_med.max(1e-9),
        "full_eval_ms_all": full_ms,
        "incremental_eval_ms_all": inc_ms
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
