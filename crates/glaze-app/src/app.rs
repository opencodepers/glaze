//! Native Glaze editor window: egui UI on eframe's wgpu renderer (no web wrapper).
//!
//! Layout: toolbar on top, node palette on the left, live lit preview + 2x2 tiled
//! preview + parameter inspector + project settings on the right, error list at the
//! bottom, and the interactive node canvas in the centre. The export dialog floats
//! over the window.
//!
//! The same window supports automated headless runs for tests and screenshots:
//! `--screenshot <png>` captures the real window frame through eframe/egui and
//! `--frames N` closes after N frames. Both run under Xvfb with llvmpipe on Linux CI.

use crate::canvas::{self, CanvasState};
use crate::export::ExportDialog;
use crate::{Editor, InternalGroupPort, Problem};
use eframe::egui;
use egui::{Color32, RichText, Ui};
use glaze_core::batch::{
    self, BatchJob, BatchJobFile, BatchJobStatus, BatchProgress, BatchReport, BatchRunOptions,
};
use glaze_core::color::{parse_hex, to_hex};
use glaze_core::export::{normal_for_convention, NormalConvention};
use glaze_core::graph::{load_project, save_project, Node, PortRef, Project};
use glaze_core::groups::{self, GROUP_NODE_TYPE};
use glaze_core::image::Image;
use glaze_core::layers::LAYER_BLEND_MODES;
use glaze_core::library::{
    self, LibraryEntry, LibraryIndex, LibraryKind, ThumbnailReport,
};
use glaze_core::nodes::{
    node_spec, node_specs, NodeCategory, NodeSpec, ParamInfo, ParamKind, ParamSpec, PortInfo,
};
use glaze_core::plugins::{
    active_registry, default_plugins_dir, set_active_registry, NodeLookup, PluginRegistry,
};
use glaze_core::presets::{load_preset, starter_project, PRESETS};
use glaze_core::MAP_KEYS;
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

/// Starting screen state used by the screenshot and smoke runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppView {
    Open,
    Edit,
    Export,
    Errors,
    Layers,
    Post,
    Groups,
    Plugins,
    Library,
    Batch,
}

impl AppView {
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "open" => Some(AppView::Open),
            "edit" | "node-edit" => Some(AppView::Edit),
            "export" => Some(AppView::Export),
            "errors" | "error" => Some(AppView::Errors),
            "layers" | "layer" => Some(AppView::Layers),
            "post" => Some(AppView::Post),
            "groups" | "group" => Some(AppView::Groups),
            "plugins" | "plugin" => Some(AppView::Plugins),
            "library" | "lib" => Some(AppView::Library),
            "batch" | "farm" => Some(AppView::Batch),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            AppView::Open => "open",
            AppView::Edit => "edit",
            AppView::Export => "export",
            AppView::Errors => "errors",
            AppView::Layers => "layers",
            AppView::Post => "post",
            AppView::Groups => "groups",
            AppView::Plugins => "plugins",
            AppView::Library => "library",
            AppView::Batch => "batch",
        }
    }
}

/// Command line options for the editor binary (used by the app, tests and showcase).
#[derive(Debug, Clone)]
pub struct AppOptions {
    /// Open this `.glaze` file on start.
    pub open: Option<PathBuf>,
    /// Start from this built-in preset (`starter` for the starter graph).
    pub preset: Option<String>,
    /// State to set up before the first frame (screenshot/smoke views).
    pub view: AppView,
    /// Save a real screenshot of the window to this PNG and exit.
    pub screenshot: Option<PathBuf>,
    pub width: f32,
    pub height: f32,
    /// Close after this many frames (0 = run interactively until the user closes it).
    pub frames: u32,
    /// Library source folder override (`--library-source`).
    pub library_source: Option<PathBuf>,
    /// Library cache folder override (`--library-dir`).
    pub library_dir: Option<PathBuf>,
    /// Batch job file override (`--jobs-file`).
    pub batch_file: Option<PathBuf>,
}

impl Default for AppOptions {
    fn default() -> Self {
        Self {
            open: None,
            preset: None,
            view: AppView::Open,
            screenshot: None,
            width: 1280.0,
            height: 800.0,
            frames: 0,
            library_source: None,
            library_dir: None,
            batch_file: None,
        }
    }
}

impl AppOptions {
    pub fn automated(&self) -> bool {
        self.frames > 0 || self.screenshot.is_some()
    }
}

/// Outcome of a window run, used by the binary to pick an exit code and by tests.
#[derive(Debug, Clone, Default)]
pub struct RunStatus {
    pub frames: u32,
    pub screenshot_saved: Option<PathBuf>,
    pub smoke_line: Option<String>,
    pub error: Option<String>,
}

#[derive(Default)]
struct PreviewState {
    lit: Option<egui::TextureHandle>,
    tiled: Option<egui::TextureHandle>,
    key: Option<(Project, String, Option<usize>)>,
    eval_error: Option<Problem>,
    lit_error: Option<String>,
    info: Option<String>,
    software: bool,
    eval_res: usize,
}

type LibraryWorkerResult = Result<(LibraryIndex, ThumbnailReport), String>;

struct LibraryPanelState {
    source_dir: PathBuf,
    library_dir: PathBuf,
    query: String,
    category: String,
    tag: String,
    preset: String,
    group_source: String,
    favourites_only: bool,
    min_stars: u8,
    pack_selection: BTreeSet<String>,
    pack_message: String,
    auto_watch: bool,
    source_snapshot: Option<String>,
    last_watch_check: Option<std::time::Instant>,
    index: Option<LibraryIndex>,
    entries: Vec<LibraryEntry>,
    thumbnails: HashMap<String, egui::TextureHandle>,
    selected: Option<String>,
    loading: bool,
    worker_done: bool,
    worker_started: bool,
    message: String,
    error: Option<String>,
    rx: Option<Receiver<LibraryWorkerResult>>,
}

enum BatchWorkerMsg {
    Progress(BatchProgress),
    Done(Result<BatchReport, String>),
}

struct BatchPanelState {
    job_file: PathBuf,
    jobs: Vec<BatchJob>,
    statuses: Vec<String>,
    workers: usize,
    running: bool,
    progress_done: usize,
    progress_total: usize,
    progress_active: Option<(usize, String)>,
    report: Option<BatchReport>,
    message: String,
    error: Option<String>,
    cancel: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<BatchWorkerMsg>>,
}

struct GlazeApp {
    editor: Editor,
    path: Option<PathBuf>,
    canvas: CanvasState,
    palette_search: String,
    status: String,
    file_error: Option<Problem>,
    preview: PreviewState,
    preview_map: usize,
    /// Layer blend preview scope: None = all active layers, Some(k) = base plus the
    /// first k layers in the stack.
    preview_layers: Option<usize>,
    preview_convention: NormalConvention,
    export_dialog: ExportDialog,
    show_export: bool,
    options: AppOptions,
    report: Arc<Mutex<RunStatus>>,
    frame: u32,
    screenshot_requested: bool,
    smoke_printed: bool,
    last_title: String,
    param_drag_before: Option<((String, String), Project)>,
    param_text_buffers: HashMap<String, String>,
    param_text_before: HashMap<String, Project>,
    label_edit: Option<(String, String)>,
    smoke_edited: String,
    update_ms_total: f64,
    update_count: u32,
    plugins: PluginRegistry,
    plugins_dir: PathBuf,
    show_groups_panel: bool,
    show_plugins_panel: bool,
    group_name_buffer: String,
    group_message: String,
    group_message_error: bool,
    expose_name_buffers: HashMap<String, String>,
    plugins_message: String,
    show_library_panel: bool,
    show_batch_panel: bool,
    library: LibraryPanelState,
    batch: BatchPanelState,
}

fn load_plugin_registry() -> (PathBuf, PluginRegistry) {
    let dir = default_plugins_dir();
    if dir.exists() {
        let reg = PluginRegistry::load_dir(&dir);
        return (dir, reg);
    }
    // Development and `cargo test` runs may start outside the workspace root; fall
    // back to the repository's plugins folder when the configured one is absent.
    let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    if fallback.exists() {
        let reg = PluginRegistry::load_dir(&fallback);
        return (fallback, reg);
    }
    let reg = PluginRegistry::load_dir(&dir);
    (dir, reg)
}

fn default_library_source(options: &AppOptions) -> PathBuf {
    if let Some(p) = &options.library_source {
        return p.clone();
    }
    if let Ok(v) = std::env::var("GLAZE_LIBRARY_SOURCE") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    let repo_examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/library");
    if Path::new("examples/library").exists() {
        PathBuf::from("examples/library")
    } else if repo_examples.exists() {
        repo_examples
    } else {
        PathBuf::from(".")
    }
}

fn default_batch_file(options: &AppOptions) -> PathBuf {
    if let Some(p) = &options.batch_file {
        return p.clone();
    }
    if let Ok(v) = std::env::var("GLAZE_BATCH_FILE") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    let repo_examples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/batch/jobs.json");
    if Path::new("examples/batch/jobs.json").exists() {
        PathBuf::from("examples/batch/jobs.json")
    } else {
        repo_examples
    }
}

fn load_batch_state(job_file: PathBuf, workers: usize) -> BatchPanelState {
    let mut state = BatchPanelState {
        job_file: job_file.clone(),
        jobs: Vec::new(),
        statuses: Vec::new(),
        workers: workers.max(1),
        running: false,
        progress_done: 0,
        progress_total: 0,
        progress_active: None,
        report: None,
        message: String::new(),
        error: None,
        cancel: None,
        rx: None,
    };
    let text = match std::fs::read_to_string(&job_file) {
        Ok(t) => t,
        Err(e) => {
            state.error = Some(format!("cannot read job file '{}': {e}", job_file.display()));
            return state;
        }
    };
    match serde_json::from_str::<BatchJobFile>(&text) {
        Ok(model) => {
            state.statuses = (0..model.jobs.len())
                .map(|_| "pending".to_string())
                .collect();
            state.progress_total = model.jobs.len();
            state.jobs = model.jobs;
        }
        Err(e) => {
            state.error = Some(format!("job file is not valid: {e}"));
            return state;
        }
    }
    if let Ok(report) = batch::load_batch_report(&job_file) {
        for (i, job) in state.jobs.iter().enumerate() {
            let id = job.effective_id(i);
            if let Some(res) = report.jobs.iter().find(|r| r.id == id) {
                state.statuses[i] = res.status.as_str().to_string();
            }
        }
        state.message = format!(
            "Loaded report: {} ok, {} failed, {} cancelled, {} job(s)",
            report.ok, report.failed, report.cancelled, report.total_jobs
        );
        state.report = Some(report);
    } else {
        state.message = format!("Loaded {} job(s); press Start to run", state.jobs.len());
    }
    state
}

impl GlazeApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        options: AppOptions,
        report: Arc<Mutex<RunStatus>>,
    ) -> Self {
        cc.egui_ctx.set_visuals(egui::Visuals::dark());
        let mut style = (*cc.egui_ctx.style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 5.0);
        cc.egui_ctx.set_style(style);

        let (plugins_dir, plugins) = load_plugin_registry();
        set_active_registry(plugins.clone());
        let library_source = default_library_source(&options);
        let library_dir = library::resolve_library_dir(options.library_dir.as_deref());
        let batch_file = default_batch_file(&options);
        let mut app = Self {
            editor: Editor::new(starter_project("Untitled", 512)),
            path: None,
            canvas: CanvasState::default(),
            palette_search: String::new(),
            status: "Ready".to_string(),
            file_error: None,
            preview: PreviewState::default(),
            preview_map: 0,
            preview_layers: None,
            preview_convention: NormalConvention::OpenGl,
            export_dialog: ExportDialog::default(),
            show_export: false,
            options,
            report,
            frame: 0,
            screenshot_requested: false,
            smoke_printed: false,
            last_title: String::new(),
            param_drag_before: None,
            param_text_buffers: HashMap::new(),
            param_text_before: HashMap::new(),
            label_edit: None,
            smoke_edited: String::new(),
            update_ms_total: 0.0,
            update_count: 0,
            plugins,
            plugins_dir,
            show_groups_panel: false,
            show_plugins_panel: false,
            group_name_buffer: "Stone Base Group".to_string(),
            group_message: String::new(),
            group_message_error: false,
            expose_name_buffers: HashMap::new(),
            plugins_message: String::new(),
            show_library_panel: false,
            show_batch_panel: false,
            library: LibraryPanelState {
                source_dir: library_source,
                library_dir,
                query: String::new(),
                category: String::new(),
                tag: String::new(),
                preset: String::new(),
                group_source: String::new(),
                favourites_only: false,
                min_stars: 0,
                pack_selection: BTreeSet::new(),
                pack_message: String::new(),
                auto_watch: true,
                source_snapshot: None,
                last_watch_check: None,
                index: None,
                entries: Vec::new(),
                thumbnails: HashMap::new(),
                selected: None,
                loading: false,
                worker_done: false,
                worker_started: false,
                message: "Library not scanned yet".to_string(),
                error: None,
                rx: None,
            },
            batch: load_batch_state(batch_file, 1),
        };
        app.setup_initial_state();
        app
    }

    fn setup_initial_state(&mut self) {
        // 1. Pick the starting project.
        if let Some(path) = self.options.open.clone() {
            self.open_path(&path);
        } else if let Some(preset) = self.options.preset.clone() {
            self.new_from_preset(&preset);
        } else if self.options.view != AppView::Open {
            let preset = match self.options.view {
                AppView::Layers | AppView::Post => "painted_metal",
                AppView::Groups | AppView::Plugins => "terrain_material",
                _ => "brick_wall",
            };
            self.new_from_preset(preset);
        }

        // 2. Apply the view-specific setup (also used by smoke tests and screenshots).
        match self.options.view {
            AppView::Open => {}
            AppView::Edit => {
                if self.editor.project().node("material").is_none() && self.options.open.is_none() {
                    self.new_from_preset("brick_wall");
                }
                // Build a graph: add a node and wire it into the material.
                let id = self.editor.unique_node_id("uniform");
                let pos = [1090.0, 420.0];
                let node = Node::new(&id, "uniform")
                    .with_param("value", 0.55)
                    .with_position(pos[0], pos[1]);
                if let Err(e) = self.editor.add_node(node) {
                    self.status = e.one_line();
                }
                let has_material_roughness = self
                    .editor
                    .project()
                    .node("material")
                    .and_then(|n| node_spec(&n.node_type))
                    .map(|s| s.input("roughness").is_some())
                    .unwrap_or(false);
                if has_material_roughness {
                    if let Err(e) = self.editor.connect(&id, "out", "material", "roughness") {
                        self.status = e.one_line();
                    }
                }
                let _ = self.editor.select(Some(&id));
                // Edit a parameter through the editor model, then check undo/redo.
                if let Err(e) = self.editor.set_param(&id, "value", json!(0.42)) {
                    self.status = e.one_line();
                }
                self.smoke_edited = format!("{id}.value=0.42");
                let undone = self.editor.undo();
                let redone = self.editor.redo();
                if undone && redone {
                    self.status = format!("Added node '{id}', connected it to material.roughness and edited value to 0.42 (undo/redo verified)");
                } else {
                    self.status = "undo/redo check failed".to_string();
                }
                self.canvas.request_fit();
            }
            AppView::Export => {
                if self.options.open.is_none()
                    && self.options.preset.is_none()
                    && self.editor.project().node("material").is_none()
                {
                    self.new_from_preset("brick_wall");
                }
                self.export_dialog.open_for(self.editor.project());
                self.show_export = true;
                self.status = "Export panel open: choose target, format, colour space, maps, destination and previews".to_string();
            }
            AppView::Errors => {
                if self.options.open.is_none() {
                    self.new_from_preset("starter");
                }
                if self.editor.project().node("material").is_some() {
                    let _ = self.editor.disconnect("material", "roughness");
                    self.status = "Disconnected material.roughness: the error list shows the problem linked to its node and port".to_string();
                }
                if let Some(first) = self.problems().into_iter().find(|p| p.has_location()) {
                    self.locate_problem(&first);
                }
            }
            AppView::Layers => {
                if self.editor.project().layers.is_empty() {
                    match self.editor.add_layer() {
                        Ok(_) => {}
                        Err(e) => self.status = e.one_line(),
                    }
                }
                if let Some(id) = self.editor.project().layers.last().map(|l| l.id.clone()) {
                    if let Err(e) = self.editor.select_layer(Some(&id)) {
                        self.status = e.one_line();
                    } else {
                        self.status = format!("Layers view: selected layer '{id}' ({} layer(s)); the blend preview shows the layer stack", self.editor.project().layers.len());
                    }
                }
            }
            AppView::Post => {
                let project = self.editor.project();
                let is_post = |n: &&glaze_core::graph::Node| {
                    node_spec(&n.node_type)
                        .map(|s| s.category == NodeCategory::Post)
                        .unwrap_or(false)
                };
                let post_node = project
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "ao_from_height" && is_post(n))
                    .or_else(|| project.nodes.iter().find(is_post))
                    .map(|n| n.id.clone());
                match post_node {
                    Some(id) => {
                        if let Err(e) = self.editor.select(Some(&id)) {
                            self.status = e.one_line();
                        } else {
                            self.status = format!("Post view: selected post node '{id}'",);
                        }
                    }
                    None => self.status = "Post view: this project has no post node".to_string(),
                }
            }
            AppView::Groups => {
                // If the starting project has no groups yet, make one from the first
                // few non-terminal nodes so the panel and canvas are populated.
                if self.editor.project().groups.is_empty() {
                    let ids: Vec<String> = self
                        .editor
                        .project()
                        .nodes
                        .iter()
                        .filter(|n| {
                            n.node_type != "material"
                                && !n.node_type.starts_with("pbr_")
                                && n.node_type != "map_splitter"
                                && n.node_type != GROUP_NODE_TYPE
                        })
                        .take(2)
                        .map(|n| n.id.clone())
                        .collect();
                    if !ids.is_empty() {
                        self.editor.select_many_for_group(&ids);
                        match self.editor.create_group_from_selection("Group") {
                            Ok(r) => {
                                self.group_name_buffer = "Group".to_string();
                                self.group_message = format!(
                                    "Created group '{}' from {} node(s) (instance '{}')",
                                    r.group_id,
                                    ids.len(),
                                    r.node_id
                                );
                                self.group_message_error = false;
                            }
                            Err(e) => {
                                self.group_message = e.one_line();
                                self.group_message_error = true;
                            }
                        }
                    }
                }
                self.show_groups_panel = true;
                self.show_plugins_panel = false;
                let first_instance = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == GROUP_NODE_TYPE)
                    .map(|n| (n.id.clone(), n.group.clone()));
                if let Some((node_id, group_id)) = first_instance {
                    let _ = self.editor.select(Some(&node_id));
                    self.editor.select_group_definition(group_id.as_deref());
                } else if let Some(first_def) = self.editor.project().groups.first() {
                    let gid = first_def.id.clone();
                    self.editor.select_group_definition(Some(&gid));
                }
                self.status = format!(
                    "Groups view: {} group definition(s), {} group instance(s)",
                    self.editor.project().groups.len(),
                    self.editor
                        .project()
                        .nodes
                        .iter()
                        .filter(|n| n.node_type == GROUP_NODE_TYPE)
                        .count()
                );
                self.canvas.request_fit();
            }
            AppView::Plugins => {
                self.show_plugins_panel = true;
                self.show_groups_panel = false;
                self.plugins_message = format!(
                    "{} plugin(s) installed, {} validation issue(s)",
                    self.plugins.plugins.len(),
                    self.plugins.issues.len()
                );
                self.status = format!(
                    "Plugins view: {} plugin(s), {} node type(s), {} validation issue(s)",
                    self.plugins.plugins.len(),
                    self.plugins.nodes.len(),
                    self.plugins.issues.len()
                );
            }
            AppView::Library => {
                self.show_library_panel = true;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_batch_panel = false;
                self.library.worker_done = false;
                self.library.worker_started = false;
                self.status = format!(
                    "Library view: source '{}', cache '{}'",
                    self.library.source_dir.display(),
                    self.library.library_dir.display()
                );
            }
            AppView::Batch => {
                self.show_batch_panel = true;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_library_panel = false;
                let path = self.batch.job_file.clone();
                let workers = self.batch.workers;
                self.batch = load_batch_state(path, workers);
                self.status = format!(
                    "Batch view: {}",
                    self.batch
                        .error
                        .clone()
                        .unwrap_or_else(|| self.batch.message.clone())
                );
            }
        }
        self.canvas.request_fit();
    }

    fn problems(&self) -> Vec<Problem> {
        let mut problems = self.editor.problems();
        if let Some(err) = &self.file_error {
            problems.insert(0, err.clone());
        }
        if problems.is_empty() {
            if let Some(err) = &self.preview.eval_error {
                problems.push(err.clone());
            }
        }
        problems
    }

    fn new_from_preset(&mut self, id: &str) {
        let project = if id == "starter" {
            Some(starter_project("Starter", 512))
        } else {
            load_preset(id)
        };
        match project {
            Some(project) => {
                let name = project.name.clone();
                self.editor.replace_project(project);
                self.path = None;
                self.file_error = None;
                self.preview.key = None;
                self.param_drag_before = None;
                self.param_text_before.clear();
                self.param_text_buffers.clear();
                self.label_edit = None;
                self.preview_layers = None;
                self.export_dialog.reset();
                self.group_message.clear();
                self.expose_name_buffers.clear();
                self.canvas.request_fit();
                self.status = format!(
                    "New project from {}: \"{name}\"",
                    if id == "starter" {
                        "starter graph".to_string()
                    } else {
                        format!("preset '{id}'")
                    }
                );
            }
            None => {
                self.status = format!("Unknown preset '{id}'");
            }
        }
    }

    fn new_starter(&mut self) {
        self.new_from_preset("starter");
    }

    fn open_path(&mut self, path: &Path) {
        match load_project(path) {
            Ok(project) => {
                let name = project.name.clone();
                self.editor.replace_project(project);
                self.path = Some(path.to_path_buf());
                self.file_error = None;
                self.preview.key = None;
                self.param_drag_before = None;
                self.param_text_before.clear();
                self.param_text_buffers.clear();
                self.label_edit = None;
                self.preview_layers = None;
                self.export_dialog.reset();
                self.canvas.request_fit();
                self.status = format!("Opened {} (\"{name}\")", path.display());
            }
            Err(e) => {
                let problem = Problem::from_error(e);
                self.status = format!("Open failed: {}", problem.error.one_line());
                self.file_error = Some(problem);
            }
        }
    }

    fn open_dialog(&mut self) {
        let mut dialog = rfd::FileDialog::new().add_filter("Glaze project", &["glaze"]);
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            if !dir.as_os_str().is_empty() {
                dialog = dialog.set_directory(dir);
            }
        }
        if let Some(path) = dialog.pick_file() {
            self.open_path(&path);
        }
    }

    fn save_to(&mut self, path: &Path) {
        match save_project(path, self.editor.project()) {
            Ok(()) => {
                self.editor.mark_saved();
                self.path = Some(path.to_path_buf());
                self.file_error = None;
                self.status = format!("Saved {}", path.display());
            }
            Err(e) => {
                self.status = format!("Save failed: {}", e.one_line());
                self.file_error = Some(Problem::from_error(e));
            }
        }
    }

    fn save(&mut self) {
        if let Some(path) = self.path.clone() {
            self.save_to(&path);
        } else {
            self.save_as();
        }
    }

    fn save_as(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .add_filter("Glaze project", &["glaze"])
            .set_file_name(format!("{}.glaze", slug_name(&self.editor.project().name)));
        if let Some(dir) = self.path.as_ref().and_then(|p| p.parent()) {
            if !dir.as_os_str().is_empty() {
                dialog = dialog.set_directory(dir);
            }
        }
        if let Some(path) = dialog.save_file() {
            let path = if path.extension().is_none() {
                path.with_extension("glaze")
            } else {
                path
            };
            self.save_to(&path);
        }
    }

    fn locate_problem(&mut self, problem: &Problem) {
        let Some(node_id) = problem.node.clone() else {
            self.status = "This error is not attached to a single node".to_string();
            return;
        };
        if self.editor.project().node(&node_id).is_none() {
            self.status = format!("Node '{node_id}' is not in the current graph");
            return;
        }
        let _ = self.editor.select(Some(&node_id));
        self.canvas.focus_port = problem.port.clone().map(|p| (node_id.clone(), p));
        if let Some(pos) = canvas::node_position(self.editor.project(), &node_id) {
            let size = self
                .editor
                .project()
                .node(&node_id)
                .map(|n| canvas::node_size_for_node(self.editor.project(), n, &active_registry()))
                .unwrap_or(egui::vec2(canvas::NODE_WIDTH, 80.0));
            self.canvas.center_on(pos, size);
        }
        self.status = match &problem.port {
            Some(port) => format!("Located error at {node_id}.{port}"),
            None => format!("Located error at node {node_id}"),
        };
    }

    fn preview_texture_from_image(
        ctx: &egui::Context,
        name: &str,
        img: &Image,
    ) -> egui::TextureHandle {
        let rgba: Vec<u8> = img
            .to_rgba()
            .rgba_data()
            .iter()
            .flat_map(|p| {
                [
                    (p[0].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8,
                    (p[1].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8,
                    (p[2].clamp(0.0, 1.0) * 255.0 + 0.5).floor() as u8,
                    255u8,
                ]
            })
            .collect();
        let color_image = egui::ColorImage::from_rgba_unmultiplied([img.width, img.height], &rgba);
        ctx.load_texture(name, color_image, egui::TextureOptions::LINEAR)
    }

    fn refresh_preview(&mut self, ctx: &egui::Context) {
        let mut project = self.editor.project().clone();
        if let Some(k) = self.preview_layers {
            project.layers.truncate(k);
        }
        let map_key = MAP_KEYS[self.preview_map].to_string();
        let key = (project.clone(), map_key.clone(), self.preview_layers);
        if self.preview.key.as_ref() == Some(&key) {
            return;
        }
        let size = (project.resolution as usize).clamp(64, 4096).min(256);
        match glaze_core::eval::evaluate(&project, Some(size)) {
            Ok(ev) => {
                let img = if map_key == "normal" {
                    normal_for_convention(&ev.material, self.preview_convention)
                } else {
                    ev.material
                        .map(&map_key)
                        .cloned()
                        .unwrap_or_else(|| ev.material.base_color.clone())
                };
                let tiled = img.tiled(2);
                self.preview.tiled = Some(Self::preview_texture_from_image(
                    ctx,
                    "glaze-tiled-preview",
                    &tiled,
                ));
                match glaze_render::render_lit_preview(
                    &ev.material,
                    self.preview_convention,
                    320,
                    320,
                ) {
                    Ok(preview) => {
                        self.preview.lit = Some(Self::preview_texture_from_image(
                            ctx,
                            "glaze-lit-preview",
                            &preview.image,
                        ));
                        self.preview.info = Some(preview.info.summary());
                        self.preview.software = preview.info.is_software();
                        self.preview.lit_error = None;
                    }
                    Err(e) => {
                        self.preview.lit = None;
                        self.preview.info = None;
                        self.preview.lit_error = Some(e.one_line());
                    }
                }
                self.preview.eval_error = None;
                self.preview.eval_res = size;
                self.preview.key = Some(key);
            }
            Err(e) => {
                self.preview.eval_error = Some(Problem::from_error(e));
                self.preview.lit = None;
                self.preview.tiled = None;
                self.preview.info = None;
                self.preview.eval_res = size;
                self.preview.key = Some(key);
            }
        }
    }

    // ---- UI: toolbar -----------------------------------------------------------
    fn toolbar_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Glaze").strong().size(16.0));
            ui.separator();
            if ui
                .button("New")
                .on_hover_text("New project from the starter graph")
                .clicked()
            {
                self.new_starter();
            }
            egui::ComboBox::from_id_salt("preset-combo")
                .selected_text("From preset")
                .width(110.0)
                .show_ui(ui, |ui| {
                    for preset in PRESETS {
                        if ui
                            .selectable_label(false, preset.name)
                            .on_hover_text(preset.summary)
                            .clicked()
                        {
                            self.new_from_preset(preset.id);
                        }
                    }
                });
            if ui
                .button("Open")
                .on_hover_text("Open a .glaze project (Ctrl+O)")
                .clicked()
            {
                self.open_dialog();
            }
            if ui
                .button("Save")
                .on_hover_text("Save the project (Ctrl+S)")
                .clicked()
            {
                self.save();
            }
            if ui.button("Save As").clicked() {
                self.save_as();
            }
            ui.separator();
            let can_undo = self.editor.undo_depth() > 0;
            if ui
                .add_enabled(can_undo, egui::Button::new("Undo"))
                .on_hover_text("Undo (Ctrl+Z)")
                .clicked()
            {
                if self.editor.undo() {
                    self.status = "Undo".to_string();
                    self.refresh_buffers();
                }
            }
            let can_redo = self.editor.redo_depth() > 0;
            if ui
                .add_enabled(can_redo, egui::Button::new("Redo"))
                .on_hover_text("Redo (Ctrl+Shift+Z / Ctrl+Y)")
                .clicked()
            {
                if self.editor.redo() {
                    self.status = "Redo".to_string();
                    self.refresh_buffers();
                }
            }
            ui.separator();
            if ui
                .button("Export...")
                .on_hover_text("Export maps with size, bit depth, normal convention and previews")
                .clicked()
            {
                self.export_dialog.open_for(self.editor.project());
                self.show_export = true;
            }
            if ui.button("Fit view").clicked() {
                self.canvas.request_fit();
            }
            if ui
                .selectable_label(self.show_groups_panel, "Groups")
                .on_hover_text("Show the Groups panel: select nodes, create groups, edit exposed ports and ungroup")
                .clicked()
            {
                self.show_groups_panel = !self.show_groups_panel;
            }
            if ui
                .selectable_label(self.show_plugins_panel, "Plugins")
                .on_hover_text("Show the Plugins panel: installed plugins, plugin nodes, validation errors and Reload")
                .clicked()
            {
                self.show_plugins_panel = !self.show_plugins_panel;
            }
            if ui
                .selectable_label(self.show_library_panel, "Library")
                .on_hover_text("Show the Library panel: scan folders, search, preview and open materials or insert groups")
                .clicked()
            {
                self.show_library_panel = !self.show_library_panel;
                if self.show_library_panel {
                    self.library.worker_done = false;
                    self.library.worker_started = false;
                }
            }
            if ui
                .selectable_label(self.show_batch_panel, "Batch")
                .on_hover_text("Show the Batch panel: load a job file, run or stop the queue and inspect the report")
                .clicked()
            {
                self.show_batch_panel = !self.show_batch_panel;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let name = &self.editor.project().name;
                let dirty = if self.editor.is_dirty() { " *" } else { "" };
                let label = match &self.path {
                    Some(p) => format!(
                        "{} ({}){}",
                        name,
                        p.file_name().unwrap_or_default().to_string_lossy(),
                        dirty
                    ),
                    None => format!("{name}{dirty}"),
                };
                ui.label(RichText::new(label).color(if self.editor.is_dirty() {
                    Color32::from_rgb(240, 200, 120)
                } else {
                    Color32::from_gray(190)
                }));
            });
        });
    }

    fn refresh_buffers(&mut self) {
        self.param_text_before.clear();
        self.param_drag_before = None;
        self.label_edit = None;
    }

    // ---- UI: layers ------------------------------------------------------------
    fn layers_ui(&mut self, ui: &mut Ui) {
        #[derive(Clone)]
        enum Act {
            Add,
            Select(String),
            Remove(String),
            Move(String, usize),
            Mute(String, bool),
            Solo(String, bool),
            Rename(String, String),
            Mode(String, String),
            Opacity(String, f32),
            Mask(String, Option<PortRef>),
        }
        let project = self.editor.project().clone();
        let selected_layer = self.editor.selected_layer().map(|s| s.to_string());
        let mut action: Option<Act> = None;
        ui.horizontal(|ui| {
            ui.heading("Layers");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .small_button("+ Add layer")
                    .on_hover_text("Add a starter layer graph above the base material")
                    .clicked()
                {
                    action = Some(Act::Add);
                }
            });
        });
        let reg = active_registry();
        let outputs: Vec<(String, String)> = project
            .nodes
            .iter()
            .filter_map(|n| {
                Some(
                    groups::node_outputs(&project, n, &reg)?
                        .into_iter()
                        .filter(|p| p.ty == glaze_core::nodes::DataType::Gray)
                        .map(|p| (n.id.clone(), p.name))
                        .collect::<Vec<_>>(),
                )
            })
            .flatten()
            .collect();
        egui::ScrollArea::vertical()
            .id_salt("layers-scroll")
            .max_height(176.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                if project.layers.is_empty() {
                    ui.label(
                        RichText::new("No layers. The base material is shown.")
                            .small()
                            .color(Color32::from_gray(150)),
                    );
                }
                for (idx, layer) in project.layers.iter().enumerate() {
                    ui.horizontal(|ui| {
                        let selected = selected_layer.as_deref() == Some(layer.id.as_str());
                        let label = format!(
                            "{}. {}{}{}",
                            idx + 1,
                            layer.label(),
                            if layer.muted { " (muted)" } else { "" },
                            if layer.solo { " (solo)" } else { "" }
                        );
                        if ui
                            .selectable_label(selected, RichText::new(label).small())
                            .on_hover_text(format!(
                                "material: {}\nmode: {}  opacity: {:.2}",
                                layer.material, layer.mode, layer.opacity
                            ))
                            .clicked()
                        {
                            action = Some(Act::Select(layer.id.clone()));
                        }
                        if ui
                            .small_button("M")
                            .on_hover_text(if layer.muted {
                                "Unmute layer"
                            } else {
                                "Mute layer"
                            })
                            .clicked()
                        {
                            action = Some(Act::Mute(layer.id.clone(), !layer.muted));
                        }
                        if ui
                            .small_button("S")
                            .on_hover_text(if layer.solo {
                                "Unsolo layer"
                            } else {
                                "Solo layer"
                            })
                            .clicked()
                        {
                            action = Some(Act::Solo(layer.id.clone(), !layer.solo));
                        }
                        if ui
                            .add_enabled(idx > 0, egui::Button::new("^").small())
                            .on_hover_text("Move layer down the stack")
                            .clicked()
                        {
                            action = Some(Act::Move(layer.id.clone(), idx - 1));
                        }
                        if ui
                            .add_enabled(
                                idx + 1 < project.layers.len(),
                                egui::Button::new("v").small(),
                            )
                            .on_hover_text("Move layer up the stack")
                            .clicked()
                        {
                            action = Some(Act::Move(layer.id.clone(), idx + 1));
                        }
                        if ui
                            .small_button("x")
                            .on_hover_text("Delete layer and prune its exclusive nodes")
                            .clicked()
                        {
                            action = Some(Act::Remove(layer.id.clone()));
                        }
                    });
                }
            });
        if let Some(id) = selected_layer.as_deref() {
            if let Some(layer) = project.layer(id) {
                ui.add_space(2.0);
                ui.label(
                    RichText::new(format!("Selected layer: {}", layer.label()))
                        .small()
                        .strong(),
                );
                let key = format!("layer-name:{id}");
                self.param_text_buffers
                    .entry(key.clone())
                    .or_insert_with(|| layer.name.clone());
                let mut buf = self
                    .param_text_buffers
                    .get(&key)
                    .cloned()
                    .unwrap_or_default();
                let mut rename_to: Option<String> = None;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").small());
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut buf)
                            .hint_text(&layer.id)
                            .desired_width(150.0),
                    );
                    if resp.lost_focus() && resp.changed() {
                        rename_to = Some(buf.clone());
                    }
                });
                if let Some(name) = rename_to {
                    self.param_text_buffers.insert(key, name.clone());
                    action = Some(Act::Rename(id.to_string(), name));
                }
                let mut mode = layer.mode.clone();
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Blend mode").small());
                    egui::ComboBox::from_id_salt("layer-mode-combo")
                        .selected_text(mode.clone())
                        .width(116.0)
                        .show_ui(ui, |ui| {
                            for m in LAYER_BLEND_MODES {
                                ui.selectable_value(&mut mode, m.to_string(), m);
                            }
                        });
                });
                if mode != layer.mode {
                    action = Some(Act::Mode(id.to_string(), mode));
                }
                let mut opacity = layer.opacity;
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Opacity").small());
                    ui.add(egui::Slider::new(&mut opacity, 0.0..=1.0).max_decimals(2));
                });
                if (opacity - layer.opacity).abs() > 1e-4 {
                    action = Some(Act::Opacity(id.to_string(), opacity));
                }
                let current_mask = layer
                    .mask
                    .as_ref()
                    .map(|m| format!("{}.{}", m.from_node, m.from_port));
                let mut chosen = current_mask.clone().unwrap_or_else(|| "none".to_string());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Mask").small());
                    egui::ComboBox::from_id_salt("layer-mask-combo")
                        .selected_text(chosen.clone())
                        .width(150.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(&mut chosen, "none".to_string(), "none");
                            for (n, p) in &outputs {
                                let text = format!("{n}.{p}");
                                ui.selectable_value(&mut chosen, text.clone(), text);
                            }
                        });
                });
                let chosen_opt = if chosen == "none" { None } else { Some(chosen) };
                if chosen_opt != current_mask {
                    let mask = chosen_opt
                        .as_deref()
                        .and_then(|t| t.rsplit_once('.').map(|(n, p)| PortRef::new(n, p)));
                    action = Some(Act::Mask(id.to_string(), mask));
                }
                let mut muted = layer.muted;
                let mut solo = layer.solo;
                ui.horizontal(|ui| {
                    if ui.checkbox(&mut muted, "Mute").changed() {
                        action = Some(Act::Mute(id.to_string(), muted));
                    }
                    if ui.checkbox(&mut solo, "Solo").changed() {
                        action = Some(Act::Solo(id.to_string(), solo));
                    }
                });
            }
        }
        ui.add_space(4.0);
        let preview_text = match self.preview_layers {
            None => "Blend preview: composite".to_string(),
            Some(0) => "Blend preview: base only".to_string(),
            Some(k) => format!("Blend preview: base + {k} layer(s)"),
        };
        ui.horizontal(|ui| {
            egui::ComboBox::from_id_salt("layer-preview-combo")
                .selected_text(preview_text)
                .width(220.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(
                            &mut self.preview_layers,
                            None,
                            "Composite (all active layers)",
                        )
                        .changed()
                    {
                        self.preview.key = None;
                    }
                    if ui
                        .selectable_value(&mut self.preview_layers, Some(0), "Base only")
                        .changed()
                    {
                        self.preview.key = None;
                    }
                    for k in 1..=project.layers.len() {
                        if ui
                            .selectable_value(
                                &mut self.preview_layers,
                                Some(k),
                                format!("Base + first {k} layer(s)"),
                            )
                            .changed()
                        {
                            self.preview.key = None;
                        }
                    }
                });
        });

        match action {
            Some(Act::Add) => match self.editor.add_layer() {
                Ok(id) => {
                    self.preview_layers = None;
                    self.canvas.request_fit();
                    self.status = format!(
                        "Added layer '{id}' ({} layer(s) total)",
                        self.editor.project().layers.len()
                    );
                }
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Select(id)) => match self.editor.select_layer(Some(&id)) {
                Ok(()) => {
                    self.canvas.request_fit();
                    self.status = format!("Selected layer '{id}'");
                }
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Remove(id)) => match self.editor.remove_layer(&id) {
                Ok(()) => {
                    self.preview_layers = None;
                    self.refresh_buffers();
                    self.canvas.request_fit();
                    self.status = format!("Removed layer '{id}'");
                }
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Move(id, index)) => match self.editor.reorder_layer(&id, index) {
                Ok(()) => self.status = format!("Moved layer '{id}' to index {index}"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Mute(id, muted)) => match self.editor.set_layer_muted(&id, muted) {
                Ok(()) => self.status = format!("Layer '{id}' muted={muted}"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Solo(id, solo)) => match self.editor.set_layer_solo(&id, solo) {
                Ok(()) => self.status = format!("Layer '{id}' solo={solo}"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Rename(id, name)) => match self.editor.rename_layer(&id, &name) {
                Ok(()) => self.status = format!("Renamed layer '{id}'"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Mode(id, mode)) => match self.editor.set_layer_mode(&id, &mode) {
                Ok(()) => self.status = format!("Layer '{id}' blend mode = {mode}"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Opacity(id, opacity)) => match self.editor.set_layer_opacity(&id, opacity) {
                Ok(()) => self.status = format!("Layer '{id}' opacity = {opacity:.2}"),
                Err(e) => self.status = e.one_line(),
            },
            Some(Act::Mask(id, mask)) => match self.editor.set_layer_mask(&id, mask) {
                Ok(()) => self.status = format!("Updated layer '{id}' mask"),
                Err(e) => self.status = e.one_line(),
            },
            None => {}
        }
    }

    // ---- UI: palette -----------------------------------------------------------
    fn palette_ui(&mut self, ui: &mut Ui) {
        ui.heading("Nodes");
        ui.add(
            egui::TextEdit::singleline(&mut self.palette_search)
                .hint_text("Search nodes...")
                .desired_width(f32::INFINITY),
        );
        ui.add_space(2.0);
        let query = self.palette_search.trim().to_ascii_lowercase();
        let specs = node_specs();
        let reg = active_registry();
        let plugin_nodes: Vec<(String, String, NodeCategory, String, String)> = reg
            .nodes
            .iter()
            .map(|p| {
                (
                    p.id.clone(),
                    p.display_name.clone(),
                    p.category,
                    p.plugin_id.clone(),
                    p.description.clone(),
                )
            })
            .collect();
        let mut to_add: Option<String> = None;
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                let mut last_cat: Option<NodeCategory> = None;
                for spec in specs {
                    if !query.is_empty()
                        && !spec.id.to_ascii_lowercase().contains(&query)
                        && !spec.category.as_str().contains(&query)
                        && !spec.doc.to_ascii_lowercase().contains(&query)
                    {
                        continue;
                    }
                    if last_cat != Some(spec.category) {
                        last_cat = Some(spec.category);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(spec.category.as_str().to_ascii_uppercase())
                                .small()
                                .color(canvas::category_color(spec.category)),
                        );
                    }
                    let resp = ui
                        .add(
                            egui::Button::new(RichText::new(spec.id).monospace())
                                .small()
                                .min_size(egui::vec2(ui.available_width(), 20.0)),
                        )
                        .on_hover_text(format!("{}\n\nClick to add to the canvas.", spec.doc));
                    if resp.clicked() {
                        to_add = Some(spec.id.to_string());
                    }
                }
                // Plugin-supplied nodes are listed in their declared category and
                // marked as plugin-supplied in the palette.
                if !plugin_nodes.is_empty() {
                    let mut shown_categories: Vec<NodeCategory> = Vec::new();
                    for (id, display, cat, plugin_id, desc) in &plugin_nodes {
                        if !query.is_empty()
                            && !id.to_ascii_lowercase().contains(&query)
                            && !display.to_ascii_lowercase().contains(&query)
                            && !cat.as_str().contains(&query)
                            && !desc.to_ascii_lowercase().contains(&query)
                            && !plugin_id.to_ascii_lowercase().contains(&query)
                        {
                            continue;
                        }
                        if !shown_categories.contains(cat) {
                            shown_categories.push(*cat);
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("{} · PLUGIN-SUPPLIED", cat.as_str().to_ascii_uppercase()))
                                    .small()
                                    .color(canvas::category_color(*cat)),
                            );
                        }
                        let resp = ui
                            .add(
                                egui::Button::new(RichText::new(format!("{id}  [plugin]")).monospace())
                                    .small()
                                    .min_size(egui::vec2(ui.available_width(), 20.0)),
                            )
                            .on_hover_text(format!(
                                "{display} (plugin-supplied by {plugin_id})\n\n{desc}\n\nClick to add to the canvas."
                            ));
                        if resp.clicked() {
                            to_add = Some(id.clone());
                        }
                    }
                }
                if last_cat.is_none() && plugin_nodes.is_empty() {
                    ui.label("No nodes match the search.");
                }
            });
        if let Some(node_type) = to_add {
            if let Some(node) = canvas::new_node_at_center(&self.editor, &self.canvas, &node_type) {
                let id = node.id.clone();
                match self.editor.add_node(node) {
                    Ok(()) => {
                        let _ = self.editor.select(Some(&id));
                        self.label_edit = None;
                        self.status = format!("Added node '{id}' ({node_type})");
                    }
                    Err(e) => self.status = e.one_line(),
                }
            }
        }
    }

    // ---- UI: preview -----------------------------------------------------------
    fn preview_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Live preview").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!("eval {} px", self.preview.eval_res))
                        .small()
                        .color(Color32::from_gray(140)),
                );
            });
        });
        if let Some(tex) = &self.preview.lit {
            ui.add(egui::Image::new((tex.id(), egui::vec2(296.0, 296.0))));
        } else if let Some(err) = &self.preview.eval_error {
            ui.colored_label(
                Color32::from_rgb(240, 130, 130),
                format!("Cannot evaluate the graph:\n{}", err.error.message),
            );
        } else if let Some(err) = &self.preview.lit_error {
            ui.colored_label(
                Color32::from_rgb(240, 130, 130),
                format!("Lit preview unavailable:\n{err}"),
            );
        } else {
            ui.allocate_space(egui::vec2(296.0, 60.0));
            ui.label("No lit preview yet.");
        }
        if let Some(info) = &self.preview.info {
            let text = if self.preview.software {
                format!("{info} - software rasteriser (no hardware GPU)")
            } else {
                info.clone()
            };
            ui.label(RichText::new(text).small().color(if self.preview.software {
                Color32::from_rgb(220, 190, 120)
            } else {
                Color32::from_gray(160)
            }));
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("2x2 tiled").strong());
            let current = MAP_KEYS[self.preview_map];
            egui::ComboBox::from_id_salt("tiled-map-combo")
                .selected_text(current)
                .width(96.0)
                .show_ui(ui, |ui| {
                    for (i, key) in MAP_KEYS.iter().enumerate() {
                        if ui
                            .selectable_value(&mut self.preview_map, i, *key)
                            .changed()
                        {
                            self.preview.key = None;
                        }
                    }
                });
            egui::ComboBox::from_id_salt("preview-normal-combo")
                .selected_text(self.preview_convention.as_str())
                .width(76.0)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_value(
                            &mut self.preview_convention,
                            NormalConvention::OpenGl,
                            "opengl",
                        )
                        .changed()
                    {
                        self.preview.key = None;
                    }
                    if ui
                        .selectable_value(
                            &mut self.preview_convention,
                            NormalConvention::DirectX,
                            "directx",
                        )
                        .changed()
                    {
                        self.preview.key = None;
                    }
                });
        });
        if let Some(tex) = &self.preview.tiled {
            ui.add(egui::Image::new((tex.id(), egui::vec2(160.0, 160.0))));
        }
    }

    // ---- UI: inspector ---------------------------------------------------------
    fn inspector_ui(&mut self, ui: &mut Ui) {
        let project = self.editor.project().clone();
        let selected = self.editor.selected().map(|s| s.to_string());
        let Some(node_id) = selected else {
            self.project_settings_ui(ui, &project);
            return;
        };
        let Some(node) = project.node(&node_id).cloned() else {
            self.project_settings_ui(ui, &project);
            return;
        };
        if node.node_type == GROUP_NODE_TYPE {
            self.group_inspector_ui(ui, &project, &node);
            return;
        }
        let reg = active_registry();
        let Some(lookup) = NodeLookup::get(&reg, &node.node_type) else {
            ui.label(format!("Unknown node type '{}'", node.node_type));
            return;
        };
        if lookup.is_plugin() {
            let display = lookup.display_name().to_string();
            let doc = lookup.doc().to_string();
            let category = lookup.category();
            let params = lookup.params();
            let inputs = lookup.inputs();
            let outputs = lookup.outputs();
            self.dynamic_inspector_ui(
                ui,
                &node_id,
                &project,
                &node,
                &display,
                &node.node_type,
                &doc,
                category,
                true,
                &params,
                &inputs,
                &outputs,
                None,
            );
            return;
        }
        let spec = match lookup {
            NodeLookup::Builtin(spec) => spec,
            NodeLookup::Plugin(_) => unreachable!(),
        };

        ui.horizontal(|ui| {
            ui.label(RichText::new("Inspector").strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Delete node")
                    .on_hover_text("Remove this node and its connections")
                    .clicked()
                {
                    match self.editor.remove_node(&node_id) {
                        Ok(()) => {
                            self.status = format!("Removed node '{node_id}'");
                            self.label_edit = None;
                        }
                        Err(e) => self.status = e.one_line(),
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(&node.id).monospace().strong());
            ui.label(
                RichText::new(format!("({})", spec.id))
                    .color(canvas::category_color(spec.category)),
            );
        });
        ui.label(
            RichText::new(spec.doc)
                .small()
                .color(Color32::from_gray(165)),
        );
        ui.add_space(4.0);

        // Display label.
        let key = format!("label:{node_id}");
        if self
            .label_edit
            .as_ref()
            .map(|(id, _)| id != &key)
            .unwrap_or(true)
        {
            self.label_edit = Some((key.clone(), node.name.clone().unwrap_or_default()));
        }
        ui.horizontal(|ui| {
            ui.label("Label");
            let buf = &mut self.label_edit.as_mut().unwrap().1;
            let resp = ui.add(
                egui::TextEdit::singleline(buf)
                    .hint_text(&node.id)
                    .desired_width(150.0),
            );
            if resp.lost_focus() {
                let new_label = if buf.trim().is_empty() {
                    None
                } else {
                    Some(buf.trim().to_string())
                };
                if new_label.as_deref() != node.name.as_deref() {
                    if let Err(e) = self.editor.set_label(&node_id, new_label) {
                        self.status = e.one_line();
                    }
                }
            }
        });

        // Parameters.
        ui.add_space(4.0);
        ui.label(RichText::new("Parameters").strong());
        if spec.params.is_empty() {
            ui.label(
                RichText::new("This node has no parameters.")
                    .italics()
                    .small(),
            );
        }
        for param in spec.params {
            self.param_row(ui, &node_id, &spec, param, &node.params);
        }

        // Connections.
        ui.add_space(6.0);
        ui.label(RichText::new("Connections").strong());
        for port in spec.inputs {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}:", port.name)).monospace().small());
                match project.input_connection(&node.id, port.name) {
                    Some(conn) => {
                        ui.label(
                            RichText::new(format!("{}.{}", conn.from_node, conn.from_port))
                                .monospace()
                                .small()
                                .color(Color32::from_rgb(150, 190, 240)),
                        );
                        if ui.small_button("x").on_hover_text("Disconnect").clicked() {
                            let _ = self.editor.disconnect(&node_id, port.name);
                            self.status = format!("Disconnected {node_id}.{}", port.name);
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(if port.optional { "optional" } else { "missing" })
                                .small()
                                .color(if port.optional {
                                    Color32::from_gray(130)
                                } else {
                                    Color32::from_rgb(230, 120, 120)
                                }),
                        );
                    }
                }
            });
        }
        if !spec.outputs.is_empty() {
            let outs: Vec<String> = spec
                .outputs
                .iter()
                .map(|p| format!("{}:{}", p.name, p.ty.as_str()))
                .collect();
            ui.label(
                RichText::new(format!("Outputs: {}", outs.join(", ")))
                    .small()
                    .color(Color32::from_gray(150)),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn dynamic_inspector_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        project: &Project,
        node: &Node,
        display: &str,
        subtitle: &str,
        doc: &str,
        category: NodeCategory,
        plugin_supplied: bool,
        params: &[ParamInfo],
        inputs: &[PortInfo],
        outputs: &[PortInfo],
        group_id: Option<&str>,
    ) {
        ui.horizontal(|ui| {
            ui.label(RichText::new("Inspector").strong());
            if plugin_supplied {
                ui.label(
                    RichText::new("PLUGIN-SUPPLIED")
                        .small()
                        .color(Color32::from_rgb(120, 220, 190)),
                );
            } else if group_id.is_some() {
                ui.label(
                    RichText::new("GROUP")
                        .small()
                        .color(Color32::from_rgb(240, 196, 120)),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Delete node")
                    .on_hover_text("Remove this node and its connections")
                    .clicked()
                {
                    match self.editor.remove_node(node_id) {
                        Ok(()) => {
                            self.status = format!("Removed node '{node_id}'");
                            self.label_edit = None;
                        }
                        Err(e) => self.status = e.one_line(),
                    }
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new(&node.id).monospace().strong());
            ui.label(
                RichText::new(format!("({subtitle})")).color(if group_id.is_some() {
                    Color32::from_rgb(220, 170, 92)
                } else {
                    canvas::category_color(category)
                }),
            );
        });
        ui.label(
            RichText::new(format!("{display} — {doc}"))
                .small()
                .color(Color32::from_gray(165)),
        );
        if let Some(gid) = group_id {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui
                    .button("Open nested view")
                    .on_hover_text("Open this group definition as a nested graph view")
                    .clicked()
                {
                    match self.editor.open_group_node(node_id) {
                        Ok(()) => {
                            self.canvas.request_fit();
                            self.status = format!("Opened nested view of group '{gid}'");
                        }
                        Err(e) => self.status = e.one_line(),
                    }
                }
                if ui
                    .button("Ungroup")
                    .on_hover_text("Expand this group instance back into top-level nodes")
                    .clicked()
                {
                    match self.editor.ungroup_node(node_id) {
                        Ok(ids) => {
                            self.canvas.request_fit();
                            self.group_message =
                                format!("Ungrouped '{node_id}' into {} node(s)", ids.len());
                            self.group_message_error = false;
                            self.status = self.group_message.clone();
                        }
                        Err(e) => {
                            self.group_message = e.one_line();
                            self.group_message_error = true;
                            self.status = self.group_message.clone();
                        }
                    }
                }
            });
            ui.label(
                RichText::new("Edit exposed ports in the Groups panel.")
                    .small()
                    .color(Color32::from_gray(140)),
            );
        }
        ui.add_space(4.0);

        // Display label.
        let key = format!("label:{node_id}");
        if self
            .label_edit
            .as_ref()
            .map(|(id, _)| id != &key)
            .unwrap_or(true)
        {
            self.label_edit = Some((key.clone(), node.name.clone().unwrap_or_default()));
        }
        ui.horizontal(|ui| {
            ui.label("Label");
            let buf = &mut self.label_edit.as_mut().unwrap().1;
            let resp = ui.add(
                egui::TextEdit::singleline(buf)
                    .hint_text(&node.id)
                    .desired_width(150.0),
            );
            if resp.lost_focus() {
                let new_label = if buf.trim().is_empty() {
                    None
                } else {
                    Some(buf.trim().to_string())
                };
                if new_label.as_deref() != node.name.as_deref() {
                    if let Err(e) = self.editor.set_label(node_id, new_label) {
                        self.status = e.one_line();
                    }
                }
            }
        });

        // Parameters.
        ui.add_space(4.0);
        ui.label(RichText::new("Parameters").strong());
        if params.is_empty() {
            ui.label(
                RichText::new(if group_id.is_some() {
                    "This group exposes no parameters."
                } else {
                    "This node has no parameters."
                })
                .italics()
                .small(),
            );
        }
        for info in params {
            self.param_row_info(ui, node_id, info, &node.params);
        }

        // Connections.
        ui.add_space(6.0);
        ui.label(RichText::new("Connections").strong());
        for port in inputs {
            ui.horizontal(|ui| {
                ui.label(RichText::new(format!("{}:", port.name)).monospace().small());
                match project.input_connection(&node.id, &port.name) {
                    Some(conn) => {
                        ui.label(
                            RichText::new(format!("{}.{}", conn.from_node, conn.from_port))
                                .monospace()
                                .small()
                                .color(Color32::from_rgb(150, 190, 240)),
                        );
                        if ui.small_button("x").on_hover_text("Disconnect").clicked() {
                            let _ = self.editor.disconnect(node_id, &port.name);
                            self.status = format!("Disconnected {node_id}.{}", port.name);
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(if port.optional { "optional" } else { "missing" })
                                .small()
                                .color(if port.optional {
                                    Color32::from_gray(130)
                                } else {
                                    Color32::from_rgb(230, 120, 120)
                                }),
                        );
                    }
                }
            });
        }
        if !outputs.is_empty() {
            let outs: Vec<String> = outputs
                .iter()
                .map(|p| format!("{}:{}", p.name, p.ty.as_str()))
                .collect();
            ui.label(
                RichText::new(format!("Outputs: {}", outs.join(", ")))
                    .small()
                    .color(Color32::from_gray(150)),
            );
        }
    }

    fn group_inspector_ui(&mut self, ui: &mut Ui, project: &Project, node: &Node) {
        let gid = node.group.clone().unwrap_or_default();
        let def = project.groups.iter().find(|g| g.id == gid);
        let display = def.map(|d| d.name.clone()).unwrap_or_else(|| gid.clone());
        let doc = match def {
            Some(d) if !d.description.trim().is_empty() => d.description.clone(),
            _ => "Saved subgraph evaluated by the existing engine. Double-click the node or press Open nested view to inspect its internals.".to_string(),
        };
        let reg = active_registry();
        let inputs = groups::node_inputs(project, node, &reg).unwrap_or_default();
        let outputs = groups::node_outputs(project, node, &reg).unwrap_or_default();
        let params = self.editor.param_infos_for_node(&node.id);
        self.dynamic_inspector_ui(
            ui,
            &node.id,
            project,
            node,
            &display,
            &format!("group: {gid}"),
            &doc,
            NodeCategory::Operation,
            false,
            &params,
            &inputs,
            &outputs,
            Some(&gid),
        );
    }

    fn param_row_info(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        info: &ParamInfo,
        raw: &BTreeMap<String, Json>,
    ) {
        let name = info.name.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).monospace().small())
                .on_hover_text(&info.doc);
            let current = raw
                .get(&name)
                .cloned()
                .unwrap_or_else(|| info.default.clone());
            let mut changed_value: Option<Json> = None;
            match info.type_name.as_str() {
                "float" => {
                    let default = info.default.as_f64().unwrap_or(0.0) as f32;
                    let min = info.min.unwrap_or(-1.0e6) as f32;
                    let max = info.max.unwrap_or(1.0e6) as f32;
                    let mut v = current.as_f64().unwrap_or(default as f64) as f32;
                    let resp = ui.add(
                        egui::Slider::new(&mut v, min..=max)
                            .max_decimals(3)
                            .clamping(egui::SliderClamping::Always),
                    );
                    if resp.changed() {
                        let rounded = ((v as f64) * 1000.0).round() / 1000.0;
                        changed_value = Some(json!(rounded));
                    }
                }
                "int" => {
                    let default = info.default.as_i64().unwrap_or(0);
                    let min = info.min.unwrap_or(-1.0e9) as i64;
                    let max = info.max.unwrap_or(1.0e9) as i64;
                    let mut v = current.as_i64().unwrap_or(default);
                    let resp = ui.add(egui::DragValue::new(&mut v).range(min..=max).speed(0.25));
                    if resp.changed() {
                        changed_value = Some(json!(v));
                    }
                }
                "bool" => {
                    let mut v = current.as_bool().unwrap_or(false);
                    if ui.checkbox(&mut v, "").changed() {
                        changed_value = Some(json!(v));
                    }
                }
                "enum" => {
                    let cur = current.as_str().unwrap_or_default().to_string();
                    let mut next = cur.clone();
                    egui::ComboBox::from_id_salt(format!("dyn-param-{node_id}-{name}"))
                        .selected_text(cur.clone())
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for variant in &info.variants {
                                ui.selectable_value(&mut next, variant.clone(), variant);
                            }
                        });
                    if next != cur {
                        changed_value = Some(json!(next));
                    }
                }
                "color" => {
                    let hex = current.as_str().unwrap_or("#808080");
                    let mut rgb = parse_hex(hex).unwrap_or([0.5, 0.5, 0.5]);
                    let resp = ui.color_edit_button_rgb(&mut rgb);
                    ui.label(
                        RichText::new(to_hex(rgb))
                            .monospace()
                            .small()
                            .color(Color32::from_gray(160)),
                    );
                    if resp.changed() {
                        changed_value = Some(json!(to_hex(rgb)));
                    }
                }
                "text" => {
                    let cur = current.as_str().unwrap_or_default().to_string();
                    let key = format!("text:{node_id}:{name}");
                    self.param_text_buffers.entry(key.clone()).or_insert(cur);
                    let buf = self.param_text_buffers.get_mut(&key).unwrap();
                    let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(150.0));
                    if resp.changed() {
                        self.param_text_before
                            .entry(key.clone())
                            .or_insert_with(|| self.editor.project().clone());
                        let _ = self
                            .editor
                            .set_param_live(node_id, &name, json!(buf.clone()));
                    }
                    if resp.lost_focus() {
                        if let Some(before) = self.param_text_before.remove(&key) {
                            self.editor.commit_snapshot(before);
                        }
                    }
                }
                other => {
                    ui.label(RichText::new(format!("{other} ({current})")).small());
                }
            }
            if let Some(value) = changed_value {
                if let Err(e) = self.editor.set_param(node_id, &name, value) {
                    self.status = e.one_line();
                }
            }
            let is_modified = raw.contains_key(&name);
            if is_modified
                && ui
                    .small_button("reset")
                    .on_hover_text("Reset to the default value")
                    .clicked()
            {
                if let Err(e) = self.editor.reset_param(node_id, &name) {
                    self.status = e.one_line();
                }
                self.param_text_buffers
                    .remove(&format!("text:{node_id}:{name}"));
            }
        });
    }

    fn project_settings_ui(&mut self, ui: &mut Ui, project: &Project) {
        ui.label(RichText::new("Project").strong());
        ui.label(
            RichText::new("Select a node on the canvas to edit its parameters.")
                .small()
                .color(Color32::from_gray(150)),
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label("Name");
            let key = "project-name".to_string();
            self.param_text_buffers
                .entry(key.clone())
                .or_insert_with(|| project.name.clone());
            let buf = self.param_text_buffers.get_mut(&key).unwrap();
            let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(160.0));
            if resp.lost_focus() && resp.changed() {
                if let Err(e) = self.editor.set_name(buf) {
                    self.status = e.one_line();
                }
            }
        });
        ui.horizontal(|ui| {
            ui.label("Resolution");
            let mut res = project.resolution;
            let resp = ui.add(egui::DragValue::new(&mut res).range(64..=4096).speed(8));
            if resp.changed() && res != project.resolution {
                if let Err(e) = self.editor.set_resolution(res) {
                    self.status = e.one_line();
                }
            }
            ui.label("px");
        });
        ui.horizontal(|ui| {
            ui.label("Seed");
            let mut seed = project.seed;
            let resp = ui.add(egui::DragValue::new(&mut seed).speed(1));
            if resp.changed() && seed != project.seed {
                if let Err(e) = self.editor.set_seed(seed) {
                    self.status = e.one_line();
                }
            }
        });
        ui.add_space(4.0);
        ui.label(format!(
            "Nodes: {}   Connections: {}",
            project.nodes.len(),
            project.connections.len()
        ));
        ui.label(
            RichText::new(format!(
                "File: {}",
                self.path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(not saved yet)".to_string())
            ))
            .small()
            .color(Color32::from_gray(150)),
        );
        let problems = self.problems();
        if problems.is_empty() {
            ui.colored_label(Color32::from_rgb(130, 210, 150), "Graph is valid.");
        } else {
            ui.colored_label(
                Color32::from_rgb(240, 110, 110),
                format!("{} problem(s) - see the error list below.", problems.len()),
            );
        }
    }

    fn param_row(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        _spec: &NodeSpec,
        param: &ParamSpec,
        raw: &BTreeMap<String, Json>,
    ) {
        let name = param.name;
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).monospace().small())
                .on_hover_text(param.doc);
            let current = raw
                .get(name)
                .cloned()
                .unwrap_or_else(|| param.kind.default_json());
            let mut changed_value: Option<Json> = None;
            match &param.kind {
                ParamKind::Float { min, max, default } => {
                    let mut v = current.as_f64().unwrap_or(*default as f64) as f32;
                    let resp = ui.add(egui::Slider::new(&mut v, *min..=*max).max_decimals(3));
                    if resp.changed() {
                        let key = (node_id.to_string(), name.to_string());
                        if self.param_drag_before.is_none() {
                            self.param_drag_before =
                                Some((key.clone(), self.editor.project().clone()));
                        }
                        let rounded = ((v as f64) * 1000.0).round() / 1000.0;
                        let _ = self.editor.set_param_live(node_id, name, json!(rounded));
                        if !resp.dragged() {
                            if let Some((pending_key, before)) = self.param_drag_before.take() {
                                if pending_key == key {
                                    self.editor.commit_snapshot(before);
                                }
                            }
                        }
                    }
                    if resp.drag_stopped() {
                        if let Some((pending_key, before)) = self.param_drag_before.take() {
                            if pending_key == (node_id.to_string(), name.to_string()) {
                                self.editor.commit_snapshot(before);
                            }
                        }
                    }
                }
                ParamKind::Int { min, max, default } => {
                    let mut v = current.as_i64().unwrap_or(*default);
                    let resp = ui.add(egui::DragValue::new(&mut v).range(*min..=*max).speed(0.25));
                    if resp.changed() {
                        changed_value = Some(json!(v));
                    }
                }
                ParamKind::Bool { default } => {
                    let mut v = current.as_bool().unwrap_or(*default);
                    if ui.checkbox(&mut v, "").changed() {
                        changed_value = Some(json!(v));
                    }
                }
                ParamKind::Enum { variants, default } => {
                    let cur = current.as_str().unwrap_or(default).to_string();
                    let mut next = cur.clone();
                    egui::ComboBox::from_id_salt(format!("param-{node_id}-{name}"))
                        .selected_text(cur.clone())
                        .width(140.0)
                        .show_ui(ui, |ui| {
                            for variant in *variants {
                                ui.selectable_value(&mut next, (*variant).to_string(), *variant);
                            }
                        });
                    if next != cur {
                        changed_value = Some(json!(next));
                    }
                }
                ParamKind::Color { default } => {
                    let hex = current.as_str().unwrap_or(default);
                    let mut rgb = parse_hex(hex).unwrap_or([0.5, 0.5, 0.5]);
                    let resp = ui.color_edit_button_rgb(&mut rgb);
                    ui.label(
                        RichText::new(to_hex(rgb))
                            .monospace()
                            .small()
                            .color(Color32::from_gray(160)),
                    );
                    if resp.changed() {
                        changed_value = Some(json!(to_hex(rgb)));
                    }
                }
                ParamKind::Text { default } => {
                    let cur = current.as_str().unwrap_or(default).to_string();
                    let key = format!("text:{node_id}:{name}");
                    self.param_text_buffers.entry(key.clone()).or_insert(cur);
                    let buf = self.param_text_buffers.get_mut(&key).unwrap();
                    let resp = ui.add(egui::TextEdit::singleline(buf).desired_width(150.0));
                    if resp.changed() {
                        self.param_text_before
                            .entry(key.clone())
                            .or_insert_with(|| self.editor.project().clone());
                        let _ = self
                            .editor
                            .set_param_live(node_id, name, json!(buf.clone()));
                    }
                    if resp.lost_focus() {
                        if let Some(before) = self.param_text_before.remove(&key) {
                            self.editor.commit_snapshot(before);
                        }
                    }
                }
            }
            if let Some(value) = changed_value {
                if let Err(e) = self.editor.set_param(node_id, name, value) {
                    self.status = e.one_line();
                }
            }
            let is_modified = raw.contains_key(name);
            if is_modified
                && ui
                    .small_button("reset")
                    .on_hover_text("Reset to the default value")
                    .clicked()
            {
                if let Err(e) = self.editor.reset_param(node_id, name) {
                    self.status = e.one_line();
                }
                self.param_text_buffers
                    .remove(&format!("text:{node_id}:{name}"));
            }
        });
    }

    // ---- UI: error list --------------------------------------------------------
    fn errors_ui(&mut self, ui: &mut Ui, problems: &[Problem]) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(format!("Errors ({})", problems.len()))
                    .strong()
                    .color(Color32::from_rgb(245, 120, 120)),
            );
            ui.label(
                RichText::new(
                    "Click Locate to select the node and highlight the port that causes the error.",
                )
                .small()
                .color(Color32::from_gray(150)),
            );
        });
        egui::ScrollArea::vertical()
            .max_height(96.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, problem) in problems.iter().enumerate() {
                    ui.horizontal_wrapped(|ui| {
                        if problem.has_location() {
                            if ui.small_button("Locate").clicked() {
                                self.status = format!("locate:{i}");
                            }
                        }
                        ui.label(
                            RichText::new(format!(
                                "{}  {}",
                                problem.error.code(),
                                problem.error.message
                            ))
                            .monospace()
                            .small()
                            .color(Color32::from_rgb(255, 160, 160)),
                        );
                        if let Some(node) = &problem.node {
                            let target = match (&problem.port, &problem.param) {
                                (Some(port), _) => format!("{node}.{port}"),
                                (None, Some(param)) => format!("{node}.{param}"),
                                _ => node.clone(),
                            };
                            ui.label(
                                RichText::new(format!("-> {target}"))
                                    .monospace()
                                    .small()
                                    .color(Color32::from_rgb(150, 190, 240)),
                            );
                        }
                    });
                }
            });
    }

    // ---- UI: groups panel -----------------------------------------------------
    fn groups_panel_ui(&mut self, ui: &mut Ui) {
        #[derive(Clone)]
        enum Act {
            ToggleSelect(String),
            Create,
            SelectDef(String),
            TogglePort {
                group: String,
                is_input: bool,
                node: String,
                port: String,
            },
            RemovePort {
                group: String,
                is_input: bool,
                name: String,
            },
            RenamePort {
                group: String,
                is_input: bool,
                old: String,
                new: String,
            },
            SelectInstance(String),
            Open(String),
            Ungroup(String),
        }
        let project = self.editor.project().clone();
        let selected_def = self.editor.selected_group().map(|s| s.to_string());
        let selected_instance = self.editor.selected().map(|s| s.to_string());
        let group_sel = self.editor.group_selection().to_vec();
        let mut name_buf = self.group_name_buffer.clone();
        let mut buffers = std::mem::take(&mut self.expose_name_buffers);
        let mut action: Option<Act> = None;
        ui.horizontal(|ui| {
            ui.heading("Groups");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} defs · {} instances",
                        project.groups.len(),
                        project
                            .nodes
                            .iter()
                            .filter(|n| n.node_type == GROUP_NODE_TYPE)
                            .count()
                    ))
                    .small()
                    .color(Color32::from_gray(145)),
                );
            });
        });
        ui.label(
            RichText::new("Saved subgraphs stored in the .glaze document. Group nodes draw as one node with their exposed ports.")
                .small()
                .color(Color32::from_gray(150)),
        );
        ui.separator();
        ui.label(
            RichText::new("1. Select top-level nodes to group")
                .strong()
                .small(),
        );
        egui::ScrollArea::vertical()
            .id_salt("groups-node-select")
            .max_height(108.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for n in &project.nodes {
                    let mut checked = group_sel.contains(&n.id);
                    let label = format!("{}  [{}]", n.id, n.node_type);
                    if ui.checkbox(&mut checked, label).changed() {
                        action = Some(Act::ToggleSelect(n.id.clone()));
                    }
                }
            });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Name").small());
            ui.add(
                egui::TextEdit::singleline(&mut name_buf)
                    .hint_text("Group name")
                    .desired_width(170.0),
            );
            let can_create = !group_sel.is_empty() && !name_buf.trim().is_empty();
            if ui
                .add_enabled(can_create, egui::Button::new("Create Group"))
                .on_hover_text("Replace the selected nodes with one group instance and expose its boundary connections")
                .clicked()
            {
                action = Some(Act::Create);
            }
        });
        if group_sel.is_empty() {
            ui.label(
                RichText::new("Tip: tick one or more nodes above. When none are ticked, the canvas selection is used.")
                    .small()
                    .color(Color32::from_gray(140)),
            );
        }
        ui.separator();
        ui.label(RichText::new("2. Group definitions").strong().small());
        if project.groups.is_empty() {
            ui.label(
                RichText::new("No groups yet. Select nodes and press Create Group.")
                    .small()
                    .color(Color32::from_gray(150)),
            );
        }
        for def in &project.groups {
            let label = format!("{}  ({}) — {} node(s)", def.name, def.id, def.nodes.len());
            if ui
                .selectable_label(
                    selected_def.as_deref() == Some(def.id.as_str()),
                    RichText::new(label).small(),
                )
                .clicked()
            {
                action = Some(Act::SelectDef(def.id.clone()));
            }
        }
        if let Some(def_id) = selected_def.as_deref() {
            if let Some(def) = project.groups.iter().find(|g| g.id == def_id) {
                ui.add_space(3.0);
                ui.label(
                    RichText::new(format!("Exposed ports · {}", def.name))
                        .small()
                        .strong(),
                );
                let ports: Vec<InternalGroupPort> = self.editor.group_internal_ports(def_id);
                egui::ScrollArea::vertical()
                    .id_salt("groups-ports")
                    .max_height(154.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for p in &ports {
                            ui.horizontal(|ui| {
                                let mut on = p.exposed_as.is_some();
                                let io = if p.is_input { "in" } else { "out" };
                                let label =
                                    format!("{io}  {}:{} ({})", p.node, p.port, p.ty.as_str());
                                if ui.checkbox(&mut on, label).changed() {
                                    action = Some(Act::TogglePort {
                                        group: def_id.to_string(),
                                        is_input: p.is_input,
                                        node: p.node.clone(),
                                        port: p.port.clone(),
                                    });
                                }
                                if let Some(exposed) = &p.exposed_as {
                                    let key =
                                        format!("expose:{}:{}:{}:{}", def_id, io, p.node, p.port);
                                    let buf = buffers
                                        .entry(key.clone())
                                        .or_insert_with(|| exposed.clone());
                                    let resp = ui
                                        .add(egui::TextEdit::singleline(buf).desired_width(104.0));
                                    if resp.lost_focus() && buf.trim() != exposed {
                                        action = Some(Act::RenamePort {
                                            group: def_id.to_string(),
                                            is_input: p.is_input,
                                            old: exposed.clone(),
                                            new: buf.trim().to_string(),
                                        });
                                    }
                                    if ui
                                        .small_button("x")
                                        .on_hover_text("Hide this exposed port")
                                        .clicked()
                                    {
                                        action = Some(Act::RemovePort {
                                            group: def_id.to_string(),
                                            is_input: p.is_input,
                                            name: exposed.clone(),
                                        });
                                    }
                                }
                            });
                        }
                        if ports.is_empty() {
                            ui.label(
                                RichText::new("This group has no internal input/output ports.")
                                    .small()
                                    .color(Color32::from_gray(150)),
                            );
                        }
                    });
                ui.label(
                    RichText::new("Tick a port to expose it; edit the exposed name; x hides it.")
                        .small()
                        .color(Color32::from_gray(140)),
                );
            }
        }
        ui.separator();
        ui.label(RichText::new("3. Group instances").strong().small());
        let instances: Vec<&Node> = project
            .nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE)
            .collect();
        if instances.is_empty() {
            ui.label(
                RichText::new("No group instances on the canvas.")
                    .small()
                    .color(Color32::from_gray(150)),
            );
        }
        for n in instances {
            let gname = n
                .group
                .as_deref()
                .and_then(|gid| project.groups.iter().find(|g| g.id == gid))
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "(missing group)".to_string());
            ui.horizontal(|ui| {
                let label = format!("{}  →  {}", n.label(), gname);
                if ui
                    .selectable_label(
                        selected_instance.as_deref() == Some(n.id.as_str()),
                        RichText::new(label).small(),
                    )
                    .clicked()
                {
                    action = Some(Act::SelectInstance(n.id.clone()));
                }
                if ui
                    .small_button("Open")
                    .on_hover_text("Open nested group view")
                    .clicked()
                {
                    action = Some(Act::Open(n.id.clone()));
                }
                if ui
                    .small_button("Ungroup")
                    .on_hover_text("Expand this instance into top-level nodes")
                    .clicked()
                {
                    action = Some(Act::Ungroup(n.id.clone()));
                }
            });
        }
        if !self.group_message.is_empty() {
            ui.separator();
            ui.colored_label(
                if self.group_message_error {
                    Color32::from_rgb(245, 130, 130)
                } else {
                    Color32::from_rgb(140, 215, 160)
                },
                RichText::new(&self.group_message).small(),
            );
        }
        ui.separator();
        ui.label(
            RichText::new(
                "Double-click a group node on the canvas or press Open to enter its nested view.",
            )
            .small()
            .color(Color32::from_gray(140)),
        );
        self.group_name_buffer = name_buf.clone();
        self.expose_name_buffers = buffers;
        match action {
            Some(Act::ToggleSelect(id)) => self.editor.toggle_group_selection(&id),
            Some(Act::Create) => match self.editor.create_group_from_selection(&name_buf) {
                Ok(r) => {
                    self.group_message =
                        format!("Created group '{}' (instance '{}')", r.group_id, r.node_id);
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                    self.expose_name_buffers.clear();
                    self.canvas.request_fit();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::SelectDef(id)) => {
                self.editor.select_group_definition(Some(&id));
                self.group_message = format!("Editing exposed ports of group '{id}'");
                self.group_message_error = false;
            }
            Some(Act::TogglePort {
                group,
                is_input,
                node,
                port,
            }) => match self
                .editor
                .toggle_exposed_port(&group, is_input, &node, &port)
            {
                Ok(Some(name)) => {
                    self.group_message =
                        format!("Exposed {}.{} as '{name}' on group '{group}'", node, port);
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                    self.canvas.request_fit();
                }
                Ok(None) => {
                    self.group_message =
                        format!("Hid exposed port for {node}.{port} on group '{group}'");
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                    self.canvas.request_fit();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::RemovePort {
                group,
                is_input,
                name,
            }) => match self.editor.remove_exposed_port(&group, is_input, &name) {
                Ok(()) => {
                    self.group_message =
                        format!("Removed exposed port '{name}' from group '{group}'");
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                    self.canvas.request_fit();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::RenamePort {
                group,
                is_input,
                old,
                new,
            }) => match self
                .editor
                .rename_exposed_port(&group, is_input, &old, &new)
            {
                Ok(()) => {
                    self.group_message = format!("Renamed exposed port '{old}' to '{new}'");
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                    self.expose_name_buffers.clear();
                    self.canvas.request_fit();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::SelectInstance(id)) => {
                if let Err(e) = self.editor.select(Some(&id)) {
                    self.status = e.one_line();
                } else {
                    if let Some(gid) = project.node(&id).and_then(|n| n.group.clone()) {
                        self.editor.select_group_definition(Some(&gid));
                    }
                    self.status = format!("Selected group instance '{id}'");
                }
            }
            Some(Act::Open(id)) => match self.editor.open_group_node(&id) {
                Ok(()) => {
                    self.canvas.request_fit();
                    self.status = format!("Opened nested view of group instance '{id}'");
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::Ungroup(id)) => match self.editor.ungroup_node(&id) {
                Ok(ids) => {
                    self.canvas.request_fit();
                    self.group_message =
                        format!("Ungrouped '{id}' into {} top-level node(s)", ids.len());
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            None => {}
        }
    }

    // ---- UI: plugins panel ----------------------------------------------------
    fn plugins_panel_ui(&mut self, ui: &mut Ui) {
        let dir = self.plugins_dir.clone();
        let reg = self.plugins.clone();
        let mut reload = false;
        ui.horizontal(|ui| {
            ui.heading("Plugins");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button("Reload")
                    .on_hover_text("Reload plugin specs from the plugins folder")
                    .clicked()
                {
                    reload = true;
                }
            });
        });
        ui.label(
            RichText::new(format!("Folder: {}", dir.display()))
                .small()
                .monospace()
                .color(Color32::from_gray(150)),
        );
        ui.label(
            RichText::new(format!(
                "{} installed plugin(s) · {} node type(s) · {} validation issue(s)",
                reg.plugins.len(),
                reg.nodes.len(),
                reg.issues.len()
            ))
            .small()
            .color(Color32::from_gray(165)),
        );
        if !self.plugins_message.is_empty() {
            ui.label(
                RichText::new(&self.plugins_message)
                    .small()
                    .color(Color32::from_rgb(140, 215, 160)),
            );
        }
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("plugins-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if reg.plugins.is_empty() {
                    ui.label(
                        RichText::new(format!(
                            "No plugins installed in {}. Put signed-off JSON specs (*.json) in that folder and press Reload.",
                            dir.display()
                        ))
                        .small()
                        .color(Color32::from_gray(160)),
                    );
                }
                for plugin in &reg.plugins {
                    ui.label(
                        RichText::new(&plugin.name)
                            .strong()
                            .color(Color32::from_rgb(130, 225, 195)),
                    );
                    ui.label(
                        RichText::new(format!("id: {}  ·  {}", plugin.id, plugin.source.display()))
                            .small()
                            .monospace()
                            .color(Color32::from_gray(145)),
                    );
                    if !plugin.description.trim().is_empty() {
                        ui.label(
                            RichText::new(&plugin.description)
                                .small()
                                .color(Color32::from_gray(175)),
                        );
                    }
                    for node_id in &plugin.node_ids {
                        if let Some(pn) = reg.node(node_id) {
                            ui.add_space(2.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.label(
                                    RichText::new(format!("node: {}", pn.id))
                                        .monospace()
                                        .small()
                                        .strong(),
                                );
                                ui.label(
                                    RichText::new(format!("{} — plugin-supplied", pn.display_name))
                                        .small()
                                        .color(Color32::from_rgb(120, 215, 190)),
                                );
                            });
                            let outputs: Vec<String> = reg
                                .nodes
                                .iter()
                                .find(|n| n.id == pn.id)
                                .map(|n| {
                                    NodeLookup::Plugin(n)
                                        .outputs()
                                        .into_iter()
                                        .map(|p| format!("{}:{}", p.name, p.ty.as_str()))
                                        .collect()
                                })
                                .unwrap_or_default();
                            ui.label(
                                RichText::new(format!(
                                    "category: {}  ·  {} parameter(s)  ·  outputs: {}",
                                    pn.category.as_str(),
                                    pn.params.len(),
                                    if outputs.is_empty() { "(none)".to_string() } else { outputs.join(", ") }
                                ))
                                .small()
                                .color(Color32::from_gray(155)),
                            );
                            if !pn.description.trim().is_empty() {
                                ui.label(
                                    RichText::new(&pn.description)
                                        .small()
                                        .color(Color32::from_gray(170)),
                                );
                            }
                        }
                    }
                    ui.add_space(5.0);
                    ui.separator();
                }
                if !reg.issues.is_empty() {
                    ui.label(
                        RichText::new(format!("Validation errors ({} skipped)", reg.issues.len()))
                            .strong()
                            .color(Color32::from_rgb(245, 130, 130)),
                    );
                    for issue in &reg.issues {
                        ui.label(
                            RichText::new(format!("{}: {}", issue.path, issue.message))
                                .small()
                                .color(Color32::from_rgb(250, 160, 160)),
                        );
                    }
                    ui.add_space(4.0);
                }
                ui.label(
                    RichText::new("Plugins are signed-off plain JSON specs. No native code is loaded or executed. A malformed spec is reported here and skipped; it never crashes the editor.")
                        .small()
                        .color(Color32::from_gray(145)),
                );
            });
        if reload {
            let (dir, reg) = load_plugin_registry();
            set_active_registry(reg.clone());
            self.plugins = reg;
            self.plugins_dir = dir;
            self.preview.key = None;
            self.plugins_message = format!(
                "Reloaded: {} plugin(s), {} node type(s), {} validation issue(s)",
                self.plugins.plugins.len(),
                self.plugins.nodes.len(),
                self.plugins.issues.len()
            );
            self.status = format!(
                "Reloaded plugins from {}: {} installed, {} issue(s)",
                self.plugins_dir.display(),
                self.plugins.plugins.len(),
                self.plugins.issues.len()
            );
            self.refresh_buffers();
        }
    }

    // ---- UI: library and batch workers ---------------------------------------
    fn start_library_worker(&mut self, ctx: &egui::Context) {
        if self.library.loading {
            return;
        }
        let source = self.library.source_dir.clone();
        let library_dir = self.library.library_dir.clone();
        let (tx, rx) = mpsc::channel();
        self.library.rx = Some(rx);
        self.library.loading = true;
        self.library.worker_done = false;
        self.library.worker_started = true;
        self.library.error = None;
        self.library.source_snapshot = library::source_snapshot(&source).ok();
        self.library.last_watch_check = Some(std::time::Instant::now());
        self.library.message = format!("Scanning '{}' in a worker thread...", source.display());
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let result = library::scan_library(&source, &library_dir)
                .and_then(|index| {
                    library::refresh_thumbnails(
                        &library_dir,
                        &index,
                        library::DEFAULT_THUMB_SIZE,
                    )
                    .map(|report| (index, report))
                })
                .map_err(|e| e.one_line());
            let _ = tx.send(result);
            repaint.request_repaint();
        });
    }

    fn poll_workers(&mut self, ctx: &egui::Context) {
        let lib_msg = self.library.rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(res) => Some(res),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("library worker stopped".to_string())),
        });
        if let Some(msg) = lib_msg {
            self.library.rx = None;
            self.library.loading = false;
            self.library.worker_done = true;
            match msg {
                Ok((index, report)) => {
                    self.library.entries = index.entries.clone();
                    if self.library.selected.is_none() {
                        self.library.selected = index.entries.first().map(|e| e.id.clone());
                    }
                    let failed = report.failed.len();
                    self.library.message = format!(
                        "{} entries: {} thumbnails rendered, {} reused, {} failed; {} skipped file(s)",
                        index.entries.len(),
                        report.generated.len(),
                        report.reused.len(),
                        failed,
                        index.skipped.len()
                    );
                    self.library.index = Some(index);
                    if failed > 0 {
                        self.library.error = Some(format!(
                            "{} thumbnail(s) could not be rendered: {}",
                            failed,
                            report
                                .failed
                                .iter()
                                .take(3)
                                .map(|(id, err)| format!("{id}: {err}"))
                                .collect::<Vec<_>>()
                                .join("; ")
                        ));
                    }
                    self.status = format!("Library: {}", self.library.message);
                }
                Err(e) => {
                    self.library.error = Some(e.clone());
                    self.library.message = format!("Library scan failed: {e}");
                }
            }
            ctx.request_repaint();
        }

        let mut batch_msgs: Vec<BatchWorkerMsg> = Vec::new();
        let mut batch_disconnected = false;
        if let Some(rx) = self.batch.rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(msg) => batch_msgs.push(msg),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        batch_disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut batch_done: Option<Result<BatchReport, String>> = None;
        for msg in batch_msgs {
            match msg {
                BatchWorkerMsg::Progress(BatchProgress::Started { index, total, id }) => {
                    if let Some(slot) = self.batch.statuses.get_mut(index.saturating_sub(1)) {
                        *slot = "running".to_string();
                    }
                    self.batch.progress_total = total;
                    self.batch.progress_active = Some((index, id.clone()));
                    self.batch.message = format!("Running job {index}/{total}: {id}");
                }
                BatchWorkerMsg::Progress(BatchProgress::Finished {
                    index,
                    total,
                    id: _,
                    status,
                }) => {
                    if let Some(slot) = self.batch.statuses.get_mut(index.saturating_sub(1)) {
                        *slot = status.as_str().to_string();
                    }
                    self.batch.progress_total = total;
                    self.batch.progress_done = (self.batch.progress_done + 1).min(total);
                    if self
                        .batch
                        .progress_active
                        .as_ref()
                        .map(|(active, _)| *active == index)
                        .unwrap_or(false)
                    {
                        self.batch.progress_active = None;
                    }
                }
                BatchWorkerMsg::Done(res) => batch_done = Some(res),
            }
        }
        if batch_done.is_none() && batch_disconnected && self.batch.rx.is_some() {
            batch_done = Some(Err("batch worker stopped without a report".to_string()));
        }
        if let Some(msg) = batch_done {
            self.batch.rx = None;
            self.batch.running = false;
            self.batch.cancel = None;
            self.batch.progress_active = None;
            match msg {
                Ok(report) => {
                    self.batch.progress_total = report.total_jobs;
                    self.batch.progress_done = report.total_jobs;
                    for (i, job) in self.batch.jobs.iter().enumerate() {
                        let id = job.effective_id(i);
                        if let Some(res) = report.jobs.iter().find(|r| r.id == id) {
                            self.batch.statuses[i] = res.status.as_str().to_string();
                        }
                    }
                    self.batch.message = format!(
                        "Finished: {} ok, {} failed, {} cancelled in {} ms; report: {}",
                        report.ok,
                        report.failed,
                        report.cancelled,
                        report.total_wall_ms,
                        batch::batch_report_path(&self.batch.job_file).display()
                    );
                    self.batch.error = None;
                    self.batch.report = Some(report);
                }
                Err(e) => {
                    self.batch.error = Some(e.clone());
                    self.batch.message = format!("Batch run failed: {e}");
                    if let Ok(report) = batch::load_batch_report(&self.batch.job_file) {
                        self.batch.report = Some(report);
                    }
                }
            }
            ctx.request_repaint();
        }

        if self.library.loading {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if self.batch.running {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    /// Poll the library source folder while the Library panel is open and rescan when
    /// project files are added, removed or changed (watch folder in the editor).
    fn check_library_watch(&mut self, ctx: &egui::Context) {
        if !self.show_library_panel || !self.library.auto_watch || self.library.loading {
            return;
        }
        let now = std::time::Instant::now();
        let due = self
            .library
            .last_watch_check
            .map(|t| now.duration_since(t) >= std::time::Duration::from_millis(1500))
            .unwrap_or(true);
        if !due {
            ctx.request_repaint_after(std::time::Duration::from_millis(1500));
            return;
        }
        self.library.last_watch_check = Some(now);
        if let Ok(snap) = library::source_snapshot(&self.library.source_dir) {
            match &self.library.source_snapshot {
                Some(old) if *old != snap => {
                    self.library.worker_started = false;
                    self.library.worker_done = false;
                    self.library.rx = None;
                    self.library.loading = false;
                    self.status = "Library source changed; rescanning...".to_string();
                    self.start_library_worker(ctx);
                }
                None => {
                    self.library.source_snapshot = Some(snap);
                }
                _ => {}
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(1500));
    }

    fn library_texture(
        &mut self,
        ctx: &egui::Context,
        entry: &LibraryEntry,
    ) -> Option<egui::TextureHandle> {
        if let Some(t) = self.library.thumbnails.get(&entry.id) {
            return Some(t.clone());
        }
        let path = library::thumbnail_path(&self.library.library_dir, entry);
        let image = decode_png_for_texture(&path)?;
        let tex = ctx.load_texture(
            format!("library-thumb-{}", entry.id),
            image,
            egui::TextureOptions::LINEAR,
        );
        self.library.thumbnails.insert(entry.id.clone(), tex.clone());
        Some(tex)
    }

    fn open_library_entry(&mut self, entry: &LibraryEntry) {
        if entry.kind == LibraryKind::Project {
            if let Some(file) = &entry.file {
                let path = PathBuf::from(file);
                if path.exists() {
                    self.open_path(&path);
                    return;
                }
            }
        }
        if let Some(preset_id) = &entry.preset {
            if entry.kind == LibraryKind::Preset {
                self.new_from_preset(preset_id);
                return;
            }
        }
        match library::load_entry_project(entry) {
            Ok(project) => {
                let name = project.name.clone();
                self.editor.replace_project(project);
                self.path = None;
                self.file_error = None;
                self.preview.key = None;
                self.param_drag_before = None;
                self.param_text_before.clear();
                self.param_text_buffers.clear();
                self.label_edit = None;
                self.preview_layers = None;
                self.export_dialog.reset();
                self.canvas.request_fit();
                self.status = format!("Opened library entry '{}' (\"{name}\")", entry.id);
            }
            Err(e) => {
                self.library.error = Some(e.one_line());
                self.status = format!("Cannot open library entry: {}", e.one_line());
            }
        }
    }

    fn insert_library_group(&mut self, entry: &LibraryEntry) {
        let Some(group_id) = entry.group_id.clone() else {
            return;
        };
        let source = match entry.group_source.as_deref() {
            Some(gs) if gs.starts_with("preset:") => {
                load_preset(gs.trim_start_matches("preset:"))
            }
            Some(gs) => {
                let path = PathBuf::from(gs);
                load_project(&path).ok()
            }
            None => None,
        };
        let Some(source) = source else {
            self.library.error = Some(format!(
                "cannot load source project for group '{}'",
                entry.name
            ));
            return;
        };
        match self
            .editor
            .mutate_project(|project| library::insert_group_into_project(project, &source, &group_id))
        {
            Ok(node_id) => {
                let _ = self.editor.select(Some(&node_id));
                self.preview.key = None;
                self.canvas.request_fit();
                self.status = format!(
                    "Inserted saved group '{}' as node '{}'",
                    entry.name, node_id
                );
                self.library.error = None;
            }
            Err(e) => {
                self.library.error = Some(e.one_line());
                self.status = format!("Insert group failed: {}", e.one_line());
            }
        }
    }

    fn library_panel_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        enum Act {
            Refresh,
            Select(String),
            Open(LibraryEntry),
            NewPreset(LibraryEntry),
            InsertGroup(LibraryEntry),
            SetStars(String, u8),
            SetFavourite(String, bool),
            TogglePack(String),
            ClearPack,
            ExportPack,
            ImportPack,
        }
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            ui.heading("Library");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.small_button("Refresh").clicked() {
                    act = Some(Act::Refresh);
                }
            });
        });
        ui.label(
            RichText::new(format!(
                "Source: {}  ·  Cache: {}",
                self.library.source_dir.display(),
                self.library.library_dir.display()
            ))
            .small()
            .color(Color32::from_gray(150)),
        );
        if self.library.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(&self.library.message)
                        .small()
                        .color(Color32::from_rgb(240, 196, 120)),
                );
            });
        } else {
            ui.label(
                RichText::new(&self.library.message)
                    .small()
                    .color(Color32::from_gray(175)),
            );
        }
        if let Some(err) = self.library.error.clone() {
            ui.label(
                RichText::new(err)
                    .small()
                    .color(Color32::from_rgb(250, 140, 140)),
            );
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search").small());
            ui.add(
                egui::TextEdit::singleline(&mut self.library.query)
                    .hint_text("name, tag or text")
                    .desired_width(170.0),
            );
            ui.label(RichText::new("Category").small());
            egui::ComboBox::from_id_salt("library-category")
                .selected_text(if self.library.category.is_empty() {
                    "all".to_string()
                } else {
                    self.library.category.clone()
                })
                .show_ui(ui, |ui| {
                    for option in ["", "preset", "material", "group"] {
                        ui.selectable_value(
                            &mut self.library.category,
                            option.to_string(),
                            if option.is_empty() { "all" } else { option },
                        );
                    }
                });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Tag").small());
            ui.add(
                egui::TextEdit::singleline(&mut self.library.tag)
                    .hint_text("exact tag")
                    .desired_width(82.0),
            );
            ui.label(RichText::new("Preset").small());
            ui.add(
                egui::TextEdit::singleline(&mut self.library.preset)
                    .hint_text("preset id")
                    .desired_width(82.0),
            );
            ui.label(RichText::new("Group source").small());
            ui.add(
                egui::TextEdit::singleline(&mut self.library.group_source)
                    .hint_text("preset: or path")
                    .desired_width(120.0),
            );
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut self.library.favourites_only, "Favourites only");
            ui.label(RichText::new("Min stars").small());
            ui.add(egui::DragValue::new(&mut self.library.min_stars).range(0..=5));
            ui.checkbox(&mut self.library.auto_watch, "Watch folder")
                .on_hover_text("Rescan automatically when .glaze files change in the source folder");
        });
        let mut entries: Vec<LibraryEntry> = match &self.library.index {
            Some(index) => library::search_library(
                index,
                Some(self.library.query.as_str()),
                if self.library.tag.trim().is_empty() {
                    None
                } else {
                    Some(self.library.tag.as_str())
                },
                if self.library.category.trim().is_empty() {
                    None
                } else {
                    Some(self.library.category.as_str())
                },
                if self.library.preset.trim().is_empty() {
                    None
                } else {
                    Some(self.library.preset.as_str())
                },
                if self.library.group_source.trim().is_empty() {
                    None
                } else {
                    Some(self.library.group_source.as_str())
                },
            ),
            None => Vec::new(),
        };
        entries.retain(|e| {
            e.stars >= self.library.min_stars && (!self.library.favourites_only || e.favourite)
        });
        ui.label(
            RichText::new(format!("{} matching entries", entries.len()))
                .small()
                .color(Color32::from_gray(160)),
        );
        ui.separator();
        egui::ScrollArea::vertical()
            .id_salt("library-grid-scroll")
            .max_height(360.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for chunk in entries.chunks(3) {
                    ui.horizontal_top(|ui| {
                        for entry in chunk {
                            ui.vertical(|ui| {
                                ui.set_width(168.0);
                                let texture = self.library_texture(ctx, entry);
                                if let Some(tex) = texture {
                                    let resp = ui.add(
                                        egui::ImageButton::new(egui::Image::new((
                                            tex.id(),
                                            egui::vec2(112.0, 112.0),
                                        )))
                                        .frame(false),
                                    );
                                    if resp.clicked() {
                                        act = Some(Act::Select(entry.id.clone()));
                                    }
                                } else if ui
                                    .add_sized(
                                        [112.0, 112.0],
                                        egui::Button::new(if self.library.loading {
                                            "rendering..."
                                        } else {
                                            "no thumbnail"
                                        }),
                                    )
                                    .clicked()
                                {
                                    act = Some(Act::Select(entry.id.clone()));
                                }
                                let selected = self.library.selected.as_deref() == Some(entry.id.as_str());
                                let label = format!("{} [{}]", entry.name, entry.kind.as_str());
                                if ui
                                    .selectable_label(selected, RichText::new(label).small())
                                    .on_hover_text(&entry.description)
                                    .clicked()
                                {
                                    act = Some(Act::Select(entry.id.clone()));
                                }
                                let rating_text = format!(
                                    "{} · {}{}",
                                    entry.category,
                                    if entry.stars == 0 {
                                        "unrated".to_string()
                                    } else {
                                        format!("{} star(s)", entry.stars)
                                    },
                                    if entry.favourite { " · favourite" } else { "" }
                                );
                                ui.label(
                                    RichText::new(rating_text)
                                        .small()
                                        .color(Color32::from_gray(140)),
                                );
                                let in_pack = self.library.pack_selection.contains(&entry.id);
                                if ui
                                    .small_button(if in_pack { "In pack" } else { "+ Pack" })
                                    .on_hover_text("Add or remove this entry from the portable pack selection")
                                    .clicked()
                                {
                                    act = Some(Act::TogglePack(entry.id.clone()));
                                }
                            });
                        }
                    });
                }
            });
        ui.separator();
        let selected_entry = entries
            .iter()
            .find(|e| self.library.selected.as_deref() == Some(e.id.as_str()))
            .cloned();
        if let Some(entry) = selected_entry {
            ui.label(RichText::new(&entry.name).strong().color(Color32::from_rgb(130, 225, 195)));
            ui.label(
                RichText::new(format!(
                    "{}  ·  id: {}  ·  {} node(s), {} group(s)",
                    entry.kind.as_str(),
                    entry.id,
                    entry.node_count,
                    entry.group_count
                ))
                .small()
                .color(Color32::from_gray(155)),
            );
            ui.label(RichText::new(&entry.description).small());
            ui.label(
                RichText::new(format!(
                    "source: {}  ·  preset: {}  ·  group source: {}  ·  tags: {}",
                    entry.source,
                    entry.preset.as_deref().unwrap_or("-"),
                    entry.group_source.as_deref().unwrap_or("-"),
                    entry.tags.join(", ")
                ))
                .small()
                .color(Color32::from_gray(140)),
            );
            ui.horizontal(|ui| {
                ui.label(RichText::new("Rating").small());
                for n in 1..=5u8 {
                    let selected = entry.stars == n;
                    if ui
                        .selectable_label(selected, RichText::new(n.to_string()).small())
                        .on_hover_text(format!("Set {n} star(s)"))
                        .clicked()
                    {
                        act = Some(Act::SetStars(entry.id.clone(), n));
                    }
                }
                if ui
                    .add_enabled(entry.stars > 0, egui::Button::new("Clear").small())
                    .on_hover_text("Clear the star rating")
                    .clicked()
                {
                    act = Some(Act::SetStars(entry.id.clone(), 0));
                }
                let fav_label = if entry.favourite { "Favourite" } else { "Add favourite" };
                if ui
                    .selectable_label(entry.favourite, RichText::new(fav_label).small())
                    .on_hover_text("Toggle favourite")
                    .clicked()
                {
                    act = Some(Act::SetFavourite(entry.id.clone(), !entry.favourite));
                }
            });
            ui.horizontal(|ui| {
                if entry.kind != LibraryKind::Group && ui.button("Open project").clicked() {
                    act = Some(Act::Open(entry.clone()));
                }
                if entry.kind == LibraryKind::Preset && ui.button("New from preset").clicked() {
                    act = Some(Act::NewPreset(entry.clone()));
                }
                if entry.kind == LibraryKind::Group && ui.button("Insert group").clicked() {
                    act = Some(Act::InsertGroup(entry.clone()));
                }
                let in_pack = self.library.pack_selection.contains(&entry.id);
                if ui
                    .button(if in_pack { "Remove from pack" } else { "Add to pack" })
                    .clicked()
                {
                    act = Some(Act::TogglePack(entry.id.clone()));
                }
            });
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "Portable pack: {} selected",
                        self.library.pack_selection.len()
                    ))
                    .small()
                    .color(Color32::from_gray(160)),
                );
                if ui
                    .add_enabled(
                        !self.library.pack_selection.is_empty(),
                        egui::Button::new("Export pack...").small(),
                    )
                    .clicked()
                {
                    act = Some(Act::ExportPack);
                }
                if ui.small_button("Import pack...").clicked() {
                    act = Some(Act::ImportPack);
                }
                if ui
                    .add_enabled(
                        !self.library.pack_selection.is_empty(),
                        egui::Button::new("Clear").small(),
                    )
                    .clicked()
                {
                    act = Some(Act::ClearPack);
                }
            });
            if !self.library.pack_message.is_empty() {
                ui.label(
                    RichText::new(&self.library.pack_message)
                        .small()
                        .color(Color32::from_rgb(140, 215, 160)),
                );
            }
        } else if !entries.is_empty() {
            ui.label(RichText::new("Select an entry to preview and open it.").small());
        }
        match act {
            Some(Act::Refresh) => {
                self.library.worker_done = false;
                self.library.worker_started = false;
                self.library.rx = None;
                self.library.loading = false;
                self.start_library_worker(ctx);
            }
            Some(Act::Select(id)) => self.library.selected = Some(id),
            Some(Act::Open(entry)) | Some(Act::NewPreset(entry)) => self.open_library_entry(&entry),
            Some(Act::InsertGroup(entry)) => self.insert_library_group(&entry),
            Some(Act::SetStars(id, stars)) => {
                match library::rate_entry(&self.library.library_dir, &id, Some(stars), None) {
                    Ok(r) => {
                        if let Some(index) = self.library.index.as_mut() {
                            for e in &mut index.entries {
                                if e.id == id {
                                    e.stars = r.stars;
                                    e.favourite = r.favourite;
                                }
                            }
                            self.library.entries = index.entries.clone();
                        }
                        self.library.error = None;
                        self.library.message = format!(
                            "Rated '{}': {} star(s), favourite: {}",
                            id, r.stars, r.favourite
                        );
                        self.status = format!("Library: {}", self.library.message);
                    }
                    Err(e) => self.library.error = Some(e.one_line()),
                }
            }
            Some(Act::SetFavourite(id, favourite)) => {
                match library::rate_entry(
                    &self.library.library_dir,
                    &id,
                    None,
                    Some(favourite),
                ) {
                    Ok(r) => {
                        if let Some(index) = self.library.index.as_mut() {
                            for e in &mut index.entries {
                                if e.id == id {
                                    e.stars = r.stars;
                                    e.favourite = r.favourite;
                                }
                            }
                            self.library.entries = index.entries.clone();
                        }
                        self.library.error = None;
                        self.library.message = format!(
                            "Rated '{}': {} star(s), favourite: {}",
                            id, r.stars, r.favourite
                        );
                        self.status = format!("Library: {}", self.library.message);
                    }
                    Err(e) => self.library.error = Some(e.one_line()),
                }
            }
            Some(Act::TogglePack(id)) => {
                if !self.library.pack_selection.remove(&id) {
                    self.library.pack_selection.insert(id);
                }
                self.library.pack_message = format!(
                    "Portable pack: {} entry/entries selected",
                    self.library.pack_selection.len()
                );
            }
            Some(Act::ClearPack) => {
                self.library.pack_selection.clear();
                self.library.pack_message = "Portable pack selection cleared".to_string();
            }
            Some(Act::ExportPack) => {
                let Some(index) = self.library.index.clone() else {
                    self.library.error = Some("Scan the library before exporting a pack".to_string());
                    return;
                };
                if let Some(out) = rfd::FileDialog::new()
                    .set_title("Export library pack to folder")
                    .set_directory(&self.library.library_dir)
                    .pick_folder()
                {
                    let ids: Vec<String> = self.library.pack_selection.iter().cloned().collect();
                    match library::export_library_pack(
                        &self.library.library_dir,
                        &index,
                        &ids,
                        &out,
                    ) {
                        Ok(pack) => {
                            self.library.pack_message = format!(
                                "Exported {} entry/entries into pack '{}'",
                                pack.entries.len(),
                                out.display()
                            );
                            self.library.error = None;
                            self.status = format!("Library: {}", self.library.pack_message);
                        }
                        Err(e) => {
                            self.library.error = Some(e.one_line());
                            self.status = format!("Pack export failed: {}", e.one_line());
                        }
                    }
                }
            }
            Some(Act::ImportPack) => {
                let pack_dir = rfd::FileDialog::new()
                    .set_title("Choose a library pack folder")
                    .pick_folder();
                if let Some(pack_dir) = pack_dir {
                    let into = rfd::FileDialog::new()
                        .set_title("Import pack projects into folder")
                        .set_directory(&self.library.source_dir)
                        .pick_folder();
                    if let Some(into) = into {
                        match library::import_library_pack(&pack_dir, &into) {
                            Ok(written) => {
                                self.library.pack_message = format!(
                                    "Imported {} project(s) into '{}'",
                                    written.len(),
                                    into.display()
                                );
                                self.library.error = None;
                                self.status = format!("Library: {}", self.library.pack_message);
                                self.library.worker_done = false;
                                self.library.worker_started = false;
                                self.library.rx = None;
                                self.library.loading = false;
                                self.start_library_worker(ctx);
                            }
                            Err(e) => {
                                self.library.error = Some(e.one_line());
                                self.status = format!("Pack import failed: {}", e.one_line());
                            }
                        }
                    }
                }
            }
            None => {}
        }
    }

    fn start_batch_run(&mut self, ctx: &egui::Context) {
        if self.batch.running {
            return;
        }
        let path = self.batch.job_file.clone();
        let workers = self.batch.workers.max(1);
        let (tx, rx) = mpsc::channel::<BatchWorkerMsg>();
        let cancel = Arc::new(AtomicBool::new(false));
        self.batch.cancel = Some(cancel.clone());
        self.batch.rx = Some(rx);
        self.batch.running = true;
        self.batch.error = None;
        self.batch.progress_done = 0;
        self.batch.progress_total = self.batch.jobs.len();
        self.batch.progress_active = None;
        self.batch.message = "Running batch queue in a worker thread...".to_string();
        for s in &mut self.batch.statuses {
            *s = "queued".to_string();
        }
        let repaint = ctx.clone();
        let repaint_progress = ctx.clone();
        let progress_tx = tx.clone();
        let options = BatchRunOptions {
            resume: false,
            log_dir: None,
            progress: Some(Arc::new(move |event: BatchProgress| {
                let _ = progress_tx.send(BatchWorkerMsg::Progress(event));
                repaint_progress.request_repaint();
            })),
        };
        std::thread::spawn(move || {
            let result = batch::run_batch_file_with_options(&path, workers, Some(cancel), &options)
                .map_err(|e| e.one_line());
            let _ = tx.send(BatchWorkerMsg::Done(result));
            repaint.request_repaint();
        });
    }

    fn stop_batch_run(&mut self) {
        if let Some(cancel) = &self.batch.cancel {
            cancel.store(true, Ordering::SeqCst);
            self.batch.message =
                "Stop requested: the current job finishes, then a valid partial report is written"
                    .to_string();
        }
    }

    fn batch_panel_ui(&mut self, ui: &mut Ui) {
        enum Act {
            Load,
            Start,
            Stop,
        }
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            ui.heading("Batch farm");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled(!self.batch.running, egui::Button::new("Start"))
                    .clicked()
                {
                    act = Some(Act::Start);
                }
                if ui
                    .add_enabled(self.batch.running, egui::Button::new("Stop"))
                    .clicked()
                {
                    act = Some(Act::Stop);
                }
                if ui
                    .add_enabled(!self.batch.running, egui::Button::new("Load"))
                    .clicked()
                {
                    act = Some(Act::Load);
                }
            });
        });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Job file").small());
            let mut text = self.batch.job_file.display().to_string();
            if ui
                .add(
                    egui::TextEdit::singleline(&mut text)
                        .desired_width(260.0)
                        .interactive(!self.batch.running),
                )
                .changed()
            {
                self.batch.job_file = PathBuf::from(text);
            }
            ui.label(RichText::new("Workers").small());
            ui.add_enabled(
                !self.batch.running,
                egui::DragValue::new(&mut self.batch.workers).range(1..=8),
            );
        });
        if self.batch.running {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(&self.batch.message)
                        .small()
                        .color(Color32::from_rgb(240, 196, 120)),
                );
            });
        } else {
            ui.label(
                RichText::new(&self.batch.message)
                    .small()
                    .color(Color32::from_gray(175)),
            );
        }
        let progress_total = self.batch.progress_total.max(self.batch.jobs.len());
        if self.batch.running || self.batch.progress_done > 0 || self.batch.progress_active.is_some() {
            let fraction = if progress_total == 0 {
                0.0
            } else {
                (self.batch.progress_done as f32 / progress_total as f32).min(1.0)
            };
            ui.horizontal(|ui| {
                ui.add(
                    egui::ProgressBar::new(fraction)
                        .desired_width(260.0)
                        .show_percentage(),
                );
                let detail = match &self.batch.progress_active {
                    Some((index, id)) => format!(
                        "{} of {} done · running job {} ({})",
                        self.batch.progress_done, progress_total, index, id
                    ),
                    None => format!(
                        "{} of {} jobs done · {} worker(s)",
                        self.batch.progress_done, progress_total, self.batch.workers
                    ),
                };
                ui.label(RichText::new(detail).small().color(Color32::from_gray(185)));
            });
        }
        if let Some(err) = self.batch.error.clone() {
            ui.label(
                RichText::new(err)
                    .small()
                    .color(Color32::from_rgb(250, 140, 140)),
            );
        }
        ui.separator();
        ui.label(
            RichText::new("Queue")
                .strong()
                .color(Color32::from_rgb(130, 225, 195)),
        );
        egui::ScrollArea::vertical()
            .id_salt("batch-queue-scroll")
            .max_height(170.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Grid::new("batch-queue-grid")
                    .num_columns(6)
                    .striped(true)
                    .show(ui, |ui| {
                        for h in ["id", "project", "target", "format", "size", "status"] {
                            ui.label(RichText::new(h).small().strong());
                        }
                        ui.end_row();
                        for (i, job) in self.batch.jobs.iter().enumerate() {
                            let id = job.effective_id(i);
                            let status = self
                                .batch
                                .statuses
                                .get(i)
                                .cloned()
                                .unwrap_or_else(|| "pending".to_string());
                            ui.label(RichText::new(id).small().monospace());
                            ui.label(
                                RichText::new(Path::new(&job.project)
                                    .file_name()
                                    .map(|s| s.to_string_lossy().to_string())
                                    .unwrap_or_else(|| job.project.clone()))
                                .small(),
                            );
                            ui.label(RichText::new(&job.target).small());
                            ui.label(RichText::new(&job.format).small());
                            ui.label(RichText::new(job.size.to_string()).small());
                            let color = match status.as_str() {
                                "ok" => Color32::from_rgb(140, 215, 160),
                                "failed" => Color32::from_rgb(250, 140, 140),
                                "cancelled" => Color32::from_rgb(240, 196, 120),
                                "queued" | "running" => Color32::from_rgb(150, 190, 250),
                                _ => Color32::from_gray(165),
                            };
                            ui.label(RichText::new(status).small().color(color));
                            ui.end_row();
                        }
                    });
            });
        ui.separator();
        ui.label(
            RichText::new("Finished report")
                .strong()
                .color(Color32::from_rgb(130, 225, 195)),
        );
        if let Some(report) = self.batch.report.clone() {
            ui.label(
                RichText::new(format!(
                    "{} job(s): {} ok, {} failed, {} cancelled  ·  wall {} ms  ·  export {} ms  ·  {} bytes",
                    report.total_jobs,
                    report.ok,
                    report.failed,
                    report.cancelled,
                    report.total_wall_ms,
                    report.total_export_ms,
                    report.total_output_bytes
                ))
                .small(),
            );
            ui.label(
                RichText::new(format!(
                    "report: {}",
                    batch::batch_report_path(&self.batch.job_file).display()
                ))
                .small()
                .color(Color32::from_gray(150)),
            );
            egui::ScrollArea::vertical()
                .id_salt("batch-report-scroll")
                .max_height(190.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for job in &report.jobs {
                        let color = match job.status {
                            BatchJobStatus::Ok => Color32::from_rgb(140, 215, 160),
                            BatchJobStatus::Failed => Color32::from_rgb(250, 140, 140),
                            BatchJobStatus::Cancelled => Color32::from_rgb(240, 196, 120),
                        };
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(format!(
                                "{} [{}] wall {} ms, export {} ms, {} bytes, {} file(s)",
                                job.id,
                                job.status.as_str(),
                                job.wall_ms,
                                job.export_ms,
                                job.output_bytes,
                                job.files.len()
                            ))
                            .small()
                            .color(color));
                        });
                        if let Some(err) = &job.error {
                            ui.label(
                                RichText::new(format!("  error: {err}"))
                                    .small()
                                    .color(Color32::from_rgb(250, 160, 160)),
                            );
                        }
                        for file in &job.files {
                            ui.label(
                                RichText::new(format!(
                                    "  {}  {} bytes  {}",
                                    file.name, file.size, file.fnv1a64
                                ))
                                .small()
                                .monospace()
                                .color(Color32::from_gray(145)),
                            );
                        }
                    }
                });
        } else {
            ui.label(
                RichText::new("No report loaded yet. Press Start to run the queue.")
                    .small()
                    .color(Color32::from_gray(150)),
            );
        }
        match act {
            Some(Act::Load) => {
                let path = self.batch.job_file.clone();
                let workers = self.batch.workers;
                self.batch = load_batch_state(path, workers);
                self.status = format!("Batch: {}", self.batch.message);
            }
            Some(Act::Start) => self.start_batch_run(ui.ctx()),
            Some(Act::Stop) => self.stop_batch_run(),
            None => {}
        }
    }

    // ---- UI: status bar --------------------------------------------------------
    fn status_ui(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.label(
                RichText::new(&self.status)
                    .small()
                    .color(Color32::from_gray(185)),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "zoom {:.0}%  pan {:.0},{:.0}",
                        self.canvas.zoom * 100.0,
                        self.canvas.pan.x,
                        self.canvas.pan.y
                    ))
                    .small()
                    .color(Color32::from_gray(130)),
                );
            });
        });
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let undo = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Z,
            ))
        });
        let redo_shift = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers {
                    shift: true,
                    ..egui::Modifiers::COMMAND
                },
                egui::Key::Z,
            ))
        });
        let redo_y = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::Y,
            ))
        });
        let save = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::S,
            ))
        });
        let open = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::O,
            ))
        });
        let export = ctx.input_mut(|i| {
            i.consume_shortcut(&egui::KeyboardShortcut::new(
                egui::Modifiers::COMMAND,
                egui::Key::E,
            ))
        });
        let delete = ctx.input(|i| i.key_pressed(egui::Key::Delete))
            && ctx.memory(|m| m.focused().is_none());
        if undo && self.editor.undo() {
            self.status = "Undo".to_string();
            self.refresh_buffers();
        }
        if (redo_shift || redo_y) && self.editor.redo() {
            self.status = "Redo".to_string();
            self.refresh_buffers();
        }
        if save {
            self.save();
        }
        if open {
            self.open_dialog();
        }
        if export {
            self.export_dialog.open_for(self.editor.project());
            self.show_export = true;
        }
        if delete {
            if let Some(id) = self.editor.selected().map(|s| s.to_string()) {
                match self.editor.remove_node(&id) {
                    Ok(()) => self.status = format!("Removed node '{id}'"),
                    Err(e) => self.status = e.one_line(),
                }
            }
        }
    }

    fn print_smoke(&mut self) {
        if self.smoke_printed {
            return;
        }
        self.smoke_printed = true;
        let project = self.editor.project();
        let preview_state = if self.preview.lit.is_some() && self.preview.tiled.is_some() {
            "lit+tiled"
        } else if self.preview.eval_error.is_some() {
            "error"
        } else if self.preview.lit_error.is_some() {
            "lit-error"
        } else {
            "pending"
        };
        let batch_status = self
            .batch
            .report
            .as_ref()
            .map(|r| format!("ok{}_failed{}_cancelled{}", r.ok, r.failed, r.cancelled))
            .unwrap_or_else(|| if self.batch.running { "running".to_string() } else { "none".to_string() });
        let line = format!(
            "glaze-app smoke: view={} frames={} avg_update_ms={:.2} project=\"{}\" nodes={} connections={} layers={} groups={} plugins={} plugin_issues={} selected={} selected_layer={} edited={} dirty={} undo_depth={} redo_depth={} valid={} errors={} preview={} screenshot={} library_entries={} library_loading={} batch_jobs={} batch_status={} batch_progress={}/{}",
            self.options.view.as_str(),
            self.frame,
            if self.update_count == 0 { 0.0 } else { self.update_ms_total / self.update_count as f64 },
            project.name,
            project.nodes.len(),
            project.connections.len(),
            project.layers.len(),
            project.groups.len(),
            self.plugins.plugins.len(),
            self.plugins.issues.len(),
            self.editor.selected().unwrap_or("-"),
            self.editor.selected_layer().unwrap_or("-"),
            if self.smoke_edited.is_empty() { "-" } else { &self.smoke_edited },
            self.editor.is_dirty(),
            self.editor.undo_depth(),
            self.editor.redo_depth(),
            self.editor.validate().is_empty(),
            self.problems().len(),
            preview_state,
            self.report.lock().unwrap().screenshot_saved.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".to_string()),
            self.library.entries.len(),
            self.library.loading,
            self.batch.jobs.len(),
            batch_status,
            self.batch.progress_done,
            self.batch.progress_total.max(self.batch.jobs.len()),
        );
        println!("{line}");
        self.report.lock().unwrap().smoke_line = Some(line);
    }

    fn drive_automation(&mut self, ctx: &egui::Context) {
        if !self.options.automated() {
            return;
        }
        ctx.request_repaint();
        if self.options.view == AppView::Library
            && self.options.screenshot.is_some()
            && self.library.loading
            && !self.library.worker_done
        {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
            return;
        }
        self.frame += 1;
        let max_frames = if self.options.frames == 0 {
            60
        } else {
            self.options.frames
        };

        if let Some(path) = self.options.screenshot.clone() {
            if !self.screenshot_requested && self.frame >= 8 && self.preview.key.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
                self.screenshot_requested = true;
            }
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                match save_screenshot(&path, &image) {
                    Ok(()) => {
                        self.report.lock().unwrap().screenshot_saved = Some(path.clone());
                        self.status = format!("Screenshot saved to {}", path.display());
                    }
                    Err(e) => {
                        self.report.lock().unwrap().error = Some(e);
                    }
                }
                self.print_smoke();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                return;
            }
        }

        if self.frame >= max_frames {
            if self.options.screenshot.is_some()
                && self.report.lock().unwrap().screenshot_saved.is_none()
            {
                let mut r = self.report.lock().unwrap();
                if r.error.is_none() {
                    r.error = Some(format!(
                        "screenshot was not captured within {max_frames} frames"
                    ));
                }
            }
            self.print_smoke();
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}

impl eframe::App for GlazeApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.055, 0.07, 0.1, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let update_started = std::time::Instant::now();
        self.poll_workers(ctx);
        self.check_library_watch(ctx);
        if self.show_library_panel
            && !self.library.loading
            && !self.library.worker_started
            && !self.library.worker_done
        {
            self.start_library_worker(ctx);
        }
        self.handle_shortcuts(ctx);
        self.refresh_preview(ctx);
        if ctx.input(|i| i.pointer.primary_released()) {
            // release is handled in the canvas; nothing else to do here
        }

        // Window title.
        let title = format!(
            "Glaze v{} - {}{}",
            env!("CARGO_PKG_VERSION"),
            self.editor.project().name,
            if self.editor.is_dirty() { " *" } else { "" }
        );
        if title != self.last_title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.last_title = title;
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.add_space(2.0);
            self.toolbar_ui(ui);
            ui.add_space(2.0);
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            self.status_ui(ui);
        });

        let problems = self.problems();
        let mut locate_request: Option<usize> = None;
        if !problems.is_empty() {
            egui::TopBottomPanel::bottom("errors")
                .resizable(false)
                .default_height(132.0)
                .min_height(70.0)
                .show(ctx, |ui| {
                    self.errors_ui(ui, &problems);
                });
            // `errors_ui` records a locate request in the status string to avoid
            // borrowing self twice; decode it after the panel is drawn.
            if let Some(rest) = self.status.strip_prefix("locate:") {
                if let Ok(index) = rest.parse::<usize>() {
                    locate_request = Some(index);
                }
            }
        }
        if let Some(index) = locate_request {
            if let Some(problem) = problems.get(index).cloned() {
                self.locate_problem(&problem);
            }
        }

        egui::SidePanel::left("palette")
            .resizable(false)
            .exact_width(236.0)
            .show(ctx, |ui| {
                self.layers_ui(ui);
                ui.separator();
                self.palette_ui(ui);
            });

        egui::SidePanel::right("inspector-panel")
            .resizable(false)
            .exact_width(324.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        self.preview_ui(ui);
                        ui.separator();
                        self.inspector_ui(ui);
                    });
            });

        let group_stack = self.editor.group_view_stack().to_vec();
        let group_names: Vec<String> = group_stack
            .iter()
            .map(|gid| {
                self.editor
                    .project()
                    .groups
                    .iter()
                    .find(|g| &g.id == gid)
                    .map(|g| format!("{} ({})", g.name, g.id))
                    .unwrap_or_else(|| gid.clone())
            })
            .collect();
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |ui| {
                if !group_stack.is_empty() {
                    let mut back = false;
                    let mut close = false;
                    ui.horizontal(|ui| {
                        if ui
                            .button("<- Back")
                            .on_hover_text("Leave this nested group view")
                            .clicked()
                        {
                            back = true;
                        }
                        ui.label(
                            RichText::new(format!(
                                "Nested group view: {}",
                                group_names.join(" / ")
                            ))
                            .strong()
                            .color(Color32::from_rgb(240, 196, 120)),
                        );
                        if ui.small_button("Close group view").clicked() {
                            close = true;
                        }
                    });
                    if back {
                        self.editor.back_group_view();
                        self.canvas.request_fit();
                        self.status = "Returned to parent graph view".to_string();
                    }
                    if close {
                        self.editor.close_group_view();
                        self.canvas.request_fit();
                        self.status = "Closed nested group view".to_string();
                    }
                }
                let response = canvas::show(ui, &mut self.editor, &mut self.canvas, &problems);
                // Keyboard shortcuts that only make sense over the canvas are handled above.
                let _ = response;
            });

        if self.show_groups_panel {
            egui::Window::new("Groups")
                .default_pos(egui::pos2(648.0, 88.0))
                .default_size(egui::vec2(392.0, 540.0))
                .min_width(320.0)
                .resizable(true)
                .show(ctx, |ui| {
                    self.groups_panel_ui(ui);
                });
        }
        if self.show_plugins_panel {
            egui::Window::new("Plugins")
                .default_pos(egui::pos2(648.0, 88.0))
                .default_size(egui::vec2(392.0, 500.0))
                .min_width(320.0)
                .resizable(true)
                .show(ctx, |ui| {
                    self.plugins_panel_ui(ui);
                });
        }
        if self.show_library_panel {
            egui::Window::new("Library")
                .default_pos(egui::pos2(520.0, 72.0))
                .default_size(egui::vec2(640.0, 660.0))
                .min_width(520.0)
                .resizable(true)
                .show(ctx, |ui| {
                    self.library_panel_ui(ui, ctx);
                });
        }
        if self.show_batch_panel {
            egui::Window::new("Batch farm")
                .default_pos(egui::pos2(520.0, 72.0))
                .default_size(egui::vec2(660.0, 620.0))
                .min_width(520.0)
                .resizable(true)
                .show(ctx, |ui| {
                    self.batch_panel_ui(ui);
                });
        }

        if self.export_dialog.ui(ctx, self.editor.project()) {
            self.export_dialog.show = true;
            self.status = "Export finished: see the export dialog for the file list".to_string();
        }
        if self.show_export {
            self.export_dialog.show = true;
            self.show_export = false;
        }

        self.update_ms_total += update_started.elapsed().as_secs_f64() * 1000.0;
        self.update_count += 1;
        self.drive_automation(ctx);
    }
}

fn decode_png_for_texture(path: &Path) -> Option<egui::ColorImage> {
    let file = std::fs::File::open(path).ok()?;
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().ok()?;
    let mut buffer = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buffer).ok()?;
    let bytes = &buffer[..info.buffer_size()];
    let size = [info.width as usize, info.height as usize];
    match info.color_type {
        png::ColorType::Rgb => Some(egui::ColorImage::from_rgb(size, bytes)),
        png::ColorType::Rgba => Some(egui::ColorImage::from_rgba_unmultiplied(size, bytes)),
        png::ColorType::Grayscale => {
            let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
            for &g in bytes {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
            Some(egui::ColorImage::from_rgba_unmultiplied(size, &rgba))
        }
        png::ColorType::GrayscaleAlpha => {
            let mut rgba = Vec::with_capacity(size[0] * size[1] * 4);
            let mut i = 0;
            while i + 1 < bytes.len() {
                rgba.extend_from_slice(&[bytes[i], bytes[i], bytes[i], bytes[i + 1]]);
                i += 2;
            }
            Some(egui::ColorImage::from_rgba_unmultiplied(size, &rgba))
        }
        _ => None,
    }
}

fn slug_name(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "material".to_string()
    } else {
        out
    }
}

fn save_screenshot(path: &Path, image: &egui::ColorImage) -> Result<(), String> {
    if image.size[0] == 0 || image.size[1] == 0 {
        return Err("captured screenshot is empty".to_string());
    }
    let mut img = Image::new_rgba(image.size[0], image.size[1], [0.0, 0.0, 0.0, 1.0]);
    for (dst, src) in img.rgba_data_mut().iter_mut().zip(image.pixels.iter()) {
        let [r, g, b, a] = src.to_array();
        *dst = [
            r as f32 / 255.0,
            g as f32 / 255.0,
            b as f32 / 255.0,
            a as f32 / 255.0,
        ];
    }
    let bytes = glaze_core::export::encode_png(&img, 8, true).map_err(|e| e.one_line())?;
    glaze_core::export::write_bytes(path, &bytes).map_err(|e| e.one_line())?;
    Ok(())
}

/// Open the native editor window. Blocks until the window closes (or an automated
/// screenshot/smoke run finishes).
pub fn run_native_window(options: AppOptions) -> Result<RunStatus, String> {
    let report = Arc::new(Mutex::new(RunStatus::default()));
    let report_for_app = report.clone();
    let options_for_app = options.clone();
    let viewport = egui::ViewportBuilder::default()
        .with_inner_size([options.width, options.height])
        .with_min_inner_size([820.0, 540.0])
        .with_title("Glaze");
    let native_options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "Glaze",
        native_options,
        Box::new(move |cc| Ok(Box::new(GlazeApp::new(cc, options_for_app, report_for_app)))),
    )
    .map_err(|e| format!("cannot start Glaze window: {e}"))?;
    let out = report.lock().unwrap().clone();
    Ok(out)
}

/// Run the app and return a process exit code (0 on success).
pub fn run_app(options: AppOptions) -> i32 {
    match run_native_window(options) {
        Ok(report) => {
            if let Some(err) = report.error {
                eprintln!("glaze-app: {err}");
                1
            } else {
                0
            }
        }
        Err(e) => {
            eprintln!("glaze-app: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::export::ExportSettings;

    #[test]
    fn app_view_parses_names() {
        assert_eq!(AppView::parse("open"), Some(AppView::Open));
        assert_eq!(AppView::parse("node-edit"), Some(AppView::Edit));
        assert_eq!(AppView::parse("export"), Some(AppView::Export));
        assert_eq!(AppView::parse("errors"), Some(AppView::Errors));
        assert_eq!(AppView::parse("layers"), Some(AppView::Layers));
        assert_eq!(AppView::parse("post"), Some(AppView::Post));
        assert_eq!(AppView::parse("groups"), Some(AppView::Groups));
        assert_eq!(AppView::parse("plugins"), Some(AppView::Plugins));
        assert_eq!(AppView::parse("library"), Some(AppView::Library));
        assert_eq!(AppView::parse("batch"), Some(AppView::Batch));
        assert_eq!(AppView::parse("nope"), None);
    }

    #[test]
    fn slug_name_is_stable() {
        assert_eq!(slug_name("Brick Wall"), "brick_wall");
        assert_eq!(slug_name("!!!"), "material");
    }

    #[test]
    fn export_settings_match_cli_defaults() {
        let project = starter_project("Demo", 128);
        let s = ExportSettings::for_project(&project);
        assert_eq!(s.size, 128);
        assert_eq!(s.target, glaze_core::interchange::ExportTarget::Unity);
        assert_eq!(s.format, glaze_core::interchange::ImageFormat::Png8);
        assert_eq!(s.color_space, glaze_core::interchange::ColorSpaceMode::Auto);
        assert!(s.material);
        assert_eq!(s.convention, NormalConvention::OpenGl);
        assert!(s.previews);
        assert_eq!(s.preview_size, 768);
    }
}
