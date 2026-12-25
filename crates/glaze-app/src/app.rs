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
use crate::levels::{self, LevelsHandle, LevelsKind, LevelsState};
use crate::live_eval::{LiveDone, LiveImage, LiveJob, LiveMsg, LiveProgressMsg, LiveStage, LiveWorker};
use crate::node_previews::{CanvasPreviewMode, CanvasPreviews, NodePreviewStatus};
use crate::primer::{self, PrimerTheme, ThemeMode, UiSettings};
use crate::workspace::{self, RecentEntry, RecoveryMeta};
use crate::{Editor, InternalGroupPort, Problem};
use eframe::egui;
use egui::{RichText, Ui};
use glaze_core::animation::{
    apply_animation, Animation, DEFAULT_DURATION, DEFAULT_FPS, INTERPOLATIONS,
};
use glaze_core::batch::{
    self, BatchJob, BatchJobFile, BatchJobStatus, BatchProgress, BatchReport, BatchRunOptions,
};
use glaze_core::builtin_library;
use glaze_core::color::{parse_hex, sample_curve, to_hex};
use glaze_core::eval::{
    evaluate, evaluate_auto, EvalDevice, EvalStats, IncrementalEvaluator, MaterialMaps,
};
use glaze_core::export::{normal_for_convention, NormalConvention};
use glaze_core::graph::{load_project, save_project, Node, PortRef, Project};
use glaze_core::groups::{self, GROUP_NODE_TYPE};
use glaze_core::image::Image;
use glaze_core::layers::LAYER_BLEND_MODES;
use glaze_core::library::{self, LibraryEntry, LibraryIndex, LibraryKind, ThumbnailReport};
use glaze_core::nodes::{
    node_spec, node_specs, NodeCategory, NodeSpec, ParamInfo, ParamKind, ParamSpec, PortInfo,
};
use glaze_core::packs::{self, InstalledPack};
use glaze_core::plugins::{
    active_registry, default_plugins_dir, set_active_registry, NodeLookup, PluginRegistry,
};
use glaze_core::presets::{load_preset, starter_project, PRESETS};
use glaze_core::profile::ProfileReport;
use glaze_core::reuse::{self, PresetKind as ReuseKind, PresetSummary};
use glaze_core::MAP_KEYS;
use glaze_render::mesh::{export_mesh_gltf, export_mesh_obj};
use glaze_render::{Preview3dSettings, PreviewEnvironment, PreviewMesh};
use serde_json::{json, Value as Json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
mod design_ui;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex};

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
    Packs,
    Library,
    Batch,
    Queue,
    History,
    Shape,
    Settings,
    Preview3d,
    Channels,
    Timeline,
    Curves,
    Presets,
    Design,
    Script,
    Volume,
    Iterate,
    Filters,
    MeshAo,
    Bake,
    ImageInput,
    ChannelPack,
    MeshBake,
    Cache,
    Render,
    Ladder,
    Profiler,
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
            "packs" | "pack" => Some(AppView::Packs),
            "library" | "lib" => Some(AppView::Library),
            "batch" | "farm" => Some(AppView::Batch),
            "queue" | "render-queue" => Some(AppView::Queue),
            "history" | "recent" | "autosave" => Some(AppView::History),
            "shape" | "curve" | "shape-curve" => Some(AppView::Shape),
            "settings" | "appearance" => Some(AppView::Settings),
            "preview3d" | "preview-3d" | "3d" | "3d-preview" => Some(AppView::Preview3d),
            "channels" | "channel-set" => Some(AppView::Channels),
            "timeline" | "animate" | "animation" => Some(AppView::Timeline),
            "curves" | "curve-editor" | "curve-graph" => Some(AppView::Curves),
            "presets" | "reuse" => Some(AppView::Presets),
            "design" | "prompt" | "prompt-to-graph" | "design-panel" => Some(AppView::Design),
            "script" | "scripting" | "script-editor" => Some(AppView::Script),
            "volume" | "volumetric" | "volume-preview" => Some(AppView::Volume),
            "iterate" | "iterator" | "iteration" => Some(AppView::Iterate),
            "filters" | "filter" | "designer-filters" => Some(AppView::Filters),
            "meshao" | "mesh-ao" | "mesh_ao" => Some(AppView::MeshAo),
            "bake" | "texture-bake" | "bakeset" => Some(AppView::Bake),
            "image" | "image-input" | "image-node" => Some(AppView::ImageInput),
            "channel-pack" | "channelpack" | "pack-map" | "packed-map" => Some(AppView::ChannelPack),
            "meshbake" | "mesh-bake" | "bake-mesh" | "bake-mesh-uv" => Some(AppView::MeshBake),
            "cache" | "cache-panel" | "cache-inspector" => Some(AppView::Cache),
            "render" | "render-progress" | "live-render" => Some(AppView::Render),
            "ladder" | "ladder-preview" | "live-preview" => Some(AppView::Ladder),
            "profiler" | "profile" | "node-profiler" => Some(AppView::Profiler),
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
            AppView::Packs => "packs",
            AppView::Library => "library",
            AppView::Batch => "batch",
            AppView::Queue => "queue",
            AppView::History => "history",
            AppView::Shape => "shape",
            AppView::Settings => "settings",
            AppView::Preview3d => "preview3d",
            AppView::Channels => "channels",
            AppView::Timeline => "timeline",
            AppView::Curves => "curves",
            AppView::Presets => "presets",
            AppView::Design => "design",
            AppView::Script => "script",
            AppView::Volume => "volume",
            AppView::Iterate => "iterate",
            AppView::Filters => "filters",
            AppView::MeshAo => "meshao",
            AppView::Bake => "bake",
            AppView::ImageInput => "image",
            AppView::ChannelPack => "channel-pack",
            AppView::MeshBake => "meshbake",
            AppView::Cache => "cache",
            AppView::Render => "render",
            AppView::Ladder => "ladder",
            AppView::Profiler => "profiler",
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
    /// Start the Batch panel with Resume finished jobs enabled (`--batch-resume`).
    pub batch_resume: bool,
    /// Custom Batch log folder (`--batch-log-dir`); enables per-job logs.
    pub batch_log_dir: Option<String>,
    /// Queue file override (`--queue-file`).
    pub queue_file: Option<PathBuf>,
    /// Start the Queue panel with Resume enabled (`--queue-resume`).
    pub queue_resume: bool,
    /// Custom Queue log folder (`--queue-log-dir`).
    pub queue_log_dir: Option<String>,
    /// Appearance override (`--theme system|light|dark`) for screenshots and tests.
    pub theme: Option<ThemeMode>,
    /// Scroll the Settings panel to the Image decode cache section (`--settings-cache`).
    pub settings_cache: bool,
    /// Streamed spill folder override for this run (`--spill-dir`).
    pub spill_dir: Option<String>,
    /// Scroll the Settings panel to the spill folder section (`--settings-spill`).
    pub settings_spill: bool,
    /// Scroll the Settings panel to the thread and incremental cache section (`--settings-threads`).
    pub settings_threads: bool,
    /// CPU thread count override for this run (`--threads`).
    pub threads: Option<usize>,
    /// Scroll the Queue panel to the Summary section (`--queue-summary`).
    pub queue_summary: bool,
    /// Prefill the Design panel prompt (`--design-prompt`).
    pub design_prompt: Option<String>,
    /// Design panel state for screenshots/smoke: empty, loading, error, done, fallback, inserted or replaced (`--design-state`).
    pub design_state: Option<String>,
    /// Export dialog state for screenshots/smoke: presets, preset-apply, preset-save, preset-error, preset-saved or preset-deleted (`--export-state`).
    pub export_state: Option<String>,
    /// Seam status bar state for screenshots/smoke: pass, fail, details or fail-details (`--seam-state`).
    pub seam_state: Option<String>,
    /// Curve inspector state for screenshots/smoke: default, edited, empty, invalid, out-of-range (`--curve-state`).
    pub curve_state: Option<String>,
    /// Graph command state for screenshots/smoke: tidy-confirm, tidy-done, unused, collapse-confirm (`--graph-state`).
    pub graph_state: Option<String>,
    /// Canvas preview size for screenshots/smoke: off, 64, 96 or 128 (`--canvas-preview`).
    pub canvas_preview: Option<String>,
    /// Canvas preview state for screenshots/smoke: loading, error, no-output or disabled (`--preview-state`).
    pub preview_state: Option<String>,
    /// Levels editor state for screenshots/smoke: default, edited or unconnected (`--levels-state`).
    pub levels_state: Option<String>,
    /// Layers panel stack flatten state for screenshots/smoke: before, after or refused (`--layers-state`).
    pub layers_state: Option<String>,
    /// Nested group view state for screenshots/smoke: editing (`--group-state`).
    pub group_state: Option<String>,
    /// Profiler panel state for screenshots/smoke: empty, working, error, done or sorted (`--profile-state`).
    pub profile_state: Option<String>,
    /// Preview panel map key (`--preview-map`).
    pub preview_map: Option<String>,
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
            batch_resume: false,
            batch_log_dir: None,
            queue_file: None,
            queue_resume: false,
            queue_log_dir: None,
            theme: None,
            settings_cache: false,
            spill_dir: None,
            settings_spill: false,
            settings_threads: false,
            threads: None,
            queue_summary: false,
            design_prompt: None,
            design_state: None,
            export_state: None,
            seam_state: None,
            curve_state: None,
            graph_state: None,
            canvas_preview: None,
            preview_state: None,
            levels_state: None,
            layers_state: None,
            group_state: None,
            profile_state: None,
            preview_map: None,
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

struct ChannelPreview {
    name: String,
    label: &'static str,
    texture: egui::TextureHandle,
    source: String,
    explicit: bool,
}

struct MapPreview {
    key: &'static str,
    label: &'static str,
    texture: egui::TextureHandle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignUiStatus {
    Empty,
    Loading,
    Done,
    Error,
}

impl DesignUiStatus {
    fn as_str(self) -> &'static str {
        match self {
            DesignUiStatus::Empty => "empty",
            DesignUiStatus::Loading => "loading",
            DesignUiStatus::Done => "done",
            DesignUiStatus::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignInsertMode {
    NewProject,
    ReplaceGraph,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignTab {
    Generate,
    Compare,
    Queue,
    Recipes,
    Blend,
}

impl DesignTab {
    fn as_str(self) -> &'static str {
        match self {
            DesignTab::Generate => "generate",
            DesignTab::Compare => "compare",
            DesignTab::Queue => "queue",
            DesignTab::Recipes => "recipes",
            DesignTab::Blend => "blend",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignQueueState {
    Queued,
    Working,
    Done,
    Fallback,
    Failed,
}

impl DesignQueueState {
    fn as_str(self) -> &'static str {
        match self {
            DesignQueueState::Queued => "queued",
            DesignQueueState::Working => "working",
            DesignQueueState::Done => "done",
            DesignQueueState::Fallback => "fallback",
            DesignQueueState::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesignVariationState {
    Empty,
    Working,
    Done,
    Error,
}

impl DesignVariationState {
    fn as_str(self) -> &'static str {
        match self {
            DesignVariationState::Empty => "empty",
            DesignVariationState::Working => "working",
            DesignVariationState::Done => "done",
            DesignVariationState::Error => "error",
        }
    }
}

struct DesignQueueRow {
    prompt: String,
    state: DesignQueueState,
    recipe: Option<String>,
    note: Option<String>,
    error: Option<String>,
    project: Option<glaze_core::graph::Project>,
}

struct DesignRecipeRow {
    id: String,
    name: String,
    summary: String,
    example: String,
    source: String,
    user_supplied: bool,
    materials: String,
}

struct DesignPanelState {
    prompt: String,
    seed_text: String,
    variant_count: usize,
    status: DesignUiStatus,
    error: Option<String>,
    result: Option<glaze_core::design::DesignResult>,
    thumbnails: Vec<Option<egui::TextureHandle>>,
    selected: usize,
    rx: Option<Receiver<std::result::Result<(glaze_core::design::DesignResult, Vec<Image>), String>>>,
    generation: u64,
    hold_loading: bool,
    auto_insert: Option<DesignInsertMode>,
    inserted_note: Option<String>,
    tab: DesignTab,
    // Variant compare view (1024 px lit previews, up to three).
    compare_rx: Option<Receiver<std::result::Result<Vec<(usize, Image)>, String>>>,
    compare_thumbs: Vec<Option<egui::TextureHandle>>,
    compare_running: bool,
    compare_error: Option<String>,
    compare_for: u64,
    // Multi-prompt queue.
    queue_text: String,
    queue_rows: Vec<DesignQueueRow>,
    queue_rx: Option<Receiver<(u64, usize, Option<std::result::Result<glaze_core::design::DesignResult, String>>)>>,
    queue_running: bool,
    queue_generation: u64,
    queue_cancel: Option<Arc<AtomicBool>>,
    // Recipe browser.
    recipe_search: String,
    recipe_rows: Vec<DesignRecipeRow>,
    recipe_skipped: Vec<String>,
    recipe_selected: usize,
    recipe_loaded: bool,
    recipe_error: Option<String>,
    // Save variant to library.
    stars: u8,
    save_note: Option<String>,
    save_error: Option<String>,
    auto_save: bool,
    saved_once: bool,
    saved_entry_id: Option<String>,
    // Save current graph as a recipe (v3.4.0).
    save_recipe_name: String,
    save_recipe_keywords: String,
    save_recipe_note: Option<String>,
    save_recipe_error: Option<String>,
    auto_save_recipe: bool,
    save_recipe_done: bool,
    blend_edit_error: Option<String>,
    // Recipe variations (v3.5.0).
    variation_count: usize,
    variation_seed_text: String,
    variation_state: DesignVariationState,
    variation_rx: Option<Receiver<std::result::Result<(glaze_core::RecipeVariationsReport, Vec<Image>), String>>>,
    variation_thumbs: Vec<Option<egui::TextureHandle>>,
    variation_error: Option<String>,
    variation_note: Option<String>,
    variation_selected: usize,
    variation_report: Option<glaze_core::RecipeVariationsReport>,
    variation_saved: bool,
    variation_save_note: Option<String>,
    variation_save_error: Option<String>,
    variation_auto_save: bool,
    variation_source_id: String,
}

impl DesignPanelState {
    fn new() -> Self {
        Self {
            prompt: String::new(),
            seed_text: "1".to_string(),
            variant_count: 3,
            status: DesignUiStatus::Empty,
            error: None,
            result: None,
            thumbnails: Vec::new(),
            selected: 0,
            rx: None,
            generation: 0,
            hold_loading: false,
            auto_insert: None,
            inserted_note: None,
            tab: DesignTab::Generate,
            compare_rx: None,
            compare_thumbs: Vec::new(),
            compare_running: false,
            compare_error: None,
            compare_for: 0,
            queue_text: String::new(),
            queue_rows: Vec::new(),
            queue_rx: None,
            queue_running: false,
            queue_generation: 0,
            queue_cancel: None,
            recipe_search: String::new(),
            recipe_rows: Vec::new(),
            recipe_skipped: Vec::new(),
            recipe_selected: 0,
            recipe_loaded: false,
            recipe_error: None,
            stars: 0,
            save_note: None,
            save_error: None,
            auto_save: false,
            saved_once: false,
            saved_entry_id: None,
            save_recipe_name: String::new(),
            save_recipe_keywords: String::new(),
            save_recipe_note: None,
            save_recipe_error: None,
            auto_save_recipe: false,
            save_recipe_done: false,
            blend_edit_error: None,
            variation_count: 4,
            variation_seed_text: "1".to_string(),
            variation_state: DesignVariationState::Empty,
            variation_rx: None,
            variation_thumbs: Vec::new(),
            variation_error: None,
            variation_note: None,
            variation_selected: 0,
            variation_report: None,
            variation_saved: false,
            variation_save_note: None,
            variation_save_error: None,
            variation_auto_save: false,
            variation_source_id: String::new(),
        }
    }
}

enum DesignAction {
    Select(usize),
    Insert { replace: bool },
}

struct ReusePanelState {
    dir: PathBuf,
    presets: Vec<PresetSummary>,
    message: String,
    error: Option<String>,
    save_name: String,
    save_description: String,
    save_kind: ReuseKind,
    save_node: String,
    refreshed: bool,
}

enum ReusePanelAction {
    Apply { name: String, replace: bool },
    Export { name: String },
    Remove { name: String },
    Import { path: PathBuf },
}

impl ReusePanelState {
    fn new() -> Self {
        Self {
            dir: reuse::resolve_reuse_dir(None),
            presets: Vec::new(),
            message: String::new(),
            error: None,
            save_name: String::new(),
            save_description: String::new(),
            save_kind: ReuseKind::Material,
            save_node: String::new(),
            refreshed: false,
        }
    }
}

#[derive(Default)]
struct PreviewState {
    lit: Option<egui::TextureHandle>,
    tiled: Option<egui::TextureHandle>,
    key: Option<(Project, String, Option<usize>, NormalConvention, EvalDevice)>,
    scheduled_key: Option<(Project, String, Option<usize>, NormalConvention, EvalDevice)>,
    /// Which evaluator produced the current preview, for the preview footer.
    backend: Option<String>,
    eval_error: Option<Problem>,
    lit_error: Option<String>,
    info: Option<String>,
    software: bool,
    eval_res: usize,
    channels: Vec<ChannelPreview>,
    export_maps: Vec<MapPreview>,
    inc: IncrementalEvaluator,
    stats: EvalStats,
    // v3.1.0 live ladder workers.
    preview_worker: Option<LiveWorker>,
    preview_rx: Option<Receiver<LiveMsg>>,
    refine_worker: Option<LiveWorker>,
    refine_rx: Option<Receiver<LiveMsg>>,
    preview_job_id: u64,
    refine_job_id: u64,
    preview_running: bool,
    preview_progress: Option<LiveProgressMsg>,
    refine_running: bool,
    refine_progress: Option<LiveProgressMsg>,
    refine_done: bool,
    refine_cancelled: bool,
    refine_error: Option<String>,
    refine_res: usize,
    refine_ms: f64,
    refine_elapsed_ms: f64,
    preview_ms: f64,
    refine_cache_hits: usize,
    refine_cache_misses: usize,
    refine_cache_hit_ms: f64,
    refine_cache_store_ms: f64,
    refine_threads: usize,
    refined_tiled: Option<egui::TextureHandle>,
    last_edit: Option<std::time::Instant>,
    /// Seam proof for the current preview maps (v3.5.0).
    seam: Option<glaze_core::SeamReport>,
    /// Final rendered maps from the last live preview (v3.7.0 histogram).
    final_maps: BTreeMap<String, Image>,
    hist: Option<glaze_core::MapHistogram>,
    hist_key: Option<(u64, String)>,
    generation: u64,
}

impl PreviewState {
    fn new(ctx: &egui::Context) -> Self {
        let (preview_worker, preview_rx) = LiveWorker::spawn(LiveStage::Preview, 0, ctx.clone());
        let (refine_worker, refine_rx) = LiveWorker::spawn(LiveStage::Refine, 180, ctx.clone());
        Self {
            preview_worker: Some(preview_worker),
            preview_rx: Some(preview_rx),
            refine_worker: Some(refine_worker),
            refine_rx: Some(refine_rx),
            ..Self::default()
        }
    }
}

/// Identity of one requested 3D preview render. Floats are stored in tenths so the
/// key is exact and comparable.
#[derive(Clone, PartialEq)]
struct Preview3dKey {
    project: Project,
    convention: NormalConvention,
    mesh: PreviewMesh,
    environment: PreviewEnvironment,
    yaw_tenths: i32,
    pitch_tenths: i32,
    disp_tenths: i32,
    mid_tenths: i32,
    density: u32,
    time_tenths: i32,
    device: EvalDevice,
}

struct Preview3dJob {
    key: Preview3dKey,
    project: Project,
    convention: NormalConvention,
    settings: Preview3dSettings,
    device: EvalDevice,
    size: usize,
}

struct Preview3dImage {
    image: Image,
    info: String,
    software: bool,
}

struct Preview3dResult {
    key: Preview3dKey,
    outcome: std::result::Result<Preview3dImage, String>,
}

#[derive(Default)]
struct Preview3dShared {
    job: Mutex<Option<Preview3dJob>>,
    result: Mutex<Option<Preview3dResult>>,
    cv: Condvar,
}

struct Preview3dState {
    settings: Preview3dSettings,
    shared: Arc<Preview3dShared>,
    texture: Option<egui::TextureHandle>,
    applied_key: Option<Preview3dKey>,
    submitted_key: Option<Preview3dKey>,
    error: Option<String>,
    info: Option<String>,
    software: bool,
    time: f32,
    playing: bool,
    last_tick: Option<std::time::Instant>,
}

impl Preview3dState {
    fn new() -> Self {
        let shared = Arc::new(Preview3dShared::default());
        spawn_preview3d_worker(shared.clone());
        Self {
            settings: Preview3dSettings::default(),
            shared,
            texture: None,
            applied_key: None,
            submitted_key: None,
            error: None,
            info: None,
            software: false,
            time: 0.0,
            playing: false,
            last_tick: None,
        }
    }
}

/// Background worker for the 3D preview. It always renders the latest queued job on
/// its own thread, so graph edits and light drags never block the editor UI.
fn spawn_preview3d_worker(shared: Arc<Preview3dShared>) {
    let _ = std::thread::Builder::new()
        .name("glaze-preview3d".to_string())
        .spawn(move || loop {
            let job = {
                let mut slot = shared.job.lock().unwrap();
                while slot.is_none() {
                    slot = shared.cv.wait(slot).unwrap();
                }
                slot.take().unwrap()
            };
            let outcome = (|| -> std::result::Result<Preview3dImage, String> {
                let ev = glaze_render::evaluate_project(&job.project, Some(job.size), job.device)
                    .map_err(|e| e.one_line())?
                    .evaluation;
                let preview = glaze_render::render_mesh_preview(
                    &ev.material,
                    job.convention,
                    job.settings,
                    420,
                    420,
                )
                .map_err(|e| e.one_line())?;
                Ok(Preview3dImage {
                    image: preview.image,
                    info: preview.info.summary(),
                    software: preview.info.is_software(),
                })
            })();
            *shared.result.lock().unwrap() = Some(Preview3dResult {
                key: job.key,
                outcome,
            });
        });
}

type LibraryWorkerResult = Result<(LibraryIndex, ThumbnailReport), String>;

struct PacksPanelState {
    library_dir: PathBuf,
    packs: Vec<InstalledPack>,
    verify: HashMap<String, glaze_core::packs::PackVerifyReport>,
    message: String,
    error: Option<String>,
}

struct LibraryPanelState {
    source_dir: PathBuf,
    library_dir: PathBuf,
    builtin: bool,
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

const FILTER_NODE_TYPES: [(&str, &str, &str); 8] = [
    (
        "auto_levels",
        "Auto Levels",
        "Percentile stretch with strength and invert.",
    ),
    (
        "histogram_scan",
        "Histogram Scan",
        "Percentile rank threshold with a contrast window.",
    ),
    (
        "distance",
        "Distance + Angle",
        "Wrapped distance falloff and boundary angle outputs.",
    ),
    (
        "flood_fill",
        "Flood Fill",
        "Seeded colour regions inside a colour tolerance.",
    ),
    (
        "flood_fill_random_grayscale",
        "Flood Fill Random Gray",
        "Connected regions filled with random gray.",
    ),
    (
        "warp",
        "Warp",
        "Wrapped displacement from one or two map fields.",
    ),
    (
        "value_processor",
        "Value Processor",
        "Separate curve per R, G, B and A channel.",
    ),
    (
        "splatter_circular",
        "Splatter Circular",
        "Shapes scattered on concentric rings.",
    ),
];

struct FilterPreview {
    key: String,
    texture: egui::TextureHandle,
    min: f32,
    max: f32,
    mean: f32,
}

struct FilterPanelState {
    selected: String,
    output: String,
    params: BTreeMap<String, BTreeMap<String, Json>>,
    thumbs: BTreeMap<String, FilterPreview>,
    thumb_errors: BTreeMap<String, String>,
    big: Option<FilterPreview>,
    big_error: Option<String>,
}

impl Default for FilterPanelState {
    fn default() -> Self {
        Self {
            selected: "distance".to_string(),
            output: "out".to_string(),
            params: BTreeMap::new(),
            thumbs: BTreeMap::new(),
            thumb_errors: BTreeMap::new(),
            big: None,
            big_error: None,
        }
    }
}

struct MeshAoPanelState {
    obj_path: String,
    samples: u32,
    distance: f32,
    bias: f32,
    size: usize,
    auto_baked: bool,
    ao_image: Option<Image>,
    ao_texture: Option<egui::TextureHandle>,
    view_texture: Option<egui::TextureHandle>,
    stats: Option<glaze_core::mesh_bake::MeshAoStats>,
    error: Option<String>,
    view_error: Option<String>,
    bake_ms: f64,
}

impl Default for MeshAoPanelState {
    fn default() -> Self {
        Self {
            obj_path: "examples/meshes/v230_notched_block.obj".to_string(),
            samples: 64,
            distance: 0.5,
            bias: 0.001,
            size: 256,
            auto_baked: false,
            ao_image: None,
            ao_texture: None,
            view_texture: None,
            stats: None,
            error: None,
            view_error: None,
            bake_ms: 0.0,
        }
    }
}

struct ImagePanelState {
    node_id: String,
    path: String,
    color_space: String,
    wrap: String,
    meta: String,
    preview: Option<egui::TextureHandle>,
    error: Option<String>,
}

impl Default for ImagePanelState {
    fn default() -> Self {
        Self {
            node_id: String::new(),
            path: String::new(),
            color_space: "srgb".to_string(),
            wrap: "tile".to_string(),
            meta: String::new(),
            preview: None,
            error: None,
        }
    }
}

struct ChannelPackPanelState {
    pack: glaze_core::channel_pack::ChannelPack,
    preview: Option<egui::TextureHandle>,
    summary: String,
    error: Option<String>,
    saved_note: String,
    dirty: bool,
}

impl Default for ChannelPackPanelState {
    fn default() -> Self {
        Self {
            pack: glaze_core::channel_pack::ChannelPack::default(),
            preview: None,
            summary: String::new(),
            error: None,
            saved_note: String::new(),
            dirty: false,
        }
    }
}

struct MeshBakePanelState {
    mesh_path: String,
    cage_path: String,
    cage_offset: f32,
    size: usize,
    padding: u32,
    auto: bool,
    preview: Option<egui::TextureHandle>,
    report: Option<glaze_core::mesh_uv_bake::MeshUvBakeReport>,
    error: Option<String>,
    out_dir: PathBuf,
}

impl Default for MeshBakePanelState {
    fn default() -> Self {
        Self {
            mesh_path: "examples/meshes/v230_notched_block.obj".to_string(),
            cage_path: String::new(),
            cage_offset: 0.05,
            size: 512,
            padding: 4,
            auto: false,
            preview: None,
            report: None,
            error: None,
            out_dir: std::env::temp_dir()
                .join(format!("glaze-meshbake-panel-{}", std::process::id())),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum V250Panel {
    Image,
    ChannelPack,
    MeshBake,
}

struct BakePanelState {
    preset: glaze_core::bake::BakePreset,
    format: glaze_core::bake::BakeFormat,
    normal: NormalConvention,
    out_dir: PathBuf,
    report: Option<glaze_core::bake::BakeReport>,
    preview: Option<egui::TextureHandle>,
    error: Option<String>,
    auto_baked: bool,
}

impl Default for BakePanelState {
    fn default() -> Self {
        Self {
            preset: glaze_core::bake::BakePreset::Draft,
            format: glaze_core::bake::BakeFormat::Both,
            normal: NormalConvention::OpenGl,
            out_dir: std::env::temp_dir()
                .join(format!("glaze-bake-panel-{}", std::process::id())),
            report: None,
            preview: None,
            error: None,
            auto_baked: false,
        }
    }
}

enum QueueWorkerMsg {
    Progress(glaze_core::queue::QueueProgress),
    Done(Result<glaze_core::queue::QueueRunSummary, String>),
}

struct QueuePanelState {
    queue_file: PathBuf,
    jobs: Vec<glaze_core::queue::QueueJobRecord>,
    statuses: Vec<String>,
    resume: bool,
    log_dir: String,
    workers: usize,
    stale_timeout_ms: u64,
    secret: String,
    auth_token: String,
    retry_attempts: u32,
    retry_base_ms: u64,
    worker_ids: Vec<String>,
    tiles_done: usize,
    tiles_total: usize,
    requeues: usize,
    running: bool,
    progress_done: usize,
    progress_total: usize,
    progress_active: Option<(usize, String)>,
    summary: Option<glaze_core::queue::QueueRunSummary>,
    message: String,
    error: Option<String>,
    cancel: Option<Arc<AtomicBool>>,
    rx: Option<Receiver<QueueWorkerMsg>>,
}

fn load_queue_panel_state(queue_file: PathBuf) -> QueuePanelState {
    let mut state = QueuePanelState {
        queue_file: queue_file.clone(),
        jobs: Vec::new(),
        statuses: Vec::new(),
        resume: false,
        log_dir: String::new(),
        workers: 2,
        stale_timeout_ms: std::env::var("GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(5000),
        secret: std::env::var("GLAZE_QUEUE_SECRET").unwrap_or_default(),
        auth_token: std::env::var("GLAZE_QUEUE_AUTH_TOKEN").unwrap_or_default(),
        retry_attempts: std::env::var("GLAZE_QUEUE_RETRY_ATTEMPTS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(5),
        retry_base_ms: std::env::var("GLAZE_QUEUE_RETRY_BASE_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(100),
        worker_ids: Vec::new(),
        tiles_done: 0,
        tiles_total: 0,
        requeues: 0,
        running: false,
        progress_done: 0,
        progress_total: 0,
        progress_active: None,
        summary: None,
        message: String::new(),
        error: None,
        cancel: None,
        rx: None,
    };
    match glaze_core::queue::queue_status(&queue_file, None) {
        Ok(status) => {
            state.jobs = status.jobs.clone();
            state.statuses = status.jobs.iter().map(|j| j.status.clone()).collect();
            state.progress_total = status.total_jobs;
            state.progress_done = status.ok + status.failed + status.cancelled;
            state.worker_ids = status.workers.clone();
            state.tiles_total = status.tiles_total;
            state.tiles_done = status.tiles_done;
            state.requeues = status.requeues;
            state.message = if status.has_state {
                state.summary = Some(glaze_core::queue::QueueRunSummary {
                    queue_file: status.queue_file.clone(),
                    state_file: status.state_file.clone(),
                    total_jobs: status.total_jobs,
                    ok: status.ok,
                    failed: status.failed,
                    pending: status.pending,
                    cancelled: status.cancelled,
                    resumed: status.jobs.iter().filter(|j| j.resumed).count(),
                    total_wall_ms: status.total_wall_ms,
                    total_export_ms: status.total_export_ms,
                    total_output_bytes: status.total_output_bytes,
                    jobs: status.jobs.clone(),
                    workers: status.workers.clone(),
                    tiles_total: status.tiles_total,
                    tiles_done: status.tiles_done,
                    requeues: status.requeues,
                });
                format!(
                    "Recorded state: {} ok, {} failed, {} cancelled, {} pending of {} job(s)",
                    status.ok, status.failed, status.cancelled, status.pending, status.total_jobs
                )
            } else {
                format!("Loaded {} job(s); press Start to run", status.total_jobs)
            };
        }
        Err(e) => {
            state.error = Some(e.one_line());
            state.message = e.one_line();
        }
    }
    state
}

struct BatchPanelState {
    job_file: PathBuf,
    jobs: Vec<BatchJob>,
    statuses: Vec<String>,
    workers: usize,
    resume: bool,
    write_logs: bool,
    log_dir: String,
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

#[derive(Default)]
struct CachePanelState {
    info: Option<glaze_core::eval_cache::IncrementalCacheInfo>,
    loading: bool,
    selected: Option<String>,
    /// (is_clear, namespace id, project label) while a confirmation is open.
    confirm: Option<(bool, String, String)>,
    message: Option<(bool, String)>,
    error: Option<String>,
    refreshed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProfilerUiState {
    Empty,
    Working,
    Done,
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProfileSortColumn {
    Order,
    Node,
    Type,
    Wave,
    Time,
    Share,
    State,
}

impl ProfileSortColumn {
    fn label(self) -> &'static str {
        match self {
            ProfileSortColumn::Order => "#",
            ProfileSortColumn::Node => "Node",
            ProfileSortColumn::Type => "Type",
            ProfileSortColumn::Wave => "Wave",
            ProfileSortColumn::Time => "Time ms",
            ProfileSortColumn::Share => "Share",
            ProfileSortColumn::State => "State",
        }
    }
    fn default_descending(self) -> bool {
        matches!(self, ProfileSortColumn::Time | ProfileSortColumn::Share)
    }
}

struct ProfilerPanelState {
    state: ProfilerUiState,
    report: Option<ProfileReport>,
    error: Option<String>,
    size: usize,
    top: usize,
    sort: ProfileSortColumn,
    sort_ascending: bool,
    selected: Option<String>,
    rx: Option<Receiver<Result<ProfileReport, String>>>,
    started: Option<std::time::Instant>,
}

impl Default for ProfilerPanelState {
    fn default() -> Self {
        Self {
            state: ProfilerUiState::Empty,
            report: None,
            error: None,
            size: 128,
            top: 8,
            sort: ProfileSortColumn::Time,
            sort_ascending: false,
            selected: None,
            rx: None,
            started: None,
        }
    }
}

fn cell(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 24.0), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    add(&mut child);
}

fn profile_sort_header(
    ui: &mut Ui,
    p: &primer::Palette,
    label: &str,
    width: f32,
    active: bool,
    ascending: bool,
) -> bool {
    let mut clicked = false;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width, 26.0), egui::Sense::hover());
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    child.spacing_mut().item_spacing.x = 2.0;
    let color = if active { p.fg_accent } else { p.fg_muted };
    let text = RichText::new(label)
        .font(primer::medium_font(primer::TEXT_XS))
        .color(color);
    let resp = child.add(egui::Button::new(text).frame(false).small());
    if resp.clicked() {
        clicked = true;
    }
    if active {
        let (icon_rect, _) =
            child.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
        primer::paint_icon(
            child.painter(),
            icon_rect,
            if ascending { "arrow-up-16" } else { "arrow-down-16" },
            p.fg_accent,
        );
    }
    clicked
}

fn profile_share_cell(
    ui: &mut Ui,
    p: &primer::Palette,
    share_percent: f64,
    hot: bool,
    width: f32,
) {
    let bar_w = (width - 58.0).max(40.0);
    let (rect, _) = ui.allocate_exact_size(egui::vec2(bar_w, 8.0), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, egui::Rounding::same(4.0), p.bg_neutral_muted);
    let fraction = (share_percent as f32 / 100.0).clamp(0.0, 1.0);
    if fraction > 0.0 {
        let fill = egui::Rect::from_min_size(rect.min, egui::vec2(bar_w * fraction, 8.0));
        painter.rect_filled(
            fill,
            egui::Rounding::same(4.0),
            if hot { p.fg_attention } else { p.bg_accent_emphasis },
        );
    }
    ui.add_space(3.0);
    ui.label(
        RichText::new(format!("{:.1}%", share_percent))
            .font(primer::medium_font(primer::TEXT_XS))
            .color(if hot { p.fg_attention } else { p.fg_default }),
    );
}

/// Confirmation or result dialog for the graph commands (v3.6.0).
#[derive(Debug, Clone)]
enum GraphDialog {
    Tidy {
        layers: usize,
        moved: usize,
        nodes: Vec<String>,
    },
    Unused {
        nodes: Vec<(String, String)>,
    },
    Collapse {
        selected: Vec<String>,
        name: String,
        error: Option<String>,
    },
}

struct GlazeApp {
    editor: Editor,
    path: Option<PathBuf>,
    canvas: CanvasState,
    palette_search: String,
    status: String,
    file_error: Option<Problem>,
    preview: PreviewState,
    preview3d: Preview3dState,
    show_3d_center: bool,
    show_timeline: bool,
    show_curves_center: bool,
    show_script_center: bool,
    show_volume_panel: bool,
    show_filters_center: bool,
    show_meshao_center: bool,
    show_bake_center: bool,
    v250_center: Option<V250Panel>,
    filters: FilterPanelState,
    meshao: MeshAoPanelState,
    bake: BakePanelState,
    image_panel: ImagePanelState,
    pack_panel: ChannelPackPanelState,
    meshbake_panel: MeshBakePanelState,
    show_2d_maps: bool,
    maps_tiled: bool,
    curve_point_sel: Option<usize>,
    show_reuse_panel: bool,
    reuse: ReusePanelState,
    show_design_panel: bool,
    design: DesignPanelState,
    timeline_track_node: String,
    timeline_track_param: String,
    timeline_message: String,
    timeline_add_open: bool,
    preview_map: usize,
    /// Layer blend preview scope: None = all active layers, Some(k) = base plus the
    /// first k layers in the stack.
    preview_layers: Option<usize>,
    preview_convention: NormalConvention,
    export_dialog: ExportDialog,
    show_export: bool,
    /// Seam proof details popover open state (v3.5.0).
    show_seam_popover: bool,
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
    show_packs_panel: bool,
    group_name_buffer: String,
    group_message: String,
    group_message_error: bool,
    flatten_notice: Option<String>,
    flatten_notice_error: bool,
    expose_name_buffers: HashMap<String, String>,
    plugins_message: String,
    plugin_packs: Vec<glaze_core::packs::PackRegistryEntry>,
    plugin_packs_skipped: Vec<glaze_core::packs::PackSkippedPlugin>,
    plugin_packs_message: String,
    plugin_packs_error: Option<String>,
    show_library_panel: bool,
    show_batch_panel: bool,
    show_queue_panel: bool,
    show_history_panel: bool,
    show_settings: bool,
    show_cache_panel: bool,
    cache_panel: CachePanelState,
    show_profiler_panel: bool,
    profiler: ProfilerPanelState,
    show_live_window: bool,
    state_dir: PathBuf,
    recent: Vec<RecentEntry>,
    recovery: Option<RecoveryMeta>,
    last_autosave: Option<std::time::Instant>,
    last_autosaved_project: Option<Project>,
    curve_drag: Option<(usize, usize)>,
    /// Active curve parameter for nodes with several curves (value_processor).
    curve_active_param: Option<String>,
    /// Inline error from the curve editor text entry.
    curve_error: Option<String>,
    /// Open graph command confirmation or result dialog (v3.6.0).
    graph_dialog: Option<GraphDialog>,
    canvas_previews: CanvasPreviews,
    canvas_preview_mode: CanvasPreviewMode,
    canvas_preview_state: Option<String>,
    levels: LevelsState,
    settings: UiSettings,
    active_theme: PrimerTheme,
    library: LibraryPanelState,
    packs: PacksPanelState,
    batch: BatchPanelState,
    queue: QueuePanelState,
}

fn load_plugin_registry() -> (PathBuf, PluginRegistry) {
    let library = library::resolve_library_dir(None);
    let dir = default_plugins_dir();
    if dir.exists() {
        let reg = glaze_core::plugins::load_registry_for_library(&dir, &library);
        return (dir, reg);
    }
    // Development and `cargo test` runs may start outside the workspace root; fall
    // back to the repository's plugins folder when the configured one is absent.
    let fallback = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../plugins");
    if fallback.exists() {
        let reg = glaze_core::plugins::load_registry_for_library(&fallback, &library);
        return (fallback, reg);
    }
    let reg = glaze_core::plugins::load_registry_for_library(&dir, &library);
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

fn example_material_path(file: &str) -> Option<PathBuf> {
    let direct = Path::new("examples/materials").join(file);
    if direct.exists() {
        return Some(direct);
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/materials")
        .join(file);
    if repo.exists() {
        Some(repo)
    } else {
        None
    }
}

fn default_queue_file(options: &AppOptions) -> PathBuf {
    if let Some(p) = &options.queue_file {
        return p.clone();
    }
    if let Ok(v) = std::env::var("GLAZE_QUEUE_FILE") {
        if !v.trim().is_empty() {
            return PathBuf::from(v);
        }
    }
    let repo_examples =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/queue/jobs.json");
    if Path::new("examples/queue/jobs.json").exists() {
        PathBuf::from("examples/queue/jobs.json")
    } else {
        repo_examples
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
    let repo_examples =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../examples/batch/jobs.json");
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
        resume: false,
        write_logs: true,
        log_dir: String::new(),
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
            state.error = Some(format!(
                "cannot read job file '{}': {e}",
                job_file.display()
            ));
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
        Self::new_with_ctx(&cc.egui_ctx, options, report)
    }

    fn new_with_ctx(
        ctx: &egui::Context,
        options: AppOptions,
        report: Arc<Mutex<RunStatus>>,
    ) -> Self {
        primer::install_fonts(ctx);
        let mut settings = primer::load_settings();
        if let Some(mode) = options.theme {
            settings.theme = mode;
        }
        if let Some(dir) = &options.spill_dir {
            settings.spill_dir = dir.trim().to_string();
        }
        if let Some(n) = options.threads {
            settings.threads = n.clamp(1, 256);
        }
        glaze_core::eval::set_threads_override(if settings.threads == 0 {
            None
        } else {
            Some(settings.threads)
        });
        let initial_spill = settings.spill_dir.trim().to_string();
        glaze_core::stream_maps::set_spill_dir_override(if initial_spill.is_empty() {
            None
        } else {
            Some(PathBuf::from(&initial_spill))
        });
        let active_theme = settings.theme.resolve(primer::system_is_dark(ctx));
        primer::apply(ctx, active_theme);

        let (plugins_dir, plugins) = load_plugin_registry();
        set_active_registry(plugins.clone());
        let library_source = default_library_source(&options);
        let library_dir = library::resolve_library_dir(options.library_dir.as_deref());
        let batch_file = default_batch_file(&options);
        let initial_batch_resume = options.batch_resume;
        let initial_batch_log_dir = options.batch_log_dir.clone();
        let queue_file = default_queue_file(&options);
        let preview_mode = options
            .canvas_preview
            .as_deref()
            .and_then(CanvasPreviewMode::parse)
            .unwrap_or_default();
        let preview_map_index = options
            .preview_map
            .as_deref()
            .and_then(|k| MAP_KEYS.iter().position(|m| m.eq_ignore_ascii_case(k.trim())))
            .unwrap_or(0);
        let preview_state_opt = options.preview_state.clone();
        let mut app = Self {
            editor: Editor::new(starter_project("Untitled", 512)),
            path: None,
            canvas: CanvasState::default(),
            palette_search: String::new(),
            status: "Ready".to_string(),
            file_error: None,
            preview: PreviewState::new(ctx),
            preview3d: Preview3dState::new(),
            show_3d_center: false,
            show_timeline: false,
            show_curves_center: false,
            show_script_center: false,
            show_volume_panel: false,
            show_filters_center: false,
            show_meshao_center: false,
            show_bake_center: false,
            v250_center: None,
            image_panel: ImagePanelState::default(),
            pack_panel: ChannelPackPanelState::default(),
            meshbake_panel: MeshBakePanelState::default(),
            filters: FilterPanelState::default(),
            meshao: MeshAoPanelState::default(),
            bake: BakePanelState::default(),
            show_2d_maps: true,
            maps_tiled: false,
            curve_point_sel: None,
            show_reuse_panel: false,
            reuse: ReusePanelState::new(),
            show_design_panel: false,
            design: DesignPanelState::new(),
            timeline_track_node: String::new(),
            timeline_track_param: String::new(),
            timeline_message: String::new(),
            timeline_add_open: false,
            preview_map: preview_map_index,
            preview_layers: None,
            preview_convention: NormalConvention::OpenGl,
            export_dialog: ExportDialog::default(),
            show_export: false,
            show_seam_popover: options
                .seam_state
                .as_deref()
                .map(|s| s.contains("details") || s == "popover")
                .unwrap_or(false),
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
            show_packs_panel: false,
            group_name_buffer: "Stone Base Group".to_string(),
            group_message: String::new(),
            flatten_notice: None,
            flatten_notice_error: false,
            group_message_error: false,
            expose_name_buffers: HashMap::new(),
            plugins_message: String::new(),
            plugin_packs: Vec::new(),
            plugin_packs_skipped: Vec::new(),
            plugin_packs_message: String::new(),
            plugin_packs_error: None,
            show_library_panel: false,
            show_batch_panel: false,
            show_queue_panel: false,
            show_history_panel: false,
            show_settings: false,
            show_cache_panel: false,
            show_profiler_panel: false,
            profiler: ProfilerPanelState::default(),
            cache_panel: CachePanelState::default(),
            show_live_window: false,
            state_dir: workspace::default_state_dir(),
            recent: Vec::new(),
            recovery: None,
            last_autosave: None,
            last_autosaved_project: None,
            curve_drag: None,
            curve_active_param: None,
            curve_error: None,
            graph_dialog: None,
            canvas_previews: CanvasPreviews::new(ctx, preview_mode),
            canvas_preview_mode: preview_mode,
            canvas_preview_state: preview_state_opt.clone(),
            levels: LevelsState::default(),
            settings,
            active_theme,
            packs: PacksPanelState {
                library_dir: library_dir.clone(),
                packs: Vec::new(),
                verify: HashMap::new(),
                message: "Install the starter pack or a pack folder".to_string(),
                error: None,
            },
            library: LibraryPanelState {
                source_dir: library_source,
                library_dir,
                builtin: false,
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
            batch: {
                let mut batch = load_batch_state(batch_file, 1);
                batch.resume = initial_batch_resume;
                if let Some(dir) = &initial_batch_log_dir {
                    batch.log_dir = dir.clone();
                    batch.write_logs = true;
                }
                batch
            },
            queue: load_queue_panel_state(queue_file),
        };
        app.recent = workspace::load_recent(&app.state_dir);
        app.recovery = workspace::recovery_info(&app.state_dir);
        app.setup_initial_state(ctx);
        if let Some(state) = preview_state_opt.clone() {
            app.apply_preview_automation(ctx, &state);
        }
        if let Some(state) = app.options.levels_state.clone() {
            app.apply_levels_automation(&state);
        }
        if let Some(state) = app.options.layers_state.clone() {
            app.apply_layers_automation(&state);
        }
        if let Some(state) = app.options.group_state.clone() {
            app.apply_group_automation(&state);
        }
        if let Some(state) = app.options.profile_state.clone() {
            app.apply_profile_automation(&state);
        }
        // CLI flags must survive the view-specific state reload (Batch view reloads
        // the manifest and would otherwise drop `--batch-resume`/`--batch-log-dir`).
        if initial_batch_resume {
            app.batch.resume = true;
        }
        if let Some(dir) = initial_batch_log_dir {
            app.batch.log_dir = dir;
            app.batch.write_logs = true;
        }
        if app.options.queue_resume {
            app.queue.resume = true;
        }
        if let Some(dir) = app.options.queue_log_dir.clone() {
            app.queue.log_dir = dir;
        }
        if app.recovery.is_some() && !app.options.automated() {
            app.show_history_panel = true;
            app.status =
                "Recovery file found for unsaved changes. Open History to recover or discard it."
                    .to_string();
        }
        app
    }

    fn setup_initial_state(&mut self, ctx: &egui::Context) {
        // 1. Pick the starting project.
        if let Some(path) = self.options.open.clone() {
            self.open_path(&path);
        } else if let Some(preset) = self.options.preset.clone() {
            self.new_from_preset(&preset);
        } else if self.options.view != AppView::Open {
            let preset = match self.options.view {
                AppView::Layers
                | AppView::Post
                | AppView::Render
                | AppView::Ladder
                | AppView::Profiler => "painted_metal",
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
                self.export_dialog.settings.eval_device = self.settings.eval_device;
                if let Some(state) = self.options.export_state.clone() {
                    self.apply_export_automation(&state);
                }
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
                    // Enter the nested graph so the Groups view opens ready for free-form
                    // nested editing (rename, expose/unexpose, reorder, dissolve).
                    if let Err(e) = self.editor.open_group_node(&node_id) {
                        self.status = e.one_line();
                    }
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
                self.refresh_plugin_packs();
                self.plugins_message = format!(
                    "{} plugin(s) installed, {} validation issue(s)",
                    self.plugins.plugins.len(),
                    self.plugins.issues.len()
                );
                self.status = format!(
                    "Plugins view: {} plugin(s), {} node type(s), {} validation issue(s), {} pack(s) in the registry",
                    self.plugins.plugins.len(),
                    self.plugins.nodes.len(),
                    self.plugins.issues.len(),
                    self.plugin_packs.len()
                );
            }
            AppView::Packs => {
                self.show_packs_panel = true;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_library_panel = false;
                self.show_batch_panel = false;
                // Make sure the bundled starter pack is installed and a node that a
                // preset can target is selected so the panel is populated.
                if packs::list_packs(&self.packs.library_dir)
                    .map(|p| p.is_empty())
                    .unwrap_or(true)
                {
                    let _ = packs::install_bundled_pack(&self.packs.library_dir);
                }
                self.refresh_packs();
                let target = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "bricks")
                    .map(|n| n.id.clone())
                    .or_else(|| {
                        self.editor
                            .project()
                            .nodes
                            .iter()
                            .find(|n| n.node_type == "value_noise")
                            .map(|n| n.id.clone())
                    });
                if let Some(id) = target {
                    let _ = self.editor.select(Some(&id));
                }
                self.status = format!("Packs view: {} installed", self.packs.packs.len());
            }
            AppView::Library => {
                self.show_library_panel = true;
                self.library.builtin = true;
                self.show_timeline = false;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_packs_panel = false;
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
                self.show_queue_panel = false;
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
            AppView::Queue => {
                self.show_queue_panel = true;
                self.show_batch_panel = false;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_library_panel = false;
                let path = self.queue.queue_file.clone();
                self.queue = load_queue_panel_state(path);
                self.status = format!(
                    "Queue view: {}",
                    self.queue
                        .error
                        .clone()
                        .unwrap_or_else(|| self.queue.message.clone())
                );
            }
            AppView::History => {
                self.show_history_panel = true;
                self.recent = workspace::load_recent(&self.state_dir);
                self.recovery = workspace::recovery_info(&self.state_dir);
                self.status = format!(
                    "History: {} undo / {} redo step(s); {} recent graph(s); recovery {}",
                    self.editor.undo_depth(),
                    self.editor.redo_depth(),
                    self.recent.len(),
                    if self.recovery.is_some() {
                        "file found"
                    } else {
                        "file clear"
                    }
                );
            }
            AppView::Shape => {
                let id = self.editor.unique_node_id("curve_shape");
                let node = Node::new(&id, "shape_curve").with_position(760.0, 260.0);
                if let Err(e) = self.editor.add_node(node) {
                    self.status = e.one_line();
                }
                let _ = self.editor.select(Some(&id));
                self.status = format!(
                    "Shape view: selected '{id}' (shape_curve). Drag the control points in the Bezier viewport in the inspector."
                );
                self.canvas.request_fit();
            }
            AppView::Settings => {
                self.show_settings = true;
                self.status = format!(
                    "Settings: appearance {} (resolved {})",
                    self.settings.theme.as_str(),
                    self.active_theme.as_str()
                );
            }
            AppView::Preview3d => {
                self.show_3d_center = true;
                self.show_timeline = false;
                self.preview3d.settings = Preview3dSettings::default();
                self.preview3d.settings.displacement_strength = 0.08;
                self.preview3d.settings.mesh_density = 64;
                self.preview3d.settings.mesh = PreviewMesh::Plane;
                let _ = self.editor.select(None);
                self.status = "3D preview: plane displaced by the height channel (strength 0.08, density 64). Drag the viewport to move the light.".to_string();
            }
            AppView::Timeline => {
                self.show_3d_center = true;
                self.show_timeline = true;
                self.preview3d.settings = Preview3dSettings::default();
                self.preview3d.settings.displacement_strength = 0.08;
                self.preview3d.settings.mesh_density = 64;
                self.preview3d.settings.mesh = PreviewMesh::Sphere;
                if self.editor.project().animation.is_none() {
                    self.seed_demo_animation();
                }
                self.preview3d.time = 0.8;
                self.preview3d.playing = false;
                self.status = "Timeline: add tracks, key node parameters, scrub or play. The 3D preview plays the animation in real time.".to_string();
            }
            AppView::Curves => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("curve_paths.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = true;
                let pick = self
                    .editor
                    .selected()
                    .filter(|id| {
                        self.editor
                            .project()
                            .node(id)
                            .map(|n| curve_editor_param(&n.node_type).is_some())
                            .unwrap_or(false)
                    })
                    .map(|s| s.to_string())
                    .or_else(|| {
                        self.editor
                            .project()
                            .nodes
                            .iter()
                            .find(|n| n.node_type == "curve_gradient")
                            .or_else(|| {
                                self.editor
                                    .project()
                                    .nodes
                                    .iter()
                                    .find(|n| curve_editor_param(&n.node_type).is_some())
                            })
                            .map(|n| n.id.clone())
                    });
                if let Some(id) = pick {
                    let _ = self.editor.select(Some(&id));
                }
                self.status = "Curves: drag control points in the curve editor. curve_gradient drives gradients, spline_warp bends patterns along a path and shape_path places shapes on it.".to_string();
            }
            AppView::Presets => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("curve_paths.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_reuse_panel = true;
                self.reuse.refreshed = false;
                self.refresh_reuse_presets();
                self.status = "Presets: save a material or graph branch from this project, then open or insert it in another document.".to_string();
            }
            AppView::Design => {
                self.show_design_panel = true;
                self.show_reuse_panel = false;
                self.show_groups_panel = false;
                self.show_plugins_panel = false;
                self.show_packs_panel = false;
                self.show_library_panel = false;
                self.show_batch_panel = false;
                self.show_queue_panel = false;
                self.show_history_panel = false;
                self.show_cache_panel = false;
                let prompt = self.options.design_prompt.clone().unwrap_or_default();
                let state = self
                    .options
                    .design_state
                    .clone()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                if !prompt.is_empty() {
                    self.design.prompt = prompt.clone();
                }
                match state.as_str() {
                    "empty" => {
                        self.design.status = DesignUiStatus::Empty;
                        self.design.result = None;
                        self.design.error = None;
                        self.design.thumbnails.clear();
                        self.status = "Design: type a material prompt to build an editable graph and three variants with the local recipe engine".to_string();
                    }
                    "loading" => {
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "rusty iron plate".to_string();
                        }
                        self.design.status = DesignUiStatus::Loading;
                        self.design.hold_loading = true;
                        self.design.error = None;
                        self.design.result = None;
                        self.design.thumbnails.clear();
                        self.status = "Design: building graph and rendering variant thumbnails".to_string();
                    }
                    "error" => {
                        // An empty prompt is a real error state produced by Generate.
                        self.design.prompt = prompt;
                        self.start_design(ctx);
                    }
                    "fallback" => {
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "blorptastic surface".to_string();
                        }
                        self.start_design(ctx);
                    }
                    "inserted" => {
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "rusty iron plate".to_string();
                        }
                        self.design.auto_insert = Some(DesignInsertMode::NewProject);
                        self.start_design(ctx);
                    }
                    "replaced" => {
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "wet slate roof".to_string();
                        }
                        self.design.auto_insert = Some(DesignInsertMode::ReplaceGraph);
                        self.start_design(ctx);
                    }
                    "browser" => {
                        self.design.tab = DesignTab::Recipes;
                        self.design.recipe_loaded = false;
                        self.refresh_design_recipes();
                        self.status = "Design: browse built-in and user-supplied recipes".to_string();
                    }
                    "compare" => {
                        self.design.tab = DesignTab::Compare;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "rusty iron with brass rivets".to_string();
                        }
                        self.start_design(ctx);
                    }
                    "queue" => {
                        self.design.tab = DesignTab::Queue;
                        if self.design.queue_text.trim().is_empty() {
                            if prompt.trim().is_empty() {
                                self.design.queue_text = "rusty iron plate\nblorptastic surface\n\nwet moss\nworn brass".to_string();
                            } else if prompt.contains('|') {
                                self.design.queue_text = prompt.replace('|', "\n");
                            } else {
                                self.design.queue_text = prompt.replace("\\n", "\n");
                            }
                        }
                        self.start_design_queue(ctx);
                    }
                    "saved" => {
                        self.design.tab = DesignTab::Generate;
                        self.design.auto_save = true;
                        self.design.saved_once = false;
                        self.design.stars = 4;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt = "rusty iron with brass rivets".to_string();
                        }
                        self.start_design(ctx);
                    }
                    "blend" => {
                        self.design.tab = DesignTab::Blend;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt =
                                "rusty iron with brass rivets and worn leather".to_string();
                        }
                        self.design.auto_insert = Some(DesignInsertMode::NewProject);
                        self.start_design(ctx);
                    }
                    "blend-empty" => {
                        self.design.tab = DesignTab::Blend;
                        self.design.status = DesignUiStatus::Empty;
                        self.design.result = None;
                        self.design.error = None;
                        self.design.thumbnails.clear();
                        self.status = "Design: blend panel with no blend graph yet".to_string();
                    }
                    "blend-loading" => {
                        self.design.tab = DesignTab::Blend;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt =
                                "rusty iron with brass rivets and worn leather".to_string();
                        }
                        self.design.status = DesignUiStatus::Loading;
                        self.design.hold_loading = true;
                        self.design.error = None;
                        self.design.result = None;
                        self.design.thumbnails.clear();
                        self.status = "Design: building the blended layer stack".to_string();
                    }
                    "blend-error" => {
                        self.design.tab = DesignTab::Blend;
                        self.design.prompt = prompt;
                        self.start_design(ctx);
                    }
                    "blend-fallback" => {
                        self.design.tab = DesignTab::Blend;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt =
                                "rusty iron with blorptastic rivets".to_string();
                        }
                        self.design.auto_insert = Some(DesignInsertMode::NewProject);
                        self.start_design(ctx);
                    }
                    "save-recipe" => {
                        self.design.tab = DesignTab::Generate;
                        if self.design.prompt.trim().is_empty() {
                            self.design.prompt =
                                "rusty iron with brass rivets and worn leather".to_string();
                        }
                        self.design.auto_insert = Some(DesignInsertMode::NewProject);
                        self.design.auto_save_recipe = true;
                        self.design.save_recipe_done = false;
        self.design.blend_edit_error = None;
                        self.design.save_recipe_name = "Rusty Heritage Plate".to_string();
                        self.design.save_recipe_keywords =
                            "heritageplate, layered iron".to_string();
                        self.start_design(ctx);
                    }
                    "variations-empty" => {
                        self.design.tab = DesignTab::Recipes;
                        self.design.recipe_loaded = false;
                        self.refresh_design_recipes();
                        self.design.variation_state = DesignVariationState::Empty;
                        self.design.variation_error = None;
                        self.design.variation_note = None;
                        self.design.variation_report = None;
                        self.design.variation_thumbs.clear();
                        self.design.variation_saved = false;
                        self.design.variation_save_note = None;
                        self.design.variation_save_error = None;
                        self.status = "Design: recipe variations empty state".to_string();
                    }
                    "variations-working" => {
                        self.design.tab = DesignTab::Recipes;
                        self.design.recipe_loaded = false;
                        self.refresh_design_recipes();
                        self.design.variation_state = DesignVariationState::Working;
                        self.design.variation_count = 4;
                        self.design.variation_seed_text = "1".to_string();
                        self.design.variation_error = None;
                        self.design.variation_note = None;
                        self.design.variation_report = None;
                        self.design.variation_thumbs = vec![None; 4];
                        self.design.variation_saved = false;
                        self.design.variation_auto_save = false;
                        self.status = "Recipe variations: generating 4 variations and rendering 512 px previews...".to_string();
                    }
                    "variations-error" => {
                        self.design.tab = DesignTab::Recipes;
                        self.design.recipe_loaded = false;
                        self.refresh_design_recipes();
                        self.design.variation_state = DesignVariationState::Error;
                        self.design.variation_count = 4;
                        self.design.variation_seed_text = "-3".to_string();
                        self.design.variation_report = None;
                        self.design.variation_thumbs.clear();
                        self.design.variation_saved = false;
                        self.design.variation_error = Some("Seed must be a whole number between 0 and 18446744073709551615.".to_string());
                        self.design.variation_note = None;
                        self.status = "Recipe variations failed: invalid seed".to_string();
                    }
                    "variations-done" | "variations-saved" => {
                        self.design.tab = DesignTab::Recipes;
                        self.design.recipe_loaded = false;
                        self.refresh_design_recipes();
                        self.design.recipe_search.clear();
                        if let Some(pos) = self
                            .design
                            .recipe_rows
                            .iter()
                            .position(|r| r.id == "brick")
                            .or_else(|| self.design.recipe_rows.iter().position(|r| r.id.contains("brick")))
                        {
                            self.design.recipe_selected = pos;
                        }
                        self.design.variation_count = 4;
                        self.design.variation_seed_text = "1".to_string();
                        self.design.variation_auto_save = state == "variations-saved";
                        self.design.variation_saved = false;
                        self.start_recipe_variations(ctx);
                    }
                    _ => {
                        if self.design.prompt.trim().is_empty() {
                            self.design.status = DesignUiStatus::Empty;
                        } else {
                            self.start_design(ctx);
                        }
                        self.status = "Design: local recipe engine (not a language model); offline and deterministic".to_string();
                    }
                }
            }
            AppView::Script => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v220_scripted_cells.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = true;
                self.show_volume_panel = false;
                let pick = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "pixel_script")
                    .map(|n| n.id.clone());
                if let Some(id) = pick {
                    let _ = self.editor.select(Some(&id));
                }
                self.status = "Scripting: edit the per-pixel script, check the API reference and see errors linked to the node.".to_string();
            }
            AppView::Volume => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v220_volumetric.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = true;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = true;
                self.preview3d.settings = Preview3dSettings::default();
                self.preview3d.settings.displacement_strength = 0.08;
                self.preview3d.settings.mesh_density = 64;
                self.preview3d.settings.mesh = PreviewMesh::Plane;
                let pick = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "volume_sphere")
                    .or_else(|| {
                        self.editor
                            .project()
                            .nodes
                            .iter()
                            .find(|n| n.node_type.starts_with("volume_"))
                    })
                    .map(|n| n.id.clone());
                if let Some(id) = pick {
                    let _ = self.editor.select(Some(&id));
                }
                self.status = "Volume: 3D and volumetric nodes are authored in the graph and previewed in the displaced 3D viewport.".to_string();
            }
            AppView::Iterate => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v220_scripted_cells.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                let pick = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "graph_iterate")
                    .map(|n| n.id.clone());
                if let Some(id) = pick {
                    let _ = self.editor.select(Some(&id));
                }
                self.status = "Iterate: graph_iterate runs the embedded subgraph N times and feeds the previous result back through graph_input.".to_string();
            }
            AppView::Filters => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v230_filters.glaze") {
                        self.open_path(&path);
                    } else if let Some(path) = example_material_path("brick_wall.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = true;
                self.show_meshao_center = false;
                self.filters = FilterPanelState::default();
                self.status = "Filters: eight Designer filter nodes with live previews; select a card to edit parameters and switch outputs such as distance and angle.".to_string();
            }
            AppView::MeshAo => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v230_mesh_bake.glaze") {
                        self.open_path(&path);
                    } else if let Some(path) = example_material_path("brick_wall.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = false;
                self.show_meshao_center = true;
                self.meshao = MeshAoPanelState::default();
                self.status = "Mesh AO: bake real OBJ mesh ambient occlusion with BVH rays and view it on the imported mesh; height-field mode stays the fast path.".to_string();
            }
            AppView::Bake => {
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = false;
                self.show_meshao_center = false;
                self.show_bake_center = true;
                self.bake = BakePanelState::default();
                self.run_bake(ctx);
                self.status = "Bake: presets for 256/512/1024/2048 px, a real byte and time report, and PNG + tiled EXR output.".to_string();
            }
            AppView::ImageInput => {
                if self.options.open.is_none() && self.options.preset.is_none() {
                    if let Some(path) = example_material_path("v250_image_input.glaze") {
                        self.open_path(&path);
                    } else if let Some(path) = example_material_path("brick_wall.glaze") {
                        self.open_path(&path);
                    }
                }
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = false;
                self.show_meshao_center = false;
                self.show_bake_center = false;
                self.v250_center = Some(V250Panel::Image);
                self.image_panel = ImagePanelState::default();
                if let Some(id) = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "image")
                    .map(|n| n.id.clone())
                {
                    let _ = self.editor.select(Some(&id));
                }
                self.load_image_panel(ctx);
                self.status = "Image input: PNG, TIFF and EXR files with sRGB/linear colour space, 8/16-bit and half-float reads, and tileable wrap.".to_string();
            }
            AppView::ChannelPack => {
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = false;
                self.show_meshao_center = false;
                self.show_bake_center = false;
                self.v250_center = Some(V250Panel::ChannelPack);
                self.pack_panel = ChannelPackPanelState::default();
                if let Some(pack) = self.editor.project().channel_pack.clone() {
                    self.pack_panel.pack = pack;
                }
                self.run_pack_panel(ctx);
                self.status = "Channel pack: pack up to four maps or graph outputs into R/G/B/A with per-channel invert and 8/16-bit output, saved in the document.".to_string();
            }
            AppView::MeshBake => {
                self.show_3d_center = false;
                self.show_timeline = false;
                self.show_curves_center = false;
                self.show_script_center = false;
                self.show_volume_panel = false;
                self.show_filters_center = false;
                self.show_meshao_center = false;
                self.show_bake_center = false;
                self.v250_center = Some(V250Panel::MeshBake);
                self.meshbake_panel = MeshBakePanelState::default();
                self.run_meshbake_panel(ctx);
                self.meshbake_panel.auto = true;
                self.status = "Bake to mesh UVs: rasterise an OBJ UV layout with padding, island dilation and per-face tangent normals; optional low-poly cage; FBX is not supported.".to_string();
            }
            AppView::Profiler => {
                self.show_profiler_panel = true;
                self.canvas.request_fit();
                self.status = "Node profiler: real CPU evaluator timings, cache hits, parallel share and hotspots; profiling never changes rendered bytes".to_string();
            }
            AppView::Cache => {
                self.show_cache_panel = true;
                self.cache_panel.refreshed = false;
                self.refresh_cache_panel();
                self.status = "Cache inspector: project namespaces, hit rate, prune oldest and clear this project".to_string();
            }
            AppView::Render => {
                self.show_live_window = true;
                let _ = self.editor.mutate_project(|p| {
                    p.resolution = 4096;
                    Ok(())
                });
                self.canvas.request_fit();
                self.status = "Rendering at 4096 px on the background worker; input and panels stay responsive".to_string();
            }
            AppView::Ladder => {
                self.show_live_window = true;
                let _ = self.editor.mutate_project(|p| {
                    p.resolution = 2048;
                    if let Some(node) = p.nodes.iter_mut().find(|n| n.id == "base_metal") {
                        let prior = node.params.get("value").and_then(|v| v.as_f64()).unwrap_or(0.94);
                        node.params.insert("value".to_string(), json!((prior - 0.2).max(0.0)));
                    }
                    Ok(())
                });
                self.canvas.request_fit();
                self.status = "Resolution ladder: 128 px preview followed by one 2048 px refine that reuses the project cache".to_string();
            }
            AppView::Channels => {
                self.show_3d_center = false;
                let existing: Vec<String> = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == "channel")
                    .map(|n| n.id.clone())
                    .collect();
                let mut selected = existing.first().cloned();
                if existing.is_empty() {
                    let conns = self.editor.project().connections.clone();
                    let targets = [
                        ("roughness", "roughness", "ch_rough", [1130.0, 180.0]),
                        ("height", "height", "ch_height", [1130.0, 300.0]),
                        ("metallic", "metallic", "ch_metal", [1130.0, 420.0]),
                    ];
                    for (port, channel, id, pos) in targets {
                        let Some(conn) = conns
                            .iter()
                            .find(|c| c.to_node == "material" && c.to_port == port)
                            .cloned()
                        else {
                            continue;
                        };
                        let node = Node::new(id, "channel")
                            .with_param("channel", channel)
                            .with_position(pos[0], pos[1]);
                        if self.editor.add_node(node).is_ok()
                            && self
                                .editor
                                .connect(&conn.from_node, &conn.from_port, id, "in")
                                .is_ok()
                            && selected.is_none()
                        {
                            selected = Some(id.to_string());
                        }
                    }
                }
                if let Some(id) = &selected {
                    let _ = self.editor.select(Some(id));
                }
                let channel_count = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .filter(|n| n.node_type == "channel")
                    .count();
                self.status = format!(
                    "Channels view: {channel_count} Channel node(s) write named channels; the Channels panel lists all five channels with previews"
                );
                self.canvas.request_fit();
            }
        }
        if let Some(state) = self.options.curve_state.clone() {
            self.apply_curve_automation(&state);
        }
        if let Some(state) = self.options.graph_state.clone() {
            self.apply_graph_automation(&state);
        }
        self.canvas.request_fit();
    }

    /// Canvas preview state for screenshots and smoke tests.
    fn apply_preview_automation(&mut self, ctx: &egui::Context, state: &str) {
        let s = state.to_ascii_lowercase();
        self.canvas_preview_state = Some(s.clone());
        match s.as_str() {
            "off" | "disabled" => {
                self.canvas_preview_mode = CanvasPreviewMode::Off;
                self.canvas_previews.set_mode(CanvasPreviewMode::Off, ctx);
                self.canvas_previews
                    .force_status(NodePreviewStatus::Disabled, ctx);
            }
            "loading" => self
                .canvas_previews
                .force_status(NodePreviewStatus::Loading, ctx),
            "error" => self.canvas_previews.force_status(
                NodePreviewStatus::Error("Preview evaluation failed".to_string()),
                ctx,
            ),
            "no-output" | "no_output" | "nooutput" => self
                .canvas_previews
                .force_status(NodePreviewStatus::NoOutput, ctx),
            _ => {}
        }
        self.status = format!(
            "Canvas previews: {} ({s})",
            self.canvas_preview_mode.label()
        );
    }

    /// Levels editor state for screenshots and smoke tests.
    fn apply_levels_automation(&mut self, state: &str) {
        let s = state.to_ascii_lowercase();
        let project = self.editor.project().clone();
        let pick = ["post_levels", "levels", "auto_levels"]
            .iter()
            .find_map(|ty| project.nodes.iter().find(|n| n.node_type == *ty))
            .or_else(|| {
                project
                    .nodes
                    .iter()
                    .find(|n| levels::levels_kind(&n.node_type).is_some())
            })
            .map(|n| n.id.clone());
        let Some(id) = pick else {
            return;
        };
        let _ = self.editor.select(Some(&id));
        self.show_curves_center = false;
        self.levels = LevelsState::default();
        let node_type = self
            .editor
            .project()
            .node(&id)
            .map(|n| n.node_type.clone())
            .unwrap_or_default();
        let kind = levels::levels_kind(&node_type);
        match s.as_str() {
            "edited" => {
                let _ = self.editor.mutate_project(|p| {
                    if let Some(n) = p.nodes.iter_mut().find(|n| n.id == id) {
                        match kind {
                            Some(LevelsKind::AutoLevels) => {
                                n.params
                                    .insert("low_percentile".to_string(), json!(12.0));
                                n.params
                                    .insert("high_percentile".to_string(), json!(86.0));
                            }
                            _ => {
                                n.params.insert("in_low".to_string(), json!(0.12));
                                n.params.insert("in_high".to_string(), json!(0.86));
                                n.params.insert("gamma".to_string(), json!(1.4));
                            }
                        }
                    }
                    Ok(())
                });
            }
            "unconnected" | "empty" => {
                if let Some(port) = levels::primary_input(&node_type) {
                    let _ = self.editor.disconnect(&id, &port);
                }
            }
            _ => {}
        }
        self.status = format!("Levels editor: {id} ({s})");
        self.canvas.request_fit();
    }

    fn level_val(params: &BTreeMap<String, Json>, name: &str, default: f32) -> f32 {
        params
            .get(name)
            .and_then(|v| v.as_f64())
            .map(|v| v as f32)
            .unwrap_or(default)
    }

    /// Recompute the selected levels node's incoming map histogram only when its
    /// upstream graph changes. Uses real pixels at 128 px.
    fn levels_refresh_input(&mut self, node_id: &str, node_type: &str) {
        let project = self.editor.project().clone();
        let key = levels::upstream_signature(&project, node_id, 128);
        if self.levels.input_key.as_deref() == Some(key.as_str()) {
            return;
        }
        self.levels.input_key = Some(key);
        self.levels.histogram = None;
        self.levels.image = None;
        self.levels.error = None;
        self.levels.drag = None;
        self.levels.drag_before = None;
        let Some(port) = levels::primary_input(node_type) else {
            return;
        };
        let Some(conn) = project.input_connection(node_id, &port).cloned() else {
            return;
        };
        match glaze_core::eval::evaluate(&project, Some(128)) {
            Ok(ev) => match ev
                .outputs
                .get(&(conn.from_node.clone(), conn.from_port.clone()))
            {
                Some(img) => {
                    self.levels.image = Some(img.clone());
                    match glaze_core::histogram_image(&conn.from_port, img, 96) {
                        Ok(h) => self.levels.histogram = Some(h),
                        Err(e) => self.levels.error = Some(e.to_string()),
                    }
                }
                None => {
                    self.levels.error = Some(format!(
                        "Input {}.{} produced no pixels",
                        conn.from_node, conn.from_port
                    ));
                }
            },
            Err(e) => self.levels.error = Some(e.one_line()),
        }
    }

    /// Levels editor: real input histogram, draggable black/white/gamma handles,
    /// numeric entry, Auto levels, Reset and one undo step per completed drag.
    fn levels_editor_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        node_type: &str,
        params: &BTreeMap<String, Json>,
    ) {
        let Some(kind) = levels::levels_kind(node_type) else {
            return;
        };
        self.levels_refresh_input(node_id, node_type);
        let p = primer::pal(ui);
        primer::subheading(ui, "Levels editor");
        ui.horizontal(|ui| {
            primer::badge(
                ui,
                match kind {
                    LevelsKind::Levels => "levels",
                    LevelsKind::AutoLevels => "auto levels",
                },
                p.fg_accent,
                p.bg_accent_muted,
            );
            primer::caption(ui, "Real pixel histogram at 128 px");
        });
        ui.add_space(4.0);
        if let Some(err) = self.levels.error.clone() {
            primer::notice(
                ui,
                primer::NoticeKind::Danger,
                &format!("Histogram unavailable: {err}"),
            );
            return;
        }
        let Some(hist) = self.levels.histogram.clone() else {
            primer::card(ui)
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    primer::muted(
                        ui,
                        "Connect an input map to see its real pixel histogram and edit levels.",
                    );
                    if let Some(port) = levels::primary_input(node_type) {
                        primer::caption(ui, &format!("No input connected on {node_id}.{port}."));
                    }
                });
            return;
        };
        let (lo, hi) = match kind {
            LevelsKind::Levels => (
                Self::level_val(params, "in_low", 0.0),
                Self::level_val(params, "in_high", 1.0),
            ),
            LevelsKind::AutoLevels => (
                Self::level_val(params, "low_percentile", 2.0) / 100.0,
                Self::level_val(params, "high_percentile", 98.0) / 100.0,
            ),
        };
        let gamma_max = if node_type == "post_levels" { 4.0 } else { 10.0 };
        let gamma = Self::level_val(params, "gamma", 1.0).clamp(0.1, gamma_max);
        let gamma_x = levels::gamma_handle_pos(lo, hi, gamma);
        let mut markers = vec![
            levels::HistMarker {
                pos: lo,
                color: p.fg_default,
                width: 2.0,
            },
            levels::HistMarker {
                pos: hi,
                color: p.fg_accent,
                width: 2.0,
            },
        ];
        if kind == LevelsKind::Levels {
            markers.push(levels::HistMarker {
                pos: gamma_x,
                color: p.fg_attention,
                width: 2.0,
            });
        }
        let width = ui.available_width().clamp(180.0, 300.0);
        let (rect, resp) = ui.allocate_exact_size(
            egui::vec2(width, 118.0),
            egui::Sense::click_and_drag(),
        );
        levels::paint_histogram(
            ui.painter(),
            rect,
            &p,
            &hist,
            Some((lo, hi)),
            &markers,
        );
        let inner_left = rect.left() + 3.0;
        let inner_w = (rect.width() - 6.0).max(1.0);
        let to_x = |v: f32| inner_left + v.clamp(0.0, 1.0) * inner_w;
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let primary_down = ui.input(|i| i.pointer.primary_down());
        if (resp.drag_started() || resp.clicked()) && self.levels.drag.is_none() {
            if let Some(pos) = pointer {
                let mut choices = vec![
                    (LevelsHandle::Black, (pos.x - to_x(lo)).abs()),
                    (LevelsHandle::White, (pos.x - to_x(hi)).abs()),
                ];
                if kind == LevelsKind::Levels {
                    choices.push((LevelsHandle::Gamma, (pos.x - to_x(gamma_x)).abs()));
                }
                choices.sort_by(|a, b| a.1.total_cmp(&b.1));
                if choices[0].1 <= 18.0 {
                    self.levels.drag = Some(choices[0].0);
                    self.levels.drag_before = Some(self.editor.project().clone());
                }
            }
        }
        if let (Some(handle), Some(pos)) = (self.levels.drag, pointer) {
            if primary_down {
                if self.levels.drag_before.is_none() {
                    self.levels.drag_before = Some(self.editor.project().clone());
                }
                let t = ((pos.x - inner_left) / inner_w).clamp(0.0, 1.0);
                let round3 = |v: f32| ((v * 1000.0).round() / 1000.0) as f64;
                match handle {
                    LevelsHandle::Black => {
                        let v = t.min((hi - 0.002).max(0.0));
                        match kind {
                            LevelsKind::Levels => {
                                let _ = self.editor.set_param_live(
                                    node_id,
                                    "in_low",
                                    json!(round3(v)),
                                );
                            }
                            LevelsKind::AutoLevels => {
                                let pct = ((v * 100.0) * 10.0).round() / 10.0;
                                let _ = self.editor.set_param_live(
                                    node_id,
                                    "low_percentile",
                                    json!(pct),
                                );
                            }
                        }
                    }
                    LevelsHandle::White => {
                        let v = t.max((lo + 0.002).min(1.0));
                        match kind {
                            LevelsKind::Levels => {
                                let _ = self.editor.set_param_live(
                                    node_id,
                                    "in_high",
                                    json!(round3(v)),
                                );
                            }
                            LevelsKind::AutoLevels => {
                                let pct = ((v * 100.0) * 10.0).round() / 10.0;
                                let _ = self.editor.set_param_live(
                                    node_id,
                                    "high_percentile",
                                    json!(pct),
                                );
                            }
                        }
                    }
                    LevelsHandle::Gamma => {
                        let g = levels::gamma_from_handle(t, lo, hi, 0.1, gamma_max);
                        let _ = self.editor.set_param_live(
                            node_id,
                            "gamma",
                            json!(round3(g)),
                        );
                    }
                    LevelsHandle::OutLow | LevelsHandle::OutHigh => {}
                }
            }
        }
        if self.levels.drag.is_some() && !primary_down {
            self.levels.drag = None;
            if let Some(before) = self.levels.drag_before.take() {
                self.editor.commit_snapshot(before);
                self.levels.message = Some("Levels changed (one undo step)".to_string());
            }
        }
        ui.horizontal(|ui| {
            let range = match kind {
                LevelsKind::Levels => {
                    format!("Black {lo:.3}  White {hi:.3}  Gamma {gamma:.2}")
                }
                LevelsKind::AutoLevels => {
                    format!("Low {:.1}%  High {:.1}%", lo * 100.0, hi * 100.0)
                }
            };
            primer::caption(ui, &range);
        });
        ui.add_space(4.0);
        let fields: Vec<(&str, &str, f32, f32, f32)> = match kind {
            LevelsKind::Levels => vec![
                ("Black", "in_low", 0.0, 1.0, 0.002),
                ("White", "in_high", 0.0, 1.0, 0.002),
                ("Gamma", "gamma", 0.1, gamma_max, 0.01),
            ],
            LevelsKind::AutoLevels => vec![
                ("Low %", "low_percentile", 0.0, 100.0, 0.25),
                ("High %", "high_percentile", 0.0, 100.0, 0.25),
            ],
        };
        ui.horizontal_wrapped(|ui| {
            for (label, name, min, max, speed) in fields {
                ui.label(RichText::new(label).small().color(p.fg_muted));
                let mut v = Self::level_val(params, name, min);
                let resp = ui.add(
                    egui::DragValue::new(&mut v)
                        .range(min..=max)
                        .speed(speed)
                        .max_decimals(3),
                );
                if resp.changed() {
                    let key = (node_id.to_string(), name.to_string());
                    if self.param_drag_before.is_none() {
                        self.param_drag_before = Some((key.clone(), self.editor.project().clone()));
                    }
                    let rounded = ((v as f64) * 1000.0).round() / 1000.0;
                    let _ = self
                        .editor
                        .set_param_live(node_id, name, json!(rounded));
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
        });
        ui.add_space(4.0);
        let mut action: Option<&str> = None;
        ui.horizontal(|ui| {
            if primer::small_button(ui, "Auto levels").clicked() {
                action = Some("auto");
            }
            if primer::small_button_icon(ui, "Reset", "sync-16").clicked() {
                action = Some("reset");
            }
        });
        if action == Some("auto") {
            let img = self.levels.image.clone();
            if let Some(img) = img {
                let (lo, hi) = glaze_core::auto_levels_points(&img, 0.5, 99.5);
                let round3 = |v: f32| ((v * 1000.0).round() / 1000.0) as f64;
                let _ = self.editor.mutate_project(|p| {
                    if let Some(n) = p.nodes.iter_mut().find(|n| n.id == node_id) {
                        match kind {
                            LevelsKind::Levels => {
                                n.params.insert("in_low".to_string(), json!(round3(lo)));
                                n.params
                                    .insert("in_high".to_string(), json!(round3(hi)));
                                n.params.insert("gamma".to_string(), json!(1.0));
                            }
                            LevelsKind::AutoLevels => {
                                n.params.insert(
                                    "low_percentile".to_string(),
                                    json!(0.5_f32),
                                );
                                n.params.insert(
                                    "high_percentile".to_string(),
                                    json!(99.5_f32),
                                );
                            }
                        }
                    }
                    Ok(())
                });
                self.levels.message = Some(format!(
                    "Auto levels from real pixels: black {lo:.3}, white {hi:.3}"
                ));
            }
        }
        if action == Some("reset") {
            let defaults = levels::node_param_defaults(node_type);
            let _ = self.editor.mutate_project(|p| {
                if let Some(n) = p.nodes.iter_mut().find(|n| n.id == node_id) {
                    for (k, v) in defaults {
                        n.params.insert(k, v);
                    }
                }
                Ok(())
            });
            self.levels.message = Some("Reset levels to defaults".to_string());
        }
        if let Some(msg) = &self.levels.message {
            primer::caption(ui, msg);
        }
        ui.add_space(4.0);
    }

    /// Histogram of the selected final preview map, cached per preview generation.
    fn preview_map_histogram(&mut self, map_key: &str) -> Option<glaze_core::MapHistogram> {
        let key = (self.preview.generation, map_key.to_string());
        if self.preview.hist_key.as_ref() == Some(&key) {
            return self.preview.hist.clone();
        }
        let hist = self
            .preview
            .final_maps
            .get(map_key)
            .and_then(|img| {
                glaze_core::histogram_image(
                    map_key,
                    img,
                    glaze_core::HISTOGRAM_DEFAULT_BINS,
                )
                .ok()
            });
        self.preview.hist = hist.clone();
        self.preview.hist_key = Some(key);
        hist
    }

    /// Set up a curve inspector state for screenshots and smoke tests.
    /// Layers panel stack-flatten state for screenshots and smoke tests.
    fn apply_layers_automation(&mut self, state: &str) {
        let s = state.to_ascii_lowercase();
        match s.as_str() {
            "after" => match self.editor.flatten_stack() {
                Ok(report) => {
                    self.preview_layers = None;
                    self.preview.key = None;
                    self.refresh_buffers();
                    self.canvas.request_fit();
                    let msg = format!(
                        "Flattened {} layer(s) ({} active) into plain nodes: {} -> {} nodes, {} -> {} connections ({} pruned). Undo restores the stack.",
                        report.layer_count,
                        report.active_layers,
                        report.nodes_before,
                        report.nodes_after,
                        report.connections_before,
                        report.connections_after,
                        report.nodes_pruned
                    );
                    self.flatten_notice = Some(msg.clone());
                    self.flatten_notice_error = false;
                    self.status = msg;
                }
                Err(e) => {
                    let msg = format!("Cannot flatten stack: {}", e.one_line());
                    self.flatten_notice = Some(msg.clone());
                    self.flatten_notice_error = true;
                    self.status = msg;
                }
            },
            "refused" => {
                // Flatten once so the stack is already merged, then request a second
                // flatten to show the clear refusal notice on a plain graph.
                let _ = self.editor.flatten_stack();
                match self.editor.flatten_stack() {
                    Ok(_) => {}
                    Err(e) => {
                        let msg = format!("Cannot flatten stack: {}", e.one_line());
                        self.flatten_notice = Some(msg.clone());
                        self.flatten_notice_error = true;
                        self.status = msg;
                        self.preview_layers = None;
                        self.preview.key = None;
                        self.refresh_buffers();
                        self.canvas.request_fit();
                    }
                }
            }
            _ => {}
        }
    }

    /// Nested group editing state for screenshots and smoke tests.
    fn apply_group_automation(&mut self, state: &str) {
        if state.to_ascii_lowercase() != "editing" {
            return;
        }
        if !self.editor.is_group_view() {
            let first = self
                .editor
                .project()
                .nodes
                .iter()
                .find(|n| n.node_type == GROUP_NODE_TYPE)
                .map(|n| n.id.clone());
            if let Some(id) = first {
                let _ = self.editor.open_group_node(&id);
            }
        }
        let Some(gid) = self.editor.group_view_stack().last().cloned() else {
            return;
        };
        let Some(def) = self
            .editor
            .project()
            .groups
            .iter()
            .find(|g| g.id == gid)
            .cloned()
        else {
            return;
        };
        let exposed: std::collections::BTreeSet<String> = def
            .inputs
            .iter()
            .map(|p| p.node.clone())
            .chain(def.outputs.iter().map(|p| p.node.clone()))
            .chain(def.params.iter().map(|p| p.node.clone()))
            .collect();
        let target = def
            .nodes
            .iter()
            .find(|n| !exposed.contains(&n.id))
            .or_else(|| def.nodes.iter().find(|n| n.node_type != GROUP_NODE_TYPE))
            .or_else(|| def.nodes.first())
            .cloned();
        let Some(node) = target else {
            return;
        };
        let pos = node.position.unwrap_or([280.0, 220.0]);
        if let Err(e) = self.editor.move_node(&node.id, pos[0] + 96.0, pos[1] + 54.0) {
            self.status = e.one_line();
            return;
        }
        let _ = self.editor.select(Some(&node.id));
        let instances = self
            .editor
            .project()
            .nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE && n.group.as_deref() == Some(gid.as_str()))
            .count();
        let msg = format!(
            "Edited group definition '{}': moved node '{}' inside the nested view. All {} instance(s) use this definition and update together; one undo step restores it.",
            def.name, node.id, instances
        );
        self.group_message = msg.clone();
        self.group_message_error = false;
        self.status = msg;
        self.canvas.request_fit();
    }

    fn apply_curve_automation(&mut self, state: &str) {
        let state = state.to_ascii_lowercase();
        if state.is_empty() {
            return;
        }
        let pick = self
            .editor
            .project()
            .nodes
            .iter()
            .find(|n| n.node_type == "curve_gradient")
            .or_else(|| {
                self.editor
                    .project()
                    .nodes
                    .iter()
                    .find(|n| !glaze_core::nodes::node_curve_params(&n.node_type).is_empty())
            })
            .map(|n| n.id.clone());
        let Some(id) = pick else {
            return;
        };
        let _ = self.editor.select(Some(&id));
        self.show_curves_center = false;
        self.curve_point_sel = None;
        self.curve_error = None;
        let node_type = self
            .editor
            .project()
            .node(&id)
            .map(|n| n.node_type.clone())
            .unwrap_or_default();
        let param = glaze_core::nodes::node_curve_params(&node_type)
            .first()
            .map(|(name, _)| *name)
            .unwrap_or("curve");
        self.curve_active_param = Some(param.to_string());
        let value = match state.as_str() {
            "edited" => Some("0,0;0.25,0.08;0.75,0.92;1,1"),
            "empty" => Some("0.5,0.5"),
            "invalid" => Some("0,0;bad;1,1"),
            "out-of-range" | "out_of_range" => Some("0,0;0.5,1.4;1,1"),
            _ => None,
        };
        if let Some(text) = value {
            let _ = self.editor.mutate_project(|p| {
                if let Some(n) = p.nodes.iter_mut().find(|n| n.id == id) {
                    n.params.insert(param.to_string(), json!(text));
                }
                Ok(())
            });
            self.param_text_buffers
                .remove(&format!("text:{id}:{param}"));
        } else {
            // Default: show the declared default curve, even if the project file has a custom one.
            if let Some(spec) = node_spec(&node_type) {
                if let Some(default) = spec.params.iter().find(|p| p.name == param).and_then(|p| {
                    match p.kind {
                        ParamKind::Text { default } => Some(default),
                        _ => None,
                    }
                }) {
                    let _ = self.editor.mutate_project(|p| {
                        if let Some(n) = p.nodes.iter_mut().find(|n| n.id == id) {
                            n.params.insert(param.to_string(), json!(default));
                        }
                        Ok(())
                    });
                }
            }
        }
        if state == "edited" {
            self.curve_point_sel = Some(1);
        }
        self.status = format!("Curve editor: {id}.{param} ({state})");
    }

    /// Set up a graph command dialog for screenshots and smoke tests.
    fn apply_graph_automation(&mut self, state: &str) {
        let state = state.to_ascii_lowercase();
        match state.as_str() {
            "tidy-confirm" => self.open_tidy_dialog(),
            "tidy-done" => match self.editor.tidy_graph() {
                Ok(report) => {
                    self.status = format!(
                        "Tidied graph: {} nodes in {} layers, {} moved",
                        report.nodes, report.layers, report.moved
                    );
                }
                Err(e) => self.status = e.one_line(),
            },
            "unused" => {
                // Add one orphan node so the scan always has a real result to name.
                if self.editor.project().node("orphan_preview").is_none() {
                    let node = Node::new("orphan_preview", "uniform")
                        .with_param("value", 0.5)
                        .with_position(40.0, 40.0);
                    let _ = self.editor.add_node(node);
                }
                self.open_unused_dialog();
            }
            "collapse-confirm" => {
                let selected: Vec<String> = self
                    .editor
                    .project()
                    .nodes
                    .iter()
                    .filter(|n| {
                        !glaze_core::graphops::is_output_node_type(&n.node_type)
                            && n.node_type != GROUP_NODE_TYPE
                    })
                    .take(3)
                    .map(|n| n.id.clone())
                    .collect();
                if !selected.is_empty() {
                    self.editor.select_many_for_group(&selected);
                    self.graph_dialog = Some(GraphDialog::Collapse {
                        selected,
                        name: "Collapsed branch".to_string(),
                        error: None,
                    });
                    self.status = "Collapse to group: review the selected nodes and group name".to_string();
                }
            }
            _ => {}
        }
    }

    fn open_tidy_dialog(&mut self) {
        let mut view = self.editor.view_project();
        match glaze_core::graphops::tidy_project(&mut view) {
            Ok(report) => {
                let nodes: Vec<String> = report.positions.keys().cloned().collect();
                self.graph_dialog = Some(GraphDialog::Tidy {
                    layers: report.layers,
                    moved: report.moved,
                    nodes,
                });
                self.status = "Tidy graph: confirm the node and layer counts before applying".to_string();
            }
            Err(e) => self.status = e.one_line(),
        }
    }

    fn open_unused_dialog(&mut self) {
        match self.editor.unused_graph_nodes() {
            Ok(report) => {
                let nodes: Vec<(String, String)> = report
                    .nodes
                    .iter()
                    .map(|n| (n.id.clone(), n.node_type.clone()))
                    .collect();
                self.status = format!("Find unused nodes: {} node(s) feed no output", nodes.len());
                self.graph_dialog = Some(GraphDialog::Unused { nodes });
            }
            Err(e) => self.status = e.one_line(),
        }
    }

    fn open_collapse_dialog(&mut self) {
        let selected = self.editor.effective_group_selection();
        self.graph_dialog = Some(GraphDialog::Collapse {
            selected,
            name: if self.group_name_buffer.trim().is_empty() {
                "Collapsed branch".to_string()
            } else {
                self.group_name_buffer.clone()
            },
            error: None,
        });
        self.status = "Collapse to group: review the selected nodes and group name".to_string();
    }

    /// Render the graph command confirmation/result window.
    fn graph_dialog_ui(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.graph_dialog.clone() else {
            return;
        };
        let p = primer::palette(ctx);
        let mut close = false;
        let mut confirm = false;
        let mut chosen_name = String::new();
        egui::Window::new(match &dialog {
            GraphDialog::Tidy { .. } => "Tidy graph",
            GraphDialog::Unused { .. } => "Find unused nodes",
            GraphDialog::Collapse { .. } => "Collapse to group",
        })
        .id(egui::Id::new("graph-command-dialog"))
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            ui.set_max_width(420.0);
            match &mut self.graph_dialog {
                Some(GraphDialog::Tidy { layers, moved, nodes }) => {
                    primer::notice(
                        ui,
                        primer::NoticeKind::Info,
                        &format!(
                            "Tidy graph repositions {} node(s) into {} dependency layer(s) with even spacing. {} node(s) move to a new position; no links or parameters change.",
                            nodes.len(),
                            layers,
                            moved
                        ),
                    );
                    ui.add_space(6.0);
                    primer::caption(
                        ui,
                        format!("Nodes: {}", nodes.join(", ")),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primer::primary_button(ui, "Tidy graph", Some("check-16")).clicked() {
                            confirm = true;
                        }
                        if primer::button(ui, "Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                Some(GraphDialog::Unused { nodes }) => {
                    if nodes.is_empty() {
                        primer::notice(
                            ui,
                            primer::NoticeKind::Success,
                            "No unused nodes. Every node feeds a material or channel output, so nothing changes.",
                        );
                    } else {
                        primer::notice(
                            ui,
                            primer::NoticeKind::Warning,
                            &format!(
                                "{} node(s) feed no material or channel output: {}. Use Collapse to group or remove them to tidy the graph.",
                                nodes.len(),
                                nodes
                                    .iter()
                                    .map(|(id, ty)| format!("{id} ({ty})"))
                                    .collect::<Vec<_>>()
                                    .join(", ")
                            ),
                        );
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if primer::primary_button(ui, "Close", Some("check-16")).clicked() {
                            close = true;
                        }
                    });
                }
                Some(GraphDialog::Collapse {
                    selected,
                    name,
                    error,
                }) => {
                    let ext_links = self
                        .editor
                        .view_project()
                        .connections
                        .iter()
                        .filter(|c| selected.contains(&c.from_node) != selected.contains(&c.to_node))
                        .count();
                    if selected.is_empty() {
                        primer::notice(
                            ui,
                            primer::NoticeKind::Warning,
                            "Select one or more nodes in the Groups panel or on the canvas before collapsing. Nothing changes without a selection.",
                        );
                    } else {
                        primer::notice(
                            ui,
                            primer::NoticeKind::Info,
                            &format!(
                                "Collapse {} node(s) into one group with {} external link(s) reconnected and its inputs exposed: {}.",
                                selected.len(),
                                ext_links,
                                selected.join(", ")
                            ),
                        );
                    }
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Group name").small().color(p.fg_muted));
                        chosen_name = name.clone();
                        let resp = primer::text_edit(ui, &mut chosen_name, "", 230.0);
                        if resp.changed() {
                            *name = chosen_name.clone();
                        }
                    });
                    if let Some(err) = error {
                        ui.add_space(4.0);
                        primer::notice(ui, primer::NoticeKind::Danger, err);
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let enabled = !selected.is_empty() && !name.trim().is_empty();
                        if primer::primary_button_enabled(ui, enabled, "Collapse to group", Some("stack-16")).clicked() {
                            confirm = true;
                            chosen_name = name.clone();
                        }
                        if primer::button(ui, "Cancel").clicked() {
                            close = true;
                        }
                    });
                }
                None => {}
            }
        });
        if confirm {
            match dialog {
                GraphDialog::Tidy { .. } => match self.editor.tidy_graph() {
                    Ok(report) => {
                        self.status = format!(
                            "Tidied graph: {} nodes in {} layers, {} moved (one undo step)",
                            report.nodes, report.layers, report.moved
                        );
                        self.graph_dialog = None;
                        self.canvas.request_fit();
                    }
                    Err(e) => {
                        self.status = e.one_line();
                        self.graph_dialog = None;
                    }
                },
                GraphDialog::Unused { .. } => {
                    self.graph_dialog = None;
                }
                GraphDialog::Collapse { selected, .. } => {
                    let name = chosen_name.trim().to_string();
                    match self.editor.collapse_nodes_to_group(&selected, &name) {
                        Ok(result) => {
                            self.status = format!(
                                "Collapsed {} node(s) into group '{}' ({}), instance '{}' (one undo step)",
                                selected.len(),
                                name,
                                result.group_id,
                                result.node_id
                            );
                            self.group_name_buffer = name;
                            self.graph_dialog = None;
                            self.canvas.request_fit();
                        }
                        Err(e) => {
                            if let Some(GraphDialog::Collapse { error, .. }) =
                                self.graph_dialog.as_mut()
                            {
                                *error = Some(e.one_line());
                            }
                        }
                    }
                }
            }
        } else if close {
            self.graph_dialog = None;
            self.canvas.request_fit();
        }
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
                self.show_profiler_panel = false;
                self.profiler = ProfilerPanelState::default();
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
                self.last_autosaved_project = None;
                self.last_autosave = None;
                self.recent = workspace::remember_recent(&self.state_dir, path, &name);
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
                workspace::clear_recovery(&self.state_dir);
                self.recovery = None;
                self.last_autosaved_project = None;
                self.last_autosave = None;
                let name = self.editor.project().name.clone();
                self.recent = workspace::remember_recent(&self.state_dir, path, &name);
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

    fn preview_project(&self) -> Project {
        let mut project = self.editor.project().clone();
        if let Some(k) = self.preview_layers {
            project.layers.truncate(k);
        }
        project
    }

    fn preview3d_project(&self) -> Project {
        let project = self.preview_project();
        if project.animation.is_some() {
            apply_animation(&project, self.preview3d.time)
        } else {
            project
        }
    }

    fn preview3d_key(&self) -> Preview3dKey {
        Preview3dKey {
            project: self.preview3d_project(),
            convention: self.preview_convention,
            mesh: self.preview3d.settings.mesh,
            environment: self.preview3d.settings.environment,
            yaw_tenths: (self.preview3d.settings.light_yaw * 10.0).round() as i32,
            pitch_tenths: (self.preview3d.settings.light_pitch * 10.0).round() as i32,
            disp_tenths: (self.preview3d.settings.displacement_strength * 100.0).round() as i32,
            mid_tenths: (self.preview3d.settings.displacement_midlevel * 100.0).round() as i32,
            density: self.preview3d.settings.mesh_density,
            time_tenths: (self.preview3d.time * 100.0).round() as i32,
            device: self.settings.eval_device,
        }
    }

    /// Seed a demonstrative two-track animation on the current project (first numeric
    /// parameters found) when the Timeline view is opened on a static project.
    fn seed_demo_animation(&mut self) {
        let project = self.editor.project().clone();
        let mut picked: Vec<(String, String, f32, f32, f32)> = Vec::new();
        for node in &project.nodes {
            let Some(spec) = node_spec(&node.node_type) else {
                continue;
            };
            for p in spec.params {
                if let ParamKind::Float { min, max, .. } = p.kind {
                    if picked.len() < 2 && node.node_type != "material" {
                        let value = node
                            .params
                            .get(p.name)
                            .and_then(|v| v.as_f64())
                            .map(|v| v as f32)
                            .unwrap_or((min + max) * 0.5);
                        picked.push((node.id.clone(), p.name.to_string(), value, min, max));
                    }
                }
            }
            if picked.len() >= 2 {
                break;
            }
        }
        if picked.is_empty() {
            self.timeline_message = "No numeric node parameters to animate".to_string();
            return;
        }
        let mut anim = Animation {
            duration: DEFAULT_DURATION,
            fps: DEFAULT_FPS,
            looped: true,
            tracks: Vec::new(),
        };
        for (i, (node, param, value, min, max)) in picked.iter().enumerate() {
            let span = (max - min) * 0.35;
            let other = if *value + span <= *max {
                value + span
            } else {
                (value - span).max(*min)
            };
            let keys: Vec<(f32, f32, &str)> = if i == 0 {
                vec![
                    (0.0, (value - span * 0.5).max(*min), "ease"),
                    (1.0, *value, "ease"),
                    (2.0, other, "ease"),
                    (4.0, (value - span * 0.5).max(*min), "ease"),
                ]
            } else {
                vec![
                    (0.0, *value, "linear"),
                    (2.0, other, "linear"),
                    (4.0, *value, "linear"),
                ]
            };
            for (t, v, interp) in keys {
                let _ = anim.set_key(node, param, t, json!((v * 1000.0).round() / 1000.0), interp);
            }
            self.timeline_add_open = true;
        }
        self.timeline_track_node = picked[0].0.clone();
        self.timeline_track_param = picked[0].1.clone();
        let _ = self.editor.mutate_project(|p| {
            p.animation = Some(anim);
            Ok(())
        });
        self.timeline_message = format!("Seeded {} animation track(s)", picked.len());
    }

    fn channel_label(name: &str) -> &'static str {
        match name {
            "basecolor" => "Base colour",
            "roughness" => "Roughness",
            "metallic" => "Metallic",
            "height" => "Height",
            "normal" => "Normal",
            _ => "Channel",
        }
    }

    /// Schedule the resolution ladder for the current project: one low-resolution
    /// preview and one background refine at the picked resolution. A newer edit
    /// cancels the running refine and drops stale results by job id.
    fn refresh_preview(&mut self, _ctx: &egui::Context) {
        let project = self.preview_project();
        let map_key = MAP_KEYS[self.preview_map].to_string();
        let device = self.settings.eval_device;
        let key = (
            project.clone(),
            map_key.clone(),
            self.preview_layers,
            self.preview_convention,
            device,
        );
        if self.preview.scheduled_key.as_ref() == Some(&key)
            && (self.preview.key.is_some() || self.preview.preview_running)
        {
            return;
        }
        self.preview.scheduled_key = Some(key);
        let full_size = (project.resolution as usize).clamp(64, 4096);
        let low_size = full_size.min(128).max(64);
        let project_key = format!(
            "{}|{}|{}|{:?}|{:?}",
            project.name,
            map_key,
            self.preview_layers
                .map(|k| k.to_string())
                .unwrap_or_else(|| "all".to_string()),
            self.preview_convention,
            device
        );
        self.preview.last_edit = Some(std::time::Instant::now());
        self.preview.refine_done = false;
        self.preview.refine_cancelled = false;
        self.preview.refine_error = None;
        self.preview.refine_progress = None;
        self.preview.preview_ms = 0.0;
        self.preview.refine_ms = 0.0;
        self.preview.refine_elapsed_ms = 0.0;
        self.preview.refine_res = full_size;
        self.preview.refined_tiled = None;
        if !self.options.automated() {
            self.show_live_window = true;
        }
        if let Some(worker) = &mut self.preview.preview_worker {
            worker.cancel_all();
            let id = worker.submit(LiveJob {
                id: 0,
                stage: LiveStage::Preview,
                project: project.clone(),
                size: low_size,
                project_key: project_key.clone(),
                convention: self.preview_convention,
                device,
            });
            self.preview.preview_job_id = id;
            self.preview.preview_running = true;
            self.preview.preview_progress = None;
        }
        if let Some(worker) = &mut self.preview.refine_worker {
            worker.cancel_all();
            let id = worker.submit(LiveJob {
                id: 0,
                stage: LiveStage::Refine,
                project,
                size: full_size,
                project_key,
                convention: self.preview_convention,
                device,
            });
            self.preview.refine_job_id = id;
            self.preview.refine_running = true;
        }
        self.status = format!(
            "Live: {low_size} px preview and {full_size} px refine on background workers"
        );
    }

    /// Poll both live workers. Results whose job id is no longer the latest are
    /// dropped, so a newer edit always wins.
    fn poll_live(&mut self, ctx: &egui::Context) {
        let mut preview_msgs = Vec::new();
        let mut refine_msgs = Vec::new();
        if let Some(rx) = &self.preview.preview_rx {
            while let Ok(msg) = rx.try_recv() {
                preview_msgs.push(msg);
            }
        }
        if let Some(rx) = &self.preview.refine_rx {
            while let Ok(msg) = rx.try_recv() {
                refine_msgs.push(msg);
            }
        }
        for msg in preview_msgs {
            match msg {
                LiveMsg::Progress(p) => {
                    if p.id == self.preview.preview_job_id {
                        self.preview.preview_progress = Some(p);
                    }
                }
                LiveMsg::Done(done) => {
                    if done.id != self.preview.preview_job_id {
                        continue;
                    }
                    self.preview.preview_running = false;
                    self.preview.preview_progress = None;
                    if done.cancelled {
                        continue;
                    }
                    self.apply_live_preview_done(ctx, *done);
                }
            }
        }
        for msg in refine_msgs {
            match msg {
                LiveMsg::Progress(p) => {
                    if p.id == self.preview.refine_job_id {
                        self.preview.refine_elapsed_ms = p.elapsed_ms;
                        self.preview.refine_progress = Some(p);
                        self.preview.refine_running = true;
                    }
                }
                LiveMsg::Done(done) => {
                    if done.id != self.preview.refine_job_id {
                        continue;
                    }
                    self.preview.refine_running = false;
                    self.preview.refine_progress = None;
                    if done.cancelled {
                        self.preview.refine_cancelled = true;
                        continue;
                    }
                    self.preview.refine_elapsed_ms = done.elapsed_ms;
                    match &done.outcome {
                        Ok(img) => {
                            if let Some((_, base)) =
                                img.maps.iter().find(|(key, _)| key == "basecolor")
                            {
                                let tiled = base.tiled(2);
                                let texture = Self::preview_texture_from_image(
                                    ctx,
                                    "glaze-refined-preview",
                                    &tiled,
                                );
                                self.preview.refined_tiled = Some(texture.clone());
                                self.preview.tiled = Some(texture);
                            }
                            self.preview.refine_done = true;
                            self.preview.refine_ms = done.elapsed_ms;
                            self.preview.refine_res = done.size;
                            self.preview.refine_cache_hits = done.cache_hits;
                            self.preview.refine_cache_misses = done.cache_misses;
                            self.preview.refine_cache_hit_ms = done.cache_hit_ms;
                            self.preview.refine_cache_store_ms = done.cache_store_ms;
                            self.preview.refine_threads = done.threads_used;
                            self.preview.eval_res = done.size;
                            self.preview.backend = Some(format!(
                                "{} · refined at {} px on the background worker",
                                img.backend, done.size
                            ));
                            self.preview.stats = EvalStats {
                                evaluated: done.cache_misses,
                                cached: done.cache_hits,
                                total: done.cache_hits + done.cache_misses,
                                cache_hits: done.cache_hits,
                                cache_misses: done.cache_misses,
                                cache_hit_ms: done.cache_hit_ms,
                                cache_store_ms: done.cache_store_ms,
                            };
                            self.status = format!(
                                "Refined {} px in {} ms on the background worker ({} cache hit / {} miss)",
                                done.size, done.elapsed_ms, done.cache_hits, done.cache_misses
                            );
                        }
                        Err(e) => {
                            self.preview.refine_error = Some(e.clone());
                            self.status = format!("Refine failed: {e}");
                        }
                    }
                }
            }
        }
    }

    fn apply_live_preview_done(&mut self, ctx: &egui::Context, done: LiveDone) {
        let size = done.size;
        match done.outcome {
            Ok(LiveImage {
                maps,
                channels,
                lit,
                lit_info,
                lit_software,
                lit_error,
                backend,
                eval_ms: _,
            }) => {
                let seam_threshold = if self
                    .options
                    .seam_state
                    .as_deref()
                    .map(|s| s.starts_with("fail"))
                    .unwrap_or(false)
                {
                    0.0001
                } else {
                    glaze_core::SEAM_DIFF_THRESHOLD
                };
                let seam_images: Vec<(&str, &Image)> =
                    maps.iter().map(|(k, v)| (k.as_str(), v)).collect();
                self.preview.seam = Some(glaze_core::seam_check_images(
                    &self.editor.project().name,
                    size,
                    &seam_images,
                    seam_threshold,
                ));
                self.preview.final_maps = maps.iter().cloned().collect();
                self.preview.generation += 1;
                let map_key = MAP_KEYS[self.preview_map];
                let pick = |name: &str| -> Image {
                    maps.iter()
                        .find(|(key, _)| key == name)
                        .map(|(_, img)| img.clone())
                        .or_else(|| maps.first().map(|(_, img)| img.clone()))
                        .unwrap_or_else(|| Image::new_rgba(1, 1, [0.0, 0.0, 0.0, 1.0]))
                };
                let main = pick(map_key);
                let tiled = main.tiled(2);
                self.preview.tiled = Some(Self::preview_texture_from_image(
                    ctx,
                    "glaze-tiled-preview",
                    &tiled,
                ));
                let mut channel_thumbs = Vec::new();
                for info in &channels {
                    let channel_img = pick(&info.name);
                    let tex = Self::preview_texture_from_image(
                        ctx,
                        &format!("glaze-channel-{}", info.name),
                        &channel_img,
                    );
                    channel_thumbs.push(ChannelPreview {
                        name: info.name.clone(),
                        label: Self::channel_label(&info.name),
                        texture: tex,
                        source: info.source.clone(),
                        explicit: info.explicit,
                    });
                }
                self.preview.channels = channel_thumbs;
                let mut export_maps = Vec::new();
                for (key, label) in [
                    ("basecolor", "Base colour"),
                    ("height", "Height"),
                    ("normal", "Normal"),
                    ("roughness", "Roughness"),
                    ("metallic", "Metallic"),
                    ("ao", "Ambient occlusion"),
                    ("orm", "ORM"),
                ] {
                    let map_img = pick(key);
                    let tex = Self::preview_texture_from_image(
                        ctx,
                        &format!("glaze-export-map-{key}"),
                        &map_img,
                    );
                    let static_key = MAP_KEYS
                        .iter()
                        .find(|k| **k == key)
                        .copied()
                        .unwrap_or("basecolor");
                    export_maps.push(MapPreview {
                        key: static_key,
                        label,
                        texture: tex,
                    });
                }
                self.preview.export_maps = export_maps;
                match lit {
                    Some(image) => {
                        self.preview.lit = Some(Self::preview_texture_from_image(
                            ctx,
                            "glaze-lit-preview",
                            &image,
                        ));
                        self.preview.info = lit_info;
                        self.preview.software = lit_software;
                        self.preview.lit_error = lit_error;
                    }
                    None => {
                        self.preview.lit = None;
                        self.preview.info = None;
                        self.preview.lit_error = lit_error;
                    }
                }
                self.preview.eval_error = None;
                self.preview.eval_res = size;
                self.preview.backend = Some(format!("{backend} · background worker"));
                self.preview.stats = EvalStats {
                    evaluated: done.cache_misses,
                    cached: done.cache_hits,
                    total: done.cache_hits + done.cache_misses,
                    cache_hits: done.cache_hits,
                    cache_misses: done.cache_misses,
                    cache_hit_ms: done.cache_hit_ms,
                    cache_store_ms: done.cache_store_ms,
                };
                self.preview.preview_ms = done.elapsed_ms;
                self.preview.key = self.preview.scheduled_key.clone();
            }
            Err(e) => {
                self.preview.eval_error =
                    Some(Problem::from_error(glaze_core::error::GlazeError::evaluation(e)));
                self.preview.lit = None;
                self.preview.tiled = None;
                self.preview.info = None;
                self.preview.channels.clear();
                self.preview.export_maps.clear();
                self.preview.eval_res = size;
                self.preview.key = self.preview.scheduled_key.clone();
            }
        }
    }

    fn refresh_cache_panel(&mut self) {
        self.cache_panel.loading = true;
        match glaze_core::eval_cache::incremental_cache_info() {
            Ok(info) => {
                let selected = self
                    .cache_panel
                    .selected
                    .clone()
                    .filter(|id| info.namespaces.iter().any(|n| &n.id == id))
                    .or_else(|| {
                        let current = self.editor.project().name.clone();
                        info.namespaces
                            .iter()
                            .find(|n| n.project == current)
                            .map(|n| n.id.clone())
                    })
                    .or_else(|| info.namespaces.first().map(|n| n.id.clone()));
                self.cache_panel.selected = selected;
                self.cache_panel.info = Some(info);
                self.cache_panel.error = None;
            }
            Err(e) => {
                self.cache_panel.error = Some(e.one_line());
                self.cache_panel.info = None;
            }
        }
        self.cache_panel.loading = false;
        self.cache_panel.refreshed = true;
    }

    /// Start a background profiling run on a copy of the current project.
    fn start_profile_run(&mut self) {
        if self.profiler.state == ProfilerUiState::Working {
            return;
        }
        let project = self.editor.project().clone();
        let size = self.profiler.size;
        let top = self.profiler.top;
        let threads = glaze_core::eval::default_eval_threads();
        let (tx, rx) = mpsc::channel();
        self.profiler.rx = Some(rx);
        self.profiler.state = ProfilerUiState::Working;
        self.profiler.error = None;
        self.profiler.started = Some(std::time::Instant::now());
        self.profiler.selected = None;
        self.status = format!(
            "Profiling {} at {} px on {} thread(s)...",
            project.name, size, threads
        );
        std::thread::spawn(move || {
            let result = glaze_core::profile::profile_project_with_evaluation_and_threads(
                &project,
                Some(size),
                top,
                threads,
            )
            .map(|(_, report)| report)
            .map_err(|e| e.one_line());
            let _ = tx.send(result);
        });
    }

    /// Collect the background profiler result when it arrives.
    fn poll_profiler(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.profiler.rx else {
            return;
        };
        match rx.try_recv() {
            Ok(Ok(report)) => {
                let total = report.total_nodes;
                self.profiler.report = Some(report);
                self.profiler.state = ProfilerUiState::Done;
                self.profiler.error = None;
                self.profiler.rx = None;
                self.profiler.started = None;
                self.profiler.selected = None;
                self.status = format!(
                    "Profile finished: {} node(s); click a column header or press 1-7 to sort",
                    total
                );
                ctx.request_repaint();
            }
            Ok(Err(message)) => {
                self.profiler.report = None;
                self.profiler.state = ProfilerUiState::Error;
                self.profiler.error = Some(message.clone());
                self.profiler.rx = None;
                self.profiler.started = None;
                self.status = format!("Profile failed: {message}");
                ctx.request_repaint();
            }
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
            }
            Err(TryRecvError::Disconnected) => {
                self.profiler.report = None;
                self.profiler.state = ProfilerUiState::Error;
                self.profiler.error = Some("Profiler worker stopped before returning a report".to_string());
                self.profiler.rx = None;
                self.profiler.started = None;
                ctx.request_repaint();
            }
        }
    }

    /// Set a profiler state for screenshots and smoke tests.
    fn apply_profile_automation(&mut self, state: &str) {
        self.show_profiler_panel = true;
        self.profiler.rx = None;
        self.profiler.error = None;
        self.profiler.report = None;
        self.profiler.selected = None;
        self.profiler.size = 128;
        self.profiler.top = 8;
        match state.trim().to_ascii_lowercase().as_str() {
            "empty" => {
                self.profiler.state = ProfilerUiState::Empty;
                self.status = "Node profiler: no profile yet; press Run profile".to_string();
            }
            "working" => {
                self.profiler.state = ProfilerUiState::Working;
                self.profiler.started = Some(std::time::Instant::now());
                self.status = format!(
                    "Profiling {} at 128 px...",
                    self.editor.project().name
                );
            }
            "error" => {
                self.profiler.state = ProfilerUiState::Error;
                let result = glaze_core::profile::profile_project_with_evaluation_and_threads(
                    self.editor.project(),
                    Some(8192),
                    self.profiler.top,
                    4,
                );
                let message = match result {
                    Ok(_) => "Profile failed: resolution 8192 is outside the allowed range 64..=4096"
                        .to_string(),
                    Err(e) => e.one_line(),
                };
                self.status = format!("Profile failed: {message}");
                self.profiler.error = Some(message);
            }
            "done" | "sorted" => {
                let sorted = state.trim().eq_ignore_ascii_case("sorted");
                self.profiler.size = 256;
                let result = glaze_core::profile::profile_project_with_evaluation_and_threads(
                    self.editor.project(),
                    Some(self.profiler.size),
                    self.profiler.top,
                    4,
                );
                match result {
                    Ok((_, report)) => {
                        self.profiler.report = Some(report);
                        self.profiler.state = ProfilerUiState::Done;
                        if sorted {
                            self.profiler.sort = ProfileSortColumn::Node;
                            self.profiler.sort_ascending = true;
                        } else {
                            self.profiler.sort = ProfileSortColumn::Time;
                            self.profiler.sort_ascending = false;
                            self.profiler.selected = None;
                        }
                        self.status = format!(
                            "Profile finished: {} node(s); click a column header or press 1-7 to sort",
                            self.profiler.report.as_ref().map(|r| r.total_nodes).unwrap_or(0)
                        );
                    }
                    Err(e) => {
                        self.profiler.state = ProfilerUiState::Error;
                        self.profiler.error = Some(e.one_line());
                    }
                }
            }
            _ => {
                self.profiler.state = ProfilerUiState::Empty;
            }
        }
    }

    fn profiler_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let mut request_run = false;
        let mut request_close = false;
        let mut chosen_sort: Option<ProfileSortColumn> = None;
        let mut select_delta: i32 = 0;

        // Keyboard operation: R runs, 1-7 sort, Up/Down selects a row, Esc closes.
        ui.input(|i| {
            if i.key_pressed(egui::Key::Escape) {
                request_close = true;
            }
            if i.key_pressed(egui::Key::R) {
                request_run = true;
            }
            let sort_keys = [
                (egui::Key::Num1, ProfileSortColumn::Order),
                (egui::Key::Num2, ProfileSortColumn::Node),
                (egui::Key::Num3, ProfileSortColumn::Type),
                (egui::Key::Num4, ProfileSortColumn::Wave),
                (egui::Key::Num5, ProfileSortColumn::Time),
                (egui::Key::Num6, ProfileSortColumn::Share),
                (egui::Key::Num7, ProfileSortColumn::State),
            ];
            for (key, col) in sort_keys {
                if i.key_pressed(key) {
                    chosen_sort = Some(col);
                }
            }
            if i.key_pressed(egui::Key::ArrowDown) {
                select_delta = 1;
            }
            if i.key_pressed(egui::Key::ArrowUp) {
                select_delta = -1;
            }
        });

        ui.set_width(ui.available_width().clamp(720.0, 960.0));
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_accent);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Node profiler")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "v3.9.0", p.fg_accent, p.bg_accent_muted);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::icon_button(ui, "x-16", "Close node profiler").clicked() {
                    request_close = true;
                }
            });
        });
        primer::caption(
            ui,
            "Real CPU evaluator timings per node. Profiling never changes rendered map bytes; every run hashes the rendered maps.",
        );
        ui.add_space(4.0);

        // Controls: resolution, run, and keyboard hint.
        let working = self.profiler.state == ProfilerUiState::Working;
        ui.horizontal(|ui| {
            primer::caption(ui, "Resolution");
            egui::ComboBox::from_id_salt("profiler-size")
                .selected_text(format!("{} px", self.profiler.size))
                .width(78.0)
                .show_ui(ui, |ui| {
                    for size in [64usize, 128, 256, 512] {
                        ui.selectable_value(&mut self.profiler.size, size, format!("{size} px"));
                    }
                });
            if primer::primary_button_enabled(ui, !working, "Run profile", Some("play-16"))
                .on_hover_text("Time every node with the real CPU evaluator")
                .clicked()
            {
                request_run = true;
            }
            if working {
                let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                primer::paint_icon(ui.painter(), rect, "sync-16", p.fg_accent);
                primer::badge(ui, "Profiling", p.fg_accent, p.bg_accent_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::caption(ui, "Keyboard: R run · 1-7 sort · Up/Down select · Esc close");
            });
        });
        ui.add_space(6.0);

        match self.profiler.state {
            ProfilerUiState::Empty => {
                primer::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_muted);
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("No profile yet")
                                .font(primer::semibold_font(primer::TEXT_MD))
                                .color(p.fg_default),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                RichText::new(format!(
                                    "Run the profiler on \"{}\" to measure every node with the real CPU evaluator. The table shows wall time, cache hits vs evaluated nodes, share bars and hotspot suggestions built from measured times only.",
                                    self.editor.project().name
                                ))
                                .font(primer::medium_font(primer::TEXT_SM))
                                .color(p.fg_muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);
                        if primer::primary_button_enabled(ui, !working, "Run profile", Some("play-16")).clicked() {
                            request_run = true;
                        }
                        primer::caption(ui, "Profiling renders the maps in memory and does not edit or save the project.");
                        ui.add_space(22.0);
                    });
                });
            }
            ProfilerUiState::Working => {
                let project = self.editor.project().name.clone();
                primer::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    primer::notice(
                        ui,
                        primer::NoticeKind::Info,
                        &format!(
                            "Profiling \"{}\" at {} px on {} thread(s)...",
                            project,
                            self.profiler.size,
                            glaze_core::eval::default_eval_threads()
                        ),
                    );
                    ui.add_space(8.0);
                    let pulse = ((ui.input(|i| i.time) * 2.2).sin() * 0.5 + 0.5) as f32;
                    primer::progress_bar(ui, 0.25 + 0.55 * pulse, ui.available_width().min(560.0));
                    ui.add_space(8.0);
                    primer::caption(
                        ui,
                        "The evaluator is running in deterministic wave order with timing enabled. Nodes finish in waves; the table appears when the last node returns.",
                    );
                    primer::caption(
                        ui,
                        "The UI stays responsive. Rendered map bytes are unchanged by profiling.",
                    );
                    ui.add_space(4.0);
                });
            }
            ProfilerUiState::Error => {
                let err = self
                    .profiler
                    .error
                    .clone()
                    .unwrap_or_else(|| "Unknown profiler error".to_string());
                primer::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    primer::notice(ui, primer::NoticeKind::Danger, &format!("Profile failed: {err}"));
                    ui.add_space(8.0);
                    primer::caption(
                        ui,
                        "No timings were kept. Check the project graph and the resolution (64 to 512 px here), then run the profile again.",
                    );
                    ui.add_space(8.0);
                    if primer::primary_button_enabled(ui, !working, "Try again", Some("sync-16")).clicked() {
                        request_run = true;
                    }
                });
            }
            ProfilerUiState::Done => {
                let Some(report) = self.profiler.report.clone() else {
                    primer::notice(ui, primer::NoticeKind::Info, "No profile report is available. Run the profile again.");
                    if request_run {
                        self.start_profile_run();
                    }
                    if request_close {
                        self.show_profiler_panel = false;
                    }
                    return;
                };
                // Apply sort requests before building rows.
                if let Some(col) = chosen_sort {
                    if self.profiler.sort == col {
                        self.profiler.sort_ascending = !self.profiler.sort_ascending;
                    } else {
                        self.profiler.sort = col;
                        self.profiler.sort_ascending = !col.default_descending();
                    }
                }
                let mut rows = report.nodes.clone();
                let col = self.profiler.sort;
                rows.sort_by(|a, b| {
                    let ord = match col {
                        ProfileSortColumn::Order => a.order.cmp(&b.order),
                        ProfileSortColumn::Node => a.node_id.cmp(&b.node_id),
                        ProfileSortColumn::Type => a
                            .node_type
                            .cmp(&b.node_type)
                            .then_with(|| a.node_id.cmp(&b.node_id)),
                        ProfileSortColumn::Wave => a
                            .wave
                            .cmp(&b.wave)
                            .then_with(|| a.order.cmp(&b.order)),
                        ProfileSortColumn::Time => a
                            .time_ms
                            .partial_cmp(&b.time_ms)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| a.order.cmp(&b.order)),
                        ProfileSortColumn::Share => a
                            .share_percent
                            .partial_cmp(&b.share_percent)
                            .unwrap_or(std::cmp::Ordering::Equal)
                            .then_with(|| a.order.cmp(&b.order)),
                        ProfileSortColumn::State => a
                            .cached
                            .cmp(&b.cached)
                            .then_with(|| a.order.cmp(&b.order)),
                    };
                    if self.profiler.sort_ascending {
                        ord
                    } else {
                        ord.reverse()
                    }
                });
                if select_delta != 0 && !rows.is_empty() {
                    let current = self
                        .profiler
                        .selected
                        .as_ref()
                        .and_then(|id| rows.iter().position(|r| &r.node_id == id));
                    let next = match (current, select_delta) {
                        (Some(i), d) => (i as i32 + d).clamp(0, rows.len() as i32 - 1) as usize,
                        (None, d) if d > 0 => 0,
                        (None, _) => rows.len() - 1,
                    };
                    self.profiler.selected = Some(rows[next].node_id.clone());
                }

                // Summary metric cards.
                ui.columns(5, |cols| {
                    let metrics: [(&str, String, String, egui::Color32); 5] = [
                        (
                            "Graph total",
                            format!("{:.1} ms", report.graph_total_ms),
                            "whole evaluation".to_string(),
                            p.fg_default,
                        ),
                        (
                            "Parallel share",
                            format!("{:.1}%", report.parallel_share_percent),
                            format!("{} wave(s), max {}", report.parallel_waves, report.max_parallelism),
                            p.fg_accent,
                        ),
                        (
                            "Node total",
                            format!("{:.1} ms", report.node_total_ms),
                            "sum of evaluated nodes".to_string(),
                            p.fg_default,
                        ),
                        (
                            "Evaluated",
                            format!("{}", report.evaluated_nodes),
                            format!("of {} nodes", report.total_nodes),
                            p.fg_success,
                        ),
                        (
                            "Cache hits",
                            format!("{}", report.cache_hits),
                            format!("{:.1} ms loading", report.cache_hit_ms),
                            p.fg_muted,
                        ),
                    ];
                    for (i, (label, value, sub, color)) in metrics.iter().enumerate() {
                        let ui = &mut cols[i];
                        egui::Frame::none()
                            .fill(p.bg_muted)
                            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                            .rounding(egui::Rounding::same(6.0))
                            .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                primer::caption(ui, *label);
                                ui.label(
                                    RichText::new(value)
                                        .font(primer::semibold_font(primer::TEXT_MD))
                                        .color(*color),
                                );
                                primer::caption(ui, sub.clone());
                            });
                    }
                });
                ui.add_space(4.0);
                let map_names: Vec<&str> = report.map_hashes.iter().map(|m| m.map.as_str()).collect();
                ui.horizontal_wrapped(|ui| {
                    primer::badge(
                        ui,
                        &format!("{} map hash(es) pinned", report.map_hashes.len()),
                        p.fg_success,
                        p.bg_success_muted,
                    );
                    primer::caption(
                        ui,
                        format!(
                            "{} · {} px · {} thread(s) · {}",
                            report.project,
                            report.resolution,
                            report.threads,
                            map_names.join(", ")
                        ),
                    );
                });
                ui.add_space(6.0);

                // Hotspots card.
                primer::card_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "crosshairs-16", p.fg_attention);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new("Hotspots")
                                .font(primer::semibold_font(primer::TEXT_SM))
                                .color(p.fg_default),
                        );
                        primer::badge(
                            ui,
                            &format!("top {}", report.hotspots.len()),
                            p.fg_attention,
                            p.bg_attention_muted,
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            primer::caption(ui, "Share of summed evaluated node time");
                        });
                    });
                    if report.hotspots.is_empty() {
                        primer::caption(ui, "All nodes came from cache; there is no measured node time to rank.");
                    }
                    for hotspot in report.hotspots.iter().take(2) {
                        let is_sel = self.profiler.selected.as_deref() == Some(hotspot.node_id.as_str());
                        let (rect, resp) = ui.allocate_exact_size(
                            egui::vec2(ui.available_width(), 22.0),
                            egui::Sense::click(),
                        );
                        let bg = if is_sel { p.bg_accent_muted } else { egui::Color32::TRANSPARENT };
                        ui.painter().rect_filled(rect, egui::Rounding::same(4.0), bg);
                        let mut row = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(rect.shrink2(egui::vec2(4.0, 0.0)))
                                .layout(egui::Layout::left_to_right(egui::Align::Center)),
                        );
                        row.horizontal(|ui| {
                            primer::badge(
                                ui,
                                &format!("#{}", hotspot.rank),
                                p.fg_attention,
                                p.bg_attention_muted,
                            );
                            primer::mono(ui, &hotspot.node_id, p.fg_default);
                            primer::badge(ui, &hotspot.node_type, p.fg_muted, p.bg_neutral_muted);
                            ui.label(
                                RichText::new(format!(
                                    "{:.2} ms · {:.1}%",
                                    hotspot.time_ms, hotspot.share_percent
                                ))
                                .font(primer::medium_font(primer::TEXT_XS))
                                .color(p.fg_attention),
                            );
                        });
                        if resp.clicked() {
                            self.profiler.selected = Some(hotspot.node_id.clone());
                        }
                        ui.horizontal_wrapped(|ui| {
                            ui.add_space(20.0);
                            primer::caption(ui, &hotspot.suggestion);
                        });
                    }
                    if report.hotspots.len() > 2 {
                        primer::caption(
                            ui,
                            format!(
                                "Showing the top 2 of {} hotspots. Suggestions use measured times and direct connections only; the full list is in the CLI and MCP report.",
                                report.hotspots.len()
                            ),
                        );
                    }
                });
                ui.add_space(6.0);

                // Table title and counters.
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("Per-node timings")
                            .font(primer::semibold_font(primer::TEXT_SM))
                            .color(p.fg_default),
                    );
                    primer::badge(ui, &format!("{} nodes", rows.len()), p.fg_default, p.bg_neutral_muted);
                    primer::badge(ui, &format!("{} evaluated", report.evaluated_nodes), p.fg_success, p.bg_success_muted);
                    primer::badge(ui, &format!("{} cached", report.cached_nodes), p.fg_muted, p.bg_neutral_muted);
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        primer::caption(ui, "Click a column header or press 1-7 to sort");
                    });
                });
                ui.add_space(2.0);

                const W_ORDER: f32 = 32.0;
                const W_NODE: f32 = 178.0;
                const W_TYPE: f32 = 132.0;
                const W_WAVE: f32 = 56.0;
                const W_TIME: f32 = 76.0;
                const W_SHARE: f32 = 212.0;
                const W_STATE: f32 = 82.0;
                let columns = [
                    ProfileSortColumn::Order,
                    ProfileSortColumn::Node,
                    ProfileSortColumn::Type,
                    ProfileSortColumn::Wave,
                    ProfileSortColumn::Time,
                    ProfileSortColumn::Share,
                    ProfileSortColumn::State,
                ];
                let widths = [W_ORDER, W_NODE, W_TYPE, W_WAVE, W_TIME, W_SHARE, W_STATE];
                // Header row.
                let (head_rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), 26.0),
                    egui::Sense::hover(),
                );
                ui.painter().rect_filled(head_rect, egui::Rounding::same(4.0), p.bg_muted);
                let mut header = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(head_rect.shrink2(egui::vec2(6.0, 0.0)))
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                header.spacing_mut().item_spacing.x = 4.0;
                let mut header_sort: Option<ProfileSortColumn> = None;
                header.horizontal(|ui| {
                    for (col, width) in columns.iter().zip(widths.iter()) {
                        let active = self.profiler.sort == *col;
                        if profile_sort_header(
                            ui,
                            &p,
                            col.label(),
                            *width,
                            active,
                            self.profiler.sort_ascending,
                        ) {
                            header_sort = Some(*col);
                        }
                    }
                });
                if let Some(col2) = header_sort {
                    if self.profiler.sort == col2 {
                        self.profiler.sort_ascending = !self.profiler.sort_ascending;
                    } else {
                        self.profiler.sort = col2;
                        self.profiler.sort_ascending = !col2.default_descending();
                    }
                    ui.ctx().request_repaint();
                }
                ui.add_space(2.0);

                let hot_ids: BTreeSet<&str> = report.hotspots.iter().map(|h| h.node_id.as_str()).collect();
                let table_height = 150.0;
                egui::ScrollArea::vertical()
                    .id_salt("profiler-table")
                    .max_height(table_height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for (row_index, node) in rows.iter().enumerate() {
                            let hot = hot_ids.contains(node.node_id.as_str());
                            let selected = self.profiler.selected.as_deref() == Some(node.node_id.as_str());
                            let (rect, resp) = ui.allocate_exact_size(
                                egui::vec2(ui.available_width(), 27.0),
                                egui::Sense::click(),
                            );
                            if ui.is_rect_visible(rect) {
                                let bg = if selected {
                                    p.bg_accent_muted
                                } else if hot {
                                    p.bg_attention_muted
                                } else if row_index % 2 == 1 {
                                    p.bg_muted
                                } else {
                                    egui::Color32::TRANSPARENT
                                };
                                ui.painter().rect_filled(rect, egui::Rounding::same(4.0), bg);
                                if hot || selected {
                                    let strip = egui::Rect::from_min_size(
                                        rect.min,
                                        egui::vec2(3.0, rect.height()),
                                    );
                                    ui.painter().rect_filled(
                                        strip,
                                        egui::Rounding::same(2.0),
                                        if selected { p.fg_accent } else { p.fg_attention },
                                    );
                                }
                            }
                            let mut row_ui = ui.new_child(
                                egui::UiBuilder::new()
                                    .max_rect(rect.shrink2(egui::vec2(6.0, 0.0)))
                                    .layout(egui::Layout::left_to_right(egui::Align::Center)),
                            );
                            row_ui.spacing_mut().item_spacing.x = 4.0;
                            row_ui.horizontal(|ui| {
                                cell(ui, W_ORDER, |ui| {
                                    primer::caption(ui, format!("{}", node.order));
                                });
                                cell(ui, W_NODE, |ui| {
                                    primer::mono(
                                        ui,
                                        &node.node_id,
                                        if hot { p.fg_attention } else { p.fg_default },
                                    );
                                });
                                cell(ui, W_TYPE, |ui| {
                                    primer::caption(ui, &node.node_type);
                                });
                                cell(ui, W_WAVE, |ui| {
                                    primer::caption(ui, format!("{} / {}", node.wave, node.wave_size));
                                });
                                cell(ui, W_TIME, |ui| {
                                    ui.label(
                                        RichText::new(format!("{:.3}", node.time_ms))
                                            .font(primer::medium_font(primer::TEXT_XS))
                                            .color(if hot { p.fg_attention } else { p.fg_default }),
                                    );
                                });
                                cell(ui, W_SHARE, |ui| {
                                    profile_share_cell(ui, &p, node.share_percent, hot, W_SHARE);
                                });
                                cell(ui, W_STATE, |ui| {
                                    if node.cached {
                                        primer::badge(ui, "cached", p.fg_muted, p.bg_neutral_muted);
                                    } else {
                                        primer::badge(ui, "evaluated", p.fg_success, p.bg_success_muted);
                                    }
                                });
                            });
                            if resp.clicked() {
                                self.profiler.selected = Some(node.node_id.clone());
                            }
                        }
                    });
            }
        }

        if request_run {
            self.start_profile_run();
            ui.ctx().request_repaint();
        }
        if request_close {
            self.show_profiler_panel = false;
        }
    }

    fn cache_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        ui.set_width(700.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_accent);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Cache inspector")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::icon_button(ui, "x-16", "Close cache inspector").clicked() {
                    self.show_cache_panel = false;
                }
            });
        });
        primer::caption(
            ui,
            "One persistent node cache for editor, CLI, MCP, batch and queue. Each project has its own namespace and cap.",
        );
        ui.add_space(4.0);
        let info = self.cache_panel.info.clone();
        let mut selected = self.cache_panel.selected.clone();
        if let Some(info) = &info {
            if !info.namespaces.is_empty() {
                let current = selected
                    .as_deref()
                    .and_then(|sel| info.namespaces.iter().position(|n| n.id == sel))
                    .unwrap_or(0);
                if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                    selected = Some(info.namespaces[(current + 1) % info.namespaces.len()].id.clone());
                }
                if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                    selected = Some(
                        info.namespaces[(current + info.namespaces.len() - 1) % info.namespaces.len()]
                            .id
                            .clone(),
                    );
                }
            }
        }
        let mut confirmed = self.cache_panel.confirm.clone();
        let mut do_refresh = false;
        let mut ask: Option<(bool, String, String)> = None;
        let mut run: Option<(bool, String, String)> = None;
        let mut result: Option<(bool, String)> = None;
        if self.cache_panel.loading {
            primer::notice(ui, primer::NoticeKind::Info, "Loading cache namespaces...");
        }
        if let Some(err) = &self.cache_panel.error {
            primer::notice(ui, primer::NoticeKind::Danger, err);
            if primer::small_button_icon(ui, "Retry", "sync-16").clicked() {
                do_refresh = true;
            }
        }
        if let Some(info) = &info {
            ui.horizontal_wrapped(|ui| {
                primer::badge(ui, &format!("{} project(s)", info.total_projects), p.fg_accent, p.bg_accent_muted);
                primer::badge(ui, &format!("{} entries", info.files), p.fg_default, p.bg_neutral_muted);
                primer::badge(
                    ui,
                    &format!(
                        "{:.1} / {} MiB per project",
                        info.bytes as f64 / (1024.0 * 1024.0),
                        info.max_mb
                    ),
                    p.fg_default,
                    p.bg_neutral_muted,
                );
                primer::badge(
                    ui,
                    &format!("hit rate {:.1}%", info.hit_rate * 100.0),
                    p.fg_success,
                    p.bg_success_muted,
                );
            });
            ui.horizontal_wrapped(|ui| {
                primer::caption(ui, "Cache folder:");
                primer::mono(ui, info.dir.clone(), p.fg_muted);
            });
            ui.add_space(4.0);
            if info.namespaces.is_empty() {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    "No project caches yet. Render or edit a project to fill its namespace.",
                );
            } else {
                for ns in &info.namespaces {
                    let is_sel = selected.as_deref() == Some(ns.id.as_str());
                    let fill = if is_sel { p.bg_accent_muted } else { p.bg_default };
                    let stroke = if is_sel { p.fg_accent } else { p.border_default };
                    let (rect, resp) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), 62.0),
                        egui::Sense::click(),
                    );
                    let resp = resp.interact(egui::Sense::click());
                    ui.painter().rect_filled(rect, egui::Rounding::same(6.0), fill);
                    ui.painter().rect_stroke(
                        rect,
                        egui::Rounding::same(6.0),
                        egui::Stroke::new(1.0_f32, stroke),
                    );
                    let mut child =
                        ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(10.0)));
                    child.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&ns.project)
                                    .font(primer::semibold_font(primer::TEXT_SM))
                                    .color(p.fg_default),
                            );
                            primer::badge(ui, &ns.id, p.fg_muted, p.bg_neutral_muted);
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    primer::badge(
                                        ui,
                                        &format!("{:.1}%", ns.hit_rate * 100.0),
                                        p.fg_success,
                                        p.bg_success_muted,
                                    );
                                },
                            );
                        });
                        primer::caption(
                            ui,
                            format!(
                                "{} entries · {:.1} MiB · {} hit / {} miss · last used {}",
                                ns.files,
                                ns.bytes as f64 / (1024.0 * 1024.0),
                                ns.hits,
                                ns.misses,
                                ns.last_used
                            ),
                        );
                    });
                    if resp.clicked() {
                        selected = Some(ns.id.clone());
                    }
                }
                ui.add_space(4.0);
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if primer::small_button_icon(ui, "Refresh", "sync-16").clicked() {
                    do_refresh = true;
                }
                let sel = info
                    .namespaces
                    .iter()
                    .find(|n| selected.as_deref() == Some(n.id.as_str()))
                    .cloned();
                ui.add_enabled_ui(sel.is_some(), |ui| {
                    if primer::small_button_icon(ui, "Prune oldest", "archive-16").clicked() {
                        if let Some(ns) = &sel {
                            ask = Some((false, ns.id.clone(), ns.project.clone()));
                        }
                    }
                    if primer::small_button_icon(ui, "Clear this project", "trash-16").clicked() {
                        if let Some(ns) = &sel {
                            ask = Some((true, ns.id.clone(), ns.project.clone()));
                        }
                    }
                });
                primer::caption(ui, "Up/Down selects a project. Prune removes its oldest quarter.");
            });
        }
        if let Some((is_clear, id, project)) = confirmed.clone() {
            ui.add_space(4.0);
            let question = if is_clear {
                format!("Clear every cached entry for project \"{project}\"? This cannot be undone.")
            } else {
                format!("Prune the oldest quarter of cached entries for project \"{project}\"?")
            };
            primer::notice(ui, primer::NoticeKind::Warning, &question);
            ui.horizontal(|ui| {
                if primer::primary_button(ui, if is_clear { "Confirm clear" } else { "Confirm prune" }, Some("check-16")).clicked() {
                    run = Some((is_clear, id.clone(), project.clone()));
                    confirmed = None;
                }
                if primer::small_button_icon(ui, "Cancel", "x-16").clicked() {
                    confirmed = None;
                }
            });
        }
        if let Some((ok, msg)) = &self.cache_panel.message {
            ui.add_space(4.0);
            primer::notice(
                ui,
                if *ok { primer::NoticeKind::Success } else { primer::NoticeKind::Danger },
                msg,
            );
        }
        // Apply actions after drawing to avoid borrowing the panel while mutating it.
        self.cache_panel.selected = selected;
        self.cache_panel.confirm = if let Some((is_clear, id, project)) = ask {
            Some((is_clear, id, project))
        } else {
            confirmed
        };
        if do_refresh {
            self.cache_panel.message = None;
            self.refresh_cache_panel();
            return;
        }
        if let Some((is_clear, id, project)) = run {
            let outcome = if is_clear {
                glaze_core::eval_cache::clear_project_incremental_cache(&id)
                    .map(|r| format!("Cleared \"{project}\": {} entry(s), {:.1} MiB removed.", r.files_removed, r.bytes_removed as f64 / (1024.0 * 1024.0)))
            } else {
                glaze_core::eval_cache::prune_incremental_cache(Some(&id))
                    .map(|r| format!("Pruned \"{project}\": {} oldest entry(s), {:.1} MiB removed.", r.files_removed, r.bytes_removed as f64 / (1024.0 * 1024.0)))
            };
            match outcome {
                Ok(msg) => {
                    self.cache_panel.message = Some((true, msg.clone()));
                    self.status = msg;
                }
                Err(e) => {
                    self.cache_panel.message = Some((false, e.one_line()));
                }
            }
            self.refresh_cache_panel();
        }
        let _ = result.take();
    }

    fn cancel_live_eval(&mut self) {
        if let Some(worker) = &self.preview.refine_worker {
            worker.cancel_all();
        }
        if let Some(worker) = &self.preview.preview_worker {
            worker.cancel_all();
        }
        self.preview.refine_job_id = 0;
        self.preview.preview_job_id = 0;
        self.preview.refine_running = false;
        self.preview.preview_running = false;
        self.preview.refine_progress = None;
        self.preview.preview_progress = None;
        self.preview.refine_cancelled = true;
        self.status = "Live evaluation cancelled".to_string();
    }

    fn live_panel_ui(&mut self, ui: &mut Ui, _ctx: &egui::Context) {
        let p = primer::pal(ui);
        ui.set_width(500.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_accent);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Live evaluation")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "background worker", p.fg_accent, p.bg_accent_muted);
        });
        primer::caption(
            ui,
            "Full-resolution refine runs off the UI thread. Input, panning, node dragging and panel switching stay responsive.",
        );
        ui.add_space(6.0);
        // Preview stage row.
        ui.horizontal_wrapped(|ui| {
            primer::badge(ui, "Preview 128 px", p.fg_default, p.bg_neutral_muted);
            if self.preview.preview_running {
                if let Some(pr) = &self.preview.preview_progress {
                    primer::caption(
                        ui,
                        format!(
                            "waves {}/{} · {:.1} s",
                            pr.done,
                            pr.total,
                            pr.elapsed_ms / 1000.0
                        ),
                    );
                } else {
                    primer::caption(ui, "evaluating on worker...");
                }
                primer::progress_bar(
                    ui,
                    self.preview
                        .preview_progress
                        .as_ref()
                        .map(|pr| {
                            if pr.total == 0 {
                                0.0
                            } else {
                                pr.done as f32 / pr.total as f32
                            }
                        })
                        .unwrap_or(0.05)
                        .clamp(0.0, 1.0),
                    140.0,
                );
            } else if self.preview.key.is_some() {
                primer::badge(
                    ui,
                    &format!("ready in {:.0} ms", self.preview.preview_ms),
                    p.fg_success,
                    p.bg_success_muted,
                );
            } else {
                primer::caption(ui, "queued");
            }
        });
        ui.add_space(4.0);
        // Refine stage row.
        let res = self.preview.refine_res.max(1);
        ui.horizontal_wrapped(|ui| {
            primer::badge(
                ui,
                &format!("Refine {res} px"),
                p.fg_accent,
                p.bg_accent_muted,
            );
            if self.preview.refine_running {
                let done = self
                    .preview
                    .refine_progress
                    .as_ref()
                    .map(|pr| pr.done)
                    .unwrap_or(0);
                let total = self
                    .preview
                    .refine_progress
                    .as_ref()
                    .map(|pr| pr.total)
                    .unwrap_or(0);
                let fraction = if total == 0 {
                    0.05
                } else {
                    (done as f32 / total as f32).clamp(0.0, 1.0)
                };
                primer::caption(
                    ui,
                    format!(
                        "waves {done}/{total} · {:.1} s",
                        self.preview.refine_elapsed_ms / 1000.0
                    ),
                );
                primer::progress_bar(ui, fraction, 150.0);
                if primer::small_button_icon(ui, "Cancel", "stop-16").clicked() {
                    self.cancel_live_eval();
                }
            } else if self.preview.refine_done {
                primer::badge(
                    ui,
                    &format!("done in {:.0} ms", self.preview.refine_ms),
                    p.fg_success,
                    p.bg_success_muted,
                );
            } else if self.preview.refine_cancelled {
                primer::badge(ui, "cancelled", p.fg_attention, p.bg_attention_muted);
            } else {
                primer::caption(ui, "queued");
            }
        });
        if self.preview.refine_done {
            ui.add_space(4.0);
            primer::notice(
                ui,
                primer::NoticeKind::Success,
                &format!(
                    "Refined {res} px in {:.0} ms · cache {} hit / {} miss · load {:.1} ms, store {:.1} ms · {} thread(s) used",
                    self.preview.refine_ms,
                    self.preview.refine_cache_hits,
                    self.preview.refine_cache_misses,
                    self.preview.refine_cache_hit_ms,
                    self.preview.refine_cache_store_ms,
                    self.preview.refine_threads
                ),
            );
        }
        if let Some(err) = &self.preview.refine_error {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, &format!("Refine failed: {err}"));
        }
        if self.preview.refine_cancelled && !self.preview.refine_running {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Info, "Refine cancelled. Edit the graph to start a new refine.");
        }
    }

    #[allow(dead_code)]
    fn refresh_preview_sync_legacy(&mut self, ctx: &egui::Context) {
        let project = self.preview_project();
        let map_key = MAP_KEYS[self.preview_map].to_string();
        let device = self.settings.eval_device;
        let key = (
            project.clone(),
            map_key.clone(),
            self.preview_layers,
            self.preview_convention,
            device,
        );
        if self.preview.key.as_ref() == Some(&key) {
            return;
        }
        let size = (project.resolution as usize).clamp(64, 4096).min(256);
        let evaluated: glaze_core::error::Result<glaze_core::eval::Evaluation> = if device
            == EvalDevice::Cpu
        {
            match self.preview.inc.evaluate(&project, Some(size)) {
                Ok(ev) => {
                    self.preview.stats = self.preview.inc.stats();
                    self.preview.backend = Some("CPU evaluation (incremental cache)".to_string());
                    Ok(ev)
                }
                Err(e) => Err(e),
            }
        } else {
            match glaze_render::evaluate_project(&project, Some(size), device) {
                Ok(out) => {
                    let total = out.evaluation.order.len();
                    self.preview.stats = EvalStats {
                        evaluated: total,
                        cached: 0,
                        total,
                        ..EvalStats::default()
                    };
                    self.preview.backend = Some(if out.backend.used == EvalDevice::Gpu {
                        let mut line = format!(
                            "GPU compute on {}",
                            out.backend.adapter_summary().unwrap_or_default()
                        );
                        if out.backend.software {
                            line.push_str(" (software rasteriser)");
                        }
                        line
                    } else if let Some(reason) = &out.backend.fallback_reason {
                        format!("CPU evaluation (GPU path not used: {reason})")
                    } else {
                        "CPU evaluation".to_string()
                    });
                    Ok(out.evaluation)
                }
                Err(e) => Err(e),
            }
        };
        match evaluated {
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
                let mut channel_thumbs = Vec::new();
                for info in &ev.channels {
                    let channel_img = if info.name == "normal" {
                        normal_for_convention(&ev.material, self.preview_convention)
                    } else {
                        ev.material
                            .map(&info.name)
                            .cloned()
                            .unwrap_or_else(|| ev.material.base_color.clone())
                    };
                    let tex = Self::preview_texture_from_image(
                        ctx,
                        &format!("glaze-channel-{}", info.name),
                        &channel_img,
                    );
                    channel_thumbs.push(ChannelPreview {
                        name: info.name.clone(),
                        label: Self::channel_label(&info.name),
                        texture: tex,
                        source: info.source.clone(),
                        explicit: info.explicit,
                    });
                }
                self.preview.channels = channel_thumbs;
                let mut export_maps = Vec::new();
                for (key, label) in [
                    ("basecolor", "Base colour"),
                    ("height", "Height"),
                    ("normal", "Normal"),
                    ("roughness", "Roughness"),
                    ("metallic", "Metallic"),
                    ("ao", "Ambient occlusion"),
                    ("orm", "ORM"),
                ] {
                    let map_img = if key == "normal" {
                        normal_for_convention(&ev.material, self.preview_convention)
                    } else {
                        ev.material
                            .map(key)
                            .cloned()
                            .unwrap_or_else(|| ev.material.base_color.clone())
                    };
                    let tex = Self::preview_texture_from_image(
                        ctx,
                        &format!("glaze-export-map-{key}"),
                        &map_img,
                    );
                    let static_key = MAP_KEYS
                        .iter()
                        .find(|k| **k == key)
                        .copied()
                        .unwrap_or("basecolor");
                    export_maps.push(MapPreview {
                        key: static_key,
                        label,
                        texture: tex,
                    });
                }
                self.preview.export_maps = export_maps;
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
                if device == EvalDevice::Cpu {
                    self.preview.stats = self.preview.inc.stats();
                }
                self.preview.eval_error = Some(Problem::from_error(e));
                self.preview.lit = None;
                self.preview.tiled = None;
                self.preview.info = None;
                self.preview.channels.clear();
                self.preview.export_maps.clear();
                self.preview.eval_res = size;
                self.preview.key = Some(key);
            }
        }
    }

    /// Collect a finished 3D render and queue a new one when the graph, convention or
    /// light/mesh/environment settings changed. Runs every frame; never blocks.
    fn poll_preview3d(&mut self, ctx: &egui::Context) {
        // Advance real-time animation playback while the timeline is playing.
        if self.preview3d.playing {
            if let Some(anim) = self.editor.project().animation.clone() {
                let now = std::time::Instant::now();
                let dt = self
                    .preview3d
                    .last_tick
                    .map(|t| now.duration_since(t).as_secs_f32().min(0.25))
                    .unwrap_or(0.0);
                self.preview3d.last_tick = Some(now);
                let mut t = self.preview3d.time + dt;
                if anim.looped && anim.duration > 0.0 {
                    t %= anim.duration;
                } else if t >= anim.duration {
                    t = anim.duration;
                    self.preview3d.playing = false;
                    self.preview3d.last_tick = None;
                }
                self.preview3d.time = t.clamp(0.0, anim.duration.max(0.0));
                ctx.request_repaint();
            } else {
                self.preview3d.playing = false;
                self.preview3d.last_tick = None;
            }
        } else {
            self.preview3d.last_tick = None;
        }
        let current = self.preview3d_key();
        let result = self.preview3d.shared.result.lock().unwrap().take();
        if let Some(res) = result {
            if res.key == current {
                match res.outcome {
                    Ok(img) => {
                        self.preview3d.texture = Some(Self::preview_texture_from_image(
                            ctx,
                            "glaze-3d-preview",
                            &img.image,
                        ));
                        self.preview3d.info = Some(img.info);
                        self.preview3d.software = img.software;
                        self.preview3d.error = None;
                        self.preview3d.applied_key = Some(current.clone());
                        self.preview3d.submitted_key = None;
                    }
                    Err(err) => {
                        self.preview3d.error = Some(err);
                        self.preview3d.texture = None;
                        self.preview3d.info = None;
                        self.preview3d.applied_key = Some(current.clone());
                        self.preview3d.submitted_key = None;
                    }
                }
            } else if self.preview3d.submitted_key.as_ref() == Some(&res.key) {
                self.preview3d.submitted_key = None;
            }
        }
        if self.preview3d.applied_key.as_ref() != Some(&current) {
            if self.preview3d.submitted_key.as_ref() != Some(&current) {
                let job = Preview3dJob {
                    key: current.clone(),
                    project: self.preview3d_project(),
                    convention: self.preview_convention,
                    settings: self.preview3d.settings,
                    device: self.settings.eval_device,
                    size: 256,
                };
                *self.preview3d.shared.job.lock().unwrap() = Some(job);
                self.preview3d.shared.cv.notify_one();
                self.preview3d.submitted_key = Some(current);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
    }

    // ---- UI: toolbar -----------------------------------------------------------
    fn toolbar_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        // Row 1: app identity, project context, appearance and settings.
        ui.horizontal(|ui| {
            let (mark_rect, _) =
                ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), mark_rect, "workflow-16", p.fg_accent);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Glaze")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.add_space(4.0);
            let (name, path_label) = {
                let project = self.editor.project();
                let path = self
                    .path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().to_string());
                (project.name.clone(), path)
            };
            ui.label(
                RichText::new(name)
                    .font(primer::medium_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            if let Some(file) = path_label {
                primer::badge(ui, &file, p.fg_muted, p.bg_neutral_muted);
            }
            if self.editor.is_dirty() {
                primer::badge(ui, "Modified", p.fg_attention, p.bg_attention_muted);
            } else {
                primer::badge(ui, "Saved", p.fg_success, p.bg_success_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::icon_button(ui, "gear-16", "Settings: appearance and theme").clicked() {
                    self.show_settings = !self.show_settings;
                }
                if primer::icon_button(ui, "stack-16", "Cache inspector: project namespaces, prune and clear").clicked() {
                    self.show_cache_panel = !self.show_cache_panel;
                    if self.show_cache_panel {
                        self.refresh_cache_panel();
                    }
                }
                let theme_icon = if self.active_theme.is_dark() {
                    "sun-16"
                } else {
                    "moon-16"
                };
                let next = if self.active_theme.is_dark() {
                    ThemeMode::Light
                } else {
                    ThemeMode::Dark
                };
                let tip = format!("Switch to {} appearance", next.as_str());
                if primer::icon_button(ui, theme_icon, &tip).clicked() {
                    self.settings.theme = next;
                    if !self.options.automated() {
                        let _ = primer::save_settings(&self.settings);
                    }
                    self.status = format!("Appearance: {}", next.as_str());
                }
            });
        });
        ui.add_space(6.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        // Row 2: file actions, history, export, view and workspace tabs.
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            if primer::primary_button(ui, "New", Some("plus-16"))
                .on_hover_text("New project from the starter graph")
                .clicked()
            {
                self.new_starter();
            }
            egui::ComboBox::from_id_salt("preset-combo")
                .selected_text("Preset")
                .width(84.0)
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
            if primer::button_with_icon(ui, "Open", "file-directory-16")
                .on_hover_text("Open a .glaze project (Ctrl+O)")
                .clicked()
            {
                self.open_dialog();
            }
            if primer::button_with_icon(ui, "Save", "download-16")
                .on_hover_text("Save the project (Ctrl+S)")
                .clicked()
            {
                self.save();
            }
            if primer::small_button(ui, "Save As").clicked() {
                self.save_as();
            }
            ui.add_space(2.0);
            primer::thin_vrule(ui);
            ui.add_space(2.0);
            let can_undo = self.editor.undo_depth() > 0;
            if primer::icon_button_medium_enabled(ui, can_undo, "undo-16", "Undo (Ctrl+Z)")
                .clicked()
            {
                if self.editor.undo() {
                    self.status = "Undo".to_string();
                    self.refresh_buffers();
                }
            }
            let can_redo = self.editor.redo_depth() > 0;
            if primer::icon_button_medium_enabled(
                ui,
                can_redo,
                "redo-16",
                "Redo (Ctrl+Shift+Z / Ctrl+Y)",
            )
            .clicked()
            {
                if self.editor.redo() {
                    self.status = "Redo".to_string();
                    self.refresh_buffers();
                }
            }
            if primer::icon_button_medium_enabled(
                ui,
                true,
                "sync-16",
                "Recent graphs, autosave and undo history",
            )
            .clicked()
            {
                self.show_history_panel = !self.show_history_panel;
                if self.show_history_panel {
                    self.recent = workspace::load_recent(&self.state_dir);
                    self.recovery = workspace::recovery_info(&self.state_dir);
                }
            }
            if primer::button_with_icon(ui, "Export", "upload-16")
                .on_hover_text("Export maps with size, bit depth, normal convention and previews")
                .clicked()
            {
                self.export_dialog.open_for(self.editor.project());
                self.export_dialog.settings.eval_device = self.settings.eval_device;
                self.show_export = true;
            }
            ui.menu_button("Graph", |ui| {
                if ui.button("Tidy graph").clicked() {
                    ui.close_menu();
                    self.open_tidy_dialog();
                }
                if ui.button("Find unused nodes").clicked() {
                    ui.close_menu();
                    self.open_unused_dialog();
                }
                if ui.button("Collapse to group").clicked() {
                    ui.close_menu();
                    self.open_collapse_dialog();
                }
            });
            if primer::icon_button_medium_enabled(
                ui,
                true,
                "screen-full-16",
                "Fit graph to the canvas",
            )
            .clicked()
            {
                self.canvas.request_fit();
            }
            let compact_tabs = ui.available_width() < 720.0;
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tab(
                    ui,
                    self.show_profiler_panel,
                    if compact_tabs { "" } else { "Profiler" },
                    "cpu-16",
                )
                .on_hover_text("Node profiler: per-node timings, cache hits, share bars and hotspots")
                .clicked()
                {
                    self.show_profiler_panel = !self.show_profiler_panel;
                    if self.show_profiler_panel {
                        self.status = "Node profiler: click Run profile to time every node with the real CPU evaluator".to_string();
                    }
                }
                if primer::tab(ui, self.show_queue_panel, if compact_tabs { "" } else { "Queue" }, "list-unordered-16")
                    .on_hover_text("Queue")
                    .clicked()
                {
                    self.show_queue_panel = !self.show_queue_panel;
                    if self.show_queue_panel {
                        let path = self.queue.queue_file.clone();
                        if !self.queue.running {
                            self.queue = load_queue_panel_state(path);
                        }
                    }
                }
                if primer::tab(ui, self.show_batch_panel, if compact_tabs { "" } else { "Batch" }, "table-16")
                    .on_hover_text("Batch")
                    .clicked()
                {
                    self.show_batch_panel = !self.show_batch_panel;
                }
                if primer::tab(ui, self.show_library_panel, if compact_tabs { "" } else { "Library" }, "book-16")
                    .on_hover_text("Library")
                    .clicked()
                {
                    self.show_library_panel = !self.show_library_panel;
                    if self.show_library_panel {
                        self.library.worker_done = false;
                        self.library.worker_started = false;
                    }
                }
                if primer::tab(ui, self.show_plugins_panel, if compact_tabs { "" } else { "Plugins" }, "plug-16")
                    .on_hover_text("Plugins")
                    .clicked()
                {
                    self.show_plugins_panel = !self.show_plugins_panel;
                }
                if primer::tab(ui, self.show_groups_panel, if compact_tabs { "" } else { "Groups" }, "stack-16")
                    .on_hover_text("Groups")
                    .clicked()
                {
                    self.show_groups_panel = !self.show_groups_panel;
                }
                if primer::tab(ui, self.show_packs_panel, if compact_tabs { "" } else { "Packs" }, "package-16")
                    .on_hover_text("Packs")
                    .clicked()
                {
                    self.show_packs_panel = !self.show_packs_panel;
                    if self.show_packs_panel {
                        self.refresh_packs();
                    }
                }
                if primer::tab(ui, self.show_reuse_panel, if compact_tabs { "" } else { "Presets" }, "bookmark-16")
                    .on_hover_text("Presets")
                    .clicked()
                {
                    self.show_reuse_panel = !self.show_reuse_panel;
                    if self.show_reuse_panel {
                        self.refresh_reuse_presets();
                    }
                }
                if primer::tab(ui, self.show_design_panel, if compact_tabs { "" } else { "Design" }, "paintbrush-16")
                    .on_hover_text("Design")
                    .clicked()
                {
                    self.show_design_panel = !self.show_design_panel;
                    if self.show_design_panel {
                        self.status = "Design: local recipe engine (not a language model); offline and deterministic".to_string();
                    }
                }
            });
        });
    }

    fn autosave_tick(&mut self) {
        if self.options.automated() || !self.editor.is_dirty() {
            return;
        }
        let project = self.editor.project();
        if self.last_autosaved_project.as_ref() == Some(project) {
            return;
        }
        let due = self
            .last_autosave
            .map(|t| t.elapsed() >= std::time::Duration::from_millis(1500))
            .unwrap_or(true);
        if !due {
            return;
        }
        match workspace::write_recovery(&self.state_dir, project, self.path.as_deref()) {
            Ok(meta) => {
                self.recovery = Some(meta);
                self.last_autosave = Some(std::time::Instant::now());
                self.last_autosaved_project = Some(project.clone());
            }
            Err(e) => {
                self.status = format!("Autosave failed: {}", e.one_line());
            }
        }
    }

    fn recover_from_autosave(&mut self) {
        let Some((meta, project)) = workspace::load_recovery(&self.state_dir) else {
            self.status = "No recovery file is available".to_string();
            self.recovery = None;
            return;
        };
        let name = project.name.clone();
        self.editor.replace_project(project);
        self.path = meta.original_path.as_ref().map(PathBuf::from);
        self.file_error = None;
        self.preview.key = None;
        self.preview_layers = None;
        self.export_dialog.reset();
        self.param_text_buffers.clear();
        self.param_text_before.clear();
        self.param_drag_before = None;
        self.label_edit = None;
        self.last_autosaved_project = None;
        self.last_autosave = None;
        if let Some(path) = self.path.clone() {
            self.recent = workspace::remember_recent(&self.state_dir, &path, &name);
        }
        workspace::clear_recovery(&self.state_dir);
        self.recovery = None;
        self.canvas.request_fit();
        self.status = format!("Recovered unsaved graph \"{name}\" from the autosave file");
    }

    fn history_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "sync-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("History & recent")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close History").clicked() {
                    self.show_history_panel = false;
                }
            });
        });
        primer::caption(
            ui,
            "Undo history, the crash recovery file and the Recent graphs list for this device.",
        );
        ui.add_space(8.0);

        primer::subheading(ui, "Undo history");
        ui.horizontal(|ui| {
            primer::badge(
                ui,
                &format!("{} undo", self.editor.undo_depth()),
                p.fg_accent,
                p.bg_accent_muted,
            );
            primer::badge(
                ui,
                &format!("{} redo", self.editor.redo_depth()),
                p.fg_muted,
                p.bg_neutral_muted,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::button_enabled(ui, self.editor.redo_depth() > 0, "Redo", Some("redo-16"))
                    .clicked()
                {
                    if self.editor.redo() {
                        self.status = "Redo".to_string();
                        self.refresh_buffers();
                    }
                }
                if primer::button_enabled(ui, self.editor.undo_depth() > 0, "Undo", Some("undo-16"))
                    .clicked()
                {
                    if self.editor.undo() {
                        self.status = "Undo".to_string();
                        self.refresh_buffers();
                    }
                }
            });
        });
        primer::caption(
            ui,
            "Covers node, connection, parameter, layer and group edits. History limit: 200 steps.",
        );
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);

        primer::subheading(ui, "Crash recovery");
        if let Some(meta) = self.recovery.clone() {
            primer::notice(
                ui,
                primer::NoticeKind::Warning,
                &format!(
                    "Recovery file from \"{}\" saved at Unix time {}. Open it to restore unsaved changes.",
                    meta.name, meta.saved_at
                ),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if primer::primary_button(ui, "Recover graph", Some("archive-16")).clicked() {
                    self.recover_from_autosave();
                }
                if primer::danger_button(ui, "Discard recovery", Some("trash-16")).clicked() {
                    workspace::clear_recovery(&self.state_dir);
                    self.recovery = None;
                    self.last_autosaved_project = None;
                    self.status = "Discarded the recovery file".to_string();
                }
            });
        } else {
            primer::caption(
                ui,
                "No recovery file. While unsaved changes exist, Glaze writes recovery.glaze about every 1.5 seconds.",
            );
        }
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);

        primer::subheading(ui, "Recent graphs");
        self.recent = workspace::load_recent(&self.state_dir);
        if self.recent.is_empty() {
            primer::caption(
                ui,
                "No recent graphs yet. Open or save a .glaze project and it appears in this list.",
            );
        }
        let mut open_path: Option<PathBuf> = None;
        let mut forget: Option<String> = None;
        for entry in self.recent.clone() {
            egui::Frame::none()
                .fill(p.bg_default)
                .stroke(egui::Stroke::new(1.0_f32, p.border_muted))
                .rounding(6.0)
                .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "project-16", p.fg_muted);
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(&entry.name)
                                    .font(primer::semibold_font(primer::TEXT_SM))
                                    .color(p.fg_default),
                            );
                            ui.label(RichText::new(&entry.path).small().color(p.fg_muted));
                        });
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primer::tiny_icon_button(ui, "x-16", "Remove from recent list")
                                .clicked()
                            {
                                forget = Some(entry.path.clone());
                            }
                            if primer::small_button_icon(ui, "Open", "file-directory-16").clicked()
                            {
                                open_path = Some(PathBuf::from(&entry.path));
                            }
                        });
                    });
                });
            ui.add_space(4.0);
        }
        if let Some(path) = forget {
            self.recent = workspace::forget_recent(&self.state_dir, &path);
        }
        if let Some(path) = open_path {
            self.open_path(&path);
        }
    }

    fn curve_editor_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        raw: &BTreeMap<String, Json>,
        default_shapes: &str,
    ) {
        let p = primer::pal(ui);
        let text = raw
            .get("shapes")
            .and_then(|v| v.as_str())
            .unwrap_or(default_shapes)
            .to_string();
        let mut shapes = parse_shape_anchors(&text);
        if shapes.is_empty() {
            primer::caption(
                ui,
                "Add at least one shape with three or more x,y anchors to edit it here.",
            );
            return;
        }
        primer::caption(
            ui,
            "Drag the control points. Shapes add together and the threshold cuts the sum.",
        );
        ui.add_space(4.0);
        let size = 232.0;
        let (resp, painter) =
            ui.allocate_painter(egui::vec2(size, size), egui::Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 6.0, p.bg_muted);
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0_f32, p.border_muted));
        for i in 1..4 {
            let f = i as f32 / 4.0;
            let x = rect.left() + rect.width() * f;
            let y = rect.top() + rect.height() * f;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
        }
        let to_screen = |x: f32, y: f32| {
            egui::pos2(
                rect.left() + x.clamp(0.0, 1.0) * rect.width(),
                rect.top() + y.clamp(0.0, 1.0) * rect.height(),
            )
        };
        for poly in flatten_shape_anchors(&shapes) {
            for pair in poly.windows(2) {
                painter.line_segment(
                    [
                        to_screen(pair[0].0, pair[0].1),
                        to_screen(pair[1].0, pair[1].1),
                    ],
                    egui::Stroke::new(2.0_f32, p.fg_accent),
                );
            }
        }
        for (si, shape) in shapes.iter().enumerate() {
            for (pi, (x, y)) in shape.iter().enumerate() {
                let pos = to_screen(*x, *y);
                let active = self.curve_drag == Some((si, pi));
                painter.circle_filled(
                    pos,
                    if active { 6.0 } else { 4.5 },
                    if active { p.fg_accent } else { p.bg_default },
                );
                painter.circle_stroke(pos, 4.5, egui::Stroke::new(1.5_f32, p.fg_accent));
            }
        }
        if self.curve_drag.is_none() {
            self.curve_drag = None;
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        if resp.is_pointer_button_down_on() && down {
            if let Some(pos) = pointer {
                if self.curve_drag.is_none() {
                    let mut best: Option<(f32, usize, usize)> = None;
                    for (si, shape) in shapes.iter().enumerate() {
                        for (pi, (x, y)) in shape.iter().enumerate() {
                            let d = to_screen(*x, *y).distance(pos);
                            if d <= 16.0 && best.map(|b| d < b.0).unwrap_or(true) {
                                best = Some((d, si, pi));
                            }
                        }
                    }
                    if let Some((_, si, pi)) = best {
                        self.curve_drag = Some((si, pi));
                        self.param_drag_before = Some((
                            (format!("curve:{node_id}"), "shapes".to_string()),
                            self.editor.project().clone(),
                        ));
                    }
                }
                if let Some((si, pi)) = self.curve_drag {
                    let x = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let y = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    if let Some((px, py)) = shapes.get_mut(si).and_then(|s| s.get_mut(pi)) {
                        if (*px - x).abs() > 0.002 || (*py - y).abs() > 0.002 {
                            *px = (x * 1000.0).round() / 1000.0;
                            *py = (y * 1000.0).round() / 1000.0;
                            let new_text = encode_shape_anchors(&shapes);
                            let _ = self
                                .editor
                                .set_param_live(node_id, "shapes", json!(new_text));
                            self.param_text_buffers
                                .remove(&format!("text:{node_id}:shapes"));
                        }
                    }
                }
            }
        } else if self.curve_drag.take().is_some() {
            if let Some((key, before)) = self.param_drag_before.take() {
                if key.0 == format!("curve:{node_id}") && key.1 == "shapes" {
                    self.editor.commit_snapshot(before);
                    self.status = format!("Edited control points on '{node_id}'");
                }
            }
        }
    }

    fn apply_curve_points(&mut self, node_id: &str, param_name: &str, text: String) {
        match self.editor.set_param(node_id, param_name, json!(text)) {
            Ok(()) => {
                self.param_text_buffers
                    .remove(&format!("text:{node_id}:{param_name}"));
                self.curve_drag = None;
                self.param_drag_before = None;
                self.status = format!("Updated {node_id}.{param_name}");
            }
            Err(e) => self.status = e.one_line(),
        }
    }

    fn apply_bezier_points(&mut self, node_id: &str, handles: [[f32; 2]; 4], status: String) {
        let result = self.editor.mutate_project(|project| {
            if let Some(node) = project.nodes.iter_mut().find(|n| n.id == node_id) {
                for (i, h) in handles.iter().enumerate() {
                    node.params
                        .insert(format!("p{i}"), json!(encode_xy_points(&[(h[0], h[1])])));
                }
            }
            Ok(())
        });
        match result {
            Ok(()) => {
                for i in 0..4 {
                    self.param_text_buffers
                        .remove(&format!("text:{node_id}:p{i}"));
                }
                self.curve_drag = None;
                self.param_drag_before = None;
                self.status = status;
            }
            Err(e) => self.status = e.one_line(),
        }
    }

    /// Editor for the four cubic Bezier handles of a `bezier_curve` node.
    fn bezier_curve_editor_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        spec: &NodeSpec,
        raw: &BTreeMap<String, Json>,
        size: f32,
    ) {
        let p = primer::pal(ui);
        let defaults = bezier_default_handles(spec);
        let mut handles = defaults;
        let mut parse_error: Option<String> = None;
        for i in 0..4 {
            let name = format!("p{i}");
            let text = raw
                .get(&name)
                .and_then(|v| v.as_str())
                .map(str::to_string)
                .unwrap_or_else(|| encode_xy_points(&[(defaults[i][0], defaults[i][1])]));
            match editor_parse_point(&text) {
                Ok(pt) => handles[i] = [pt.0, pt.1],
                Err(e) => {
                    parse_error = Some(format!("{name}: {e}"));
                    break;
                }
            }
        }
        primer::caption(
            ui,
            "Drag the four cubic Bezier handles (p0 start, p1 and p2 controls, p3 end). Shift snaps to 0.1; arrow keys nudge the selected handle.",
        );
        ui.add_space(4.0);
        if let Some(err) = parse_error {
            primer::notice(
                ui,
                primer::NoticeKind::Danger,
                &format!("Bezier handle is invalid: {err}. Edit p0..p3 in Parameters above or press Reset."),
            );
            ui.add_space(4.0);
            if primer::small_button_icon(ui, "Reset", "sync-16").clicked() {
                self.apply_bezier_points(
                    node_id,
                    defaults,
                    format!("Reset {node_id} Bezier handles to defaults"),
                );
            }
            return;
        }
        let (resp, painter) =
            ui.allocate_painter(egui::vec2(size, size), egui::Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 6.0, p.bg_muted);
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0_f32, p.border_muted));
        for i in 1..10 {
            let f = i as f32 / 10.0;
            let x = rect.left() + rect.width() * f;
            let y = rect.top() + rect.height() * f;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
        }
        let to_screen = |x: f32, y: f32| {
            egui::pos2(
                rect.left() + x.clamp(0.0, 1.0) * rect.width(),
                rect.top() + y.clamp(0.0, 1.0) * rect.height(),
            )
        };
        let cubic = |t: f32| -> egui::Pos2 {
            let u = 1.0 - t;
            let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
            let mut x = 0.0;
            let mut y = 0.0;
            for i in 0..4 {
                x += handles[i][0] * w[i];
                y += handles[i][1] * w[i];
            }
            to_screen(x, y)
        };
        for pair in [(0usize, 1usize), (2, 3)] {
            painter.line_segment(
                [to_screen(handles[pair.0][0], handles[pair.0][1]), to_screen(handles[pair.1][0], handles[pair.1][1])],
                egui::Stroke::new(1.5_f32, p.fg_muted),
            );
        }
        let mut prev = cubic(0.0);
        for i in 1..=48 {
            let cur = cubic(i as f32 / 48.0);
            painter.line_segment([prev, cur], egui::Stroke::new(2.5_f32, p.fg_accent));
            prev = cur;
        }
        for (i, h) in handles.iter().enumerate() {
            let pos = to_screen(h[0], h[1]);
            let active = self.curve_drag == Some((0, i)) || self.curve_point_sel == Some(i);
            painter.circle_filled(
                pos,
                if active { 6.0 } else { 4.5 },
                if active { p.fg_accent } else { p.bg_default },
            );
            painter.circle_stroke(pos, 4.5, egui::Stroke::new(1.5_f32, p.fg_accent));
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.is_pointer_button_down_on() || resp.clicked() {
            resp.request_focus();
        }
        let nearest = |pos: egui::Pos2| -> Option<usize> {
            let mut best: Option<(f32, usize)> = None;
            for (i, h) in handles.iter().enumerate() {
                let d = to_screen(h[0], h[1]).distance(pos);
                if d <= 16.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, i));
                }
            }
            best.map(|b| b.1)
        };
        if resp.secondary_clicked() || resp.double_clicked() {
            self.status = "A cubic Bezier segment always has four handles; drag a handle instead".to_string();
        }
        if resp.has_focus() && self.curve_drag.is_none() {
            if let Some(idx) = self.curve_point_sel.filter(|i| *i < 4) {
                let step = if shift { 0.1 } else { 0.01 };
                let (mut dx, mut dy) = (0.0_f32, 0.0_f32);
                ui.input(|i| {
                    if i.key_pressed(egui::Key::ArrowLeft) { dx -= step; }
                    if i.key_pressed(egui::Key::ArrowRight) { dx += step; }
                    if i.key_pressed(egui::Key::ArrowUp) { dy += step; }
                    if i.key_pressed(egui::Key::ArrowDown) { dy -= step; }
                });
                if dx != 0.0 || dy != 0.0 {
                    let mut nh = handles;
                    nh[idx][0] = ((nh[idx][0] + dx).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    nh[idx][1] = ((nh[idx][1] + dy).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    self.apply_bezier_points(
                        node_id,
                        nh,
                        format!("Nudged {node_id}.p{idx}"),
                    );
                    return;
                }
            }
        }
        if resp.is_pointer_button_down_on() && down {
            if let Some(pos) = pointer {
                if self.curve_drag.is_none() {
                    if let Some(i) = nearest(pos) {
                        self.curve_drag = Some((0, i));
                        self.curve_point_sel = Some(i);
                        resp.request_focus();
                        self.param_drag_before = Some((
                            (format!("bezier:{node_id}"), "handles".to_string()),
                            self.editor.project().clone(),
                        ));
                    }
                }
                if let Some((_, idx)) = self.curve_drag {
                    let mut nx = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let mut ny = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    if shift {
                        nx = snap_curve_value(nx);
                        ny = snap_curve_value(ny);
                    }
                    nx = (nx * 1000.0).round() / 1000.0;
                    ny = (ny * 1000.0).round() / 1000.0;
                    if (handles[idx][0] - nx).abs() > 0.0005 || (handles[idx][1] - ny).abs() > 0.0005 {
                        handles[idx] = [nx, ny];
                        let _ = self.editor.set_param_live(
                            node_id,
                            &format!("p{idx}"),
                            json!(format!("{nx:.3},{ny:.3}")),
                        );
                        self.param_text_buffers.remove(&format!("text:{node_id}:p{idx}"));
                    }
                }
            }
        } else if self.curve_drag.take().is_some() {
            if let Some((key, before)) = self.param_drag_before.take() {
                if key.0 == format!("bezier:{node_id}") && key.1 == "handles" {
                    self.editor.commit_snapshot(before);
                    self.status = format!("Edited Bezier handles on '{node_id}'");
                }
            }
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if primer::small_button_icon(ui, "Reset", "sync-16").clicked() {
                self.apply_bezier_points(
                    node_id,
                    defaults,
                    format!("Reset {node_id} Bezier handles to defaults"),
                );
            }
            let note = match self.curve_point_sel.filter(|i| *i < 4) {
                Some(i) => format!("p{i} selected at x={:.3}, y={:.3}", handles[i][0], handles[i][1]),
                None => "Click a handle to select it; arrow keys nudge it.".to_string(),
            };
            primer::caption(ui, note);
        });
    }

    /// Editable curve / path editor for the `points`, `curve` and `path` parameters of
    /// curve and path nodes. Control points are dragged directly; buttons add or remove
    /// points, reset the parameter and apply curve presets.
    #[allow(clippy::too_many_arguments, dead_code)]
    fn curve_points_editor_ui_legacy(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        param_name: &str,
        raw: &BTreeMap<String, Json>,
        default_text: &str,
        is_path: bool,
        size: f32,
    ) {
        let p = primer::pal(ui);
        let text = raw
            .get(param_name)
            .and_then(|v| v.as_str())
            .unwrap_or(default_text)
            .to_string();
        let mut pts = parse_xy_points(&text);
        if pts.len() < 2 {
            pts = parse_xy_points(default_text);
        }
        if pts.len() < 2 {
            primer::caption(
                ui,
                "This parameter needs at least two x,y points to edit it here.",
            );
            return;
        }
        if is_path {
            primer::caption(
                ui,
                "Drag the path control points in tile space. Patterns follow the periodic Catmull-Rom path and wrap at the tile edges.",
            );
        } else {
            primer::caption(
                ui,
                "Drag the curve points. X is the input value, Y is the output value.",
            );
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if primer::small_button_icon(ui, "Add point", "plus-16")
                .on_hover_text(if is_path {
                    "Split the longest segment with a new control point"
                } else {
                    "Insert a point in the widest gap of the curve"
                })
                .clicked()
            {
                let mut best = (0usize, -1.0f32);
                for i in 0..pts.len().saturating_sub(1) {
                    let d = if is_path {
                        (pts[i].0 - pts[i + 1].0).hypot(pts[i].1 - pts[i + 1].1)
                    } else {
                        pts[i + 1].0 - pts[i].0
                    };
                    if d > best.1 {
                        best = (i, d);
                    }
                }
                let i = best.0;
                if is_path {
                    let mid = (
                        (pts[i].0 + pts[i + 1].0) * 0.5,
                        (pts[i].1 + pts[i + 1].1) * 0.5,
                    );
                    pts.insert(i + 1, mid);
                } else {
                    let xm = (pts[i].0 + pts[i + 1].0) * 0.5;
                    let curve_pts: Vec<[f32; 2]> = pts.iter().map(|(x, y)| [*x, *y]).collect();
                    let ym = sample_curve(&curve_pts, xm);
                    pts.insert(i + 1, (xm, ym));
                }
                self.curve_point_sel = Some(i + 1);
                self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
            }
            if pts.len() > 2
                && primer::small_button_icon(ui, "Remove point", "trash-16")
                    .on_hover_text("Remove the selected control point")
                    .clicked()
            {
                let mut idx = self
                    .curve_point_sel
                    .unwrap_or(pts.len().saturating_sub(2))
                    .min(pts.len() - 1);
                if !is_path {
                    if idx == 0 {
                        idx = 1;
                    } else if idx + 1 == pts.len() {
                        idx = pts.len() - 2;
                    }
                }
                pts.remove(idx);
                self.curve_point_sel = Some(idx.min(pts.len() - 1));
                self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
            }
            if primer::small_button_icon(ui, "Reset", "sync-16")
                .on_hover_text("Reset to the default points")
                .clicked()
            {
                pts = parse_xy_points(default_text);
                self.curve_point_sel = None;
                self.apply_curve_points(node_id, param_name, default_text.to_string());
            }
            if !is_path {
                for (label, preset_text) in [
                    ("Linear", "0,0;1,1"),
                    ("Ease", "0,0;0.5,0.5;1,1"),
                    ("S-Curve", "0,0;0.25,0.08;0.75,0.92;1,1"),
                    ("Invert", "0,1;1,0"),
                ] {
                    if primer::small_button(ui, label)
                        .on_hover_text(format!("Replace the curve with {label}"))
                        .clicked()
                    {
                        pts = parse_xy_points(preset_text);
                        self.curve_point_sel = None;
                        self.apply_curve_points(node_id, param_name, preset_text.to_string());
                    }
                }
            }
        });
        ui.add_space(4.0);
        let (resp, painter) =
            ui.allocate_painter(egui::vec2(size, size), egui::Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 6.0, p.bg_muted);
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0_f32, p.border_muted));
        for i in 1..8 {
            let f = i as f32 / 8.0;
            let x = rect.left() + rect.width() * f;
            let y = rect.top() + rect.height() * f;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
        }
        let to_screen = |x: f32, y: f32| {
            let yy = if is_path { y } else { 1.0 - y };
            egui::pos2(
                rect.left() + x.clamp(0.0, 1.0) * rect.width(),
                rect.top() + yy.clamp(0.0, 1.0) * rect.height(),
            )
        };
        if !is_path {
            for pair in pts.windows(2) {
                painter.line_segment(
                    [
                        to_screen(pair[0].0, pair[0].1),
                        to_screen(pair[1].0, pair[1].1),
                    ],
                    egui::Stroke::new(1.0_f32, p.border_default),
                );
            }
        }
        let line_pts: Vec<(f32, f32)> = if is_path {
            sample_editor_path(&pts)
        } else {
            let cpts: Vec<[f32; 2]> = pts.iter().map(|(x, y)| [*x, *y]).collect();
            (0..=64)
                .map(|i| {
                    let x = i as f32 / 64.0;
                    (x, sample_curve(&cpts, x))
                })
                .collect()
        };
        for pair in line_pts.windows(2) {
            painter.line_segment(
                [
                    to_screen(pair[0].0, pair[0].1),
                    to_screen(pair[1].0, pair[1].1),
                ],
                egui::Stroke::new(2.5_f32, p.fg_accent),
            );
        }
        for (i, (x, y)) in pts.iter().enumerate() {
            let pos = to_screen(*x, *y);
            let active = self.curve_drag == Some((0, i)) || self.curve_point_sel == Some(i);
            painter.circle_filled(
                pos,
                if active { 6.0 } else { 4.5 },
                if active { p.fg_accent } else { p.bg_default },
            );
            painter.circle_stroke(pos, 4.5, egui::Stroke::new(1.5_f32, p.fg_accent));
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        if resp.is_pointer_button_down_on() && down {
            if let Some(pos) = pointer {
                if self.curve_drag.is_none() {
                    let mut best: Option<(f32, usize)> = None;
                    for (i, (x, y)) in pts.iter().enumerate() {
                        let d = to_screen(*x, *y).distance(pos);
                        if d <= 16.0 && best.map(|b| d < b.0).unwrap_or(true) {
                            best = Some((d, i));
                        }
                    }
                    if let Some((_, i)) = best {
                        self.curve_drag = Some((0, i));
                        self.curve_point_sel = Some(i);
                        self.param_drag_before = Some((
                            (format!("curvepts:{node_id}"), param_name.to_string()),
                            self.editor.project().clone(),
                        ));
                    }
                }
                if let Some((_, idx)) = self.curve_drag {
                    let px = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let py = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    let (mut nx, mut ny) = if is_path { (px, py) } else { (px, 1.0 - py) };
                    if !is_path {
                        if idx == 0 {
                            nx = 0.0;
                        } else if idx + 1 == pts.len() {
                            nx = 1.0;
                        } else {
                            let lo = pts[idx - 1].0 + 0.01;
                            let hi = pts[idx + 1].0 - 0.01;
                            if hi > lo {
                                nx = nx.clamp(lo, hi);
                            }
                        }
                    }
                    nx = (nx * 1000.0).round() / 1000.0;
                    ny = (ny * 1000.0).round() / 1000.0;
                    if let Some(pt) = pts.get_mut(idx) {
                        if (pt.0 - nx).abs() > 0.0005 || (pt.1 - ny).abs() > 0.0005 {
                            *pt = (nx, ny);
                            let _ = self.editor.set_param_live(
                                node_id,
                                param_name,
                                json!(encode_xy_points(&pts)),
                            );
                            self.param_text_buffers
                                .remove(&format!("text:{node_id}:{param_name}"));
                        }
                    }
                }
            }
        } else if self.curve_drag.take().is_some() {
            if let Some((key, before)) = self.param_drag_before.take() {
                if key.0 == format!("curvepts:{node_id}") && key.1 == param_name {
                    self.editor.commit_snapshot(before);
                    self.status = format!("Edited {node_id}.{param_name}");
                }
            }
        }
    }

    /// Interactive curve or point-list editor used by the node inspector (v3.6.0).
    /// Drag points, double-click to add, right-click or Delete to remove, Shift snaps to
    /// 0.1, arrow keys nudge the selected point, Reset and a presets menu edit the value.
    /// Text entry below the canvas stays available for exact values and invalid text is
    /// shown as an inline error without changing the last valid project value.
    #[allow(clippy::too_many_arguments)]
    fn curve_points_editor_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        param_name: &str,
        raw: &BTreeMap<String, Json>,
        default_text: &str,
        is_path: bool,
        allow_presets: bool,
        size: f32,
    ) {
        let p = primer::pal(ui);
        let key = format!("text:{node_id}:{param_name}");
        let current = raw
            .get(param_name)
            .and_then(|v| v.as_str())
            .unwrap_or(default_text)
            .to_string();
        self.param_text_buffers
            .entry(key.clone())
            .or_insert_with(|| current.clone());
        let text = self
            .param_text_buffers
            .get(&key)
            .cloned()
            .unwrap_or_else(|| current.clone());
        let parsed = editor_parse_points(&text);
        let point_count = text
            .split(';')
            .filter(|part| !part.trim().is_empty())
            .count();
        if is_path {
            primer::caption(
                ui,
                "Drag path control points in tile space. Double-click adds a point; right-click or Delete removes it; Shift snaps to 0.1.",
            );
        } else {
            primer::caption(
                ui,
                "Drag curve points (x = input, y = output). Double-click adds a point; right-click or Delete removes it; Shift snaps to 0.1.",
            );
        }
        ui.add_space(4.0);
        let mut pts: Vec<(f32, f32)> = parsed.clone().unwrap_or_default();
        let valid = parsed.is_ok() && pts.len() >= 2;
        ui.horizontal_wrapped(|ui| {
            let add_enabled = valid;
            if primer::small_button_icon_enabled(ui, add_enabled, "Add point", "plus-16")
                .on_hover_text("Add a point in the widest gap of the curve")
                .clicked()
            {
                let mut best = (0usize, -1.0f32);
                for i in 0..pts.len().saturating_sub(1) {
                    let d = pts[i + 1].0 - pts[i].0;
                    if d > best.1 {
                        best = (i, d);
                    }
                }
                let i = best.0;
                let xm = ((pts[i].0 + pts[i + 1].0) * 0.5 * 1000.0).round() / 1000.0;
                if xm > pts[i].0 && xm < pts[i + 1].0 {
                    let curve_pts: Vec<[f32; 2]> = pts.iter().map(|(x, y)| [*x, *y]).collect();
                    let ym = if is_path {
                        (pts[i].1 + pts[i + 1].1) * 0.5
                    } else {
                        glaze_core::color::sample_curve(&curve_pts, xm)
                    };
                    pts.insert(i + 1, (xm, (ym * 1000.0).round() / 1000.0));
                    self.curve_point_sel = Some(i + 1);
                    self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
                    return;
                }
            }
            let can_remove = pts.len() > 2 && self.curve_point_sel.is_some();
            if primer::small_button_icon_enabled(ui, can_remove, "Remove point", "trash-16")
                .on_hover_text("Remove the selected control point (right-click or Delete also removes)")
                .clicked()
            {
                if let Some(idx) = self.curve_point_sel.filter(|i| *i < pts.len()) {
                    if pts.len() > 2 {
                        pts.remove(idx);
                        self.curve_point_sel = Some(idx.min(pts.len() - 1));
                        self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
                        return;
                    }
                }
            }
            if primer::small_button_icon(ui, "Reset", "sync-16")
                .on_hover_text("Reset to the declared default points")
                .clicked()
            {
                self.param_text_buffers.remove(&key);
                self.param_text_before.remove(&key);
                self.curve_error = None;
                self.curve_point_sel = None;
                self.apply_curve_points(node_id, param_name, default_text.to_string());
                return;
            }
            if allow_presets {
                ui.menu_button("Presets", |ui| {
                    for (label, preset_text) in CURVE_PRESETS {
                        if ui.button(*label).clicked() {
                            ui.close_menu();
                            self.param_text_buffers.remove(&key);
                            self.param_text_before.remove(&key);
                            self.curve_error = None;
                            self.curve_point_sel = None;
                            self.apply_curve_points(node_id, param_name, (*preset_text).to_string());
                        }
                    }
                });
            }
        });
        if !valid {
            let msg = parsed.err().unwrap_or_else(|| {
                "The curve needs at least two x,y points, for example 0,0;1,1".to_string()
            });
            if point_count < 2 && (text.trim().is_empty() || !msg.contains("index")) {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    &format!(
                        "Empty curve: {msg}. Double-click the canvas after adding two points, pick a preset, or type values below."
                    ),
                );
            } else {
                primer::notice(
                    ui,
                    primer::NoticeKind::Danger,
                    &format!("Curve text is invalid: {msg}. Fix the text below or press Reset."),
                );
            }
            ui.add_space(4.0);
            self.curve_values_text_ui(ui, node_id, param_name, &key);
            return;
        }
        ui.add_space(4.0);
        let (resp, painter) =
            ui.allocate_painter(egui::vec2(size, size), egui::Sense::click_and_drag());
        let rect = resp.rect;
        painter.rect_filled(rect, 6.0, p.bg_muted);
        painter.rect_stroke(rect, 6.0, egui::Stroke::new(1.0_f32, p.border_muted));
        for i in 1..10 {
            let f = i as f32 / 10.0;
            let x = rect.left() + rect.width() * f;
            let y = rect.top() + rect.height() * f;
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
            painter.line_segment(
                [egui::pos2(rect.left(), y), egui::pos2(rect.right(), y)],
                egui::Stroke::new(1.0_f32, p.border_muted),
            );
        }
        let to_screen = |x: f32, y: f32| {
            let yy = if is_path { y } else { 1.0 - y };
            egui::pos2(
                rect.left() + x.clamp(0.0, 1.0) * rect.width(),
                rect.top() + yy.clamp(0.0, 1.0) * rect.height(),
            )
        };
        if !is_path {
            for pair in pts.windows(2) {
                painter.line_segment(
                    [
                        to_screen(pair[0].0, pair[0].1),
                        to_screen(pair[1].0, pair[1].1),
                    ],
                    egui::Stroke::new(1.0_f32, p.border_default),
                );
            }
        }
        let line_pts: Vec<(f32, f32)> = if is_path {
            sample_editor_path(&pts)
        } else {
            let cpts: Vec<[f32; 2]> = pts.iter().map(|(x, y)| [*x, *y]).collect();
            (0..=64)
                .map(|i| {
                    let x = i as f32 / 64.0;
                    (x, glaze_core::color::sample_curve(&cpts, x))
                })
                .collect()
        };
        for pair in line_pts.windows(2) {
            painter.line_segment(
                [
                    to_screen(pair[0].0, pair[0].1),
                    to_screen(pair[1].0, pair[1].1),
                ],
                egui::Stroke::new(2.5_f32, p.fg_accent),
            );
        }
        for (i, (x, y)) in pts.iter().enumerate() {
            let pos = to_screen(*x, *y);
            let active = self.curve_drag == Some((0, i)) || self.curve_point_sel == Some(i);
            painter.circle_filled(
                pos,
                if active { 6.0 } else { 4.5 },
                if active { p.fg_accent } else { p.bg_default },
            );
            painter.circle_stroke(pos, 4.5, egui::Stroke::new(1.5_f32, p.fg_accent));
        }
        let pointer = ui.input(|i| i.pointer.interact_pos());
        let down = ui.input(|i| i.pointer.primary_down());
        let shift = ui.input(|i| i.modifiers.shift);
        if resp.is_pointer_button_down_on() || resp.clicked() {
            resp.request_focus();
        }
        let nearest = |pos: egui::Pos2| -> Option<(f32, usize)> {
            let mut best: Option<(f32, usize)> = None;
            for (i, (x, y)) in pts.iter().enumerate() {
                let d = to_screen(*x, *y).distance(pos);
                if d <= 16.0 && best.map(|b| d < b.0).unwrap_or(true) {
                    best = Some((d, i));
                }
            }
            best
        };
        // Right-click removes the point under the pointer.
        if resp.secondary_clicked() {
            if let Some(pos) = pointer {
                if let Some((_, idx)) = nearest(pos) {
                    if pts.len() > 2 {
                        pts.remove(idx);
                        self.curve_point_sel = Some(idx.min(pts.len() - 1));
                        self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
                        return;
                    } else {
                        self.status = "A curve needs at least two points".to_string();
                    }
                }
            }
        }
        // Double-click adds a point at the clicked position.
        if resp.double_clicked() {
            if let Some(pos) = pointer.filter(|pos| rect.contains(*pos)) {
                if nearest(pos).is_none() {
                    let px = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let py = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    let (mut nx, mut ny) = if is_path { (px, py) } else { (px, 1.0 - py) };
                    if shift {
                        nx = snap_curve_value(nx);
                        ny = snap_curve_value(ny);
                    }
                    nx = (nx * 1000.0).round() / 1000.0;
                    ny = (ny * 1000.0).round() / 1000.0;
                    let insert_at = pts
                        .iter()
                        .position(|(x, _)| *x > nx)
                        .unwrap_or(pts.len());
                    if insert_at > 0 && insert_at < pts.len() {
                        let lo = pts[insert_at - 1].0 + 0.001;
                        let hi = pts[insert_at].0 - 0.001;
                        if lo <= hi {
                            nx = nx.clamp(lo, hi);
                            pts.insert(insert_at, (nx, ny.clamp(0.0, 1.0)));
                            self.curve_point_sel = Some(insert_at);
                            self.apply_curve_points(
                                node_id,
                                param_name,
                                encode_xy_points(&pts),
                            );
                            return;
                        }
                    }
                }
            }
        }
        // Delete and arrow keys operate on the focused point while the canvas has focus.
        if resp.has_focus() && self.curve_drag.is_none() {
            let delete = ui.input(|i| i.key_pressed(egui::Key::Delete));
            if delete {
                if let Some(idx) = self.curve_point_sel.filter(|i| *i < pts.len()) {
                    if pts.len() > 2 {
                        pts.remove(idx);
                        self.curve_point_sel = Some(idx.min(pts.len() - 1));
                        self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
                        return;
                    } else {
                        self.status = "A curve needs at least two points".to_string();
                    }
                }
            }
            if let Some(idx) = self.curve_point_sel.filter(|i| *i < pts.len()) {
                let step = if shift { 0.1 } else { 0.01 };
                let (mut dx, mut dy) = (0.0_f32, 0.0_f32);
                ui.input(|i| {
                    if i.key_pressed(egui::Key::ArrowLeft) {
                        dx -= step;
                    }
                    if i.key_pressed(egui::Key::ArrowRight) {
                        dx += step;
                    }
                    if i.key_pressed(egui::Key::ArrowUp) {
                        dy += step;
                    }
                    if i.key_pressed(egui::Key::ArrowDown) {
                        dy -= step;
                    }
                });
                if dx != 0.0 || dy != 0.0 {
                    let (old_x, old_y) = pts[idx];
                    let mut nx = old_x + dx;
                    if shift {
                        nx = snap_curve_value(nx);
                    }
                    nx = rounded_ordered_x(&pts, idx, nx);
                    let ny = ((old_y + dy).clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
                    pts[idx] = (nx, ny);
                    self.apply_curve_points(node_id, param_name, encode_xy_points(&pts));
                    return;
                }
            }
        }
        if resp.is_pointer_button_down_on() && down {
            if let Some(pos) = pointer {
                if self.curve_drag.is_none() {
                    if let Some((_, i)) = nearest(pos) {
                        self.curve_drag = Some((0, i));
                        self.curve_point_sel = Some(i);
                        resp.request_focus();
                        self.param_drag_before = Some((
                            (format!("curvepts:{node_id}"), param_name.to_string()),
                            self.editor.project().clone(),
                        ));
                    }
                }
                if let Some((_, idx)) = self.curve_drag {
                    let px = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                    let py = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);
                    let (mut nx, mut ny) = if is_path { (px, py) } else { (px, 1.0 - py) };
                    if shift {
                        nx = snap_curve_value(nx);
                        ny = snap_curve_value(ny);
                    }
                    nx = rounded_ordered_x(&pts, idx, nx);
                    ny = ((ny.clamp(0.0, 1.0)) * 1000.0).round() / 1000.0;
                    if let Some(pt) = pts.get_mut(idx) {
                        if (pt.0 - nx).abs() > 0.0005 || (pt.1 - ny).abs() > 0.0005 {
                            *pt = (nx, ny);
                            let _ = self.editor.set_param_live(
                                node_id,
                                param_name,
                                json!(encode_xy_points(&pts)),
                            );
                            self.param_text_buffers.remove(&key);
                        }
                    }
                }
            }
        } else if self.curve_drag.take().is_some() {
            if let Some((before_key, before)) = self.param_drag_before.take() {
                if before_key.0 == format!("curvepts:{node_id}") && before_key.1 == param_name {
                    self.editor.commit_snapshot(before);
                    self.status = format!("Edited {node_id}.{param_name}");
                }
            }
        }
        ui.add_space(4.0);
        let selected_note = match self.curve_point_sel.filter(|i| *i < pts.len()) {
            Some(i) => format!(
                "Point {} selected at x={:.3}, y={:.3}. Arrow keys nudge it; Shift+arrows nudge by 0.1.",
                i, pts[i].0, pts[i].1
            ),
            None => "Click a point to select it; arrow keys nudge the selected point.".to_string(),
        };
        primer::caption(ui, selected_note);
        ui.add_space(2.0);
        self.curve_values_text_ui(ui, node_id, param_name, &key);
    }

    fn curve_values_text_ui(
        &mut self,
        ui: &mut Ui,
        node_id: &str,
        param_name: &str,
        key: &str,
    ) {
        let p = primer::pal(ui);
        let mut buf = self.param_text_buffers.get(key).cloned().unwrap_or_default();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Values").small().color(p.fg_muted));
            let resp = primer::text_edit(ui, &mut buf, "0,0;0.5,0.5;1,1", 200.0)
                .on_hover_text("Exact x,y points separated by semicolons");
            self.param_text_buffers.insert(key.to_string(), buf.clone());
            if resp.changed() {
                self.param_text_before
                    .entry(key.to_string())
                    .or_insert_with(|| self.editor.project().clone());
                match self
                    .editor
                    .set_param_live(node_id, param_name, json!(buf.clone()))
                {
                    Ok(()) => {
                        self.curve_error = None;
                    }
                    Err(e) => {
                        self.curve_error = Some(e.one_line());
                    }
                }
            }
            if resp.lost_focus() {
                if let Some(before) = self.param_text_before.remove(key) {
                    self.editor.commit_snapshot(before);
                }
            }
        });
        if let Some(err) = self.curve_error.clone() {
            if editor_parse_points(&buf).is_err() {
                primer::caption(ui, format!("Not applied: {err}"));
            }
        }
    }

    fn curves_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let project = self.editor.project().clone();
        let node = self
            .editor
            .selected()
            .and_then(|id| project.node(id).cloned())
            .filter(|n| curve_editor_param(&n.node_type).is_some())
            .or_else(|| {
                project
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "curve_gradient")
                    .or_else(|| {
                        project
                            .nodes
                            .iter()
                            .find(|n| curve_editor_param(&n.node_type).is_some())
                    })
                    .cloned()
            });
        let Some(node) = node else {
            primer::muted(
                ui,
                "Add a curve_gradient, spline_warp or shape_path node to edit its curve or path here.",
            );
            return;
        };
        let (param_name, is_path) = curve_editor_param(&node.node_type).unwrap();
        let spec = node_spec(&node.node_type).unwrap();
        let default_text = spec
            .params
            .iter()
            .find(|pp| pp.name == param_name)
            .and_then(|pp| match pp.kind {
                ParamKind::Text { default } => Some(default),
                _ => None,
            })
            .unwrap_or("");
        let total = ui.available_width();
        let editor_w = (total * 0.5).clamp(360.0, 560.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(editor_w);
                egui::Frame::none()
                    .fill(p.bg_default)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(18.0, 18.0),
                                egui::Sense::hover(),
                            );
                            primer::paint_icon(ui.painter(), rect, "pencil-16", p.fg_muted);
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(if is_path {
                                    "Path editor"
                                } else {
                                    "Curve editor"
                                })
                                .font(primer::semibold_font(primer::TEXT_MD))
                                .color(p.fg_default),
                            );
                            primer::badge(
                                ui,
                                &format!("{}.{}", node.id, param_name),
                                p.fg_accent,
                                p.bg_accent_muted,
                            );
                            primer::badge(ui, &node.node_type, p.fg_muted, p.bg_neutral_muted);
                        });
                        ui.add_space(6.0);
                        let size = (editor_w - 60.0).clamp(240.0, 440.0);
                        self.curve_points_editor_ui(
                            ui,
                            &node.id,
                            param_name,
                            &node.params,
                            default_text,
                            is_path,
                            true,
                            size,
                        );
                    });
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width((total - editor_w - 8.0).max(240.0));
                egui::Frame::none()
                    .fill(p.bg_default)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(18.0, 18.0),
                                egui::Sense::hover(),
                            );
                            primer::paint_icon(ui.painter(), rect, "image-16", p.fg_muted);
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new("Live preview")
                                    .font(primer::semibold_font(primer::TEXT_MD))
                                    .color(p.fg_default),
                            );
                            primer::badge(
                                ui,
                                &format!("{} px", self.preview.eval_res.max(1)),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                        });
                        ui.add_space(6.0);
                        if let Some(tex) = &self.preview.tiled {
                            let side = (ui.available_width() - 8.0)
                                .min(ui.available_height() - 48.0)
                                .clamp(160.0, 380.0);
                            primer::card(ui)
                                .inner_margin(egui::Margin::same(4.0))
                                .show(ui, |ui| {
                                    ui.add(egui::Image::new((tex.id(), egui::vec2(side, side))));
                                });
                        } else {
                            primer::muted(
                                ui,
                                "The tiled map appears after the graph evaluates.",
                            );
                        }
                        ui.add_space(4.0);
                        primer::caption(
                            ui,
                            format!(
                                "Node '{}' ({}) drives this preview; change the curve to update colour, warp and shape placement.",
                                node.id, node.node_type
                            ),
                        );
                    });
            });
        });
        let _ = ctx;
    }

    fn settings_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "gear-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Appearance")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Settings").clicked() {
                    self.show_settings = false;
                }
            });
        });
        primer::caption(
            ui,
            "Glaze uses the GitHub Primer design system. Follow the system setting or pick a theme for this device.",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (mode, icon, label) in [
                (ThemeMode::System, "device-desktop-16", "System"),
                (ThemeMode::Light, "sun-16", "Light"),
                (ThemeMode::Dark, "moon-16", "Dark"),
            ] {
                let selected = self.settings.theme == mode;
                if primer::tab(ui, selected, label, icon).clicked() {
                    self.settings.theme = mode;
                    let mut save_note = String::new();
                    if !self.options.automated() {
                        if let Err(e) = primer::save_settings(&self.settings) {
                            save_note = format!(" · settings not saved: {e}");
                        }
                    }
                    let resolved = mode.resolve(primer::system_is_dark(ctx));
                    primer::apply(ctx, resolved);
                    self.active_theme = resolved;
                    self.status = format!(
                        "Appearance: {} (resolved {}){}",
                        mode.as_str(),
                        resolved.as_str(),
                        save_note
                    );
                }
            }
        });
        ui.add_space(8.0);
        let resolved = self.settings.theme.resolve(primer::system_is_dark(ctx));
        primer::card(ui).show(ui, |ui| {
            ui.horizontal(|ui| {
                primer::badge(
                    ui,
                    resolved.as_str(),
                    if resolved.is_dark() { p.fg_done } else { p.fg_attention },
                    if resolved.is_dark() { p.bg_done_muted } else { p.bg_attention_muted },
                );
                ui.label(
                    RichText::new(format!(
                        "{} mode",
                        if resolved.is_dark() { "Dark" } else { "Light" }
                    ))
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
                );
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                for (label, fill, border) in [
                    ("Canvas", p.bg_default, p.border_default),
                    ("Muted", p.bg_muted, p.border_default),
                    ("Accent", p.bg_accent_emphasis, p.bg_accent_emphasis),
                    ("Success", p.bg_success_emphasis, p.bg_success_emphasis),
                    ("Danger", p.bg_danger_emphasis, p.bg_danger_emphasis),
                ] {
                    let (swatch, _) = ui.allocate_exact_size(egui::vec2(54.0, 32.0), egui::Sense::hover());
                    ui.painter().rect_filled(swatch, egui::Rounding::same(primer::RADIUS_SMALL), fill);
                    ui.painter().rect_stroke(swatch, egui::Rounding::same(primer::RADIUS_SMALL), egui::Stroke::new(1.0_f32, border));
                    let _ = label;
                }
            });
            ui.add_space(8.0);
            primer::caption(
                ui,
                "Primer functional colour roles, type scale, 4 px spacing scale and border radii. Octicons come from @primer/octicons.",
            );
        });
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Evaluation")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
        });
        primer::caption(
            ui,
            "Choose how material maps are evaluated. Auto uses the GPU compute path only when a hardware compute adapter exists and every node is GPU-supported; CPU is always available and is the reference path.",
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            for (device, icon, label) in [
                (EvalDevice::Auto, "sync-16", "Auto"),
                (EvalDevice::Cpu, "cpu-16", "CPU"),
                (EvalDevice::Gpu, "project-16", "GPU"),
            ] {
                let selected = self.settings.eval_device == device;
                if primer::tab(ui, selected, label, icon).clicked() && !selected {
                    self.settings.eval_device = device;
                    let mut save_note = String::new();
                    if !self.options.automated() {
                        if let Err(e) = primer::save_settings(&self.settings) {
                            save_note = format!(" · settings not saved: {e}");
                        }
                    }
                    self.preview.key = None;
                    self.preview3d.applied_key = None;
                    self.status = format!("Evaluation device: {}{}", device.as_str(), save_note);
                }
            }
        });
        ui.add_space(8.0);
        primer::card(ui).show(ui, |ui| {
            let (badge, detail) = match self.settings.eval_device {
                EvalDevice::Auto => (
                    "Auto",
                    "GPU compute when a hardware adapter and GPU-supported nodes are available; CPU otherwise.",
                ),
                EvalDevice::Cpu => (
                    "CPU",
                    "Always evaluate on the CPU. This is the reference path and the default fallback.",
                ),
                EvalDevice::Gpu => (
                    "GPU",
                    "Prefer the wgpu compute path. A software adapter is accepted and labelled; unsupported graphs fall back to CPU with a reason.",
                ),
            };
            ui.horizontal(|ui| {
                primer::badge(ui, badge, p.fg_accent, p.bg_muted);
                ui.label(RichText::new(detail).small().color(p.fg_default));
            });
            ui.add_space(4.0);
            primer::caption(
                ui,
                "The evaluation device applies to the preview, 3D preview, mesh export and map export. CLI: --device auto|cpu|gpu or GLAZE_EVAL_DEVICE.",
            );
        });
        ui.add_space(12.0);
        let threads_top = ui.cursor().min.y;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Threads and incremental cache")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("CPU threads").small().color(p.fg_muted));
            let choices: &[usize] = &[0, 1, 2, 4, 8];
            for &choice in choices {
                let selected = self.settings.threads == choice;
                let label = if choice == 0 {
                    "Default".to_string()
                } else {
                    choice.to_string()
                };
                if primer::tab(ui, selected, &label, "cpu-16").clicked() && !selected {
                    self.settings.threads = choice;
                    glaze_core::eval::set_threads_override(if choice == 0 {
                        None
                    } else {
                        Some(choice)
                    });
                    let mut save_note = String::new();
                    if !self.options.automated() {
                        if let Err(e) = primer::save_settings(&self.settings) {
                            save_note = format!(" · settings not saved: {e}");
                        }
                    }
                    self.preview.key = None;
                    self.status = format!(
                        "CPU threads: {} ({} active){}",
                        label,
                        glaze_core::eval::default_eval_threads(),
                        save_note
                    );
                }
            }
            primer::badge(
                ui,
                &format!("{} active", glaze_core::eval::default_eval_threads()),
                p.fg_accent,
                p.bg_accent_muted,
            );
        });
        primer::caption(
            ui,
            format!(
                "Default uses GLAZE_THREADS, then all CPU threads ({} on this machine). CLI: --threads N.",
                std::thread::available_parallelism()
                    .map(|n| n.get())
                    .unwrap_or(1)
            ),
        );
        ui.add_space(8.0);
        let last_cache = glaze_core::eval_cache::last_stats();
        primer::card(ui).show(ui, |ui| {
            match glaze_core::eval_cache::incremental_cache_info() {
                Ok(info) => {
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(
                            ui,
                            &format!(
                                "{} cached node output set{}",
                                info.files,
                                if info.files == 1 { "" } else { "s" }
                            ),
                            p.fg_accent,
                            p.bg_accent_muted,
                        );
                        primer::badge(
                            ui,
                            &format!(
                                "{:.1} / {:.0} MiB used",
                                info.bytes as f64 / (1024.0 * 1024.0),
                                info.max_mb
                            ),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                        primer::badge(
                            ui,
                            if info.exists { "folder ready" } else { "folder not created" },
                            if info.exists { p.fg_success } else { p.fg_muted },
                            if info.exists { p.bg_success_muted } else { p.bg_neutral_muted },
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!(
                            "Cache folder: {} · cap {:.0} MiB",
                            info.dir,
                            info.max_bytes as f64 / (1024.0 * 1024.0)
                        ))
                        .small()
                        .color(p.fg_default),
                    );
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(
                            ui,
                            &format!("hits {}", last_cache.hits),
                            p.fg_success,
                            p.bg_success_muted,
                        );
                        primer::badge(
                            ui,
                            &format!("misses {}", last_cache.misses),
                            p.fg_attention,
                            p.bg_attention_muted,
                        );
                        primer::badge(
                            ui,
                            &format!("load {:.1} ms", last_cache.hit_ms),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                        primer::badge(
                            ui,
                            &format!("store {:.1} ms", last_cache.store_ms),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                        primer::badge(
                            ui,
                            &format!("{} thread(s) used", glaze_core::eval::default_eval_threads()),
                            p.fg_accent,
                            p.bg_accent_muted,
                        );
                    });
                    ui.add_space(4.0);
                    if primer::button_with_icon(ui, "Clear cache", "trash-16").clicked() {
                        match glaze_core::eval_cache::clear_incremental_cache() {
                            Ok(cleared) => {
                                self.status = format!(
                                    "Incremental cache cleared: {} file(s), {:.1} MiB removed from {}",
                                    cleared.files_removed,
                                    cleared.bytes_removed as f64 / (1024.0 * 1024.0),
                                    cleared.dir
                                );
                            }
                            Err(e) => {
                                self.status = format!("Incremental cache clear failed: {}", e.one_line());
                            }
                        }
                    }
                }
                Err(e) => {
                    primer::notice(
                        ui,
                        primer::NoticeKind::Danger,
                        &format!("Incremental cache info failed: {}", e.one_line()),
                    );
                }
            }
        });
        if self.options.settings_threads {
            let bottom = ui.cursor().min.y;
            let rect = egui::Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), threads_top),
                egui::pos2(ui.max_rect().right(), bottom),
            );
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "cpu-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Memory-aware evaluation")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
        });
        primer::caption(
            ui,
            "At 2048 px and above CPU renders use streaming+tiled mode (GLAZE_EVAL_STREAMING=1 forces it, 0 keeps the single pass): intermediate node outputs are released after their last consumer, each material subgraph is evaluated alone and spilled to temporary row files, and final maps plus preview_tiled.png are encoded from streamed rows with no whole final f32 map buffers. Maps are byte-identical to the single pass.",
        );
        ui.add_space(8.0);
        primer::card(ui).show(ui, |ui| {
            ui.horizontal(|ui| {
                primer::badge(ui, "Streaming+tiled", p.fg_accent, p.bg_muted);
                primer::caption(
                    ui,
                    "threshold 2048 px · 4096 px supported · memory report in CLI render, export, preset and eval",
                );
            });
            ui.add_space(4.0);
            let rss = match glaze_core::eval::process_peak_rss_kb() {
                Some(kb) => format!("{:.1} MiB process high-water RSS", kb as f64 / 1024.0),
                None => "process high-water RSS is not available on this platform".to_string(),
            };
            primer::caption(ui, format!("Current {rss}."));
        });
        ui.add_space(8.0);
        let spill_top = ui.cursor().min.y;
        primer::card(ui).show(ui, |ui| {
            ui.horizontal(|ui| {
                primer::badge(ui, "Spill folder", p.fg_accent, p.bg_muted);
                primer::caption(
                    ui,
                    "streamed rows spill here at 2048 px and above · cleaned on drop and error",
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Folder").small().color(p.fg_muted));
                let mut text = self.settings.spill_dir.clone();
                let changed = primer::text_edit(ui, &mut text, "settings-spill-dir", 300.0).changed();
                if primer::button_with_icon(ui, "Browse", "file-directory-16").clicked() {
                    let start = if text.trim().is_empty() {
                        std::env::temp_dir()
                    } else {
                        PathBuf::from(text.trim())
                    };
                    if let Some(picked) = rfd::FileDialog::new()
                        .set_directory(&start)
                        .pick_folder()
                    {
                        text = picked.display().to_string();
                        self.settings.spill_dir = text.clone();
                        if let Err(e) = glaze_core::stream_maps::check_spill_dir(&picked) {
                            self.status = format!("Spill folder: {}", e.one_line());
                        } else {
                            glaze_core::stream_maps::set_spill_dir_override(Some(picked));
                            if !self.options.automated() {
                                let _ = primer::save_settings(&self.settings);
                            }
                            self.status = format!(
                                "Spill folder: {}",
                                glaze_core::stream_maps::spill_root().display()
                            );
                        }
                    }
                }
                if primer::button_with_icon(ui, "Default", "sync-16").clicked() {
                    self.settings.spill_dir.clear();
                    glaze_core::stream_maps::set_spill_dir_override(None);
                    if !self.options.automated() {
                        let _ = primer::save_settings(&self.settings);
                    }
                    self.status = format!(
                        "Spill folder: default ({})",
                        glaze_core::stream_maps::spill_root().display()
                    );
                }
                if changed {
                    let trimmed = text.trim().to_string();
                    if trimmed.is_empty() {
                        self.settings.spill_dir.clear();
                        glaze_core::stream_maps::set_spill_dir_override(None);
                        if !self.options.automated() {
                            let _ = primer::save_settings(&self.settings);
                        }
                    } else {
                        let path = PathBuf::from(&trimmed);
                        if path.exists() && !path.is_dir() {
                            // Refuse a path that is a file and keep the active setting.
                            self.status = format!(
                                "Spill folder refused: '{}' is a file; choose a folder or press Default",
                                path.display()
                            );
                        } else {
                            self.settings.spill_dir = trimmed;
                            glaze_core::stream_maps::set_spill_dir_override(Some(path));
                            if !self.options.automated() {
                                let _ = primer::save_settings(&self.settings);
                            }
                        }
                    }
                }
            });
            let typed = PathBuf::from(self.settings.spill_dir.trim());
            if !self.settings.spill_dir.trim().is_empty() && typed.exists() && !typed.is_dir() {
                primer::notice(
                    ui,
                    primer::NoticeKind::Danger,
                    &format!(
                        "Spill directory check refused '{}': it is a file. Press Default or Browse to pick a folder.",
                        typed.display()
                    ),
                );
            }
            let resolved = glaze_core::stream_maps::spill_root();
            primer::caption(
                ui,
                format!(
                    "Active spill root: {} · checked before each streamed run; each run uses a unique glaze-stream-* subfolder that is removed on drop and on error. CLI: --spill-dir DIR; env: GLAZE_SPILL_DIR.",
                    resolved.display()
                ),
            );
            let (written, peak) = glaze_core::stream_maps::last_spill_stats();
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                primer::badge(
                    ui,
                    &format!("written {:.1} MiB", written as f64 / (1024.0 * 1024.0)),
                    p.fg_accent,
                    p.bg_accent_muted,
                );
                primer::badge(
                    ui,
                    &format!("peak spill {:.1} MiB", peak as f64 / (1024.0 * 1024.0)),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
                primer::caption(ui, "last streamed evaluation in this window · MemoryReport spill_bytes_written and peak_spill_bytes");
            });
        });
        let spill_bottom = ui.cursor().min.y;
        ui.add_space(12.0);
        let cache_top = ui.cursor().min.y;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Image decode cache")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
        });
        primer::caption(
            ui,
            "Image nodes keep decoded pixels in a size-capped on-disk cache keyed by the SHA-256 of the file content. Clear it at any time; the next evaluation decodes again. CLI: glaze cache info|clear; env: GLAZE_IMAGE_CACHE_DIR, GLAZE_IMAGE_CACHE_MAX_MB.",
        );
        ui.add_space(8.0);
        match glaze_core::image_cache::image_cache_info() {
            Ok(info) => {
                primer::card(ui).show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(
                            ui,
                            &format!("{} entr{}", info.files, if info.files == 1 { "y" } else { "ies" }),
                            p.fg_accent,
                            p.bg_accent_muted,
                        );
                        primer::badge(
                            ui,
                            &format!(
                                "{:.1} / {:.0} MiB used",
                                info.bytes as f64 / (1024.0 * 1024.0),
                                info.max_mb
                            ),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                        primer::badge(
                            ui,
                            if info.exists { "folder ready" } else { "folder not created" },
                            if info.exists { p.fg_success } else { p.fg_muted },
                            if info.exists { p.bg_success_muted } else { p.bg_neutral_muted },
                        );
                    });
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("Cache folder: {}", info.dir))
                            .small()
                            .color(p.fg_default),
                    );
                    primer::caption(
                        ui,
                        format!(
                            "Current size {:.2} MiB ({}) · cap {:.0} MiB ({} bytes) · key SHA-256 of file content",
                            info.bytes as f64 / (1024.0 * 1024.0),
                            info.bytes,
                            info.max_bytes as f64 / (1024.0 * 1024.0),
                            info.max_bytes
                        ),
                    );
                    ui.add_space(6.0);
                    if primer::button_with_icon(ui, "Clear cache", "trash-16").clicked() {
                        match glaze_core::image_cache::clear_image_cache() {
                            Ok(cleared) => {
                                self.status = format!(
                                    "Image cache cleared: {} file(s), {:.1} MiB removed from {}",
                                    cleared.files_removed,
                                    cleared.bytes_removed as f64 / (1024.0 * 1024.0),
                                    cleared.dir
                                );
                            }
                            Err(e) => {
                                self.status = format!("Image cache clear failed: {}", e.one_line());
                            }
                        }
                    }
                });
            }
            Err(e) => {
                primer::notice(
                    ui,
                    primer::NoticeKind::Danger,
                    &format!("Image cache info failed: {}", e.one_line()),
                );
            }
        }
        if self.options.settings_cache {
            let bottom = ui.cursor().min.y;
            let rect = egui::Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), cache_top),
                egui::pos2(ui.max_rect().right(), bottom),
            );
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        if self.options.settings_spill {
            let rect = egui::Rect::from_min_max(
                egui::pos2(ui.max_rect().left(), spill_top),
                egui::pos2(ui.max_rect().right(), spill_bottom),
            );
            ui.scroll_to_rect(rect, Some(egui::Align::Center));
        }
        ui.add_space(8.0);
        if primer::button(ui, "Close").clicked() {
            self.show_settings = false;
        }
    }

    fn refresh_buffers(&mut self) {
        self.param_text_before.clear();
        self.param_drag_before = None;
        self.label_edit = None;
    }

    // ---- UI: layers ------------------------------------------------------------
    fn layers_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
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
            Flatten,
        }
        let project = self.editor.project().clone();
        let selected_layer = self.editor.selected_layer().map(|s| s.to_string());
        let mut action: Option<Act> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Layers")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::small_button_icon(ui, "Add layer", "plus-16")
                    .on_hover_text("Add a starter layer graph above the base material")
                    .clicked()
                {
                    action = Some(Act::Add);
                }
            });
        });
        ui.add_space(4.0);
        if primer::button_enabled(
            ui,
            !project.layers.is_empty(),
            "Flatten stack",
            Some("container-16"),
        )
        .on_hover_text("Merge every layer, mask, opacity and blend mode into plain wired layer_blend nodes and one material node (one undo step)")
        .clicked()
        {
            action = Some(Act::Flatten);
        }
        if let Some(notice) = self.flatten_notice.clone() {
            primer::notice(
                ui,
                if self.flatten_notice_error {
                    primer::NoticeKind::Danger
                } else {
                    primer::NoticeKind::Success
                },
                &notice,
            );
        }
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
                            .color(p.fg_muted),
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
                            .selectable_label(
                                selected,
                                RichText::new(label).small().color(if selected {
                                    p.fg_default
                                } else {
                                    p.fg_muted
                                }),
                            )
                            .on_hover_text(format!(
                                "material: {}\nmode: {}  opacity: {:.2}",
                                layer.material, layer.mode, layer.opacity
                            ))
                            .clicked()
                        {
                            action = Some(Act::Select(layer.id.clone()));
                        }
                        if primer::tiny_icon_button(
                            ui,
                            if layer.muted { "unmute-16" } else { "mute-16" },
                            if layer.muted {
                                "Unmute layer"
                            } else {
                                "Mute layer"
                            },
                        )
                        .clicked()
                        {
                            action = Some(Act::Mute(layer.id.clone(), !layer.muted));
                        }
                        if primer::tiny_icon_button(
                            ui,
                            if layer.solo {
                                "eye-closed-16"
                            } else {
                                "eye-16"
                            },
                            if layer.solo {
                                "Unsolo layer"
                            } else {
                                "Solo layer"
                            },
                        )
                        .clicked()
                        {
                            action = Some(Act::Solo(layer.id.clone(), !layer.solo));
                        }
                        if primer::tiny_icon_button_enabled(
                            ui,
                            idx > 0,
                            "arrow-down-16",
                            "Move layer down the stack",
                        )
                        .clicked()
                        {
                            action = Some(Act::Move(layer.id.clone(), idx - 1));
                        }
                        if primer::tiny_icon_button_enabled(
                            ui,
                            idx + 1 < project.layers.len(),
                            "arrow-up-16",
                            "Move layer up the stack",
                        )
                        .clicked()
                        {
                            action = Some(Act::Move(layer.id.clone(), idx + 1));
                        }
                        if primer::tiny_icon_button(
                            ui,
                            "trash-16",
                            "Delete layer and prune its exclusive nodes",
                        )
                        .clicked()
                        {
                            action = Some(Act::Remove(layer.id.clone()));
                        }
                    });
                }
            });
        if let Some(id) = selected_layer.as_deref() {
            if let Some(layer) = project.layer(id) {
                ui.add_space(4.0);
                ui.label(
                    RichText::new(format!("Selected layer: {}", layer.label()))
                        .small()
                        .color(p.fg_default),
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
                    ui.label(RichText::new("Name").small().color(p.fg_muted));
                    let resp = primer::text_edit(ui, &mut buf, &layer.id, 150.0);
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
                    ui.label(RichText::new("Blend mode").small().color(p.fg_muted));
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
                    ui.label(RichText::new("Opacity").small().color(p.fg_muted));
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
                    ui.label(RichText::new("Mask").small().color(p.fg_muted));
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
                    if primer::toggle(ui, &mut muted, "Mute") {
                        action = Some(Act::Mute(id.to_string(), muted));
                    }
                    if primer::toggle(ui, &mut solo, "Solo") {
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
            Some(Act::Flatten) => match self.editor.flatten_stack() {
                Ok(report) => {
                    self.preview_layers = None;
                    self.preview.key = None;
                    self.refresh_buffers();
                    self.canvas.request_fit();
                    let msg = format!(
                        "Flattened {} layer(s) ({} active) into plain nodes: {} -> {} nodes, {} -> {} connections ({} pruned). Undo restores the stack.",
                        report.layer_count,
                        report.active_layers,
                        report.nodes_before,
                        report.nodes_after,
                        report.connections_before,
                        report.connections_after,
                        report.nodes_pruned
                    );
                    self.flatten_notice = Some(msg.clone());
                    self.flatten_notice_error = false;
                    self.status = msg;
                }
                Err(e) => {
                    let msg = format!("Cannot flatten stack: {}", e.one_line());
                    self.flatten_notice = Some(msg.clone());
                    self.flatten_notice_error = true;
                    self.status = msg;
                }
            },
            None => {}
        }
    }

    // ---- UI: palette -----------------------------------------------------------
    fn palette_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        primer::panel_header(ui, "checklist-16", "Nodes");
        ui.add_space(4.0);
        let width = ui.available_width();
        primer::text_edit(ui, &mut self.palette_search, "Search nodes...", width);
        ui.add_space(4.0);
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
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new(spec.category.as_str().to_ascii_uppercase())
                                .font(primer::semibold_font(primer::TEXT_XS))
                                .color(primer::category_color(&p, spec.category)),
                        );
                    }
                    let resp = primer::list_button(ui, spec.id, true)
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
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(format!("{} · PLUGIN-SUPPLIED", cat.as_str().to_ascii_uppercase()))
                                    .font(primer::semibold_font(primer::TEXT_XS))
                                    .color(primer::category_color(&p, *cat)),
                            );
                        }
                        let resp = primer::list_button(ui, &format!("{id}  [plugin]"), true)
                            .on_hover_text(format!(
                                "{display} (plugin-supplied by {plugin_id})\n\n{desc}\n\nClick to add to the canvas."
                            ));
                        if resp.clicked() {
                            to_add = Some(id.clone());
                        }
                    }
                }
                if last_cat.is_none() && plugin_nodes.is_empty() {
                    primer::muted(ui, "No nodes match the search.");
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

    // ---- UI: channels panel ----------------------------------------------------
    fn channels_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Channels")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::badge(
                    ui,
                    &format!("{} / 5", self.preview.channels.len()),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
        });
        ui.add_space(4.0);
        if self.preview.channels.is_empty() {
            primer::muted(
                ui,
                "Channel thumbnails appear when the graph evaluates: base colour, roughness, metallic, height and normal.",
            );
            return;
        }
        let mut pick: Option<String> = None;
        for ch in &self.preview.channels {
            let card = primer::card(ui)
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::Image::new((ch.texture.id(), egui::vec2(40.0, 40.0))));
                        ui.add_space(4.0);
                        ui.vertical(|ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(ch.label)
                                        .font(primer::medium_font(primer::TEXT_SM))
                                        .color(p.fg_default),
                                );
                                if ch.explicit {
                                    primer::badge(
                                        ui,
                                        "Channel node",
                                        p.fg_accent,
                                        p.bg_accent_muted,
                                    );
                                }
                            });
                            ui.add(
                                egui::Label::new(
                                    RichText::new(ch.source.clone()).small().color(p.fg_muted),
                                )
                                .truncate(),
                            );
                        });
                    });
                });
            let resp = card
                .response
                .interact(egui::Sense::click())
                .on_hover_text(format!(
                    "{} - source: {}. Click to show this channel in the 2x2 tiled preview.",
                    ch.label, ch.source
                ));
            if resp.clicked() {
                pick = Some(ch.name.clone());
            }
            ui.add_space(4.0);
        }
        if let Some(name) = pick {
            let key = if name == "basecolor" {
                "basecolor"
            } else {
                name.as_str()
            };
            if let Some(idx) = MAP_KEYS.iter().position(|k| *k == key) {
                self.preview_map = idx;
                self.preview.key = None;
            }
        }
    }

    /// Export the displaced mesh for the current 3D preview settings. Opens a save
    /// dialog for the mesh file and writes the mesh, material and maps next to it.
    fn export_mesh_interactive(&mut self, gltf: bool) {
        let ext = if gltf { "gltf" } else { "obj" };
        let name = slug_name(&self.editor.project().name);
        let Some(path) = rfd::FileDialog::new()
            .set_title(if gltf {
                "Export displaced mesh as glTF"
            } else {
                "Export displaced mesh as OBJ"
            })
            .set_file_name(format!("{name}.{ext}"))
            .add_filter(if gltf { "glTF 2.0" } else { "Wavefront OBJ" }, &[ext])
            .save_file()
        else {
            return;
        };
        let out_dir = path
            .parent()
            .map(|p| p.to_path_buf())
            .unwrap_or_else(|| PathBuf::from("."));
        let stem = path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| name.clone());
        let project = self.preview3d_project();
        let size = (project.resolution as usize).clamp(64, 1024).min(1024);
        let result = evaluate_auto(&project, Some(size))
            .map_err(|e| e.one_line())
            .and_then(|ev| {
                if gltf {
                    export_mesh_gltf(
                        &ev.material,
                        self.preview_convention,
                        self.preview3d.settings,
                        &out_dir,
                        &stem,
                    )
                    .map_err(|e| e.one_line())
                } else {
                    export_mesh_obj(
                        &ev.material,
                        self.preview_convention,
                        self.preview3d.settings,
                        &out_dir,
                        &stem,
                    )
                    .map_err(|e| e.one_line())
                }
            });
        match result {
            Ok(report) => {
                self.status = format!(
                    "Exported {} ({} vertices, {} triangles) to {}",
                    report.format,
                    report.vertices,
                    report.triangles,
                    out_dir.display()
                );
            }
            Err(e) => {
                self.status = format!("Mesh export failed: {e}");
            }
        }
    }

    /// Timeline editor: transport, scrub bar with keyframe ticks, track list with
    /// per-key time/value/interpolation editing and an add-track picker.
    fn timeline_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let Some(project) = Some(self.editor.project().clone()) else {
            return;
        };
        let mut anim = project.animation.clone();
        let mut changed = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "play-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Timeline")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            match &anim {
                Some(a) => {
                    primer::badge(
                        ui,
                        &format!("{} track(s)", a.tracks.len()),
                        p.fg_accent,
                        p.bg_accent_muted,
                    );
                    primer::badge(
                        ui,
                        &format!("{:.0} fps", a.fps),
                        p.fg_muted,
                        p.bg_neutral_muted,
                    );
                    if a.looped {
                        primer::badge(ui, "Loop", p.fg_success, p.bg_success_muted);
                    }
                }
                None => {
                    primer::badge(ui, "No animation", p.fg_muted, p.bg_neutral_muted);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::small_button_icon(ui, "Seed demo", "play-16")
                    .on_hover_text("Create two example tracks on numeric node parameters")
                    .clicked()
                {
                    self.seed_demo_animation();
                    changed = true;
                }
            });
        });
        if anim.is_none() {
            ui.add_space(6.0);
            primer::caption(ui, "This project has no animation timeline yet. Add a track below to keyframe a node parameter.");
            ui.add_space(4.0);
            if primer::primary_button(ui, "Start timeline", Some("plus-16")).clicked() {
                anim = Some(Animation {
                    duration: DEFAULT_DURATION,
                    fps: DEFAULT_FPS,
                    looped: true,
                    tracks: Vec::new(),
                });
                changed = true;
            }
        }
        let duration = anim
            .as_ref()
            .map(|a| a.duration)
            .unwrap_or(DEFAULT_DURATION)
            .max(0.1);
        let mut fps = anim.as_ref().map(|a| a.fps).unwrap_or(DEFAULT_FPS);
        let mut looped = anim.as_ref().map(|a| a.looped).unwrap_or(true);
        let mut time = self.preview3d.time.clamp(0.0, duration);
        if anim.is_some() {
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                let playing = self.preview3d.playing;
                let label = if playing { "Pause" } else { "Play" };
                if primer::primary_button(ui, label, Some("play-16")).clicked() {
                    self.preview3d.playing = !playing;
                    if self.preview3d.playing && self.preview3d.time >= duration - 0.001 && looped {
                        self.preview3d.time = 0.0;
                    }
                    if self.preview3d.playing {
                        self.preview3d.last_tick = Some(std::time::Instant::now());
                    }
                    ctx.request_repaint();
                }
                if primer::small_button_icon(ui, "Stop", "sync-16").clicked() {
                    self.preview3d.playing = false;
                    self.preview3d.time = 0.0;
                    self.preview3d.last_tick = None;
                }
                if primer::toggle(ui, &mut looped, "Loop range") {
                    changed = true;
                }
                ui.label(RichText::new("Time").small().color(p.fg_muted));
                if ui
                    .add(
                        egui::DragValue::new(&mut time)
                            .range(0.0..=duration)
                            .speed(0.01)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    self.preview3d.time = time;
                    self.preview3d.last_tick = Some(std::time::Instant::now());
                }
                let mut dur = duration;
                ui.label(RichText::new("Range").small().color(p.fg_muted));
                if ui
                    .add(
                        egui::DragValue::new(&mut dur)
                            .range(1.0..=60.0)
                            .speed(0.1)
                            .suffix(" s"),
                    )
                    .changed()
                {
                    if let Some(a) = anim.as_mut() {
                        a.duration = dur;
                    }
                    self.preview3d.time = self.preview3d.time.min(dur);
                    changed = true;
                }
                ui.label(RichText::new("FPS").small().color(p.fg_muted));
                if ui
                    .add(egui::DragValue::new(&mut fps).range(1..=120))
                    .changed()
                {
                    if let Some(a) = anim.as_mut() {
                        a.fps = fps;
                    }
                    changed = true;
                }
                let f = (self.preview3d.time * fps as f32).round() as usize;
                primer::badge(
                    ui,
                    &format!("Frame {f} / {}", (duration * fps as f32).round() as usize),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
            // Scrub bar with keyframe ticks and a draggable playhead.
            ui.add_space(4.0);
            let (bar, bar_resp) = ui.allocate_exact_size(
                egui::vec2(ui.available_width(), 24.0),
                egui::Sense::click_and_drag(),
            );
            ui.painter()
                .rect_filled(bar, egui::Rounding::same(4.0), p.bg_inset);
            ui.painter().rect_stroke(
                bar,
                egui::Rounding::same(4.0),
                egui::Stroke::new(1.0_f32, p.border_default),
            );
            if let Some(a) = &anim {
                for t in &a.tracks {
                    for k in &t.keys {
                        let x = bar.left() + (k.time / duration).clamp(0.0, 1.0) * bar.width();
                        let color = match k.interpolation.as_str() {
                            "ease" => p.fg_accent,
                            "hold" => p.fg_attention,
                            _ => p.fg_success,
                        };
                        ui.painter().rect_filled(
                            egui::Rect::from_center_size(
                                egui::pos2(x, bar.center().y),
                                egui::vec2(3.0, 12.0),
                            ),
                            egui::Rounding::same(1.0),
                            color,
                        );
                    }
                }
            }
            let px = bar.left() + (self.preview3d.time / duration).clamp(0.0, 1.0) * bar.width();
            ui.painter().line_segment(
                [
                    egui::pos2(px, bar.top() + 1.0),
                    egui::pos2(px, bar.bottom() - 1.0),
                ],
                egui::Stroke::new(2.0_f32, p.fg_default),
            );
            if bar_resp.clicked() || bar_resp.dragged() {
                if let Some(pos) = bar_resp.interact_pointer_pos() {
                    let t = ((pos.x - bar.left()) / bar.width()).clamp(0.0, 1.0) * duration;
                    self.preview3d.time = t;
                    self.preview3d.last_tick = Some(std::time::Instant::now());
                }
            }
        }
        // Track list.
        let node_choices: Vec<(String, String)> = project
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.node_type.clone()))
            .collect();
        if self.timeline_track_node.is_empty() || project.node(&self.timeline_track_node).is_none()
        {
            if let Some((id, _)) = node_choices.first() {
                self.timeline_track_node = id.clone();
            }
        }
        let params_for_node = |node_id: &str| -> Vec<(String, Json)> {
            let Some(node) = project.node(node_id) else {
                return Vec::new();
            };
            let Some(spec) = node_spec(&node.node_type) else {
                return Vec::new();
            };
            spec.params
                .iter()
                .filter_map(|ps| match ps.kind {
                    ParamKind::Float { default, .. } => Some((
                        ps.name.to_string(),
                        node.params.get(ps.name).cloned().unwrap_or(json!(default)),
                    )),
                    ParamKind::Int { default, .. } => Some((
                        ps.name.to_string(),
                        node.params.get(ps.name).cloned().unwrap_or(json!(default)),
                    )),
                    _ => None,
                })
                .collect()
        };
        let param_choices = params_for_node(&self.timeline_track_node);
        if !param_choices
            .iter()
            .any(|(n, _)| n == &self.timeline_track_param)
        {
            self.timeline_track_param = param_choices
                .first()
                .map(|(n, _)| n.clone())
                .unwrap_or_default();
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(ui, "ADD TRACK");
            egui::ComboBox::from_id_salt("timeline-node")
                .selected_text(self.timeline_track_node.clone())
                .width(130.0)
                .show_ui(ui, |ui| {
                    for (id, ty) in &node_choices {
                        ui.selectable_value(
                            &mut self.timeline_track_node,
                            id.clone(),
                            format!("{id} ({ty})"),
                        );
                    }
                });
            egui::ComboBox::from_id_salt("timeline-param")
                .selected_text(self.timeline_track_param.clone())
                .width(130.0)
                .show_ui(ui, |ui| {
                    for (name, _) in &param_choices {
                        ui.selectable_value(
                            &mut self.timeline_track_param,
                            name.clone(),
                            name.clone(),
                        );
                    }
                });
            let can_add =
                !self.timeline_track_node.is_empty() && !self.timeline_track_param.is_empty();
            if primer::small_button_enabled(ui, can_add, "Key at playhead", Some("plus-16"))
                .clicked()
            {
                if anim.is_none() {
                    anim = Some(Animation {
                        duration: DEFAULT_DURATION,
                        fps: DEFAULT_FPS,
                        looped: true,
                        tracks: Vec::new(),
                    });
                }
                let value = param_choices
                    .iter()
                    .find(|(n, _)| n == &self.timeline_track_param)
                    .map(|(_, v)| v.clone())
                    .unwrap_or(json!(0.0));
                if let Some(a) = anim.as_mut() {
                    let _ = a.set_key(
                        &self.timeline_track_node,
                        &self.timeline_track_param,
                        self.preview3d.time,
                        value,
                        "ease",
                    );
                    changed = true;
                }
            }
        });
        ui.add_space(4.0);
        if let Some(a) = anim.as_mut() {
            let mut remove_track: Option<usize> = None;
            egui::ScrollArea::vertical()
                .id_salt("timeline-tracks")
                .max_height(112.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for (ti, track) in a.tracks.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            primer::badge(
                                ui,
                                &format!("{}.{}", track.node, track.param),
                                p.fg_default,
                                p.bg_neutral_muted,
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if primer::tiny_icon_button(ui, "trash-16", "Remove track")
                                        .clicked()
                                    {
                                        remove_track = Some(ti);
                                    }
                                },
                            );
                        });
                        let mut remove_key: Option<usize> = None;
                        for (ki, key) in track.keys.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::DragValue::new(&mut key.time)
                                        .range(0.0..=a.duration)
                                        .speed(0.01)
                                        .fixed_decimals(2)
                                        .suffix(" s"),
                                );
                                match key.value.as_f64() {
                                    Some(v) => {
                                        let mut v = v;
                                        if ui
                                            .add(
                                                egui::DragValue::new(&mut v)
                                                    .speed(0.005)
                                                    .fixed_decimals(3),
                                            )
                                            .changed()
                                        {
                                            key.value = json!((v * 10000.0).round() / 10000.0);
                                        }
                                    }
                                    None => {
                                        ui.label(
                                            RichText::new(key.value.to_string())
                                                .small()
                                                .color(p.fg_muted),
                                        );
                                    }
                                }
                                let current = key.interpolation.clone();
                                egui::ComboBox::from_id_salt(("timeline-interp", ti, ki))
                                    .selected_text(current.clone())
                                    .width(72.0)
                                    .show_ui(ui, |ui| {
                                        for mode in INTERPOLATIONS {
                                            ui.selectable_value(
                                                &mut key.interpolation,
                                                mode.to_string(),
                                                mode,
                                            );
                                        }
                                    });
                                if key.interpolation != current {
                                    changed = true;
                                }
                                if primer::tiny_icon_button(ui, "x-16", "Remove keyframe").clicked()
                                {
                                    remove_key = Some(ki);
                                }
                            });
                        }
                        if let Some(ki) = remove_key {
                            track.keys.remove(ki);
                            changed = true;
                        }
                        track.keys.sort_by(|x, y| {
                            x.time
                                .partial_cmp(&y.time)
                                .unwrap_or(std::cmp::Ordering::Equal)
                        });
                        ui.add_space(2.0);
                    }
                });
            if let Some(ti) = remove_track {
                a.tracks.remove(ti);
                changed = true;
            }
            if a.tracks.is_empty() {
                primer::caption(
                    ui,
                    "No tracks yet. Pick a node and parameter above and press Key at playhead.",
                );
            }
        }
        if changed {
            let next = anim.clone();
            let _ = self.editor.mutate_project(|proj| {
                proj.animation = next;
                Ok(())
            });
            ctx.request_repaint();
        }
        if !self.timeline_message.is_empty() {
            primer::caption(ui, &self.timeline_message);
        }
    }

    fn timeline_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let total = ui.available_width();
        let timeline_width = (total * 0.54).clamp(360.0, 560.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(timeline_width);
                egui::Frame::none()
                    .fill(p.bg_default)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        self.timeline_ui(ui, ctx);
                    });
            });
            ui.add_space(8.0);
            ui.vertical(|ui| {
                ui.set_width((total - timeline_width - 8.0).max(240.0));
                egui::Frame::none()
                    .fill(p.bg_default)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                    .rounding(egui::Rounding::same(6.0))
                    .inner_margin(egui::Margin::same(10.0))
                    .show(ui, |ui| {
                        self.preview3d_center_ui(ui);
                    });
            });
        });
    }

    // ---- UI: 2D exported map set ---------------------------------------------
    fn filter_preview_eval(
        ctx: &egui::Context,
        node_type: &str,
        output: &str,
        overrides: &BTreeMap<String, Json>,
        size: usize,
        key: &str,
        name: &str,
    ) -> Result<FilterPreview, String> {
        let spec = node_spec(node_type).ok_or_else(|| format!("unknown node '{node_type}'"))?;
        let mut project = Project::empty(format!("Filter preview: {node_type}"));
        project.resolution = size as u32;
        project.add_node(Node::new("base", "uniform").with_param("value", 0.6));
        project.add_node(Node::new("rough", "uniform").with_param("value", 0.5));
        project.add_node(Node::new("metal", "uniform").with_param("value", 0.0));
        project.add_node(Node::new("ao", "uniform").with_param("value", 1.0));
        project.add_node(Node::new("mat", "material"));
        project.connect("rough", "out", "mat", "roughness");
        project.connect("metal", "out", "mat", "metallic");
        project.connect("ao", "out", "mat", "ao");
        let mut node = Node::new("filter", node_type);
        for (k, v) in overrides {
            node.params.insert(k.clone(), v.clone());
        }
        let source = match node_type {
            "splatter_circular" => None,
            "flood_fill" | "value_processor" => Some(("tile_generator", "color", "in")),
            "warp" => Some(("value_noise", "out", "image")),
            _ => Some(("value_noise", "out", "in")),
        };
        if let Some((src_type, src_port, dst_port)) = source {
            project.add_node(Node::new("src", src_type));
            project.add_node(node);
            project.connect("src", src_port, "filter", dst_port);
            if node_type == "warp" {
                project.add_node(Node::new("src2", "perlin"));
                project.connect("src2", "out", "filter", "warp_x");
            }
        } else {
            project.add_node(node);
        }
        let output_type = spec
            .outputs
            .iter()
            .find(|o| o.name == output)
            .map(|o| o.ty)
            .ok_or_else(|| format!("node '{node_type}' has no output '{output}'"))?;
        if output_type == glaze_core::nodes::DataType::Color {
            project.connect("base", "out", "mat", "height");
            project.connect("filter", output, "mat", "base_color");
        } else {
            project.connect("base", "out", "mat", "base_color");
            project.connect("filter", output, "mat", "height");
        }
        let ev = evaluate(&project, Some(size)).map_err(|e| e.one_line())?;
        let img = ev
            .outputs
            .get(&("filter".to_string(), output.to_string()))
            .cloned()
            .ok_or_else(|| format!("filter '{node_type}' produced no '{output}' output"))?;
        let eps = 1.0f32 / 255.0;
        let (min, max, mean) = if img.color {
            let data = img.to_rgba();
            let px = data.rgba_data();
            let mut mn = f32::INFINITY;
            let mut mx = f32::NEG_INFINITY;
            let mut sum = 0.0f32;
            for p in px {
                let v = (p[0] + p[1] + p[2]) / 3.0;
                mn = mn.min(v);
                mx = mx.max(v);
                sum += v;
            }
            let n = px.len().max(1) as f32;
            (mn, mx, sum / n)
        } else {
            let mut mn = f32::INFINITY;
            let mut mx = f32::NEG_INFINITY;
            let mut sum = 0.0f32;
            let mut count = 0usize;
            for y in 0..img.height {
                for x in 0..img.width {
                    let v = img.pixel(x as isize, y as isize)[0];
                    mn = mn.min(v);
                    mx = mx.max(v);
                    sum += v;
                    count += 1;
                }
            }
            (mn, mx, sum / count.max(1) as f32)
        };
        // Quantise stats so digits do not flicker while dragging.
        let q = |v: f32| (v / eps).round() * eps;
        let texture = Self::preview_texture_from_image(ctx, name, &img);
        Ok(FilterPreview {
            key: key.to_string(),
            texture,
            min: q(min),
            max: q(max),
            mean: q(mean),
        })
    }

    fn filter_param_control(ui: &mut Ui, spec: &ParamSpec, current: Option<&Json>) -> Option<Json> {
        let p = primer::pal(ui);
        let name = spec.name;
        match &spec.kind {
            ParamKind::Float { min, max, default } => {
                let mut value = current
                    .and_then(|v| v.as_f64())
                    .map(|v| v as f32)
                    .unwrap_or(*default);
                let before = value;
                if ui
                    .add(
                        egui::DragValue::new(&mut value)
                            .range(*min..=*max)
                            .speed(((*max - *min) / 200.0).max(0.001))
                            .fixed_decimals(3),
                    )
                    .on_hover_text(spec.doc)
                    .changed()
                {
                    if value != before {
                        return Some(json!(value));
                    }
                }
                None
            }
            ParamKind::Int { min, max, default } => {
                let mut value = current.and_then(|v| v.as_i64()).unwrap_or(*default);
                let before = value;
                if ui
                    .add(
                        egui::DragValue::new(&mut value)
                            .range(*min..=*max)
                            .speed(1.0),
                    )
                    .on_hover_text(spec.doc)
                    .changed()
                {
                    if value != before {
                        return Some(json!(value));
                    }
                }
                None
            }
            ParamKind::Bool { default } => {
                let mut value = current.and_then(|v| v.as_bool()).unwrap_or(*default);
                let before = value;
                if primer::checkbox(ui, &mut value, "On") {
                    if value != before {
                        return Some(json!(value));
                    }
                }
                None
            }
            ParamKind::Color { default } => {
                let mut text = current
                    .and_then(|v| v.as_str())
                    .unwrap_or(default)
                    .to_string();
                let before = text.clone();
                if primer::text_edit(ui, &mut text, name, 120.0).changed() && text != before {
                    return Some(json!(text));
                }
                None
            }
            ParamKind::Enum { variants, default } => {
                let mut value = current
                    .and_then(|v| v.as_str())
                    .unwrap_or(default)
                    .to_string();
                let before = value.clone();
                egui::ComboBox::from_id_salt(format!("filter-enum-{name}"))
                    .selected_text(value.clone())
                    .width(130.0)
                    .show_ui(ui, |ui| {
                        for v in *variants {
                            ui.selectable_value(&mut value, v.to_string(), *v);
                        }
                    });
                let _ = p;
                if value != before {
                    return Some(json!(value));
                }
                None
            }
            ParamKind::Text { default } => {
                let mut text = current
                    .and_then(|v| v.as_str())
                    .unwrap_or(default)
                    .to_string();
                let before = text.clone();
                if primer::text_edit(ui, &mut text, name, 210.0).changed() && text != before {
                    return Some(json!(text));
                }
                None
            }
        }
    }

    fn filters_center_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "sliders-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Designer filters")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "8 filters", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "Live preview", p.fg_success, p.bg_success_muted);
            primer::badge(
                ui,
                &format!("Selected: {}", self.filters.selected),
                p.fg_muted,
                p.bg_neutral_muted,
            );
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Every card evaluates a source into the filter live. Select a card to edit its parameters and inspect outputs such as distance and angle.",
        );
        ui.add_space(8.0);
        let mut clicked: Option<(&str, &str)> = None;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(566.0);
                let card_w = 276.0f32;
                let img_h = 82.0f32;
                egui::Grid::new("v230-filters-grid")
                    .num_columns(2)
                    .spacing([8.0, 6.0])
                    .show(ui, |ui| {
                        for (i, (node_type, label, _blurb)) in FILTER_NODE_TYPES.iter().enumerate()
                        {
                            let node_spec_val = node_spec(node_type);
                            let first_out = node_spec_val
                                .and_then(|s| s.outputs.first())
                                .map(|o| o.name)
                                .unwrap_or("out");
                            let overrides = self
                                .filters
                                .params
                                .get(*node_type)
                                .cloned()
                                .unwrap_or_default();
                            let key = format!(
                                "{}|{}|192|{}",
                                node_type,
                                first_out,
                                serde_json::to_string(&overrides).unwrap_or_default()
                            );
                            let stale = self
                                .filters
                                .thumbs
                                .get(*node_type)
                                .map(|p| p.key != key)
                                .unwrap_or(true);
                            if stale {
                                let name = format!("v230-filter-thumb-{node_type}");
                                match Self::filter_preview_eval(
                                    &ctx, node_type, first_out, &overrides, 192, &key, &name,
                                ) {
                                    Ok(preview) => {
                                        self.filters.thumbs.insert(node_type.to_string(), preview);
                                        self.filters.thumb_errors.remove(*node_type);
                                    }
                                    Err(e) => {
                                        self.filters.thumb_errors.insert(node_type.to_string(), e);
                                    }
                                }
                            }
                            let selected = self.filters.selected == *node_type;
                            ui.allocate_ui_with_layout(
                                egui::vec2(card_w, 102.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    egui::Frame::none()
                                        .fill(if selected {
                                            p.bg_accent_muted
                                        } else {
                                            p.bg_default
                                        })
                                        .stroke(egui::Stroke::new(
                                            1.0_f32,
                                            if selected {
                                                p.border_accent_muted
                                            } else {
                                                p.border_default
                                            },
                                        ))
                                        .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                                        .inner_margin(egui::Margin::same(6.0))
                                        .show(ui, |ui| {
                                            ui.set_min_width(card_w - 12.0);
                                            ui.set_max_width(card_w - 12.0);
                                            ui.horizontal(|ui| {
                                                let (rect, resp) = ui.allocate_exact_size(
                                                    egui::vec2(img_h, img_h),
                                                    egui::Sense::click(),
                                                );
                                                let rounding = egui::Rounding::same(5.0);
                                                ui.painter().rect_filled(
                                                    rect,
                                                    rounding,
                                                    p.canvas_bg,
                                                );
                                                if let Some(preview) =
                                                    self.filters.thumbs.get(*node_type)
                                                {
                                                    let uv = egui::Rect::from_min_max(
                                                        egui::Pos2::ZERO,
                                                        egui::pos2(1.0, 1.0),
                                                    );
                                                    ui.painter().image(
                                                        preview.texture.id(),
                                                        rect.shrink(1.0),
                                                        uv,
                                                        egui::Color32::WHITE,
                                                    );
                                                } else if let Some(err) =
                                                    self.filters.thumb_errors.get(*node_type)
                                                {
                                                    ui.painter().text(
                                                        rect.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        "Preview error",
                                                        egui::FontId::proportional(10.0),
                                                        p.fg_danger,
                                                    );
                                                    let _ = err;
                                                } else {
                                                    ui.painter().text(
                                                        rect.center(),
                                                        egui::Align2::CENTER_CENTER,
                                                        "Rendering...",
                                                        egui::FontId::proportional(10.0),
                                                        p.fg_muted,
                                                    );
                                                }
                                                ui.painter().rect_stroke(
                                                    rect,
                                                    rounding,
                                                    egui::Stroke::new(1.0_f32, p.border_muted),
                                                );
                                                if resp.clicked() {
                                                    clicked = Some((node_type, first_out));
                                                }
                                                ui.add_space(6.0);
                                                ui.vertical(|ui| {
                                                    ui.set_width(card_w - 106.0);
                                                    ui.label(
                                                        RichText::new(*label)
                                                            .font(primer::semibold_font(
                                                                primer::TEXT_SM,
                                                            ))
                                                            .color(p.fg_default),
                                                    );
                                                    if let Some(preview) =
                                                        self.filters.thumbs.get(*node_type)
                                                    {
                                                        primer::caption(
                                                            ui,
                                                            format!(
                                                                "{:.2}..{:.2}  mean {:.2}",
                                                                preview.min,
                                                                preview.max,
                                                                preview.mean
                                                            ),
                                                        );
                                                    } else {
                                                        primer::caption(ui, "preview pending");
                                                    }
                                                    primer::mono(ui, *node_type, p.fg_muted);
                                                });
                                            });
                                        });
                                },
                            );
                            if i % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
            });
            ui.add_space(10.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if let Some((node_type, first_out)) = clicked {
                    self.filters.selected = node_type.to_string();
                    self.filters.output = first_out.to_string();
                    self.filters.big = None;
                    self.filters.big_error = None;
                }
                let selected = self.filters.selected.clone();
                let Some(selected_spec) = node_spec(&selected) else {
                    return;
                };
                let title = FILTER_NODE_TYPES
                    .iter()
                    .find(|(id, _, _)| *id == selected)
                    .map(|(_, label, _)| *label)
                    .unwrap_or(selected.as_str());
                let overrides = self
                    .filters
                    .params
                    .get(&selected)
                    .cloned()
                    .unwrap_or_default();
                let output = if selected_spec
                    .outputs
                    .iter()
                    .any(|o| o.name == self.filters.output)
                {
                    self.filters.output.clone()
                } else {
                    selected_spec
                        .outputs
                        .first()
                        .map(|o| o.name)
                        .unwrap_or("out")
                        .to_string()
                };
                self.filters.output = output.clone();
                let key = format!(
                    "{}|{}|320|{}",
                    selected,
                    output,
                    serde_json::to_string(&overrides).unwrap_or_default()
                );
                let stale = self
                    .filters
                    .big
                    .as_ref()
                    .map(|p| p.key != key)
                    .unwrap_or(true);
                if stale {
                    let name = format!("v230-filter-big-{selected}-{output}");
                    match Self::filter_preview_eval(
                        &ctx, &selected, &output, &overrides, 320, &key, &name,
                    ) {
                        Ok(preview) => {
                            self.filters.big = Some(preview);
                            self.filters.big_error = None;
                        }
                        Err(e) => self.filters.big_error = Some(e),
                    }
                }
                egui::Frame::none()
                    .fill(p.bg_default)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                    .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                    .inner_margin(egui::Margin::same(8.0))
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            let (rect, _) = ui.allocate_exact_size(
                                egui::vec2(210.0, 210.0),
                                egui::Sense::hover(),
                            );
                            let rounding = egui::Rounding::same(6.0);
                            ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                            if let Some(preview) = &self.filters.big {
                                let uv = egui::Rect::from_min_max(
                                    egui::Pos2::ZERO,
                                    egui::pos2(1.0, 1.0),
                                );
                                ui.painter().image(
                                    preview.texture.id(),
                                    rect.shrink(1.0),
                                    uv,
                                    egui::Color32::WHITE,
                                );
                            } else if self.filters.big_error.is_some() {
                                ui.painter().text(
                                    rect.center(),
                                    egui::Align2::CENTER_CENTER,
                                    "Preview error",
                                    egui::FontId::proportional(12.0),
                                    p.fg_danger,
                                );
                            }
                            ui.painter().rect_stroke(
                                rect,
                                rounding,
                                egui::Stroke::new(1.0_f32, p.border_muted),
                            );
                            ui.add_space(8.0);
                            let detail_w = (ui.available_width() - 4.0).max(220.0);
                            ui.allocate_ui_with_layout(
                                egui::vec2(detail_w, 210.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| {
                                    ui.set_max_width(detail_w);
                                    ui.horizontal(|ui| {
                                        ui.label(
                                            RichText::new(title)
                                                .font(primer::semibold_font(primer::TEXT_MD))
                                                .color(p.fg_default),
                                        );
                                        primer::mono(ui, selected.clone(), p.fg_muted);
                                    });
                                    if let Some(preview) = &self.filters.big {
                                        primer::badge(
                                            ui,
                                            &format!(
                                                "{:.2}..{:.2}  mean {:.2}",
                                                preview.min, preview.max, preview.mean
                                            ),
                                            p.fg_muted,
                                            p.bg_neutral_muted,
                                        );
                                    }
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(selected_spec.doc).small().color(p.fg_muted),
                                    );
                                    ui.add_space(2.0);
                                    ui.horizontal_wrapped(|ui| {
                                        primer::caption(ui, "OUTPUT");
                                        for out in selected_spec.outputs {
                                            let active = out.name == output;
                                            if primer::tab(ui, active, out.name, "table-16")
                                                .on_hover_text(out.doc)
                                                .clicked()
                                                && !active
                                            {
                                                self.filters.output = out.name.to_string();
                                                self.filters.big = None;
                                            }
                                        }
                                    });
                                    ui.add_space(2.0);
                                    egui::ScrollArea::vertical()
                                        .id_salt("v230-filter-params-scroll")
                                        .max_height(140.0)
                                        .auto_shrink([false, true])
                                        .show(ui, |ui| {
                                            egui::Grid::new("v230-filter-params-grid")
                                                .num_columns(4)
                                                .spacing([8.0, 3.0])
                                                .show(ui, |ui| {
                                                    let mut changes: Vec<(String, Json)> =
                                                        Vec::new();
                                                    for pair in selected_spec.params.chunks(2) {
                                                        for param in pair {
                                                            ui.label(
                                                                RichText::new(param.name)
                                                                    .small()
                                                                    .color(p.fg_muted),
                                                            );
                                                            if let Some(v) =
                                                                Self::filter_param_control(
                                                                    ui,
                                                                    param,
                                                                    overrides.get(param.name),
                                                                )
                                                            {
                                                                changes.push((
                                                                    param.name.to_string(),
                                                                    v,
                                                                ));
                                                            }
                                                        }
                                                        if pair.len() == 1 {
                                                            ui.label("");
                                                            ui.label("");
                                                        }
                                                        ui.end_row();
                                                    }
                                                    if !changes.is_empty() {
                                                        let entry = self
                                                            .filters
                                                            .params
                                                            .entry(selected.clone())
                                                            .or_default();
                                                        for (k, v) in changes {
                                                            entry.insert(k, v);
                                                        }
                                                        self.filters.big = None;
                                                    }
                                                });
                                        });
                                    if let Some(err) = &self.filters.big_error {
                                        primer::caption(ui, format!("Preview error: {err}"));
                                    }
                                },
                            );
                        });
                    });
                primer::caption(
                    ui,
                    format!(
                        "Selected {} · thumbnail 192 px · full preview 320 px · {} parameter(s)",
                        selected,
                        selected_spec.params.len()
                    ),
                );
            });
        });
    }

    fn run_mesh_bake(&mut self, ctx: &egui::Context) {
        let started = std::time::Instant::now();
        let mut path = PathBuf::from(self.meshao.obj_path.trim());
        if !path.exists() {
            let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../..")
                .join(&path);
            if repo.exists() {
                path = repo;
            }
        }
        let result: Result<(), String> = (|| {
            let mesh = glaze_core::mesh_bake::load_obj(&path).map_err(|e| e.one_line())?;
            let (ao, stats) = glaze_core::mesh_bake::bake_mesh_ao_with_stats(
                &mesh,
                self.meshao.samples.clamp(4, 256),
                self.meshao.distance.max(0.001),
                self.meshao.bias.max(0.0),
                self.meshao.size.clamp(32, 1024),
            )
            .map_err(|e| e.one_line())?;
            let ao_tex = Self::preview_texture_from_image(ctx, "v230-mesh-ao-map", &ao);
            let s = ao.width.max(64);
            let maps = MaterialMaps {
                base_color: Image::new_rgba(s, s, [0.72, 0.72, 0.72, 1.0]),
                height: Image::new_gray(s, s, 0.5),
                normal: Image::new_rgba(s, s, [0.5, 0.5, 1.0, 1.0]),
                roughness: Image::new_gray(s, s, 0.55),
                metallic: Image::new_gray(s, s, 0.0),
                ao: ao.clone(),
                orm: Image::new_rgba(s, s, [1.0, 0.55, 0.0, 1.0]),
                packed: None,
            };
            self.meshao.ao_image = Some(ao);
            self.meshao.ao_texture = Some(ao_tex);
            self.meshao.stats = Some(stats);
            self.meshao.error = None;
            match glaze_render::render_imported_mesh_preview(
                &maps,
                &mesh,
                NormalConvention::OpenGl,
                420,
                420,
            ) {
                Ok(preview) => {
                    let tex = Self::preview_texture_from_image(
                        ctx,
                        "v230-mesh-ao-viewport",
                        &preview.image,
                    );
                    self.meshao.view_texture = Some(tex);
                    self.meshao.view_error = None;
                }
                Err(e) => {
                    self.meshao.view_texture = None;
                    self.meshao.view_error = Some(e.one_line());
                }
            }
            Ok(())
        })();
        self.meshao.bake_ms = started.elapsed().as_secs_f64() * 1000.0;
        if let Err(e) = result {
            self.meshao.error = Some(e);
            self.meshao.stats = None;
            self.meshao.ao_texture = None;
            self.meshao.view_texture = None;
        }
    }

    fn meshao_center_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let ctx = ui.ctx().clone();
        if !self.meshao.auto_baked {
            self.meshao.auto_baked = true;
            self.run_mesh_bake(&ctx);
        }
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Mesh AO bake")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "OBJ + BVH rays", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "Height-field fast mode", p.fg_muted, p.bg_neutral_muted);
            if let Some(stats) = &self.meshao.stats {
                primer::badge(
                    ui,
                    &format!("{} verts / {} tris", stats.vertices, stats.triangles),
                    p.fg_success,
                    p.bg_success_muted,
                );
            }
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Bakes real 3D mesh ambient occlusion into UV space with a BVH ray test. The mesh_ao node keeps mode=height_field as the default fast path; FBX is not supported (OBJ only).",
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "OBJ MESH");
                    primer::text_edit(ui, &mut self.meshao.obj_path, "mesh.obj", 330.0)
                        .on_hover_text(
                        "Wavefront OBJ path with UVs; resolved relative to the working directory",
                    );
                    primer::caption(ui, "SAMPLES");
                    ui.add(
                        egui::DragValue::new(&mut self.meshao.samples)
                            .range(4..=256)
                            .speed(1),
                    );
                    primer::caption(ui, "DISTANCE");
                    ui.add(
                        egui::DragValue::new(&mut self.meshao.distance)
                            .range(0.01..=100.0)
                            .speed(0.01)
                            .fixed_decimals(3),
                    );
                    primer::caption(ui, "BIAS");
                    ui.add(
                        egui::DragValue::new(&mut self.meshao.bias)
                            .range(0.0..=1.0)
                            .speed(0.001)
                            .fixed_decimals(4),
                    );
                    if primer::primary_button(ui, "Bake", Some("sync-16")).clicked() {
                        self.run_mesh_bake(&ctx);
                    }
                });
                if let Some(err) = &self.meshao.error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        ui.add_space(8.0);
        let stats = self.meshao.stats.clone();
        let bake_ms = self.meshao.bake_ms;
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(310.0);
                let (rect, _) = ui.allocate_exact_size(egui::vec2(300.0, 300.0), egui::Sense::hover());
                let rounding = egui::Rounding::same(6.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.meshao.ao_texture {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                } else if let Some(err) = &self.meshao.error {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("Bake failed: {err}"),
                        egui::FontId::proportional(11.0),
                        p.fg_danger,
                    );
                }
                ui.painter()
                    .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Baked AO map (UV space)")
                        .font(primer::semibold_font(primer::TEXT_SM))
                        .color(p.fg_default),
                );
                if let Some(stats) = &stats {
                    primer::mono(
                        ui,
                        format!(
                            "{} px · {} samples · distance {} · bias {}",
                            stats.size, stats.samples, stats.distance, stats.bias
                        ),
                        p.fg_muted,
                    );
                    primer::caption(
                        ui,
                        format!(
                            "Vertex AO min {:.3} · mean {:.3} · max {:.3} · {} occluded · {:.0} ms",
                            stats.min_vertex_ao,
                            stats.mean_vertex_ao,
                            stats.max_vertex_ao,
                            stats.occluded_vertices,
                            bake_ms
                        ),
                    );
                } else {
                    primer::muted(ui, "Press Bake to evaluate the OBJ mesh.");
                }
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                let side = 300.0f32.max((ui.available_width() - 8.0).min(420.0));
                let (rect, _) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
                let rounding = egui::Rounding::same(6.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.meshao.view_texture {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter().image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                } else if let Some(err) = &self.meshao.view_error {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("3D preview unavailable:\n{err}"),
                        egui::FontId::proportional(11.0),
                        p.fg_muted,
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "3D preview pending",
                        egui::FontId::proportional(11.0),
                        p.fg_muted,
                    );
                }
                ui.painter()
                    .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Imported mesh in the 3D viewport")
                        .font(primer::semibold_font(primer::TEXT_SM))
                        .color(p.fg_default),
                );
                primer::caption(
                    ui,
                    "The OBJ is shaded with the baked AO map (wgpu offscreen pass, OpenGL normals). Use mode=mesh on the mesh_ao node to drive material maps from a bake.",
                );
                if let Some(err) = &self.meshao.view_error {
                    primer::caption(ui, format!("3D preview note: {err}"));
                }
            });
        });
    }

    fn load_image_panel(&mut self, ctx: &egui::Context) {
        let node = self
            .editor
            .project()
            .nodes
            .iter()
            .find(|n| n.node_type == "image")
            .cloned();
        let Some(node) = node else {
            self.image_panel.node_id.clear();
            self.image_panel.preview = None;
            self.image_panel.meta.clear();
            self.image_panel.error = Some(
                "No image node in this project. Add an `image` node from the palette or with the MCP tool glaze_add_node."
                    .to_string(),
            );
            return;
        };
        self.image_panel.node_id = node.id.clone();
        self.image_panel.path = node
            .params
            .get("path")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        self.image_panel.color_space = node
            .params
            .get("color_space")
            .and_then(|v| v.as_str())
            .unwrap_or("srgb")
            .to_string();
        self.image_panel.wrap = node
            .params
            .get("wrap")
            .and_then(|v| v.as_str())
            .unwrap_or("tile")
            .to_string();
        let _ = self.editor.select(Some(&node.id));
        self.reload_image_panel(ctx);
    }

    fn reload_image_panel(&mut self, ctx: &egui::Context) {
        let path = self.image_panel.path.trim().to_string();
        if path.is_empty() {
            self.image_panel.preview = None;
            self.image_panel.meta =
                "Empty path: the node renders a neutral grey placeholder.".to_string();
            self.image_panel.error = None;
            return;
        }
        // Resolve relative to the project file first, with a cwd fallback, exactly
        // like graph evaluation does.
        let base = self.editor.project().base_dir.clone();
        let resolved = glaze_core::image_input::resolve_image_path(base.as_deref(), &path);
        let origin = if Path::new(&path).is_absolute() {
            "absolute".to_string()
        } else if let Some(b) = &base {
            format!("relative to project folder {}", b.display())
        } else {
            "relative to working directory".to_string()
        };
        match glaze_core::image_input::load_image_file(&resolved) {
            Ok(loaded) => {
                self.image_panel.meta = format!(
                    "{}x{} - {} - {}-bit {} - {} channel(s){} - {} - resolved: {}",
                    loaded.width,
                    loaded.height,
                    loaded.format,
                    loaded.bit_depth,
                    loaded.sample_type,
                    loaded.channels,
                    if loaded.has_alpha { " - alpha" } else { "" },
                    origin,
                    resolved.display()
                );
                self.image_panel.preview = Some(Self::preview_texture_from_image(
                    ctx,
                    "v250-image-preview",
                    &loaded.image,
                ));
                self.image_panel.error = None;
            }
            Err(e) => {
                self.image_panel.preview = None;
                self.image_panel.error = Some(format!(
                    "image node '{}' cannot load '{}': {} ({}, resolved to '{}')",
                    self.image_panel.node_id,
                    path,
                    e.message,
                    origin,
                    resolved.display()
                ));
            }
        }
    }

    fn apply_image_panel(&mut self, ctx: &egui::Context) {
        let id = self.image_panel.node_id.clone();
        if id.is_empty() {
            return;
        }
        let path = self.image_panel.path.trim().to_string();
        let cs = self.image_panel.color_space.clone();
        let wrap = self.image_panel.wrap.clone();
        let res = self.editor.mutate_project(|p| {
            if let Some(node) = p.nodes.iter_mut().find(|n| n.id == id) {
                node.params.insert("path".to_string(), json!(path));
                node.params.insert("color_space".to_string(), json!(cs));
                node.params.insert("wrap".to_string(), json!(wrap));
            }
            p.validate_strict()
        });
        match res {
            Ok(()) => {
                self.status = format!("Image node '{id}' updated with path, colour space and wrap.");
                self.file_error = None;
                self.reload_image_panel(ctx);
            }
            Err(e) => {
                self.image_panel.error = Some(e.one_line());
                self.file_error = Some(Problem::from_error(e));
            }
        }
    }

    fn run_pack_panel(&mut self, ctx: &egui::Context) {
        let project = self.editor.project().clone();
        let pack = self.pack_panel.pack.clone();
        let res = evaluate_auto(&project, Some(256)).and_then(|ev| {
            glaze_core::channel_pack::render_channel_pack(
                &pack,
                &ev.outputs,
                &ev.material,
                ev.resolution,
                ev.resolution,
            )
        });
        match res {
            Ok(img) => {
                self.pack_panel.preview = Some(Self::preview_texture_from_image(
                    ctx,
                    "v250-pack-preview",
                    &img,
                ));
                self.pack_panel.summary = format!(
                    "{}x{} - {}-bit RGBA",
                    img.width, img.height, pack.bit_depth
                );
                self.pack_panel.error = None;
            }
            Err(e) => {
                self.pack_panel.preview = None;
                self.pack_panel.error = Some(e.one_line());
            }
        }
    }

    fn save_pack_panel(&mut self, ctx: &egui::Context) {
        let pack = self.pack_panel.pack.clone();
        let res = self.editor.mutate_project(|p| {
            p.channel_pack = Some(pack.clone());
            p.validate_strict()
        });
        match res {
            Ok(()) => {
                self.pack_panel.saved_note =
                    "Saved in the document (format v5); exports use the packed map.".to_string();
                self.pack_panel.dirty = false;
                self.status = "Channel pack saved in the project document.".to_string();
                self.file_error = None;
                self.run_pack_panel(ctx);
            }
            Err(e) => {
                self.pack_panel.error = Some(e.one_line());
                self.file_error = Some(Problem::from_error(e));
            }
        }
    }

    fn run_meshbake_panel(&mut self, ctx: &egui::Context) {
        let request = glaze_core::mesh_uv_bake::MeshUvBakeRequest {
            size: self.meshbake_panel.size,
            padding: self.meshbake_panel.padding,
            format: glaze_core::interchange::ImageFormat::Png8,
            cage_offset: self.meshbake_panel.cage_offset,
        };
        let project = self.editor.project().clone();
        let mesh_path = self.meshbake_panel.mesh_path.trim().to_string();
        let cage_path = self.meshbake_panel.cage_path.trim().to_string();
        let out_dir = self.meshbake_panel.out_dir.clone();
        let result = (|| -> glaze_core::Result<glaze_core::mesh_uv_bake::MeshUvBakeOutput> {
            request.validate()?;
            let ev = evaluate_auto(&project, Some(request.size))?;
            let mesh = glaze_core::mesh_bake::load_obj(Path::new(&mesh_path))?;
            let cage = if cage_path.is_empty() {
                None
            } else {
                Some(glaze_core::mesh_bake::load_obj(Path::new(&cage_path))?)
            };
            glaze_core::mesh_uv_bake::bake_mesh_uv_with_paths(
                &ev.material,
                &mesh,
                &mesh_path,
                cage.as_ref(),
                if cage_path.is_empty() {
                    None
                } else {
                    Some(cage_path.as_str())
                },
                &out_dir,
                &request,
            )
        })();
        match result {
            Ok(out) => {
                self.meshbake_panel.preview = Some(Self::preview_texture_from_image(
                    ctx,
                    "v250-meshbake-preview",
                    &out.preview,
                ));
                self.meshbake_panel.report = Some(out.report);
                self.meshbake_panel.error = None;
            }
            Err(e) => {
                self.meshbake_panel.preview = None;
                self.meshbake_panel.report = None;
                self.meshbake_panel.error = Some(e.one_line());
            }
        }
    }

    fn image_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut reload = false;
        let mut apply = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "file-media-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Image input")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "PNG - TIFF - EXR", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "8/16-bit - half-float", p.fg_success, p.bg_success_muted);
            primer::badge(ui, "Tileable wrap", p.fg_muted, p.bg_neutral_muted);
            primer::badge(ui, "Project-relative paths", p.fg_success, p.bg_success_muted);
            primer::badge(ui, "Decode cache per run", p.fg_accent, p.bg_accent_muted);
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Loads PNG, TIFF and EXR files from disk. Paths resolve relative to the project file first, then the working directory; saving keeps paths relative. color_space=srgb treats stored RGB as sRGB-encoded colour; linear converts linear light into the Glaze colour space. The gray output is always linear. wrap=tile repeats the image seamlessly.",
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "IMAGE NODE");
                    primer::mono(
                        ui,
                        if self.image_panel.node_id.is_empty() {
                            "none".to_string()
                        } else {
                            self.image_panel.node_id.clone()
                        },
                        p.fg_default,
                    );
                    primer::caption(ui, "COLOR SPACE");
                    for cs in ["srgb", "linear"] {
                        if primer::tab(ui, self.image_panel.color_space == cs, cs, "paintbrush-16")
                            .clicked()
                        {
                            self.image_panel.color_space = cs.to_string();
                            reload = true;
                        }
                    }
                    primer::caption(ui, "WRAP");
                    for wrap in ["tile", "clamp"] {
                        if primer::tab(ui, self.image_panel.wrap == wrap, wrap, "image-16")
                            .clicked()
                        {
                            self.image_panel.wrap = wrap.to_string();
                            reload = true;
                        }
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "PATH");
                    primer::text_edit(
                        ui,
                        &mut self.image_panel.path,
                        "examples/textures/v250_pattern.png",
                        430.0,
                    );
                    if primer::tab(ui, false, "Reload", "sync-16").clicked() {
                        reload = true;
                    }
                    if primer::primary_button(ui, "Apply", Some("check-16")).clicked() {
                        apply = true;
                    }
                });
                let raw_path = self.image_panel.path.trim().to_string();
                if !raw_path.is_empty() {
                    let base = self.editor.project().base_dir.clone();
                    let resolved =
                        glaze_core::image_input::resolve_image_path(base.as_deref(), &raw_path);
                    let info = if Path::new(&raw_path).is_absolute() {
                        format!("absolute path -> {}", resolved.display())
                    } else if let Some(b) = &base {
                        format!(
                            "relative: project folder {} -> {}",
                            b.display(),
                            resolved.display()
                        )
                    } else {
                        format!("relative to working directory -> {}", resolved.display())
                    };
                    ui.add_space(4.0);
                    primer::caption(ui, format!("Path resolution: {info}"));
                    primer::caption(
                        ui,
                        "Missing files name the node and path. One decode cache is shared by every image node in an evaluation run; saving rewrites absolute paths inside the project folder to relative paths.",
                    );
                }
                if let Some(err) = &self.image_panel.error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        if reload {
            self.reload_image_panel(ctx);
        }
        if apply {
            self.apply_image_panel(ctx);
        }
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(330.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(320.0, 320.0), egui::Sense::hover());
                let rounding = egui::Rounding::same(6.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.image_panel.preview {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter()
                        .image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                } else {
                    let msg = if self.image_panel.error.is_some() {
                        "Image not loaded"
                    } else {
                        "No image preview"
                    };
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        msg,
                        egui::FontId::proportional(11.0),
                        p.fg_muted,
                    );
                }
                ui.painter()
                    .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Source image preview")
                        .font(primer::semibold_font(primer::TEXT_SM))
                        .color(p.fg_default),
                );
                primer::caption(
                    ui,
                    if self.image_panel.meta.is_empty() {
                        "Drop a path into the node parameter to read PNG, TIFF or EXR.".to_string()
                    } else {
                        self.image_panel.meta.clone()
                    },
                );
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                primer::card(ui).show(ui, |ui| {
                    primer::subheading(ui, "Node outputs and parameters");
                    primer::caption(
                        ui,
                        "Outputs: color (sRGB-encoded RGB with alpha), gray (linear luma) and alpha. Parameters: path, color_space (srgb|linear), wrap (tile|clamp). The node works in the editor, CLI evaluation and MCP (glaze_set_image_path).",
                    );
                    ui.add_space(4.0);
                    let node_params: Vec<(String, String)> = if self.image_panel.node_id.is_empty()
                    {
                        Vec::new()
                    } else {
                        self.editor
                            .project()
                            .node(&self.image_panel.node_id)
                            .map(|n| {
                                n.params
                                    .iter()
                                    .map(|(k, v)| (k.clone(), v.to_string()))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default()
                    };
                    for (k, v) in node_params {
                        ui.horizontal(|ui| {
                            primer::mono(ui, k, p.fg_muted);
                            primer::mono(ui, v, p.fg_default);
                        });
                    }
                    ui.add_space(4.0);
                    primer::caption(
                        ui,
                        "The image node reads 8-bit and 16-bit PNG and TIFF files (gray, RGB, RGBA) and half-float or float EXR files. Relative paths resolve against the folder of the project file first, then fall back to the current working directory.",
                    );
                });
            });
        });
    }

    fn pack_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut rerun = false;
        let mut save = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Channel pack")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "RGBA", p.fg_accent, p.bg_accent_muted);
            primer::badge(
                ui,
                if self.pack_panel.pack.bit_depth == 16 {
                    "16-bit"
                } else {
                    "8-bit"
                },
                p.fg_success,
                p.bg_success_muted,
            );
            primer::badge(ui, "Saved in document", p.fg_muted, p.bg_neutral_muted);
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Pack up to four sources into R, G, B and A. Sources are canonical maps (basecolor, height, normal, roughness, metallic, ao, orm) or graph outputs (node:port). Empty sources use constants (0 in R/G/B, 1 in A).",
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "BIT DEPTH");
                    for depth in [8u8, 16u8] {
                        if primer::tab(
                            ui,
                            self.pack_panel.pack.bit_depth == depth,
                            &format!("{depth}-bit"),
                            "image-16",
                        )
                        .clicked()
                        {
                            self.pack_panel.pack.bit_depth = depth;
                            self.pack_panel.dirty = true;
                            rerun = true;
                        }
                    }
                    ui.add_space(8.0);
                    if primer::primary_button(ui, "Save to document", Some("check-16")).clicked() {
                        save = true;
                    }
                    if primer::tab(ui, false, "Render preview", "sync-16").clicked() {
                        rerun = true;
                    }
                    if primer::checkbox(ui, &mut self.pack_panel.pack.enabled, "Enabled") {
                        self.pack_panel.dirty = true;
                        rerun = true;
                    }
                });
                ui.add_space(4.0);
                for (i, label) in ["R", "G", "B", "A"].iter().enumerate() {
                    ui.horizontal(|ui| {
                        primer::mono(ui, format!("{label}  "), p.fg_muted);
                        let saved_now = self
                            .editor
                            .project()
                            .channel_pack
                            .as_ref()
                            .map(|sp| sp.channel(i).clone())
                            .unwrap_or_default();
                        let cfg = self.pack_panel.pack.channel_mut(i);
                        if primer::text_edit(
                            ui,
                            &mut cfg.source,
                            "map name or node:port (empty = constant)",
                            330.0,
                        )
                        .changed()
                        {
                            self.pack_panel.dirty = true;
                        }
                        if primer::checkbox(ui, &mut cfg.invert, "Invert") {
                            self.pack_panel.dirty = true;
                        }
                        let saved = saved_now == *cfg;
                        primer::badge(
                            ui,
                            if saved { "saved" } else { "draft" },
                            if saved { p.fg_success } else { p.fg_muted },
                            if saved {
                                p.bg_success_muted
                            } else {
                                p.bg_neutral_muted
                            },
                        );
                    });
                }
                if let Some(err) = &self.pack_panel.error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                if !self.pack_panel.saved_note.is_empty() {
                    ui.add_space(4.0);
                    primer::caption(ui, self.pack_panel.saved_note.clone());
                }
            });
        if rerun {
            self.run_pack_panel(ctx);
        }
        if save {
            self.save_pack_panel(ctx);
        }
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(320.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(310.0, 310.0), egui::Sense::hover());
                let rounding = egui::Rounding::same(6.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.pack_panel.preview {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter()
                        .image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                }
                ui.painter()
                    .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Packed map preview")
                        .font(primer::semibold_font(primer::TEXT_SM))
                        .color(p.fg_default),
                );
                primer::caption(
                    ui,
                    if self.pack_panel.summary.is_empty() {
                        "Packed RGBA preview at 256 px".to_string()
                    } else {
                        self.pack_panel.summary.clone()
                    },
                );
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                primer::card(ui).show(ui, |ui| {
                    primer::subheading(ui, "Channels in this pack");
                    for info in glaze_core::channel_pack::describe_channels(&self.pack_panel.pack) {
                        ui.horizontal(|ui| {
                            primer::mono(ui, format!("{}:", info.channel), p.fg_muted);
                            primer::mono(
                                ui,
                                if info.source.is_empty() {
                                    format!("constant {}", info.constant)
                                } else {
                                    info.source.clone()
                                },
                                p.fg_default,
                            );
                            if info.invert {
                                primer::badge(ui, "inverted", p.fg_accent, p.bg_accent_muted);
                            }
                        });
                    }
                    ui.add_space(4.0);
                    primer::caption(
                        ui,
                        "The pack is stored in the .glaze document (format v5) and renders during evaluation. Export targets write it as the packed map (T_<Name>_Packed.png in engine targets, packed.png in generic). CLI: glaze channel-pack; MCP: glaze_render_channel_pack / glaze_set_channel_pack.",
                    );
                });
            });
        });
    }

    fn meshbake_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        if !self.meshbake_panel.auto {
            self.meshbake_panel.auto = true;
            self.run_meshbake_panel(ctx);
        }
        let mut rerun = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "package-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Bake to mesh UVs")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "5 PBR maps", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "UV raster + dilation", p.fg_success, p.bg_success_muted);
            primer::badge(ui, "Per-face tangents", p.fg_muted, p.bg_neutral_muted);
            if let Some(report) = &self.meshbake_panel.report {
                primer::badge(
                    ui,
                    &format!("{:.1}% coverage", report.coverage_percent),
                    p.fg_accent,
                    p.bg_accent_muted,
                );
            }
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Rasterises an OBJ mesh UV layout and bakes basecolor, normal, roughness, metalness and AO with padding and UV island dilation. An optional low-poly cage OBJ adds simple high-to-low projection with a ray offset. FBX is not supported (OBJ only).",
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "MESH");
                    primer::text_edit(
                        ui,
                        &mut self.meshbake_panel.mesh_path,
                        "mesh.obj",
                        320.0,
                    );
                    primer::caption(ui, "CAGE (OPTIONAL)");
                    primer::text_edit(ui, &mut self.meshbake_panel.cage_path, "low.obj", 220.0);
                });
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "SIZE");
                    ui.add(
                        egui::DragValue::new(&mut self.meshbake_panel.size)
                            .range(64..=2048)
                            .speed(16),
                    );
                    primer::caption(ui, "PADDING");
                    ui.add(
                        egui::DragValue::new(&mut self.meshbake_panel.padding)
                            .range(0..=32)
                            .speed(1),
                    );
                    primer::caption(ui, "CAGE OFFSET");
                    ui.add(
                        egui::DragValue::new(&mut self.meshbake_panel.cage_offset)
                            .range(0.0..=10.0)
                            .speed(0.01)
                            .fixed_decimals(3),
                    );
                    if primer::primary_button(ui, "Bake", Some("sync-16")).clicked() {
                        rerun = true;
                    }
                });
                if let Some(err) = &self.meshbake_panel.error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        if rerun {
            self.meshbake_panel.auto = true;
            self.run_meshbake_panel(ctx);
        }
        ui.add_space(8.0);
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(310.0);
                let (rect, _) =
                    ui.allocate_exact_size(egui::vec2(300.0, 300.0), egui::Sense::hover());
                let rounding = egui::Rounding::same(6.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.meshbake_panel.preview {
                    let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                    ui.painter()
                        .image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "No atlas yet",
                        egui::FontId::proportional(11.0),
                        p.fg_muted,
                    );
                }
                ui.painter()
                    .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Baked basecolor atlas")
                        .font(primer::semibold_font(primer::TEXT_SM))
                        .color(p.fg_default),
                );
                primer::caption(
                    ui,
                    self.meshbake_panel
                        .report
                        .as_ref()
                        .map(|r| {
                            format!(
                                "{}x{} - {} triangles - padding {} px - layout {}",
                                r.size, r.size, r.triangles, r.padding, r.layout
                            )
                        })
                        .unwrap_or_else(|| {
                            "Press Bake to rasterise the mesh UV layout.".to_string()
                        }),
                );
            });
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                if let Some(report) = self.meshbake_panel.report.clone() {
                    primer::card(ui).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            primer::badge(
                                ui,
                                &format!("{:.2}% coverage", report.coverage_percent),
                                p.fg_success,
                                p.bg_success_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("{} covered px", report.rasterised_pixels),
                                p.fg_accent,
                                p.bg_accent_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("{} dilated px", report.dilated_pixels),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("{:.1} ms total", report.total_ms),
                                p.fg_accent,
                                p.bg_accent_muted,
                            );
                        });
                        ui.add_space(3.0);
                        primer::caption(
                            ui,
                            format!(
                                "raster {:.1} ms - encode {:.1} ms - tangents: {} - output {} bytes",
                                report.raster_ms,
                                report.encode_ms,
                                report.tangent_mode,
                                report.output_bytes
                            ),
                        );
                        if report.cage.is_some() {
                            primer::caption(
                                ui,
                                format!(
                                    "Cage projection: {} cage triangles, offset {}, {} hits, {} misses",
                                    report.cage_triangles,
                                    report.cage_offset,
                                    report.cage_hits,
                                    report.cage_misses
                                ),
                            );
                        }
                        ui.add_space(4.0);
                        egui::Grid::new("v250-meshbake-files-grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([12.0, 3.0])
                            .show(ui, |ui| {
                                for h in ["FILE", "MAP", "FORMAT", "BYTES"] {
                                    ui.label(
                                        RichText::new(h)
                                            .font(primer::semibold_font(primer::TEXT_XS))
                                            .color(p.fg_muted),
                                    );
                                }
                                ui.end_row();
                                for f in &report.files {
                                    ui.label(
                                        RichText::new(&f.file)
                                            .small()
                                            .monospace()
                                            .color(p.fg_default),
                                    );
                                    ui.label(RichText::new(&f.map).small().color(p.fg_default));
                                    ui.label(
                                        RichText::new(format!("{} {}", f.format, f.channels))
                                            .small()
                                            .color(p.fg_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!("{} B", f.bytes))
                                            .small()
                                            .monospace()
                                            .color(p.fg_default),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
                } else {
                    primer::card(ui).show(ui, |ui| {
                        primer::muted(
                            ui,
                            "Set an OBJ mesh path and press Bake to write the five maps and mesh-bake.json with a measured coverage report.",
                        );
                    });
                }
                ui.add_space(6.0);
                primer::caption(ui, format!("OUT {}", self.meshbake_panel.out_dir.display()));
            });
        });
    }

    fn run_bake(&mut self, ctx: &egui::Context) {
        let request = glaze_core::bake::BakeRequest {
            size: self.bake.preset.size(),
            format: self.bake.format,
            normal_convention: self.bake.normal,
            preset: Some(self.bake.preset.as_str().to_string()),
        };
        let project = self.editor.project().clone();
        let result = glaze_core::bake::bake_project(&project, &self.bake.out_dir, &request);
        match result {
            Ok(report) => {
                let base_path = self.bake.out_dir.join("basecolor.png");
                self.bake.preview = decode_png_for_texture(&base_path).map(|img| {
                    ctx.load_texture("v240-bake-basecolor", img, egui::TextureOptions::LINEAR)
                });
                self.bake.report = Some(report);
                self.bake.error = None;
            }
            Err(e) => {
                self.bake.report = None;
                self.bake.error = Some(e.one_line());
            }
        }
    }

    fn bake_center_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        if !self.bake.auto_baked {
            self.bake.auto_baked = true;
            if self.bake.report.is_none() {
                self.run_bake(ctx);
            }
        }
        let mut rerun = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "package-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Texture bake")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "5 maps", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "PNG + tiled EXR", p.fg_success, p.bg_success_muted);
            primer::badge(ui, "Lossless", p.fg_muted, p.bg_neutral_muted);
            if let Some(report) = &self.bake.report {
                primer::badge(
                    ui,
                    &format!("{}x{}", report.resolution, report.resolution),
                    p.fg_accent,
                    p.bg_accent_muted,
                );
            }
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Bakes basecolor, normal, roughness, metalness and AO from the material graph at 256, 512, 1024 or 2048 px. PNG is 8-bit lossless; EXR is half-float tiled OpenEXR (64x64 blocks, RLE lossless).",
        );
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "PRESET");
                    for preset in glaze_core::bake::BakePreset::ALL {
                        if primer::tab(
                            ui,
                            self.bake.preset == preset,
                            preset.label(),
                            "package-16",
                        )
                        .clicked()
                        {
                            self.bake.preset = preset;
                            rerun = true;
                        }
                    }
                    ui.add_space(8.0);
                    primer::caption(ui, "FORMAT");
                    for (format, label) in [
                        (glaze_core::bake::BakeFormat::Png, "PNG"),
                        (glaze_core::bake::BakeFormat::Exr, "EXR"),
                        (glaze_core::bake::BakeFormat::Both, "Both"),
                    ] {
                        if primer::tab(ui, self.bake.format == format, label, "image-16").clicked()
                        {
                            self.bake.format = format;
                        }
                    }
                    ui.add_space(8.0);
                    primer::caption(ui, "NORMAL");
                    for (normal, label) in [
                        (NormalConvention::OpenGl, "OpenGL"),
                        (NormalConvention::DirectX, "DirectX"),
                    ] {
                        if primer::tab(ui, self.bake.normal == normal, label, "sliders-16")
                            .clicked()
                        {
                            self.bake.normal = normal;
                        }
                    }
                    if primer::primary_button(ui, "Bake", Some("sync-16")).clicked() {
                        rerun = true;
                    }
                });
                primer::caption(ui, format!("OUT {}", self.bake.out_dir.display()));
                if let Some(err) = &self.bake.error {
                    ui.add_space(4.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        if rerun {
            self.run_bake(ctx);
        }
        ui.add_space(8.0);
        if let Some(report) = self.bake.report.clone() {
            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(190.0);
                    let (rect, _) = ui.allocate_exact_size(egui::vec2(180.0, 180.0), egui::Sense::hover());
                    let rounding = egui::Rounding::same(6.0);
                    ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                    if let Some(tex) = &self.bake.preview {
                        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
                        ui.painter().image(tex.id(), rect.shrink(1.0), uv, egui::Color32::WHITE);
                    }
                    ui.painter().rect_stroke(
                        rect,
                        rounding,
                        egui::Stroke::new(1.0_f32, p.border_muted),
                    );
                    ui.add_space(2.0);
                    primer::caption(ui, "basecolor.png preview");
                });
                ui.add_space(10.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width());
                    primer::card(ui).show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            primer::badge(
                                ui,
                                &format!("{} files + bake.json", report.files.len()),
                                p.fg_accent,
                                p.bg_accent_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("{} bytes total", report.output_bytes),
                                p.fg_success,
                                p.bg_success_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("total {:.1} ms", report.total_ms),
                                p.fg_accent,
                                p.bg_accent_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("eval {:.1} ms", report.eval_ms),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("encode {:.1} ms", report.encode_ms),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                        });
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new(format!(
                                "{} · {}x{} · preset {} · format {} · normal {}",
                                report.material,
                                report.resolution,
                                report.resolution,
                                report.preset.as_deref().unwrap_or("custom"),
                                report.image_format,
                                report.normal_convention.as_str()
                            ))
                            .font(primer::semibold_font(primer::TEXT_SM))
                            .color(p.fg_default),
                        );
                        primer::caption(
                            ui,
                            format!(
                                "Maps: {} · EXR tiled {}x{} half-float · measured on this machine",
                                report.maps.join(", "),
                                report.exr_tile_size,
                                report.exr_tile_size
                            ),
                        );
                    });
                });
            });
            ui.add_space(6.0);
            primer::subheading(ui, "Files and byte sizes");
            ui.add_space(2.0);
            egui::Frame::none()
                .fill(p.bg_default)
                .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .id_salt("bake-files-scroll")
                        .max_height(240.0)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            egui::Grid::new("bake-files-grid")
                                .num_columns(7)
                                .striped(true)
                                .spacing([12.0, 4.0])
                                .show(ui, |ui| {
                                    for h in [
                                        "FILE", "MAP", "FORMAT", "CHANNELS", "COLOR", "SIZE", "BYTES",
                                    ] {
                                        ui.label(
                                            RichText::new(h)
                                                .font(primer::semibold_font(primer::TEXT_XS))
                                                .color(p.fg_muted),
                                        );
                                    }
                                    ui.end_row();
                                    for f in &report.files {
                                        ui.label(
                                            RichText::new(&f.file)
                                                .small()
                                                .monospace()
                                                .color(p.fg_default),
                                        );
                                        ui.label(
                                            RichText::new(&f.map).small().color(p.fg_default),
                                        );
                                        ui.label(
                                            RichText::new(&f.format).small().color(p.fg_muted),
                                        );
                                        ui.label(
                                            RichText::new(&f.channels).small().color(p.fg_muted),
                                        );
                                        ui.label(
                                            RichText::new(&f.color_space)
                                                .small()
                                                .color(p.fg_muted),
                                        );
                                        ui.label(
                                            RichText::new(format!("{}x{}", f.width, f.height))
                                                .small()
                                                .color(p.fg_muted),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} B{}",
                                                f.bytes,
                                                if f.tiled { " · tiled" } else { "" }
                                            ))
                                            .small()
                                            .monospace()
                                            .color(p.fg_default),
                                        );
                                        ui.end_row();
                                    }
                                    ui.label(
                                        RichText::new("bake.json")
                                            .small()
                                            .monospace()
                                            .color(p.fg_muted),
                                    );
                                    ui.label(RichText::new("manifest").small().color(p.fg_muted));
                                    ui.label(RichText::new("json").small().color(p.fg_muted));
                                    ui.label(RichText::new("-").small().color(p.fg_muted));
                                    ui.label(RichText::new("-").small().color(p.fg_muted));
                                    ui.label(RichText::new("-").small().color(p.fg_muted));
                                    ui.label(
                                        RichText::new(format!("{} B", report.manifest_bytes))
                                            .small()
                                            .monospace()
                                            .color(p.fg_muted),
                                    );
                                    ui.end_row();
                                });
                        });
                });
            ui.add_space(4.0);
            primer::caption(
                ui,
                "CLI: glaze bake <file> --out DIR [--preset draft|game|hero|film] [--format png|exr|both]  ·  Batch: bake=true, bake_preset, bake_format  ·  MCP: glaze_bake_texture_set",
            );
        } else {
            primer::muted(ui, "Press Bake to write the texture set and measure bytes and time.");
        }
        let _ = ctx;
    }

    fn export_maps_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "image-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Exported maps (2D)")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "columns-16", "Hide the 2D map set")
                    .on_hover_text("Hide the 2D map set; show it again with Show 2D maps")
                    .clicked()
                {
                    self.show_2d_maps = false;
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::badge(
                ui,
                &format!("{} maps", self.preview.export_maps.len()),
                p.fg_accent,
                p.bg_accent_muted,
            );
            primer::badge(
                ui,
                &format!("{} px", self.preview.eval_res.max(1)),
                p.fg_muted,
                p.bg_neutral_muted,
            );
            let conv = if self.preview_convention == NormalConvention::OpenGl {
                "OpenGL normals"
            } else {
                "DirectX normals"
            };
            primer::badge(ui, conv, p.fg_muted, p.bg_neutral_muted);
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            primer::caption(ui, "TILING");
            if primer::tab(ui, !self.maps_tiled, "1x1", "table-16").clicked() {
                self.maps_tiled = false;
            }
            if primer::tab(ui, self.maps_tiled, "2x2", "table-16").clicked() {
                self.maps_tiled = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::caption(ui, "Same maps as the export set");
            });
        });
        ui.add_space(4.0);
        if self.preview.export_maps.is_empty() {
            primer::muted(
                ui,
                "The exported texture set appears here: base colour, height, normal, roughness, metallic, AO and ORM.",
            );
            return;
        }
        let gap = 8.0;
        let cols = 2usize;
        let tile_w = ((ui.available_width() - gap * (cols as f32 - 1.0)) / cols as f32).max(96.0);
        let tile_h = tile_w + 26.0;
        let maps: Vec<(String, String, egui::TextureId)> = self
            .preview
            .export_maps
            .iter()
            .map(|m| (m.key.to_string(), m.label.to_string(), m.texture.id()))
            .collect();
        let tiled = self.maps_tiled;
        let res = self.preview.eval_res;
        let uv = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
        for row in maps.chunks(cols) {
            ui.horizontal(|ui| {
                for (key, label, tex) in row {
                    ui.allocate_ui_with_layout(
                        egui::vec2(tile_w, tile_h),
                        egui::Layout::top_down(egui::Align::Min),
                        |ui| {
                            let (rect, resp) =
                                ui.allocate_exact_size(egui::vec2(tile_w, tile_w), egui::Sense::hover());
                            let rounding = egui::Rounding::same(5.0);
                            ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                            if tiled {
                                let hw = rect.width() * 0.5;
                                let hh = rect.height() * 0.5;
                                for (ix, iy) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
                                    let cell = egui::Rect::from_min_size(
                                        egui::pos2(rect.left() + ix * hw, rect.top() + iy * hh),
                                        egui::vec2(hw, hh),
                                    );
                                    ui.painter().image(*tex, cell, uv, egui::Color32::WHITE);
                                }
                            } else {
                                ui.painter().image(*tex, rect.shrink(1.0), uv, egui::Color32::WHITE);
                            }
                            ui.painter()
                                .rect_stroke(rect, rounding, egui::Stroke::new(1.0_f32, p.border_muted));
                            let _ = resp.on_hover_text(format!(
                                "Exported map '{key}' ({label}), previewed at {} px; the export set writes it at the chosen project size.",
                                res
                            ));
                            ui.add_space(2.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(label.clone())
                                        .font(primer::medium_font(primer::TEXT_SM))
                                        .color(p.fg_default),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        primer::mono(ui, key.to_string(), p.fg_muted);
                                    },
                                );
                            });
                        },
                    );
                    ui.add_space(gap);
                }
            });
            ui.add_space(6.0);
        }
    }

    // ---- UI: 3D preview viewport ---------------------------------------------
    fn node_error_banner_ui(&self, ui: &mut Ui, node_id: &str) {
        let problems: Vec<Problem> = self
            .problems()
            .into_iter()
            .filter(|p| p.node.as_deref() == Some(node_id))
            .collect();
        if problems.is_empty() {
            return;
        }
        let p = primer::pal(ui);
        for problem in problems {
            egui::Frame::none()
                .fill(p.bg_danger_muted)
                .stroke(egui::Stroke::new(1.0_f32, p.border_danger_muted))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "alert-16", p.fg_danger);
                        ui.label(
                            RichText::new(format!(
                                "{}: {}",
                                problem.error.code(),
                                problem.error.message
                            ))
                            .small()
                            .color(p.fg_danger),
                        );
                        if let Some(param) = &problem.param {
                            primer::badge(ui, param, p.fg_danger, p.bg_neutral_muted);
                        }
                    });
                });
            ui.add_space(4.0);
        }
    }

    fn script_center_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let project = self.editor.project().clone();
        let node_id = self
            .editor
            .selected()
            .filter(|id| {
                project
                    .node(id)
                    .map(|n| n.node_type == "pixel_script")
                    .unwrap_or(false)
            })
            .map(|s| s.to_string())
            .or_else(|| {
                project
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "pixel_script")
                    .map(|n| n.id.clone())
            });
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "pencil-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Scripting")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "pixel_script", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "per pixel", p.fg_muted, p.bg_neutral_muted);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::caption(
                    ui,
                    "Safe bounded script - runs once per pixel - errors link to the node",
                );
            });
        });
        ui.add_space(6.0);
        let Some(node_id) = node_id else {
            primer::muted(
                ui,
                "No pixel_script node in this project. Add pixel_script from the Adjustment tab in the palette.",
            );
            return;
        };
        let current = project
            .node(&node_id)
            .and_then(|n| n.params.get("script"))
            .and_then(|v| v.as_str())
            .unwrap_or("return in_a * 0.5 + 0.5;")
            .to_string();
        let key = format!("script-center:{node_id}");
        self.param_text_buffers
            .entry(key.clone())
            .or_insert(current);
        let errors: Vec<Problem> = self
            .problems()
            .into_iter()
            .filter(|p| p.node.as_deref() == Some(node_id.as_str()))
            .collect();

        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    primer::caption(ui, "SCRIPT EDITOR");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        primer::badge(
                            ui,
                            if errors.is_empty() { "valid" } else { "error" },
                            if errors.is_empty() {
                                p.fg_success
                            } else {
                                p.fg_danger
                            },
                            if errors.is_empty() {
                                p.bg_success_muted
                            } else {
                                p.bg_danger_muted
                            },
                        );
                        ui.label(
                            RichText::new(format!("node {node_id}"))
                                .monospace()
                                .small()
                                .color(p.fg_muted),
                        );
                    });
                });
                ui.add_space(4.0);
                let buf = self.param_text_buffers.get_mut(&key).unwrap();
                let resp = egui::ScrollArea::vertical()
                    .id_salt("script-center-editor")
                    .max_height(190.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(buf)
                                .font(egui::FontId::monospace(12.0))
                                .text_color(p.fg_default)
                                .desired_width(f32::INFINITY)
                                .desired_rows(6),
                        )
                    })
                    .inner;
                if resp.changed() {
                    self.param_text_before
                        .entry(key.clone())
                        .or_insert_with(|| self.editor.project().clone());
                    let _ = self
                        .editor
                        .set_param_live(&node_id, "script", json!(buf.clone()));
                }
                if resp.lost_focus() {
                    if let Some(before) = self.param_text_before.remove(&key) {
                        self.editor.commit_snapshot(before);
                    }
                }
            });
        ui.add_space(6.0);
        if errors.is_empty() {
            egui::Frame::none()
                .fill(p.bg_success_muted)
                .stroke(egui::Stroke::new(1.0_f32, p.border_success_emphasis))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "check-circle-16", p.fg_success);
                        ui.label(
                            RichText::new(
                                "Script compiled and evaluated. Preview and maps update live.",
                            )
                            .small()
                            .color(p.fg_success),
                        );
                    });
                });
        } else {
            for problem in &errors {
                egui::Frame::none()
                    .fill(p.bg_danger_muted)
                    .stroke(egui::Stroke::new(1.0_f32, p.border_danger_muted))
                    .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                    .inner_margin(egui::Margin::symmetric(8.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                            primer::paint_icon(ui.painter(), rect, "alert-16", p.fg_danger);
                            ui.label(
                                RichText::new(format!(
                                    "{}: {}",
                                    problem.error.code(),
                                    problem.error.message
                                ))
                                .small()
                                .color(p.fg_danger),
                            );
                            if let Some(param) = &problem.param {
                                primer::badge(ui, param, p.fg_danger, p.bg_neutral_muted);
                            }
                        });
                    });
                ui.add_space(4.0);
            }
        }
        ui.add_space(6.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                primer::caption(ui, "DOCUMENTED API");
                ui.add_space(4.0);
                ui.columns(2, |cols| {
                    cols[0].label(
                        RichText::new("INPUTS AND BUILTINS")
                            .font(primer::semibold_font(primer::TEXT_XS))
                            .color(p.fg_muted),
                    );
                    cols[0].label(
                        RichText::new("in_a, in_b       gray inputs\nsample_a(dx,dy)  wrapped neighbour\nsample_b(dx,dy)  wrapped neighbour\nu, v             pixel centre 0..1\nx, y, size       index and resolution\npi, tau          constants")
                            .monospace()
                            .small()
                            .color(p.fg_default),
                    );
                    cols[1].label(
                        RichText::new("SYNTAX AND FUNCTIONS")
                            .font(primer::semibold_font(primer::TEXT_XS))
                            .color(p.fg_muted),
                    );
                    cols[1].label(
                        RichText::new("let n = expr;  n = expr;  if/else\nwhile (cond) { ... }  return expr;\nout = expr;  // line comment\nsin cos tan asin acos atan atan2\nabs sqrt hypot floor ceil round fract\nlog exp sign min max pow step\nsmoothstep clamp mix lerp")
                            .monospace()
                            .small()
                            .color(p.fg_default),
                    );
                });
                ui.add_space(4.0);
                primer::caption(
                    ui,
                    "Limits: 4096 characters, 48 nesting depth, 512 steps and 256 loop iterations per pixel.",
                );
            });
        ui.add_space(6.0);
        let mut apply_example: Option<&'static str> = None;
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::symmetric(10.0, 8.0))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    primer::paint_icon(ui.painter(), rect, "book-16", p.fg_muted);
                    ui.add_space(2.0);
                    primer::caption(ui, "STARTING POINTS");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        primer::caption(ui, "Click a preset to load it into the node");
                    });
                });
                ui.add_space(4.0);
                for (label, code) in [
                    (
                        "Tile rings",
                        "let d = hypot(u - 0.5, v - 0.5); let ring = fract(d * 8.0 + in_a * 0.25); return smoothstep(0.45, 0.5, ring) * in_a;",
                    ),
                    (
                        "Posterize",
                        "let bands = floor(clamp(in_a, 0.0, 1.0) * 5.0 + 0.5) / 5.0; return mix(in_a, bands, 0.75);",
                    ),
                    (
                        "Neighbour edge",
                        "let e = abs(in_a - sample_a(1, 0)) + abs(in_a - sample_a(0, 1)); return clamp(e * 3.0 + in_a * 0.2, 0.0, 1.0);",
                    ),
                ] {
                    ui.horizontal(|ui| {
                        if primer::small_button_icon(ui, label, "book-16").clicked() {
                            apply_example = Some(code);
                        }
                        ui.label(
                            RichText::new(code)
                                .monospace()
                                .small()
                                .color(p.fg_muted),
                        );
                    });
                }
            });
        if let Some(code) = apply_example {
            if let Some(buf) = self.param_text_buffers.get_mut(&key) {
                *buf = code.to_string();
            }
            self.param_text_before
                .entry(key.clone())
                .or_insert_with(|| self.editor.project().clone());
            let _ = self.editor.set_param_live(&node_id, "script", json!(code));
        }
    }

    fn volume_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        primer::panel_header(ui, "stack-16", "Volume");
        ui.add_space(4.0);
        primer::caption(ui, "3D AND VOLUMETRIC NODES");
        ui.add_space(4.0);
        let nodes: Vec<(String, String, bool)> = self
            .editor
            .project()
            .nodes
            .iter()
            .filter(|n| n.node_type.starts_with("volume_") || n.node_type == "mesh_ao")
            .map(|n| {
                (
                    n.id.clone(),
                    n.node_type.clone(),
                    self.editor.selected() == Some(n.id.as_str()),
                )
            })
            .collect();
        let mut pick: Option<String> = None;
        for (id, ty, selected) in &nodes {
            egui::Frame::none()
                .fill(if *selected {
                    p.bg_accent_muted
                } else {
                    p.bg_default
                })
                .stroke(egui::Stroke::new(
                    1.0_f32,
                    if *selected {
                        p.border_accent_muted
                    } else {
                        p.border_default
                    },
                ))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::symmetric(6.0, 4.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let resp = primer::list_button(ui, id, true);
                        if resp.clicked() {
                            pick = Some(id.clone());
                        }
                    });
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                        let icon = if ty == "mesh_ao" {
                            "table-16"
                        } else {
                            "container-16"
                        };
                        primer::paint_icon(ui.painter(), rect, icon, p.fg_muted);
                        ui.label(RichText::new(ty).monospace().small().color(p.fg_muted));
                        if *selected {
                            primer::badge(ui, "active", p.fg_accent, p.bg_accent_muted);
                        }
                    });
                });
            ui.add_space(4.0);
        }
        if let Some(id) = pick {
            let _ = self.editor.select(Some(&id));
        }
        ui.add_space(4.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        primer::caption(ui, "VIEWPORT");
        for line in [
            "Plane displaced by the",
            "height channel. Drag the",
            "viewport to move the light.",
        ] {
            ui.label(RichText::new(line).small().color(p.fg_muted));
        }
        ui.add_space(4.0);
        for line in [
            "volume_noise  - 3D noise",
            "volume_sphere - 3D solid",
            "volume_fog    - fog field",
            "mesh_ao       - mesh AO",
        ] {
            ui.label(RichText::new(line).monospace().small().color(p.fg_muted));
        }
        ui.add_space(6.0);
        for line in [
            "Select a node, then edit",
            "its parameters in the Inspector.",
        ] {
            ui.label(RichText::new(line).small().color(p.fg_muted));
        }
    }

    fn preview3d_center_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let mut settings_changed = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "apps-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("3D preview")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(
                ui,
                self.preview3d.settings.mesh.as_str(),
                p.fg_accent,
                p.bg_accent_muted,
            );
            primer::badge(
                ui,
                self.preview3d.settings.environment.as_str(),
                p.fg_muted,
                p.bg_neutral_muted,
            );
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(ui, "MESH");
            for (mesh, label) in [
                (PreviewMesh::Sphere, "Sphere"),
                (PreviewMesh::Plane, "Plane"),
                (PreviewMesh::Cube, "Cube"),
            ] {
                if primer::tab(
                    ui,
                    self.preview3d.settings.mesh == mesh,
                    label,
                    "package-16",
                )
                .clicked()
                    && self.preview3d.settings.mesh != mesh
                {
                    self.preview3d.settings.mesh = mesh;
                    settings_changed = true;
                }
            }
            primer::hspace(ui, 8.0);
            primer::caption(ui, "ENVIRONMENT");
            for (env, label, icon) in [
                (PreviewEnvironment::Studio, "Studio", "paintbrush-16"),
                (PreviewEnvironment::Outdoor, "Outdoor", "sun-16"),
            ] {
                if primer::tab(ui, self.preview3d.settings.environment == env, label, icon)
                    .clicked()
                    && self.preview3d.settings.environment != env
                {
                    self.preview3d.settings.environment = env;
                    settings_changed = true;
                }
            }
            primer::hspace(ui, 8.0);
            if primer::small_button_icon(ui, "Reset light", "sync-16")
                .on_hover_text("Reset the light to yaw -35, pitch 40")
                .clicked()
            {
                let defaults = Preview3dSettings::default();
                self.preview3d.settings.light_yaw = defaults.light_yaw;
                self.preview3d.settings.light_pitch = defaults.light_pitch;
                settings_changed = true;
            }
            let maps_label = if self.show_2d_maps {
                "Hide 2D maps"
            } else {
                "Show 2D maps"
            };
            if primer::small_button_icon(ui, maps_label, "columns-16")
                .on_hover_text(
                    "Show the 2D preview of the exported texture set next to the 3D preview",
                )
                .clicked()
            {
                self.show_2d_maps = !self.show_2d_maps;
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(ui, "DISPLACEMENT");
            ui.label(RichText::new("Strength").small().color(p.fg_muted));
            if ui
                .add(
                    egui::DragValue::new(&mut self.preview3d.settings.displacement_strength)
                        .range(0.0..=2.0)
                        .speed(0.005)
                        .fixed_decimals(3),
                )
                .on_hover_text("Height displacement in mesh radius units (0 = flat surface)")
                .changed()
            {
                settings_changed = true;
            }
            ui.label(RichText::new("Midlevel").small().color(p.fg_muted));
            if ui
                .add(
                    egui::DragValue::new(&mut self.preview3d.settings.displacement_midlevel)
                        .range(0.0..=1.0)
                        .speed(0.01)
                        .fixed_decimals(2),
                )
                .on_hover_text("Height value that maps to the undisplaced surface")
                .changed()
            {
                settings_changed = true;
            }
            ui.label(RichText::new("Mesh density").small().color(p.fg_muted));
            if ui
                .add(
                    egui::DragValue::new(&mut self.preview3d.settings.mesh_density)
                        .range(8..=160)
                        .speed(1),
                )
                .on_hover_text("Subdivisions along the densest axis of the displaced mesh")
                .changed()
            {
                settings_changed = true;
            }
            if primer::small_button_icon(ui, "Reset", "sync-16")
                .on_hover_text("Reset displacement to strength 0, midlevel 0.5, density 32")
                .clicked()
            {
                let defaults = Preview3dSettings::default();
                self.preview3d.settings.displacement_strength = defaults.displacement_strength;
                self.preview3d.settings.displacement_midlevel = defaults.displacement_midlevel;
                self.preview3d.settings.mesh_density = defaults.mesh_density;
                settings_changed = true;
            }
            primer::hspace(ui, 8.0);
            primer::caption(ui, "EXPORT MESH");
            if primer::small_button_icon(ui, "OBJ", "upload-16")
                .on_hover_text("Export the displaced mesh as OBJ + MTL + texture maps")
                .clicked()
            {
                self.export_mesh_interactive(false);
            }
            if primer::small_button_icon(ui, "glTF", "upload-16")
                .on_hover_text("Export the displaced mesh as glTF 2.0 + BIN + texture maps")
                .clicked()
            {
                self.export_mesh_interactive(true);
            }
        });
        ui.add_space(4.0);
        let relief = if self.preview3d.settings.displacement_strength > 0.0 {
            format!(
                "Height-channel displacement active: strength {:.3}, midlevel {:.2}, {} mesh. ",
                self.preview3d.settings.displacement_strength,
                self.preview3d.settings.displacement_midlevel,
                self.preview3d.settings.mesh.as_str()
            )
        } else {
            "Displacement is off (strength 0); raise Strength to displace the mesh with the height channel. ".to_string()
        };
        primer::caption(
            ui,
            format!(
                "{relief}Drag inside the viewport to move the light around the model. The channel set is evaluated at 256 px; the normal convention follows the Live preview control."
            ),
        );
        ui.add_space(8.0);
        let avail = ui.available_size();
        let show_maps = self.show_2d_maps;
        let maps_width = if show_maps {
            (avail.x * 0.44).clamp(260.0, 400.0)
        } else {
            0.0
        };
        let side = (avail.x - maps_width - 24.0)
            .min(avail.y - 62.0)
            .clamp(200.0, 640.0);
        ui.horizontal_top(|ui| {
            if show_maps {
                ui.vertical(|ui| {
                    ui.set_width(maps_width);
                    ui.set_max_height(avail.y - 6.0);
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            self.export_maps_panel_ui(ui);
                        });
                });
                ui.add_space(8.0);
            }
            ui.vertical(|ui| {
                let (rect, resp) =
                    ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
                let rounding = egui::Rounding::same(8.0);
                ui.painter().rect_filled(rect, rounding, p.canvas_bg);
                if let Some(tex) = &self.preview3d.texture {
                    ui.painter().image(
                        tex.id(),
                        rect,
                        egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                        egui::Color32::WHITE,
                    );
                } else if let Some(err) = &self.preview3d.error {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        format!("3D preview unavailable\n{err}"),
                        primer::medium_font(primer::TEXT_SM),
                        p.fg_danger,
                    );
                } else {
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        "Rendering 3D preview...",
                        primer::medium_font(primer::TEXT_SM),
                        p.fg_muted,
                    );
                }
                ui.painter().rect_stroke(
                    rect,
                    rounding,
                    egui::Stroke::new(1.0_f32, p.border_muted),
                );
                if resp.dragged() {
                    let delta = resp.drag_delta();
                    self.preview3d.settings.light_yaw -= delta.x * 0.45;
                    self.preview3d.settings.light_pitch =
                        (self.preview3d.settings.light_pitch + delta.y * 0.35).clamp(-10.0, 85.0);
                    settings_changed = true;
                }
                if resp.hovered() || resp.dragged() {
                    let cursor = if resp.dragged() {
                        egui::CursorIcon::Grabbing
                    } else {
                        egui::CursorIcon::Grab
                    };
                    ui.ctx().set_cursor_icon(cursor);
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    primer::badge(
                        ui,
                        &format!(
                            "Light yaw {:.0} / pitch {:.0}",
                            self.preview3d.settings.light_yaw, self.preview3d.settings.light_pitch
                        ),
                        p.fg_muted,
                        p.bg_neutral_muted,
                    );
                    if let Some(info) = &self.preview3d.info {
                        let text = if self.preview3d.software {
                            format!("{info} - software rasteriser")
                        } else {
                            info.clone()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(text).small().color(
                                if self.preview3d.software {
                                    p.fg_attention
                                } else {
                                    p.fg_muted
                                },
                            ))
                            .truncate(),
                        );
                    } else {
                        primer::caption(ui, "Background worker rendering");
                    }
                });
                if let Some(err) = &self.preview3d.error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
            });
        });
        if settings_changed {
            ui.ctx().request_repaint();
        }
    }

    // ---- UI: preview -----------------------------------------------------------
    fn preview_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let preview_size = (ui.available_width() - 8.0).clamp(180.0, 304.0);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "image-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Live preview")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::badge(
                    ui,
                    &format!("eval {} px", self.preview.eval_res),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
        });
        ui.add_space(4.0);
        // Histogram of the selected final map from real rendered pixels (v3.7.0).
        let map_key = MAP_KEYS[self.preview_map];
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "graph-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Map histogram")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                primer::badge(
                    ui,
                    &format!("{} bins", glaze_core::HISTOGRAM_DEFAULT_BINS),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
        });
        if let Some(err) = &self.preview.eval_error {
            primer::muted(ui, &format!("No histogram: {}", err.error.message));
        } else if let Some(hist) = self.preview_map_histogram(map_key) {
            let width = ui.available_width().clamp(180.0, 300.0);
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(width, 64.0),
                egui::Sense::hover(),
            );
            levels::paint_histogram(ui.painter(), rect, &p, &hist, None, &[]);
            ui.label(
                RichText::new(format!(
                    "{}: min {:.4}  max {:.4}  mean {:.4}  median {:.4}",
                    hist.map, hist.min, hist.max, hist.mean, hist.median
                ))
                .font(egui::FontId::monospace(primer::TEXT_XS))
                .color(p.fg_muted),
            );
            primer::caption(
                ui,
                &format!("{} pixels from real rendered pixels", hist.pixels),
            );
        } else {
            primer::muted(ui, "No final map evaluated yet.");
        }
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        ui.add_space(4.0);
        if let Some(tex) = &self.preview.lit {
            primer::card(ui)
                .inner_margin(egui::Margin::same(4.0))
                .show(ui, |ui| {
                    ui.add(egui::Image::new((
                        tex.id(),
                        egui::vec2(preview_size, preview_size),
                    )));
                });
        } else if let Some(err) = &self.preview.eval_error {
            ui.colored_label(
                p.fg_danger,
                format!("Cannot evaluate the graph:\n{}", err.error.message),
            );
        } else if let Some(err) = &self.preview.lit_error {
            ui.colored_label(p.fg_danger, format!("Lit preview unavailable:\n{err}"));
        } else {
            ui.allocate_space(egui::vec2(preview_size, 60.0));
            primer::muted(ui, "No lit preview yet.");
        }
        if let Some(info) = &self.preview.info {
            let text = if self.preview.software {
                format!("{info} - software rasteriser (no hardware GPU)")
            } else {
                info.clone()
            };
            ui.label(RichText::new(text).small().color(if self.preview.software {
                p.fg_attention
            } else {
                p.fg_muted
            }));
        }
        if let Some(backend) = &self.preview.backend {
            ui.label(RichText::new(backend.clone()).small().color(p.fg_muted));
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(
                RichText::new("2x2 tiled")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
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
            ui.add_space(4.0);
            primer::card(ui)
                .inner_margin(egui::Margin::same(4.0))
                .show(ui, |ui| {
                    ui.add(egui::Image::new((tex.id(), egui::vec2(160.0, 160.0))));
                });
        }
    }

    // ---- UI: inspector ---------------------------------------------------------
    fn inspector_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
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
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "sliders-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Inspector")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::small_button_icon(ui, "Delete", "trash-16")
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
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&node.id).monospace().color(p.fg_default));
            primer::badge(
                ui,
                &spec.id,
                primer::category_color(&p, spec.category),
                p.bg_neutral_muted,
            );
        });
        let curve_editor_node = node.node_type == "bezier_curve"
            || !glaze_core::nodes::node_curve_params(&node.node_type).is_empty();
        if !curve_editor_node {
            ui.label(RichText::new(spec.doc).small().color(p.fg_muted));
        }
        self.node_error_banner_ui(ui, &node_id);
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
            ui.label(RichText::new("Label").small().color(p.fg_muted));
            let buf = &mut self.label_edit.as_mut().unwrap().1;
            let resp = primer::text_edit(ui, buf, &node.id, 170.0);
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

        // Curve, path and Bezier editors sit before the parameter rows so the
        // canvas is visible without scrolling in the inspector at 1440x900 and 1280x800.
        if node.node_type == "bezier_curve" {
            ui.add_space(8.0);
            primer::subheading(ui, "Bezier curve editor");
            self.bezier_curve_editor_ui(ui, &node_id, &spec, &node.params, 220.0);
        }
        let curve_params = glaze_core::nodes::node_curve_params(&node.node_type);
        if !curve_params.is_empty() {
            ui.add_space(8.0);
            let is_path = matches!(
                curve_params.first().map(|(_, k)| *k),
                Some(glaze_core::nodes::CurveParamKind::Path)
            );
            primer::subheading(ui, if is_path { "Path editor" } else { "Curve editor" });
            let mut param_name = curve_params[0].0;
            if curve_params.len() > 1 {
                let current = self.curve_active_param.clone().unwrap_or_default();
                if curve_params.iter().any(|(n, _)| *n == current) {
                    param_name = curve_params.iter().find(|(n, _)| *n == current).map(|(n, _)| *n).unwrap();
                }
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "Channel:");
                    for (name, _) in curve_params {
                        let label = name.trim_start_matches("curve_").to_ascii_uppercase();
                        if primer::small_button_enabled(ui, true, &label, None).clicked() {
                            self.curve_active_param = Some((*name).to_string());
                            self.curve_point_sel = None;
                            self.curve_error = None;
                            self.param_text_buffers.remove(&format!("text:{node_id}:{name}"));
                        }
                    }
                });
            }
            let default_text = spec
                .params
                .iter()
                .find(|param| param.name == param_name)
                .and_then(|param| match param.kind {
                    ParamKind::Text { default } => Some(default),
                    _ => None,
                })
                .unwrap_or("");
            self.curve_points_editor_ui(
                ui,
                &node_id,
                param_name,
                &node.params,
                default_text,
                is_path,
                true,
                220.0,
            );
        }

        // Levels editor sits before the parameter rows (v3.7.0).
        if levels::levels_kind(&node.node_type).is_some() {
            ui.add_space(8.0);
            self.levels_editor_ui(ui, &node_id, &node.node_type, &node.params);
        }

        // Parameters.
        ui.add_space(8.0);
        primer::subheading(ui, "Parameters");
        if spec.params.is_empty() {
            primer::muted(ui, "This node has no parameters.");
        }
        for param in spec.params {
            self.param_row(ui, &node_id, &spec, param, &node.params);
        }
        if node.node_type == "shape_curve" {
            ui.add_space(8.0);
            primer::subheading(ui, "Bezier viewport");
            let default_shapes = spec
                .params
                .iter()
                .find(|param| param.name == "shapes")
                .and_then(|param| match param.kind {
                    ParamKind::Text { default } => Some(default),
                    _ => None,
                })
                .unwrap_or("");
            self.curve_editor_ui(ui, &node_id, &node.params, default_shapes);
        }

        // Connections.
        ui.add_space(8.0);
        primer::subheading(ui, "Connections");
        for port in spec.inputs {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}:", port.name))
                        .monospace()
                        .small()
                        .color(p.fg_muted),
                );
                match project.input_connection(&node.id, port.name) {
                    Some(conn) => {
                        ui.label(
                            RichText::new(format!("{}.{}", conn.from_node, conn.from_port))
                                .monospace()
                                .small()
                                .color(p.fg_accent),
                        );
                        if primer::tiny_icon_button(ui, "x-16", "Disconnect").clicked() {
                            let _ = self.editor.disconnect(&node_id, port.name);
                            self.status = format!("Disconnected {node_id}.{}", port.name);
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(if port.optional { "optional" } else { "missing" })
                                .small()
                                .color(if port.optional {
                                    p.fg_muted
                                } else {
                                    p.fg_danger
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
                    .color(p.fg_muted),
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
        let p = primer::pal(ui);
        let accent = if group_id.is_some() {
            p.fg_attention
        } else {
            primer::category_color(&p, category)
        };
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "sliders-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Inspector")
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_default),
            );
            if plugin_supplied {
                primer::badge(ui, "PLUGIN", p.fg_success, p.bg_success_muted);
            } else if group_id.is_some() {
                primer::badge(ui, "GROUP", p.fg_attention, p.bg_attention_muted);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::small_button_icon(ui, "Delete", "trash-16")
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
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(&node.id).monospace().color(p.fg_default));
            primer::badge(ui, subtitle, accent, p.bg_neutral_muted);
        });
        ui.label(
            RichText::new(format!("{display} - {doc}"))
                .small()
                .color(p.fg_muted),
        );
        if let Some(gid) = group_id {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if primer::button_with_icon(ui, "Open nested view", "chevron-right-16")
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
                if primer::button(ui, "Ungroup")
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
            primer::caption(ui, "Edit exposed ports in the Groups panel.");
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
            ui.label(RichText::new("Label").small().color(p.fg_muted));
            let buf = &mut self.label_edit.as_mut().unwrap().1;
            let resp = primer::text_edit(ui, buf, &node.id, 170.0);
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
        ui.add_space(8.0);
        primer::subheading(ui, "Parameters");
        if params.is_empty() {
            primer::muted(
                ui,
                if group_id.is_some() {
                    "This group exposes no parameters."
                } else {
                    "This node has no parameters."
                },
            );
        }
        for info in params {
            self.param_row_info(ui, node_id, info, &node.params);
        }

        // Connections.
        ui.add_space(8.0);
        primer::subheading(ui, "Connections");
        for port in inputs {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{}:", port.name))
                        .monospace()
                        .small()
                        .color(p.fg_muted),
                );
                match project.input_connection(&node.id, &port.name) {
                    Some(conn) => {
                        ui.label(
                            RichText::new(format!("{}.{}", conn.from_node, conn.from_port))
                                .monospace()
                                .small()
                                .color(p.fg_accent),
                        );
                        if primer::tiny_icon_button(ui, "x-16", "Disconnect").clicked() {
                            let _ = self.editor.disconnect(node_id, &port.name);
                            self.status = format!("Disconnected {node_id}.{}", port.name);
                        }
                    }
                    None => {
                        ui.label(
                            RichText::new(if port.optional { "optional" } else { "missing" })
                                .small()
                                .color(if port.optional {
                                    p.fg_muted
                                } else {
                                    p.fg_danger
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
                    .color(p.fg_muted),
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
        let p = primer::pal(ui);
        let name = info.name.clone();
        ui.horizontal(|ui| {
            ui.label(RichText::new(&name).monospace().small().color(p.fg_muted))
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
                    if primer::toggle(ui, &mut v, "") {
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
                            .color(p.fg_muted),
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
                    let resp = primer::text_edit(ui, buf, "", 150.0);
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
                && primer::tiny_icon_button(ui, "sync-16", "Reset to the default value").clicked()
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
        let p = primer::pal(ui);
        primer::panel_header(ui, "project-16", "Project");
        primer::caption(ui, "Select a node on the canvas to edit its parameters.");
        ui.add_space(8.0);
        egui::Grid::new("project-settings-grid")
            .num_columns(2)
            .spacing([10.0, 6.0])
            .show(ui, |ui| {
                ui.label(RichText::new("Name").small().color(p.fg_muted));
                let key = "project-name".to_string();
                self.param_text_buffers
                    .entry(key.clone())
                    .or_insert_with(|| project.name.clone());
                let buf = self.param_text_buffers.get_mut(&key).unwrap();
                let resp = primer::text_edit(ui, buf, "Project name", 170.0);
                if resp.lost_focus() && resp.changed() {
                    if let Err(e) = self.editor.set_name(buf) {
                        self.status = e.one_line();
                    }
                }
                ui.end_row();

                ui.label(RichText::new("Resolution").small().color(p.fg_muted));
                ui.horizontal(|ui| {
                    let mut res = project.resolution;
                    let resp = ui.add(egui::DragValue::new(&mut res).range(64..=4096).speed(8));
                    if resp.changed() && res != project.resolution {
                        if let Err(e) = self.editor.set_resolution(res) {
                            self.status = e.one_line();
                        }
                    }
                    ui.label(RichText::new("px").small().color(p.fg_muted));
                });
                ui.end_row();

                ui.label(RichText::new("Seed").small().color(p.fg_muted));
                let mut seed = project.seed;
                let resp = ui.add(egui::DragValue::new(&mut seed).speed(1));
                if resp.changed() && seed != project.seed {
                    if let Err(e) = self.editor.set_seed(seed) {
                        self.status = e.one_line();
                    }
                }
                ui.end_row();
            });
        ui.add_space(8.0);
        ui.label(
            RichText::new(format!(
                "Nodes: {}   Connections: {}",
                project.nodes.len(),
                project.connections.len()
            ))
            .small()
            .color(p.fg_default),
        );
        ui.label(
            RichText::new(format!(
                "File: {}",
                self.path
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "(not saved yet)".to_string())
            ))
            .small()
            .color(p.fg_muted),
        );
        let problems = self.problems();
        if problems.is_empty() {
            primer::notice(ui, primer::NoticeKind::Success, "Graph is valid.");
        } else {
            primer::notice(
                ui,
                primer::NoticeKind::Danger,
                &format!("{} problem(s) - see the error list below.", problems.len()),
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
        let p = primer::pal(ui);
        let name = param.name;
        if matches!(param.kind, ParamKind::Text { .. }) && (name == "script" || name == "graph") {
            let current = raw
                .get(name)
                .cloned()
                .unwrap_or_else(|| param.kind.default_json());
            let cur = current.as_str().unwrap_or("").to_string();
            let key = format!("text:{node_id}:{name}");
            self.param_text_buffers.entry(key.clone()).or_insert(cur);
            ui.label(RichText::new(name).monospace().small().color(p.fg_muted))
                .on_hover_text(param.doc);
            let rows = if name == "graph" { 7 } else { 8 };
            let buf = self.param_text_buffers.get_mut(&key).unwrap();
            let resp = egui::ScrollArea::vertical()
                .id_salt(format!("param-scroll-{node_id}-{name}"))
                .max_height(128.0)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(buf)
                            .font(egui::FontId::monospace(11.0))
                            .text_color(p.fg_default)
                            .desired_width(f32::INFINITY)
                            .desired_rows(rows),
                    )
                })
                .inner;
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
            ui.add_space(4.0);
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new(name).monospace().small().color(p.fg_muted))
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
                    if primer::toggle(ui, &mut v, "") {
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
                            .color(p.fg_muted),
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
                    let resp = primer::text_edit(ui, buf, "", 150.0);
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
                && primer::tiny_icon_button(ui, "sync-16", "Reset to the default value").clicked()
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
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "alert-16", p.fg_danger);
            ui.add_space(2.0);
            ui.label(
                RichText::new(format!("Errors ({})", problems.len()))
                    .font(primer::semibold_font(primer::TEXT_SM))
                    .color(p.fg_danger),
            );
            primer::caption(
                ui,
                "Select Locate to jump to the node and highlight the port that causes the error.",
            );
        });
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .max_height(92.0)
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (i, problem) in problems.iter().enumerate() {
                    egui::Frame::none()
                        .fill(p.bg_danger_muted)
                        .stroke(egui::Stroke::new(1.0_f32, p.border_danger_muted))
                        .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                        .inner_margin(egui::Margin::symmetric(8.0, 5.0))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                if problem.has_location()
                                    && primer::small_button_icon(ui, "Locate", "location-16")
                                        .clicked()
                                {
                                    self.status = format!("locate:{i}");
                                }
                                ui.label(
                                    RichText::new(format!(
                                        "{}  {}",
                                        problem.error.code(),
                                        problem.error.message
                                    ))
                                    .monospace()
                                    .small()
                                    .color(p.fg_danger),
                                );
                                if let Some(node) = &problem.node {
                                    let target = match (&problem.port, &problem.param) {
                                        (Some(port), _) => format!("{node}.{port}"),
                                        (None, Some(param)) => format!("{node}.{param}"),
                                        _ => node.clone(),
                                    };
                                    ui.label(
                                        RichText::new(target)
                                            .monospace()
                                            .small()
                                            .color(p.fg_accent),
                                    );
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
            });
    }

    // ---- UI: groups panel -----------------------------------------------------
    fn groups_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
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
            Flatten(String),
            Back,
            RenameGroup {
                group: String,
                name: String,
            },
            MovePort {
                group: String,
                is_input: bool,
                name: String,
                index: usize,
            },
            DissolveGroup(String),
        }
        let project = self.editor.project().clone();
        let view = self.editor.view_project();
        let current_group = self.editor.group_view_stack().last().cloned();
        let selected_def = current_group
            .clone()
            .or_else(|| self.editor.selected_group().map(|s| s.to_string()));
        let selected_instance = self.editor.selected().map(|s| s.to_string());
        let group_sel = self.editor.group_selection().to_vec();
        let mut name_buf = self.group_name_buffer.clone();
        let mut buffers = std::mem::take(&mut self.expose_name_buffers);
        let mut action: Option<Act> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "stack-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Groups")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Groups").clicked() {
                    self.show_groups_panel = false;
                }
                primer::badge(
                    ui,
                    &format!(
                        "{} defs · {} instances",
                        project.groups.len(),
                        project
                            .nodes
                            .iter()
                            .filter(|n| n.node_type == GROUP_NODE_TYPE)
                            .count()
                    ),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
        });
        primer::caption(
            ui,
            "Saved subgraphs stored in the .glaze document. Group nodes draw as one node with their exposed ports.",
        );
        if !self.group_message.is_empty() {
            ui.add_space(6.0);
            primer::notice(
                ui,
                if self.group_message_error {
                    primer::NoticeKind::Danger
                } else {
                    primer::NoticeKind::Success
                },
                &self.group_message,
            );
        }
        if let Some(gid) = &current_group {
            let def = project.groups.iter().find(|g| &g.id == gid);
            let gname = def.map(|g| g.name.clone()).unwrap_or_else(|| gid.clone());
            ui.add_space(6.0);
            egui::Frame::none()
                .fill(p.bg_accent_muted)
                .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "workflow-16", p.fg_accent);
                        ui.label(
                            RichText::new("Nested graph editing")
                                .font(primer::semibold_font(primer::TEXT_SM))
                                .color(p.fg_default),
                        );
                        primer::badge(ui, gid, p.fg_muted, p.bg_neutral_muted);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primer::small_button_icon(ui, "Back", "chevron-left-16")
                                .on_hover_text("Leave this nested graph and return one level")
                                .clicked()
                            {
                                action = Some(Act::Back);
                            }
                        });
                    });
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Name").small().color(p.fg_muted));
                        let key = format!("title:{gid}");
                        let buf = buffers.entry(key).or_insert_with(|| gname.clone());
                        let resp = primer::text_edit(ui, buf, "Group name", 150.0);
                        if resp.lost_focus() && buf.trim() != gname && !buf.trim().is_empty() {
                            action = Some(Act::RenameGroup {
                                group: gid.clone(),
                                name: buf.trim().to_string(),
                            });
                        }
                        if primer::danger_button(ui, "Dissolve", Some("trash-16"))
                            .on_hover_text(
                                "Flatten every instance of this group into plain nodes and remove the definition",
                            )
                            .clicked()
                        {
                            action = Some(Act::DissolveGroup(gid.clone()));
                        }
                    });
                    primer::caption(
                        ui,
                        "Add, move, connect and delete nodes freely in this nested graph. Edits save into the group definition, and the grouped project saves and reopens without loss.",
                    );
                });
        }
        ui.add_space(6.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        primer::subheading(
            ui,
            if current_group.is_some() {
                "1. Select nodes in this nested graph to group"
            } else {
                "1. Select top-level nodes to group"
            },
        );
        egui::ScrollArea::vertical()
            .id_salt("groups-node-select")
            .max_height(108.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for n in &view.nodes {
                    let mut checked = group_sel.contains(&n.id);
                    let label = format!("{}  [{}]", n.id, n.node_type);
                    if primer::checkbox(ui, &mut checked, &label) {
                        action = Some(Act::ToggleSelect(n.id.clone()));
                    }
                }
            });
        ui.horizontal(|ui| {
            ui.label(RichText::new("Name").small().color(p.fg_muted));
            primer::text_edit(ui, &mut name_buf, "Group name", 170.0);
            let can_create = !group_sel.is_empty() && !name_buf.trim().is_empty();
            if primer::button_enabled(ui, can_create, "Create Group", Some("plus-16"))
                .on_hover_text("Replace the selected nodes with one group instance and expose its boundary connections")
                .clicked()
            {
                action = Some(Act::Create);
            }
        });
        if group_sel.is_empty() {
            primer::caption(
                ui,
                "Tip: tick one or more nodes above. When none are ticked, the canvas selection is used.",
            );
        }
        ui.add_space(6.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        primer::subheading(ui, "2. Group definitions");
        if project.groups.is_empty() {
            primer::muted(ui, "No groups yet. Select nodes and press Create Group.");
        }
        for def in &project.groups {
            let label = format!("{}  ({}) - {} node(s)", def.name, def.id, def.nodes.len());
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
                ui.add_space(6.0);
                ui.label(
                    RichText::new(format!("Exposed ports · {}", def.name))
                        .font(primer::semibold_font(primer::TEXT_XS))
                        .color(p.fg_default),
                );
                let ports: Vec<InternalGroupPort> = self.editor.group_internal_ports(def_id);
                let rename_port_snapshot = def.clone();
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
                                if primer::checkbox(ui, &mut on, &label) {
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
                                    let resp = primer::text_edit(ui, buf, "", 104.0);
                                    if resp.lost_focus() && buf.trim() != exposed {
                                        action = Some(Act::RenamePort {
                                            group: def_id.to_string(),
                                            is_input: p.is_input,
                                            old: exposed.clone(),
                                            new: buf.trim().to_string(),
                                        });
                                    }
                                    let list = if p.is_input {
                                        &rename_port_snapshot.inputs
                                    } else {
                                        &rename_port_snapshot.outputs
                                    };
                                    let idx = list.iter().position(|gp| &gp.name == exposed);
                                    let up_ok = idx.is_some_and(|i| i > 0);
                                    let down_ok = idx.is_some_and(|i| i + 1 < list.len());
                                    if primer::tiny_icon_button_enabled(
                                        ui,
                                        up_ok,
                                        "chevron-up-16",
                                        "Move this exposed port up",
                                    )
                                    .clicked()
                                    {
                                        if let Some(i) = idx {
                                            action = Some(Act::MovePort {
                                                group: def_id.to_string(),
                                                is_input: p.is_input,
                                                name: exposed.clone(),
                                                index: i - 1,
                                            });
                                        }
                                    }
                                    if primer::tiny_icon_button_enabled(
                                        ui,
                                        down_ok,
                                        "chevron-down-16",
                                        "Move this exposed port down",
                                    )
                                    .clicked()
                                    {
                                        if let Some(i) = idx {
                                            action = Some(Act::MovePort {
                                                group: def_id.to_string(),
                                                is_input: p.is_input,
                                                name: exposed.clone(),
                                                index: i + 1,
                                            });
                                        }
                                    }
                                    if primer::tiny_icon_button(
                                        ui,
                                        "x-16",
                                        "Hide this exposed port",
                                    )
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
                            primer::muted(ui, "This group has no internal input/output ports.");
                        }
                    });
                primer::caption(
                    ui,
                    "Tick a port to expose it; edit the exposed name; up/down reorder exposed ports; the X button hides it.",
                );
            }
        }
        ui.add_space(6.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        primer::subheading(
            ui,
            if current_group.is_some() {
                "3. Instances in this nested graph"
            } else {
                "3. Group instances"
            },
        );
        let instances: Vec<&Node> = view
            .nodes
            .iter()
            .filter(|n| n.node_type == GROUP_NODE_TYPE)
            .collect();
        if instances.is_empty() {
            primer::muted(ui, "No group instances on the canvas.");
        }
        for n in instances {
            let gname = n
                .group
                .as_deref()
                .and_then(|gid| project.groups.iter().find(|g| g.id == gid))
                .map(|g| g.name.clone())
                .unwrap_or_else(|| "(missing group)".to_string());
            ui.horizontal(|ui| {
                let label = format!("{}  ->  {}", n.label(), gname);
                if ui
                    .selectable_label(
                        selected_instance.as_deref() == Some(n.id.as_str()),
                        RichText::new(label).small(),
                    )
                    .clicked()
                {
                    action = Some(Act::SelectInstance(n.id.clone()));
                }
                if primer::tiny_icon_button(ui, "chevron-right-16", "Open nested group view").clicked() {
                    action = Some(Act::Open(n.id.clone()));
                }
                if primer::small_button(ui, "Ungroup")
                    .on_hover_text("Expand this instance into top-level nodes (keeps the group definition)")
                    .clicked()
                {
                    action = Some(Act::Ungroup(n.id.clone()));
                }
                if primer::small_button(ui, "Flatten")
                    .on_hover_text("Bake this group instance, including nested groups, into plain nodes without changing the rendered output")
                    .clicked()
                {
                    action = Some(Act::Flatten(n.id.clone()));
                }
            });
        }
        ui.add_space(6.0);
        primer::caption(
            ui,
            "Double-click a group node on the canvas or press Open to enter its nested view.",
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
            Some(Act::Flatten(id)) => match self.editor.flatten_group_node(&id) {
                Ok(ids) => {
                    self.canvas.request_fit();
                    self.group_message =
                        format!("Flattened '{id}' into {} plain node(s)", ids.len());
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::Back) => {
                if self.editor.back_group_view() {
                    self.canvas.request_fit();
                    self.group_message = "Returned to the parent graph".to_string();
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                }
            }
            Some(Act::RenameGroup { group, name }) => {
                match self.editor.rename_group_definition(&group, &name, None) {
                    Ok(()) => {
                        self.group_message = format!("Renamed group '{group}' to '{name}'");
                        self.group_message_error = false;
                        self.expose_name_buffers.clear();
                        self.status = self.group_message.clone();
                    }
                    Err(e) => {
                        self.group_message = e.one_line();
                        self.group_message_error = true;
                        self.status = self.group_message.clone();
                    }
                }
            }
            Some(Act::MovePort {
                group,
                is_input,
                name,
                index,
            }) => match self
                .editor
                .reorder_exposed_port_for(&group, is_input, &name, index)
            {
                Ok(()) => {
                    self.group_message =
                        format!("Moved exposed port '{name}' to index {index} on group '{group}'");
                    self.group_message_error = false;
                    self.status = self.group_message.clone();
                }
                Err(e) => {
                    self.group_message = e.one_line();
                    self.group_message_error = true;
                    self.status = self.group_message.clone();
                }
            },
            Some(Act::DissolveGroup(group)) => {
                match self.editor.dissolve_group_definition(&group) {
                    Ok(ids) => {
                        self.canvas.request_fit();
                        self.group_message =
                            format!("Dissolved group '{group}' into {} plain node(s)", ids.len());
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
            None => {}
        }
    }

    // ---- UI: packs panel -----------------------------------------------------
    fn refresh_reuse_presets(&mut self) {
        self.reuse.dir = reuse::resolve_reuse_dir(None);
        match reuse::list_presets(&self.reuse.dir) {
            Ok(list) => {
                self.reuse.presets = list;
                self.reuse.error = None;
            }
            Err(e) => {
                self.reuse.presets.clear();
                self.reuse.error = Some(e.one_line());
            }
        }
        self.reuse.refreshed = true;
        let project = self.editor.project().clone();
        let selected = self.editor.selected().map(|s| s.to_string());
        let ok = project.nodes.iter().any(|n| {
            n.id == self.reuse.save_node
                && match self.reuse.save_kind {
                    ReuseKind::Material => n.node_type == "material",
                    ReuseKind::Graph => n.node_type != "material",
                }
        });
        if !ok {
            self.reuse.save_node = match self.reuse.save_kind {
                ReuseKind::Material => project
                    .nodes
                    .iter()
                    .find(|n| n.node_type == "material")
                    .map(|n| n.id.clone()),
                ReuseKind::Graph => selected
                    .filter(|id| {
                        project
                            .node(id)
                            .map(|n| n.node_type != "material")
                            .unwrap_or(false)
                    })
                    .or_else(|| {
                        project
                            .nodes
                            .iter()
                            .rev()
                            .find(|n| n.node_type != "material")
                            .map(|n| n.id.clone())
                    }),
            }
            .unwrap_or_default();
        }
    }

    fn start_design(&mut self, _ctx: &egui::Context) {
        let prompt = self.design.prompt.trim().to_string();
        self.design.inserted_note = None;
        self.design.result = None;
        self.design.thumbnails.clear();
        self.design.error = None;
        self.design.hold_loading = false;
        self.design.compare_rx = None;
        self.design.compare_thumbs.clear();
        self.design.compare_running = false;
        self.design.compare_error = None;
        self.design.compare_for = self.design.generation.wrapping_add(1);
        self.design.save_note = None;
        self.design.save_error = None;
        self.design.saved_once = false;
        self.design.save_recipe_note = None;
        self.design.save_recipe_error = None;
        self.design.save_recipe_done = false;
        if prompt.is_empty() {
            self.design.auto_insert = None;
            self.design.status = DesignUiStatus::Error;
            let msg = "Prompt is empty. Enter a material description such as \"rusty iron plate\".".to_string();
            self.design.error = Some(msg.clone());
            self.status = format!("Design: {msg}");
            return;
        }
        let seed = match self.design.seed_text.trim().parse::<u64>() {
            Ok(v) => v,
            Err(_) => {
                self.design.auto_insert = None;
                self.design.status = DesignUiStatus::Error;
                let msg = "Seed must be a non-negative integer.".to_string();
                self.design.error = Some(msg.clone());
                self.status = format!("Design: {msg}");
                return;
            }
        };
        let count = self.design.variant_count.clamp(1, 8);
        self.design.generation = self.design.generation.wrapping_add(1);
        self.design.status = DesignUiStatus::Loading;
        self.design.selected = 0;
        self.design.error = None;
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let out = (|| -> std::result::Result<(glaze_core::design::DesignResult, Vec<Image>), String> {
                let result = glaze_core::design::design(&prompt, seed, count)
                    .map_err(|e| e.one_line())?;
                let mut swatches = Vec::with_capacity(result.variants.len());
                for variant in &result.variants {
                    let ev = evaluate_auto(&variant.project, Some(160))
                        .map_err(|e| e.one_line())?;
                    swatches.push(ev.material.base_color.clone());
                }
                Ok((result, swatches))
            })();
            let _ = tx.send(out);
        });
        self.design.rx = Some(rx);
        self.status = format!(
            "Design: building graph and {} variant thumbnail(s) with the local recipe engine",
            count
        );
    }

    fn poll_design_worker(&mut self, ctx: &egui::Context) {
        self.poll_design_compare(ctx);
        self.poll_design_queue(ctx);
        self.poll_recipe_variations(ctx);
        if self.design.hold_loading {
            return;
        }
        let Some(rx) = self.design.rx.as_ref() else {
            return;
        };
        let msg = match rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("design worker stopped before returning a result".to_string()))
            }
        };
        let Some(msg) = msg else {
            return;
        };
        self.design.rx = None;
        self.design.hold_loading = false;
        match msg {
            Ok((result, swatches)) => {
                let generation = self.design.generation;
                let mut thumbs = Vec::with_capacity(swatches.len());
                for (i, img) in swatches.iter().enumerate() {
                    let name = format!("design-thumb-{generation}-{i}");
                    thumbs.push(Some(Self::preview_texture_from_image(ctx, &name, img)));
                }
                let count = result.variants.len();
                let recipe_name = result.parsed.recipe_name.clone();
                let fallback = !result.parsed.matched;
                self.design.thumbnails = thumbs;
                self.design.status = DesignUiStatus::Done;
                self.design.result = Some(result);
                self.design.selected = 0;
                self.design.error = None;
                self.status = format!(
                    "Design: {} variant(s) ready for recipe {}{}",
                    count,
                    recipe_name,
                    if fallback { " (closest-match fallback)" } else { "" }
                );
                if let Some(mode) = self.design.auto_insert.take() {
                    self.insert_design_variant(mode == DesignInsertMode::ReplaceGraph, ctx);
                }
                if self.design.auto_save_recipe && !self.design.save_recipe_done {
                    self.design.auto_save_recipe = false;
                    self.save_recipe_from_panel();
                }
                if self.design.auto_save && !self.design.saved_once {
                    self.design.auto_save = false;
                    self.save_design_variant(ctx);
                }
            }
            Err(e) => {
                self.design.status = DesignUiStatus::Error;
                self.design.error = Some(e.clone());
                self.design.result = None;
                self.design.thumbnails.clear();
                self.design.auto_insert = None;
                self.status = format!("Design failed: {e}");
            }
        }
        ctx.request_repaint();
    }

    fn insert_design_variant(&mut self, replace: bool, _ctx: &egui::Context) -> bool {
        let Some(result) = self.design.result.as_ref() else {
            return false;
        };
        let Some(variant) = result.variants.get(self.design.selected) else {
            return false;
        };
        let number = variant.number;
        let family = variant.noise_family.clone();
        let seed = variant.seed;
        let wear = variant.wear;
        let nodes = variant.project.nodes.len();
        let links = variant.project.connections.len();
        let mut project = variant.project.clone();
        let base_dir = self.editor.project().base_dir.clone();
        let res = if replace {
            let keep_name = self.editor.project().name.clone();
            project.name = keep_name;
            project.base_dir = base_dir;
            self.editor.mutate_project(|p| {
                *p = project;
                Ok(())
            })
        } else {
            project.base_dir = base_dir;
            self.path = None;
            self.editor.mutate_project(|p| {
                *p = project;
                Ok(())
            })
        };
        match res {
            Ok(()) => {
                self.preview.key = None;
                self.preview3d.applied_key = None;
                self.preview3d.submitted_key = None;
                self.canvas.request_fit();
                self.refresh_buffers();
                let msg = if replace {
                    format!(
                        "Replaced current graph with Design Variant {} ({} nodes, {} links). Ctrl+Z restores the previous graph.",
                        number, nodes, links
                    )
                } else {
                    format!(
                        "Inserted Design Variant {} ({}, seed {}, wear {:.0}%) as a new project ({} nodes, {} links). Ctrl+Z restores the previous project.",
                        number,
                        family,
                        seed,
                        wear * 100.0,
                        nodes,
                        links
                    )
                };
                self.design.inserted_note = Some(msg.clone());
                self.status = msg;
                true
            }
            Err(e) => {
                self.design.error = Some(e.one_line());
                self.design.status = DesignUiStatus::Error;
                self.status = format!("Design insert failed: {}", e.one_line());
                false
            }
        }
    }

    fn refresh_design_recipes(&mut self) {
        let catalog = glaze_core::catalog_json();
        let mut rows = Vec::new();
        if let Some(list) = catalog["recipes"].as_array() {
            for r in list {
                let materials = r["keywords"]["material"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .unwrap_or_default();
                rows.push(DesignRecipeRow {
                    id: r["id"].as_str().unwrap_or("").to_string(),
                    name: r["name"].as_str().unwrap_or("").to_string(),
                    summary: r["summary"].as_str().unwrap_or("").to_string(),
                    example: r["example"].as_str().unwrap_or("").to_string(),
                    source: r["source"].as_str().unwrap_or("builtin").to_string(),
                    user_supplied: r["user_supplied"].as_bool().unwrap_or(false),
                    materials,
                });
            }
        }
        self.design.recipe_skipped = catalog["skipped"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|v| {
                        let file = v["file"].as_str().or_else(|| v["path"].as_str()).unwrap_or("recipe file");
                        let reason = v["reason"].as_str().unwrap_or("invalid recipe spec");
                        format!("{file}: {reason}")
                    })
                    .collect()
            })
            .unwrap_or_default();
        self.design.recipe_rows = rows;
        self.design.recipe_selected = self
            .design
            .recipe_selected
            .min(self.design.recipe_rows.len().saturating_sub(1));
        self.design.recipe_loaded = true;
        self.design.recipe_error = None;
    }

    fn start_design_compare(&mut self, ctx: &egui::Context) {
        if self.design.compare_running {
            return;
        }
        if self.design.compare_for == self.design.generation && !self.design.compare_thumbs.is_empty() {
            return;
        }
        let Some(result) = self.design.result.as_ref() else {
            return;
        };
        if result.variants.is_empty() {
            return;
        }
        let generation = self.design.generation;
        let convention = self.preview_convention;
        let projects: Vec<(usize, glaze_core::graph::Project)> = result
            .variants
            .iter()
            .take(3)
            .enumerate()
            .map(|(i, v)| (i, v.project.clone()))
            .collect();
        let count = projects.len();
        self.design.compare_for = generation;
        self.design.compare_thumbs = vec![None; count];
        self.design.compare_running = true;
        self.design.compare_error = None;
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let out = (|| -> std::result::Result<Vec<(usize, Image)>, String> {
                let mut previews = Vec::with_capacity(projects.len());
                for (i, project) in projects {
                    project.validate_strict().map_err(|e| e.one_line())?;
                    let ev = evaluate_auto(&project, Some(1024)).map_err(|e| e.one_line())?;
                    let preview = glaze_render::render_lit_preview(&ev.material, convention, 1024, 1024)
                        .map_err(|e| e.one_line())?;
                    previews.push((i, preview.image));
                }
                Ok(previews)
            })();
            let _ = tx.send(out);
            repaint.request_repaint();
        });
        self.design.compare_rx = Some(rx);
    }

    fn poll_design_compare(&mut self, ctx: &egui::Context) {
        let msg = self.design.compare_rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("compare worker stopped before returning previews".to_string()))
            }
        });
        let Some(msg) = msg else {
            return;
        };
        self.design.compare_rx = None;
        self.design.compare_running = false;
        match msg {
            Ok(previews) => {
                let generation = self.design.generation;
                for (i, img) in previews {
                    let name = format!("design-compare-{generation}-{i}");
                    let tex = Self::preview_texture_from_image(ctx, &name, &img);
                    if i >= self.design.compare_thumbs.len() {
                        self.design.compare_thumbs.resize(i + 1, None);
                    }
                    self.design.compare_thumbs[i] = Some(tex);
                }
                self.design.compare_error = None;
                self.status = format!(
                    "Design: {} lit 1024 px compare preview(s) ready",
                    self.design.compare_thumbs.iter().filter(|t| t.is_some()).count()
                );
            }
            Err(e) => {
                self.design.compare_error = Some(e.clone());
                self.status = format!("Design compare failed: {e}");
            }
        }
        ctx.request_repaint();
    }

    /// Run N deterministic recipe variations in a background thread and render up
    /// to four 512 px lit previews for the compare grid (v3.5.0).
    fn start_recipe_variations(&mut self, ctx: &egui::Context) {
        if self.design.variation_state == DesignVariationState::Working {
            return;
        }
        let Some(row) = self.design.recipe_rows.get(self.design.recipe_selected) else {
            self.design.variation_state = DesignVariationState::Error;
            self.design.variation_error =
                Some("No recipe is selected. Choose a recipe from the list above.".to_string());
            self.design.variation_thumbs.clear();
            return;
        };
        let recipe_id = row.id.clone();
        let count = self.design.variation_count.clamp(1, 8);
        let seed = match self.design.variation_seed_text.trim().parse::<u64>() {
            Ok(v) => v,
            Err(_) => {
                self.design.variation_state = DesignVariationState::Error;
                self.design.variation_error =
                    Some("Seed must be a whole number between 0 and 18446744073709551615.".to_string());
                self.design.variation_thumbs.clear();
                return;
            }
        };
        let spec = match glaze_core::recipe_spec::load_recipe_source(
            &recipe_id,
            &glaze_core::recipe_spec::recipes_dir(),
        ) {
            Ok(s) => s,
            Err(e) => {
                self.design.variation_state = DesignVariationState::Error;
                self.design.variation_error = Some(e.one_line());
                self.design.variation_thumbs.clear();
                return;
            }
        };
        let root = std::env::var_os("GLAZE_RECIPE_VARIATIONS_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::temp_dir().join("glaze-recipe-variations"));
        let out_dir = root.join(format!("{}-{}", recipe_id, seed));
        let convention = self.preview_convention;
        let shown = count.min(4);
        self.design.variation_source_id = recipe_id.clone();
        self.design.variation_state = DesignVariationState::Working;
        self.design.variation_error = None;
        self.design.variation_note = None;
        self.design.variation_report = None;
        self.design.variation_thumbs = vec![None; shown];
        self.design.variation_selected = 0;
        self.design.variation_saved = false;
        self.design.variation_save_note = None;
        self.design.variation_save_error = None;
        self.status = format!(
            "Recipe variations: generating {count} variation(s) of \"{}\" with seed {seed}...",
            spec.name
        );
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            let out = (|| -> std::result::Result<(glaze_core::RecipeVariationsReport, Vec<Image>), String> {
                let report = glaze_core::recipe_spec::run_recipe_variations(
                    &spec, count, seed, &out_dir, false, false,
                )
                .map_err(|e| e.one_line())?;
                let mut previews = Vec::new();
                for index in 0..shown {
                    let (project, _) =
                        glaze_core::recipe_spec::build_recipe_variation(&spec, seed, index)
                            .map_err(|e| e.one_line())?;
                    let ev = evaluate_auto(&project, Some(512)).map_err(|e| e.one_line())?;
                    let preview = glaze_render::render_lit_preview(&ev.material, convention, 512, 512)
                        .map_err(|e| e.one_line())?;
                    previews.push(preview.image);
                }
                Ok((report, previews))
            })();
            let _ = tx.send(out);
            repaint.request_repaint();
        });
        self.design.variation_rx = Some(rx);
    }

    fn poll_recipe_variations(&mut self, ctx: &egui::Context) {
        let msg = self.design.variation_rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(v) => Some(v),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => {
                Some(Err("variation worker stopped before returning a result".to_string()))
            }
        });
        let Some(msg) = msg else {
            return;
        };
        self.design.variation_rx = None;
        match msg {
            Ok((report, previews)) => {
                let generation = report.seed;
                self.design.variation_thumbs = previews
                    .iter()
                    .enumerate()
                    .map(|(i, img)| {
                        Some(Self::preview_texture_from_image(
                            ctx,
                            &format!("recipe-variation-{generation}-{i}"),
                            img,
                        ))
                    })
                    .collect();
                let out_label = std::path::Path::new(&report.out)
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap_or(&report.out)
                    .to_string();
                self.design.variation_note = Some(format!(
                    "{} variation(s), seed {}, generated {} and resumed {} in {:.3} s. Output: …/{}",
                    report.count,
                    report.seed,
                    report.generated_count,
                    report.resumed_count,
                    report.total_wall_seconds,
                    out_label
                ));
                self.design.variation_state = DesignVariationState::Done;
                self.design.variation_error = None;
                self.design.variation_report = Some(report);
                self.design.variation_saved = false;
                let note = self.design.variation_note.clone().unwrap_or_default();
                self.status = format!("Recipe variations ready: {note}");
                if self.design.variation_auto_save && !self.design.variation_saved {
                    self.design.variation_auto_save = false;
                    self.save_recipe_variation();
                }
            }
            Err(e) => {
                self.design.variation_state = DesignVariationState::Error;
                self.design.variation_error = Some(e.clone());
                self.design.variation_thumbs.clear();
                self.design.variation_report = None;
                self.status = format!("Recipe variations failed: {e}");
            }
        }
        ctx.request_repaint();
    }

    /// Save the selected generated variation to the material library (v3.5.0).
    fn save_recipe_variation(&mut self) {
        let Some(report) = self.design.variation_report.clone() else {
            self.design.variation_save_error =
                Some("Run recipe variations before saving one to the library.".to_string());
            return;
        };
        let index = self.design.variation_selected;
        if index >= report.entries.len() {
            self.design.variation_save_error = Some("No variation is selected.".to_string());
            return;
        }
        let recipes_dir = glaze_core::recipe_spec::recipes_dir();
        let source_id = if !self.design.variation_source_id.is_empty() {
            self.design.variation_source_id.clone()
        } else if glaze_core::recipe_spec::load_recipe_source(&report.recipe, &recipes_dir).is_ok() {
            report.recipe.clone()
        } else {
            report.recipe.clone()
        };
        let spec = match glaze_core::recipe_spec::load_recipe_source(&source_id, &recipes_dir) {
            Ok(s) => s,
            Err(e) => {
                self.design.variation_save_error = Some(e.one_line());
                return;
            }
        };
        let mut project = match glaze_core::recipe_spec::build_recipe_variation(
            &spec, report.seed, index,
        ) {
            Ok((p, _)) => p,
            Err(e) => {
                self.design.variation_save_error = Some(e.one_line());
                return;
            }
        };
        project.name = format!("{} - Variation {:02}", spec.name, index + 1);
        let stars = self.design.stars.min(5);
        let library_dir = self.library.library_dir.clone();
        self.design.variation_save_error = None;
        self.design.variation_save_note = None;
        match glaze_core::save_variant_to_library(&project, &library_dir, stars) {
            Ok(saved) => {
                self.design.variation_saved = true;
                self.design.saved_entry_id = Some(saved.entry_id.clone());
                let note = format!(
                    "Saved variation {:02} to the library as {} ({} star{}).",
                    index + 1,
                    saved.entry_id,
                    saved.stars,
                    if saved.stars == 1 { "" } else { "s" }
                );
                self.design.variation_save_note = Some(note.clone());
                self.status = note;
                match glaze_core::library::scan_library(&library_dir, &library_dir) {
                    Ok(index) => {
                        self.library.entries = index.entries.clone();
                        self.library.loading = false;
                        self.library.worker_done = true;
                        self.library.error = None;
                    }
                    Err(e) => {
                        self.design.variation_save_error = Some(e.one_line());
                    }
                }
            }
            Err(e) => {
                let msg = e.one_line();
                self.design.variation_save_error = Some(msg.clone());
                self.status = format!("Save variation to library failed: {msg}");
            }
        }
    }

    fn start_design_queue(&mut self, ctx: &egui::Context) {
        let prompts: Vec<String> = self
            .design
            .queue_text
            .lines()
            .map(|l| l.trim().to_string())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .collect();
        if prompts.is_empty() {
            self.design.queue_rows.clear();
            self.design.queue_running = false;
            self.status = "Design queue: add at least one prompt, one per line".to_string();
            return;
        }
        let generation = self.design.queue_generation.wrapping_add(1);
        self.design.queue_generation = generation;
        self.design.queue_rows = prompts
            .iter()
            .map(|p| DesignQueueRow {
                prompt: p.clone(),
                state: DesignQueueState::Queued,
                recipe: None,
                note: None,
                error: None,
                project: None,
            })
            .collect();
        self.design.queue_running = true;
        let cancel = Arc::new(AtomicBool::new(false));
        self.design.queue_cancel = Some(cancel.clone());
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        std::thread::spawn(move || {
            for (i, prompt) in prompts.into_iter().enumerate() {
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
                let _ = tx.send((generation, i, None));
                let res = if prompt.trim().is_empty() {
                    Err("Prompt is empty. Enter a material description.".to_string())
                } else {
                    glaze_core::design::design(&prompt, 1, 1).map_err(|e| e.one_line())
                };
                let _ = tx.send((generation, i, Some(res)));
                if cancel.load(Ordering::SeqCst) {
                    break;
                }
            }
            repaint.request_repaint();
        });
        self.design.queue_rx = Some(rx);
        self.status = format!(
            "Design queue: running {} prompt(s) in sequence; Stop cancels the working row",
            self.design.queue_rows.len()
        );
    }

    fn stop_design_queue(&mut self) {
        if let Some(cancel) = self.design.queue_cancel.as_ref() {
            cancel.store(true, Ordering::SeqCst);
        }
        self.design.queue_generation = self.design.queue_generation.wrapping_add(1);
        self.design.queue_rx = None;
        self.design.queue_running = false;
        for row in &mut self.design.queue_rows {
            if row.state == DesignQueueState::Working {
                row.state = DesignQueueState::Failed;
                row.error = Some("Stopped by user".to_string());
            }
        }
        self.status = "Design queue: stopped; queued rows remain queued".to_string();
    }

    fn poll_design_queue(&mut self, ctx: &egui::Context) {
        let mut msgs = Vec::new();
        let mut disconnected = false;
        if let Some(rx) = self.design.queue_rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        disconnected = true;
                        break;
                    }
                }
            }
        }
        let generation = self.design.queue_generation;
        let had_msgs = !msgs.is_empty();
        for (gen, idx, payload) in msgs {
            if gen != generation {
                continue;
            }
            let Some(row) = self.design.queue_rows.get_mut(idx) else {
                continue;
            };
            match payload {
                None => {
                    row.state = DesignQueueState::Working;
                    row.error = None;
                }
                Some(Ok(result)) => {
                    let parsed = &result.parsed;
                    row.recipe = Some(parsed.recipe_name.clone());
                    let fell_back = !parsed.matched || parsed.blend_note.is_some();
                    row.state = if fell_back {
                        DesignQueueState::Fallback
                    } else {
                        DesignQueueState::Done
                    };
                    row.note = parsed
                        .blend_note
                        .clone()
                        .or_else(|| parsed.fallback.clone())
                        .or_else(|| {
                            parsed.blend.as_ref().map(|b| {
                                format!("Blend with {} ({})", b.layer_recipe_name, b.layer_keyword)
                            })
                        });
                    row.project = result.variants.first().map(|v| v.project.clone());
                }
                Some(Err(e)) => {
                    row.state = DesignQueueState::Failed;
                    row.error = Some(e);
                }
            }
        }
        if disconnected {
            self.design.queue_rx = None;
            if generation == self.design.queue_generation && self.design.queue_running {
                self.design.queue_running = false;
                let done = self
                    .design
                    .queue_rows
                    .iter()
                    .filter(|r| matches!(r.state, DesignQueueState::Done | DesignQueueState::Fallback))
                    .count();
                self.status = format!("Design queue finished: {done} row(s) ready to open");
            }
        }
        if had_msgs || disconnected {
            ctx.request_repaint();
        }
    }

    fn open_design_queue_row(&mut self, idx: usize) {
        let Some(row) = self.design.queue_rows.get(idx) else {
            return;
        };
        let Some(project) = row.project.clone() else {
            return;
        };
        let prompt = row.prompt.clone();
        let recipe = row.recipe.clone().unwrap_or_else(|| "design".to_string());
        let mut project = project;
        let base_dir = self.editor.project().base_dir.clone();
        project.base_dir = base_dir;
        self.path = None;
        match self.editor.mutate_project(|p| {
            *p = project;
            Ok(())
        }) {
            Ok(()) => {
                self.preview.key = None;
                self.preview3d.applied_key = None;
                self.preview3d.submitted_key = None;
                self.canvas.request_fit();
                self.refresh_buffers();
                let msg = format!(
                    "Opened Design queue row {} ({recipe}) for \"{prompt}\" as a new unsaved project. Ctrl+Z restores the previous project.",
                    idx + 1
                );
                self.design.inserted_note = Some(msg.clone());
                self.status = msg;
            }
            Err(e) => {
                self.design.save_error = Some(e.one_line());
                self.status = format!("Open queue row failed: {}", e.one_line());
            }
        }
    }

    fn save_design_variant(&mut self, _ctx: &egui::Context) {
        let Some(result) = self.design.result.as_ref() else {
            self.design.save_error = Some("Generate variants before saving to the library".to_string());
            return;
        };
        let Some(variant) = result.variants.get(self.design.selected) else {
            self.design.save_error = Some("No selected variant to save".to_string());
            return;
        };
        let mut project = variant.project.clone();
        project.name = format!("{} Variant {}", result.parsed.recipe_name, variant.number);
        let stars = self.design.stars.min(5);
        let library_dir = self.library.library_dir.clone();
        self.design.save_error = None;
        self.design.save_note = None;
        match glaze_core::save_variant_to_library(&project, &library_dir, stars) {
            Ok(saved) => {
                self.design.saved_once = true;
                self.design.saved_entry_id = Some(saved.entry_id.clone());
                let note = format!(
                    "Saved variant {} to the library as {} ({} star{}). Project: {}",
                    variant.number,
                    saved.entry_id,
                    saved.stars,
                    if saved.stars == 1 { "" } else { "s" },
                    saved.path
                );
                self.design.save_note = Some(note.clone());
                self.status = note;
                match glaze_core::library::scan_library(&library_dir, &library_dir) {
                    Ok(index) => {
                        self.library.entries = index.entries.clone();
                        self.library.selected = Some(saved.entry_id.clone());
                        self.library.loading = false;
                        self.library.worker_done = true;
                        self.library.error = None;
                        self.library.message = format!(
                            "{} entries: saved design variant {} into the library",
                            index.entries.len(),
                            saved.entry_id
                        );
                    }
                    Err(e) => {
                        self.design.save_error = Some(e.one_line());
                    }
                }
            }
            Err(e) => {
                let msg = e.one_line();
                self.design.save_error = Some(msg.clone());
                self.status = format!("Save to library failed: {msg}");
            }
        }
    }

    fn design_panel_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut do_generate = false;
        let mut quick: Option<String> = None;
        let mut action: Option<DesignAction> = None;
        let mut save_now = false;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "paintbrush-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Design")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(ui, "local recipe engine", p.fg_accent, p.bg_accent_muted);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Design").clicked() {
                    self.show_design_panel = false;
                }
            });
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Turn a material prompt into a valid editable graph and variants. This is a local recipe engine, not a language model: offline, deterministic, no network call and no API key.",
        );
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (tab, label, icon, hint) in [
                (DesignTab::Generate, "Generate", "paintbrush-16", "Prompt to graph, variants and save to library"),
                (DesignTab::Compare, "Compare", "columns-16", "Up to three variants side by side as 1024 px lit previews"),
                (DesignTab::Queue, "Queue", "list-unordered-16", "Multi-prompt queue with row states, Stop and Open"),
                (DesignTab::Recipes, "Recipes", "book-16", "Browse built-in and user-supplied recipes with search"),
                (DesignTab::Blend, "Blend", "stack-16", "Edit the mask, weight and blend mode for every material row with undo"),
            ] {
                if primer::tab(ui, self.design.tab == tab, label, icon)
                    .on_hover_text(hint)
                    .clicked()
                {
                    self.design.tab = tab;
                }
            }
        });
        ui.separator();
        match self.design.tab {
            DesignTab::Recipes => {
                self.design_recipes_ui(ui, ctx);
                return;
            }
            DesignTab::Compare => {
                self.design_compare_ui(ui, ctx);
                return;
            }
            DesignTab::Queue => {
                self.design_queue_ui(ui, ctx);
                return;
            }
            DesignTab::Blend => {
                self.design_blend_ui(ui, ctx);
                return;
            }
            DesignTab::Generate => {}
        }
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, egui::Key::Enter)) {
            do_generate = true;
        }
        ui.horizontal(|ui| {
            let width = (ui.available_width() - 132.0).max(240.0);
            let resp = primer::text_edit(
                ui,
                &mut self.design.prompt,
                "Describe a material, for example rusty iron plate",
                width,
            );
            if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                do_generate = true;
            }
            let can_generate = self.design.status != DesignUiStatus::Loading;
            if primer::primary_button_enabled(ui, can_generate, "Generate", Some("search-16"))
                .on_hover_text("Build graph and variants (Enter in the prompt box or Ctrl+Enter)")
                .clicked()
            {
                do_generate = true;
            }
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            primer::caption(ui, "SEED");
            primer::text_edit(ui, &mut self.design.seed_text, "1", 72.0);
            ui.add_space(8.0);
            primer::caption(ui, "VARIANTS");
            egui::ComboBox::from_id_salt("design-variant-count")
                .selected_text(format!("{}", self.design.variant_count))
                .width(52.0)
                .show_ui(ui, |ui| {
                    for n in 1usize..=8 {
                        ui.selectable_value(&mut self.design.variant_count, n, format!("{n}"));
                    }
                });
            ui.add_space(8.0);
            primer::caption(
                ui,
                "Each variant differs by seed, noise family and wear amount.",
            );
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(ui, "TRY");
            for prompt in [
                "rusty iron plate",
                "wet slate roof",
                "worn brass",
                "painted wood",
            ] {
                if primer::small_button(ui, prompt)
                    .on_hover_text("Use this prompt")
                    .clicked()
                {
                    quick = Some(prompt.to_string());
                }
            }
        });
        self.design_save_recipe_ui(ui);
        ui.add_space(6.0);
        match self.design.status {
            DesignUiStatus::Empty => {
                primer::card(ui)
                    .inner_margin(egui::Margin::same(12.0))
                    .show(ui, |ui| {
                        primer::subheading(ui, "Prompt to graph");
                        primer::muted(
                            ui,
                            "Type a material name or a short description, then choose Generate. Glaze maps the words to a built-in recipe and real nodes.",
                        );
                        ui.add_space(4.0);
                        primer::caption(
                            ui,
                            "Nouns: iron, steel, brass, copper, slate, stone, brick, wood, fabric, concrete, marble, leather, asphalt, plus common synonyms.",
                        );
                        primer::caption(
                            ui,
                            "Finishes: rusty, wet, worn, polished, painted, fabric. Scale words: fine, large. Wear words: light, heavy.",
                        );
                        ui.add_space(4.0);
                        primer::caption(
                            ui,
                            "An unknown prompt falls back to a stated closest recipe and still builds a valid graph. No blank graphs.",
                        );
                    });
            }
            DesignUiStatus::Loading => {
                primer::notice(
                    ui,
                    primer::NoticeKind::Info,
                    "Building the editable graph and rendering variant thumbnails...",
                );
                primer::caption(
                    ui,
                    "Each variant is validated strictly, then a 160 px base colour swatch is rendered on CPU.",
                );
                ui.add_space(4.0);
                primer::progress_bar(ui, 0.6, ui.available_width().min(480.0));
            }
            DesignUiStatus::Error => {
                if let Some(err) = &self.design.error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                primer::caption(
                    ui,
                    "Pick a quick prompt above or enter a material description and choose Generate.",
                );
            }
            DesignUiStatus::Done => {
                if let Some(result) = self.design.result.as_ref() {
                    let parsed = &result.parsed;
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(ui, &parsed.recipe_name, p.fg_accent, p.bg_accent_muted);
                        if parsed.fallback.is_some() {
                            primer::badge(ui, "closest match", p.fg_attention, p.bg_attention_muted);
                        } else {
                            primer::badge(ui, "recipe matched", p.fg_success, p.bg_success_muted);
                        }
                        if !parsed.finishes.is_empty() {
                            primer::badge(
                                ui,
                                &format!("finish: {}", parsed.finishes.join(", ")),
                                p.fg_default,
                                p.bg_neutral_muted,
                            );
                        }
                        primer::badge(
                            ui,
                            &format!("scale {:.2}", parsed.scale),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                        primer::badge(
                            ui,
                            &format!("wear {:.2}", parsed.wear),
                            p.fg_muted,
                            p.bg_neutral_muted,
                        );
                    });
                    if let Some(fallback) = &parsed.fallback {
                        ui.add_space(4.0);
                        primer::notice(ui, primer::NoticeKind::Warning, fallback);
                    }
                    ui.add_space(6.0);
                    ui.horizontal_wrapped(|ui| {
                        for (i, variant) in result.variants.iter().enumerate() {
                            let selected = self.design.selected == i;
                            egui::Frame::none()
                                .fill(if selected { p.bg_accent_muted } else { p.bg_default })
                                .stroke(egui::Stroke::new(
                                    if selected { 2.0_f32 } else { 1.0_f32 },
                                    if selected { p.border_accent_emphasis } else { p.border_default },
                                ))
                                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    ui.set_width(224.0);
                                    ui.vertical(|ui| {
                                        let tex = self
                                            .design
                                            .thumbnails
                                            .get(i)
                                            .and_then(|t| t.clone());
                                        if let Some(tex) = tex {
                                            if ui
                                                .add(
                                                    egui::ImageButton::new(egui::Image::new((
                                                        tex.id(),
                                                        egui::vec2(192.0, 192.0),
                                                    )))
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                action = Some(DesignAction::Select(i));
                                            }
                                        } else {
                                            primer::muted(ui, "no thumbnail");
                                        }
                                        ui.add_space(4.0);
                                        ui.horizontal(|ui| {
                                            if ui
                                                .add(
                                                    egui::Button::new(
                                                        RichText::new(format!(
                                                            "Variant {}",
                                                            variant.number
                                                        ))
                                                        .font(primer::medium_font(primer::TEXT_SM))
                                                        .color(p.fg_default),
                                                    )
                                                    .frame(false),
                                                )
                                                .clicked()
                                            {
                                                action = Some(DesignAction::Select(i));
                                            }
                                            if selected {
                                                primer::badge(
                                                    ui,
                                                    "selected",
                                                    p.fg_success,
                                                    p.bg_success_muted,
                                                );
                                            }
                                        });
                                        ui.horizontal_wrapped(|ui| {
                                            primer::badge(
                                                ui,
                                                &variant.noise_family,
                                                p.fg_accent,
                                                p.bg_accent_muted,
                                            );
                                            primer::badge(
                                                ui,
                                                &format!("seed {}", variant.seed),
                                                p.fg_muted,
                                                p.bg_neutral_muted,
                                            );
                                            primer::badge(
                                                ui,
                                                &format!("wear {:.0}%", variant.wear * 100.0),
                                                p.fg_muted,
                                                p.bg_neutral_muted,
                                            );
                                        });
                                        primer::caption(
                                            ui,
                                            format!(
                                                "{} nodes, {} links",
                                                variant.project.nodes.len(),
                                                variant.project.connections.len()
                                            ),
                                        );
                                    });
                                });
                        }
                    });
                    ui.add_space(6.0);
                    let count = result.variants.len();
                    let selected = self.design.selected.min(count.saturating_sub(1));
                    ui.horizontal(|ui| {
                        if primer::button_enabled(
                            ui,
                            selected > 0,
                            "Previous variant",
                            Some("chevron-left-16"),
                        )
                        .clicked()
                        {
                            action = Some(DesignAction::Select(selected - 1));
                        }
                        if primer::button_enabled(
                            ui,
                            selected + 1 < count,
                            "Next variant",
                            Some("chevron-right-16"),
                        )
                        .clicked()
                        {
                            action = Some(DesignAction::Select(selected + 1));
                        }
                        primer::caption(
                            ui,
                            format!("Variant {} of {}", selected + 1, count),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primer::button_enabled(
                                ui,
                                true,
                                "Replace current graph",
                                Some("sync-16"),
                            )
                            .on_hover_text("Swap the current graph for the selected variant (one undo step)")
                            .clicked()
                            {
                                action = Some(DesignAction::Insert { replace: true });
                            }
                            if primer::primary_button_enabled(
                                ui,
                                true,
                                "Insert as new project",
                                Some("plus-16"),
                            )
                            .on_hover_text("Use the selected variant as a new unsaved project (one undo step)")
                            .clicked()
                            {
                                action = Some(DesignAction::Insert { replace: false });
                            }
                        });
                    });
                    primer::caption(
                        ui,
                        "Each insert is one undo step: Ctrl+Z restores the previous project or graph. Variant graphs are complete, valid and editable.",
                    );
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        primer::caption(ui, "LIBRARY");
                        for s in 0u8..=5 {
                            let label = if s == 0 { "0".to_string() } else { format!("{s}") };
                            if primer::small_button(ui, &label)
                                .on_hover_text(if s == 0 { "No star rating".to_string() } else { format!("{s} star rating") })
                                .clicked()
                            {
                                self.design.stars = s;
                            }
                        }
                        if primer::small_button_icon(ui, "Save variant to library", "star-16")
                            .on_hover_text("Write the selected variant project, a thumbnail and optional star rating into the material library")
                            .clicked()
                        {
                            save_now = true;
                        }
                        if self.design.save_note.is_some() {
                            primer::badge(ui, "saved", p.fg_success, p.bg_success_muted);
                        }
                    });
                    if let Some(note) = &self.design.save_note {
                        ui.add_space(4.0);
                        primer::notice(ui, primer::NoticeKind::Success, note);
                    }
                    if let Some(err) = &self.design.save_error {
                        ui.add_space(4.0);
                        primer::notice(ui, primer::NoticeKind::Danger, err);
                    }
                    if let Some(note) = &self.design.inserted_note {
                        ui.add_space(4.0);
                        primer::notice(ui, primer::NoticeKind::Success, note);
                    }
                }
            }
        }
        if let Some(q) = quick {
            self.design.prompt = q;
            self.design.auto_insert = None;
            self.start_design(ctx);
        } else if do_generate && self.design.status != DesignUiStatus::Loading {
            self.design.auto_insert = None;
            self.start_design(ctx);
        } else if let Some(action) = action {
            match action {
                DesignAction::Select(i) => {
                    self.design.selected = i;
                }
                DesignAction::Insert { replace } => {
                    self.insert_design_variant(replace, ctx);
                }
            }
        }
        if save_now {
            self.save_design_variant(ctx);
        }
    }

    fn reuse_panel_ui(&mut self, ui: &mut Ui, _ctx: &egui::Context) {
        let p = primer::pal(ui);
        let mut refresh = false;
        let mut save_now = false;
        let mut action: Option<ReusePanelAction> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "bookmark-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Presets")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            primer::badge(
                ui,
                &format!("{} saved", self.reuse.presets.len()),
                p.fg_accent,
                p.bg_accent_muted,
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Presets").clicked() {
                    self.show_reuse_panel = false;
                }
                if primer::small_button_icon(ui, "Refresh", "sync-16").clicked() {
                    refresh = true;
                }
            });
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            "Material and graph presets save a graph once and reuse it in any document. Stored as portable .glazepreset files.",
        );
        primer::caption(ui, format!("Folder: {}", self.reuse.dir.display()));
        if let Some(err) = &self.reuse.error {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, err);
        }
        if !self.reuse.message.is_empty() {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Success, &self.reuse.message);
        }
        ui.add_space(6.0);
        let project = self.editor.project().clone();
        primer::card(ui)
            .inner_margin(egui::Margin::same(10.0))
            .show(ui, |ui| {
                primer::subheading(ui, "Save from this project");
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Name").small().color(p.fg_muted));
                    primer::text_edit(ui, &mut self.reuse.save_name, "e.g. Tiled ramp", 170.0);
                    ui.label(RichText::new("Notes").small().color(p.fg_muted));
                    primer::text_edit(
                        ui,
                        &mut self.reuse.save_description,
                        "Optional description",
                        180.0,
                    );
                });
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    primer::caption(ui, "KIND");
                    if primer::tab(
                        ui,
                        self.reuse.save_kind == ReuseKind::Material,
                        "Material",
                        "paintbrush-16",
                    )
                    .clicked()
                        && self.reuse.save_kind != ReuseKind::Material
                    {
                        self.reuse.save_kind = ReuseKind::Material;
                        self.reuse.save_node.clear();
                    }
                    if primer::tab(
                        ui,
                        self.reuse.save_kind == ReuseKind::Graph,
                        "Graph branch",
                        "workflow-16",
                    )
                    .clicked()
                        && self.reuse.save_kind != ReuseKind::Graph
                    {
                        self.reuse.save_kind = ReuseKind::Graph;
                        self.reuse.save_node.clear();
                    }
                });
                let candidates: Vec<(String, String)> = project
                    .nodes
                    .iter()
                    .filter(|n| match self.reuse.save_kind {
                        ReuseKind::Material => n.node_type == "material",
                        ReuseKind::Graph => n.node_type != "material",
                    })
                    .map(|n| (n.id.clone(), format!("{} ({})", n.id, n.node_type)))
                    .collect();
                if candidates.is_empty() {
                    primer::muted(
                        ui,
                        if self.reuse.save_kind == ReuseKind::Material {
                            "This project has no material node to save."
                        } else {
                            "This project has no non-material node to save as a graph branch."
                        },
                    );
                } else {
                    if !candidates.iter().any(|(id, _)| id == &self.reuse.save_node) {
                        self.reuse.save_node =
                            candidates.last().map(|c| c.0.clone()).unwrap_or_default();
                    }
                    ui.add_space(2.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Node").small().color(p.fg_muted));
                        let selected_label = candidates
                            .iter()
                            .find(|(id, _)| id == &self.reuse.save_node)
                            .map(|c| c.1.clone())
                            .unwrap_or_default();
                        egui::ComboBox::from_id_salt("reuse-save-node")
                            .selected_text(selected_label)
                            .width(210.0)
                            .show_ui(ui, |ui| {
                                for (id, label) in &candidates {
                                    ui.selectable_value(&mut self.reuse.save_node, id.clone(), label);
                                }
                            });
                        let can_save =
                            !self.reuse.save_name.trim().is_empty() && !self.reuse.save_node.is_empty();
                        if primer::primary_button_enabled(
                            ui,
                            can_save,
                            "Save preset",
                            Some("bookmark-16"),
                        )
                        .clicked()
                        {
                            save_now = true;
                        }
                    });
                    primer::caption(
                        ui,
                        match self.reuse.save_kind {
                            ReuseKind::Material => {
                                "Saves the material node and every node upstream of it as a reusable material preset."
                            }
                            ReuseKind::Graph => {
                                "Saves the chosen node and its upstream nodes as a reusable graph branch (no material node)."
                            }
                        },
                    );
                }
            });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            primer::subheading(ui, "Saved presets");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::small_button_icon(ui, "Import file...", "upload-16")
                    .on_hover_text("Import a .glazepreset file into the presets folder")
                    .clicked()
                {
                    if let Some(path) = rfd::FileDialog::new()
                        .set_title("Import Glaze preset")
                        .add_filter("Glaze preset", &["glazepreset", "json"])
                        .pick_file()
                    {
                        action = Some(ReusePanelAction::Import { path });
                    }
                }
            });
        });
        ui.add_space(2.0);
        if self.reuse.presets.is_empty() {
            primer::muted(
                ui,
                "No saved presets yet. Save the current material or a graph branch above, or import a .glazepreset file.",
            );
        }
        for summary in self.reuse.presets.clone() {
            let invalid = summary.description.starts_with("invalid preset:");
            primer::card(ui)
                .inner_margin(egui::Margin::same(8.0))
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (fg, bg) = match summary.kind {
                            ReuseKind::Material => (p.fg_accent, p.bg_accent_muted),
                            ReuseKind::Graph => (p.fg_success, p.bg_success_muted),
                        };
                        primer::badge(
                            ui,
                            if summary.kind == ReuseKind::Material {
                                "Material"
                            } else {
                                "Graph"
                            },
                            fg,
                            bg,
                        );
                        ui.label(
                            RichText::new(&summary.name)
                                .font(primer::semibold_font(primer::TEXT_SM))
                                .color(p.fg_default),
                        );
                        if !invalid {
                            primer::badge(
                                ui,
                                &format!("{} nodes", summary.nodes),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                            primer::badge(
                                ui,
                                &format!("{} links", summary.connections),
                                p.fg_muted,
                                p.bg_neutral_muted,
                            );
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            primer::mono(ui, summary.file.clone(), p.fg_muted);
                        });
                    });
                    if invalid {
                        primer::notice(ui, primer::NoticeKind::Danger, &summary.description);
                    } else if !summary.description.is_empty() {
                        primer::caption(ui, &summary.description);
                    }
                    if !invalid {
                        ui.add_space(4.0);
                        ui.horizontal(|ui| {
                            match summary.kind {
                                ReuseKind::Material => {
                                    if primer::primary_button(
                                        ui,
                                        "Open material",
                                        Some("file-directory-16"),
                                    )
                                    .on_hover_text(
                                        "Replace this project's graph with the saved material (one undo step)",
                                    )
                                    .clicked()
                                    {
                                        action = Some(ReusePanelAction::Apply {
                                            name: summary.name.clone(),
                                            replace: true,
                                        });
                                    }
                                    if primer::small_button_icon(ui, "Insert as layer", "plus-16")
                                        .on_hover_text(
                                            "Insert the saved material as a new top layer",
                                        )
                                        .clicked()
                                    {
                                        action = Some(ReusePanelAction::Apply {
                                            name: summary.name.clone(),
                                            replace: false,
                                        });
                                    }
                                }
                                ReuseKind::Graph => {
                                    if primer::primary_button(ui, "Insert branch", Some("plus-16"))
                                        .on_hover_text(
                                            "Insert the saved graph branch into this project with fresh node ids",
                                        )
                                        .clicked()
                                    {
                                        action = Some(ReusePanelAction::Apply {
                                            name: summary.name.clone(),
                                            replace: false,
                                        });
                                    }
                                }
                            }
                            if primer::small_button_icon(ui, "Export...", "download-16")
                                .on_hover_text(
                                    "Write this preset to a portable .glazepreset file",
                                )
                                .clicked()
                            {
                                action = Some(ReusePanelAction::Export {
                                    name: summary.name.clone(),
                                });
                            }
                            if primer::small_button_icon(ui, "Remove", "trash-16").clicked() {
                                action = Some(ReusePanelAction::Remove {
                                    name: summary.name.clone(),
                                });
                            }
                        });
                    }
                });
            ui.add_space(4.0);
        }
        if refresh {
            self.refresh_reuse_presets();
        }
        if save_now {
            let name = self.reuse.save_name.trim().to_string();
            let description = self.reuse.save_description.trim().to_string();
            let node = self.reuse.save_node.clone();
            let project = self.editor.project().clone();
            let result = match self.reuse.save_kind {
                ReuseKind::Material => {
                    reuse::extract_material_preset(&project, &node, &name, &description)
                }
                ReuseKind::Graph => reuse::extract_graph_preset(
                    &project,
                    std::slice::from_ref(&node),
                    &name,
                    &description,
                ),
            };
            match result.and_then(|preset| {
                reuse::save_preset(&self.reuse.dir, &preset).map(|path| (preset, path))
            }) {
                Ok((preset, path)) => {
                    self.reuse.message = format!(
                        "Saved {} preset \"{}\" to {}",
                        preset.kind.as_str(),
                        preset.name,
                        path.display()
                    );
                    self.reuse.error = None;
                    self.reuse.save_name.clear();
                    self.reuse.save_description.clear();
                    self.reuse.refreshed = false;
                    self.refresh_reuse_presets();
                    self.status = self.reuse.message.clone();
                }
                Err(e) => {
                    self.reuse.error = Some(e.one_line());
                    self.reuse.message.clear();
                }
            }
        }
        if let Some(action) = action {
            match action {
                ReusePanelAction::Apply { name, replace } => {
                    match reuse::find_preset(&self.reuse.dir, &name) {
                        Ok((_, preset)) => {
                            let result = self
                                .editor
                                .mutate_project(|p| reuse::apply_preset(p, &preset, replace));
                            match result {
                                Ok(report) => {
                                    self.preview.key = None;
                                    self.preview3d.applied_key = None;
                                    self.preview3d.submitted_key = None;
                                    self.canvas.request_fit();
                                    let msg = if report.replaced {
                                        format!(
                                            "Opened material preset \"{}\" ({} nodes)",
                                            report.name,
                                            report.inserted_nodes.len()
                                        )
                                    } else if let Some(layer) = &report.layer {
                                        format!(
                                            "Inserted material preset \"{}\" as layer '{}'",
                                            report.name, layer
                                        )
                                    } else {
                                        format!(
                                            "Inserted {} preset \"{}\" ({} nodes, {} links)",
                                            report.kind.as_str(),
                                            report.name,
                                            report.inserted_nodes.len(),
                                            report.inserted_connections
                                        )
                                    };
                                    self.reuse.message = msg.clone();
                                    self.reuse.error = None;
                                    self.status = msg;
                                }
                                Err(e) => {
                                    self.reuse.error = Some(e.one_line());
                                    self.reuse.message.clear();
                                }
                            }
                        }
                        Err(e) => {
                            self.reuse.error = Some(e.one_line());
                            self.reuse.message.clear();
                        }
                    }
                }
                ReusePanelAction::Export { name } => {
                    let default_name = format!("{}.glazepreset", reuse::preset_slug(&name));
                    if let Some(out) = rfd::FileDialog::new()
                        .set_title("Export Glaze preset")
                        .set_file_name(&default_name)
                        .add_filter("Glaze preset", &["glazepreset"])
                        .save_file()
                    {
                        match reuse::export_preset_file(&self.reuse.dir, &name, &out) {
                            Ok(path) => {
                                self.reuse.message =
                                    format!("Exported preset to {}", path.display());
                                self.reuse.error = None;
                                self.status = self.reuse.message.clone();
                            }
                            Err(e) => {
                                self.reuse.error = Some(e.one_line());
                                self.reuse.message.clear();
                            }
                        }
                    }
                }
                ReusePanelAction::Remove { name } => {
                    match reuse::remove_preset(&self.reuse.dir, &name) {
                        Ok(path) => {
                            self.reuse.message = format!("Removed {}", path.display());
                            self.reuse.error = None;
                            self.refresh_reuse_presets();
                            self.status = self.reuse.message.clone();
                        }
                        Err(e) => {
                            self.reuse.error = Some(e.one_line());
                            self.reuse.message.clear();
                        }
                    }
                }
                ReusePanelAction::Import { path } => {
                    match reuse::import_preset(&self.reuse.dir, &path) {
                        Ok(stored) => {
                            self.reuse.message =
                                format!("Imported preset into {}", stored.display());
                            self.reuse.error = None;
                            self.refresh_reuse_presets();
                            self.status = self.reuse.message.clone();
                        }
                        Err(e) => {
                            self.reuse.error = Some(e.one_line());
                            self.reuse.message.clear();
                        }
                    }
                }
            }
        }
    }

    fn refresh_packs(&mut self) {
        match packs::list_packs(&self.packs.library_dir) {
            Ok(list) => {
                self.packs.error = None;
                self.packs.message = if list.is_empty() {
                    "No packs installed yet. Install the bundled starter pack or a pack folder."
                        .to_string()
                } else {
                    format!("{} pack(s) installed", list.len())
                };
                let mut verify = HashMap::new();
                for pack in &list {
                    if let Ok(report) = glaze_core::packs::verify_pack_folder(Path::new(&pack.path))
                    {
                        verify.insert(pack.id.clone(), report);
                    }
                }
                self.packs.verify = verify;
                self.packs.packs = list;
            }
            Err(e) => {
                self.packs.error = Some(e.one_line());
                self.packs.message = e.one_line();
            }
        }
    }

    fn refresh_plugin_packs(&mut self) {
        match glaze_core::packs::pack_registry(&self.packs.library_dir) {
            Ok(reg) => {
                self.plugin_packs = reg.packs;
                self.plugin_packs_skipped = reg.skipped;
                self.plugin_packs_message = format!(
                    "{} pack(s) in the registry, {} skipped plugin spec(s)",
                    self.plugin_packs.len(),
                    self.plugin_packs_skipped.len()
                );
                self.plugin_packs_error = None;
            }
            Err(e) => {
                self.plugin_packs.clear();
                self.plugin_packs_skipped.clear();
                self.plugin_packs_message = e.one_line();
                self.plugin_packs_error = Some(e.one_line());
            }
        }
    }

    fn packs_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let mut refresh = false;
        let mut install_starter = false;
        let mut install_folder = false;
        let mut save_graph = false;
        let mut remove: Option<String> = None;
        let mut verify_pack: Option<String> = None;
        let mut toggle_pack: Option<(String, bool)> = None;
        let mut open_material: Option<(String, String)> = None;
        let mut apply_preset: Option<(String, String)> = None;
        let mut insert_group: Option<(String, String)> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "package-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Packs")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Packs").clicked() {
                    self.show_packs_panel = false;
                }
                if primer::small_button_icon(ui, "Refresh", "sync-16")
                    .on_hover_text("Rescan installed packs in the library folder")
                    .clicked()
                {
                    refresh = true;
                }
                primer::badge(
                    ui,
                    &format!("{} installed", self.packs.packs.len()),
                    p.fg_muted,
                    p.bg_neutral_muted,
                );
            });
        });
        ui.add_space(4.0);
        primer::caption(
            ui,
            "Packs are folders with pack.json carrying materials, group presets, node presets and plugin specs together. Installed packs live under <library>/packs/<id>/. Enabled packs load their plugins in every project; disabled packs stay installed.",
        );
        ui.add_space(4.0);
        ui.label(
            RichText::new(self.packs.library_dir.display().to_string())
                .font(egui::FontId::monospace(primer::TEXT_XS))
                .color(p.fg_muted),
        );
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primer::primary_button(ui, "Install starter pack", Some("package-16"))
                .on_hover_text("Install the bundled pack: marble and copper_patina materials, fine_value_noise and shallow_bricks node presets")
                .clicked()
            {
                install_starter = true;
            }
            if primer::button_with_icon(ui, "Install folder...", "file-directory-16")
                .on_hover_text("Install a pack folder that contains pack.json")
                .clicked()
            {
                install_folder = true;
            }
            if primer::button_with_icon(ui, "Save graph...", "download-16")
                .on_hover_text("Save the current graph as a new pack folder (pack.json plus the validated project)")
                .clicked()
            {
                save_graph = true;
            }
        });
        if !self.packs.message.is_empty() {
            ui.add_space(6.0);
            primer::notice(
                ui,
                if self.packs.error.is_some() {
                    primer::NoticeKind::Danger
                } else if !self.packs.packs.is_empty() {
                    primer::NoticeKind::Success
                } else {
                    primer::NoticeKind::Info
                },
                &self.packs.message,
            );
        }
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);
        let selected_node = self.editor.selected().map(|s| s.to_string());
        let selected_node_type = selected_node
            .as_deref()
            .and_then(|id| self.editor.node(id))
            .map(|n| n.node_type.clone());
        let packs_installed = self.packs.packs.clone();
        if packs_installed.is_empty() {
            egui::Frame::none()
                .fill(p.bg_muted)
                .stroke(egui::Stroke::new(1.0_f32, p.border_muted))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::same(16.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.vertical_centered(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "package-16", p.fg_muted);
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("No packs installed")
                                .font(primer::semibold_font(primer::TEXT_SM))
                                .color(p.fg_default),
                        );
                        ui.add_space(2.0);
                        primer::caption(
                            ui,
                            "Install the starter pack to get ready-made materials and node presets you can open or apply to the selected node.",
                        );
                    });
                });
        }
        for pack in &packs_installed {
            egui::Frame::none()
                .fill(p.bg_default)
                .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                .inner_margin(egui::Margin::same(10.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(ui.painter(), rect, "package-16", p.fg_accent);
                        ui.add_space(2.0);
                        ui.label(
                            RichText::new(&pack.name)
                                .font(primer::semibold_font(primer::TEXT_SM))
                                .color(p.fg_default),
                        );
                        primer::badge(ui, &pack.id, p.fg_muted, p.bg_neutral_muted);
                        if pack.enabled {
                            primer::badge(ui, "enabled", p.fg_success, p.bg_success_muted);
                        } else {
                            primer::badge(ui, "disabled", p.fg_attention, p.bg_attention_muted);
                        }
                        match self.packs.verify.get(&pack.id) {
                            Some(report) if report.valid => {
                                primer::badge(ui, "verified", p.fg_success, p.bg_success_muted);
                            }
                            Some(_) => {
                                primer::badge(ui, "refused", p.fg_danger, p.bg_danger_muted);
                            }
                            None => {
                                primer::badge(ui, "unverified", p.fg_muted, p.bg_neutral_muted);
                            }
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primer::small_button_icon(ui, "Verify", "check-circle-16")
                                .on_hover_text(format!(
                                    "Run pack safety checks on '{}' without changing files",
                                    pack.id
                                ))
                                .clicked()
                            {
                                verify_pack = Some(pack.id.clone());
                            }
                            if primer::small_button_icon(ui, "Remove", "trash-16")
                                .on_hover_text(format!(
                                    "Remove pack '{}' from the library",
                                    pack.id
                                ))
                                .clicked()
                            {
                                remove = Some(pack.id.clone());
                            }
                            let (label, icon, hover, target) = if pack.enabled {
                                (
                                    "Disable",
                                    "stop-16",
                                    "Keep the pack installed but stop loading its plugins",
                                    false,
                                )
                            } else {
                                (
                                    "Enable",
                                    "play-16",
                                    "Enable the pack and load its plugins into the registry",
                                    true,
                                )
                            };
                            if primer::small_button_icon(ui, label, icon)
                                .on_hover_text(hover)
                                .clicked()
                            {
                                toggle_pack = Some((pack.id.clone(), target));
                            }
                        });
                    });
                    if !pack.description.trim().is_empty() {
                        ui.add_space(2.0);
                        primer::caption(ui, &pack.description);
                    }
                    ui.add_space(6.0);
                    primer::subheading(ui, "Plugin specs");
                    if pack.plugins.is_empty() {
                        primer::muted(ui, "This pack has no plugin specs.");
                    }
                    for pl in &pack.plugins {
                        ui.horizontal(|ui| {
                            let (rect, _) =
                                ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                            primer::paint_icon(ui.painter(), rect, "plug-16", p.fg_accent);
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&pl.name)
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(ui, &pl.id, p.fg_muted, p.bg_neutral_muted);
                                    if !pack.enabled {
                                        primer::badge(
                                            ui,
                                            "not loaded",
                                            p.fg_attention,
                                            p.bg_attention_muted,
                                        );
                                    }
                                });
                                if !pl.description.trim().is_empty() {
                                    primer::caption(ui, &pl.description);
                                }
                            });
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(4.0);
                    primer::subheading(ui, "Material presets");
                    if pack.materials.is_empty() {
                        primer::muted(ui, "This pack has no material presets.");
                    }
                    for m in &pack.materials {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&m.name)
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(ui, &m.id, p.fg_muted, p.bg_neutral_muted);
                                });
                                if !m.description.trim().is_empty() {
                                    primer::caption(ui, &m.description);
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if primer::small_button(ui, "Open")
                                        .on_hover_text(
                                            "Open this material preset as the current project",
                                        )
                                        .clicked()
                                    {
                                        open_material = Some((pack.id.clone(), m.id.clone()));
                                    }
                                },
                            );
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(4.0);
                    primer::subheading(ui, "Group presets");
                    if pack.groups.is_empty() {
                        primer::muted(ui, "This pack has no group presets.");
                    }
                    for gp in &pack.groups {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&gp.name)
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(ui, &gp.id, p.fg_muted, p.bg_neutral_muted);
                                });
                                if !gp.description.trim().is_empty() {
                                    primer::caption(ui, &gp.description);
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if primer::small_button(ui, "Insert")
                                    .on_hover_text("Insert this saved group into the current graph as a group instance")
                                    .clicked()
                                {
                                    insert_group = Some((pack.id.clone(), gp.id.clone()));
                                }
                            });
                        });
                        ui.add_space(2.0);
                    }
                    ui.add_space(4.0);
                    primer::subheading(ui, "Node presets");
                    if pack.node_presets.is_empty() {
                        primer::muted(ui, "This pack has no node presets.");
                    }
                    for np in &pack.node_presets {
                        let matches = selected_node_type.as_deref() == Some(np.node_type.as_str());
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&np.name)
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(
                                        ui,
                                        &np.node_type,
                                        p.fg_muted,
                                        p.bg_neutral_muted,
                                    );
                                });
                                if !np.description.trim().is_empty() {
                                    primer::caption(ui, &np.description);
                                }
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let hover = if matches {
                                        format!(
                                            "Apply this preset to selected node '{}'",
                                            selected_node.as_deref().unwrap_or("")
                                        )
                                    } else if let Some(sel) = &selected_node {
                                        format!(
                                            "Needs a '{}' node selected (selected '{}' is {})",
                                            np.node_type,
                                            sel,
                                            selected_node_type.as_deref().unwrap_or("?")
                                        )
                                    } else {
                                        format!(
                                            "Select a '{}' node on the canvas first",
                                            np.node_type
                                        )
                                    };
                                    if primer::small_button_enabled(ui, matches, "Apply", None)
                                        .on_hover_text(hover)
                                        .clicked()
                                        && matches
                                    {
                                        apply_preset = Some((pack.id.clone(), np.id.clone()));
                                    }
                                },
                            );
                        });
                        ui.add_space(2.0);
                    }
                });
            ui.add_space(8.0);
        }
        primer::caption(ui, "CLI: glaze packs list | install | verify | enable | disable | remove (plus glaze pack apply | insert | material | export) and glaze plugins pack-import | pack-export | pack-list. MCP: glaze_list_packs, glaze_install_pack, glaze_verify_pack, glaze_enable_pack, glaze_disable_pack, glaze_remove_pack, glaze_apply_node_preset, glaze_insert_group_preset, glaze_pack_material, glaze_export_pack, glaze_plugin_pack_import, glaze_plugin_pack_export, glaze_plugin_pack_list.");

        if refresh {
            self.refresh_packs();
            self.status = self.packs.message.clone();
        }
        if install_starter {
            match packs::install_bundled_pack(&self.packs.library_dir) {
                Ok(pack) => {
                    self.status = format!("Installed starter pack '{}'", pack.id);
                    self.refresh_packs();
                    self.packs.message = format!(
                        "Installed '{}' ({} material(s), {} node preset(s))",
                        pack.name,
                        pack.materials.len(),
                        pack.node_presets.len()
                    );
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
        if install_folder {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Choose a pack folder (contains pack.json)")
                .pick_folder()
            {
                match packs::install_pack(&dir, &self.packs.library_dir) {
                    Ok(pack) => {
                        self.status = format!("Installed pack '{}'", pack.id);
                        self.refresh_packs();
                        self.packs.message = format!(
                            "Installed '{}' from {} ({} material(s), {} node preset(s))",
                            pack.name,
                            dir.display(),
                            pack.materials.len(),
                            pack.node_presets.len()
                        );
                        self.packs.error = None;
                    }
                    Err(e) => {
                        self.packs.error = Some(e.one_line());
                        self.packs.message = e.one_line();
                        self.status = self.packs.message.clone();
                    }
                }
            }
        }
        if let Some(id) = verify_pack {
            let path = self
                .packs
                .packs
                .iter()
                .find(|p| p.id == id)
                .map(|p| Path::new(&p.path).to_path_buf());
            if let Some(path) = path {
                match glaze_core::packs::verify_pack_folder(&path) {
                    Ok(report) => {
                        if report.valid {
                            self.packs.message = format!(
                                "Verified pack '{id}': {} file(s), {} bytes, {} check(s) passed",
                                report.files,
                                report.total_bytes,
                                report.checks.len()
                            );
                            self.packs.error = None;
                        } else {
                            self.packs.message =
                                format!("Pack '{id}' refused: {}", report.errors.join("; "));
                            self.packs.error = Some(self.packs.message.clone());
                        }
                        self.packs.verify.insert(id, report);
                        self.status = self.packs.message.clone();
                    }
                    Err(e) => {
                        self.packs.error = Some(e.one_line());
                        self.packs.message = e.one_line();
                        self.status = self.packs.message.clone();
                    }
                }
            }
        }
        if let Some((id, enabled)) = toggle_pack {
            match packs::set_pack_enabled(&self.packs.library_dir, &id, enabled) {
                Ok(pack) => {
                    glaze_core::plugins::reload_active_plugins_for_library(&self.packs.library_dir);
                    self.plugins = (*active_registry()).clone();
                    self.status = format!(
                        "{} pack '{}'",
                        if enabled { "Enabled" } else { "Disabled" },
                        pack.id
                    );
                    self.refresh_packs();
                    self.packs.message = format!(
                        "{} pack '{}' ({} plugin spec(s))",
                        if enabled { "Enabled" } else { "Disabled" },
                        pack.id,
                        pack.plugins.len()
                    );
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
        if let Some(id) = remove {
            match packs::remove_pack(&self.packs.library_dir, &id) {
                Ok(removed) => {
                    glaze_core::plugins::reload_active_plugins_for_library(&self.packs.library_dir);
                    self.plugins = (*active_registry()).clone();
                    self.status = format!("Removed pack '{}'", removed.id);
                    self.refresh_packs();
                    self.packs.message = format!("Removed pack '{}'", removed.id);
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
        if save_graph {
            if let Some(dir) = rfd::FileDialog::new()
                .set_title("Choose an empty folder for the new pack")
                .pick_folder()
            {
                let project = self.editor.project().clone();
                let stem = project.name.to_ascii_lowercase();
                let mut clean: String = stem
                    .chars()
                    .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
                    .collect();
                while clean.starts_with('_') {
                    clean.remove(0);
                }
                let id = if clean.is_empty() {
                    "pack".to_string()
                } else {
                    clean
                };
                match packs::export_pack_from_project(
                    &project,
                    &dir,
                    &id,
                    &project.name,
                    "",
                    None,
                    None,
                ) {
                    Ok(pack) => {
                        self.status = format!("Saved pack '{}' to {}", pack.id, dir.display());
                        self.packs.message = self.status.clone();
                        self.packs.error = None;
                    }
                    Err(e) => {
                        self.packs.error = Some(e.one_line());
                        self.packs.message = e.one_line();
                        self.status = self.packs.message.clone();
                    }
                }
            }
        }
        if let Some((pack_id, preset_id)) = insert_group {
            let result = packs::find_pack(&self.packs.library_dir, &pack_id).and_then(|pack| {
                let ids = self.editor.insert_group_preset(&pack, &preset_id)?;
                Ok(ids)
            });
            match result {
                Ok((group_id, node_id)) => {
                    self.canvas.request_fit();
                    self.refresh_buffers();
                    self.status = format!(
                        "Inserted group preset '{pack_id}/{preset_id}' as group '{group_id}' instance '{node_id}'"
                    );
                    self.packs.message = self.status.clone();
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
        if let Some((pack_id, material_id)) = open_material {
            let result = packs::find_pack(&self.packs.library_dir, &pack_id)
                .and_then(|pack| packs::material_project(&pack, &material_id));
            match result {
                Ok(project) => {
                    let name = project.name.clone();
                    self.editor = Editor::new(project);
                    self.path = None;
                    self.file_error = None;
                    self.preview.key = None;
                    self.canvas.request_fit();
                    self.refresh_buffers();
                    self.status =
                        format!("Opened material preset '{pack_id}/{material_id}' ({name})");
                    self.packs.message = self.status.clone();
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
        if let Some((pack_id, preset_id)) = apply_preset {
            let result = packs::find_pack(&self.packs.library_dir, &pack_id).and_then(|pack| {
                let node_id = self.editor.apply_node_preset(&pack, &preset_id)?;
                Ok((node_id, pack))
            });
            match result {
                Ok((node_id, pack)) => {
                    let preset_name = pack
                        .node_presets
                        .iter()
                        .find(|p| p.id == preset_id)
                        .map(|p| p.name.clone())
                        .unwrap_or_else(|| preset_id.clone());
                    self.status = format!("Applied node preset '{preset_name}' to '{node_id}'");
                    self.packs.message = self.status.clone();
                    self.packs.error = None;
                }
                Err(e) => {
                    self.packs.error = Some(e.one_line());
                    self.packs.message = e.one_line();
                    self.status = self.packs.message.clone();
                }
            }
        }
    }

    // ---- UI: plugins panel ----------------------------------------------------
    fn plugins_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let dir = self.plugins_dir.clone();
        let reg = self.plugins.clone();
        let mut reload = false;
        let library_dir = self.packs.library_dir.clone();
        let packs_list = self.plugin_packs.clone();
        let packs_skipped = self.plugin_packs_skipped.clone();
        let packs_message = self.plugin_packs_message.clone();
        let packs_error = self.plugin_packs_error.clone();
        let mut import_pack = false;
        let mut export_pack: Option<(String, String)> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "plug-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Plugins")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Plugins").clicked() {
                    self.show_plugins_panel = false;
                }
                if primer::small_button_icon(ui, "Reload", "sync-16")
                    .on_hover_text("Reload plugin specs from the plugins folder")
                    .clicked()
                {
                    reload = true;
                }
            });
        });
        primer::caption(ui, format!("Folder: {}", dir.display()));
        primer::caption(
            ui,
            format!(
                "{} installed plugin(s) · {} node type(s) · {} validation issue(s)",
                reg.plugins.len(),
                reg.nodes.len(),
                reg.issues.len()
            ),
        );
        primer::caption(
            ui,
            format!(
                "{} pack(s) in the plugin pack registry \u{b7} {} skipped plugin spec(s)",
                packs_list.len(),
                packs_skipped.len()
            ),
        );
        if !self.plugins_message.is_empty() {
            primer::notice(ui, primer::NoticeKind::Success, &self.plugins_message);
        }
        ui.add_space(6.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("plugins-scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                primer::subheading(ui, "Plugin packs");
                primer::caption(
                    ui,
                    format!(
                        "Library: {} \u{b7} {}",
                        library_dir.display(),
                        packs_message
                    ),
                );
                ui.horizontal_wrapped(|ui| {
                    if primer::small_button_icon(ui, "Import pack...", "package-16")
                        .on_hover_text(
                            "Strictly validate and import a pack folder (pack.json with materials, group presets, node presets and plugin specs), then reload the registry",
                        )
                        .clicked()
                    {
                        import_pack = true;
                    }
                    if primer::small_button_icon(ui, "Reload registry", "sync-16")
                        .on_hover_text("Rescan installed packs and rebuild the plugin registry")
                        .clicked()
                    {
                        reload = true;
                    }
                });
                if let Some(err) = &packs_error {
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                if packs_list.is_empty() {
                    primer::muted(
                        ui,
                        "No packs installed. Import a pack folder to share materials, groups, node presets and plugin specs across projects.",
                    );
                }
                for pack in &packs_list {
                    egui::Frame::none()
                        .fill(p.bg_default)
                        .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                        .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                        .inner_margin(egui::Margin::same(8.0))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(
                                    egui::vec2(16.0, 16.0),
                                    egui::Sense::hover(),
                                );
                                primer::paint_icon(ui.painter(), rect, "package-16", p.fg_accent);
                                ui.add_space(2.0);
                                ui.label(
                                    RichText::new(&pack.name)
                                        .font(primer::semibold_font(primer::TEXT_SM))
                                        .color(p.fg_default),
                                );
                                primer::badge(ui, &pack.id, p.fg_muted, p.bg_neutral_muted);
                                primer::badge(
                                    ui,
                                    &format!("v{}", pack.version),
                                    p.fg_accent,
                                    p.bg_accent_muted,
                                );
                                if pack.enabled {
                                    primer::badge(ui, "enabled", p.fg_success, p.bg_success_muted);
                                } else {
                                    primer::badge(
                                        ui,
                                        "disabled",
                                        p.fg_attention,
                                        p.bg_attention_muted,
                                    );
                                }
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if primer::small_button_icon(ui, "Export", "download-16")
                                            .on_hover_text(
                                                "Export this pack to a portable folder with deterministic sorted files",
                                            )
                                            .clicked()
                                        {
                                            export_pack =
                                                Some((pack.id.clone(), pack.name.clone()));
                                        }
                                    },
                                );
                            });
                            primer::caption(ui, format!("source: {}", pack.source));
                            primer::caption(
                                ui,
                                format!(
                                    "{} material(s) \u{b7} {} group preset(s) \u{b7} {} node preset(s) \u{b7} {} plugin spec(s)",
                                    pack.material_count,
                                    pack.group_count,
                                    pack.node_preset_count,
                                    pack.plugins.len()
                                ),
                            );
                            if pack.plugins.is_empty() {
                                primer::muted(ui, "This pack has no plugin specs.");
                            }
                            for pl in &pack.plugins {
                                ui.add_space(2.0);
                                ui.horizontal_wrapped(|ui| {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::vec2(16.0, 16.0),
                                        egui::Sense::hover(),
                                    );
                                    primer::paint_icon(ui.painter(), rect, "plug-16", p.fg_accent);
                                    ui.label(
                                        RichText::new(&pl.name)
                                            .font(primer::medium_font(primer::TEXT_SM))
                                            .color(p.fg_default),
                                    );
                                    primer::badge(ui, &pl.id, p.fg_muted, p.bg_neutral_muted);
                                    if pl.loaded {
                                        primer::badge(
                                            ui,
                                            "loaded",
                                            p.fg_success,
                                            p.bg_success_muted,
                                        );
                                    } else {
                                        primer::badge(
                                            ui,
                                            "skipped",
                                            p.fg_attention,
                                            p.bg_attention_muted,
                                        );
                                    }
                                    primer::caption(
                                        ui,
                                        format!("spec: {}", pl.spec),
                                    );
                                });
                                if pl.loaded {
                                    primer::caption(
                                        ui,
                                        format!("nodes: {}", pl.nodes.join(", ")),
                                    );
                                } else if let Some(reason) = &pl.skip_reason {
                                    ui.label(
                                        RichText::new(format!("skip reason: {reason}"))
                                            .small()
                                            .color(p.fg_danger),
                                    );
                                }
                            }
                        });
                    ui.add_space(6.0);
                }
                primer::thin_rule(ui);
                ui.add_space(6.0);
                if reg.plugins.is_empty() {
                    primer::muted(
                        ui,
                        format!(
                            "No plugins installed in {}. Put signed-off JSON specs (*.json) in that folder and press Reload.",
                            dir.display()
                        ),
                    );
                }
                for plugin in &reg.plugins {
                    ui.label(
                        RichText::new(&plugin.name)
                            .font(primer::semibold_font(primer::TEXT_SM))
                            .color(p.fg_success),
                    );
                    primer::caption(
                        ui,
                        format!("id: {}  ·  {}", plugin.id, plugin.source.display()),
                    );
                    if !plugin.description.trim().is_empty() {
                        ui.label(
                            RichText::new(&plugin.description)
                                .small()
                                .color(p.fg_muted),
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
                                primer::badge(ui, "plugin-supplied", p.fg_success, p.bg_success_muted);
                                ui.label(
                                    RichText::new(&pn.display_name)
                                        .small()
                                        .color(p.fg_muted),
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
                            primer::caption(
                                ui,
                                format!(
                                    "category: {}  ·  {} parameter(s)  ·  outputs: {}",
                                    pn.category.as_str(),
                                    pn.params.len(),
                                    if outputs.is_empty() { "(none)".to_string() } else { outputs.join(", ") }
                                ),
                            );
                            if !pn.description.trim().is_empty() {
                                ui.label(
                                    RichText::new(&pn.description)
                                        .small()
                                        .color(p.fg_muted),
                                );
                            }
                        }
                    }
                    ui.add_space(6.0);
                    primer::thin_rule(ui);
                    ui.add_space(6.0);
                }
                if !reg.issues.is_empty() {
                    primer::notice(
                        ui,
                        primer::NoticeKind::Danger,
                        &format!("Validation errors ({} skipped)", reg.issues.len()),
                    );
                    for issue in &reg.issues {
                        ui.label(
                            RichText::new(format!("{}: {}", issue.path, issue.message))
                                .small()
                                .color(p.fg_danger),
                        );
                    }
                    ui.add_space(4.0);
                }
                primer::caption(
                    ui,
                    "Plugins are signed-off plain JSON specs. No native code is loaded or executed. A malformed spec is reported here and skipped; it never crashes the editor.",
                );
            });
        if reload {
            let (dir, reg) = load_plugin_registry();
            set_active_registry(reg.clone());
            self.plugins = reg;
            self.plugins_dir = dir;
            self.preview.key = None;
            self.refresh_plugin_packs();
            self.plugins_message = format!(
                "Reloaded: {} plugin(s), {} node type(s), {} validation issue(s), {} pack(s)",
                self.plugins.plugins.len(),
                self.plugins.nodes.len(),
                self.plugins.issues.len(),
                self.plugin_packs.len()
            );
            self.status = format!(
                "Reloaded plugins from {}: {} installed, {} issue(s)",
                self.plugins_dir.display(),
                self.plugins.plugins.len(),
                self.plugins.issues.len()
            );
            self.refresh_buffers();
        }
        if import_pack {
            if let Some(src) = rfd::FileDialog::new()
                .set_title("Choose a pack folder (contains pack.json)")
                .pick_folder()
            {
                match glaze_core::packs::install_pack(&src, &self.packs.library_dir) {
                    Ok(pack) => {
                        self.plugin_packs_error = None;
                        self.plugins_message = format!(
                            "Imported pack '{}' ({}) v{} from {} ({} plugin spec(s))",
                            pack.id,
                            pack.name,
                            pack.version,
                            src.display(),
                            pack.plugins.len()
                        );
                        self.status = self.plugins_message.clone();
                        let (dir, reg) = load_plugin_registry();
                        set_active_registry(reg.clone());
                        self.plugins = reg;
                        self.plugins_dir = dir;
                        self.preview.key = None;
                        self.refresh_plugin_packs();
                        self.refresh_buffers();
                    }
                    Err(e) => {
                        self.plugin_packs_error = Some(e.one_line());
                        self.status = e.one_line();
                    }
                }
            }
        }
        if let Some((id, name)) = export_pack {
            if let Some(out) = rfd::FileDialog::new()
                .set_title("Choose an empty folder for the exported pack")
                .pick_folder()
            {
                match glaze_core::packs::export_installed_pack(&self.packs.library_dir, &id, &out)
                {
                    Ok(report) => {
                        self.plugin_packs_error = None;
                        self.plugins_message = format!(
                            "Exported pack '{}' ({}) v{} to {} ({} file(s), {} bytes, deterministic sorted pack.json)",
                            report.id,
                            name,
                            report.version,
                            report.output,
                            report.files.len(),
                            report.total_bytes
                        );
                        self.status = self.plugins_message.clone();
                        self.refresh_plugin_packs();
                    }
                    Err(e) => {
                        self.plugin_packs_error = Some(e.one_line());
                        self.status = e.one_line();
                    }
                }
            }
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
                    library::refresh_thumbnails(&library_dir, &index, library::DEFAULT_THUMB_SIZE)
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

        let mut queue_msgs: Vec<QueueWorkerMsg> = Vec::new();
        let mut queue_disconnected = false;
        if let Some(rx) = self.queue.rx.as_ref() {
            loop {
                match rx.try_recv() {
                    Ok(msg) => queue_msgs.push(msg),
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        queue_disconnected = true;
                        break;
                    }
                }
            }
        }
        let mut queue_done: Option<Result<glaze_core::queue::QueueRunSummary, String>> = None;
        for msg in queue_msgs {
            match msg {
                QueueWorkerMsg::Progress(glaze_core::queue::QueueProgress::Started {
                    index,
                    total,
                    id,
                }) => {
                    if let Some(slot) = self.queue.statuses.get_mut(index) {
                        *slot = "running".to_string();
                    }
                    self.queue.progress_total = total;
                    self.queue.progress_active = Some((index + 1, id.clone()));
                    self.queue.message = format!("Running job {}/{total}: {id}", index + 1);
                }
                QueueWorkerMsg::Progress(glaze_core::queue::QueueProgress::Finished {
                    index,
                    total,
                    id: _,
                    status,
                }) => {
                    if let Some(slot) = self.queue.statuses.get_mut(index) {
                        *slot = status;
                    }
                    self.queue.progress_total = total;
                    self.queue.progress_done = (self.queue.progress_done + 1).min(total);
                    if self
                        .queue
                        .progress_active
                        .as_ref()
                        .map(|(active, _)| *active == index + 1)
                        .unwrap_or(false)
                    {
                        self.queue.progress_active = None;
                    }
                }
                QueueWorkerMsg::Progress(glaze_core::queue::QueueProgress::WorkerJoined {
                    worker_id,
                }) => {
                    if !self.queue.worker_ids.contains(&worker_id) {
                        self.queue.worker_ids.push(worker_id);
                    }
                }
                QueueWorkerMsg::Progress(glaze_core::queue::QueueProgress::TileStarted {
                    worker_id,
                    ..
                }) => {
                    if !self.queue.worker_ids.contains(&worker_id) {
                        self.queue.worker_ids.push(worker_id);
                    }
                    self.queue.message = format!(
                        "Rendering pixel tiles with {} worker(s): {}",
                        self.queue.worker_ids.len(),
                        self.queue.worker_ids.join(", ")
                    );
                }
                QueueWorkerMsg::Progress(glaze_core::queue::QueueProgress::TileFinished {
                    ..
                }) => {
                    self.queue.tiles_done += 1;
                    if let Some(summary) = self.queue.summary.as_ref() {
                        self.queue.tiles_total = summary.tiles_total;
                    }
                }
                QueueWorkerMsg::Done(res) => queue_done = Some(res),
            }
        }
        if queue_done.is_none() && queue_disconnected && self.queue.rx.is_some() {
            queue_done = Some(Err("queue worker stopped without a summary".to_string()));
        }
        if let Some(msg) = queue_done {
            self.queue.rx = None;
            self.queue.running = false;
            self.queue.cancel = None;
            self.queue.progress_active = None;
            match msg {
                Ok(summary) => {
                    self.queue.progress_total = summary.total_jobs;
                    self.queue.progress_done = summary.ok + summary.failed + summary.cancelled;
                    for (i, rec) in summary.jobs.iter().enumerate() {
                        if let Some(slot) = self.queue.statuses.get_mut(i) {
                            *slot = rec.status.clone();
                        }
                        if let Some(job) = self.queue.jobs.get_mut(i) {
                            *job = rec.clone();
                        }
                    }
                    self.queue.tiles_done = summary.tiles_done;
                    self.queue.tiles_total = summary.tiles_total;
                    self.queue.requeues = summary.requeues;
                    if !summary.workers.is_empty() {
                        self.queue.worker_ids = summary.workers.clone();
                    }
                    self.queue.message = format!(
                        "Finished: {} ok, {} failed, {} cancelled, {} pending in {} ms; {} worker(s), {}/{} tiles, {} requeue(s); state: {}",
                        summary.ok,
                        summary.failed,
                        summary.cancelled,
                        summary.pending,
                        summary.total_wall_ms,
                        self.queue.worker_ids.len(),
                        summary.tiles_done,
                        summary.tiles_total,
                        summary.requeues,
                        summary.state_file
                    );
                    self.queue.error = None;
                    self.queue.summary = Some(summary);
                }
                Err(e) => {
                    self.queue.error = Some(e.clone());
                    self.queue.message = format!("Queue run failed: {e}");
                }
            }
            ctx.request_repaint();
        }

        if self.library.loading {
            ctx.request_repaint_after(std::time::Duration::from_millis(60));
        }
        if self.batch.running || self.queue.running {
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
        self.library
            .thumbnails
            .insert(entry.id.clone(), tex.clone());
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
            Some(gs) if gs.starts_with("preset:") => load_preset(gs.trim_start_matches("preset:")),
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
        match self.editor.mutate_project(|project| {
            library::insert_group_into_project(project, &source, &group_id)
        }) {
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

    /// Built-in material library browser: 26 finished materials with search, category
    /// chips, tags, description and Open / Export actions. Opened projects are fully
    /// editable graph packs.
    fn builtin_library_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = primer::pal(ui);
        enum Act {
            Open(String),
            Export(String),
            Folder,
        }
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "book-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Material library")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            let _ = primer::tab(ui, true, "Built-in", "book-16");
            if primer::tab(ui, false, "Folder", "file-directory-16").clicked() {
                act = Some(Act::Folder);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Library").clicked() {
                    self.show_library_panel = false;
                }
            });
        });
        ui.add_space(2.0);
        primer::caption(
            ui,
            format!(
                "{} finished materials in editable packs · {} · search by name, tag or description",
                builtin_library::builtin_materials().len(),
                builtin_library::BUILTIN_LIBRARY_ID
            ),
        );
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search").small().color(p.fg_muted));
            primer::text_edit(
                ui,
                &mut self.library.query,
                "steel, wood, rough, tiles...",
                220.0,
            );
            if primer::small_button(ui, "Clear").clicked() {
                self.library.query.clear();
            }
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(ui, "CATEGORY");
            for cat in [
                "", "metals", "wood", "stone", "fabric", "terrain", "glass", "ceramic", "organic",
            ] {
                let label = if cat.is_empty() { "All" } else { cat };
                let selected = if cat.is_empty() {
                    self.library.category.is_empty()
                } else {
                    self.library.category == cat
                };
                if primer::tab(ui, selected, label, "bookmark-16").clicked() {
                    self.library.category = cat.to_string();
                }
            }
        });
        let items = builtin_library::search_builtin(
            &self.library.query,
            if self.library.category.is_empty() {
                None
            } else {
                Some(self.library.category.as_str())
            },
        );
        ui.add_space(4.0);
        primer::caption(
            ui,
            format!(
                "{} of {} materials",
                items.len(),
                builtin_library::builtin_materials().len()
            ),
        );
        primer::thin_rule(ui);
        ui.add_space(4.0);
        egui::ScrollArea::vertical()
            .id_salt("builtin-library-scroll")
            .max_height(430.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for m in &items {
                    egui::Frame::none()
                        .fill(p.bg_default)
                        .stroke(egui::Stroke::new(1.0_f32, p.border_default))
                        .rounding(egui::Rounding::same(6.0))
                        .inner_margin(egui::Margin::symmetric(10.0, 8.0))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&m.name)
                                        .font(primer::semibold_font(primer::TEXT_SM))
                                        .color(p.fg_default),
                                );
                                primer::badge(ui, &m.category, p.fg_accent, p.bg_accent_muted);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if primer::small_button(ui, "Export .glaze").clicked() {
                                            act = Some(Act::Export(m.id.clone()));
                                        }
                                        if primer::primary_button(ui, "Open", Some("pencil-16"))
                                            .clicked()
                                        {
                                            act = Some(Act::Open(m.id.clone()));
                                        }
                                    },
                                );
                            });
                            ui.label(RichText::new(&m.description).small().color(p.fg_muted));
                            ui.horizontal_wrapped(|ui| {
                                for tag in &m.tags {
                                    primer::badge(
                                        ui,
                                        &format!("#{tag}"),
                                        p.fg_muted,
                                        p.bg_neutral_muted,
                                    );
                                }
                            });
                        });
                    ui.add_space(4.0);
                }
                if items.is_empty() {
                    primer::notice(
                        ui,
                        primer::NoticeKind::Info,
                        "No built-in materials match this search.",
                    );
                }
            });
        match act {
            Some(Act::Folder) => {
                self.library.builtin = false;
                self.library.worker_done = false;
                self.library.worker_started = false;
            }
            Some(Act::Open(id)) => match builtin_library::load_builtin_project(&id) {
                Ok(project) => {
                    let name = project.name.clone();
                    self.editor.replace_project(project);
                    self.path = None;
                    self.file_error = None;
                    self.preview.key = None;
                    self.preview3d.time = 0.0;
                    self.preview3d.playing = false;
                    self.param_drag_before = None;
                    self.param_text_before.clear();
                    self.param_text_buffers.clear();
                    self.canvas.request_fit();
                    self.show_library_panel = false;
                    self.show_3d_center = false;
                    self.show_timeline = false;
                    self.status = format!("Opened built-in material '{name}' as an editable graph pack (save a copy with Save As)");
                }
                Err(e) => {
                    self.library.error = Some(e.one_line());
                }
            },
            Some(Act::Export(id)) => {
                let dir = rfd::FileDialog::new()
                    .set_title("Export built-in material into folder")
                    .set_directory(&self.library.source_dir)
                    .pick_folder();
                if let Some(dir) = dir {
                    match builtin_library::export_builtin_project(&id, &dir) {
                        Ok(path) => {
                            self.library.message =
                                format!("Exported editable pack to {}", path.display());
                            self.status = self.library.message.clone();
                            self.library.worker_done = false;
                            self.library.worker_started = false;
                            if !self.library.builtin {
                                let _ = ctx;
                            }
                        }
                        Err(e) => {
                            self.library.error = Some(e.one_line());
                        }
                    }
                }
            }
            None => {}
        }
    }

    fn library_panel_ui(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if self.library.builtin {
            self.builtin_library_ui(ui, ctx);
            return;
        }
        let p = primer::pal(ui);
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
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "book-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Library")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            if primer::tab(ui, false, "Built-in", "book-16").clicked() {
                self.library.builtin = true;
            }
            let _ = primer::tab(ui, true, "Folder", "file-directory-16");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Library").clicked() {
                    self.show_library_panel = false;
                }
                if primer::small_button_icon(ui, "Refresh", "sync-16")
                    .on_hover_text("Rescan the source folder and refresh thumbnails")
                    .clicked()
                {
                    act = Some(Act::Refresh);
                }
            });
        });
        primer::caption(
            ui,
            format!(
                "Source: {}  ·  Cache: {}",
                self.library.source_dir.display(),
                self.library.library_dir.display()
            ),
        );
        ui.add_space(4.0);
        if self.library.loading {
            ui.horizontal(|ui| {
                ui.spinner();
                primer::caption(ui, &self.library.message);
            });
        } else {
            primer::caption(ui, &self.library.message);
        }
        if let Some(err) = self.library.error.clone() {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, &err);
        }
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Search").small().color(p.fg_muted));
            primer::text_edit(ui, &mut self.library.query, "name, tag or text", 190.0);
            ui.label(RichText::new("Category").small().color(p.fg_muted));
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
            ui.label(RichText::new("Tag").small().color(p.fg_muted));
            primer::text_edit(ui, &mut self.library.tag, "exact tag", 92.0);
            ui.label(RichText::new("Preset").small().color(p.fg_muted));
            primer::text_edit(ui, &mut self.library.preset, "preset id", 92.0);
            ui.label(RichText::new("Group source").small().color(p.fg_muted));
            primer::text_edit(ui, &mut self.library.group_source, "preset: or path", 124.0);
        });
        ui.horizontal(|ui| {
            primer::toggle(ui, &mut self.library.favourites_only, "Favourites only");
            ui.label(RichText::new("Min stars").small().color(p.fg_muted));
            ui.add(egui::DragValue::new(&mut self.library.min_stars).range(0..=5));
            primer::toggle(ui, &mut self.library.auto_watch, "Watch folder");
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
        ui.add_space(4.0);
        ui.label(
            RichText::new(format!("{} matching entries", entries.len()))
                .small()
                .color(p.fg_muted),
        );
        ui.add_space(4.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        egui::ScrollArea::vertical()
            .id_salt("library-grid-scroll")
            .max_height(330.0)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                for chunk in entries.chunks(3) {
                    ui.horizontal_top(|ui| {
                        for entry in chunk {
                            let selected = self.library.selected.as_deref() == Some(entry.id.as_str());
                            let in_pack = self.library.pack_selection.contains(&entry.id);
                            egui::Frame::none()
                                .fill(if selected { p.bg_accent_muted } else { p.bg_default })
                                .stroke(egui::Stroke::new(
                                    if selected { 2.0_f32 } else { 1.0_f32 },
                                    if selected { p.border_accent_emphasis } else { p.border_default },
                                ))
                                .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
                                .inner_margin(egui::Margin::same(8.0))
                                .show(ui, |ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(176.0);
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
                                        } else if primer::button(
                                            ui,
                                            if self.library.loading { "rendering..." } else { "no thumbnail" },
                                        )
                                        .clicked()
                                        {
                                            act = Some(Act::Select(entry.id.clone()));
                                        }
                                        ui.add_space(4.0);
                                        ui.label(
                                            RichText::new(&entry.name)
                                                .font(primer::medium_font(primer::TEXT_SM))
                                                .color(p.fg_default),
                                        );
                                        ui.horizontal(|ui| {
                                            primer::badge(ui, entry.kind.as_str(), p.fg_muted, p.bg_neutral_muted);
                                            if entry.favourite {
                                                let (r, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                                                primer::paint_icon(ui.painter(), r, "heart-fill-16", p.fg_danger);
                                            }
                                        });
                                        let rating_text = format!(
                                            "{} · {}",
                                            entry.category,
                                            if entry.stars == 0 {
                                                "unrated".to_string()
                                            } else {
                                                format!("{} star(s)", entry.stars)
                                            }
                                        );
                                        primer::caption(ui, rating_text);
                                        let label = if in_pack { "In pack" } else { "Add to pack" };
                                        if primer::small_button_icon(ui, label, "package-16")
                                            .on_hover_text("Add or remove this entry from the portable pack selection")
                                            .clicked()
                                        {
                                            act = Some(Act::TogglePack(entry.id.clone()));
                                        }
                                    });
                                });
                        }
                    });
                    ui.add_space(8.0);
                }
            });
        ui.add_space(4.0);
        primer::thin_rule(ui);
        ui.add_space(6.0);
        let selected_entry = entries
            .iter()
            .find(|e| self.library.selected.as_deref() == Some(e.id.as_str()))
            .cloned();
        if let Some(entry) = selected_entry {
            primer::card(ui).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(&entry.name)
                            .font(primer::semibold_font(primer::TEXT_SM))
                            .color(p.fg_default),
                    );
                    primer::badge(ui, entry.kind.as_str(), p.fg_accent, p.bg_accent_muted);
                    primer::badge(ui, &entry.category, p.fg_muted, p.bg_neutral_muted);
                });
                primer::caption(
                    ui,
                    format!(
                        "id: {}  ·  {} node(s), {} group(s)",
                        entry.id, entry.node_count, entry.group_count
                    ),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(&entry.description)
                        .small()
                        .color(p.fg_default),
                );
                primer::caption(
                    ui,
                    format!(
                        "source: {}  ·  preset: {}  ·  group source: {}  ·  tags: {}",
                        entry.source,
                        entry.preset.as_deref().unwrap_or("-"),
                        entry.group_source.as_deref().unwrap_or("-"),
                        entry.tags.join(", ")
                    ),
                );
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Rating").small().color(p.fg_muted));
                    for n in 1..=5u8 {
                        if primer::rating_button(ui, n <= entry.stars, &format!("Set {n} star(s)"))
                            .clicked()
                        {
                            act = Some(Act::SetStars(entry.id.clone(), n));
                        }
                    }
                    if primer::tiny_icon_button_enabled(
                        ui,
                        entry.stars > 0,
                        "x-16",
                        "Clear the star rating",
                    )
                    .clicked()
                    {
                        act = Some(Act::SetStars(entry.id.clone(), 0));
                    }
                    let fav_label = if entry.favourite {
                        "Favourite"
                    } else {
                        "Add favourite"
                    };
                    let fav_icon = if entry.favourite {
                        "heart-fill-16"
                    } else {
                        "heart-16"
                    };
                    if primer::small_button_icon(ui, fav_label, fav_icon)
                        .on_hover_text("Toggle favourite")
                        .clicked()
                    {
                        act = Some(Act::SetFavourite(entry.id.clone(), !entry.favourite));
                    }
                });
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if entry.kind != LibraryKind::Group
                        && primer::primary_button(ui, "Open project", Some("file-16")).clicked()
                    {
                        act = Some(Act::Open(entry.clone()));
                    }
                    if entry.kind == LibraryKind::Preset
                        && primer::primary_button(ui, "New from preset", Some("plus-16")).clicked()
                    {
                        act = Some(Act::NewPreset(entry.clone()));
                    }
                    if entry.kind == LibraryKind::Group
                        && primer::primary_button(ui, "Insert group", Some("plus-16")).clicked()
                    {
                        act = Some(Act::InsertGroup(entry.clone()));
                    }
                    let in_pack = self.library.pack_selection.contains(&entry.id);
                    if primer::button_with_icon(
                        ui,
                        if in_pack {
                            "Remove from pack"
                        } else {
                            "Add to pack"
                        },
                        "package-16",
                    )
                    .clicked()
                    {
                        act = Some(Act::TogglePack(entry.id.clone()));
                    }
                });
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                primer::caption(
                    ui,
                    format!(
                        "Portable pack: {} selected",
                        self.library.pack_selection.len()
                    ),
                );
                if primer::small_button_enabled(
                    ui,
                    !self.library.pack_selection.is_empty(),
                    "Export pack...",
                    Some("upload-16"),
                )
                .clicked()
                {
                    act = Some(Act::ExportPack);
                }
                if primer::small_button_icon(ui, "Import pack...", "download-16").clicked() {
                    act = Some(Act::ImportPack);
                }
                if primer::small_button_enabled(
                    ui,
                    !self.library.pack_selection.is_empty(),
                    "Clear",
                    None,
                )
                .clicked()
                {
                    act = Some(Act::ClearPack);
                }
            });
            if !self.library.pack_message.is_empty() {
                ui.add_space(4.0);
                primer::notice(ui, primer::NoticeKind::Success, &self.library.pack_message);
            }
        } else if !entries.is_empty() {
            primer::muted(ui, "Select an entry to preview and open it.");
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
                match library::rate_entry(&self.library.library_dir, &id, None, Some(favourite)) {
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
                    self.library.error =
                        Some("Scan the library before exporting a pack".to_string());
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

    fn batch_resolved_log_dir(&self) -> PathBuf {
        let custom = self.batch.log_dir.trim();
        if custom.is_empty() {
            batch::default_log_dir(&self.batch.job_file)
        } else {
            PathBuf::from(custom)
        }
    }

    fn queue_resolved_log_dir(&self) -> PathBuf {
        let custom = self.queue.log_dir.trim();
        if custom.is_empty() {
            batch::default_log_dir(&self.queue.queue_file)
        } else {
            PathBuf::from(custom)
        }
    }

    fn batch_log_dir_problem(&self) -> Option<String> {
        if !self.batch.write_logs {
            return None;
        }
        let dir = self.batch_resolved_log_dir();
        if dir.exists() && !dir.is_dir() {
            return Some(format!(
                "Log folder '{}' is a file. Choose a folder or clear the field to use the default.",
                dir.display()
            ));
        }
        None
    }

    fn start_batch_run(&mut self, ctx: &egui::Context) {
        if self.batch.running {
            return;
        }
        let path = self.batch.job_file.clone();
        if !path.is_file() {
            self.batch.error = Some(format!(
                "Job file '{}' does not exist. Use Browse to choose a batch manifest.",
                path.display()
            ));
            self.batch.message = "Batch not started.".to_string();
            return;
        }
        if let Some(problem) = self.batch_log_dir_problem() {
            self.batch.error = Some(problem);
            self.batch.message = "Batch not started.".to_string();
            return;
        }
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
        let resume = self.batch.resume;
        let log_dir = if self.batch.write_logs {
            Some(self.batch_resolved_log_dir())
        } else {
            None
        };
        let repaint = ctx.clone();
        let repaint_progress = ctx.clone();
        let progress_tx = tx.clone();
        let options = BatchRunOptions {
            resume,
            log_dir,
            progress: Some(Arc::new(move |event: BatchProgress| {
                let _ = progress_tx.send(BatchWorkerMsg::Progress(event));
                repaint_progress.request_repaint();
            })),
            report_path: None,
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
        let p = primer::pal(ui);
        enum Act {
            Load,
            Start,
            Stop,
            BrowseJob,
            BrowseLog,
            DefaultLog,
        }
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "table-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Batch farm")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Batch farm").clicked() {
                    self.show_batch_panel = false;
                }
                if primer::primary_button_enabled(ui, !self.batch.running, "Start", Some("play-16"))
                    .clicked()
                {
                    act = Some(Act::Start);
                }
                let stop_resp = if self.batch.running {
                    primer::danger_button(ui, "Stop", Some("stop-16"))
                } else {
                    primer::button_enabled(ui, false, "Stop", Some("stop-16"))
                };
                if stop_resp.clicked() && self.batch.running {
                    act = Some(Act::Stop);
                }
                if primer::button_enabled(
                    ui,
                    !self.batch.running,
                    "Load",
                    Some("file-directory-16"),
                )
                .clicked()
                {
                    act = Some(Act::Load);
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Job file").small().color(p.fg_muted));
            let mut text = self.batch.job_file.display().to_string();
            if primer::text_edit_enabled(ui, !self.batch.running, &mut text, "jobs.json", 300.0)
                .changed()
            {
                self.batch.job_file = PathBuf::from(text);
            }
            if primer::button_enabled(ui, !self.batch.running, "Browse", Some("file-directory-16"))
                .clicked()
            {
                act = Some(Act::BrowseJob);
            }
            ui.label(RichText::new("Workers").small().color(p.fg_muted));
            ui.add_enabled(
                !self.batch.running,
                egui::DragValue::new(&mut self.batch.workers).range(1..=8),
            );
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.add_enabled_ui(!self.batch.running, |ui| {
                primer::checkbox(ui, &mut self.batch.resume, "Resume finished jobs");
                primer::checkbox(ui, &mut self.batch.write_logs, "Write per-job logs");
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log folder").small().color(p.fg_muted));
            let default_dir = batch::default_log_dir(&self.batch.job_file);
            let mut text = if self.batch.log_dir.trim().is_empty() {
                default_dir.display().to_string()
            } else {
                self.batch.log_dir.clone()
            };
            let enabled = !self.batch.running && self.batch.write_logs;
            ui.add_enabled_ui(enabled, |ui| {
                if primer::text_edit_enabled(ui, enabled, &mut text, "batch-logs", 250.0).changed()
                    && text.trim() != default_dir.display().to_string()
                {
                    self.batch.log_dir = text.trim().to_string();
                }
            });
            if primer::button_enabled(ui, enabled, "Browse", Some("file-directory-16")).clicked() {
                act = Some(Act::BrowseLog);
            }
            if primer::button_enabled(ui, !self.batch.running, "Default", Some("sync-16"))
                .clicked()
            {
                act = Some(Act::DefaultLog);
            }
            primer::caption(ui, "empty = batch-logs next to the job file");
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            if self.batch.write_logs {
                primer::caption(
                    ui,
                    format!("Logs: {}", self.batch_resolved_log_dir().display()),
                );
            } else {
                primer::caption(ui, "Logs: off (enable Write per-job logs to write one log per job)");
            }
        });
        ui.add_space(2.0);
        let report_path = batch::batch_report_path(&self.batch.job_file);
        let report_exists = report_path.is_file();
        if self.batch.resume {
            primer::caption(
                ui,
                if report_exists {
                    format!(
                        "Resume: skips jobs marked ok in {} and reuses their recorded outputs",
                        report_path.display()
                    )
                } else {
                    format!(
                        "Resume: no previous report at {}; all jobs run",
                        report_path.display()
                    )
                },
            );
        } else {
            primer::caption(
                ui,
                format!(
                    "Resume: off; all jobs run and a new report replaces {}",
                    report_path.display()
                ),
            );
        }
        if let Some(problem) = self.batch_log_dir_problem() {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, &problem);
        }
        ui.add_space(4.0);
        if self.batch.running {
            ui.horizontal(|ui| {
                ui.spinner();
                primer::caption(ui, &self.batch.message);
            });
        } else {
            primer::caption(ui, &self.batch.message);
        }
        let progress_total = self.batch.progress_total.max(self.batch.jobs.len());
        if self.batch.running
            || self.batch.progress_done > 0
            || self.batch.progress_active.is_some()
        {
            let fraction = if progress_total == 0 {
                0.0
            } else {
                (self.batch.progress_done as f32 / progress_total as f32).min(1.0)
            };
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                primer::progress_bar(ui, fraction, 280.0);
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
                primer::caption(ui, detail);
            });
        }
        if let Some(err) = self.batch.error.clone() {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, &err);
        }
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);
        primer::subheading(ui, "Queue");
        ui.add_space(4.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("batch-queue-scroll")
                    .max_height(156.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("batch-queue-grid")
                            .num_columns(7)
                            .striped(true)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                for h in ["ID", "Project", "Target", "Format", "Size", "Status", "Threads / cache"] {
                                    ui.label(
                                        RichText::new(h)
                                            .font(primer::semibold_font(primer::TEXT_XS))
                                            .color(p.fg_muted),
                                    );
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
                                    ui.label(
                                        RichText::new(&id).small().monospace().color(p.fg_default),
                                    );
                                    ui.label(
                                        RichText::new(
                                            Path::new(&job.project)
                                                .file_name()
                                                .map(|s| s.to_string_lossy().to_string())
                                                .unwrap_or_else(|| job.project.clone()),
                                        )
                                        .small()
                                        .color(p.fg_default),
                                    );
                                    ui.label(RichText::new(&job.target).small().color(p.fg_muted));
                                    ui.label(RichText::new(&job.format).small().color(p.fg_muted));
                                    ui.label(
                                        RichText::new(job.size.to_string())
                                            .small()
                                            .color(p.fg_muted),
                                    );
                                    let (fg, bg) = match status.as_str() {
                                        "ok" => (p.fg_success, p.bg_success_muted),
                                        "failed" => (p.fg_danger, p.bg_danger_muted),
                                        "cancelled" => (p.fg_attention, p.bg_attention_muted),
                                        "queued" | "running" => (p.fg_accent, p.bg_accent_muted),
                                        _ => (p.fg_muted, p.bg_neutral_muted),
                                    };
                                    primer::badge(ui, &status, fg, bg);
                                    let mem = self
                                        .batch
                                        .report
                                        .as_ref()
                                        .and_then(|r| r.jobs.iter().find(|rj| rj.id == id))
                                        .and_then(|rj| rj.memory.as_ref());
                                    match mem {
                                        Some(m) => primer::caption(
                                            ui,
                                            format!(
                                                "threads {} · cache {} hit / {} miss",
                                                m.threads_used, m.cache_hits, m.cache_misses
                                            ),
                                        ),
                                        None => primer::caption(ui, "—"),
                                    };
                                    ui.end_row();
                                }
                            });
                    });
            });
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);
        primer::subheading(ui, "Finished report");
        ui.add_space(4.0);
        if let Some(report) = self.batch.report.clone() {
            primer::card(ui).show(ui, |ui| {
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
                    .small()
                    .color(p.fg_default),
                );
                let resumed = report.jobs.iter().filter(|j| j.resumed).count();
                primer::caption(
                    ui,
                    format!(
                        "report: {}{}",
                        batch::batch_report_path(&self.batch.job_file).display(),
                        if resumed > 0 {
                            format!(" · {resumed} job(s) resumed from previous report")
                        } else {
                            String::new()
                        }
                    ),
                );
                if self.batch.write_logs {
                    let dir = if self.batch.log_dir.trim().is_empty() {
                        batch::default_log_dir(&self.batch.job_file)
                    } else {
                        PathBuf::from(self.batch.log_dir.trim())
                    };
                    primer::caption(ui, format!("logs: {}", dir.display()));
                }
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("batch-report-scroll")
                    .max_height(170.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for job in &report.jobs {
                            let (fg, bg) = match job.status {
                                BatchJobStatus::Ok => (p.fg_success, p.bg_success_muted),
                                BatchJobStatus::Failed => (p.fg_danger, p.bg_danger_muted),
                                BatchJobStatus::Cancelled => (p.fg_attention, p.bg_attention_muted),
                            };
                            ui.horizontal(|ui| {
                                primer::badge(ui, job.status.as_str(), fg, bg);
                                ui.label(
                                    RichText::new(format!(
                                        "{} wall {} ms, export {} ms, {} bytes, {} file(s){}{}",
                                        job.id,
                                        job.wall_ms,
                                        job.export_ms,
                                        job.output_bytes,
                                        job.files.len(),
                                        job.memory
                                            .as_ref()
                                            .map(|m| format!(" · threads {} used", m.threads_used))
                                            .unwrap_or_default(),
                                        job.memory
                                            .as_ref()
                                            .map(|m| format!(
                                                " · cache {} hit / {} miss (load {:.1} ms, store {:.1} ms)",
                                                m.cache_hits, m.cache_misses, m.cache_hit_ms, m.cache_store_ms
                                            ))
                                            .unwrap_or_default()
                                    ))
                                    .small()
                                    .color(p.fg_default),
                                );
                            });
                            if let Some(err) = &job.error {
                                ui.label(
                                    RichText::new(format!("error: {err}"))
                                        .small()
                                        .color(p.fg_danger),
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
                                    .color(p.fg_muted),
                                );
                            }
                        }
                    });
            });
        } else {
            primer::muted(ui, "No report loaded yet. Press Start to run the queue.");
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
            Some(Act::BrowseJob) => {
                let start_dir = self
                    .batch
                    .job_file
                    .parent()
                    .filter(|p| !p.as_os_str().is_empty())
                    .map(|p| p.to_path_buf())
                    .unwrap_or_else(|| PathBuf::from("."));
                if let Some(picked) = rfd::FileDialog::new()
                    .set_directory(start_dir)
                    .add_filter("Batch manifest", &["json", "toml"])
                    .pick_file()
                {
                    self.batch.job_file = picked.clone();
                    self.batch = {
                        let mut state = load_batch_state(picked, self.batch.workers);
                        state.resume = self.batch.resume;
                        state.write_logs = self.batch.write_logs;
                        state.log_dir = self.batch.log_dir.clone();
                        state
                    };
                    self.status = format!("Batch: {}", self.batch.message);
                }
            }
            Some(Act::BrowseLog) => {
                let start_dir = self.batch_resolved_log_dir();
                let start_dir = if start_dir.is_dir() {
                    start_dir
                } else {
                    start_dir
                        .parent()
                        .map(|p| p.to_path_buf())
                        .unwrap_or_else(|| PathBuf::from("."))
                };
                if let Some(picked) = rfd::FileDialog::new()
                    .set_directory(start_dir)
                    .pick_folder()
                {
                    self.batch.log_dir = picked.display().to_string();
                    self.batch.write_logs = true;
                    self.batch.error = None;
                }
            }
            Some(Act::DefaultLog) => {
                self.batch.log_dir.clear();
                self.batch.error = None;
            }
            None => {}
        }
    }

    fn start_queue_run(&mut self, ctx: &egui::Context) {
        self.start_queue_run_mode(ctx, false);
    }

    fn start_queue_run_mode(&mut self, ctx: &egui::Context, drain: bool) {
        if self.queue.running {
            return;
        }
        std::env::set_var(
            "GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS",
            self.queue.stale_timeout_ms.max(100).to_string(),
        );
        let path = self.queue.queue_file.clone();
        let resume = drain || self.queue.resume;
        let workers = self.queue.workers.clamp(1, 8);
        let secret = if self.queue.secret.trim().is_empty() {
            None
        } else {
            Some(self.queue.secret.trim().to_string())
        };
        let auth_token = if self.queue.auth_token.trim().is_empty() {
            None
        } else {
            Some(self.queue.auth_token.trim().to_string())
        };
        let security = glaze_core::queue_dist::QueueSecurity {
            secret,
            auth_token,
            retry_attempts: self.queue.retry_attempts.clamp(1, 100),
            retry_base_ms: self.queue.retry_base_ms.clamp(1, 60_000),
            ..glaze_core::queue_dist::QueueSecurity::default()
        };
        // v2.9.0: the queue writes one real log file per job into the resolved folder.
        let custom_log = self.queue.log_dir.trim().to_string();
        glaze_core::queue::set_queue_log_dir_override(if custom_log.is_empty() {
            None
        } else {
            Some(PathBuf::from(custom_log))
        });
        let (tx, rx) = mpsc::channel::<QueueWorkerMsg>();
        let cancel = Arc::new(AtomicBool::new(false));
        self.queue.cancel = Some(cancel.clone());
        self.queue.rx = Some(rx);
        self.queue.running = true;
        self.queue.error = None;
        self.queue.summary = None;
        self.queue.progress_done = 0;
        self.queue.progress_total = self.queue.jobs.len();
        self.queue.progress_active = None;
        self.queue.worker_ids.clear();
        self.queue.tiles_done = 0;
        self.queue.tiles_total = 0;
        self.queue.requeues = 0;
        self.queue.message = if drain {
            format!("Draining render queue with {workers} socket worker(s); workers stop when the queue is empty...")
        } else {
            format!("Running render queue with {workers} socket worker(s)...")
        };
        for s in &mut self.queue.statuses {
            *s = "pending".to_string();
        }
        let repaint = ctx.clone();
        let repaint_progress = ctx.clone();
        let progress_tx = tx.clone();
        let progress: Arc<dyn Fn(glaze_core::queue::QueueProgress) + Send + Sync> =
            Arc::new(move |event| {
                let _ = progress_tx.send(QueueWorkerMsg::Progress(event));
                repaint_progress.request_repaint();
            });
        std::thread::spawn(move || {
            let result = if drain {
                glaze_core::queue_dist::drain_queue_distributed_local(
                    &path,
                    None,
                    Some(progress),
                    workers,
                    &security,
                )
            } else {
                glaze_core::queue_dist::run_queue_distributed_local_with_security(
                    &path,
                    None,
                    resume,
                    Some(cancel),
                    Some(progress),
                    workers,
                    &security,
                )
            }
            .map_err(|e| e.one_line());
            let _ = tx.send(QueueWorkerMsg::Done(result));
            repaint.request_repaint();
        });
    }

    fn stop_queue_run(&mut self) {
        if let Some(cancel) = &self.queue.cancel {
            cancel.store(true, Ordering::SeqCst);
            self.queue.message =
                "Stop requested: the current job finishes, then the remaining jobs are marked cancelled"
                    .to_string();
        }
    }

    fn queue_panel_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        enum Act {
            Load,
            Start,
            Stop,
            Drain,
            BrowseLog,
            DefaultLog,
        }
        let mut act: Option<Act> = None;
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
            primer::paint_icon(ui.painter(), rect, "list-unordered-16", p.fg_muted);
            ui.add_space(2.0);
            ui.label(
                RichText::new("Render queue")
                    .font(primer::semibold_font(primer::TEXT_MD))
                    .color(p.fg_default),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if primer::tiny_icon_button(ui, "x-16", "Close Render queue").clicked() {
                    self.show_queue_panel = false;
                }
                if primer::primary_button_enabled(ui, !self.queue.running, "Drain", Some("check-circle-16"))
                    .on_hover_text("Finish every remaining job with resume, then stop the workers when the queue is empty")
                    .clicked()
                {
                    act = Some(Act::Drain);
                }
                if primer::primary_button_enabled(ui, !self.queue.running, "Start", Some("play-16"))
                    .clicked()
                {
                    act = Some(Act::Start);
                }
                let stop_resp = if self.queue.running {
                    primer::danger_button(ui, "Stop", Some("stop-16"))
                } else {
                    primer::button_enabled(ui, false, "Stop", Some("stop-16"))
                };
                if stop_resp.clicked() && self.queue.running {
                    act = Some(Act::Stop);
                }
                if primer::button_enabled(
                    ui,
                    !self.queue.running,
                    "Load",
                    Some("file-directory-16"),
                )
                .clicked()
                {
                    act = Some(Act::Load);
                }
            });
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Queue file").small().color(p.fg_muted));
            let mut text = self.queue.queue_file.display().to_string();
            if primer::text_edit_enabled(ui, !self.queue.running, &mut text, "jobs.json", 360.0)
                .changed()
            {
                self.queue.queue_file = PathBuf::from(text);
            }
            ui.add_enabled_ui(!self.queue.running, |ui| {
                primer::checkbox(ui, &mut self.queue.resume, "Resume ok jobs");
            });
            ui.label(RichText::new("Workers").small().color(p.fg_muted));
            ui.add_enabled(
                !self.queue.running,
                egui::DragValue::new(&mut self.queue.workers).range(1..=8),
            );
            ui.label(RichText::new("Stale timeout ms").small().color(p.fg_muted));
            ui.add_enabled(
                !self.queue.running,
                egui::DragValue::new(&mut self.queue.stale_timeout_ms)
                    .range(100..=600_000)
                    .speed(100),
            )
            .on_hover_text("Worker heartbeat timeout (GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS, default 5000 ms). A worker with no heartbeat is marked stale and its tiles are requeued.");
        });
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Log folder").small().color(p.fg_muted));
            let default_dir = batch::default_log_dir(&self.queue.queue_file);
            let mut text = if self.queue.log_dir.trim().is_empty() {
                default_dir.display().to_string()
            } else {
                self.queue.log_dir.clone()
            };
            let enabled = !self.queue.running;
            ui.add_enabled_ui(enabled, |ui| {
                if primer::text_edit_enabled(ui, enabled, &mut text, "batch-logs", 250.0).changed()
                    && text.trim() != default_dir.display().to_string()
                {
                    self.queue.log_dir = text.trim().to_string();
                }
            });
            if primer::button_enabled(ui, enabled, "Browse", Some("file-directory-16")).clicked() {
                act = Some(Act::BrowseLog);
            }
            if primer::button_enabled(ui, !self.queue.running, "Default", Some("sync-16"))
                .clicked()
            {
                act = Some(Act::DefaultLog);
            }
            primer::caption(ui, "empty = batch-logs next to the job file");
        });
        ui.add_space(2.0);
        ui.horizontal_wrapped(|ui| {
            primer::caption(
                ui,
                format!("Logs: {}", self.queue_resolved_log_dir().display()),
            );
        });
        ui.add_space(2.0);
        let state_path = glaze_core::queue::default_state_path(&self.queue.queue_file);
        let plan_exists = state_path.is_file();
        let ok_jobs = self
            .queue
            .statuses
            .iter()
            .filter(|s| s.as_str() == "ok")
            .count();
        if self.queue.resume {
            primer::caption(
                ui,
                if plan_exists {
                    format!(
                        "Resume: skips {ok_jobs} job(s) marked ok in {} and reuses their recorded outputs",
                        state_path.display()
                    )
                } else {
                    format!(
                        "Resume: no previous resume plan at {}; all jobs run",
                        state_path.display()
                    )
                },
            );
        } else {
            primer::caption(
                ui,
                format!(
                    "Resume: off; all jobs run and a new state replaces {}",
                    state_path.display()
                ),
            );
        }
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Shared secret").small().color(p.fg_muted));
            primer::text_edit_enabled(
                ui,
                !self.queue.running,
                &mut self.queue.secret,
                "optional shared secret",
                150.0,
            );
            ui.label(RichText::new("Auth token").small().color(p.fg_muted));
            primer::text_edit_enabled(
                ui,
                !self.queue.running,
                &mut self.queue.auth_token,
                "optional auth token",
                170.0,
            );
            ui.label(RichText::new("Retry").small().color(p.fg_muted));
            ui.add_enabled(
                !self.queue.running,
                egui::DragValue::new(&mut self.queue.retry_attempts).range(1..=100),
            )
            .on_hover_text("Worker reconnect attempts with exponential backoff (GLAZE_QUEUE_RETRY_ATTEMPTS, default 5).");
            ui.label(RichText::new("Backoff ms").small().color(p.fg_muted));
            ui.add_enabled(
                !self.queue.running,
                egui::DragValue::new(&mut self.queue.retry_base_ms)
                    .range(1..=60_000)
                    .speed(10),
            )
            .on_hover_text("Base delay in milliseconds for exponential reconnect backoff (GLAZE_QUEUE_RETRY_BASE_MS, default 100).");
        });
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            primer::badge(ui, "Priority -100..100", p.fg_accent, p.bg_accent_muted);
            primer::badge(ui, "Heartbeat 1 s", p.fg_muted, p.bg_neutral_muted);
            primer::badge(
                ui,
                if self.queue.auth_token.trim().is_empty() {
                    "Auth token off"
                } else {
                    "Auth token on"
                },
                if self.queue.auth_token.trim().is_empty() {
                    p.fg_muted
                } else {
                    p.fg_success
                },
                if self.queue.auth_token.trim().is_empty() {
                    p.bg_neutral_muted
                } else {
                    p.bg_success_muted
                },
            );
            primer::badge(
                ui,
                &format!(
                    "Retry {} x {} ms backoff",
                    self.queue.retry_attempts, self.queue.retry_base_ms
                ),
                p.fg_muted,
                p.bg_neutral_muted,
            );
            primer::badge(
                ui,
                &format!(
                    "Stopped workers: {}",
                    self.queue
                        .summary
                        .as_ref()
                        .map(|s| s.workers.len())
                        .unwrap_or(0)
                ),
                p.fg_muted,
                p.bg_neutral_muted,
            );
            primer::caption(
                ui,
                format!("Stale timeout {} ms", self.queue.stale_timeout_ms),
            );
        });
        ui.add_space(4.0);
        if self.queue.running {
            ui.horizontal(|ui| {
                ui.spinner();
                primer::caption(ui, &self.queue.message);
            });
        } else {
            primer::caption(ui, &self.queue.message);
        }
        let total = self.queue.progress_total.max(self.queue.jobs.len());
        if self.queue.running
            || self.queue.progress_done > 0
            || self.queue.progress_active.is_some()
        {
            let fraction = if total == 0 {
                0.0
            } else {
                (self.queue.progress_done as f32 / total as f32).min(1.0)
            };
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                primer::progress_bar(ui, fraction, 280.0);
                let detail = match &self.queue.progress_active {
                    Some((index, id)) => format!(
                        "{} of {} done · running job {} ({})",
                        self.queue.progress_done, total, index, id
                    ),
                    None => format!("{} of {} jobs done", self.queue.progress_done, total),
                };
                primer::caption(ui, detail);
            });
            if !self.queue.worker_ids.is_empty() || self.queue.tiles_total > 0 {
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    primer::caption(ui, "Workers");
                    for id in &self.queue.worker_ids {
                        primer::badge(ui, id, p.fg_accent, p.bg_accent_muted);
                    }
                    let tiles = if self.queue.tiles_total > 0 {
                        format!(
                            "· tiles {} / {} · requeues {}",
                            self.queue.tiles_done, self.queue.tiles_total, self.queue.requeues
                        )
                    } else {
                        String::new()
                    };
                    primer::caption(ui, tiles);
                });
            }
        }
        if let Some(err) = self.queue.error.clone() {
            ui.add_space(4.0);
            primer::notice(ui, primer::NoticeKind::Danger, &err);
        }
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);
        primer::subheading(ui, "Jobs");
        ui.add_space(4.0);
        egui::Frame::none()
            .fill(p.bg_default)
            .stroke(egui::Stroke::new(1.0_f32, p.border_default))
            .rounding(egui::Rounding::same(primer::RADIUS_MEDIUM))
            .inner_margin(egui::Margin::same(8.0))
            .show(ui, |ui| {
                let jobs_height = if self.options.queue_summary { 110.0 } else { 184.0 };
                egui::ScrollArea::vertical()
                    .id_salt("queue-jobs-scroll")
                    .max_height(jobs_height)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        egui::Grid::new("queue-jobs-grid")
                            .num_columns(6)
                            .striped(true)
                            .spacing([14.0, 6.0])
                            .show(ui, |ui| {
                                for h in ["ID", "Document", "Size", "Target", "Prio", "Status"] {
                                    ui.label(
                                        RichText::new(h)
                                            .font(primer::semibold_font(primer::TEXT_XS))
                                            .color(p.fg_muted),
                                    );
                                }
                                ui.end_row();
                                for (i, job) in self.queue.jobs.iter().enumerate() {
                                    let status = self
                                        .queue
                                        .statuses
                                        .get(i)
                                        .cloned()
                                        .unwrap_or_else(|| "pending".to_string());
                                    ui.label(
                                        RichText::new(&job.id)
                                            .small()
                                            .monospace()
                                            .color(p.fg_default),
                                    );
                                    ui.label(
                                        RichText::new(
                                            Path::new(&job.document)
                                                .file_name()
                                                .map(|s| s.to_string_lossy().to_string())
                                                .unwrap_or_else(|| job.document.clone()),
                                        )
                                        .small()
                                        .color(p.fg_default),
                                    );
                                    ui.label(
                                        RichText::new(job.size.to_string())
                                            .small()
                                            .color(p.fg_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!("{} · {}", job.target, job.format))
                                            .small()
                                            .color(p.fg_muted),
                                    );
                                    ui.label(
                                        RichText::new(if job.priority > 0 {
                                            format!("+{}", job.priority)
                                        } else {
                                            job.priority.to_string()
                                        })
                                        .small()
                                        .monospace()
                                        .color(
                                            if job.priority != 0 {
                                                p.fg_accent
                                            } else {
                                                p.fg_muted
                                            },
                                        ),
                                    );
                                    let (fg, bg) = match status.as_str() {
                                        "ok" => (p.fg_success, p.bg_success_muted),
                                        "failed" => (p.fg_danger, p.bg_danger_muted),
                                        "cancelled" => (p.fg_attention, p.bg_attention_muted),
                                        "running" => (p.fg_accent, p.bg_accent_muted),
                                        _ => (p.fg_muted, p.bg_neutral_muted),
                                    };
                                    primer::badge(ui, &status, fg, bg);
                                    ui.end_row();
                                }
                            });
                    });
            });
        ui.add_space(8.0);
        primer::thin_rule(ui);
        ui.add_space(8.0);
        let summary_top = ui.cursor().min.y;
        primer::subheading(ui, "Summary");
        ui.add_space(4.0);
        if let Some(summary) = self.queue.summary.clone() {
            // v3.0.0: show the threads and cache reuse of the last job in the header.
            if let Some(last) = summary.jobs.iter().rev().find_map(|j| j.memory.as_ref()) {
                primer::caption(
                    ui,
                    format!(
                        "Threads {} used per job · last job cache {} hit / {} miss ({:.1} ms load, {:.1} ms store)",
                        last.threads_used, last.cache_hits, last.cache_misses, last.cache_hit_ms, last.cache_store_ms
                    ),
                );
                ui.add_space(4.0);
            }
            primer::card(ui).show(ui, |ui| {
                ui.label(
                    RichText::new(format!(
                        "{} job(s): {} ok, {} failed, {} cancelled, {} pending  ·  wall {} ms  ·  export {} ms  ·  {} bytes",
                        summary.total_jobs,
                        summary.ok,
                        summary.failed,
                        summary.cancelled,
                        summary.pending,
                        summary.total_wall_ms,
                        summary.total_export_ms,
                        summary.total_output_bytes
                    ))
                    .small()
                    .color(p.fg_default),
                );
                primer::caption(ui, format!("state: {}", summary.state_file));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("queue-summary-scroll")
                    .max_height(215.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        for job in &summary.jobs {
                            let (fg, bg) = match job.status.as_str() {
                                "ok" => (p.fg_success, p.bg_success_muted),
                                "failed" => (p.fg_danger, p.bg_danger_muted),
                                "cancelled" => (p.fg_attention, p.bg_attention_muted),
                                _ => (p.fg_muted, p.bg_neutral_muted),
                            };
                            ui.horizontal(|ui| {
                                primer::badge(ui, &job.status, fg, bg);
                                ui.label(
                                    RichText::new(format!(
                                        "{} wall {} ms, export {} ms, {} bytes, {} file(s){}",
                                        job.id,
                                        job.wall_ms,
                                        job.export_ms,
                                        job.output_bytes,
                                        job.files.len(),
                                        if job.resumed { " (resumed)" } else { "" }
                                    ))
                                    .small()
                                    .color(p.fg_default),
                                );
                            });
                            if let Some(err) = &job.error {
                                ui.label(
                                    RichText::new(format!("error: {err}"))
                                        .small()
                                        .color(p.fg_danger),
                                );
                            }
                            if let Some(m) = &job.memory {
                                primer::caption(
                                    ui,
                                    format!(
                                        "threads {} used · cache {} hit / {} miss (load {:.1} ms, store {:.1} ms)",
                                        m.threads_used, m.cache_hits, m.cache_misses, m.cache_hit_ms, m.cache_store_ms
                                    ),
                                );
                            }
                            if let Some(log) = &job.log {
                                primer::caption(ui, format!("log: {log}"));
                            }
                            if let Some(m) = &job.memory {
                                primer::caption(
                                    ui,
                                    format!(
                                        "memory: {} · spill {:.1} MiB written, {:.1} MiB peak{}",
                                        m.mode,
                                        m.spill_bytes_written as f64 / (1024.0 * 1024.0),
                                        m.peak_spill_bytes as f64 / (1024.0 * 1024.0),
                                        job.peak_rss_kb
                                            .map(|kb| format!(" · peak RSS {:.1} MiB", kb as f64 / 1024.0))
                                            .unwrap_or_default()
                                    ),
                                );
                            }
                        }
                    });
            });
            if self.options.queue_summary {
                let bottom = ui.cursor().min.y;
                let rect = egui::Rect::from_min_max(
                    egui::pos2(ui.max_rect().left(), summary_top),
                    egui::pos2(ui.max_rect().right(), bottom),
                );
                ui.scroll_to_rect(rect, Some(egui::Align::Center));
            }
        } else {
            primer::muted(ui, "No run yet. Press Start to run the queue headlessly.");
        }
        ui.add_space(6.0);
        primer::notice(
            ui,
            primer::NoticeKind::Info,
            "Not encrypted at rest: queue files, state files, job inputs and rendered outputs are stored as plain files on disk. Secrets and TLS protect network traffic only.",
        );
        ui.add_space(4.0);
        primer::caption(
            ui,
            "CLI: glaze queue run|drain <file> [--workers N] [--stale-timeout-ms MS]  ·  glaze queue worker --coordinator ADDR  ·  MCP: glaze_queue_run, glaze_queue_drain, glaze_queue_status",
        );
        match act {
            Some(Act::Load) => {
                let path = self.queue.queue_file.clone();
                if !self.queue.running {
                    self.queue = load_queue_panel_state(path);
                    self.status = format!("Queue: {}", self.queue.message);
                }
            }
            Some(Act::Start) => self.start_queue_run(ui.ctx()),
            Some(Act::Drain) => self.start_queue_run_mode(ui.ctx(), true),
            Some(Act::Stop) => self.stop_queue_run(),
            Some(Act::BrowseLog) => {
                let start = self.queue_resolved_log_dir();
                if let Some(dir) = rfd::FileDialog::new()
                    .set_title("Choose Queue log folder")
                    .set_directory(&start)
                    .pick_folder()
                {
                    self.queue.log_dir = dir.display().to_string();
                }
            }
            Some(Act::DefaultLog) => self.queue.log_dir.clear(),
            None => {}
        }
    }

    // ---- UI: status bar --------------------------------------------------------
    fn export_demo_presets() -> Vec<glaze_core::NamedExportPreset> {
        use glaze_core::NamedExportPreset;
        vec![
            NamedExportPreset {
                name: "Unity 2K PNG".to_string(),
                target: "unity".to_string(),
                format: "png8".to_string(),
                bit_depth: 8,
                size: 2048,
                maps: MAP_KEYS.iter().map(|s| s.to_string()).collect(),
                normal_convention: "opengl".to_string(),
            },
            NamedExportPreset {
                name: "Unreal 4K 16-bit".to_string(),
                target: "unreal".to_string(),
                format: "png16".to_string(),
                bit_depth: 16,
                size: 4096,
                maps: vec![
                    "basecolor".to_string(),
                    "normal".to_string(),
                    "roughness".to_string(),
                    "ao".to_string(),
                    "orm".to_string(),
                ],
                normal_convention: "directx".to_string(),
            },
        ]
    }

    /// Seed the export dialog for screenshot and smoke automation states (v3.5.0).
    fn apply_export_automation(&mut self, state: &str) {
        use glaze_core::NamedExportPreset;
        let normalized = state.to_ascii_lowercase();
        let mut demo = Self::export_demo_presets();
        let saved_extra = NamedExportPreset {
            name: "Studio 2K PNG".to_string(),
            target: "generic".to_string(),
            format: "png8".to_string(),
            bit_depth: 8,
            size: 2048,
            maps: vec![
                "basecolor".to_string(),
                "normal".to_string(),
                "roughness".to_string(),
            ],
            normal_convention: "opengl".to_string(),
        };
        let mut message: Option<(bool, String)> = None;
        let selected: Option<String>;
        let mut show_name = false;
        let mut name_input = String::new();
        let mut name_error: Option<String> = None;
        let mut apply_name: Option<String> = None;
        match normalized.as_str() {
            "presets" | "preset-list" => {
                selected = Some(demo[0].name.clone());
                apply_name = selected.clone();
            }
            "preset-apply" => {
                selected = Some(demo[1].name.clone());
                apply_name = selected.clone();
            }
            "preset-save" => {
                selected = Some(demo[0].name.clone());
                show_name = true;
                name_input = "Studio 2K PNG".to_string();
            }
            "preset-error" => {
                selected = Some(demo[0].name.clone());
                show_name = true;
                name_input = "Unity 2K PNG".to_string();
                name_error = Some(
                    "An export preset named \"Unity 2K PNG\" already exists. Choose a different name.".to_string(),
                );
            }
            "preset-saved" => {
                demo.push(saved_extra.clone());
                selected = Some(saved_extra.name.clone());
                apply_name = selected.clone();
                message = Some((
                    true,
                    format!("Saved export preset \"{}\" in the project.", saved_extra.name),
                ));
            }
            "preset-deleted" => {
                let removed = demo.remove(0);
                selected = Some(demo[0].name.clone());
                apply_name = selected.clone();
                message = Some((
                    true,
                    format!("Removed export preset \"{}\" from the project.", removed.name),
                ));
            }
            _ => {
                selected = Some(demo[0].name.clone());
                apply_name = selected.clone();
            }
        }
        let stored = demo.clone();
        let _ = self.editor.mutate_project(|project| {
            project.export_presets = stored.clone();
            project.validate_strict()?;
            Ok(())
        });
        if let Some(name) = apply_name {
            if let Some(preset) = demo.iter().find(|p| p.name == name) {
                crate::export::apply_preset_to_settings(&mut self.export_dialog.settings, preset);
                if normalized == "preset-apply" {
                    message = Some((
                        true,
                        format!(
                            "Applied export preset \"{}\" · target {} · format {} ({} bit) · {} px · normal {}",
                            name,
                            preset.target,
                            preset.format,
                            preset.bit_depth,
                            preset.size,
                            preset.normal_convention
                        ),
                    ));
                }
            }
        }
        self.export_dialog.preset_selected = selected;
        self.export_dialog.preset_show_name = show_name;
        self.export_dialog.preset_name_input = name_input;
        self.export_dialog.preset_name_error = name_error;
        self.export_dialog.preset_message = message;
        self.export_dialog.preset_pending_delete = None;
        self.export_dialog.preset_pending_save = None;
    }

    fn seam_status_row(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        let Some(report) = self.preview.seam.clone() else {
            ui.label(RichText::new("Seam: waiting for preview").small().color(p.fg_muted));
            return;
        };
        let (fg, label, icon) = if report.passed {
            (
                p.fg_success,
                format!("Seam: pass · mean {:.4}", report.overall.mean_abs_error),
                "check-circle-16",
            )
        } else {
            (
                p.fg_attention,
                format!("Seam: warning · mean {:.4}", report.overall.mean_abs_error),
                "alert-16",
            )
        };
        let button = egui::Button::image_and_text(
            primer::icon_image(ui.ctx(), icon, 14.0, fg),
            RichText::new(label).small().color(fg),
        )
        .frame(false);
        let resp = ui
            .add(button)
            .on_hover_text("Click for per-map edge continuity details (keyboard: Tab to this row and press Enter or Space)");
        if resp.clicked() {
            self.show_seam_popover = !self.show_seam_popover;
        }
    }

    fn seam_popover_ui(&mut self, ui: &mut Ui) {
        if !self.show_seam_popover {
            return;
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.show_seam_popover = false;
        }
        let Some(report) = self.preview.seam.clone() else {
            return;
        };
        let p = primer::pal(ui);
        let screen = ui.ctx().screen_rect();
        let mut close = false;
        egui::Area::new(egui::Id::new("seam-proof-popover"))
            .order(egui::Order::Foreground)
            .fixed_pos(egui::pos2((screen.width() - 464.0).max(12.0), (screen.height() - 348.0).max(12.0)))
            .show(ui.ctx(), |ui| {
                primer::dialog_frame(ui.ctx()).show(ui, |ui| {
                    ui.set_width(436.0);
                    ui.horizontal(|ui| {
                        let (rect, _) = ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                        primer::paint_icon(
                            ui.painter(),
                            rect,
                            if report.passed { "check-circle-16" } else { "alert-16" },
                            if report.passed { p.fg_success } else { p.fg_attention },
                        );
                        ui.label(
                            RichText::new("Seam proof")
                                .font(primer::semibold_font(primer::TEXT_MD))
                                .color(p.fg_default),
                        );
                        primer::badge(
                            ui,
                            if report.passed { "PASS" } else { "FAIL" },
                            if report.passed { p.fg_success } else { p.fg_attention },
                            if report.passed { p.bg_success_muted } else { p.bg_attention_muted },
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if primer::icon_button(ui, "x-16", "Close seam details").clicked() {
                                close = true;
                            }
                        });
                    });
                    primer::caption(
                        ui,
                        format!(
                            "{} · {} px preview · threshold {:.4} · wraps last column/row against first",
                            report.material, report.resolution, report.threshold
                        ),
                    );
                    ui.add_space(4.0);
                    primer::notice(
                        ui,
                        if report.passed { primer::NoticeKind::Success } else { primer::NoticeKind::Warning },
                        &format!(
                            "Overall: mean {:.6}, max {:.6}, {:.2}% over threshold ({} / {} boundary pixels)",
                            report.overall.mean_abs_error,
                            report.overall.max_abs_error,
                            report.overall.percent_over_threshold,
                            report.overall.over_threshold,
                            report.overall.samples
                        ),
                    );
                    ui.add_space(4.0);
                    egui::Grid::new("seam-details-grid")
                        .num_columns(5)
                        .spacing([10.0, 4.0])
                        .show(ui, |ui| {
                            primer::caption(ui, "MAP");
                            primer::caption(ui, "MEAN ABS");
                            primer::caption(ui, "MAX ABS");
                            primer::caption(ui, "% OVER");
                            primer::caption(ui, "RESULT");
                            ui.end_row();
                            for m in &report.maps {
                                ui.label(RichText::new(&m.map).small().color(p.fg_default));
                                ui.label(RichText::new(format!("{:.6}", m.mean_abs_error)).small().monospace().color(p.fg_default));
                                ui.label(RichText::new(format!("{:.6}", m.max_abs_error)).small().monospace().color(p.fg_default));
                                ui.label(RichText::new(format!("{:.2}%", m.percent_over_threshold)).small().monospace().color(p.fg_default));
                                primer::badge(
                                    ui,
                                    if m.passed { "PASS" } else { "FAIL" },
                                    if m.passed { p.fg_success } else { p.fg_attention },
                                    if m.passed { p.bg_success_muted } else { p.bg_attention_muted },
                                );
                                ui.end_row();
                            }
                        });
                    ui.add_space(4.0);
                    primer::caption(
                        ui,
                        "Pass rule: per-map mean absolute edge error must be at or below the threshold. CLI: glaze check seam PROJECT --size N --maps ...; MCP: glaze_check_seam.",
                    );
                });
            });
        if close {
            self.show_seam_popover = false;
        }
    }

    fn status_ui(&mut self, ui: &mut Ui) {
        let p = primer::pal(ui);
        ui.horizontal(|ui| {
            // Reserve fixed room for the seam control and right-hand status cluster,
            // and truncate the long left-hand status message so nothing overlaps.
            let status_w = (ui.available_width() - 720.0).max(140.0);
            ui.allocate_ui_with_layout(
                egui::vec2(status_w, ui.available_height()),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
                    primer::paint_icon(ui.painter(), rect, "info-16", p.fg_muted);
                    ui.add(
                        egui::Label::new(RichText::new(&self.status).small().color(p.fg_muted))
                            .truncate(),
                    );
                },
            );
            ui.separator();
            self.seam_status_row(ui);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    RichText::new(format!(
                        "zoom {:.0}%  ·  pan {:.0}, {:.0}",
                        self.canvas.zoom * 100.0,
                        self.canvas.pan.x,
                        self.canvas.pan.y
                    ))
                    .small()
                    .color(p.fg_muted),
                );
                ui.label(
                    RichText::new(format!(
                        "History: {} undo / {} redo",
                        self.editor.undo_depth(),
                        self.editor.redo_depth()
                    ))
                    .small()
                    .color(p.fg_muted),
                );
                ui.label(
                    RichText::new(format!(
                        "Preview cache: {}/{} nodes cached",
                        self.preview.stats.cached, self.preview.stats.total
                    ))
                    .small()
                    .color(p.fg_muted),
                );
            });
        });
        self.seam_popover_ui(ui);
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
            self.export_dialog.settings.eval_device = self.settings.eval_device;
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
            .unwrap_or_else(|| {
                if self.batch.running {
                    "running".to_string()
                } else {
                    "none".to_string()
                }
            });
        let cache_info = glaze_core::image_cache::image_cache_info().ok();
        let cache_files = cache_info.as_ref().map(|c| c.files).unwrap_or(0);
        let cache_bytes = cache_info.as_ref().map(|c| c.bytes).unwrap_or(0);
        let cache_dir = cache_info
            .as_ref()
            .map(|c| c.dir.clone())
            .unwrap_or_default();
        let queue_resume_plan = glaze_core::queue::default_state_path(&self.queue.queue_file).is_file();
        let inc_info = glaze_core::eval_cache::incremental_cache_info().ok();
        let inc_cache_files = inc_info.as_ref().map(|c| c.files).unwrap_or(0);
        let inc_cache_bytes = inc_info.as_ref().map(|c| c.bytes).unwrap_or(0);
        let inc_cache_dir = inc_info.as_ref().map(|c| c.dir.clone()).unwrap_or_default();
        let cache_last = glaze_core::eval_cache::last_stats();
        let batch_report_jobs = self.batch.report.as_ref().map(|r| r.jobs.len()).unwrap_or(0);
        let queue_summary_jobs = self.queue.summary.as_ref().map(|s| s.jobs.len()).unwrap_or(0);
        let design_state = self.design.status.as_str();
        let design_prompt = self.design.prompt.replace('"', "'");
        let design_recipe = self
            .design
            .result
            .as_ref()
            .map(|r| r.parsed.recipe_id.clone())
            .unwrap_or_else(|| "-".to_string());
        let design_variants = self
            .design
            .result
            .as_ref()
            .map(|r| r.variants.len())
            .unwrap_or(0);
        let design_matched = self
            .design
            .result
            .as_ref()
            .map(|r| r.parsed.matched)
            .unwrap_or(false);
        let design_thumbnails = self
            .design
            .thumbnails
            .iter()
            .filter(|t| t.is_some())
            .count();
        let design_inserted = self.design.inserted_note.is_some();
        let design_tab = self.design.tab.as_str();
        let design_compare = self
            .design
            .compare_thumbs
            .iter()
            .filter(|t| t.is_some())
            .count();
        let design_compare_running = self.design.compare_running;
        let design_compare_error = self.design.compare_error.is_some();
        let q_count = |state: DesignQueueState| {
            self.design
                .queue_rows
                .iter()
                .filter(|r| r.state == state)
                .count()
        };
        let design_queue_total = self.design.queue_rows.len();
        let design_queue_queued = q_count(DesignQueueState::Queued);
        let design_queue_working = q_count(DesignQueueState::Working);
        let design_queue_done = q_count(DesignQueueState::Done);
        let design_queue_fallback = q_count(DesignQueueState::Fallback);
        let design_queue_failed = q_count(DesignQueueState::Failed);
        let design_recipes = self.design.recipe_rows.len();
        let design_recipes_custom = self
            .design
            .recipe_rows
            .iter()
            .filter(|r| r.user_supplied)
            .count();
        let design_saved = self.design.saved_once;
        let design_stars = self.design.stars;
        let design_blend_rows = if self.editor.project().base_material_node().is_some() {
            1 + self.editor.project().layers.len()
        } else {
            0
        };
        let design_blend_undo = self.editor.undo_depth();
        let design_recipe_saved = self.design.save_recipe_note.is_some();
        let seam_report = self.preview.seam.as_ref();
        let seam_pass = seam_report.map(|r| r.passed).unwrap_or(false);
        let seam_mean = seam_report.map(|r| r.overall.mean_abs_error).unwrap_or(0.0);
        let seam_max = seam_report.map(|r| r.overall.max_abs_error).unwrap_or(0.0);
        let seam_threshold = seam_report.map(|r| r.threshold).unwrap_or(0.0);
        let seam_maps_pass = seam_report.map(|r| r.maps.iter().filter(|m| m.passed).count()).unwrap_or(0);
        let seam_maps_total = seam_report.map(|r| r.maps.len()).unwrap_or(0);
        let seam_popover = self.show_seam_popover;
        let variation_state = self.design.variation_state.as_str();
        let variation_count = self.design.variation_count;
        let variation_seed = self.design.variation_seed_text.replace('"', "'");
        let variation_thumbs = self.design.variation_thumbs.iter().filter(|t| t.is_some()).count();
        let variation_saved = self.design.variation_saved;
        let variation_error = self.design.variation_error.is_some();
        let variation_save_error = self.design.variation_save_error.is_some();
        let variation_save_note = self.design.variation_save_note.is_some();
        let variation_report_count = self.design.variation_report.as_ref().map(|r| r.entries.len()).unwrap_or(0);
        let variation_hash = self
            .design
            .variation_report
            .as_ref()
            .and_then(|r| r.entries.first())
            .map(|e| e.sha256.clone())
            .unwrap_or_else(|| "-".to_string());
        let export_presets = self.editor.project().export_presets.len();
        let export_preset_selected = self
            .export_dialog
            .preset_selected
            .clone()
            .unwrap_or_else(|| "-".to_string());
        let export_preset_message = self.export_dialog.preset_message.is_some();
        let export_preset_error = self.export_dialog.preset_name_error.is_some();
        let line = format!(
            "glaze-app smoke: view={} theme={} settings_theme={} frames={} avg_update_ms={:.2} project=\"{}\" nodes={} connections={} layers={} groups={} plugins={} plugin_issues={} packs={} plugin_pack_skips={} selected={} selected_layer={} edited={} dirty={} undo_depth={} redo_depth={} valid={} errors={} preview={} canvas_preview={} preview_override={} levels_bins={} levels_pixels={} levels_error={} screenshot={} library_entries={} library_loading={} batch_jobs={} batch_status={} batch_progress={}/{} batch_resume={} batch_write_logs={} batch_log_dir=\"{}\" queue_resume={} queue_resume_plan={} queue_log_dir=\"{}\" spill_dir=\"{}\" spill_last_written={} spill_last_peak={} queue_logs_written={} cache_files={} cache_bytes={} cache_dir=\"{}\" threads_used={} settings_threads={} inc_cache_files={} inc_cache_bytes={} inc_cache_dir=\"{}\" cache_last_hits={} cache_last_misses={} batch_report_jobs={} queue_summary_jobs={} design_state={} design_prompt=\"{}\" design_recipe={} design_variants={} design_matched={} design_thumbnails={} design_inserted={} design_tab={} design_compare={} design_compare_running={} design_compare_error={} design_queue_total={} design_queue_queued={} design_queue_working={} design_queue_done={} design_queue_fallback={} design_queue_failed={} design_recipes={} design_recipes_custom={} design_saved={} design_stars={} design_blend_rows={} design_blend_undo={} design_recipe_saved={} seam_pass={} seam_mean={:.6} seam_max={:.6} seam_threshold={:.4} seam_maps_pass={} seam_maps_total={} seam_popover={} variation_state={} variation_count={} variation_seed={} variation_thumbs={} variation_saved={} variation_error={} variation_save_error={} variation_save_note={} variation_report_count={} variation_hash={} export_presets={} export_preset_selected=\"{}\" export_preset_message={} export_preset_error={}",
            self.options.view.as_str(),
            self.active_theme.as_str(),
            self.settings.theme.as_str(),
            self.frame,
            if self.update_count == 0 { 0.0 } else { self.update_ms_total / self.update_count as f64 },
            project.name,
            project.nodes.len(),
            project.connections.len(),
            project.layers.len(),
            project.groups.len(),
            self.plugins.plugins.len(),
            self.plugins.issues.len(),
            self.plugin_packs.len(),
            self.plugin_packs_skipped.len(),
            self.editor.selected().unwrap_or("-"),
            self.editor.selected_layer().unwrap_or("-"),
            if self.smoke_edited.is_empty() { "-" } else { &self.smoke_edited },
            self.editor.is_dirty(),
            self.editor.undo_depth(),
            self.editor.redo_depth(),
            self.editor.validate().is_empty(),
            self.problems().len(),
            preview_state,
            self.canvas_preview_mode.label(),
            self.canvas_preview_state.as_deref().unwrap_or("-"),
            self.levels.histogram.as_ref().map(|h| h.bins).unwrap_or(0),
            self.levels.histogram.as_ref().map(|h| h.pixels).unwrap_or(0),
            self.levels.error.is_some(),
            self.report.lock().unwrap().screenshot_saved.as_ref().map(|p| p.display().to_string()).unwrap_or_else(|| "-".to_string()),
            self.library.entries.len(),
            self.library.loading,
            self.batch.jobs.len(),
            batch_status,
            self.batch.progress_done,
            self.batch.progress_total.max(self.batch.jobs.len()),
            self.batch.resume,
            self.batch.write_logs,
            self.batch_resolved_log_dir().display(),
            self.queue.resume,
            queue_resume_plan,
            self.queue_resolved_log_dir().display(),
            glaze_core::stream_maps::spill_root().display(),
            glaze_core::stream_maps::last_spill_stats().0,
            glaze_core::stream_maps::last_spill_stats().1,
            self.queue
                .summary
                .as_ref()
                .map(|s| s.jobs.iter().filter(|j| j.log.is_some()).count())
                .unwrap_or(0),
            cache_files,
            cache_bytes,
            cache_dir,
            glaze_core::eval::default_eval_threads(),
            self.settings.threads,
            inc_cache_files,
            inc_cache_bytes,
            inc_cache_dir,
            cache_last.hits,
            cache_last.misses,
            batch_report_jobs,
            queue_summary_jobs,
            design_state,
            design_prompt,
            design_recipe,
            design_variants,
            design_matched,
            design_thumbnails,
            design_inserted,
            design_tab,
            design_compare,
            design_compare_running,
            design_compare_error,
            design_queue_total,
            design_queue_queued,
            design_queue_working,
            design_queue_done,
            design_queue_fallback,
            design_queue_failed,
            design_recipes,
            design_recipes_custom,
            design_saved,
            design_stars,
            design_blend_rows,
            design_blend_undo,
            design_recipe_saved,
            seam_pass,
            seam_mean,
            seam_max,
            seam_threshold,
            seam_maps_pass,
            seam_maps_total,
            seam_popover,
            variation_state,
            variation_count,
            variation_seed,
            variation_thumbs,
            variation_saved,
            variation_error,
            variation_save_error,
            variation_save_note,
            variation_report_count,
            variation_hash,
            export_presets,
            export_preset_selected,
            export_preset_message,
            export_preset_error,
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
        let previews_waiting = self.options.screenshot.is_some()
            && self.canvas_preview_state.is_none()
            && self.canvas_preview_mode != CanvasPreviewMode::Off
            && (self.canvas_previews.applied == 0 || self.canvas_previews.is_busy());
        if previews_waiting {
            ctx.request_repaint_after(std::time::Duration::from_millis(25));
            return;
        }
        if self.profiler.state == ProfilerUiState::Working && self.profiler.rx.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            return;
        }
        if self.options.view == AppView::Design && !self.design.hold_loading {
            let loading = self.design.status == DesignUiStatus::Loading;
            let compare_pending = self.design.tab == DesignTab::Compare
                && self.design.status == DesignUiStatus::Done
                && self.design.compare_error.is_none()
                && (self.design.compare_running
                    || self.design.compare_for != self.design.generation
                    || self.design.compare_thumbs.iter().all(|t| t.is_none()));
            let saving = self.design.saved_once
                && self.library.loading
                && !self.library.worker_done;
            let saving_recipe = self.design.auto_save_recipe
                && self.design.status == DesignUiStatus::Done
                && !self.design.save_recipe_done;
            let variation_working = self.design.tab == DesignTab::Recipes
                && self.design.variation_state == DesignVariationState::Working
                && self.design.variation_rx.is_some();
            let saving_variation = self.design.tab == DesignTab::Recipes
                && self.design.variation_auto_save
                && self.design.variation_state == DesignVariationState::Done
                && !self.design.variation_saved;
            if loading
                || compare_pending
                || self.design.queue_running
                || saving
                || saving_recipe
                || variation_working
                || saving_variation
            {
                if saving_recipe && self.design.status == DesignUiStatus::Done {
                    self.design.auto_save_recipe = false;
                    self.save_recipe_from_panel();
                }
                if saving_variation {
                    self.design.variation_auto_save = false;
                    self.save_recipe_variation();
                }
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                return;
            }
        }
        self.frame += 1;
        let mut max_frames = if self.options.frames == 0 {
            60
        } else {
            self.options.frames
        };
        if self.options.screenshot.is_some()
            && matches!(self.options.view, AppView::Render | AppView::Ladder)
        {
            // The live views wait for the background refine worker to report
            // progress and then for the first preview frame. A cold 4096
            // render can take several seconds before the first wave reports,
            // so a fixed short frame budget closes the window too early.
            max_frames = max_frames.max(3600);
        }

        if let Some(path) = self.options.screenshot.clone() {
            let p3d_ready = !matches!(
                self.options.view,
                AppView::Preview3d | AppView::Timeline | AppView::Volume
            ) || (self.preview3d.texture.is_some()
                && self.preview3d.applied_key.as_ref() == Some(&self.preview3d_key()));
            let live_ready = !matches!(self.options.view, AppView::Render | AppView::Ladder)
                || (self.preview.refine_running && self.preview.refine_progress.is_some());
            if !self.screenshot_requested
                && self.frame >= 8
                && self.preview.key.is_some()
                && live_ready
                && p3d_ready
            {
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
        let bg = self.active_theme.palette().bg_default;
        [
            bg.r() as f32 / 255.0,
            bg.g() as f32 / 255.0,
            bg.b() as f32 / 255.0,
            1.0,
        ]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.update_ui(ctx);
    }
}

impl GlazeApp {
    fn update_ui(&mut self, ctx: &egui::Context) {
        let update_started = std::time::Instant::now();
        // Follow the system appearance by default; an explicit Light/Dark choice wins.
        let desired_theme = self.settings.theme.resolve(primer::system_is_dark(ctx));
        if desired_theme != self.active_theme {
            self.active_theme = desired_theme;
            primer::apply(ctx, desired_theme);
        }
        self.poll_workers(ctx);
        self.poll_profiler(ctx);
        self.check_library_watch(ctx);
        if self.show_library_panel
            && !self.library.loading
            && !self.library.worker_started
            && !self.library.worker_done
        {
            self.start_library_worker(ctx);
        }
        self.handle_shortcuts(ctx);
        self.autosave_tick();
        self.refresh_preview(ctx);
        self.poll_live(ctx);
        let previews_project = self.editor.project().clone();
        self.canvas_previews.update(ctx, &previews_project);
        self.poll_preview3d(ctx);
        if self.show_reuse_panel && !self.reuse.refreshed {
            self.refresh_reuse_presets();
        }
        if self.show_design_panel {
            self.poll_design_worker(ctx);
        }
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

        let p = self.active_theme.palette();
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::none()
                    .fill(p.bg_default)
                    .inner_margin(egui::Margin::symmetric(12.0, 8.0)),
            )
            .show(ctx, |ui| {
                self.toolbar_ui(ui);
            });

        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::none()
                    .fill(p.bg_muted)
                    .inner_margin(egui::Margin::symmetric(12.0, 4.0)),
            )
            .show(ctx, |ui| {
                self.status_ui(ui);
            });

        let problems = self.problems();
        let mut locate_request: Option<usize> = None;
        if !problems.is_empty() {
            egui::TopBottomPanel::bottom("errors")
                .resizable(false)
                .default_height(132.0)
                .min_height(70.0)
                .frame(
                    egui::Frame::none()
                        .fill(p.bg_default)
                        .inner_margin(egui::Margin::symmetric(12.0, 8.0)),
                )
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
            .exact_width(256.0)
            .frame(
                egui::Frame::none()
                    .fill(p.bg_default)
                    .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
            )
            .show(ctx, |ui| {
                if self.show_volume_panel {
                    self.volume_panel_ui(ui);
                } else {
                    self.layers_ui(ui);
                    ui.add_space(8.0);
                    primer::thin_rule(ui);
                    ui.add_space(8.0);
                    self.palette_ui(ui);
                }
            });

        let hide_right_panel = (matches!(
            self.options.view,
            AppView::Filters | AppView::MeshAo | AppView::Bake
        ) && (self.show_filters_center || self.show_meshao_center || self.show_bake_center))
            || self.show_bake_center
            || self.v250_center.is_some();
        if !hide_right_panel {
            egui::SidePanel::right("inspector-panel")
                .resizable(false)
                .exact_width(336.0)
                .frame(
                    egui::Frame::none()
                        .fill(p.bg_default)
                        .inner_margin(egui::Margin::symmetric(12.0, 10.0)),
                )
                .show(ctx, |ui| {
                    let selected_type = self
                        .editor
                        .selected()
                        .and_then(|id| self.editor.project().node(id))
                        .map(|node| node.node_type.clone());
                    let shape_curve_selected = selected_type.as_deref() == Some("shape_curve");
                    let channel_selected = selected_type.as_deref() == Some("channel");
                    let curve_selected = selected_type
                        .as_deref()
                        .map(|ty| {
                            ty == "bezier_curve"
                                || !glaze_core::nodes::node_curve_params(ty).is_empty()
                        })
                        .unwrap_or(false);
                    let levels_selected = selected_type
                        .as_deref()
                        .map(|ty| levels::levels_kind(ty).is_some())
                        .unwrap_or(false);
                    let node_first = shape_curve_selected
                        || channel_selected
                        || curve_selected
                        || levels_selected
                        || self.show_volume_panel
                        || self.options.view == AppView::Iterate;
                    let skip_channels = self.show_volume_panel
                        || self.options.view == AppView::Iterate
                        || curve_selected
                        || levels_selected;
                    egui::ScrollArea::vertical()
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if !skip_channels {
                                self.channels_panel_ui(ui);
                                ui.add_space(8.0);
                                primer::thin_rule(ui);
                                ui.add_space(8.0);
                            }
                            if node_first {
                                self.inspector_ui(ui);
                                ui.add_space(8.0);
                                primer::thin_rule(ui);
                                ui.add_space(8.0);
                                self.preview_ui(ui);
                            } else {
                                self.preview_ui(ui);
                                ui.add_space(8.0);
                                primer::thin_rule(ui);
                                ui.add_space(8.0);
                                self.inspector_ui(ui);
                            }
                        });
                });
        }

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
            .frame(egui::Frame::none().fill(p.canvas_bg))
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(p.bg_default)
                    .inner_margin(egui::Margin::symmetric(12.0, 6.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if primer::tab(
                                ui,
                                !self.show_3d_center
                                    && !self.show_curves_center
                                    && !self.show_script_center
                                    && !self.show_filters_center
                                    && !self.show_meshao_center
                                    && !self.show_bake_center
                                    && self.v250_center.is_none(),
                                "Graph",
                                "workflow-16",
                            )
                            .clicked()
                            {
                                self.show_3d_center = false;
                                self.show_timeline = false;
                                self.show_curves_center = false;
                                self.show_script_center = false;
                                self.show_volume_panel = false;
                                self.show_filters_center = false;
                                self.show_meshao_center = false;
                                self.show_bake_center = false;
                                self.v250_center = None;
                            }
                            if primer::tab(
                                ui,
                                self.show_3d_center && !self.show_timeline,
                                "3D preview",
                                "apps-16",
                            )
                            .clicked()
                            {
                                self.show_3d_center = true;
                                self.show_timeline = false;
                                self.show_curves_center = false;
                                self.show_script_center = false;
                                self.show_volume_panel = false;
                                self.show_filters_center = false;
                                self.show_meshao_center = false;
                                self.show_bake_center = false;
                                self.v250_center = None;
                            }
                            if primer::tab(ui, self.show_script_center, "Script", "pencil-16")
                                .clicked()
                            {
                                self.show_3d_center = false;
                                self.show_timeline = false;
                                self.show_curves_center = false;
                                self.show_script_center = true;
                                self.show_volume_panel = false;
                                self.show_filters_center = false;
                                self.show_meshao_center = false;
                                self.show_bake_center = false;
                                self.v250_center = None;
                            }
                            if primer::tab(ui, self.show_timeline, "Timeline", "play-16").clicked()
                            {
                                self.show_3d_center = true;
                                self.show_timeline = true;
                                self.show_curves_center = false;
                                self.show_script_center = false;
                                self.show_volume_panel = false;
                                self.show_filters_center = false;
                                self.show_meshao_center = false;
                                self.show_bake_center = false;
                                self.v250_center = None;
                                let has_anim = self.editor.project().animation.is_some();
                                if !has_anim {
                                    self.seed_demo_animation();
                                }
                                self.preview3d.playing = false;
                            }
                            if primer::tab(ui, self.show_curves_center, "Curves", "pencil-16")
                                .clicked()
                            {
                                self.show_3d_center = false;
                                self.show_timeline = false;
                                self.show_curves_center = true;
                                self.show_script_center = false;
                                self.show_volume_panel = false;
                                self.show_filters_center = false;
                                self.show_meshao_center = false;
                                self.show_bake_center = false;
                                self.v250_center = None;
                            }
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let mut next_mode = self.canvas_preview_mode;
                                    egui::ComboBox::from_id_salt("canvas-preview-size")
                                        .selected_text(format!(
                                            "Previews: {}",
                                            next_mode.label()
                                        ))
                                        .width(112.0)
                                        .show_ui(ui, |ui| {
                                            for mode in [
                                                CanvasPreviewMode::Px(64),
                                                CanvasPreviewMode::Px(96),
                                                CanvasPreviewMode::Px(128),
                                                CanvasPreviewMode::Off,
                                            ] {
                                                ui.selectable_value(
                                                    &mut next_mode,
                                                    mode,
                                                    mode.label(),
                                                );
                                            }
                                        });
                                    if next_mode != self.canvas_preview_mode {
                                        self.canvas_preview_mode = next_mode;
                                        self.canvas_preview_state = None;
                                        self.canvas_previews.set_mode(next_mode, ui.ctx());
                                        self.canvas.request_fit();
                                    }
                                    if self.show_timeline {
                                        primer::caption(ui, "Keyframes - 3D preview plays live");
                                    } else if self.show_curves_center {
                                        primer::caption(ui, "Drag curve points - live preview");
                                    } else if self.show_script_center {
                                        primer::caption(ui, "Scripting - live preview");
                                    } else if self.show_filters_center {
                                        primer::caption(ui, "Designer filters - live preview");
                                    } else if self.show_meshao_center {
                                        primer::caption(ui, "Imported mesh - baked AO");
                                    } else if self.show_bake_center {
                                        primer::caption(ui, "Texture bake - PNG + tiled EXR");
                                    } else if self.v250_center == Some(V250Panel::Image) {
                                        primer::caption(ui, "Image input - PNG, TIFF and EXR");
                                    } else if self.v250_center == Some(V250Panel::ChannelPack) {
                                        primer::caption(ui, "Channel pack - custom RGBA map");
                                    } else if self.v250_center == Some(V250Panel::MeshBake) {
                                        primer::caption(ui, "Bake to mesh UVs - coverage report");
                                    } else if self.show_3d_center {
                                        primer::caption(ui, "Displaced mesh - drag light");
                                    } else {
                                        primer::caption(ui, "Node graph");
                                    }
                                },
                            );
                        });
                    });
                if self.show_filters_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            self.filters_center_ui(ui);
                        });
                    return;
                }
                if self.show_meshao_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            self.meshao_center_ui(ui);
                        });
                    return;
                }
                if self.show_bake_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            self.bake_center_ui(ui, ctx);
                        });
                    return;
                }
                if let Some(which) = self.v250_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| match which {
                            V250Panel::Image => self.image_center_ui(ui, ctx),
                            V250Panel::ChannelPack => self.pack_center_ui(ui, ctx),
                            V250Panel::MeshBake => self.meshbake_center_ui(ui, ctx),
                        });
                    return;
                }
                if self.show_script_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(12.0))
                        .show(ui, |ui| {
                            self.script_center_ui(ui);
                        });
                    return;
                }
                if self.show_timeline {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(10.0))
                        .show(ui, |ui| {
                            self.timeline_center_ui(ui, ctx);
                        });
                    return;
                }
                if self.show_curves_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(10.0))
                        .show(ui, |ui| {
                            self.curves_center_ui(ui, ctx);
                        });
                    return;
                }
                if self.show_3d_center {
                    egui::Frame::none()
                        .fill(p.canvas_bg)
                        .inner_margin(egui::Margin::same(14.0))
                        .show(ui, |ui| {
                            self.preview3d_center_ui(ui);
                        });
                    return;
                }
                if !group_stack.is_empty() {
                    let mut back = false;
                    let mut close = false;
                    ui.horizontal(|ui| {
                        if primer::button_with_icon(ui, "Back", "chevron-left-16")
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
                            .font(primer::semibold_font(primer::TEXT_SM))
                            .color(p.fg_attention),
                        );
                        if primer::icon_button(ui, "x-16", "Close group view").clicked() {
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
                let response = canvas::show(
                    ui,
                    &mut self.editor,
                    &mut self.canvas,
                    &problems,
                    Some(&self.canvas_previews),
                    self.canvas_preview_mode.px() as f32,
                );
                // Keyboard shortcuts that only make sense over the canvas are handled above.
                let _ = response;
            });

        if self.show_groups_panel {
            egui::Window::new("Groups")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(648.0, 112.0))
                .default_size(egui::vec2(392.0, 540.0))
                .min_width(320.0)
                .max_height(680.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.groups_panel_ui(ui);
                });
        }
        if self.show_packs_panel {
            egui::Window::new("Packs")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(548.0, 112.0))
                .default_size(egui::vec2(560.0, 560.0))
                .min_width(460.0)
                .max_height(690.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.packs_panel_ui(ui);
                });
        }
        if self.show_design_panel {
            egui::Window::new("Design")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(280.0, 34.0))
                .default_size(egui::vec2(880.0, 760.0))
                .min_width(720.0)
                .max_width(900.0)
                .max_height(760.0)
                .vscroll(true)
                .resizable(false)
                .show(ctx, |ui| {
                    self.design_panel_ui(ui, ctx);
                });
        }
        if self.show_reuse_panel {
            egui::Window::new("Presets")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(520.0, 112.0))
                .default_size(egui::vec2(620.0, 600.0))
                .min_width(480.0)
                .max_height(720.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.reuse_panel_ui(ui, ctx);
                });
        }
        if self.show_plugins_panel {
            egui::Window::new("Plugins")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(648.0, 112.0))
                .default_size(egui::vec2(392.0, 500.0))
                .min_width(320.0)
                .max_height(680.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.plugins_panel_ui(ui);
                });
        }
        if self.show_library_panel {
            egui::Window::new("Library")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(500.0, 112.0))
                .default_size(egui::vec2(660.0, 620.0))
                .min_width(520.0)
                .max_height(700.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.library_panel_ui(ui, ctx);
                });
        }
        if self.show_batch_panel {
            egui::Window::new("Batch farm")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(500.0, 112.0))
                .default_size(egui::vec2(680.0, 600.0))
                .min_width(520.0)
                .max_height(700.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.batch_panel_ui(ui);
                });
        }
        if self.show_queue_panel {
            egui::Window::new("Render queue")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(470.0, 104.0))
                .default_size(egui::vec2(720.0, 742.0))
                .min_width(560.0)
                .max_height(790.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.queue_panel_ui(ui);
                });
        }
        if self.show_history_panel {
            egui::Window::new("History")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(470.0, 140.0))
                .default_size(egui::vec2(440.0, 500.0))
                .min_width(380.0)
                .max_height(680.0)
                .vscroll(true)
                .resizable(true)
                .show(ctx, |ui| {
                    self.history_panel_ui(ui);
                });
        }
        if self.show_settings {
            egui::Window::new("Settings")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(470.0, 140.0))
                .default_size(egui::vec2(420.0, 280.0))
                .min_width(360.0)
                .max_height(760.0)
                .vscroll(true)
                .resizable(false)
                .collapsible(false)
                .show(ctx, |ui| {
                    self.settings_ui(ui, ctx);
                });
        }
        if self.show_profiler_panel {
            egui::Window::new("Node profiler")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(200.0, 104.0))
                .default_size(egui::vec2(900.0, 650.0))
                .min_width(760.0)
                .max_width(1040.0)
                .max_height(670.0)
                .vscroll(false)
                .resizable(true)
                .collapsible(false)
                .show(ctx, |ui| {
                    self.profiler_panel_ui(ui);
                });
        }
        if self.show_cache_panel {
            egui::Window::new("Cache inspector")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(360.0, 120.0))
                .default_size(egui::vec2(720.0, 340.0))
                .min_width(640.0)
                .max_height(760.0)
                .vscroll(true)
                .resizable(false)
                .show(ctx, |ui| {
                    self.cache_panel_ui(ui);
                });
        }
        if self.show_live_window
            || matches!(self.options.view, AppView::Render | AppView::Ladder)
        {
            egui::Window::new("Live evaluation")
                .title_bar(false)
                .frame(primer::dialog_frame(ctx))
                .default_pos(egui::pos2(620.0, 144.0))
                .default_size(egui::vec2(520.0, 220.0))
                .resizable(false)
                .collapsible(false)
                .show(ctx, |ui| {
                    self.live_panel_ui(ui, ctx);
                });
        }

        if self.export_dialog.ui(ctx, self.editor.project()) {
            self.export_dialog.show = true;
            self.status = "Export finished: see the export dialog for the file list".to_string();
        }
        if let Some(preset) = self.export_dialog.take_pending_save() {
            let name = preset.name.clone();
            match self.editor.mutate_project(|project| {
                glaze_core::export_preset::save_export_preset(project, preset.clone())?;
                Ok(())
            }) {
                Ok(()) => {
                    self.export_dialog.note_preset_saved(&name);
                    self.status = format!("Saved export preset \"{name}\" in the project");
                }
                Err(e) => {
                    self.export_dialog.note_preset_error(&e.one_line());
                    self.status = format!("Save export preset failed: {}", e.one_line());
                }
            }
        }
        if let Some(name) = self.export_dialog.take_pending_delete() {
            match self.editor.mutate_project(|project| {
                glaze_core::export_preset::remove_export_preset(project, &name)?;
                Ok(())
            }) {
                Ok(()) => {
                    self.export_dialog.note_preset_deleted(&name);
                    self.status = format!("Removed export preset \"{name}\" from the project");
                }
                Err(e) => {
                    self.export_dialog.note_preset_error(&e.one_line());
                    self.status = format!("Remove export preset failed: {}", e.one_line());
                }
            }
        }
        if self.show_export {
            self.export_dialog.show = true;
            self.show_export = false;
        }
        self.graph_dialog_ui(ctx);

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
/// Headless ladder measurement used by `scripts/bench_v310.py`: it applies the
/// same one-node edit as the v3.0.0 benchmark, then submits a 128 px preview and a
/// refine at the project resolution to the real live workers and reports wall
/// times plus cache hits and misses.
/// Headless benchmark for v3.2.0: measures prompt-to-inserted-graph time in the
/// real Editor model (recipe parse + graph generation + strict validation +
/// one undoable insertion). CPU only; prints one JSON line.
pub fn run_headless_design_bench(options: AppOptions) -> i32 {
    let prompt = options
        .design_prompt
        .clone()
        .unwrap_or_else(|| "rusty iron plate".to_string());
    let seed = 1u64;
    let variants = 3usize;
    let iterations = 9usize;
    let mut times_ms: Vec<f64> = Vec::new();
    let mut node_count = 0usize;
    let mut connection_count = 0usize;
    for iter in 0..iterations {
        let started = std::time::Instant::now();
        let result = match glaze_core::design::design(&prompt, seed, variants) {
            Ok(r) => r,
            Err(e) => {
                eprintln!("design bench failed: {}", e.one_line());
                return 1;
            }
        };
        let variant = result.variants[0].clone();
        node_count = variant.project.nodes.len();
        connection_count = variant.project.connections.len();
        let mut editor = Editor::new(starter_project("Design Bench", 512));
        let mut inserted = variant.project.clone();
        inserted.base_dir = None;
        if let Err(e) = editor.mutate_project(|p| {
            *p = inserted.clone();
            Ok(())
        }) {
            eprintln!("design bench insert failed: {}", e.one_line());
            return 1;
        }
        if !editor.validate().is_empty() {
            eprintln!("design bench inserted graph is invalid");
            return 1;
        }
        let ms = started.elapsed().as_secs_f64() * 1000.0;
        if iter > 0 {
            times_ms.push(ms);
        }
    }
    let mut sorted = times_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = if sorted.is_empty() {
        0.0
    } else {
        sorted[sorted.len() / 2]
    };
    let mean = if sorted.is_empty() {
        0.0
    } else {
        sorted.iter().sum::<f64>() / sorted.len() as f64
    };
    let min = sorted.first().copied().unwrap_or(0.0);
    let max = sorted.last().copied().unwrap_or(0.0);
    println!(
        "{{\"mode\":\"prompt_to_inserted_graph\",\"prompt\":\"{}\",\"seed\":{},\"variants\":{},\"iterations\":{},\"warmup_discarded\":1,\"median_ms\":{:.3},\"mean_ms\":{:.3},\"min_ms\":{:.3},\"max_ms\":{:.3},\"node_count\":{},\"connection_count\":{},\"valid\":true,\"device\":\"cpu\"}}",
        prompt.replace('"', "\\\""),
        seed,
        variants,
        iterations,
        median,
        mean,
        min,
        max,
        node_count,
        connection_count
    );
    0
}

pub fn run_headless_ladder_bench(options: AppOptions) -> i32 {
    let ctx = egui::Context::default();
    let mut project = glaze_core::presets::load_preset("painted_metal").unwrap();
    // The benchmark measures the 2048 px refine ladder (the preset itself defaults lower).
    project.resolution = 2048;
    let size = project.resolution.clamp(64, 4096) as usize;
    let mut warm_eval_ms = 0.0_f64;
    if std::env::var("GLAZE_BENCH_WARM").map(|v| v == "1").unwrap_or(false) {
        let started = std::time::Instant::now();
        let _ = glaze_render::evaluate_project(&project, Some(size), EvalDevice::Cpu);
        warm_eval_ms = started.elapsed().as_secs_f64() * 1000.0;
    }
    let mut edited_old = None;
    for node in &mut project.nodes {
        if node.id == "base_metal" {
            if let Some(v) = node.params.get_mut("value") {
                if let Some(old) = v.as_f64() {
                    let new = (old - 0.2).clamp(0.0, 1.0);
                    *v = serde_json::json!(new);
                    edited_old = Some((old, new));
                }
            }
        }
    }
    let _ = options;
    let device = EvalDevice::Cpu;
    let (mut preview, prx) = LiveWorker::spawn(LiveStage::Preview, 0, ctx.clone());
    preview.submit(LiveJob {
        id: 0,
        stage: LiveStage::Preview,
        project: project.clone(),
        size: project.resolution.clamp(64, 128) as usize,
        project_key: "painted_metal".to_string(),
        convention: NormalConvention::OpenGl,
        device,
    });
    let (mut refine, rrx) = LiveWorker::spawn(LiveStage::Refine, 0, ctx.clone());
    let t0 = std::time::Instant::now();
    refine.submit(LiveJob {
        id: 0,
        stage: LiveStage::Refine,
        project: project.clone(),
        size,
        project_key: "painted_metal".to_string(),
        convention: NormalConvention::OpenGl,
        device,
    });
    let mut preview_ms = None;
    let mut refine_done: Option<LiveDone> = None;
    let mut refine_ms = None;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(240);
    while std::time::Instant::now() < deadline && (preview_ms.is_none() || refine_ms.is_none()) {
        if preview_ms.is_none() {
            if let Ok(LiveMsg::Done(done)) = prx.recv_timeout(std::time::Duration::from_millis(20)) {
                if done.outcome.is_ok() {
                    preview_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
                } else {
                    eprintln!("preview failed: {:?}", done.outcome);
                    break;
                }
            }
        }
        if refine_ms.is_none() {
            match rrx.try_recv() {
                Ok(LiveMsg::Done(done)) => {
                    refine_ms = Some(t0.elapsed().as_secs_f64() * 1000.0);
                    refine_done = Some(*done);
                }
                Ok(LiveMsg::Progress(_)) => {}
                Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
    }
    let old_new = edited_old.unwrap_or((0.0, 0.0));
    let (preview_ok, refine_ok) = (
        preview_ms.is_some(),
        refine_done.as_ref().map(|d| d.outcome.is_ok()).unwrap_or(false),
    );
    let d = refine_done.as_ref();
    println!(
        "{{\"mode\":\"live_ladder_workers\",\"project\":\"painted_metal\",\"resolution\":{},\"preview_size\":128,\"warm_base_eval_ms\":{:.1},\"edit\":{{\"node\":\"base_metal\",\"old\":{:.4},\"new\":{:.4}}},\"preview_ms\":{:.1},\"preview_ok\":{},\"refine_ms\":{:.1},\"refine_ok\":{},\"cache_hits\":{},\"cache_misses\":{},\"cache_hit_ms\":{:.1},\"cache_store_ms\":{:.1},\"threads_used\":{},\"evaluated\":{},\"total\":{}}}",
        size,
        warm_eval_ms,
        old_new.0,
        old_new.1,
        preview_ms.unwrap_or(0.0),
        preview_ok,
        refine_ms.unwrap_or(0.0),
        refine_ok,
        d.map(|x| x.cache_hits).unwrap_or(0),
        d.map(|x| x.cache_misses).unwrap_or(0),
        d.map(|x| x.cache_hit_ms).unwrap_or(0.0),
        d.map(|x| x.cache_store_ms).unwrap_or(0.0),
        d.map(|x| x.threads_used).unwrap_or(0),
        d.map(|x| x.evaluated).unwrap_or(0),
        d.map(|x| x.total).unwrap_or(0),
    );
    if preview_ok && refine_ok {
        0
    } else {
        1
    }
}

/// Headless egui update loop used by `scripts/bench_v310.py`: it drives the real
/// `GlazeApp::update_ui` code while the background refine worker renders at the
/// selected view resolution, and prints JSON timing for the UI thread frames.
pub fn run_headless_ui_bench(mut options: AppOptions) -> i32 {
    options.view = AppView::Render;
    options.screenshot = None;
    let ctx = egui::Context::default();
    primer::install_fonts(&ctx);
    primer::apply(&ctx, ThemeMode::Dark.resolve(false));
    let report = Arc::new(Mutex::new(RunStatus::default()));
    let mut app = GlazeApp::new_with_ctx(&ctx, options, report);
    let mut raw = egui::RawInput::default();
    raw.screen_rect = Some(egui::Rect::from_min_size(
        egui::pos2(0.0, 0.0),
        egui::vec2(1440.0, 900.0),
    ));
    let started = std::time::Instant::now();
    let mut frame_ms: Vec<f64> = Vec::new();
    let mut saw_render = false;
    let mut timed_out = true;
    while started.elapsed() < std::time::Duration::from_secs(240) {
        let t = std::time::Instant::now();
        let _ = ctx.run(raw.clone(), |ctx| app.update_ui(ctx));
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if app.preview.refine_running {
            saw_render = true;
            frame_ms.push(ms);
        }
        if app.preview.refine_done
            || app.preview.refine_error.is_some()
            || app.preview.refine_cancelled
        {
            timed_out = false;
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    let mut sorted = frame_ms.clone();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let pct = |p: f64| -> f64 {
        if sorted.is_empty() {
            0.0
        } else {
            let idx = ((sorted.len() - 1) as f64 * p).round() as usize;
            sorted[idx.min(sorted.len() - 1)]
        }
    };
    let avg = if frame_ms.is_empty() {
        0.0
    } else {
        frame_ms.iter().sum::<f64>() / frame_ms.len() as f64
    };
    let project = app.editor.project().name.replace('\\', "\\\\").replace('"', "\\\"");
    println!(
        "{{\"mode\":\"headless_egui_update_loop\",\"screen\":\"1440x900\",\"project\":\"{project}\",\"resolution\":{},\"frames_during_render\":{},\"avg_update_ms\":{:.3},\"p50_update_ms\":{:.3},\"p95_update_ms\":{:.3},\"max_update_ms\":{:.3},\"refine_ms\":{:.1},\"cache_hits\":{},\"cache_misses\":{},\"done\":{},\"timed_out\":{},\"saw_render\":{},\"total_s\":{:.2}}}",
        app.preview.refine_res,
        frame_ms.len(),
        avg,
        pct(0.50),
        pct(0.95),
        pct(1.0),
        app.preview.refine_ms,
        app.preview.refine_cache_hits,
        app.preview.refine_cache_misses,
        app.preview.refine_done,
        timed_out,
        saw_render,
        started.elapsed().as_secs_f64()
    );
    if app.preview.refine_done {
        0
    } else {
        1
    }
}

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

/// Parameter that the curve editor edits for a node type: `(param name, is_path)`.
    #[allow(dead_code)]
    fn curve_editor_param(node_type: &str) -> Option<(&'static str, bool)> {
    match node_type {
        "curve_gradient" => Some(("curve", false)),
        "curve" | "curve_remap" => Some(("points", false)),
        "spline" => Some(("points", true)),
        "spline_warp" | "shape_path" => Some(("path", true)),
        _ => None,
    }
}

const CURVE_PRESETS: &[(&str, &str)] = &[
    ("Linear", "0,0;1,1"),
    ("Ease-in", "0,0;0.5,0.2;1,1"),
    ("Ease-out", "0,0;0.5,0.8;1,1"),
    ("S-curve", "0,0;0.25,0.08;0.75,0.92;1,1"),
    ("Spike", "0,0;0.45,0.05;0.5,1;0.55,0.05;1,0"),
];

fn editor_parse_points(text: &str) -> Result<Vec<(f32, f32)>, String> {
    glaze_core::color::parse_curve(text)
        .map(|pts| pts.into_iter().map(|p| (p[0], p[1])).collect())
        .map_err(|e| e.one_line())
}

fn editor_parse_point(text: &str) -> Result<(f32, f32), String> {
    glaze_core::color::parse_point(text)
        .map(|p| (p[0], p[1]))
        .map_err(|e| e.one_line())
}

fn bezier_default_handles(spec: &NodeSpec) -> [[f32; 2]; 4] {
    let mut out = [[0.0_f32, 0.5]; 4];
    for (i, slot) in out.iter_mut().enumerate() {
        let name = format!("p{i}");
        if let Some(text) = spec.params.iter().find(|p| p.name == name).and_then(|p| {
            match p.kind {
                ParamKind::Text { default } => Some(default),
                _ => None,
            }
        }) {
            if let Ok(pt) = editor_parse_point(text) {
                *slot = [pt.0, pt.1];
            }
        }
    }
    out
}

fn snap_curve_value(v: f32) -> f32 {
    (v.clamp(0.0, 1.0) * 10.0).round() / 10.0
}

fn rounded_ordered_x(pts: &[(f32, f32)], idx: usize, nx: f32) -> f32 {
    let mut nx = (nx.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
    let old = pts[idx].0;
    let lo = if idx > 0 { pts[idx - 1].0 + 0.001 } else { 0.0 };
    let hi = if idx + 1 < pts.len() { pts[idx + 1].0 - 0.001 } else { 1.0 };
    if lo <= hi {
        nx = nx.clamp(lo, hi);
    } else {
        nx = old;
    }
    nx
}

fn parse_xy_points(text: &str) -> Vec<(f32, f32)> {
    let mut pts = Vec::new();
    for part in text.split(';') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut it = trimmed.split(',');
        let (Some(xs), Some(ys)) = (it.next(), it.next()) else {
            continue;
        };
        let (Ok(x), Ok(y)) = (xs.trim().parse::<f32>(), ys.trim().parse::<f32>()) else {
            continue;
        };
        if x.is_finite() && y.is_finite() {
            pts.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
        }
    }
    pts
}

fn encode_xy_points(pts: &[(f32, f32)]) -> String {
    pts.iter()
        .map(|(x, y)| format!("{x:.3},{y:.3}"))
        .collect::<Vec<_>>()
        .join(";")
}

/// Sample the periodic Catmull-Rom path used by spline nodes for the path editor.
fn sample_editor_path(pts: &[(f32, f32)]) -> Vec<(f32, f32)> {
    if pts.len() < 2 {
        return pts.to_vec();
    }
    let segs = pts.len() - 1;
    let steps = 16usize;
    let mut out = Vec::with_capacity(segs * steps + 1);
    for i in 0..segs {
        let p0 = if i == 0 { pts[0] } else { pts[i - 1] };
        let p1 = pts[i];
        let p2 = pts[i + 1];
        let p3 = if i + 2 < pts.len() {
            pts[i + 2]
        } else {
            pts[segs]
        };
        for s in 0..steps {
            let t = s as f32 / steps as f32;
            let t2 = t * t;
            let t3 = t2 * t;
            let x = 0.5
                * ((2.0 * p1.0)
                    + (-p0.0 + p2.0) * t
                    + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
                    + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
            let y = 0.5
                * ((2.0 * p1.1)
                    + (-p0.1 + p2.1) * t
                    + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
                    + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
            out.push((x, y));
        }
    }
    out.push(pts[segs]);
    out
}

fn parse_shape_anchors(text: &str) -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    for part in text.split('|') {
        let mut shape = Vec::new();
        for pair in part.split(';') {
            let mut it = pair.trim().split(',');
            let (Some(x), Some(y)) = (
                it.next().and_then(|v| v.trim().parse::<f32>().ok()),
                it.next().and_then(|v| v.trim().parse::<f32>().ok()),
            ) else {
                continue;
            };
            if x.is_finite() && y.is_finite() {
                shape.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            }
        }
        if shape.len() >= 3 {
            out.push(shape);
        }
    }
    out
}

fn encode_shape_anchors(shapes: &[Vec<(f32, f32)>]) -> String {
    shapes
        .iter()
        .map(|shape| {
            shape
                .iter()
                .map(|(x, y)| format!("{x:.3},{y:.3}"))
                .collect::<Vec<_>>()
                .join(";")
        })
        .collect::<Vec<_>>()
        .join("|")
}

fn flatten_shape_anchors(shapes: &[Vec<(f32, f32)>]) -> Vec<Vec<(f32, f32)>> {
    let mut out = Vec::new();
    for anchors in shapes {
        let n = anchors.len();
        if n < 3 {
            continue;
        }
        let mut poly = Vec::new();
        const STEPS: usize = 10;
        for i in 0..n {
            let p0 = anchors[(i + n - 1) % n];
            let p1 = anchors[i];
            let p2 = anchors[(i + 1) % n];
            let p3 = anchors[(i + 2) % n];
            let c1 = (p1.0 + (p2.0 - p0.0) / 6.0, p1.1 + (p2.1 - p0.1) / 6.0);
            let c2 = (p2.0 - (p3.0 - p1.0) / 6.0, p2.1 - (p3.1 - p1.1) / 6.0);
            for s in 0..=STEPS {
                let t = s as f32 / STEPS as f32;
                let mt = 1.0 - t;
                let x = mt * mt * mt * p1.0
                    + 3.0 * mt * mt * t * c1.0
                    + 3.0 * mt * t * t * c2.0
                    + t * t * t * p2.0;
                let y = mt * mt * mt * p1.1
                    + 3.0 * mt * mt * t * c1.1
                    + 3.0 * mt * t * t * c2.1
                    + t * t * t * p2.1;
                poly.push((x.clamp(0.0, 1.0), y.clamp(0.0, 1.0)));
            }
        }
        if let Some(first) = poly.first().copied() {
            poly.push(first);
        }
        out.push(poly);
    }
    out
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
        assert_eq!(AppView::parse("packs"), Some(AppView::Packs));
        assert_eq!(AppView::parse("library"), Some(AppView::Library));
        assert_eq!(AppView::parse("batch"), Some(AppView::Batch));
        assert_eq!(AppView::parse("queue"), Some(AppView::Queue));
        assert_eq!(AppView::parse("render-queue"), Some(AppView::Queue));
        assert_eq!(AppView::parse("bake"), Some(AppView::Bake));
        assert_eq!(AppView::parse("texture-bake"), Some(AppView::Bake));
        assert_eq!(AppView::parse("bakeset"), Some(AppView::Bake));
        assert_eq!(AppView::Bake.as_str(), "bake");
        assert_eq!(AppView::parse("history"), Some(AppView::History));
        assert_eq!(AppView::parse("recent"), Some(AppView::History));
        assert_eq!(AppView::parse("shape"), Some(AppView::Shape));
        assert_eq!(AppView::parse("curves"), Some(AppView::Curves));
        assert_eq!(AppView::parse("presets"), Some(AppView::Presets));
        assert_eq!(AppView::parse("filters"), Some(AppView::Filters));
        assert_eq!(AppView::parse("meshao"), Some(AppView::MeshAo));
        assert_eq!(AppView::parse("mesh-ao"), Some(AppView::MeshAo));
        assert_eq!(AppView::Filters.as_str(), "filters");
        assert_eq!(AppView::MeshAo.as_str(), "meshao");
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
