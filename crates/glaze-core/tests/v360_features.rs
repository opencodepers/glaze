//! v3.6.0 core tests: strict shared curve validation, graph tidy determinism,
//! unused scan and collapse round trip.

use glaze_core::color::{parse_curve, parse_point};
use glaze_core::graph::load_project;
use glaze_core::graphops::{collapse_nodes, tidy_project, unused_nodes, TIDY_NODE_H, TIDY_NODE_W};
use serde_json::json;
use std::path::PathBuf;

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

#[test]
fn strict_curve_validation_rejects_bad_inputs_with_index() {
    let bad_order = parse_curve("0,0;0.8,0.2;0.5,0.9;1,1").unwrap_err().one_line();
    assert!(bad_order.contains("index 2"), "unsorted x names index: {bad_order}");
    assert!(bad_order.contains("unsorted"), "{bad_order}");

    let dup = parse_curve("0,0;0.5,0.2;0.5,0.9;1,1").unwrap_err().one_line();
    assert!(dup.contains("index 2"), "duplicate x names index: {dup}");
    assert!(dup.contains("duplicate"), "{dup}");

    let short = parse_curve("0,0").unwrap_err().one_line();
    assert!(short.contains("two points"), "{short}");

    let range = parse_curve("0,0;0.5,1.4;1,1").unwrap_err().one_line();
    assert!(range.contains("index 1"), "out of range names index: {range}");
    assert!(range.contains("outside 0..1"), "{range}");

    let parse = parse_curve("0,0;bad;1,1").unwrap_err().one_line();
    assert!(parse.contains("index 1"), "bad point names index: {parse}");

    // Single Bezier handles use the same 0..1 rule.
    assert!(parse_point("1.2,0.5").is_err());
    assert_eq!(parse_point("0.25, 0.75").unwrap(), [0.25, 0.75]);

    // Old valid projects and every shipped node example still load and validate.
    let mut checked = 0;
    for entry in std::fs::read_dir(root().join("examples/nodes")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().and_then(|e| e.to_str()) == Some("glaze") {
            let project = load_project(&path).unwrap_or_else(|e| panic!("{}: {}", path.display(), e));
            project
                .validate_strict()
                .unwrap_or_else(|e| panic!("{}: {}", path.display(), e.one_line()));
            checked += 1;
        }
    }
    assert!(checked >= 10, "expected shipped examples, checked {checked}");
}

#[test]
fn invalid_curve_parameters_are_rejected_by_project_validation() {
    let path = root().join("examples/nodes/curve_gradient.glaze");
    let project = load_project(&path).unwrap();
    let bad_cases = [
        ("0,0;1,1;0.5,0.5", "index 2"),
        ("0,0;0.5,0.5;0.5,0.8;1,1", "index 2"),
        ("0,0", "two points"),
        ("0,0;0.5,1.4;1,1", "index 1"),
    ];
    for (text, needle) in bad_cases {
        let mut probe = project.clone();
        let ramp = probe.nodes.iter_mut().find(|n| n.node_type == "curve_gradient").unwrap();
        ramp.params.insert("curve".to_string(), json!(text));
        let err = probe.validate_strict().unwrap_err().one_line();
        assert!(err.contains(needle), "case '{text}': {err}");
    }
    // The untouched project still validates.
    project.validate_strict().unwrap();
}

#[test]
fn tidy_is_deterministic_without_overlaps_on_shipped_project() {
    let path = root().join("examples/nodes/curve_gradient.glaze");
    let mut a = load_project(&path).unwrap();
    let mut b = load_project(&path).unwrap();
    let first = tidy_project(&mut a).unwrap();
    let second = tidy_project(&mut b).unwrap();
    assert_eq!(first.positions, second.positions);
    assert_eq!(first.layers, second.layers);
    a.validate_strict().unwrap();

    // Tidy again: no node moves and positions stay identical.
    let again = tidy_project(&mut a).unwrap();
    assert_eq!(again.moved, 0);
    assert_eq!(again.positions, first.positions);

    let ids: Vec<&String> = first.positions.keys().collect();
    for (i, id_a) in ids.iter().enumerate() {
        for id_b in ids.iter().skip(i + 1) {
            let (pa, pb) = (first.positions[*id_a], first.positions[*id_b]);
            let overlap_x = (pa[0] - pb[0]).abs() < TIDY_NODE_W;
            let overlap_y = (pa[1] - pb[1]).abs() < TIDY_NODE_H;
            assert!(!(overlap_x && overlap_y), "{id_a} overlaps {id_b}");
        }
    }
}

#[test]
fn unused_scan_and_collapse_round_trip_on_shipped_project() {
    let path = root().join("examples/nodes/curve_gradient.glaze");
    let mut project = load_project(&path).unwrap();
    let clean = unused_nodes(&project).unwrap();
    assert_eq!(clean.count, 0, "shipped project should have no unused nodes: {:?}", clean.nodes);

    // Add an orphan: it is reported, and collapse keeps the graph valid.
    project.nodes.push(glaze_core::graph::Node::new("orphan_probe", "uniform"));
    let report = unused_nodes(&project).unwrap();
    assert_eq!(report.count, 1);
    assert_eq!(report.nodes[0].id, "orphan_probe");
    let mut project = load_project(&path).unwrap();
    let selected: Vec<String> = project
        .nodes
        .iter()
        .filter(|n| matches!(n.node_type.as_str(), "curve_gradient" | "color_ramp"))
        .map(|n| n.id.clone())
        .collect();
    assert!(!selected.is_empty());
    let collapsed = collapse_nodes(&mut project, &selected, "Curve pair").unwrap();
    assert_eq!(collapsed.collapsed_nodes, selected.len());
    assert!(project.groups.iter().any(|g| g.id == collapsed.group_id));
    project.validate_strict().unwrap();
    let expanded = glaze_core::groups::ungroup(&mut project, &collapsed.node_id).unwrap();
    assert_eq!(expanded.len(), selected.len());
    project.validate_strict().unwrap();
}
