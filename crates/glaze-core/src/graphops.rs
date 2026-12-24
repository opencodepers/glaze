//! Graph tidy, unused-node scan and collapse helpers (v3.6.0).
//!
//! All edits are deterministic, keep the document valid and work only on the
//! `.glaze` graph. Tidy uses measured node boxes so no two nodes overlap.

use crate::error::{GlazeError, Result};
use crate::graph::Project;
use crate::groups::{self, CreateGroupResult};
use crate::nodes::is_material_node_type;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Editor canvas node box width used by [`tidy_project`].
pub const TIDY_NODE_W: f32 = 220.0;
/// Editor canvas node box height used by [`tidy_project`].
pub const TIDY_NODE_H: f32 = 90.0;
/// Horizontal gap between dependency layers.
pub const TIDY_GAP_X: f32 = 60.0;
/// Vertical gap between nodes inside one layer.
pub const TIDY_GAP_Y: f32 = 40.0;
/// Top-left margin of the tidy layout.
pub const TIDY_MARGIN: f32 = 40.0;

/// Result of [`tidy_project`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TidyReport {
    pub project: String,
    pub nodes: usize,
    pub layers: usize,
    pub moved: usize,
    pub width: f32,
    pub height: f32,
    pub positions: BTreeMap<String, [f32; 2]>,
}

/// One node that feeds no output.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnusedNode {
    pub id: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub label: String,
}

/// Result of [`unused_nodes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UnusedReport {
    pub project: String,
    pub count: usize,
    pub nodes: Vec<UnusedNode>,
}

/// Result of [`collapse_nodes`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CollapseReport {
    pub project: String,
    pub group_id: String,
    pub node_id: String,
    pub name: String,
    pub collapsed_nodes: usize,
    pub exposed_inputs: usize,
    pub exposed_outputs: usize,
    pub internal_connections: usize,
    pub remaining_nodes: usize,
}

/// True for nodes that are graph outputs and therefore are allowed to have no
/// outgoing connection.
pub fn is_output_node_type(node_type: &str) -> bool {
    is_material_node_type(node_type) || node_type == "channel"
}

/// Lay out every node by dependency depth with fixed spacing.
///
/// Depth is the longest path from a source node. Nodes in the same layer are
/// sorted by id, so the result is deterministic. Every node gets a position;
/// no two node boxes overlap. Running tidy twice gives the same positions.
pub fn tidy_project(project: &mut Project) -> Result<TidyReport> {
    let order = project.topological_order()?;
    let mut depth: BTreeMap<String, usize> = project.nodes.iter().map(|n| (n.id.clone(), 0)).collect();
    // topological_order lists sources first, so one pass propagates longest depth.
    for id in &order {
        let current = *depth.get(id).unwrap_or(&0);
        for c in project.connections.iter().filter(|c| &c.from_node == id) {
            if let Some(next) = depth.get_mut(&c.to_node) {
                if *next < current + 1 {
                    *next = current + 1;
                }
            }
        }
    }
    let max_layer = depth.values().copied().max().unwrap_or(0);
    let mut columns: Vec<Vec<String>> = vec![Vec::new(); max_layer + 1];
    for n in &project.nodes {
        let layer = depth.get(&n.id).copied().unwrap_or(0);
        columns[layer].push(n.id.clone());
    }
    for col in &mut columns {
        col.sort();
    }
    let max_rows = columns.iter().map(|c| c.len()).max().unwrap_or(1).max(1);
    let step_x = TIDY_NODE_W + TIDY_GAP_X;
    let step_y = TIDY_NODE_H + TIDY_GAP_Y;
    let mut positions: BTreeMap<String, [f32; 2]> = BTreeMap::new();
    let mut moved = 0usize;
    for (layer, col) in columns.iter().enumerate() {
        for (row, id) in col.iter().enumerate() {
            let pos = [
                TIDY_MARGIN + layer as f32 * step_x,
                TIDY_MARGIN + row as f32 * step_y,
            ];
            positions.insert(id.clone(), pos);
            if let Some(node) = project.nodes.iter_mut().find(|n| &n.id == id) {
                if node.position != Some(pos) {
                    moved += 1;
                }
                node.position = Some(pos);
            }
        }
    }
    let layers = columns.iter().filter(|c| !c.is_empty()).count();
    let width = TIDY_MARGIN * 2.0 + (layers.max(1) as f32) * TIDY_NODE_W
        + (layers.saturating_sub(1) as f32) * TIDY_GAP_X;
    let height = TIDY_MARGIN * 2.0 + (max_rows as f32) * TIDY_NODE_H
        + ((max_rows.saturating_sub(1)) as f32) * TIDY_GAP_Y;
    Ok(TidyReport {
        project: project.name.clone(),
        nodes: project.nodes.len(),
        layers,
        moved,
        width,
        height,
        positions,
    })
}

/// List nodes that do not feed any material or channel output.
///
/// Ancestors of every output node are used. Nodes outside those paths (an
/// isolated node, a dead-end branch, or a chain that stops before an output)
/// are unused. If the project has no output node, literal dead ends with no
/// outgoing connection are listed. The result is sorted by node id.
pub fn unused_nodes(project: &Project) -> Result<UnusedReport> {
    let known: BTreeSet<&str> = project.nodes.iter().map(|n| n.id.as_str()).collect();
    for c in &project.connections {
        if !known.contains(c.from_node.as_str()) {
            return Err(GlazeError::not_found(format!(
                "source node '{}' does not exist",
                c.from_node
            )));
        }
        if !known.contains(c.to_node.as_str()) {
            return Err(GlazeError::not_found(format!(
                "target node '{}' does not exist",
                c.to_node
            )));
        }
    }
    let mut kept: BTreeSet<String> = project
        .nodes
        .iter()
        .filter(|n| is_output_node_type(&n.node_type))
        .map(|n| n.id.clone())
        .collect();
    if kept.is_empty() {
        let has_outgoing: BTreeSet<&str> =
            project.connections.iter().map(|c| c.from_node.as_str()).collect();
        kept = project
            .nodes
            .iter()
            .filter(|n| !has_outgoing.contains(n.id.as_str()))
            .map(|n| n.id.clone())
            .collect();
    } else {
        // Walk backwards from every output until no new ancestor is found.
        loop {
            let mut added = false;
            for c in &project.connections {
                if kept.contains(&c.to_node) && !kept.contains(&c.from_node) {
                    kept.insert(c.from_node.clone());
                    added = true;
                }
            }
            if !added {
                break;
            }
        }
    }
    let mut nodes: Vec<UnusedNode> = project
        .nodes
        .iter()
        .filter(|n| !kept.contains(&n.id))
        .map(|n| UnusedNode {
            id: n.id.clone(),
            node_type: n.node_type.clone(),
            label: n.label().to_string(),
        })
        .collect();
    nodes.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(UnusedReport {
        project: project.name.clone(),
        count: nodes.len(),
        nodes,
    })
}

/// Wrap selected top-level nodes into one saved group, reconnect every external
/// link through exposed ports and validate the result.
pub fn collapse_nodes(
    project: &mut Project,
    selected: &[String],
    name: &str,
) -> Result<CollapseReport> {
    let before_nodes = project.nodes.len();
    let result: CreateGroupResult = groups::create_group(project, selected, name)?;
    let def = project
        .groups
        .iter()
        .find(|g| g.id == result.group_id)
        .ok_or_else(|| GlazeError::validation("new group definition is missing"))?;
    Ok(CollapseReport {
        project: project.name.clone(),
        group_id: result.group_id.clone(),
        node_id: result.node_id.clone(),
        name: def.name.clone(),
        collapsed_nodes: before_nodes.saturating_sub(project.nodes.len() - 1),
        exposed_inputs: def.inputs.len(),
        exposed_outputs: def.outputs.len(),
        internal_connections: def.connections.len(),
        remaining_nodes: project.nodes.len(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::Node;

    #[test]
    fn tidy_puts_layers_left_to_right_without_overlap() {
        let mut p = Project::empty("Tidy");
        p.add_node(Node::new("a", "uniform"));
        p.add_node(Node::new("b", "invert"));
        p.add_node(Node::new("c", "invert"));
        p.add_node(Node::new("out", "baked_material"));
        p.connect("a", "out", "b", "in");
        p.connect("b", "out", "c", "in");
        let report = tidy_project(&mut p).unwrap();
        assert_eq!(report.layers, 3);
        assert_eq!(report.moved, 4);
        let (a, b, c) = (
            report.positions["a"],
            report.positions["b"],
            report.positions["c"],
        );
        assert!(a[0] < b[0] && b[0] < c[0]);
        assert_eq!(a[1], b[1]);
        // A second run is stable.
        let again = tidy_project(&mut p).unwrap();
        assert_eq!(again.moved, 0);
        assert_eq!(again.positions, report.positions);
        // No two node boxes overlap in the tidy layout.
        let ids: Vec<&String> = report.positions.keys().collect();
        for (i, id_a) in ids.iter().enumerate() {
            for id_b in ids.iter().skip(i + 1) {
                let (a, b) = (report.positions[*id_a], report.positions[*id_b]);
                let overlap_x = (a[0] - b[0]).abs() < TIDY_NODE_W;
                let overlap_y = (a[1] - b[1]).abs() < TIDY_NODE_H;
                assert!(!(overlap_x && overlap_y), "{id_a} overlaps {id_b}");
            }
        }
    }

    #[test]
    fn unused_lists_nodes_that_feed_no_output() {
        let mut p = Project::empty("Unused");
        p.add_node(Node::new("base", "uniform"));
        p.add_node(Node::new("baked", "baked_material"));
        p.add_node(Node::new("orphan", "uniform"));
        p.add_node(Node::new("dead", "invert"));
        p.connect("base", "out", "dead", "in");
        let report = unused_nodes(&p).unwrap();
        let ids: Vec<&str> = report.nodes.iter().map(|n| n.id.as_str()).collect();
        assert_eq!(ids, vec!["base", "dead", "orphan"]);
    }

    #[test]
    fn collapse_round_trip_keeps_links_and_validates() {
        let mut p = Project::empty("Collapse");
        p.add_node(Node::new("base", "uniform"));
        p.add_node(Node::new("inv", "invert"));
        p.add_node(Node::new("out", "channel"));
        p.connect("base", "out", "inv", "in");
        p.connect("inv", "out", "out", "in");
        let before_connections = p.connections.len();
        let report = collapse_nodes(&mut p, &["base".into(), "inv".into()], "Pair").unwrap();
        assert_eq!(report.collapsed_nodes, 2);
        assert_eq!(report.exposed_outputs, 1);
        assert_eq!(p.nodes.len(), 2);
        assert!(p.connections.iter().any(|c| c.from_node == report.node_id && c.to_node == "out"));
        p.validate_strict().unwrap();
        let expanded = crate::groups::ungroup(&mut p, &report.node_id).unwrap();
        assert!(expanded.len() >= 2);
        p.validate_strict().unwrap();
        assert!(p.connections.len() >= before_connections);
    }
}
