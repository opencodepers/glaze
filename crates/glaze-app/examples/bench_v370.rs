//! v3.7.0 benchmark helper (CPU only, no hardware GPU claim).
//!
//! Run through `scripts/bench_v370.py`; prints one JSON object with timings
//! measured on the host VM for:
//!   * canvas previews on a 120-node graph, cold and warm incremental cache;
//!   * the throttled edit path (UI submit cost vs direct unthrottled evaluation);
//!   * levels editor input histogram, Auto levels and apply on an edited graph.

use eframe::egui;
use glaze_app::node_previews::{
    evaluate_with, NodePreviewMsg, NodePreviewWorker, WORKER_DEBOUNCE_MS,
};
use glaze_core::eval::IncrementalEvaluator;
use glaze_core::graph::{Node, Project};
use glaze_core::nodes::DataType;
use glaze_core::plugins::{active_registry, NodeLookup};
use serde_json::json;
use std::time::Instant;

fn bench_project() -> Project {
    let mut editor = glaze_app::Editor::new(
        glaze_core::presets::load_preset("brick_wall").expect("brick_wall preset"),
    );
    let project = editor.project().clone();
    let reg = active_registry();
    let edge = project
        .connections
        .iter()
        .find(|c| {
            let from_ty = project.node(&c.from_node).and_then(|n| {
                NodeLookup::get(&reg, &n.node_type).and_then(|l| {
                    l.outputs()
                        .into_iter()
                        .find(|p| p.name == c.from_port)
                        .map(|p| p.ty)
                })
            });
            let to_ty = project.node(&c.to_node).and_then(|n| {
                NodeLookup::get(&reg, &n.node_type).and_then(|l| {
                    l.inputs()
                        .into_iter()
                        .find(|p| p.name == c.to_port)
                        .map(|p| p.ty)
                })
            });
            from_ty == Some(DataType::Gray) && to_ty == Some(DataType::Gray)
        })
        .cloned()
        .expect("brick_wall has a gray-to-gray connection");
    editor
        .disconnect(&edge.to_node, &edge.to_port)
        .expect("disconnect gray edge");
    let mut prev = (edge.from_node.clone(), edge.from_port.clone());
    let mut i = 0;
    while editor.project().nodes.len() < 120 {
        let id = format!("bench_chain_{i}");
        editor
            .add_node(Node::new(&id, "levels").with_position(i as f32 * 40.0, 900.0))
            .expect("add chain node");
        editor
            .connect(&prev.0, &prev.1, &id, "in")
            .expect("connect chain node");
        prev = (id, "out".to_string());
        i += 1;
    }
    editor
        .connect(&prev.0, &prev.1, &edge.to_node, &edge.to_port)
        .expect("reconnect material edge");
    let project = editor.project().clone();
    assert_eq!(project.nodes.len(), 120, "benchmark graph must have 120 nodes");
    project
}

fn edit_first_chain(project: &Project, step: usize) -> Project {
    let mut edited = project.clone();
    if let Some(node) = edited
        .nodes
        .iter_mut()
        .find(|n| n.id == "bench_chain_0")
    {
        node.params
            .insert("in_low".to_string(), json!(0.001 * step as f64));
    }
    edited
}

fn main() {
    // Measure the pure in-memory incremental cache of the canvas preview worker.
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    let project = bench_project();

    let mut inc = IncrementalEvaluator::new();
    let started = Instant::now();
    let (cold_outputs, cold_stats) =
        evaluate_with(&project, 96, &mut inc).expect("cold preview evaluation");
    let cold_ms = started.elapsed().as_secs_f64() * 1000.0;
    let previews_ready = cold_outputs
        .iter()
        .filter(|o| matches!(o.outcome, Ok(Some(_))))
        .count();

    let started = Instant::now();
    let (warm_outputs, warm_stats) =
        evaluate_with(&project, 96, &mut inc).expect("warm preview evaluation");
    let warm_ms = started.elapsed().as_secs_f64() * 1000.0;
    let warm_identical = cold_outputs.len() == warm_outputs.len()
        && cold_outputs.iter().zip(warm_outputs.iter()).all(|(a, b)| {
            match (&a.outcome, &b.outcome) {
                (Ok(Some(ia)), Ok(Some(ib))) => ia == ib,
                (Ok(None), Ok(None)) => true,
                _ => false,
            }
        });

    // One direct unthrottled edit evaluation on a warm incremental evaluator.
    let edited = edit_first_chain(&project, 12);
    let started = Instant::now();
    let (_edited_outputs, edit_stats) =
        evaluate_with(&edited, 96, &mut inc).expect("edited preview evaluation");
    let direct_edit_ms = started.elapsed().as_secs_f64() * 1000.0;

    // Throttled path: 12 rapid submits to the canvas preview worker. The UI
    // thread only pays for submit calls; debounce/coalescing leaves one real
    // evaluation of the latest edit.
    let ctx = egui::Context::default();
    let (mut worker, rx) = NodePreviewWorker::spawn(WORKER_DEBOUNCE_MS, ctx);
    let edits = 12usize;
    let mut submit_ms_total = 0.0;
    for step in 1..=edits {
        let edited = edit_first_chain(&project, step);
        let t = Instant::now();
        worker.submit(edited, 96);
        submit_ms_total += t.elapsed().as_secs_f64() * 1000.0;
    }
    let throttle_started = Instant::now();
    let mut completed = 0usize;
    let mut cancelled = 0usize;
    let deadline = Instant::now() + std::time::Duration::from_secs(120);
    while Instant::now() < deadline {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(NodePreviewMsg::Done(done)) => {
                if done.cancelled {
                    cancelled += 1;
                } else if done.outcome.is_ok() {
                    completed += 1;
                    break;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if !worker.busy() && completed > 0 {
                    break;
                }
            }
            Err(_) => break,
        }
    }
    let throttle_settle_ms = throttle_started.elapsed().as_secs_f64() * 1000.0;

    // Levels editor apply: input histogram and Auto levels on a real rendered
    // map, then apply the remap on a warm incremental evaluator.
    let levels_project = glaze_core::presets::load_preset("brick_wall").unwrap();
    let output = glaze_core::eval::evaluate(&levels_project, Some(128)).unwrap();
    let input_img = output
        .outputs
        .values()
        .find(|img| !img.color)
        .cloned()
        .or_else(|| output.outputs.values().next().cloned())
        .unwrap_or_else(|| glaze_core::Image::new_gray(128, 128, 0.5));
    let started = Instant::now();
    let hist = glaze_core::histogram_image("height", &input_img, 96).expect("input histogram");
    let (lo, hi) = glaze_core::auto_levels_points(&input_img, 0.5, 99.5);
    let levels_hist_ms = started.elapsed().as_secs_f64() * 1000.0;
    let levels_id = levels_project
        .nodes
        .iter()
        .find(|n| n.node_type == "levels" || n.node_type == "post_levels")
        .map(|n| n.id.clone());
    let mut levels_inc = IncrementalEvaluator::new();
    evaluate_with(&levels_project, 128, &mut levels_inc).expect("warm levels baseline");
    let mut levels_edited = levels_project.clone();
    if let Some(id) = &levels_id {
        if let Some(node) = levels_edited.nodes.iter_mut().find(|n| n.id == *id) {
            if node.params.contains_key("in_low") {
                node.params.insert("in_low".to_string(), json!(lo));
                node.params.insert("in_high".to_string(), json!(hi));
                node.params.insert("gamma".to_string(), json!(1.4));
            } else {
                node.params.insert("low_percentile".to_string(), json!(0.5));
                node.params.insert("high_percentile".to_string(), json!(99.5));
            }
        }
    }
    let started = Instant::now();
    let (_levels_out, levels_stats) =
        evaluate_with(&levels_edited, 128, &mut levels_inc).expect("levels apply evaluation");
    let levels_apply_ms = started.elapsed().as_secs_f64() * 1000.0;

    let out = json!({
        "project": {
            "name": project.name,
            "nodes": project.nodes.len(),
            "connections": project.connections.len(),
            "preview_px": 96,
            "previews_ready": previews_ready
        },
        "canvas_previews": {
            "cold_ms": (cold_ms * 1000.0).round() / 1000.0,
            "warm_ms": (warm_ms * 1000.0).round() / 1000.0,
            "cold_evaluated_nodes": cold_stats.evaluated,
            "cold_cached_nodes": cold_stats.cached,
            "warm_evaluated_nodes": warm_stats.evaluated,
            "warm_cached_nodes": warm_stats.cached,
            "warm_outputs_byte_identical": warm_identical
        },
        "throttle": {
            "edits_submitted": edits,
            "submit_call_total_ms": (submit_ms_total * 1000.0).round() / 1000.0,
            "avg_submit_call_ms": ((submit_ms_total / edits as f64) * 1000.0).round() / 1000.0,
            "direct_edit_eval_ms": (direct_edit_ms * 1000.0).round() / 1000.0,
            "direct_edit_evaluated_nodes": edit_stats.evaluated,
            "direct_edit_cached_nodes": edit_stats.cached,
            "worker_debounce_ms": WORKER_DEBOUNCE_MS,
            "worker_evaluations_completed": completed,
            "worker_evaluations_cancelled": cancelled,
            "worker_settle_ms": (throttle_settle_ms * 1000.0).round() / 1000.0
        },
        "levels_editor": {
            "input_histogram_ms": (levels_hist_ms * 1000.0).round() / 1000.0,
            "auto_levels_in_low": (lo * 1000.0).round() / 1000.0,
            "auto_levels_in_high": (hi * 1000.0).round() / 1000.0,
            "histogram_bins": hist.bins,
            "histogram_pixels": hist.pixels,
            "apply_ms": (levels_apply_ms * 1000.0).round() / 1000.0,
            "apply_evaluated_nodes": levels_stats.evaluated,
            "apply_cached_nodes": levels_stats.cached
        }
    });
    println!("{}", serde_json::to_string_pretty(&out).unwrap());
}
