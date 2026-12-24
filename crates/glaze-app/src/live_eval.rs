//! Background live evaluation for the editor (v3.1.0).
//!
//! The editor never evaluates on the UI thread. A low-resolution preview worker
//! answers every edit quickly, and one separate refine worker runs at most one
//! full-resolution evaluation at the resolution the user picked. A newer edit
//! cancels the running refine and replaces the pending refine, so stale results
//! can be dropped by the caller.

use eframe::egui;
use glaze_core::eval::{EvalDevice, EvalProgress, MaterialMaps};
use glaze_core::export::{normal_for_convention, NormalConvention};
use glaze_core::graph::Project;
use glaze_core::image::Image;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Ladder stage: fast low-resolution preview or full-resolution refine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LiveStage {
    Preview,
    Refine,
}

impl LiveStage {
    pub fn as_str(self) -> &'static str {
        match self {
            LiveStage::Preview => "preview",
            LiveStage::Refine => "refine",
        }
    }
}

/// One evaluation request. `id` increases with each edit; the editor keeps only
/// the newest preview and refine ids and drops older results.
#[derive(Clone)]
pub struct LiveJob {
    pub id: u64,
    pub stage: LiveStage,
    pub project: Project,
    pub size: usize,
    pub project_key: String,
    pub convention: NormalConvention,
    pub device: EvalDevice,
}

/// Progress message from a running evaluation.
#[derive(Debug, Clone)]
pub struct LiveProgressMsg {
    pub id: u64,
    pub stage: LiveStage,
    pub size: usize,
    pub done: usize,
    pub total: usize,
    pub phase: String,
    pub elapsed_ms: f64,
}

/// Reduced result sent back to the UI thread. The worker drops the full map
/// buffers after making these preview-sized images.
#[derive(Debug)]
pub struct LiveImage {
    /// Canonical maps: all seven for the 128 px preview, base colour only for refine.
    pub maps: Vec<(String, Image)>,
    pub channels: Vec<glaze_core::eval::ChannelInfo>,
    pub lit: Option<Image>,
    pub lit_info: Option<String>,
    pub lit_software: bool,
    pub lit_error: Option<String>,
    pub backend: String,
    pub eval_ms: f64,
}

/// A completed evaluation result or error.
pub struct LiveDone {
    pub id: u64,
    pub stage: LiveStage,
    pub size: usize,
    pub project_key: String,
    pub elapsed_ms: f64,
    pub cancelled: bool,
    pub outcome: Result<LiveImage, String>,
    pub cache_hits: usize,
    pub cache_misses: usize,
    pub cache_hit_ms: f64,
    pub cache_store_ms: f64,
    pub threads_used: usize,
    pub evaluated: usize,
    pub total: usize,
}

/// Message sent from a worker thread to the editor.
pub enum LiveMsg {
    Progress(LiveProgressMsg),
    Done(Box<LiveDone>),
}

struct Shared {
    pending: Mutex<Option<LiveJob>>,
    last_submit: Mutex<Instant>,
    running: Mutex<Option<(u64, Arc<AtomicBool>)>>,
    cancelled_pending: Mutex<Option<LiveJob>>,
    epoch: AtomicU64,
    cv: Condvar,
    shutdown: AtomicBool,
}

/// Handle owned by the editor; one worker thread runs behind it.
pub struct LiveWorker {
    shared: Arc<Shared>,
    stage: LiveStage,
    ctx: egui::Context,
    next_id: u64,
}

impl LiveWorker {
    /// Start one background worker for `stage`. `debounce_ms` delays the start so
    /// a burst of edits coalesces into one evaluation (use 0 for the preview).
    pub fn spawn(stage: LiveStage, debounce_ms: u64, ctx: egui::Context) -> (Self, Receiver<LiveMsg>) {
        let (tx, rx) = mpsc::channel::<LiveMsg>();
        let shared = Arc::new(Shared {
            pending: Mutex::new(None),
            last_submit: Mutex::new(Instant::now()),
            running: Mutex::new(None),
            cancelled_pending: Mutex::new(None),
            epoch: AtomicU64::new(0),
            cv: Condvar::new(),
            shutdown: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let worker_ctx = ctx.clone();
        let _ = std::thread::Builder::new()
            .name(format!("glaze-live-{}", stage.as_str()))
            .spawn(move || worker_loop(worker_shared, tx, worker_ctx, debounce_ms));
        (
            Self {
                shared,
                stage,
                ctx,
                next_id: 1,
            },
            rx,
        )
    }

    /// Submit a new job. The previous running job is cancelled immediately and
    /// the pending job is replaced, so at most one evaluation runs per stage.
    pub fn submit(&mut self, mut job: LiveJob) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        job.id = id;
        job.stage = self.stage;
        // Serialise epoch, running-cancel and pending replacement with the
        // worker's take/register step under the pending lock.
        {
            let mut pending = self.shared.pending.lock().unwrap();
            self.shared.epoch.fetch_add(1, Ordering::SeqCst);
            cancel_running(&self.shared);
            *self.shared.cancelled_pending.lock().unwrap() = None;
            *self.shared.last_submit.lock().unwrap() = Instant::now();
            *pending = Some(job);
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
            cancel_running(&self.shared);
            if let Some(job) = pending.take() {
                *self.shared.cancelled_pending.lock().unwrap() = Some(job);
            }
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

impl Drop for LiveWorker {
    fn drop(&mut self) {
        self.shared.shutdown.store(true, Ordering::Relaxed);
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        cancel_running(&self.shared);
        *self.shared.pending.lock().unwrap() = None;
        *self.shared.cancelled_pending.lock().unwrap() = None;
        self.shared.cv.notify_all();
    }
}

fn cancel_running(shared: &Shared) {
    if let Some((_, token)) = shared.running.lock().unwrap().take() {
        token.store(true, Ordering::Relaxed);
    }
}

fn worker_loop(shared: Arc<Shared>, tx: Sender<LiveMsg>, ctx: egui::Context, debounce_ms: u64) {
    'outer: loop {
        // Wait for a pending job, then keep waiting until the debounce window is quiet.
        let (job, epoch_seen, cancel) = {
            let mut pending = shared.pending.lock().unwrap();
            loop {
                if shared.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                if pending.is_none() {
                    if let Some(cjob) = shared.cancelled_pending.lock().unwrap().take() {
                        drop(pending);
                        let done = LiveDone {
                            id: cjob.id,
                            stage: cjob.stage,
                            size: cjob.size,
                            project_key: cjob.project_key,
                            elapsed_ms: 0.0,
                            cancelled: true,
                            outcome: Err(String::new()),
                            cache_hits: 0,
                            cache_misses: 0,
                            cache_hit_ms: 0.0,
                            cache_store_ms: 0.0,
                            threads_used: glaze_core::eval::default_eval_threads().max(1),
                            evaluated: 0,
                            total: 0,
                        };
                        let _ = tx.send(LiveMsg::Done(Box::new(done)));
                        ctx.request_repaint();
                        continue 'outer;
                    }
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
            // Register the running job before releasing the pending lock, so a
            // concurrent cancel cannot fall between taking and registering it.
            *shared.running.lock().unwrap() = Some((job.id, cancel.clone()));
            (job, epoch_seen, cancel)
        };
        let (job, epoch_seen, cancel) = (job, epoch_seen, cancel);
        if shared.epoch.load(Ordering::SeqCst) != epoch_seen {
            cancel.store(true, Ordering::Relaxed);
        }
        let started = Instant::now();
        let stage = job.stage;
        let id = job.id;
        let size = job.size;
        let project_key = job.project_key.clone();
        let tx_progress = tx.clone();
        let ctx_progress = ctx.clone();
        let progress = Arc::new(move |p: EvalProgress| {
            let _ = tx_progress.send(LiveMsg::Progress(LiveProgressMsg {
                id,
                stage,
                size,
                done: p.done,
                total: p.total,
                phase: p.phase,
                elapsed_ms: p.elapsed_ms,
            }));
            ctx_progress.request_repaint();
        });
        let cancel_probe = cancel.clone();
        let outcome = glaze_core::eval::with_eval_control(
            cancel.clone(),
            Some(progress),
            || glaze_render::evaluate_project(&job.project, Some(job.size), job.device),
        )
        .map_err(|e| e.one_line());
        let cancelled = cancel_probe.load(Ordering::Relaxed)
            || outcome
                .as_ref()
                .err()
                .is_some_and(|e| e.contains("evaluation cancelled"));
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        let mut done = LiveDone {
            id,
            stage,
            size,
            project_key,
            elapsed_ms,
            cancelled,
            outcome: Err(String::new()),
            cache_hits: 0,
            cache_misses: 0,
            cache_hit_ms: 0.0,
            cache_store_ms: 0.0,
            threads_used: glaze_core::eval::default_eval_threads().max(1),
            evaluated: 0,
            total: 0,
        };
        {
            let mut running = shared.running.lock().unwrap();
            if running.as_ref().is_some_and(|(rid, _)| *rid == job.id) {
                *running = None;
            }
        }
        if !cancelled {
            match outcome {
                Ok(rendered) => {
                    let ev = rendered.evaluation;
                    done.threads_used = ev.memory.threads_used.max(1);
                    done.cache_hits = ev.memory.cache_hits;
                    done.cache_misses = ev.memory.cache_misses;
                    done.cache_hit_ms = ev.memory.cache_hit_ms;
                    done.cache_store_ms = ev.memory.cache_store_ms;
                    done.outcome = Ok(reduce_result(
                        &job,
                        &ev.material,
                        ev.channels,
                        rendered.backend.used,
                        rendered.backend.software,
                        rendered.backend.adapter_summary(),
                        rendered.backend.fallback_reason.as_deref(),
                        elapsed_ms,
                    ));
                }
                Err(e) => done.outcome = Err(e),
            }
        }
        let _ = tx.send(LiveMsg::Done(Box::new(done)));
        ctx.request_repaint();
        // Loop immediately; a newer submit during the cancelled run is pending.
    }
}

fn reduce_result(
    job: &LiveJob,
    material: &MaterialMaps,
    channels: Vec<glaze_core::eval::ChannelInfo>,
    used: EvalDevice,
    software: bool,
    adapter: Option<String>,
    fallback: Option<&str>,
    eval_ms: f64,
) -> LiveImage {
    let backend = if used == EvalDevice::Gpu {
        let mut line = format!("GPU compute on {}", adapter.unwrap_or_default());
        if software {
            line.push_str(" (software rasteriser)");
        }
        line
    } else if let Some(reason) = fallback {
        format!("CPU evaluation (GPU path not used: {reason})")
    } else {
        "CPU evaluation".to_string()
    };
    match job.stage {
        LiveStage::Preview => {
            let mut maps = Vec::new();
            for key in [
                "basecolor",
                "height",
                "normal",
                "roughness",
                "metallic",
                "ao",
                "orm",
            ] {
                let img = if key == "normal" {
                    normal_for_convention(material, job.convention)
                } else {
                    material
                        .map(key)
                        .cloned()
                        .unwrap_or_else(|| material.base_color.clone())
                };
                maps.push((key.to_string(), img));
            }
            let (lit, lit_info, lit_software, lit_error) =
                match glaze_render::render_lit_preview(&material.clone(), job.convention, 320, 320)
                {
                    Ok(preview) => (
                        Some(preview.image),
                        Some(preview.info.summary()),
                        preview.info.is_software(),
                        None,
                    ),
                    Err(e) => (None, None, false, Some(e.one_line())),
                };
            LiveImage {
                maps,
                channels,
                lit,
                lit_info,
                lit_software,
                lit_error,
                backend,
                eval_ms,
            }
        }
        LiveStage::Refine => {
            // Keep the UI light: only one base-colour image at 512 px comes back.
            let base = downsample(&material.base_color, 512);
            LiveImage {
                maps: vec![("basecolor".to_string(), base)],
                channels: Vec::new(),
                lit: None,
                lit_info: None,
                lit_software: false,
                lit_error: None,
                backend,
                eval_ms,
            }
        }
    }
}

fn downsample(src: &Image, edge: usize) -> Image {
    if src.width <= edge && src.height <= edge {
        return src.clone();
    }
    let out_edge = edge.max(1);
    let mut out = if src.color {
        Image::new_rgba(out_edge, out_edge, [0.0, 0.0, 0.0, 1.0])
    } else {
        Image::new_gray(out_edge, out_edge, 0.0)
    };
    let sx = src.width as f32 / out_edge as f32;
    let sy = src.height as f32 / out_edge as f32;
    if src.color {
        let data = out.rgba_data_mut();
        for y in 0..out_edge {
            let py = ((y as f32 + 0.5) * sy).floor() as usize;
            for x in 0..out_edge {
                let px = ((x as f32 + 0.5) * sx).floor() as usize;
                data[y * out_edge + x] =
                    src.rgba_data()[py.min(src.height - 1) * src.width + px.min(src.width - 1)];
            }
        }
    } else {
        let data = out.gray_data_mut();
        for y in 0..out_edge {
            let py = ((y as f32 + 0.5) * sy).floor() as usize;
            for x in 0..out_edge {
                let px = ((x as f32 + 0.5) * sx).floor() as usize;
                data[y * out_edge + x] =
                    src.gray_data()[py.min(src.height - 1) * src.width + px.min(src.width - 1)];
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_project() -> Project {
        glaze_core::presets::load_preset("brick_wall").unwrap()
    }

    #[test]
    fn preview_worker_returns_maps_and_refine_worker_cancels() {
        let ctx = egui::Context::default();
        let (mut preview, rx) = LiveWorker::spawn(LiveStage::Preview, 0, ctx.clone());
        preview.submit(LiveJob {
            id: 0,
            stage: LiveStage::Preview,
            project: test_project(),
            size: 64,
            project_key: "brick".to_string(),
            convention: NormalConvention::OpenGl,
            device: EvalDevice::Cpu,
        });
        let mut got_preview = false;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(LiveMsg::Done(done)) = rx.recv_timeout(Duration::from_millis(200)) {
                assert_eq!(done.stage, LiveStage::Preview);
                let img = done.outcome.unwrap();
                assert_eq!(img.maps.len(), 7);
                got_preview = true;
                break;
            }
        }
        assert!(got_preview, "preview worker must finish");

        // Refine at 1024 cancels quickly; a pre-cancelled job ends as cancelled.
        let (mut refine, rrx) = LiveWorker::spawn(LiveStage::Refine, 0, ctx);
        refine.submit(LiveJob {
            id: 0,
            stage: LiveStage::Refine,
            project: test_project(),
            size: 1024,
            project_key: "brick".to_string(),
            convention: NormalConvention::OpenGl,
            device: EvalDevice::Cpu,
        });
        refine.cancel_all();
        let mut cancelled = false;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(LiveMsg::Done(done)) = rrx.recv_timeout(Duration::from_millis(200)) {
                if done.cancelled || done.outcome.is_err() {
                    cancelled = true;
                    break;
                }
            }
        }
        assert!(cancelled, "cancel must stop the refine worker");
    }

    #[test]
    fn newer_submit_supersedes_older_job_and_reports_only_current_result() {
        let ctx = egui::Context::default();
        let (mut refine, rx) = LiveWorker::spawn(LiveStage::Refine, 180, ctx);
        refine.submit(LiveJob {
            id: 0,
            stage: LiveStage::Refine,
            project: test_project(),
            size: 1024,
            project_key: "brick".to_string(),
            convention: NormalConvention::OpenGl,
            device: EvalDevice::Cpu,
        });
        let second_id = refine.submit(LiveJob {
            id: 0,
            stage: LiveStage::Refine,
            project: test_project(),
            size: 64,
            project_key: "brick".to_string(),
            convention: NormalConvention::OpenGl,
            device: EvalDevice::Cpu,
        });
        let mut final_done = None;
        let deadline = Instant::now() + Duration::from_secs(30);
        while Instant::now() < deadline {
            if let Ok(LiveMsg::Done(done)) = rx.recv_timeout(Duration::from_millis(200)) {
                if done.id == second_id {
                    final_done = Some(done);
                    break;
                }
                assert!(done.cancelled, "only a cancelled older job may finish first");
            }
        }
        let done = final_done.expect("newer edit must produce a result");
        assert!(done.outcome.is_ok(), "newer edit result must win: {:?}", done.outcome);
        assert_eq!(done.size, 64);
    }
}
