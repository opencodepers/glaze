//! Live node previews for the canvas (v3.7.0).
//!
//! One background worker evaluates the whole graph at the preview resolution
//! with a persistent [`IncrementalEvaluator`], so an unchanged graph reuses the
//! cached node outputs and changing one parameter only re-evaluates that node
//! and its downstream nodes. Submits are throttled and coalesced; running work
//! is cancelled and stale results are dropped by job id, like the live preview
//! refine path. Every node gets its main output as an image, or a NoOutput /
//! Error state.

use eframe::egui;
use glaze_core::eval::{IncrementalEvaluator, EvalStats};
use glaze_core::graph::{Node, Project};
use glaze_core::groups;
use glaze_core::image::Image;
use glaze_core::plugins::{active_registry, NodeLookup};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Preview sizes offered in the canvas menu.
pub const PREVIEW_SIZES: [u32; 3] = [64, 96, 128];
/// Default canvas preview size in pixels.
pub const DEFAULT_PREVIEW_PX: u32 = 96;
/// Minimum time between preview submits while a parameter is being dragged.
pub const THROTTLE_MS: u64 = 90;
/// Debounce on the preview worker so a burst of edits coalesces.
pub const WORKER_DEBOUNCE_MS: u64 = 70;

/// Canvas preview display choice.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasPreviewMode {
    Off,
    Px(u32),
}

impl Default for CanvasPreviewMode {
    fn default() -> Self {
        CanvasPreviewMode::Px(DEFAULT_PREVIEW_PX)
    }
}

impl CanvasPreviewMode {
    /// Parse `off`, `64`, `96` or `128`.
    pub fn parse(text: &str) -> Option<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Some(CanvasPreviewMode::Off),
            "64" => Some(CanvasPreviewMode::Px(64)),
            "96" => Some(CanvasPreviewMode::Px(96)),
            "128" => Some(CanvasPreviewMode::Px(128)),
            _ => None,
        }
    }

    /// Pixel side for layout, or 0 when off.
    pub fn px(self) -> u32 {
        match self {
            CanvasPreviewMode::Off => 0,
            CanvasPreviewMode::Px(v) => v,
        }
    }

    /// Label for the canvas menu.
    pub fn label(self) -> &'static str {
        match self {
            CanvasPreviewMode::Off => "Off",
            CanvasPreviewMode::Px(64) => "64 px",
            CanvasPreviewMode::Px(128) => "128 px",
            CanvasPreviewMode::Px(_) => "96 px",
        }
    }
}

/// State of one node's preview picture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NodePreviewStatus {
    Loading,
    Ready,
    NoOutput,
    Error(String),
    Disabled,
}

/// Outcome for one node's main output.
#[derive(Debug, Clone)]
pub struct NodePreviewOutput {
    pub node_id: String,
    pub port: Option<String>,
    /// `Ok(Some(image))` ready, `Ok(None)` no output, `Err(message)` error.
    pub outcome: Result<Option<Image>, String>,
}

/// Result batch returned by the preview worker.
#[derive(Debug, Clone)]
pub struct NodePreviewBatch {
    pub size: u32,
    pub outputs: Vec<NodePreviewOutput>,
    pub stats: EvalStats,
    pub elapsed_ms: f64,
}

#[derive(Debug, Clone)]
pub enum NodePreviewMsg {
    Done(Box<NodePreviewDone>),
}

#[derive(Debug, Clone)]
pub struct NodePreviewDone {
    pub id: u64,
    pub size: u32,
    pub cancelled: bool,
    pub outcome: Result<NodePreviewBatch, String>,
    pub elapsed_ms: f64,
    pub stats: EvalStats,
}

struct Job {
    id: u64,
    project: Project,
    size: u32,
}

struct Shared {
    pending: Mutex<Option<Job>>,
    last_submit: Mutex<Instant>,
    running: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    epoch: AtomicU64,
    cv: Condvar,
    shutdown: AtomicBool,
}

/// Handle owned by the editor; one worker thread runs behind it.
pub struct NodePreviewWorker {
    shared: Arc<Shared>,
    ctx: egui::Context,
    next_id: u64,
}

impl NodePreviewWorker {
    /// Start the canvas preview worker. `debounce_ms` coalesces edits; `0` runs
    /// the latest job immediately.
    pub fn spawn(debounce_ms: u64, ctx: egui::Context) -> (Self, Receiver<NodePreviewMsg>) {
        let (tx, rx) = mpsc::channel::<NodePreviewMsg>();
        let shared = Arc::new(Shared {
            pending: Mutex::new(None),
            last_submit: Mutex::new(Instant::now()),
            running: Mutex::new(None),
            epoch: AtomicU64::new(0),
            cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let worker_ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name("glaze-node-previews".to_string())
            .spawn(move || preview_worker_loop(worker_shared, tx, worker_ctx, debounce_ms));
        (
            Self {
                shared,
                ctx,
                next_id: 1,
            },
            rx,
        )
    }

    /// Submit a new job, cancelling the running one and replacing any pending
    /// job so at most one evaluation runs.
    pub fn submit(&mut self, project: Project, size: u32) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        {
            let mut pending = self.shared.pending.lock().unwrap();
            self.shared.epoch.fetch_add(1, Ordering::SeqCst);
            if let Some((_, token)) = self.shared.running.lock().unwrap().take() {
                token.store(true, Ordering::Relaxed);
            }
            *self.shared.last_submit.lock().unwrap() = Instant::now();
            *pending = Some(Job { id, project, size });
        }
        self.shared.cv.notify_all();
        self.ctx.request_repaint();
        id
    }

    /// Cancel the running job and drop any pending job.
    pub fn cancel_all(&self) {
        {
            let mut pending = self.shared.pending.lock().unwrap();
            self.shared.epoch.fetch_add(1, Ordering::SeqCst);
            if let Some((_, token)) = self.shared.running.lock().unwrap().take() {
                token.store(true, Ordering::Relaxed);
            }
            *pending = None;
        }
        self.shared.cv.notify_all();
        self.ctx.request_repaint();
    }

    /// True while a job is running or queued.
    pub fn busy(&self) -> bool {
        self.shared.running.lock().unwrap().is_some()
            || self.shared.pending.lock().unwrap().is_some()
    }
}

impl Drop for NodePreviewWorker {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Relaxed);
        self.cancel_all();
    }
}

fn preview_worker_loop(
    shared: Arc<Shared>,
    tx: Sender<NodePreviewMsg>,
    ctx: egui::Context,
    debounce_ms: u64,
) {
    let mut inc = IncrementalEvaluator::new();
    loop {
        let (job, epoch_seen, cancel) = {
            let mut pending = shared.pending.lock().unwrap();
            loop {
                if shared.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if pending.is_none() {
                    pending = shared.cv.wait(pending).unwrap();
                    continue;
                }
                if debounce_ms > 0 {
                    let elapsed = shared.last_submit.lock().unwrap().elapsed();
                    let wait = Duration::from_millis(debounce_ms);
                    if elapsed < wait {
                        let (guard, _) = shared.cv.wait_timeout(pending, wait - elapsed).unwrap();
                        pending = guard;
                        continue;
                    }
                }
                break;
            }
            let job = pending.take().unwrap();
            if shared.shutdown.load(Ordering::Relaxed) {
                return;
            }
            let epoch_seen = shared.epoch.load(Ordering::SeqCst);
            let cancel = Arc::new(AtomicBool::new(false));
            *shared.running.lock().unwrap() = Some((job.id, cancel.clone()));
            (job, epoch_seen, cancel)
        };
        if shared.epoch.load(Ordering::SeqCst) != epoch_seen {
            cancel.store(true, Ordering::Relaxed);
        }
        let started = Instant::now();
        let cancel_probe = cancel.clone();
        let result = glaze_core::eval::with_eval_control(cancel.clone(), None, || {
            evaluate_with(&job.project, job.size as usize, &mut inc)
        });
        let cancelled = cancel_probe.load(Ordering::Relaxed)
            || result
                .as_ref()
                .err()
                .is_some_and(|e| e.to_string().contains("evaluation cancelled"));
        {
            let mut running = shared.running.lock().unwrap();
            if running.as_ref().is_some_and(|(rid, _)| *rid == job.id) {
                *running = None;
            }
        }
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut done = NodePreviewDone {
            id: job.id,
            size: job.size,
            cancelled,
            outcome: Err(String::new()),
            elapsed_ms,
            stats: inc.stats(),
        };
        if !cancelled {
            match result {
                Ok((outputs, stats)) => {
                    done.stats = stats;
                    done.outcome = Ok(NodePreviewBatch {
                        size: job.size,
                        outputs,
                        stats,
                        elapsed_ms,
                    });
                }
                Err(e) => done.outcome = Err(e.to_string()),
            }
        }
        let _ = tx.send(NodePreviewMsg::Done(Box::new(done)));
        ctx.request_repaint();
    }
}

/// Evaluate a project at preview resolution with an existing incremental
/// evaluator and collect every node's main output.
pub fn evaluate_with(
    project: &Project,
    size: usize,
    inc: &mut IncrementalEvaluator,
) -> glaze_core::Result<(Vec<NodePreviewOutput>, EvalStats)> {
    let evaluation = inc.evaluate(project, Some(size))?;
    let stats = inc.stats();
    let reg = active_registry();
    let mut outputs = Vec::with_capacity(project.nodes.len());
    for node in &project.nodes {
        let port = main_output_port(project, node, &reg);
        let outcome = match &port {
            Some(port) => match evaluation.outputs.get(&(node.id.clone(), port.clone())) {
                Some(img) => Ok(Some(img.clone())),
                None => Ok(None),
            },
            None => Ok(None),
        };
        outputs.push(NodePreviewOutput {
            node_id: node.id.clone(),
            port,
            outcome,
        });
    }
    Ok((outputs, stats))
}

fn main_output_port(
    project: &Project,
    node: &Node,
    reg: &glaze_core::plugins::PluginRegistry,
) -> Option<String> {
    if node.node_type == groups::GROUP_NODE_TYPE {
        return groups::node_ports(project, node, reg)
            .and_then(|(_, outs)| outs.first().map(|p| p.name.clone()));
    }
    let lookup = NodeLookup::get(reg, &node.node_type)?;
    lookup.outputs().first().map(|p| p.name.clone())
}

/// Convert an image to an egui texture with the same 8-bit rounding as the
/// main preview.
pub fn texture_from_image(ctx: &egui::Context, name: &str, img: &Image) -> egui::TextureHandle {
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

/// UI-side state for canvas previews: mode, worker, textures and per-node
/// status. Controlled by the editor each frame.
pub struct CanvasPreviews {
    pub mode: CanvasPreviewMode,
    textures: HashMap<String, egui::TextureHandle>,
    status: BTreeMap<String, NodePreviewStatus>,
    worker: Option<NodePreviewWorker>,
    rx: Option<Receiver<NodePreviewMsg>>,
    job_id: u64,
    submitted_key: Option<(Project, u32)>,
    applied_key: Option<(Project, u32)>,
    pending_key: Option<(Project, u32)>,
    extra_status: Option<NodePreviewStatus>,
    last_submit: Instant,
    running: bool,
    pub applied: u64,
    pub stats: EvalStats,
    pub last_elapsed_ms: f64,
}

impl Default for CanvasPreviews {
    fn default() -> Self {
        Self {
            mode: CanvasPreviewMode::default(),
            textures: HashMap::new(),
            status: BTreeMap::new(),
            worker: None,
            rx: None,
            job_id: 0,
            submitted_key: None,
            applied_key: None,
            pending_key: None,
            extra_status: None,
            last_submit: Instant::now() - Duration::from_secs(1),
            running: false,
            applied: 0,
            stats: EvalStats::default(),
            last_elapsed_ms: 0.0,
        }
    }
}

impl CanvasPreviews {
    pub fn new(ctx: &egui::Context, mode: CanvasPreviewMode) -> Self {
        let mut previews = Self::default();
        previews.mode = mode;
        previews.ensure_worker(ctx);
        previews
    }

    fn ensure_worker(&mut self, ctx: &egui::Context) {
        if self.worker.is_none() {
            let (worker, rx) = NodePreviewWorker::spawn(WORKER_DEBOUNCE_MS, ctx.clone());
            self.worker = Some(worker);
            self.rx = Some(rx);
        }
    }

    /// True while a preview evaluation is pending, running or throttled.
    pub fn is_busy(&self) -> bool {
        self.running
            || self.pending_key.is_some()
            || self
                .worker
                .as_ref()
                .map(|w| w.busy())
                .unwrap_or(false)
    }

    pub fn set_mode(&mut self, mode: CanvasPreviewMode, ctx: &egui::Context) {
        if mode == self.mode {
            return;
        }
        self.mode = mode;
        self.extra_status = None;
        if mode == CanvasPreviewMode::Off {
            if let Some(worker) = &self.worker {
                worker.cancel_all();
            }
            self.submitted_key = None;
            self.pending_key = None;
            self.running = false;
            for status in self.status.values_mut() {
                *status = NodePreviewStatus::Disabled;
            }
        } else {
            self.ensure_worker(ctx);
            self.submitted_key = None;
            self.pending_key = None;
        }
        ctx.request_repaint();
    }

    /// Override every node status (smoke and screenshot automation).
    pub fn force_status(&mut self, status: NodePreviewStatus, ctx: &egui::Context) {
        if let Some(worker) = &self.worker {
            worker.cancel_all();
        }
        self.submitted_key = None;
        self.pending_key = None;
        self.running = false;
        self.status.clear();
        self.textures.clear();
        self.applied_key = None;
        self.extra_status = Some(status);
        ctx.request_repaint();
    }

    pub fn texture(&self, node_id: &str) -> Option<egui::TextureId> {
        self.textures.get(node_id).map(|t| t.id())
    }

    pub fn status_of(&self, node_id: &str) -> NodePreviewStatus {
        if self.mode == CanvasPreviewMode::Off {
            return NodePreviewStatus::Disabled;
        }
        if let Some(status) = &self.extra_status {
            return status.clone();
        }
        self.status
            .get(node_id)
            .cloned()
            .unwrap_or(NodePreviewStatus::Loading)
    }

    /// Drive the worker for the current project. Call once per frame.
    pub fn update(&mut self, ctx: &egui::Context, project: &Project) {
        self.poll(ctx);
        if self.mode == CanvasPreviewMode::Off {
            return;
        }
        if self.extra_status.is_some() {
            return;
        }
        self.ensure_worker(ctx);
        let size = self.mode.px();
        let key = (project.clone(), size);
        if self.submitted_key.as_ref() == Some(&key) || self.applied_key.as_ref() == Some(&key) {
            return;
        }
        self.pending_key = Some(key);
        let throttle = Duration::from_millis(THROTTLE_MS);
        let elapsed = self.last_submit.elapsed();
        if elapsed >= throttle {
            self.submit_pending(ctx);
        } else {
            ctx.request_repaint_after(throttle - elapsed);
        }
    }

    fn submit_pending(&mut self, ctx: &egui::Context) {
        let Some((project, size)) = self.pending_key.take() else {
            return;
        };
        self.submitted_key = Some((project.clone(), size));
        self.status.clear();
        for node in &project.nodes {
            self.status
                .insert(node.id.clone(), NodePreviewStatus::Loading);
        }
        if let Some(worker) = &mut self.worker {
            self.job_id = worker.submit(project, size);
            self.running = true;
            self.last_submit = Instant::now();
        }
        ctx.request_repaint();
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.rx else {
            return;
        };
        let mut done_jobs = Vec::new();
        while let Ok(NodePreviewMsg::Done(done)) = rx.try_recv() {
            done_jobs.push(*done);
        }
        for done in done_jobs {
            if done.id != self.job_id {
                continue;
            }
            self.running = false;
            if done.cancelled {
                continue;
            }
            self.last_elapsed_ms = done.elapsed_ms;
            self.stats = done.stats;
            self.applied_key = self.submitted_key.clone();
            match done.outcome {
                Ok(batch) => {
                    self.status.clear();
                    for output in batch.outputs {
                        match output.outcome {
                            Ok(Some(img)) => {
                                let name = format!("glaze-node-preview-{}", output.node_id);
                                let tex = texture_from_image(ctx, &name, &img);
                                self.textures.insert(output.node_id.clone(), tex);
                                self.status
                                    .insert(output.node_id, NodePreviewStatus::Ready);
                            }
                            Ok(None) => {
                                self.status
                                    .insert(output.node_id, NodePreviewStatus::NoOutput);
                            }
                            Err(e) => {
                                self.status
                                    .insert(output.node_id, NodePreviewStatus::Error(e));
                            }
                        }
                    }
                    self.applied += 1;
                }
                Err(e) => {
                    for node in self.submitted_key.iter().flat_map(|(p, _)| p.nodes.iter()) {
                        self.status
                            .insert(node.id.clone(), NodePreviewStatus::Error(e.clone()));
                    }
                    // An error is a completed result: screenshots and smoke automation
                    // must not wait for a successful batch that will never arrive.
                    self.applied += 1;
                }
            }
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_done(rx: &Receiver<NodePreviewMsg>, want_id: Option<u64>) -> NodePreviewDone {
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            assert!(!left.is_zero(), "worker timed out");
            match rx.recv_timeout(left.min(Duration::from_millis(250))) {
                Ok(NodePreviewMsg::Done(done)) => {
                    if want_id.map(|id| done.id == id).unwrap_or(true) {
                        return *done;
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(e) => panic!("worker channel closed: {e}"),
            }
        }
    }

    #[test]
    fn canvas_preview_cache_reuses_unchanged_graph() {
        let mut project = glaze_core::presets::load_preset("brick_wall").unwrap();
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos() as u32;
        project.name = format!("preview-cache-{unique}");
        project.seed = unique.max(1) as u64;
        let ctx = egui::Context::default();
        let (mut worker, rx) = NodePreviewWorker::spawn(0, ctx);
        let first_id = worker.submit(project.clone(), 64);
        let first = wait_done(&rx, Some(first_id));
        assert!(first.cancelled == false);
        let batch = first.outcome.expect("first preview evaluation");
        assert_eq!(batch.outputs.len(), project.nodes.len());
        assert!(
            batch.stats.evaluated > 0,
            "cold run must evaluate nodes: {:?}",
            batch.stats
        );
        assert!(batch.outputs.iter().any(|o| matches!(o.outcome, Ok(Some(_)))));

        let second_id = worker.submit(project, 64);
        let second = wait_done(&rx, Some(second_id));
        let again = second.outcome.expect("warm preview evaluation");
        assert_eq!(again.stats.evaluated, 0, "unchanged graph must not re-evaluate");
        assert!(again.stats.cached > 0, "unchanged graph must reuse cached nodes");
        for (a, b) in batch.outputs.iter().zip(again.outputs.iter()) {
            match (&a.outcome, &b.outcome) {
                (Ok(Some(ia)), Ok(Some(ib))) => assert_eq!(ia, ib, "cached preview differs"),
                _ => assert_eq!(
                    matches!(a.outcome, Ok(None)),
                    matches!(b.outcome, Ok(None))
                ),
            }
        }
    }

    #[test]
    fn newer_preview_job_drops_older_results() {
        let project = glaze_core::presets::load_preset("brick_wall").unwrap();
        let ctx = egui::Context::default();
        let (mut worker, rx) = NodePreviewWorker::spawn(60, ctx);
        let first = worker.submit(project.clone(), 64);
        let second = worker.submit(project.clone(), 96);
        let third = worker.submit(project, 128);
        assert!(third > second && second > first);
        let done = wait_done(&rx, Some(third));
        assert_eq!(done.id, third, "only the latest job may win");
        assert!(done.outcome.is_ok());
        assert_eq!(done.size, 128);
        // Superseded jobs are dropped and never delivered as current results.
        assert!(rx.try_recv().is_err(), "older jobs must not deliver results");
    }

    #[test]
    fn throttle_keeps_previous_job_while_dragging() {
        let project = glaze_core::presets::load_preset("brick_wall").unwrap();
        let ctx = egui::Context::default();
        let mut previews = CanvasPreviews::new(&ctx, CanvasPreviewMode::Px(64));
        // First frame submits; a rapid second project change is coalesced into one
        // pending key instead of submitting every frame.
        previews.update(&ctx, &project);
        let mut edited = project.clone();
        edited.name = format!("{}-edited", edited.name);
        previews.update(&ctx, &edited);
        assert!(previews.pending_key.is_some(), "throttled change waits for the window");
        // Once the window passes the pending change is submitted.
        previews.last_submit = Instant::now() - Duration::from_millis(THROTTLE_MS + 1);
        previews.update(&ctx, &edited);
        assert!(previews.submitted_key.is_some());
        assert!(previews.pending_key.is_none());
    }

    #[test]
    fn mode_parse_and_sizes() {
        assert_eq!(CanvasPreviewMode::parse("off"), Some(CanvasPreviewMode::Off));
        assert_eq!(CanvasPreviewMode::parse("64"), Some(CanvasPreviewMode::Px(64)));
        assert_eq!(CanvasPreviewMode::parse("96"), Some(CanvasPreviewMode::Px(96)));
        assert_eq!(CanvasPreviewMode::parse("128"), Some(CanvasPreviewMode::Px(128)));
        assert_eq!(CanvasPreviewMode::parse("12"), None);
        assert_eq!(CanvasPreviewMode::default().px(), DEFAULT_PREVIEW_PX);
        assert_eq!(CanvasPreviewMode::Off.px(), 0);
    }
}
