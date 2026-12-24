//! Levels editor and histogram helpers (v3.7.0).
//!
//! Pure state and drawing helpers shared by the inspector levels editor, the
//! preview panel map histogram and the canvas node preview states. All
//! statistics come from real rendered pixels via `glaze_core::histogram`.

use crate::primer::Palette;
use eframe::egui;
use egui::{Color32, Pos2, Rect, Stroke};
use glaze_core::graph::{Node, Project};
use glaze_core::nodes::{node_spec, ParamKind};
use std::collections::BTreeSet;

/// Which kind of levels remapping a node performs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelsKind {
    /// Explicit `in_low`, `in_high`, `gamma`, `out_low`, `out_high` (and optional
    /// `contrast`) parameters: `post_levels` and `levels`.
    Levels,
    /// Percentile based auto levels: `auto_levels`.
    AutoLevels,
}

/// Return the levels editor kind for a node type.
pub fn levels_kind(node_type: &str) -> Option<LevelsKind> {
    let spec = node_spec(node_type)?;
    let has = |name: &str| spec.params.iter().any(|p| p.name == name);
    if has("in_low") && has("in_high") && has("gamma") {
        Some(LevelsKind::Levels)
    } else if has("low_percentile") && has("high_percentile") {
        Some(LevelsKind::AutoLevels)
    } else {
        None
    }
}

/// Default parameter values for a node type, for Reset.
pub fn node_param_defaults(node_type: &str) -> Vec<(String, serde_json::Value)> {
    let Some(spec) = node_spec(node_type) else {
        return Vec::new();
    };
    spec.params
        .iter()
        .filter_map(|p| match &p.kind {
            ParamKind::Float { default, .. } => Some((p.name.to_string(), serde_json::json!(default))),
            ParamKind::Int { default, .. } => Some((p.name.to_string(), serde_json::json!(default))),
            ParamKind::Bool { default } => Some((p.name.to_string(), serde_json::json!(default))),
            _ => None,
        })
        .collect()
}

/// First input port name of a node type.
pub fn primary_input(node_type: &str) -> Option<String> {
    node_spec(node_type)
        .and_then(|spec| spec.inputs.first().map(|p| p.name.to_string()))
}

/// Collect the node and all nodes upstream of it (connections walking backwards).
pub fn upstream_ids(project: &Project, start: &str) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let mut stack = vec![start.to_string()];
    while let Some(id) = stack.pop() {
        if !ids.insert(id.clone()) {
            continue;
        }
        for c in &project.connections {
            if c.to_node == id {
                stack.push(c.from_node.clone());
            }
        }
    }
    ids
}

/// Content signature of everything upstream of a node (not including the node
/// itself), so editing the levels node or anything downstream does not
/// recompute its input histogram.
pub fn upstream_signature(project: &Project, node_id: &str, size: usize) -> String {
    let Some(node) = project.node(node_id) else {
        return String::new();
    };
    let input = primary_input(&node.node_type)
        .and_then(|port| project.input_connection(node_id, &port))
        .map(|c| c.from_node.clone());
    let Some(start) = input else {
        return format!("unconnected:{node_id}");
    };
    let ids = upstream_ids(project, &start);
    let nodes: Vec<&Node> = project.nodes.iter().filter(|n| ids.contains(&n.id)).collect();
    let conns: Vec<_> = project
        .connections
        .iter()
        .filter(|c| ids.contains(&c.from_node) && ids.contains(&c.to_node))
        .collect();
    let layers = &project.layers;
    serde_json::json!({
        "size": size,
        "seed": project.seed,
        "nodes": nodes,
        "connections": conns,
        "layers": layers
    })
    .to_string()
}

/// Cached input histogram state for the selected levels node.
#[derive(Default)]
pub struct LevelsState {
    /// Signature the cached image and histogram belong to.
    pub input_key: Option<String>,
    /// Real histogram of the incoming map.
    pub histogram: Option<glaze_core::MapHistogram>,
    /// Incoming image pixels, used for Auto levels.
    pub image: Option<glaze_core::Image>,
    /// Evaluation error for the incoming map, if any.
    pub error: Option<String>,
    /// Currently dragged handle.
    pub drag: Option<LevelsHandle>,
    /// Project snapshot taken when the drag started (one undo step per drag).
    pub drag_before: Option<Project>,
    /// Last status message from the levels editor.
    pub message: Option<String>,
}

/// Draggable levels handles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelsHandle {
    Black,
    White,
    Gamma,
    OutLow,
    OutHigh,
}

/// Marker drawn over a histogram.
pub struct HistMarker {
    pub pos: f32,
    pub color: Color32,
    pub width: f32,
}

/// Horizontal position (0..1) of the gamma handle between the black and white
/// points. gamma = 1 puts it at mid-grey (0.5); higher gamma moves it left.
pub fn gamma_handle_pos(lo: f32, hi: f32, gamma: f32) -> f32 {
    let u = 0.5_f32.powf(gamma.clamp(0.1, 10.0));
    lo + (hi - lo) * u
}

/// Invert [`gamma_handle_pos`]: map a handle position (0..1) and the black/white
/// range back to a gamma value.
pub fn gamma_from_handle(x: f32, lo: f32, hi: f32, min: f32, max: f32) -> f32 {
    let span = (hi - lo).max(1e-4);
    let u = ((x - lo) / span).clamp(0.01, 0.99);
    let gamma = u.ln() / 0.5_f32.ln();
    gamma.clamp(min, max)
}

/// Paint histogram bars and markers inside `rect` using Primer tokens.
pub fn paint_histogram(
    painter: &egui::Painter,
    rect: Rect,
    pal: &Palette,
    hist: &glaze_core::MapHistogram,
    dim_outside: Option<(f32, f32)>,
    markers: &[HistMarker],
) {
    painter.rect_filled(rect, 4.0, pal.bg_inset);
    painter.rect_stroke(rect, 4.0, Stroke::new(1.0_f32, pal.border_default));
    let max_count = hist.counts.iter().copied().max().unwrap_or(0).max(1) as f32;
    let inner = rect.shrink2(egui::vec2(3.0, 3.0));
    let bins = hist.counts.len().max(1);
    let bin_w = inner.width() / bins as f32;
    for (i, &count) in hist.counts.iter().enumerate() {
        if count == 0 {
            continue;
        }
        let h = (count as f32 / max_count).sqrt() * inner.height();
        let x0 = inner.left() + i as f32 * bin_w;
        let bar = Rect::from_min_max(
            Pos2::new(x0, inner.bottom() - h),
            Pos2::new(x0 + (bin_w - 0.5).max(1.0), inner.bottom()),
        );
        painter.rect_filled(bar, 0.0, pal.fg_accent.gamma_multiply(0.75));
    }
    if let Some((lo, hi)) = dim_outside {
        let x_lo = inner.left() + lo.clamp(0.0, 1.0) * inner.width();
        let x_hi = inner.left() + hi.clamp(0.0, 1.0) * inner.width();
        let shade = pal.bg_default.gamma_multiply(0.72);
        if x_lo > inner.left() {
            painter.rect_filled(
                Rect::from_min_max(inner.min, Pos2::new(x_lo, inner.bottom())),
                0.0,
                shade,
            );
        }
        if x_hi < inner.right() {
            painter.rect_filled(
                Rect::from_min_max(Pos2::new(x_hi, inner.top()), inner.max),
                0.0,
                shade,
            );
        }
    }
    for m in markers {
        let x = inner.left() + m.pos.clamp(0.0, 1.0) * inner.width();
        painter.line_segment(
            [Pos2::new(x, inner.top()), Pos2::new(x, inner.bottom())],
            Stroke::new(m.width, m.color),
        );
        painter.circle_filled(Pos2::new(x, inner.top() + 2.0), 3.5, m.color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_kind_covers_post_levels_levels_and_auto_levels() {
        assert_eq!(levels_kind("post_levels"), Some(LevelsKind::Levels));
        assert_eq!(levels_kind("levels"), Some(LevelsKind::Levels));
        assert_eq!(levels_kind("auto_levels"), Some(LevelsKind::AutoLevels));
        assert_eq!(levels_kind("brightness_contrast"), None);
        assert_eq!(primary_input("post_levels").as_deref(), Some("in"));
    }

    #[test]
    fn upstream_signature_ignores_downstream_edits() {
        let mut project = glaze_core::presets::load_preset("brick_wall").unwrap();
        let levels_id = project
            .nodes
            .iter()
            .find(|n| levels_kind(&n.node_type).is_some())
            .map(|n| n.id.clone())
            .expect("brick_wall has a levels node");
        let a = upstream_signature(&project, &levels_id, 128);
        // Editing the levels node itself does not change its input signature.
        if let Some(n) = project.nodes.iter_mut().find(|n| n.id == levels_id) {
            n.params
                .insert("in_low".to_string(), serde_json::json!(0.2));
        }
        let b = upstream_signature(&project, &levels_id, 128);
        assert_eq!(a, b);
        assert!(!a.contains("unconnected"));
        // Editing an upstream node does change it.
        let upstream = project
            .connections
            .iter()
            .find(|c| c.to_node == levels_id)
            .map(|c| c.from_node.clone())
            .unwrap();
        if let Some(n) = project.nodes.iter_mut().find(|n| n.id == upstream) {
            n.params
                .insert("scale".to_string(), serde_json::json!(9.0));
        }
        let c = upstream_signature(&project, &levels_id, 128);
        assert_ne!(b, c);
    }

    #[test]
    fn gamma_handle_round_trips() {
        for gamma in [0.25_f32, 0.5, 1.0, 1.8, 3.5] {
            let x = gamma_handle_pos(0.1, 0.9, gamma);
            let back = gamma_from_handle(x, 0.1, 0.9, 0.1, 10.0);
            assert!((back - gamma).abs() < 0.02, "gamma {gamma} -> {back}");
        }
    }

    #[test]
    fn levels_drag_commit_is_one_undo_step() {
        use crate::Editor;
        let project = glaze_core::presets::load_preset("brick_wall").unwrap();
        let levels_id = project
            .nodes
            .iter()
            .find(|n| levels_kind(&n.node_type).is_some())
            .map(|n| n.id.clone())
            .expect("brick_wall has a levels node");
        let mut editor = Editor::new(project);
        let before_undo = editor.undo_depth();
        let before = editor.project().clone();
        let original_low = before.node(&levels_id).unwrap().params["in_low"].clone();
        let original_gamma = before.node(&levels_id).unwrap().params["gamma"].clone();
        // Simulate one continuous drag: live edits then one commit on release.
        editor
            .set_param_live(&levels_id, "in_low", serde_json::json!(0.2))
            .unwrap();
        editor
            .set_param_live(&levels_id, "gamma", serde_json::json!(1.5))
            .unwrap();
        assert_eq!(editor.undo_depth(), before_undo, "live drag adds no steps");
        editor.commit_snapshot(before);
        assert_eq!(editor.undo_depth(), before_undo + 1, "one step per drag");
        assert_eq!(
            editor.project().node(&levels_id).unwrap().params["in_low"],
            serde_json::json!(0.2)
        );
        assert!(editor.undo(), "drag must undo");
        assert_eq!(editor.project().node(&levels_id).unwrap().params["in_low"], original_low);
        assert_eq!(editor.project().node(&levels_id).unwrap().params["gamma"], original_gamma);
    }

    #[test]
    fn param_defaults_are_available() {
        let defaults = node_param_defaults("post_levels");
        assert!(defaults.iter().any(|(k, v)| k == "in_low" && v == &serde_json::json!(0.0)));
        assert!(defaults.iter().any(|(k, v)| k == "gamma" && v == &serde_json::json!(1.0)));
    }
}
