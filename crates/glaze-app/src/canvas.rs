//! Node canvas: pan and zoom, node placement, selection and connection editing.
//!
//! Positions live on [`glaze_core::graph::Node::position`] and are saved with the
//! project. The helpers here are pure (world/screen transforms, layout and hit tests)
//! so they can be unit tested headless; [`show`] draws the canvas with egui and maps
//! pointer input onto [`crate::Editor`] edits with undo support.

use crate::Editor;
use crate::Problem;
use eframe::egui;
use egui::{Align2, Color32, FontId, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};
use glaze_core::graph::{Node, Project};
use glaze_core::groups;
use glaze_core::nodes::{DataType, NodeCategory, NodeSpec};
use glaze_core::plugins::{active_registry, NodeLookup, PluginRegistry};

/// Node width in world units.
pub const NODE_WIDTH: f32 = 192.0;
/// Height of the coloured title bar in world units.
pub const HEADER_H: f32 = 26.0;
/// Vertical distance between port rows in world units.
pub const PORT_ROW_H: f32 = 20.0;
/// Top offset of the first port row below the header.
pub const PORTS_TOP: f32 = 12.0;
/// Port hit radius in screen pixels.
pub const PORT_HIT_RADIUS: f32 = 9.0;

/// An in-progress connection drag.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingLink {
    pub node: String,
    pub port: String,
    /// True when dragging from an output towards an input.
    pub is_output: bool,
}

#[derive(Debug, Clone)]
struct DragNode {
    id: String,
    before: Project,
    offset: Vec2,
}

/// Persistent canvas view state (pan, zoom, interaction state).
#[derive(Debug, Clone)]
pub struct CanvasState {
    /// Screen-space pan offset from the canvas top-left corner.
    pub pan: Vec2,
    /// Zoom factor (screen pixels per world unit).
    pub zoom: f32,
    /// Set to request a fit-to-graph on the next frame.
    pub fit_requested: bool,
    fit_done: bool,
    pub pending: Option<PendingLink>,
    dragging: Option<DragNode>,
    panning: bool,
    /// Highlighted port from the error list (`node`, `port`).
    pub focus_port: Option<(String, String)>,
    /// Size of the canvas rect from the last frame.
    pub last_size: Vec2,
    /// Last interaction message (for the status bar).
    pub message: Option<String>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            pan: Vec2::new(16.0, 16.0),
            zoom: 0.85,
            fit_requested: true,
            fit_done: false,
            pending: None,
            dragging: None,
            panning: false,
            focus_port: None,
            last_size: Vec2::new(640.0, 480.0),
            message: None,
        }
    }
}

impl CanvasState {
    /// Request that the next frame fits the whole graph into the canvas.
    pub fn request_fit(&mut self) {
        self.fit_requested = true;
    }

    /// Centre the view on a node (used by the error list "Locate" action).
    pub fn center_on(&mut self, node_pos: [f32; 2], size: Vec2) {
        let center_world = Vec2::new(node_pos[0], node_pos[1]) + size * 0.5;
        self.pan = self.last_size * 0.5 - center_world * self.zoom;
        self.fit_requested = false;
        self.fit_done = true;
    }
}

/// Node body size in world units for a port count.
pub fn node_size_for_ports(inputs: usize, outputs: usize) -> Vec2 {
    node_size_for_ports_with_preview(inputs, outputs, 0.0)
}

/// Node body size in world units for a port count, with an optional square
/// canvas preview area below the port rows (v3.7.0).
pub fn node_size_for_ports_with_preview(inputs: usize, outputs: usize, preview_px: f32) -> Vec2 {
    let rows = inputs.max(outputs).max(1) as f32;
    let preview = if preview_px > 0.0 {
        preview_px.min(NODE_WIDTH - 16.0) + 12.0
    } else {
        0.0
    };
    Vec2::new(
        NODE_WIDTH,
        HEADER_H + PORTS_TOP + rows * PORT_ROW_H + 8.0 + preview,
    )
}

/// Node body size in world units for a node spec.
pub fn node_size(spec: &NodeSpec) -> Vec2 {
    node_size_for_ports(spec.inputs.len(), spec.outputs.len())
}

/// Node body size for any node (built-in, plugin, or group) using dynamic port lookup.
pub fn node_size_for_node(project: &Project, node: &Node, reg: &PluginRegistry) -> Vec2 {
    match groups::node_ports(project, node, reg) {
        Some((inputs, outputs)) => node_size_for_ports(inputs.len(), outputs.len()),
        None => Vec2::new(NODE_WIDTH, HEADER_H + PORTS_TOP + PORT_ROW_H + 8.0),
    }
}

/// Position of input port `index` relative to the node's top-left corner.
pub fn input_port_offset(index: usize) -> Vec2 {
    Vec2::new(0.0, HEADER_H + PORTS_TOP + index as f32 * PORT_ROW_H)
}

/// Position of output port `index` relative to the node's top-left corner.
pub fn output_port_offset(index: usize) -> Vec2 {
    Vec2::new(NODE_WIDTH, HEADER_H + PORTS_TOP + index as f32 * PORT_ROW_H)
}

/// World to screen transform for a canvas with top-left `origin`.
pub fn world_to_screen(world: Vec2, origin: Pos2, pan: Vec2, zoom: f32) -> Pos2 {
    origin + pan + world * zoom
}

/// Screen to world transform for a canvas with top-left `origin`.
pub fn screen_to_world(screen: Pos2, origin: Pos2, pan: Vec2, zoom: f32) -> Vec2 {
    (screen - origin - pan) / zoom
}

/// Deterministic fallback grid positions for nodes without a stored position.
pub fn auto_positions(project: &Project) -> Vec<(String, [f32; 2])> {
    project
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| {
            let fallback = [40.0 + (i % 4) as f32 * 270.0, 40.0 + (i / 4) as f32 * 190.0];
            (n.id.clone(), n.position.unwrap_or(fallback))
        })
        .collect()
}

/// Effective position of a node (stored position, or its auto-layout fallback).
pub fn node_position(project: &Project, id: &str) -> Option<[f32; 2]> {
    auto_positions(project)
        .into_iter()
        .find(|(nid, _)| nid == id)
        .map(|(_, p)| p)
}

/// Port colour by data type, using Primer foreground roles.
pub fn port_color(pal: &crate::primer::Palette, ty: DataType) -> Color32 {
    match ty {
        DataType::Gray => pal.fg_muted,
        DataType::Color => pal.fg_attention,
    }
}

/// Check that an output type can feed an input type (gray can feed color).
pub fn ports_compatible(from: DataType, to: DataType) -> bool {
    from == to || (from == DataType::Gray && to == DataType::Color)
}

struct Layout {
    id: String,
    label: String,
    node_type: String,
    category: NodeCategory,
    size: Vec2,
    pos: Vec2,
    input_types: Vec<(String, DataType, bool)>,
    output_types: Vec<(String, DataType)>,
    is_group: bool,
    is_plugin: bool,
}

#[allow(dead_code)]
fn build_layouts(project: &Project) -> Vec<Layout> {
    build_layouts_with_preview(project, 0.0)
}

fn build_layouts_with_preview(project: &Project, preview_px: f32) -> Vec<Layout> {
    let reg = active_registry();
    let positions = auto_positions(project);
    project
        .nodes
        .iter()
        .zip(positions)
        .filter_map(|(node, (_, pos))| {
            let (inputs, outputs, category, is_group, is_plugin, sub_type) =
                if node.node_type == groups::GROUP_NODE_TYPE {
                    let (ins, outs) = groups::node_ports(project, node, &reg)?;
                    let gid = node.group.clone().unwrap_or_default();
                    (
                        ins,
                        outs,
                        NodeCategory::Operation,
                        true,
                        false,
                        format!("group: {gid}"),
                    )
                } else {
                    let lookup = NodeLookup::get(&reg, &node.node_type)?;
                    let sub_type = match &lookup {
                        NodeLookup::Builtin(_) => node.node_type.clone(),
                        NodeLookup::Plugin(p) => format!("plugin: {}", p.plugin_id),
                    };
                    (
                        lookup.inputs(),
                        lookup.outputs(),
                        lookup.category(),
                        false,
                        lookup.is_plugin(),
                        sub_type,
                    )
                };
            Some(Layout {
                id: node.id.clone(),
                label: node.label().to_string(),
                node_type: sub_type,
                category,
                size: node_size_for_ports_with_preview(inputs.len(), outputs.len(), preview_px),
                pos: Vec2::new(pos[0], pos[1]),
                input_types: inputs
                    .iter()
                    .map(|p| (p.name.clone(), p.ty, p.optional))
                    .collect(),
                output_types: outputs.iter().map(|p| (p.name.clone(), p.ty)).collect(),
                is_group,
                is_plugin,
            })
        })
        .collect()
}

/// Find which node/port (if any) is under `pointer` in screen space.
fn hit_port(
    layouts: &[Layout],
    origin: Pos2,
    pan: Vec2,
    zoom: f32,
    pointer: Pos2,
) -> Option<(String, String, bool, DataType)> {
    let radius = PORT_HIT_RADIUS.max(6.0 * zoom);
    for layout in layouts.iter().rev() {
        for (i, (name, ty, _)) in layout.input_types.iter().enumerate() {
            let world = layout.pos + input_port_offset(i);
            let p = world_to_screen(world, origin, pan, zoom);
            if p.distance(pointer) <= radius {
                return Some((layout.id.clone(), name.to_string(), false, *ty));
            }
        }
        for (i, (name, ty)) in layout.output_types.iter().enumerate() {
            let world = layout.pos + output_port_offset(i);
            let p = world_to_screen(world, origin, pan, zoom);
            if p.distance(pointer) <= radius {
                return Some((layout.id.clone(), name.to_string(), true, *ty));
            }
        }
    }
    None
}

fn hit_node(
    layouts: &[Layout],
    origin: Pos2,
    pan: Vec2,
    zoom: f32,
    pointer: Pos2,
) -> Option<String> {
    for layout in layouts.iter().rev() {
        let min = world_to_screen(layout.pos, origin, pan, zoom);
        let rect = Rect::from_min_size(min, layout.size * zoom);
        if rect.contains(pointer) {
            return Some(layout.id.clone());
        }
    }
    None
}

fn bezier_points(p0: Pos2, p3: Pos2, zoom: f32) -> [Pos2; 4] {
    let dx = (p3.x - p0.x).abs().clamp(36.0, 160.0) * zoom.max(0.5);
    let c1 = Pos2::new(p0.x + dx, p0.y);
    let c2 = Pos2::new(p3.x - dx, p3.y);
    [p0, c1, c2, p3]
}

fn node_screen_rect(layout: &Layout, origin: Pos2, pan: Vec2, zoom: f32) -> Rect {
    let min = world_to_screen(layout.pos, origin, pan, zoom);
    Rect::from_min_size(min, layout.size * zoom)
}

fn port_screen_pos(
    project: &Project,
    layouts: &[Layout],
    node_id: &str,
    port: &str,
    is_output: bool,
    origin: Pos2,
    pan: Vec2,
    zoom: f32,
) -> Option<Pos2> {
    let layout = layouts.iter().find(|l| l.id == node_id)?;
    let _ = project;
    if is_output {
        let i = layout.output_types.iter().position(|(n, _)| n == port)?;
        Some(world_to_screen(
            layout.pos + output_port_offset(i),
            origin,
            pan,
            zoom,
        ))
    } else {
        let i = layout.input_types.iter().position(|(n, _, _)| n == port)?;
        Some(world_to_screen(
            layout.pos + input_port_offset(i),
            origin,
            pan,
            zoom,
        ))
    }
}

fn fit_view(layouts: &[Layout], state: &mut CanvasState, rect: Rect) {
    if layouts.is_empty() {
        state.pan = Vec2::new(24.0, 24.0);
        state.zoom = 1.0;
        state.fit_done = true;
        state.fit_requested = false;
        return;
    }
    let mut min = Vec2::new(f32::INFINITY, f32::INFINITY);
    let mut max = Vec2::new(f32::NEG_INFINITY, f32::NEG_INFINITY);
    for l in layouts {
        min.x = min.x.min(l.pos.x);
        min.y = min.y.min(l.pos.y);
        max.x = max.x.max(l.pos.x + l.size.x);
        max.y = max.y.max(l.pos.y + l.size.y);
    }
    let bbox = (max - min).max(Vec2::new(1.0, 1.0));
    let avail = (rect.size() - Vec2::new(48.0, 48.0)).max(Vec2::new(80.0, 80.0));
    let zoom = (avail.x / bbox.x).min(avail.y / bbox.y).clamp(0.3, 1.15);
    state.zoom = zoom;
    let center_world = (min + max) * 0.5;
    let center_screen = rect.size() * 0.5;
    state.pan = center_screen - center_world * zoom;
    state.fit_done = true;
    state.fit_requested = false;
}

/// Draw the node canvas and handle pan, zoom, node dragging, selection and connection
/// editing. Returns the canvas response.
pub fn show(
    ui: &mut Ui,
    editor: &mut Editor,
    state: &mut CanvasState,
    problems: &[Problem],
    previews: Option<&crate::node_previews::CanvasPreviews>,
    preview_px: f32,
) -> Response {
    let viewing = editor.is_group_view();
    let project = editor.view_project();
    let layouts = build_layouts_with_preview(&project, preview_px);

    let (response, painter) = ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
    let rect = response.rect;
    state.last_size = rect.size();
    let origin = rect.min;
    let painter = painter.with_clip_rect(rect);

    if state.fit_requested || !state.fit_done {
        fit_view(&layouts, state, rect);
    }

    // ---- Input: zoom ------------------------------------------------------------
    if response.hovered() {
        let scroll = ui.input(|i| i.raw_scroll_delta.y);
        if scroll.abs() > 0.01 {
            if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                let world = screen_to_world(pointer, origin, state.pan, state.zoom);
                let new_zoom = (state.zoom * (scroll * 0.0015).exp()).clamp(0.25, 2.6);
                state.zoom = new_zoom;
                state.pan = pointer - origin - world * new_zoom;
                state.fit_requested = false;
                state.fit_done = true;
            }
        }
    }

    let pointer = ui.input(|i| i.pointer.latest_pos());
    let pointer_in_canvas = pointer.filter(|p| rect.contains(*p));
    let hovered_port =
        pointer_in_canvas.and_then(|p| hit_port(&layouts, origin, state.pan, state.zoom, p));

    // ---- Input: press -----------------------------------------------------------
    let primary_pressed = ui.input(|i| i.pointer.primary_pressed());
    let secondary_pressed = ui.input(|i| i.pointer.secondary_pressed());
    if !viewing && response.double_clicked() {
        if let Some(p) = pointer_in_canvas {
            if let Some(node_id) = hit_node(&layouts, origin, state.pan, state.zoom, p) {
                let is_group = editor
                    .project()
                    .node(&node_id)
                    .map(|n| n.node_type == groups::GROUP_NODE_TYPE)
                    .unwrap_or(false);
                if is_group && editor.open_group_node(&node_id).is_ok() {
                    state.request_fit();
                }
            }
        }
    }
    if !viewing {
        if let Some(p) = pointer_in_canvas {
            if primary_pressed {
                if let Some((node_id, port, is_output, _ty)) = hovered_port.clone() {
                    let _ = editor.select(Some(&node_id));
                    if is_output {
                        state.dragging = None;
                        state.panning = false;
                        state.pending = Some(PendingLink {
                            node: node_id,
                            port,
                            is_output: true,
                        });
                    } else if let Some(conn) = project.input_connection(&node_id, &port).cloned() {
                        // Detach the existing connection and pick it up from its source output.
                        let _ = editor.disconnect(&node_id, &port);
                        state.dragging = None;
                        state.panning = false;
                        state.pending = Some(PendingLink {
                            node: conn.from_node,
                            port: conn.from_port,
                            is_output: true,
                        });
                    } else {
                        state.dragging = None;
                        state.panning = false;
                        state.pending = Some(PendingLink {
                            node: node_id,
                            port,
                            is_output: false,
                        });
                    }
                } else if let Some(node_id) = hit_node(&layouts, origin, state.pan, state.zoom, p) {
                    let _ = editor.select(Some(&node_id));
                    let world = screen_to_world(p, origin, state.pan, state.zoom);
                    let node_pos = layouts
                        .iter()
                        .find(|l| l.id == node_id)
                        .map(|l| l.pos)
                        .unwrap_or_default();
                    state.pending = None;
                    state.panning = false;
                    state.dragging = Some(DragNode {
                        id: node_id,
                        before: project.clone(),
                        offset: world - node_pos,
                    });
                } else {
                    state.pending = None;
                    state.dragging = None;
                    state.panning = true;
                }
            }
            if secondary_pressed {
                if let Some((node_id, port, is_output, _)) = hovered_port.clone() {
                    if !is_output {
                        match editor.disconnect(&node_id, &port) {
                            Ok(true) => {
                                state.message = Some(format!("Disconnected {node_id}.{port}"))
                            }
                            Ok(false) => {}
                            Err(e) => state.message = Some(e.one_line()),
                        }
                    }
                }
            }
        }
    }

    // ---- Input: drag ------------------------------------------------------------
    if !viewing {
        if let Some(drag_id) = state.dragging.as_ref().map(|d| d.id.clone()) {
            if ui.input(|i| i.pointer.primary_down()) {
                if let Some(p) = pointer {
                    let world = screen_to_world(p, origin, state.pan, state.zoom);
                    if let Some(drag) = state.dragging.as_ref() {
                        let x = world.x - drag.offset.x;
                        let y = world.y - drag.offset.y;
                        editor.set_node_position_live(&drag_id, x, y);
                    }
                }
            } else if let Some(drag) = state.dragging.take() {
                editor.commit_snapshot(drag.before);
            }
        }

        let middle_drag = response.dragged_by(egui::PointerButton::Middle);
        if middle_drag
            || (state.panning
                && response.dragged()
                && state.dragging.is_none()
                && state.pending.is_none())
        {
            state.pan += response.drag_delta();
            state.fit_requested = false;
            state.fit_done = true;
        }

        // ---- Input: release ---------------------------------------------------------
        let primary_released = ui.input(|i| i.pointer.primary_released());
        if primary_released {
            state.panning = false;
            if let Some(pending) = state.pending.take() {
                if let Some((target_node, target_port, target_is_output, target_ty)) =
                    hovered_port.clone()
                {
                    let result = if pending.is_output && !target_is_output {
                        connect_checked(
                            editor,
                            &project,
                            &pending.node,
                            &pending.port,
                            &target_node,
                            &target_port,
                            target_ty,
                        )
                    } else if !pending.is_output && target_is_output {
                        connect_checked(
                            editor,
                            &project,
                            &target_node,
                            &target_port,
                            &pending.node,
                            &pending.port,
                            target_ty,
                        )
                    } else {
                        Ok(())
                    };
                    match result {
                        Ok(()) => {
                            state.message = Some(format!(
                                "Connected {}.{} -> {}.{}",
                                pending.node, pending.port, target_node, target_port
                            ));
                        }
                        Err(e) => state.message = Some(e.one_line()),
                    }
                }
            }
        }

        // Click on empty background clears the selection.
        if response.clicked() && state.dragging.is_none() && state.pending.is_none() {
            if let Some(p) = response.interact_pointer_pos() {
                if hit_node(&layouts, origin, state.pan, state.zoom, p).is_none()
                    && hit_port(&layouts, origin, state.pan, state.zoom, p).is_none()
                {
                    let _ = editor.select(None);
                    state.focus_port = None;
                }
            }
        }
    }

    // ---- Paint ------------------------------------------------------------------
    let pal = crate::primer::palette(ui.ctx());
    let zoom = state.zoom;
    painter.rect_filled(rect, 0.0, pal.canvas_bg);

    // Subtle world grid.
    let grid_step = if zoom < 0.6 { 80.0 } else { 48.0 };
    let world_min = screen_to_world(rect.min, origin, state.pan, zoom);
    let world_max = screen_to_world(rect.max, origin, state.pan, zoom);
    let grid_color = pal.canvas_grid;
    let mut gx = (world_min.x / grid_step).floor() * grid_step;
    let mut guard = 0;
    while gx <= world_max.x && guard < 300 {
        let x = world_to_screen(Vec2::new(gx, 0.0), origin, state.pan, zoom).x;
        painter.line_segment(
            [Pos2::new(x, rect.top()), Pos2::new(x, rect.bottom())],
            Stroke::new(1.0_f32, grid_color),
        );
        gx += grid_step;
        guard += 1;
    }
    let mut gy = (world_min.y / grid_step).floor() * grid_step;
    guard = 0;
    while gy <= world_max.y && guard < 300 {
        let y = world_to_screen(Vec2::new(0.0, gy), origin, state.pan, zoom).y;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(1.0_f32, grid_color),
        );
        gy += grid_step;
        guard += 1;
    }

    let error_nodes: Vec<&str> = problems.iter().filter_map(|p| p.node.as_deref()).collect();
    let error_ports: Vec<(String, String)> = problems
        .iter()
        .filter_map(|p| match (&p.node, &p.port) {
            (Some(n), Some(port)) => Some((n.clone(), port.clone())),
            _ => None,
        })
        .collect();

    // Connections.
    let wire = pal.wire;
    for c in &project.connections {
        let (Some(p0), Some(p3)) = (
            port_screen_pos(
                &project,
                &layouts,
                &c.from_node,
                &c.from_port,
                true,
                origin,
                state.pan,
                zoom,
            ),
            port_screen_pos(
                &project, &layouts, &c.to_node, &c.to_port, false, origin, state.pan, zoom,
            ),
        ) else {
            continue;
        };
        let stroke = Stroke::new((1.9 * zoom).clamp(1.3, 3.0), wire);
        painter.add(egui::Shape::CubicBezier(
            egui::epaint::CubicBezierShape::from_points_stroke(
                bezier_points(p0, p3, zoom),
                false,
                Color32::TRANSPARENT,
                stroke,
            ),
        ));
    }

    // Pending connection.
    if let Some(pending) = &state.pending {
        if let (Some(p0), Some(p1)) = (
            port_screen_pos(
                &project,
                &layouts,
                &pending.node,
                &pending.port,
                pending.is_output,
                origin,
                state.pan,
                zoom,
            ),
            pointer,
        ) {
            let (a, b) = if pending.is_output {
                (p0, p1)
            } else {
                (p1, p0)
            };
            let stroke = Stroke::new((2.2 * zoom).clamp(1.5, 3.2), pal.wire_pending);
            painter.add(egui::Shape::CubicBezier(
                egui::epaint::CubicBezierShape::from_points_stroke(
                    bezier_points(a, b, zoom),
                    false,
                    Color32::TRANSPARENT,
                    stroke,
                ),
            ));
        }
    }

    // Nodes.
    let selected = editor.selected().map(|s| s.to_string());
    for layout in &layouts {
        let r = node_screen_rect(layout, origin, state.pan, zoom);
        let has_error = error_nodes.contains(&layout.id.as_str());
        let is_selected = selected.as_deref() == Some(layout.id.as_str());
        let rounding = (6.0 * zoom).clamp(3.0, 8.0);
        let category_fg = if layout.is_group {
            pal.fg_attention
        } else if layout.is_plugin {
            pal.fg_success
        } else {
            crate::primer::category_color(&pal, layout.category)
        };
        let header_color = if layout.is_group {
            pal.bg_attention_muted
        } else if layout.is_plugin {
            pal.bg_success_muted
        } else {
            crate::primer::tint(
                pal.node_header,
                category_fg,
                if pal.theme.is_dark() { 0.24 } else { 0.12 },
            )
        };
        painter.rect_filled(r, rounding, pal.node_bg);
        // Header.
        let header_h = HEADER_H * zoom;
        let header_rect = Rect::from_min_size(r.min, Vec2::new(r.width(), header_h));
        painter.rect_filled(header_rect, rounding, header_color);
        painter.rect_filled(
            Rect::from_min_size(
                Pos2::new(r.left(), r.top() + header_h * 0.5),
                Vec2::new(r.width(), header_h * 0.5),
            ),
            0.0,
            header_color,
        );
        // Category accent stripe on top of the header.
        painter.rect_filled(
            Rect::from_min_size(
                r.min + Vec2::new(0.0, 0.0),
                Vec2::new(r.width(), (3.0 * zoom).clamp(2.0, 4.0)),
            ),
            rounding,
            category_fg,
        );

        let border = if has_error {
            Stroke::new(2.0_f32.max(1.0 * zoom), pal.node_error)
        } else if is_selected {
            Stroke::new(2.0_f32.max(1.0 * zoom), pal.node_selected)
        } else {
            Stroke::new(1.0_f32, pal.node_border)
        };
        painter.rect_stroke(r, rounding, border);

        if zoom > 0.4 {
            let title_size = (11.5 * zoom).clamp(8.0, 15.0);
            let sub_size = (9.0 * zoom).clamp(7.0, 12.0);
            let title_pos = Pos2::new(r.left() + 8.0 * zoom, r.top() + header_h * 0.5 + 1.0);
            painter
                .with_clip_rect(header_rect.intersect(painter.clip_rect()))
                .text(
                    title_pos,
                    Align2::LEFT_CENTER,
                    &layout.label,
                    FontId::new(title_size, crate::primer::semibold_family()),
                    pal.fg_default,
                );
            let sub_pos = Pos2::new(r.left() + 8.0 * zoom, r.top() + header_h + 5.0 * zoom);
            painter
                .with_clip_rect(r.intersect(painter.clip_rect()))
                .text(
                    sub_pos,
                    Align2::LEFT_TOP,
                    &layout.node_type,
                    FontId::monospace(sub_size),
                    pal.fg_muted,
                );
            if has_error {
                painter
                    .with_clip_rect(header_rect.intersect(painter.clip_rect()))
                    .text(
                        Pos2::new(r.right() - 7.0 * zoom, r.top() + header_h * 0.5 + 1.0),
                        Align2::RIGHT_CENTER,
                        "ERROR",
                        FontId::new(
                            (8.4 * zoom).clamp(6.5, 11.0),
                            crate::primer::semibold_family(),
                        ),
                        pal.node_error,
                    );
            } else if layout.is_group || layout.is_plugin {
                let badge = if layout.is_group { "GROUP" } else { "PLUGIN" };
                painter
                    .with_clip_rect(header_rect.intersect(painter.clip_rect()))
                    .text(
                        Pos2::new(r.right() - 7.0 * zoom, r.top() + header_h * 0.5 + 1.0),
                        Align2::RIGHT_CENTER,
                        badge,
                        FontId::new(
                            (7.8 * zoom).clamp(6.0, 10.5),
                            crate::primer::semibold_family(),
                        ),
                        category_fg,
                    );
            }
        }

        // Ports.
        let radius = (5.2 * zoom).clamp(3.2, 7.5);
        for (i, (name, ty, _optional)) in layout.input_types.iter().enumerate() {
            let world = layout.pos + input_port_offset(i);
            let p = world_to_screen(world, origin, state.pan, zoom);
            let connected = project.input_connection(&layout.id, name).is_some();
            let color = port_color(&pal, *ty);
            if connected {
                painter.circle_filled(p, radius, color);
            } else {
                painter.circle_filled(p, radius, pal.node_bg);
                painter.circle_stroke(p, radius, Stroke::new(1.4_f32, color));
            }
            let focused = state
                .focus_port
                .as_ref()
                .map(|(n, port)| n == &layout.id && port == name)
                .unwrap_or(false)
                || error_ports
                    .iter()
                    .any(|(n, port)| n == &layout.id && port == name);
            if focused {
                painter.circle_stroke(p, radius + 3.0, Stroke::new(2.0_f32, pal.node_error));
            }
            if zoom > 0.55 {
                let label_size = (8.6 * zoom).clamp(7.0, 11.5);
                painter
                    .with_clip_rect(r.intersect(painter.clip_rect()))
                    .text(
                        Pos2::new(p.x + 9.0 * zoom, p.y),
                        Align2::LEFT_CENTER,
                        name,
                        FontId::proportional(label_size),
                        pal.fg_default,
                    );
            }
        }
        for (i, (name, ty)) in layout.output_types.iter().enumerate() {
            let world = layout.pos + output_port_offset(i);
            let p = world_to_screen(world, origin, state.pan, zoom);
            let color = port_color(&pal, *ty);
            painter.circle_filled(p, radius, color);
            let focused = state
                .focus_port
                .as_ref()
                .map(|(n, port)| n == &layout.id && port == name)
                .unwrap_or(false)
                || error_ports
                    .iter()
                    .any(|(n, port)| n == &layout.id && port == name);
            if focused {
                painter.circle_stroke(p, radius + 3.0, Stroke::new(2.0_f32, pal.node_error));
            }
            if zoom > 0.55 {
                let label_size = (8.6 * zoom).clamp(7.0, 11.5);
                painter
                    .with_clip_rect(r.intersect(painter.clip_rect()))
                    .text(
                        Pos2::new(p.x - 9.0 * zoom, p.y),
                        Align2::RIGHT_CENTER,
                        name,
                        FontId::proportional(label_size),
                        pal.fg_default,
                    );
            }
        }
    }

    // Node previews (v3.7.0). Each card draws its main output, or a clear
    // loading, error, no-output or disabled placeholder.
    if let Some(previews) = previews {
        if preview_px > 0.0 {
            use crate::node_previews::NodePreviewStatus;
            for layout in &layouts {
                let r = node_screen_rect(layout, origin, state.pan, zoom);
                let rows = layout.input_types.len().max(layout.output_types.len()).max(1) as f32;
                let body_top = HEADER_H + PORTS_TOP + rows * PORT_ROW_H + 8.0;
                let pv = preview_px.min(NODE_WIDTH - 16.0);
                let side = pv * zoom;
                if side < 4.0 {
                    continue;
                }
                let area = Rect::from_min_size(
                    Pos2::new(
                        r.left() + (r.width() - side) * 0.5,
                        r.top() + body_top * zoom,
                    ),
                    Vec2::new(side, side),
                );
                let area = area.intersect(r);
                let status = previews.status_of(&layout.id);
                let label_size = (8.4 * zoom).clamp(7.0, 11.0);
                let label = |text: &str, color: Color32| {
                    if zoom > 0.42 && area.height() > 16.0 {
                        painter
                            .with_clip_rect(area.intersect(painter.clip_rect()))
                            .text(
                                area.center(),
                                Align2::CENTER_CENTER,
                                text,
                                FontId::new(label_size, crate::primer::semibold_family()),
                                color,
                            );
                    }
                };
                match status {
                    NodePreviewStatus::Ready => {
                        if let Some(tex) = previews.texture(&layout.id) {
                            let uv = Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(1.0, 1.0));
                            painter.with_clip_rect(area.intersect(painter.clip_rect())).image(
                                tex,
                                area,
                                uv,
                                Color32::WHITE,
                            );
                            painter.rect_stroke(
                                area,
                                2.0,
                                Stroke::new(1.0_f32, pal.node_border),
                            );
                        } else {
                            painter.rect_filled(area, 2.0, pal.bg_neutral_muted);
                            painter.rect_stroke(
                                area,
                                2.0,
                                Stroke::new(1.0_f32, pal.border_muted),
                            );
                            label("Loading", pal.fg_muted);
                        }
                    }
                    NodePreviewStatus::Loading => {
                        painter.rect_filled(area, 2.0, pal.bg_neutral_muted);
                        painter.rect_stroke(area, 2.0, Stroke::new(1.0_f32, pal.border_muted));
                        label("Loading", pal.fg_muted);
                    }
                    NodePreviewStatus::NoOutput => {
                        painter.rect_filled(area, 2.0, pal.bg_neutral_muted);
                        painter.rect_stroke(area, 2.0, Stroke::new(1.0_f32, pal.border_muted));
                        label("No output", pal.fg_muted);
                    }
                    NodePreviewStatus::Error(_) => {
                        painter.rect_filled(area, 2.0, pal.bg_danger_muted);
                        painter.rect_stroke(
                            area,
                            2.0,
                            Stroke::new(1.4_f32, pal.fg_danger),
                        );
                        label("Error", pal.fg_danger);
                    }
                    NodePreviewStatus::Disabled => {
                        painter.rect_filled(area, 2.0, pal.bg_disabled);
                        painter.rect_stroke(
                            area,
                            2.0,
                            Stroke::new(1.0_f32, pal.border_disabled),
                        );
                        label("Off", pal.fg_disabled);
                    }
                }
            }
        }
    }

    // Hovered port halo.
    if let Some((node_id, port, is_output, _)) = &hovered_port {
        if let Some(p) = port_screen_pos(
            &project, &layouts, node_id, port, *is_output, origin, state.pan, zoom,
        ) {
            painter.circle_stroke(
                p,
                PORT_HIT_RADIUS,
                Stroke::new(1.5_f32, pal.fg_muted.gamma_multiply(0.6)),
            );
        }
    }

    response
}

fn connect_checked(
    editor: &mut Editor,
    project: &Project,
    from_node: &str,
    from_port: &str,
    to_node: &str,
    to_port: &str,
    to_ty: DataType,
) -> glaze_core::Result<()> {
    let reg = active_registry();
    let from_ty = project
        .node(from_node)
        .and_then(|n| groups::node_outputs(project, n, &reg))
        .and_then(|ports| ports.into_iter().find(|p| p.name == from_port))
        .map(|p| p.ty)
        .unwrap_or(DataType::Gray);
    if !ports_compatible(from_ty, to_ty) {
        return Err(glaze_core::GlazeError::validation(format!(
            "type mismatch: {} output '{}.{}' cannot connect to {} input '{}.{}'",
            from_ty.as_str(),
            from_node,
            from_port,
            to_ty.as_str(),
            to_node,
            to_port
        )));
    }
    editor.connect(from_node, from_port, to_node, to_port)
}

/// Node helper used by tests and the palette: build a node with the canvas default
/// position for a new node at the view centre.
pub fn new_node_at_center(editor: &Editor, state: &CanvasState, node_type: &str) -> Option<Node> {
    let reg = active_registry();
    let (ins, outs) = if node_type == groups::GROUP_NODE_TYPE {
        return None;
    } else {
        let lookup = NodeLookup::get(&reg, node_type)?;
        (lookup.inputs().len(), lookup.outputs().len())
    };
    let id = editor.unique_node_id(node_type);
    let size = node_size_for_ports(ins, outs);
    let world = (state.last_size * 0.5 - state.pan) / state.zoom - size * 0.5;
    Some(Node::new(id, node_type).with_position(world.x, world.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use glaze_core::nodes::node_spec;
    use glaze_core::presets::starter_project;

    #[test]
    fn world_screen_round_trip() {
        let origin = Pos2::new(10.0, 20.0);
        let pan = Vec2::new(33.0, -12.0);
        let zoom = 1.35;
        let world = Vec2::new(120.0, 80.0);
        let screen = world_to_screen(world, origin, pan, zoom);
        let back = screen_to_world(screen, origin, pan, zoom);
        assert!((back - world).length() < 1e-4);
    }

    #[test]
    fn node_size_grows_with_port_rows() {
        let uniform = node_spec("uniform").unwrap();
        let material = node_spec("material").unwrap();
        assert!(node_size(material).y > node_size(uniform).y);
        assert_eq!(node_size(uniform).x, NODE_WIDTH);
        assert_eq!(output_port_offset(0).x, NODE_WIDTH);
        assert_eq!(input_port_offset(0).x, 0.0);
        assert_eq!(input_port_offset(1).y - input_port_offset(0).y, PORT_ROW_H);
    }

    #[test]
    fn auto_layout_is_deterministic_and_respects_stored_positions() {
        let mut p = starter_project("Starter", 64);
        p.nodes
            .iter_mut()
            .find(|n| n.id == "material")
            .unwrap()
            .position = Some([500.0, 300.0]);
        let a = auto_positions(&p);
        let b = auto_positions(&p);
        assert_eq!(a, b);
        assert_eq!(node_position(&p, "material"), Some([500.0, 300.0]));
        assert_ne!(node_position(&p, "height_noise"), Some([500.0, 300.0]));
    }

    #[test]
    fn hit_testing_finds_ports_and_nodes() {
        let project = starter_project("Starter", 64);
        let layouts = build_layouts(&project);
        let origin = Pos2::new(0.0, 0.0);
        let pan = Vec2::new(0.0, 0.0);
        let zoom = 1.0;
        // Material output port.
        let material = layouts.iter().find(|l| l.id == "material").unwrap();
        let out_pos = world_to_screen(material.pos + output_port_offset(0), origin, pan, zoom);
        let hit = hit_port(&layouts, origin, pan, zoom, out_pos).expect("port hit");
        assert_eq!(hit.0, "material");
        assert!(hit.2, "output port");
        assert_eq!(
            hit_node(
                &layouts,
                origin,
                pan,
                zoom,
                out_pos + Vec2::new(-20.0, 20.0)
            ),
            Some("material".into())
        );
        // Empty space hits nothing.
        assert_eq!(
            hit_node(&layouts, origin, pan, zoom, Pos2::new(-500.0, -500.0)),
            None
        );
    }

    #[test]
    fn fit_and_center_put_nodes_in_view() {
        let project = starter_project("Starter", 64);
        let layouts = build_layouts(&project);
        let mut state = CanvasState::default();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(900.0, 650.0));
        fit_view(&layouts, &mut state, rect);
        assert!(state.zoom >= 0.3 && state.zoom <= 1.15);
        assert!(fit_view_center_ok(&layouts, &state, rect));
        state.last_size = rect.size();
        let target = layouts.iter().find(|l| l.id == "material").unwrap();
        state.center_on([target.pos.x, target.pos.y], target.size);
        // After centring, the node's centre must sit at the canvas centre.
        let screen = world_to_screen(
            target.pos + target.size * 0.5,
            rect.min,
            state.pan,
            state.zoom,
        );
        assert!(screen.distance(rect.center()) < 0.5);
    }

    fn fit_view_center_ok(layouts: &[Layout], state: &CanvasState, rect: Rect) -> bool {
        layouts.iter().all(|l| {
            let r = node_screen_rect(l, rect.min, state.pan, state.zoom);
            r.min.x >= rect.left() - 1.0
                && r.min.y >= rect.top() - 1.0
                && r.max.x <= rect.right() + 1.0
                && r.max.y <= rect.bottom() + 1.0
        })
    }

    #[test]
    fn type_compatibility_rules() {
        assert!(ports_compatible(DataType::Gray, DataType::Color));
        assert!(ports_compatible(DataType::Color, DataType::Color));
        assert!(ports_compatible(DataType::Gray, DataType::Gray));
        assert!(!ports_compatible(DataType::Color, DataType::Gray));
    }
}
