//! v3.8.0 benchmark helper (CPU only, no hardware GPU claim).
//!
//! Run through `scripts/bench_v380.py`; prints one JSON object with timings
//! measured on the host VM for:
//!   * whole layer-stack flatten into plain nodes for every layered preset;
//!   * before/after rendered-map equality at 64 and 512 px;
//!   * free-form group definition edits (add, connect, move, delete) with undo.

use glaze_app::Editor;
use glaze_core::graph::{Node, Project};
use glaze_core::layers::flatten_stack;
use serde_json::json;
use std::time::Instant;

fn maps_identical(a: &Project, b: &Project, size: usize) -> bool {
    let ea = glaze_core::eval::evaluate_auto(a, Some(size)).expect("eval before");
    let eb = glaze_core::eval::evaluate_auto(b, Some(size)).expect("eval after");
    for key in glaze_core::MAP_KEYS {
        let ia = ea.material.map(key).expect("map before");
        let ib = eb.material.map(key).expect("map after");
        if glaze_core::export::encode_png(ia, 8, true).unwrap()
            != glaze_core::export::encode_png(ib, 8, true).unwrap()
        {
            return false;
        }
    }
    true
}

fn main() {
    std::env::set_var("GLAZE_INCREMENTAL_CACHE", "0");
    let presets = [
        "painted_metal",
        "engine_trim",
        "laminated_floor",
        "layered_stone_wall",
    ];
    let mut flatten_rows = Vec::new();
    for preset in presets {
        let live = glaze_core::presets::load_preset(preset).expect("preset");
        let mut flat = live.clone();
        let started = Instant::now();
        let report = flatten_stack(&mut flat).expect("flatten_stack");
        let flatten_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let live_eval_512 = glaze_core::eval::evaluate_auto(&live, Some(512)).is_ok();
        let live_512_ms = started.elapsed().as_secs_f64() * 1000.0;
        let started = Instant::now();
        let flat_eval_512 = glaze_core::eval::evaluate_auto(&flat, Some(512)).is_ok();
        let flat_512_ms = started.elapsed().as_secs_f64() * 1000.0;
        let identical_64 = maps_identical(&live, &flat, 64);
        let identical_512 = maps_identical(&live, &flat, 512);
        flatten_rows.push(json!({
            "preset": preset,
            "layers": report.layer_count,
            "active_layers": report.active_layers,
            "nodes_before": report.nodes_before,
            "nodes_after": report.nodes_after,
            "connections_before": report.connections_before,
            "connections_after": report.connections_after,
            "nodes_pruned": report.nodes_pruned,
            "new_node_ids": report.new_node_ids.len(),
            "blend_node_ids": report.blend_node_ids.len(),
            "groups_expanded": report.groups_expanded,
            "animation_cleared": report.animation_cleared,
            "flatten_ms": (flatten_ms * 1000.0).round() / 1000.0,
            "live_eval_512_ok": live_eval_512,
            "live_eval_512_ms": (live_512_ms * 1000.0).round() / 1000.0,
            "flat_eval_512_ok": flat_eval_512,
            "flat_eval_512_ms": (flat_512_ms * 1000.0).round() / 1000.0,
            "maps_identical_64": identical_64,
            "maps_identical_512": identical_512
        }));
    }

    // Free-form group edits through the editor: add, connect, move and delete
    // inside the open definition; each is one undo step and undo restores.
    let mut ed = Editor::new(glaze_core::presets::load_preset("terrain_material").expect("terrain"));
    let baseline = ed.project().clone();
    ed.open_group_node("lower_stone").expect("open nested group");
    let depth = ed.undo_depth();
    let started = Instant::now();
    let uid = ed.unique_node_id("uniform");
    ed.add_node(Node::new(&uid, "uniform").with_param("value", 0.25))
        .expect("add node in definition");
    ed.connect(&uid, "out", "height", "b")
        .expect("connect in definition");
    ed.move_node(&uid, 640.0, 420.0)
        .expect("move in definition");
    ed.remove_node("grain").expect("delete unused node in definition");
    let edit_ms = started.elapsed().as_secs_f64() * 1000.0;
    let undo_steps = ed.undo_depth() - depth;
    let edited = ed.project().clone();
    let started = Instant::now();
    let maps_edited_64 = glaze_core::eval::evaluate_auto(&edited, Some(64)).is_ok();
    let edited_eval_ms = started.elapsed().as_secs_f64() * 1000.0;
    assert!(maps_edited_64);
    let mut undone = 0usize;
    while ed.undo() {
        undone += 1;
    }
    let restored = ed.project() == &baseline;
    let instances = edited
        .nodes
        .iter()
        .filter(|n| n.node_type == "group" && n.group.as_deref() == Some("stone_base"))
        .count();

    let out = json!({
        "flatten_stack": flatten_rows,
        "group_edits": {
            "preset": "terrain_material",
            "definition": "stone_base",
            "instances": instances,
            "edits": ["add_node", "connect", "move_node", "delete_node"],
            "undo_steps": undo_steps,
            "edit_total_ms": (edit_ms * 1000.0).round() / 1000.0,
            "avg_edit_ms": ((edit_ms / 4.0) * 1000.0).round() / 1000.0,
            "edited_eval_64_ok": maps_edited_64,
            "edited_eval_64_ms": (edited_eval_ms * 1000.0).round() / 1000.0,
            "undo_restored_baseline": restored,
            "undo_count": undone
        },
        "cpu_only": true,
        "hardware_gpu_claim": false
    });
    println!("{}", serde_json::to_string(&out).unwrap());
}
