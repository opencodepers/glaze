#![allow(
    clippy::collapsible_if,
    clippy::too_many_arguments,
    clippy::bool_assert_comparison,
    clippy::needless_borrow
)]
#![allow(clippy::result_large_err)]
//! # glaze-app
//!
//! Interactive editor for Glaze. The library holds the document model ([`Editor`]) and
//! the native editor shell: a node canvas with pan/zoom and connection editing
//! (`canvas`), the egui/wgpu application window with previews, inspector and error list
//! (`app`), and the export dialog that mirrors the CLI options (`export`).
//!
//! The window is native Rust (wgpu + egui via `eframe`) on Linux, macOS and Windows.
//! Document editing is headless and unit tested; the UI smoke tests and screenshots
//! run under Xvfb with the Mesa llvmpipe software Vulkan adapter.

use glaze_core::error::{GlazeError, Result};
use glaze_core::graph::{Connection, Node, PortRef, Project};
use glaze_core::groups::{self, GroupPort};
use glaze_core::layers::{self, LayerPatch};
use glaze_core::nodes::ParamInfo;
use glaze_core::plugins::{active_registry, NodeLookup};
use serde_json::Value as Json;
use std::collections::BTreeMap;

pub mod app;
pub mod canvas;
pub mod export;
pub mod levels;
pub mod live_eval;
pub mod node_previews;
pub mod primer;
mod primer_icons;
pub mod workspace;

pub use app::{
    run_app, run_headless_design_bench, run_headless_ladder_bench, run_headless_ui_bench, run_native_window, AppOptions,
    AppView, RunStatus,
};
pub use canvas::{CanvasState, PendingLink};
pub use levels::{levels_kind, LevelsKind, LevelsState};
pub use node_previews::{CanvasPreviewMode, CanvasPreviews, NodePreviewStatus};
pub use export::{run_export, ExportSettings, ExportSummary};
pub use primer::{PrimerTheme, ThemeMode};

/// A validation or evaluation error paired with the node, port and parameter it
/// belongs to, so the editor can link the error list to the graph.
#[derive(Debug, Clone)]
pub struct Problem {
    pub error: GlazeError,
    pub node: Option<String>,
    pub port: Option<String>,
    pub param: Option<String>,
}

impl Problem {
    /// Build a problem from an error, using structured location fields when present
    /// and falling back to parsing the subject (`node '<id>' (...)`) and the
    /// `parameter '<name>'` prefix of the message.
    pub fn from_error(error: GlazeError) -> Self {
        let mut node = error.node.clone();
        let port = error.port.clone();
        let mut param = error.param.clone();
        if node.is_none() {
            if let Some(subject) = &error.subject {
                if let Some(rest) = subject.strip_prefix("node '") {
                    if let Some(end) = rest.find('\'') {
                        node = Some(rest[..end].to_string());
                    }
                }
            }
        }
        if param.is_none() {
            if let Some(rest) = error.message.strip_prefix("parameter '") {
                if let Some(end) = rest.find('\'') {
                    param = Some(rest[..end].to_string());
                }
            }
        }
        Self {
            error,
            node,
            port,
            param,
        }
    }

    /// Short one-line form for the error list.
    pub fn one_line(&self) -> String {
        let mut text = self.error.one_line();
        if let Some(node) = &self.node {
            match &self.port {
                Some(port) => text.push_str(&format!("  ->  {node}.{port}")),
                None => match &self.param {
                    Some(param) => text.push_str(&format!("  ->  {node}.{param}")),
                    None => text.push_str(&format!("  ->  {node}")),
                },
            }
        }
        text
    }

    /// True when the error can be located on a node in the current graph.
    pub fn has_location(&self) -> bool {
        self.node.is_some()
    }
}

/// One internal port of a group definition, with its current exposure state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InternalGroupPort {
    pub is_input: bool,
    pub node: String,
    pub port: String,
    pub ty: glaze_core::nodes::DataType,
    pub exposed_as: Option<String>,
}

/// One open material with undo/redo history and selection.
#[derive(Debug, Clone)]
pub struct Editor {
    project: Project,
    undo_stack: Vec<Project>,
    redo_stack: Vec<Project>,
    saved: Project,
    selected: Option<String>,
    selected_layer: Option<String>,
    selected_group: Option<String>,
    group_selection: Vec<String>,
    group_view: Vec<String>,
    max_history: usize,
    last_flatten_report: Option<layers::FlattenStackReport>,
}

impl Editor {
    /// Open a project for editing. `saved` is the last persisted state; edits mark the
    /// editor dirty until [`Editor::mark_saved`] is called.
    pub fn new(project: Project) -> Self {
        Self {
            saved: project.clone(),
            project,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            selected: None,
            selected_layer: None,
            selected_group: None,
            group_selection: Vec::new(),
            group_view: Vec::new(),
            max_history: 200,
            last_flatten_report: None,
        }
    }

    /// Replace the open project with a fresh one (new/open). Clears history and dirty state.
    pub fn replace_project(&mut self, project: Project) {
        self.saved = project.clone();
        self.project = project;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.selected = None;
        self.selected_layer = None;
        self.selected_group = None;
        self.group_selection.clear();
        self.group_view.clear();
        self.last_flatten_report = None;
    }

    /// Current project state.
    pub fn project(&self) -> &Project {
        &self.project
    }

    /// Apply an edit to the current project as one undoable step. On error the
    /// previous project is restored unchanged.
    pub fn mutate_project<R>(&mut self, edit: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        let before = self.project.clone();
        match edit(&mut self.project) {
            Ok(value) => {
                self.commit_snapshot(before);
                Ok(value)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Selected node id, if any.
    pub fn selected(&self) -> Option<&str> {
        self.selected.as_deref()
    }

    /// Selected layer id, if any.
    pub fn selected_layer(&self) -> Option<&str> {
        self.selected_layer.as_deref()
    }

    /// Select a layer (or clear the selection). Selecting a layer also selects its
    /// material node so the canvas and inspector show the layer graph.
    pub fn select_layer(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            let layer = self
                .project
                .layer(id)
                .ok_or_else(|| GlazeError::not_found(format!("layer '{id}' does not exist")))?;
            let material = layer.material.clone();
            self.selected_layer = Some(id.to_string());
            self.selected = Some(material);
        } else {
            self.selected_layer = None;
        }
        Ok(())
    }

    /// Unique layer id (`layer`, `layer_2`, ...).
    pub fn unique_layer_id(&self) -> String {
        if self.project.layer("layer").is_none() {
            return "layer".to_string();
        }
        let mut n = 2;
        loop {
            let id = format!("layer_{n}");
            if self.project.layer(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }

    /// Flatten the whole layer stack into plain graph nodes (layer_blend chain and
    /// one final material node) as a single undo step. Unused layer nodes are pruned.
    pub fn flatten_stack(&mut self) -> Result<layers::FlattenStackReport> {
        let before = self.project.clone();
        let report = match layers::flatten_stack(&mut self.project) {
            Ok(report) => report,
            Err(e) => {
                self.project = before;
                return Err(e);
            }
        };
        self.commit_snapshot(before);
        self.selected_layer = None;
        self.selected_group = None;
        self.group_selection.clear();
        self.group_view.clear();
        self.selected = Some(report.material_node_id.clone());
        self.last_flatten_report = Some(report.clone());
        Ok(report)
    }

    /// Report of the last successful plain-node stack flatten in this editor session.
    pub fn last_flatten_report(&self) -> Option<&layers::FlattenStackReport> {
        self.last_flatten_report.as_ref()
    }

    /// Flatten the whole layer stack into one baked material node as a single undo step.
    pub fn flatten_layers(&mut self) -> Result<layers::FlattenLayersReport> {
        let before = self.project.clone();
        let report = match layers::flatten_layer_stack(&mut self.project) {
            Ok(report) => report,
            Err(e) => {
                self.project = before;
                return Err(e);
            }
        };
        self.commit_snapshot(before);
        self.selected_layer = None;
        self.selected_group = None;
        self.group_selection.clear();
        self.group_view.clear();
        self.selected = Some(report.node_id.clone());
        Ok(report)
    }

    /// Add a starter layer (fBm height, colour ramp, uniform channels, material node).
    pub fn add_layer(&mut self) -> Result<String> {
        let id = self.unique_layer_id();
        let name = format!("Layer {}", self.project.layers.len() + 1);
        let before = self.project.clone();
        let layer = layers::add_starter_layer(&mut self.project, &id, &name, "normal", 1.0, None)?;
        self.commit_snapshot(before);
        self.selected_layer = Some(layer.id.clone());
        self.selected = Some(layer.material);
        Ok(id)
    }

    /// Remove a layer and prune its exclusive nodes.
    pub fn remove_layer(&mut self, id: &str) -> Result<()> {
        let before = self.project.clone();
        layers::remove_layer(&mut self.project, id)?;
        self.commit_snapshot(before);
        self.repair_selection();
        Ok(())
    }

    /// Move a layer to a new stack index.
    pub fn reorder_layer(&mut self, id: &str, index: usize) -> Result<()> {
        let before = self.project.clone();
        layers::reorder_layer(&mut self.project, id, index)?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Rename a layer. Empty text falls back to the layer id.
    pub fn rename_layer(&mut self, id: &str, name: &str) -> Result<()> {
        let before = self.project.clone();
        let patch = LayerPatch {
            name: Some(name.trim().to_string()),
            ..Default::default()
        };
        layers::set_layer(&mut self.project, id, patch)?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set a layer blend mode.
    pub fn set_layer_mode(&mut self, id: &str, mode: &str) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                mode: Some(mode.to_string()),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set a layer opacity 0..=1.
    pub fn set_layer_opacity(&mut self, id: &str, opacity: f32) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                opacity: Some(opacity),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Set or clear a layer blend mask.
    pub fn set_layer_mask(&mut self, id: &str, mask: Option<PortRef>) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                mask: Some(mask),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Mute or unmute a layer.
    pub fn set_layer_muted(&mut self, id: &str, muted: bool) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                muted: Some(muted),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// Solo or unsolo a layer.
    pub fn set_layer_solo(&mut self, id: &str, solo: bool) -> Result<()> {
        let before = self.project.clone();
        layers::set_layer(
            &mut self.project,
            id,
            LayerPatch {
                solo: Some(solo),
                ..Default::default()
            },
        )?;
        self.commit_snapshot(before);
        Ok(())
    }

    /// True when the project differs from the last saved state.
    pub fn is_dirty(&self) -> bool {
        self.project != self.saved
    }

    /// Record the current state as saved and clear the dirty flag.
    pub fn mark_saved(&mut self) {
        self.saved = self.project.clone();
    }

    /// Number of undo steps available.
    pub fn undo_depth(&self) -> usize {
        self.undo_stack.len()
    }

    /// Number of redo steps available.
    pub fn redo_depth(&self) -> usize {
        self.redo_stack.len()
    }

    /// Validation errors of the current graph, linked to nodes, ports and parameters.
    pub fn problems(&self) -> Vec<Problem> {
        self.project
            .validate_with_registry(&active_registry())
            .into_iter()
            .map(Problem::from_error)
            .collect()
    }

    /// Validation errors of the current graph.
    pub fn validate(&self) -> Vec<GlazeError> {
        self.project.validate_with_registry(&active_registry())
    }

    /// Select a node in the current view. Selecting `None` clears the selection.
    pub fn select(&mut self, id: Option<&str>) -> Result<()> {
        if let Some(id) = id {
            if self.view_project().node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
        }
        self.selected = id.map(|s| s.to_string());
        Ok(())
    }

    /// Look up a node in the current view (top-level graph or the open group).
    pub fn node(&self, id: &str) -> Option<Node> {
        self.view_project().node(id).cloned()
    }

    /// Edits routed to the current view: the top-level graph, or the open group
    /// definition when the nested group view is active. One undo step per call.
    fn apply_view<R>(&mut self, edit: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        if let Some(gid) = self.group_view.last().cloned() {
            let mut view = self.view_project();
            let value = edit(&mut view)?;
            // Keep edits the view made to nested group definitions, but never let
            // the view's stale copy of the open definition overwrite the node and
            // connection edits made above.
            for edited in view.groups {
                if edited.id == gid {
                    continue;
                }
                if let Some(g) = self.project.groups.iter_mut().find(|g| g.id == edited.id) {
                    *g = edited;
                }
            }
            let def = self
                .project
                .groups
                .iter_mut()
                .find(|g| g.id == gid)
                .expect("open group exists");
            def.nodes = std::mem::take(&mut view.nodes);
            def.connections = std::mem::take(&mut view.connections);
            Ok(value)
        } else {
            edit(&mut self.project)
        }
    }

    fn with_graph<R>(&mut self, edit: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        let before = self.project.clone();
        match self.apply_view(edit) {
            Ok(value) => {
                self.commit_snapshot(before);
                Ok(value)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    fn checkpoint(&mut self) {
        self.undo_stack.push(self.project.clone());
        if self.undo_stack.len() > self.max_history {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    /// Push a snapshot taken before a continuous interaction (for example a canvas
    /// drag or a slider drag) onto the undo stack, but only if the project changed.
    pub fn commit_snapshot(&mut self, before: Project) {
        if before != self.project {
            self.undo_stack.push(before);
            if self.undo_stack.len() > self.max_history {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
    }

    /// Undo the last graph edit. Returns false when there is nothing to undo.
    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack
            .push(std::mem::replace(&mut self.project, prev));
        self.repair_selection();
        true
    }

    /// Redo the last undone edit. Returns false when there is nothing to redo.
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack
            .push(std::mem::replace(&mut self.project, next));
        self.repair_selection();
        true
    }

    fn repair_selection(&mut self) {
        if let Some(id) = &self.selected {
            if self.view_project().node(id).is_none() {
                self.selected = None;
            }
        }
        if let Some(id) = &self.selected_layer {
            if self.project.layer(id).is_none() {
                self.selected_layer = None;
            }
        }
    }

    /// Add a node to the current view. Fails if the id is already used or the node type is unknown.
    pub fn add_node(&mut self, node: Node) -> Result<()> {
        if node.node_type == groups::GROUP_NODE_TYPE {
            return Err(GlazeError::validation(
                "group instances are created from a node selection in the Groups panel",
            ));
        }
        if NodeLookup::get(&active_registry(), &node.node_type).is_none() {
            return Err(GlazeError::validation(format!(
                "unknown node type '{}'",
                node.node_type
            )));
        }
        if self.is_group_view() && groups::is_forbidden_group_member(&node.node_type) {
            return Err(GlazeError::validation(format!(
                "node type '{}' is an output/terminal node and cannot be inside a group definition",
                node.node_type
            )));
        }
        self.with_graph(|project| {
            if project.node(&node.id).is_some() {
                return Err(
                    GlazeError::validation(format!("node '{}' already exists", node.id))
                        .with_subject("graph"),
                );
            }
            project.nodes.push(node.clone());
            Ok(())
        })
    }

    /// Generate a unique node id for a node type in the current view (`<type>`, `<type>_2`, ...).
    pub fn unique_node_id(&self, node_type: &str) -> String {
        let view = self.view_project();
        let base = node_type.replace('-', "_");
        if view.node(&base).is_none() {
            return base;
        }
        let mut n = 2;
        loop {
            let id = format!("{base}_{n}");
            if view.node(&id).is_none() {
                return id;
            }
            n += 1;
        }
    }

    /// Remove a node and all connections that touch it in the current view. Inside a
    /// nested group view this edits the group definition, cleans exposed ports and
    /// parameters that targeted the node in every instance, and records one undo step.
    pub fn remove_node(&mut self, id: &str) -> Result<()> {
        if let Some(gid) = self.group_view.last().cloned() {
            let before = self.project.clone();
            if let Err(e) = groups::delete_node_in_group(&mut self.project, &gid, id) {
                self.project = before;
                return Err(e);
            }
            self.commit_snapshot(before);
            self.repair_selection();
            return Ok(());
        }
        self.with_graph(|project| {
            if project.node(id).is_none() {
                return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
            }
            project.nodes.retain(|n| n.id != id);
            project
                .connections
                .retain(|c| c.from_node != id && c.to_node != id);
            Ok(())
        })?;
        self.repair_selection();
        Ok(())
    }

    fn check_param_target(&self, node_id: &str, param: &str) -> Result<()> {
        let node = self
            .view_project()
            .node(node_id)
            .cloned()
            .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
        if !self
            .param_infos_for_node(node_id)
            .iter()
            .any(|p| p.name == param)
        {
            return Err(GlazeError::validation(format!(
                "node type '{}' has no parameter '{param}'",
                node.node_type
            )));
        }
        Ok(())
    }

    /// Validate one parameter value against the current node's parameter spec.
    fn validate_param_value(&self, node_id: &str, param: &str, value: &Json) -> Result<()> {
        let node = self
            .view_project()
            .node(node_id)
            .cloned()
            .ok_or_else(|| GlazeError::not_found(format!("node '{node_id}' does not exist")))?;
        if node.node_type == groups::GROUP_NODE_TYPE {
            return Ok(());
        }
        // Only curve, point-list and Bezier-handle parameters are validated on edit;
        // scalar range checks stay on the explicit Validate/save path as before.
        if glaze_core::nodes::curve_param_kind(&node.node_type, param).is_none() {
            return Ok(());
        }
        let reg = active_registry();
        let Some(lookup) = NodeLookup::get(&reg, &node.node_type) else {
            return Ok(());
        };
        let mut raw = node.params.clone();
        raw.insert(param.to_string(), value.clone());
        lookup.validate_params(node_id, &raw)?;
        Ok(())
    }

    /// Set (or add) one parameter value in the current view and record an undo checkpoint.
    /// The value is validated first against the node parameter spec (including strict
    /// curve and point-list validation), so an invalid value leaves the project unchanged.
    pub fn set_param(&mut self, node_id: &str, param: &str, value: Json) -> Result<()> {
        self.check_param_target(node_id, param)?;
        self.validate_param_value(node_id, param, &value)?;
        self.with_graph(|project| {
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.params.insert(param.to_string(), value);
            }
            Ok(())
        })
    }

    /// Set one parameter value without recording history. Used for live dragging; pair
    /// it with [`Editor::commit_snapshot`] when the interaction ends. The value is
    /// validated with the same rules as [`Editor::set_param`].
    pub fn set_param_live(&mut self, node_id: &str, param: &str, value: Json) -> Result<()> {
        self.check_param_target(node_id, param)?;
        self.validate_param_value(node_id, param, &value)?;
        self.apply_view(|project| {
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.params.insert(param.to_string(), value);
            }
            Ok(())
        })
    }

    /// Tidy the current graph view by dependency depth. Records one undo step.
    pub fn tidy_graph(&mut self) -> Result<glaze_core::graphops::TidyReport> {
        let before = self.project.clone();
        let report = match self.apply_view(|view| glaze_core::graphops::tidy_project(view)) {
            Ok(report) => report,
            Err(e) => {
                self.project = before;
                return Err(e);
            }
        };
        self.commit_snapshot(before);
        Ok(report)
    }

    /// List nodes in the current graph view that feed no output.
    pub fn unused_graph_nodes(&self) -> Result<glaze_core::graphops::UnusedReport> {
        let view = self.view_project();
        glaze_core::graphops::unused_nodes(&view)
    }

    /// Remove an explicit parameter value so the node falls back to its default.
    pub fn reset_param(&mut self, node_id: &str, param: &str) -> Result<()> {
        self.check_param_target(node_id, param)?;
        let has = self
            .view_project()
            .node(node_id)
            .map(|n| n.params.contains_key(param))
            .unwrap_or(false);
        if has {
            self.with_graph(|project| {
                if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                    node.params.remove(param);
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Change a node's display label in the current view. `None` falls back to the node id.
    pub fn set_label(&mut self, node_id: &str, label: Option<String>) -> Result<()> {
        if self.view_project().node(node_id).is_none() {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist"
            )));
        }
        self.with_graph(|project| {
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.name = label.clone().filter(|s| !s.trim().is_empty());
            }
            Ok(())
        })
    }

    /// Move a node on the editor canvas in the current view (records an undo checkpoint).
    pub fn move_node(&mut self, node_id: &str, x: f32, y: f32) -> Result<()> {
        if self.view_project().node(node_id).is_none() {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist"
            )));
        }
        if !x.is_finite() || !y.is_finite() {
            return Err(GlazeError::validation(
                "position must contain finite numbers",
            ));
        }
        self.with_graph(|project| {
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                node.position = Some([x, y]);
            }
            Ok(())
        })
    }

    /// Move a node without recording history (canvas drag in progress).
    pub fn set_node_position_live(&mut self, node_id: &str, x: f32, y: f32) {
        if x.is_finite() && y.is_finite() {
            let _ = self.apply_view(|project| {
                if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                    node.position = Some([x, y]);
                }
                Ok(())
            });
        }
    }

    /// Connect an output to an input in the current view. Replaces any existing
    /// connection into that input.
    pub fn connect(
        &mut self,
        from_node: &str,
        from_port: &str,
        to_node: &str,
        to_port: &str,
    ) -> Result<()> {
        let reg = active_registry();
        self.with_graph(|project| {
            for (id, _port) in [(from_node, from_port), (to_node, to_port)] {
                if project.node(id).is_none() {
                    return Err(GlazeError::not_found(format!("node '{id}' does not exist")));
                }
            }
            let from = project.node(from_node).unwrap();
            let to = project.node(to_node).unwrap();
            let has_out = groups::node_outputs(project, from, &reg)
                .map(|ports| ports.iter().any(|p| p.name == from_port))
                .unwrap_or(false);
            let has_in = groups::node_inputs(project, to, &reg)
                .map(|ports| ports.iter().any(|p| p.name == to_port))
                .unwrap_or(false);
            if !has_out {
                return Err(GlazeError::validation(format!(
                    "node '{from_node}' has no output '{from_port}'"
                )));
            }
            if !has_in {
                return Err(GlazeError::validation(format!(
                    "node '{to_node}' has no input '{to_port}'"
                )));
            }
            project
                .connections
                .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
            project
                .connections
                .push(Connection::new(from_node, from_port, to_node, to_port));
            Ok(())
        })
    }

    /// Remove the connection feeding an input in the current view, if one exists.
    pub fn disconnect(&mut self, to_node: &str, to_port: &str) -> Result<bool> {
        let exists = self
            .view_project()
            .connections
            .iter()
            .any(|c| c.to_node == to_node && c.to_port == to_port);
        if !exists {
            return Ok(false);
        }
        self.with_graph(|project| {
            project
                .connections
                .retain(|c| !(c.to_node == to_node && c.to_port == to_port));
            Ok(true)
        })
    }

    /// Change the preferred render resolution.
    pub fn set_resolution(&mut self, resolution: u32) -> Result<()> {
        if self.project.resolution == resolution {
            return Ok(());
        }
        self.checkpoint();
        self.project.resolution = resolution;
        Ok(())
    }

    /// Change the master seed.
    pub fn set_seed(&mut self, seed: u64) -> Result<()> {
        if self.project.seed == seed {
            return Ok(());
        }
        self.checkpoint();
        self.project.seed = seed;
        Ok(())
    }

    /// Rename the material.
    pub fn set_name(&mut self, name: &str) -> Result<()> {
        if name.trim().is_empty() {
            return Err(GlazeError::validation("name must not be empty"));
        }
        if self.project.name == name {
            return Ok(());
        }
        self.checkpoint();
        self.project.name = name.to_string();
        Ok(())
    }

    /// Parameter values currently stored on a node (defaults are not materialised).
    pub fn raw_params(&self, node_id: &str) -> Option<BTreeMap<String, Json>> {
        self.view_project().node(node_id).map(|n| n.params.clone())
    }

    // ---- Groups -------------------------------------------------------------

    /// Selected group definition, if any (used by the Groups panel).
    pub fn selected_group(&self) -> Option<&str> {
        self.selected_group.as_deref()
    }

    /// Select a group definition for exposed-port editing.
    pub fn select_group_definition(&mut self, id: Option<&str>) {
        self.selected_group = id.map(|s| s.to_string());
    }

    /// Nodes ticked for group creation in the Groups panel.
    pub fn group_selection(&self) -> &[String] {
        &self.group_selection
    }

    /// Toggle a top-level node in the group-creation selection.
    pub fn toggle_group_selection(&mut self, id: &str) {
        if let Some(pos) = self.group_selection.iter().position(|n| n == id) {
            self.group_selection.remove(pos);
        } else if self.project.node(id).is_some() {
            self.group_selection.push(id.to_string());
        }
    }

    /// Replace the group-creation selection.
    pub fn select_many_for_group(&mut self, ids: &[String]) {
        self.group_selection = ids
            .iter()
            .filter(|id| self.project.node(id).is_some())
            .cloned()
            .collect();
    }

    pub fn clear_group_selection(&mut self) {
        self.group_selection.clear();
    }

    /// Effective selection for creating a group: the Groups panel selection, or the
    /// single selected node when the multi-selection is empty.
    pub fn effective_group_selection(&self) -> Vec<String> {
        if !self.group_selection.is_empty() {
            return self.group_selection.clone();
        }
        self.selected.iter().cloned().collect()
    }

    /// Create a group from the current selection, replacing those nodes with one
    /// group instance. Records one undo step and selects the new instance.
    pub fn create_group_from_selection(&mut self, name: &str) -> Result<groups::CreateGroupResult> {
        let selected = self.effective_group_selection();
        let before = self.project.clone();
        let result = match self.group_view.last().cloned() {
            Some(parent) => {
                groups::create_group_in_definition(&mut self.project, &parent, &selected, name)
            }
            None => groups::create_group(&mut self.project, &selected, name),
        };
        match result {
            Ok(result) => {
                self.commit_snapshot(before);
                self.selected = Some(result.node_id.clone());
                self.selected_group = Some(result.group_id.clone());
                self.selected_layer = None;
                self.group_selection.clear();
                Ok(result)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Collapse an explicit list of nodes into one group as a single undo step.
    /// Works in the top-level graph or inside the open nested group view.
    pub fn collapse_nodes_to_group(
        &mut self,
        selected: &[String],
        name: &str,
    ) -> Result<groups::CreateGroupResult> {
        let before = self.project.clone();
        let result = match self.group_view.last().cloned() {
            Some(parent) => {
                groups::create_group_in_definition(&mut self.project, &parent, selected, name)
            }
            None => groups::create_group(&mut self.project, selected, name),
        };
        match result {
            Ok(result) => {
                self.commit_snapshot(before);
                self.selected = Some(result.node_id.clone());
                self.selected_group = Some(result.group_id.clone());
                self.selected_layer = None;
                self.group_selection.clear();
                Ok(result)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Rename a group definition as one undo step (works from any view).
    pub fn rename_group_definition(
        &mut self,
        group_id: &str,
        name: &str,
        description: Option<&str>,
    ) -> Result<()> {
        let before = self.project.clone();
        match groups::rename_group(&mut self.project, group_id, name, description) {
            Ok(()) => {
                self.commit_snapshot(before);
                Ok(())
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Move an exposed port of a group definition to a new index as one undo step.
    pub fn reorder_exposed_port_for(
        &mut self,
        group_id: &str,
        is_input: bool,
        exposed_name: &str,
        new_index: usize,
    ) -> Result<()> {
        let before = self.project.clone();
        match groups::reorder_exposed_ports(
            &mut self.project,
            group_id,
            is_input,
            exposed_name,
            new_index,
        ) {
            Ok(()) => {
                self.commit_snapshot(before);
                Ok(())
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Dissolve a group definition: flatten its instances and remove the definition
    /// as one undo step.
    pub fn dissolve_group_definition(&mut self, group_id: &str) -> Result<Vec<String>> {
        let before = self.project.clone();
        match groups::dissolve_group(&mut self.project, group_id) {
            Ok(ids) => {
                self.commit_snapshot(before);
                self.selected = ids.first().cloned();
                self.selected_layer = None;
                self.selected_group = None;
                self.group_view.clear();
                Ok(ids)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Ungroup a top-level group instance, recording one undo step.
    pub fn ungroup_node(&mut self, node_id: &str) -> Result<Vec<String>> {
        let before = self.project.clone();
        match groups::ungroup(&mut self.project, node_id) {
            Ok(ids) => {
                self.commit_snapshot(before);
                self.selected = ids.first().cloned();
                self.selected_layer = None;
                self.selected_group = None;
                self.group_view.clear();
                Ok(ids)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Flatten a group instance into plain nodes (nested groups included), recording one undo step.
    pub fn flatten_group_node(&mut self, node_id: &str) -> Result<Vec<String>> {
        let before = self.project.clone();
        match groups::flatten_group(&mut self.project, node_id) {
            Ok(ids) => {
                self.commit_snapshot(before);
                self.selected = ids.first().cloned();
                self.selected_layer = None;
                self.selected_group = None;
                self.group_view.clear();
                Ok(ids)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Apply an installed pack node preset to the selected node, recording one undo step.
    pub fn apply_node_preset(
        &mut self,
        pack: &glaze_core::packs::InstalledPack,
        preset_id: &str,
    ) -> Result<String> {
        let Some(node_id) = self.selected.clone() else {
            return Err(GlazeError::validation(
                "select a node before applying a node preset",
            ));
        };
        let before = self.project.clone();
        match glaze_core::packs::apply_node_preset(&mut self.project, pack, preset_id, &node_id) {
            Ok(()) => {
                self.commit_snapshot(before);
                Ok(node_id)
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Insert a group preset from an installed pack as a new group instance, recording one undo step.
    pub fn insert_group_preset(
        &mut self,
        pack: &glaze_core::packs::InstalledPack,
        preset_id: &str,
    ) -> Result<(String, String)> {
        let before = self.project.clone();
        match glaze_core::packs::insert_group_preset(&mut self.project, pack, preset_id, None) {
            Ok((group_id, node_id)) => {
                self.commit_snapshot(before);
                self.selected = Some(node_id.clone());
                self.selected_group = Some(group_id.clone());
                self.selected_layer = None;
                Ok((group_id, node_id))
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    /// Internal input/output ports of a group definition and their exposure state.
    pub fn group_internal_ports(&self, group_id: &str) -> Vec<InternalGroupPort> {
        let reg = active_registry();
        let Some(def) = self.project.groups.iter().find(|g| g.id == group_id) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        for node in &def.nodes {
            if let Some(inputs) = groups::node_inputs(&self.project, node, &reg) {
                for p in inputs {
                    let exposed_as = def
                        .inputs
                        .iter()
                        .find(|gp| gp.node == node.id && gp.port == p.name)
                        .map(|gp| gp.name.clone());
                    out.push(InternalGroupPort {
                        is_input: true,
                        node: node.id.clone(),
                        port: p.name,
                        ty: p.ty,
                        exposed_as,
                    });
                }
            }
            if let Some(outputs) = groups::node_outputs(&self.project, node, &reg) {
                for p in outputs {
                    let exposed_as = def
                        .outputs
                        .iter()
                        .find(|gp| gp.node == node.id && gp.port == p.name)
                        .map(|gp| gp.name.clone());
                    out.push(InternalGroupPort {
                        is_input: false,
                        node: node.id.clone(),
                        port: p.name,
                        ty: p.ty,
                        exposed_as,
                    });
                }
            }
        }
        out
    }

    /// Replace exposed input/output ports of a group definition.
    pub fn set_exposed_ports_for(
        &mut self,
        group_id: &str,
        inputs: Vec<GroupPort>,
        outputs: Vec<GroupPort>,
    ) -> Result<()> {
        let before = self.project.clone();
        match groups::set_exposed_ports(&mut self.project, group_id, inputs, outputs) {
            Ok(()) => {
                self.commit_snapshot(before);
                Ok(())
            }
            Err(e) => {
                self.project = before;
                Err(e)
            }
        }
    }

    fn unique_exposed_name(used: &[String], base: &str, node: &str) -> String {
        let clean = |s: &str| -> String {
            let mut out: String = s
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if out.is_empty() || !out.chars().next().unwrap().is_ascii_alphabetic() {
                out.insert_str(0, "p_");
            }
            out
        };
        let mut base = clean(base);
        if base.len() > 56 {
            base.truncate(56);
        }
        if !used.iter().any(|u| u == &base) {
            return base;
        }
        let with_node = clean(&format!("{node}_{base}"));
        if !used.iter().any(|u| u == &with_node) {
            return with_node;
        }
        let mut i = 2;
        loop {
            let candidate = format!("{with_node}_{i}");
            if !used.iter().any(|u| u == &candidate) {
                return candidate;
            }
            i += 1;
        }
    }

    /// Expose or hide one internal port on a group definition. Newly exposed ports get
    /// a deterministic unique name; hiding an exposed port removes it.
    pub fn toggle_exposed_port(
        &mut self,
        group_id: &str,
        is_input: bool,
        node: &str,
        port: &str,
    ) -> Result<Option<String>> {
        let Some(def) = self
            .project
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .cloned()
        else {
            return Err(GlazeError::not_found(format!(
                "group '{group_id}' does not exist"
            )));
        };
        let mut inputs = def.inputs.clone();
        let mut outputs = def.outputs.clone();
        let list = if is_input { &mut inputs } else { &mut outputs };
        if let Some(pos) = list
            .iter()
            .position(|gp| gp.node == node && gp.port == port)
        {
            list.remove(pos);
            self.set_exposed_ports_for(group_id, inputs, outputs)?;
            return Ok(None);
        }
        let used: Vec<String> = list.iter().map(|gp| gp.name.clone()).collect();
        let name = Self::unique_exposed_name(&used, port, node);
        list.push(GroupPort::new(name.clone(), node, port));
        self.set_exposed_ports_for(group_id, inputs, outputs)?;
        Ok(Some(name))
    }

    /// Remove an exposed port by its exposed name.
    pub fn remove_exposed_port(
        &mut self,
        group_id: &str,
        is_input: bool,
        exposed_name: &str,
    ) -> Result<()> {
        let Some(def) = self
            .project
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .cloned()
        else {
            return Err(GlazeError::not_found(format!(
                "group '{group_id}' does not exist"
            )));
        };
        let mut inputs = def.inputs.clone();
        let mut outputs = def.outputs.clone();
        let list = if is_input { &mut inputs } else { &mut outputs };
        list.retain(|gp| gp.name != exposed_name);
        self.set_exposed_ports_for(group_id, inputs, outputs)
    }

    /// Rename an exposed port.
    pub fn rename_exposed_port(
        &mut self,
        group_id: &str,
        is_input: bool,
        old_name: &str,
        new_name: &str,
    ) -> Result<()> {
        let Some(def) = self
            .project
            .groups
            .iter()
            .find(|g| g.id == group_id)
            .cloned()
        else {
            return Err(GlazeError::not_found(format!(
                "group '{group_id}' does not exist"
            )));
        };
        let mut inputs = def.inputs.clone();
        let mut outputs = def.outputs.clone();
        let list = if is_input { &mut inputs } else { &mut outputs };
        let Some(gp) = list.iter_mut().find(|gp| gp.name == old_name) else {
            return Err(GlazeError::not_found(format!(
                "group '{}' has no exposed {} '{}'",
                def.name,
                if is_input { "input" } else { "output" },
                old_name
            )));
        };
        gp.name = new_name.trim().to_string();
        self.set_exposed_ports_for(group_id, inputs, outputs)
    }

    /// Open the nested view of a group node (or of a group definition by id).
    pub fn open_group_node(&mut self, node_id: &str) -> Result<()> {
        // Resolve the node in the current view so a group instance inside an
        // already-open group definition can be entered too (nested groups).
        let view = self.view_project();
        let Some(node) = view.node(node_id) else {
            return Err(GlazeError::not_found(format!(
                "node '{node_id}' does not exist"
            )));
        };
        if node.node_type != groups::GROUP_NODE_TYPE {
            return Err(GlazeError::validation(format!(
                "node '{node_id}' is not a group node"
            )));
        }
        let gid = node
            .group
            .clone()
            .ok_or_else(|| GlazeError::validation("group node has no group reference"))?;
        if !self.project.groups.iter().any(|g| g.id == gid) {
            return Err(GlazeError::not_found(format!(
                "group '{gid}' does not exist"
            )));
        }
        self.group_view.push(gid.clone());
        self.selected_group = Some(gid);
        self.selected = Some(node_id.to_string());
        Ok(())
    }

    /// Open a group definition directly in the nested view.
    pub fn open_group_definition(&mut self, group_id: &str) -> Result<()> {
        if !self.project.groups.iter().any(|g| g.id == group_id) {
            return Err(GlazeError::not_found(format!(
                "group '{group_id}' does not exist"
            )));
        }
        self.group_view.push(group_id.to_string());
        self.selected_group = Some(group_id.to_string());
        self.selected = None;
        Ok(())
    }

    /// Leave one nested group view level.
    pub fn back_group_view(&mut self) -> bool {
        if self.group_view.pop().is_some() {
            self.selected_group = self
                .group_view
                .last()
                .cloned()
                .or_else(|| self.selected_group.clone());
            true
        } else {
            false
        }
    }

    pub fn close_group_view(&mut self) {
        self.group_view.clear();
    }

    pub fn group_view_stack(&self) -> &[String] {
        &self.group_view
    }

    pub fn is_group_view(&self) -> bool {
        !self.group_view.is_empty()
    }

    /// Project used by the canvas: top-level graph, or the internal subgraph of the
    /// innermost open group. Nested group nodes keep resolving their ports against
    /// the retained group definitions.
    pub fn view_project(&self) -> Project {
        let Some(gid) = self.group_view.last() else {
            return self.project.clone();
        };
        let mut view = self.project.clone();
        if let Some(def) = self.project.groups.iter().find(|g| &g.id == gid) {
            view.nodes = def.nodes.clone();
            view.connections = def.connections.clone();
            view.layers.clear();
        } else {
            view.nodes.clear();
            view.connections.clear();
            view.layers.clear();
        }
        view
    }

    fn resolve_exposed_param(
        &self,
        def: &groups::Group,
        name: &str,
        depth: usize,
    ) -> Option<ParamInfo> {
        if depth > 16 {
            return None;
        }
        let reg = active_registry();
        let gp = def.params.iter().find(|p| p.name == name)?;
        let target = def.nodes.iter().find(|n| n.id == gp.node)?;
        if target.node_type == groups::GROUP_NODE_TYPE {
            let nested = target
                .group
                .as_deref()
                .and_then(|gid| self.project.groups.iter().find(|g| g.id == gid))?;
            return self.resolve_exposed_param(nested, &gp.param, depth + 1);
        }
        let lookup = NodeLookup::get(&reg, &target.node_type)?;
        lookup.params().into_iter().find(|p| p.name == gp.param)
    }

    /// Parameter metadata for any node type (built-in, plugin, or exposed group param).
    pub fn param_info_for_node(&self, node_id: &str, param: &str) -> Option<ParamInfo> {
        let reg = active_registry();
        let node = self.view_project().node(node_id).cloned()?;
        if node.node_type == groups::GROUP_NODE_TYPE {
            let gid = node.group.as_deref()?;
            let def = self.project.groups.iter().find(|g| g.id == gid)?;
            return self.resolve_exposed_param(def, param, 0);
        }
        let lookup = NodeLookup::get(&reg, &node.node_type)?;
        lookup.params().into_iter().find(|p| p.name == param)
    }

    /// All user-editable parameters of a node (including plugin and group params).
    pub fn param_infos_for_node(&self, node_id: &str) -> Vec<ParamInfo> {
        let reg = active_registry();
        let Some(node) = self.view_project().node(node_id).cloned() else {
            return Vec::new();
        };
        if node.node_type == groups::GROUP_NODE_TYPE {
            let Some(def) = node
                .group
                .as_deref()
                .and_then(|gid| self.project.groups.iter().find(|g| g.id == gid))
            else {
                return Vec::new();
            };
            return def
                .params
                .iter()
                .filter_map(|gp| {
                    let mut info = self.resolve_exposed_param(def, &gp.name, 0)?;
                    info.name = gp.name.clone();
                    Some(info)
                })
                .collect();
        }
        NodeLookup::get(&reg, &node.node_type)
            .map(|l| l.params())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glaze_core::presets::starter_project;
    use serde_json::json;

    #[test]
    fn curve_drag_live_edits_commit_as_one_undo_step() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.mutate_project(|p| {
            p.add_node(Node::new("ramp", "curve_gradient"));
            Ok(())
        })
        .unwrap();
        ed.mark_saved();
        let depth = ed.undo_depth();
        let before = ed.project().clone();
        // Simulate a drag: several live edits followed by one snapshot commit.
        ed.set_param_live("ramp", "curve", json!("0,0;0.5,0.5;1,1"))
            .unwrap();
        ed.set_param_live("ramp", "curve", json!("0,0;0.25,0.2;0.75,0.8;1,1"))
            .unwrap();
        ed.set_param_live("ramp", "curve", json!("0,0;0.25,0.35;0.75,0.8;1,1"))
            .unwrap();
        ed.commit_snapshot(before.clone());
        assert_eq!(ed.undo_depth(), depth + 1, "one undo step per completed drag");
        assert!(ed.is_dirty());
        assert!(ed.undo());
        assert_eq!(ed.project(), &before);
        assert!(!ed.is_dirty());
    }

    #[test]
    fn editor_rejects_strict_curve_validation_errors() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.mutate_project(|p| {
            p.add_node(Node::new("ramp", "curve_gradient"));
            Ok(())
        })
        .unwrap();
        let before = ed.project().clone();
        for bad in [
            "0,0;1,1;0.5,0.5",
            "0,0;0.5,0.5;0.5,0.8;1,1",
            "0,0",
            "0,0;0.5,1.4;1,1",
        ] {
            let err = ed
                .set_param("ramp", "curve", json!(bad))
                .expect_err("bad curve must be rejected");
            assert!(err.message.contains("index") || err.message.contains("two points"), "{err}");
            assert_eq!(ed.project(), &before, "invalid edit leaves the project unchanged");
        }
    }

    #[test]
    fn undo_redo_and_dirty_tracking() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert!(!ed.is_dirty());
        ed.set_param("roughness_value", "value", json!(0.4))
            .unwrap();
        assert!(ed.is_dirty());
        assert_eq!(ed.undo_depth(), 1);
        ed.undo();
        assert!(!ed.is_dirty());
        assert_eq!(ed.redo_depth(), 1);
        ed.redo();
        assert!(ed.is_dirty());
        assert_eq!(
            ed.raw_params("roughness_value").unwrap()["value"],
            json!(0.4)
        );
        ed.mark_saved();
        assert!(!ed.is_dirty());
    }

    #[test]
    fn history_covers_node_parameter_and_group_edits() {
        let mut ed = Editor::new(starter_project("Starter", 64));
        assert_eq!(ed.undo_depth(), 0);
        ed.add_node(Node::new("history_probe", "uniform").with_param("value", 0.25))
            .unwrap();
        assert_eq!(ed.undo_depth(), 1, "node edit adds one history step");
        ed.set_param("history_probe", "value", json!(0.75)).unwrap();
        assert_eq!(ed.undo_depth(), 2, "parameter edit adds one history step");
        ed.connect("history_probe", "out", "material", "metallic")
            .unwrap();
        assert_eq!(ed.undo_depth(), 3, "connection edit adds one history step");
        ed.select_many_for_group(&["height_noise".into(), "base_color".into()]);
        let created = ed.create_group_from_selection("History Group").unwrap();
        assert_eq!(ed.undo_depth(), 4, "group edit adds one history step");
        assert!(ed.project().groups.iter().any(|g| g.id == created.group_id));

        // Undo unwinds the group, connection, parameter and node edits in order.
        assert!(ed.undo());
        assert!(ed.project().groups.is_empty());
        assert!(ed.project().node("history_probe").is_some());
        assert_eq!(ed.undo_depth(), 3);
        assert_eq!(ed.redo_depth(), 1);
        assert!(ed.undo());
        assert_eq!(
            ed.raw_params("history_probe").unwrap()["value"],
            json!(0.75),
            "undo of the connection keeps the newer parameter value"
        );
        assert!(ed.undo());
        assert_eq!(
            ed.raw_params("history_probe").unwrap()["value"],
            json!(0.25),
            "undo restores the parameter value"
        );
        assert!(ed.project().node("history_probe").is_some());
        assert!(ed.undo());
        assert!(ed.project().node("history_probe").is_none());
        assert_eq!(ed.undo_depth(), 0);
        assert_eq!(ed.redo_depth(), 4);
        for _ in 0..4 {
            assert!(ed.redo());
        }
        assert_eq!(ed.undo_depth(), 4);
        assert!(ed.project().groups.iter().any(|g| g.id == created.group_id));
        assert_eq!(
            ed.raw_params("history_probe").unwrap()["value"],
            json!(0.75)
        );
    }

    #[test]
    fn edits_validate_and_connect_replaces_input() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert!(ed.validate().is_empty());
        ed.add_node(Node::new("extra", "uniform").with_param("value", 0.2))
            .unwrap();
        ed.connect("extra", "out", "material", "roughness").unwrap();
        assert_eq!(
            ed.project()
                .connections
                .iter()
                .filter(|c| c.to_node == "material" && c.to_port == "roughness")
                .count(),
            1
        );
        assert!(ed.validate().is_empty());
        ed.disconnect("material", "roughness").unwrap();
        assert!(
            !ed.validate().is_empty(),
            "missing roughness must fail validation"
        );
        ed.undo();
        assert!(ed.validate().is_empty());
        ed.undo();
        assert_eq!(ed.project().node("extra").is_some(), true);
        assert!(ed.remove_node("extra").is_ok());
        assert!(ed.select(Some("extra")).is_err());
    }

    #[test]
    fn duplicate_or_unknown_edits_are_rejected_without_history() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        let before = ed.undo_depth();
        assert!(ed.add_node(Node::new("material", "uniform")).is_err());
        assert!(ed.add_node(Node::new("x", "not_a_node")).is_err());
        assert!(ed.set_param("missing", "value", json!(1)).is_err());
        assert_eq!(ed.undo_depth(), before);
    }

    #[test]
    fn problems_link_validation_errors_to_nodes_ports_and_params() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.disconnect("material", "roughness").unwrap();
        let problems = ed.problems();
        let missing = problems
            .iter()
            .find(|p| p.error.message.contains("missing input 'roughness'"))
            .expect("missing roughness problem");
        assert_eq!(missing.node.as_deref(), Some("material"));
        assert_eq!(missing.port.as_deref(), Some("roughness"));
        assert!(missing.has_location());
        assert!(missing.one_line().contains("material.roughness"));

        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.set_param("roughness_value", "value", json!(9.0))
            .unwrap();
        let problems = ed.problems();
        let range = problems
            .iter()
            .find(|p| p.error.message.contains("outside the allowed range"))
            .expect("range problem");
        assert_eq!(range.node.as_deref(), Some("roughness_value"));
        assert_eq!(range.param.as_deref(), Some("value"));

        let mut ed = Editor::new(starter_project("Starter", 128));
        ed.add_node(Node::new("badport", "uniform")).unwrap();
        ed.connect("badport", "out", "material", "ao").unwrap();
        // Force a bogus connection entry to check validation location.
        let mut project = ed.project().clone();
        project
            .connections
            .push(Connection::new("badport", "nope", "material", "base_color"));
        let ed = Editor::new(project);
        let problems = ed.problems();
        let port = problems
            .iter()
            .find(|p| p.error.message.contains("has no output port 'nope'"))
            .expect("bad output port problem");
        assert_eq!(port.node.as_deref(), Some("badport"));
        assert_eq!(port.port.as_deref(), Some("nope"));
    }

    #[test]
    fn move_node_and_live_commit_coalesce_history() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        let before = ed.project().clone();
        ed.set_node_position_live("material", 10.0, 20.0);
        ed.set_node_position_live("material", 30.0, 40.0);
        assert_eq!(ed.undo_depth(), 0);
        ed.commit_snapshot(before);
        assert_eq!(ed.undo_depth(), 1);
        assert_eq!(
            ed.project().node("material").unwrap().position,
            Some([30.0, 40.0])
        );
        ed.undo();
        assert_eq!(ed.project().node("material").unwrap().position, None);
        assert!(ed.move_node("material", 5.0, 6.0).is_ok());
        assert_eq!(ed.undo_depth(), 1);
        assert!(ed.move_node("material", f32::NAN, 0.0).is_err());
    }

    #[test]
    fn group_panel_api_creates_edits_opens_and_ungroups() {
        let mut ed = Editor::new(starter_project("Starter", 64));
        ed.select_many_for_group(&["height_noise".into(), "base_color".into()]);
        let created = ed.create_group_from_selection("Height Base").unwrap();
        assert_eq!(created.group_id, "height_base");
        assert!(ed.project().node("height_noise").is_none());
        assert_eq!(ed.selected(), Some(created.node_id.as_str()));
        assert_eq!(ed.selected_group(), Some("height_base"));
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        let undo_after_create = ed.undo_depth();
        assert_eq!(undo_after_create, 1);

        // Internal ports list includes the group's boundary ports and can be toggled.
        let ports = ed.group_internal_ports(&created.group_id);
        assert!(ports.iter().any(|p| !p.is_input && p.port == "out"));
        let out_port = ports
            .iter()
            .find(|p| !p.is_input && p.exposed_as.is_some())
            .unwrap();
        assert!(out_port.exposed_as.is_some());
        // Expose an already exposed port toggles it off, then on again.
        let old_exposed = out_port.exposed_as.clone().unwrap();
        let hidden = ed
            .toggle_exposed_port(&created.group_id, false, &out_port.node, &out_port.port)
            .unwrap();
        assert!(hidden.is_none());
        assert!(!ed
            .project()
            .groups
            .iter()
            .find(|g| g.id == created.group_id)
            .unwrap()
            .outputs
            .iter()
            .any(|p| p.node == out_port.node && p.port == out_port.port));
        let _ = old_exposed;
        let shown = ed
            .toggle_exposed_port(&created.group_id, false, &out_port.node, &out_port.port)
            .unwrap();
        assert!(shown.is_some());
        // Rename exposed port and reject an invalid name without corrupting the graph.
        let old_name = shown.unwrap();
        ed.rename_exposed_port(&created.group_id, false, &old_name, "height_out")
            .unwrap();
        assert!(ed
            .project()
            .groups
            .iter()
            .find(|g| g.id == created.group_id)
            .unwrap()
            .outputs
            .iter()
            .any(|p| p.name == "height_out"));
        let before_groups = ed.project().groups.clone();
        let err = ed
            .rename_exposed_port(&created.group_id, false, "height_out", "bad name!")
            .unwrap_err();
        assert!(
            err.message.contains("invalid") || err.message.contains("exposed"),
            "{}",
            err.message
        );
        assert_eq!(
            ed.project().groups,
            before_groups,
            "failed rename must roll back"
        );

        // Group parameter metadata comes from the internal target node.
        let infos = ed.param_infos_for_node(&created.node_id);
        // Reuse the stone_base preset group to test exposed parameters and nested view.
        let mut terrain =
            Editor::new(glaze_core::presets::load_preset("terrain_material").unwrap());
        terrain.select(Some("lower_stone")).unwrap();
        terrain.select_group_definition(Some("stone_base"));
        assert!(!terrain.group_internal_ports("stone_base").is_empty());
        terrain.open_group_node("lower_stone").unwrap();
        assert!(terrain.is_group_view());
        let view = terrain.view_project();
        assert!(view.nodes.iter().any(|n| n.id == "bricks"));
        assert!(view.nodes.iter().all(|n| n.node_type != "group"));
        assert!(terrain.back_group_view());
        assert!(!terrain.is_group_view());
        // Ungroup round trip on a group created from starter nodes.
        let mut plain = Editor::new(starter_project("Starter", 64));
        plain.select_many_for_group(&["height_noise".into(), "base_color".into()]);
        let c = plain.create_group_from_selection("Height Base").unwrap();
        let moved = plain.ungroup_node(&c.node_id).unwrap();
        assert_eq!(moved.len(), 2);
        assert!(plain.validate().is_empty(), "{:?}", plain.validate());
        assert!(plain.project().groups.is_empty());
        let _ = infos;
    }

    #[test]
    fn nested_group_view_and_flatten_record_undo() {
        let mut ed = Editor::new(starter_project("Nested Groups", 64));
        ed.select_many_for_group(&["height_noise".to_string(), "base_color".to_string()]);
        let inner = ed.create_group_from_selection("Height Base").unwrap();
        ed.select_many_for_group(&[inner.node_id.clone(), "roughness_value".to_string()]);
        let outer = ed.create_group_from_selection("Outer Stack").unwrap();

        // Enter the outer group, then the nested inner group instance, then leave both.
        ed.open_group_node(&outer.node_id).unwrap();
        assert!(ed.is_group_view());
        let outer_view = ed.view_project();
        assert!(outer_view
            .nodes
            .iter()
            .any(|n| n.node_type == groups::GROUP_NODE_TYPE));
        let nested_instance = outer_view
            .nodes
            .iter()
            .find(|n| n.node_type == groups::GROUP_NODE_TYPE)
            .map(|n| n.id.clone())
            .unwrap();
        ed.open_group_node(&nested_instance).unwrap();
        let inner_view = ed.view_project();
        assert!(inner_view
            .nodes
            .iter()
            .all(|n| n.node_type != groups::GROUP_NODE_TYPE));
        assert!(ed.back_group_view());
        assert!(ed.back_group_view());
        assert!(!ed.is_group_view());

        // Flatten the outer instance recursively into plain nodes with one undo step.
        let undo_before = ed.undo_depth();
        let plain = ed.flatten_group_node(&outer.node_id).unwrap();
        assert!(plain.len() >= 2, "{plain:?}");
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        assert!(ed
            .project()
            .nodes
            .iter()
            .all(|n| n.node_type != groups::GROUP_NODE_TYPE));
        assert!(ed.project().groups.is_empty());
        assert_eq!(ed.undo_depth(), undo_before + 1);
        assert!(ed.undo());
        assert!(ed.project().node(&outer.node_id).is_some());
    }

    #[test]
    fn pack_node_preset_applies_to_selected_node_with_undo() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-pack-library");
        let _ = std::fs::remove_dir_all(&dir);
        let pack = glaze_core::packs::install_bundled_pack(&dir).unwrap();
        let mut ed = Editor::new(glaze_core::presets::load_preset("brick_wall").unwrap());
        let bricks = ed
            .project()
            .nodes
            .iter()
            .find(|n| n.node_type == "bricks")
            .map(|n| n.id.clone())
            .expect("brick_wall has bricks");
        ed.select(Some(&bricks)).unwrap();
        let applied = ed.apply_node_preset(&pack, "shallow_bricks").unwrap();
        assert_eq!(applied, bricks);
        assert_eq!(
            ed.project().node(&bricks).unwrap().params.get("rows"),
            Some(&json!(6))
        );
        assert!(ed.is_dirty());
        assert!(ed.undo());
        assert_ne!(
            ed.project().node(&bricks).unwrap().params.get("rows"),
            Some(&json!(6))
        );
        // Wrong node type fails cleanly and leaves the project unchanged.
        ed.select(Some("basecolor")).unwrap();
        assert!(ed.apply_node_preset(&pack, "fine_value_noise").is_err());
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        // Insert a group preset from the same pack with one undo step.
        let undo_before = ed.undo_depth();
        let (gid, nid) = ed.insert_group_preset(&pack, "stone_base").unwrap();
        assert_eq!(gid, "stone_base");
        assert!(ed.project().node(&nid).is_some());
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        assert_eq!(ed.undo_depth(), undo_before + 1);
        assert!(ed.undo());
        assert!(ed.project().node(&nid).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn plugin_node_can_be_added_edited_and_grouped_in_editor() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
        let reg = glaze_core::plugins::set_active_registry(
            glaze_core::plugins::PluginRegistry::load_dir(&dir),
        );
        assert!(reg.node("plugin_checker_tile").is_some());
        let mut ed = Editor::new(starter_project("Plugin Test", 64));
        let mut node = Node::new("checker", "plugin_checker_tile").with_param("cells", 5);
        node.position = Some([100.0, 100.0]);
        ed.add_node(node).unwrap();
        assert!(ed
            .param_infos_for_node("checker")
            .iter()
            .any(|p| p.name == "cells"));
        assert_eq!(
            ed.param_info_for_node("checker", "cells")
                .unwrap()
                .type_name,
            "int"
        );
        // Unknown plugin params are rejected and bad values are reported by validation.
        assert!(ed.set_param("checker", "nope", json!(1)).is_err());
        ed.set_param("checker", "cells", json!(99)).unwrap();
        assert!(ed
            .validate()
            .iter()
            .any(|e| e.message.contains("outside the allowed range")));
        ed.set_param("checker", "cells", json!(4)).unwrap();
        // Plugin node renders a dynamic layout and can be wired into the graph.
        let project = ed.project();
        let checker = project.node("checker").unwrap();
        let size = crate::canvas::node_size_for_node(project, checker, &reg);
        assert!(size.y > crate::canvas::HEADER_H);
        ed.connect("checker", "height", "material", "height")
            .unwrap();
        ed.connect("checker", "height", "material", "base_color")
            .unwrap();
        assert!(
            ed.validate()
                .iter()
                .all(|e| !e.message.contains("plugin_checker_tile")
                    && !e.message.contains("checker")),
            "{:?}",
            ed.validate()
        );
    }

    #[test]
    fn flatten_layers_editor_action_is_one_undo_step_with_identical_maps() {
        for (preset, use_mask) in [("painted_metal", true), ("layered_stone_wall", false)] {
            let mut ed = Editor::new(glaze_core::presets::load_preset(preset).unwrap());
            let layer_id = ed.add_layer().unwrap();
            ed.set_layer_mode(&layer_id, "overlay").unwrap();
            ed.set_layer_opacity(&layer_id, 0.55).unwrap();
            if use_mask {
                ed.set_layer_mask(&layer_id, Some(PortRef::new("paint_mask", "out")))
                    .unwrap();
            }
            let live = ed.project().clone();
            let undo_before = ed.undo_depth();
            let report = ed.flatten_layers().unwrap();
            assert_eq!(ed.undo_depth(), undo_before + 1, "flatten is one undo step");
            assert_eq!(report.node_id, ed.selected().unwrap());
            assert_eq!(ed.selected_layer(), None, "layer selection is cleared");
            assert_eq!(ed.project().nodes.len(), 1);
            assert_eq!(ed.project().nodes[0].node_type, "baked_material");
            assert!(ed.project().layers.is_empty());
            assert!(ed.is_dirty());
            assert!(ed.validate().is_empty(), "{:?}", ed.validate());
            let flat = ed.project().clone();
            for size in [64usize, 128] {
                let a = glaze_core::eval::evaluate_auto(&live, Some(size)).unwrap();
                let b = glaze_core::eval::evaluate_auto(&flat, Some(size)).unwrap();
                for key in glaze_core::MAP_KEYS {
                    let am = a.material.map(key).expect("live map");
                    let bm = b.material.map(key).expect("flattened map");
                    let ap = glaze_core::export::encode_png(am, 8, true).unwrap();
                    let bp = glaze_core::export::encode_png(bm, 8, true).unwrap();
                    assert_eq!(ap, bp, "{preset} {size}px map {key} must be byte-identical");
                }
            }
            // One undo restores the complete live stack, layer list and selection.
            assert!(ed.undo());
            assert_eq!(ed.project(), &live);
            assert_eq!(ed.undo_depth(), undo_before);
            // Redo returns the single baked material node.
            assert!(ed.redo());
            assert_eq!(ed.project().nodes.len(), 1);
            assert_eq!(ed.project().nodes[0].node_type, "baked_material");
        }
    }

    #[test]
    fn unique_node_id_and_replace_project_reset_state() {
        let mut ed = Editor::new(starter_project("Starter", 128));
        assert_eq!(ed.unique_node_id("uniform"), "uniform");
        ed.add_node(Node::new("uniform", "uniform")).unwrap();
        assert_eq!(ed.unique_node_id("uniform"), "uniform_2");
        ed.select(Some("uniform")).unwrap();
        ed.replace_project(starter_project("Other", 64));
        assert!(!ed.is_dirty());
        assert_eq!(ed.selected(), None);
        assert_eq!(ed.undo_depth(), 0);
    }

    fn maps_equal(a: &glaze_core::graph::Project, b: &glaze_core::graph::Project, size: usize) -> bool {
        let ea = glaze_core::eval::evaluate_auto(a, Some(size)).unwrap();
        let eb = glaze_core::eval::evaluate_auto(b, Some(size)).unwrap();
        for key in glaze_core::MAP_KEYS {
            let ia = ea.material.map(key).unwrap();
            let ib = eb.material.map(key).unwrap();
            if glaze_core::export::encode_png(ia, 8, true).unwrap()
                != glaze_core::export::encode_png(ib, 8, true).unwrap()
            {
                return false;
            }
        }
        true
    }

    fn expanded_instance_png(
        project: &glaze_core::graph::Project,
        top_node: &str,
        input: &str,
        size: usize,
    ) -> Vec<u8> {
        let expanded = glaze_core::groups::expand_groups(project).unwrap();
        let conn = expanded
            .connections
            .iter()
            .find(|c| c.to_node == top_node && c.to_port == input)
            .unwrap_or_else(|| panic!("expanded connection into {top_node}.{input}"));
        let ev = glaze_core::eval::evaluate_auto(&expanded, Some(size)).unwrap();
        let image = ev
            .outputs
            .get(&(conn.from_node.clone(), conn.from_port.clone()))
            .unwrap_or_else(|| panic!("expanded output {}.{}", conn.from_node, conn.from_port));
        glaze_core::export::encode_png(image, 8, true).unwrap()
    }

    #[test]
    fn nested_group_definition_edit_changes_all_instances_and_undo_restores() {
        // Two instances of one definition with identical parameters change identically.
        let mut ed = Editor::new(glaze_core::presets::load_preset("terrain_material").unwrap());
        for inst in ["lower_stone", "upper_stone"] {
            for param in ["rows", "gap", "variation", "tone"] {
                ed.reset_param(inst, param).unwrap();
            }
        }
        ed.mark_saved();
        let baseline = ed.project().clone();
        let lower_before = expanded_instance_png(&baseline, "color", "a", 64);
        let upper_before = expanded_instance_png(&baseline, "color", "b", 64);
        ed.open_group_node("lower_stone").unwrap();
        let depth = ed.undo_depth();
        let uid = ed.unique_node_id("uniform");
        ed.add_node(Node::new(&uid, "uniform").with_param("value", 0.25))
            .unwrap();
        assert_eq!(ed.undo_depth(), depth + 1, "add node is one undo step");
        assert!(ed
            .project()
            .nodes
            .iter()
            .all(|n| n.id != uid), "add edits the definition, not the top-level graph");
        assert!(ed
            .project()
            .groups
            .iter()
            .find(|g| g.id == "stone_base")
            .unwrap()
            .nodes
            .iter()
            .any(|n| n.id == uid));
        ed.disconnect("height", "b").unwrap();
        ed.connect(&uid, "out", "height", "b").unwrap();
        assert_eq!(ed.undo_depth(), depth + 3, "disconnect and connect are one step each");
        let edited = ed.project().clone();
        let lower_after = expanded_instance_png(&edited, "color", "a", 64);
        let upper_after = expanded_instance_png(&edited, "color", "b", 64);
        assert_ne!(lower_before, lower_after, "the definition edit changes the first instance");
        assert_ne!(upper_before, upper_after, "the same definition edit changes the second instance");
        // Both instances expand from the same edited definition, so their graph
        // structure matches: the same node set and the same wire into height.b.
        let ex_before = glaze_core::groups::expand_groups(&baseline).unwrap();
        let ex_after = glaze_core::groups::expand_groups(&edited).unwrap();
        assert_eq!(
            ex_after.nodes.len(),
            ex_before.nodes.len() + 2,
            "one new internal node per instance"
        );
        assert_eq!(ex_after.connections.len(), ex_before.connections.len(), "same wire count");
        let edited_uniforms = |p: &glaze_core::graph::Project| {
            p.nodes
                .iter()
                .filter(|n| {
                    n.node_type == "uniform"
                        && n.params.get("value") == Some(&json!(0.25))
                })
                .count()
        };
        assert_eq!(edited_uniforms(&ex_before), 0);
        assert_eq!(edited_uniforms(&ex_after), 2, "both instances carry the new node");
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        // Group flatten still matches the edited project byte for byte.
        let mut flat = edited.clone();
        let ids = glaze_core::groups::flatten_group(&mut flat, "lower_stone").unwrap();
        assert!(!ids.is_empty());
        let ids2 = glaze_core::groups::flatten_group(&mut flat, "upper_stone").unwrap();
        assert!(!ids2.is_empty());
        assert!(maps_equal(&edited, &flat, 64));
        // Undo each edit back to the untouched baseline.
        assert!(ed.undo());
        assert!(ed.undo());
        assert!(ed.undo());
        assert_eq!(ed.project(), &baseline);
        assert_eq!(ed.undo_depth(), depth);
        assert!(!ed.is_dirty());
    }

    #[test]
    fn nested_group_free_form_edits_keep_overrides_validate_and_undo() {
        let mut ed = Editor::new(glaze_core::presets::load_preset("terrain_material").unwrap());
        // A per-instance override must survive every definition edit.
        ed.set_param("lower_stone", "rows", json!(11)).unwrap();
        let baseline = ed.project().clone();
        assert_eq!(
            ed.project().node("lower_stone").unwrap().params.get("rows"),
            Some(&json!(11))
        );
        assert_eq!(
            ed.project().node("upper_stone").unwrap().params.get("rows"),
            Some(&json!(5)),
            "upper_stone keeps its own rows override"
        );
        ed.open_group_node("lower_stone").unwrap();
        let depth = ed.undo_depth();
        let check_override = |ed: &Editor| {
            assert_eq!(
                ed.project().node("lower_stone").unwrap().params.get("rows"),
                Some(&json!(11)),
                "lower_stone override survives"
            );
            assert_eq!(
                ed.project().node("upper_stone").unwrap().params.get("rows"),
                Some(&json!(5)),
                "upper_stone override survives"
            );
            assert_eq!(
                ed.project().node("upper_stone").unwrap().params.get("gap"),
                Some(&json!(0.1)),
                "every other override survives too"
            );
        };
        // Move: changes the definition position, does not change rendered maps.
        ed.move_node("grain", 900.0, 640.0).unwrap();
        assert_eq!(ed.undo_depth(), depth + 1);
        assert_eq!(ed.node("grain").unwrap().position, Some([900.0, 640.0]));
        check_override(&ed);
        let moved = ed.project().clone();
        assert!(maps_equal(&baseline, &moved, 64), "moving a node keeps maps identical");
        assert!(ed.undo());
        assert_eq!(ed.project(), &baseline);
        // Disconnect then reconnect a different source: both are single undo steps.
        assert!(ed.disconnect("height", "b").unwrap());
        assert_eq!(ed.undo_depth(), depth + 1);
        assert!(ed
            .view_project()
            .connections
            .iter()
            .all(|c| !(c.to_node == "height" && c.to_port == "b")));
        check_override(&ed);
        assert!(ed.undo());
        assert_eq!(ed.project(), &baseline);
        let uid = ed.unique_node_id("uniform");
        ed.add_node(Node::new(&uid, "uniform").with_param("value", 0.8))
            .unwrap();
        ed.connect(&uid, "out", "height", "b").unwrap();
        assert_eq!(ed.undo_depth(), depth + 2);
        check_override(&ed);
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        assert!(!maps_equal(&baseline, ed.project(), 64));
        // Delete the now-unused internal node: one undo step, strict definition stays valid.
        let before_delete = ed.project().clone();
        ed.remove_node("grain").unwrap();
        assert_eq!(ed.undo_depth(), depth + 3, "delete node is one undo step");
        assert!(ed.node("grain").is_none());
        check_override(&ed);
        assert!(ed.validate().is_empty(), "{:?}", ed.validate());
        assert!(maps_equal(&before_delete, ed.project(), 64), "deleting an unused node keeps maps identical");
        assert!(ed.undo());
        assert_eq!(ed.project(), &before_delete);
        // A group definition cannot receive terminal material nodes.
        let before_bad = ed.project().clone();
        let bad_depth = ed.undo_depth();
        assert!(ed.add_node(Node::new("bad_material", "material")).is_err());
        assert_eq!(ed.undo_depth(), bad_depth);
        assert_eq!(ed.project(), &before_bad);
        // Deleting an exposed interface node cleans exposed ports and parent wires
        // while leaving the group definitions valid; undo restores everything.
        let before_rough = ed.project().clone();
        ed.remove_node("rough").unwrap();
        assert!(!ed
            .project()
            .groups
            .iter()
            .find(|g| g.id == "stone_base")
            .unwrap()
            .outputs
            .iter()
            .any(|p| p.node == "rough"));
        assert!(
            glaze_core::groups::validate_groups(
                ed.project(),
                &glaze_core::plugins::active_registry()
            )
            .is_empty(),
            "definitions stay valid after deleting an exposed node"
        );
        check_override(&ed);
        assert!(ed.undo());
        assert_eq!(ed.project(), &before_rough);
        check_override(&ed);
    }

    #[test]
    fn flatten_stack_editor_action_is_one_undo_step_with_counts_and_identical_maps() {
        for preset in ["painted_metal", "layered_stone_wall"] {
            let mut ed = Editor::new(glaze_core::presets::load_preset(preset).unwrap());
            let live = ed.project().clone();
            let depth = ed.undo_depth();
            let report = ed.flatten_stack().unwrap();
            assert_eq!(ed.undo_depth(), depth + 1, "{preset}: flatten stack is one undo step");
            assert_eq!(ed.selected(), Some(report.material_node_id.as_str()));
            assert_eq!(ed.last_flatten_report().map(|r| r.nodes_after), Some(report.nodes_after));
            assert!(ed.project().layers.is_empty());
            assert!(ed
                .project()
                .nodes
                .iter()
                .any(|n| n.node_type == "layer_blend"));
            assert!(ed.project().nodes.iter().all(|n| n.node_type != "baked_material"));
            assert!(ed.validate().is_empty(), "{:?}", ed.validate());
            let flat = ed.project().clone();
            for size in [64usize, 128] {
                assert!(maps_equal(&live, &flat, size), "{preset} {size}px maps identical");
            }
            assert!(ed.undo());
            assert_eq!(ed.project(), &live);
            assert_eq!(ed.undo_depth(), depth);
            assert!(ed.redo());
            assert_eq!(ed.project(), &flat);
        }
    }
}
