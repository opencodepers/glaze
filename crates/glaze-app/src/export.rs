//! Export panel for the editor. It mirrors the CLI interchange export options (target,
//! format, colour space, size, maps, material description, previews) and previews the
//! file names that will be written.
//!
//! [`run_export`] is pure filesystem work over a [`Project`] and is unit tested
//! headless; the panel in [`ExportDialog::ui`] only edits [`ExportSettings`].

use crate::primer;
use eframe::egui;
use egui::RichText;
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::{evaluate_auto, EvalDevice};
use glaze_core::export::{self, ChannelExportReport, ExportPreset, NormalConvention, PresetReport};
use glaze_core::export_preset::{validate_export_preset, NamedExportPreset};
use glaze_core::graph::Project;
use glaze_core::interchange::{self, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use glaze_core::MAP_KEYS;
use glaze_render::mesh::export_mesh_obj;
use glaze_render::{Preview3dSettings, PreviewEnvironment, PreviewMesh};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

/// Editor export options. Defaults follow the interchange export defaults for engine use.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSettings {
    pub out_dir: PathBuf,
    /// Square map size in pixels (64..=4096).
    pub size: u32,
    /// Target layout: generic, unity, unreal, gltf or usd.
    pub target: ExportTarget,
    /// Output image format (PNG 8/16, EXR half/float, TIFF 8/16).
    pub format: ImageFormat,
    /// Colour-space choice: auto (per-map defaults), linear or srgb.
    pub color_space: ColorSpaceMode,
    /// Write the portable material description (glTF JSON; USD always writes usda).
    pub material: bool,
    /// For the glTF target: also write a self-contained `<name>.glb` with embedded PNG maps.
    pub glb: bool,
    pub convention: NormalConvention,
    /// Selected maps, in any order (written in canonical order).
    pub maps: Vec<String>,
    /// Write `preview_tiled.png` and the wgpu lit `preview_lit.png`.
    pub previews: bool,
    /// Lit preview size in pixels.
    pub preview_size: u32,
    /// Evaluation device for the map evaluation: Auto, CPU or GPU.
    pub eval_device: EvalDevice,
}

impl ExportSettings {
    /// Defaults for a project: its resolution, Unity target, PNG 8, auto colour space,
    /// material description on, all maps selected, OpenGL, previews on.
    pub fn for_project(project: &Project) -> Self {
        Self {
            out_dir: PathBuf::from(format!("export/{}", slug(&project.name))),
            size: project.resolution.clamp(64, 4096),
            target: ExportTarget::Unity,
            format: ImageFormat::Png8,
            color_space: ColorSpaceMode::Auto,
            material: true,
            glb: false,
            convention: NormalConvention::OpenGl,
            maps: MAP_KEYS.iter().map(|s| s.to_string()).collect(),
            previews: true,
            preview_size: 768,
            eval_device: EvalDevice::Auto,
        }
    }

    /// Selected map keys as string slices in canonical order.
    pub fn selected_maps(&self) -> Vec<&str> {
        MAP_KEYS
            .iter()
            .copied()
            .filter(|k| self.maps.iter().any(|m| m == k))
            .collect()
    }

    fn request<'a>(&'a self, maps: &'a [&'a str]) -> ExportRequest<'a> {
        ExportRequest {
            target: self.target,
            format: self.format,
            color_space: self.color_space,
            normal_convention: self.convention,
            selected: maps,
            material: self.material,
            glb: self.glb,
        }
    }
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "Material".to_string()
    } else {
        out
    }
}

/// Apply a saved named export preset to export settings. Target, format, size,
/// map selection and normal convention follow the preset; bit depth follows the
/// format. The destination folder and unrelated flags stay unchanged.
pub fn apply_preset_to_settings(settings: &mut ExportSettings, preset: &NamedExportPreset) {
    if let Ok(target) = preset.parsed_target() {
        settings.target = target;
    }
    if let Ok(format) = preset.parsed_format() {
        settings.format = format;
    }
    if let Ok(convention) = preset.parsed_convention() {
        settings.convention = convention;
    }
    if (64..=4096).contains(&preset.size) {
        settings.size = preset.size;
    }
    settings.maps = MAP_KEYS
        .iter()
        .filter(|k| preset.maps.iter().any(|m| m == *k))
        .map(|k| k.to_string())
        .collect();
    settings.material = matches!(settings.target, ExportTarget::Gltf | ExportTarget::Usd);
    settings.glb = false;
}

/// Capture current export settings as a named preset for the project document.
pub fn preset_from_settings(name: &str, settings: &ExportSettings) -> NamedExportPreset {
    NamedExportPreset {
        name: name.trim().to_string(),
        target: settings.target.as_str().to_string(),
        format: settings.format.as_str().to_string(),
        bit_depth: settings.format.bits(),
        size: settings.size.clamp(64, 4096),
        maps: settings.selected_maps().iter().map(|s| s.to_string()).collect(),
        normal_convention: settings.convention.as_str().to_string(),
    }
}

/// File names the Export panel will write, for the live preview list.
pub fn selected_maps_with_pack<'a>(project: &Project, settings: &'a ExportSettings) -> Vec<&'a str> {
    let mut maps = settings.selected_maps();
    if project
        .channel_pack
        .as_ref()
        .map(|p| p.enabled)
        .unwrap_or(false)
        && !maps.contains(&"packed")
    {
        maps.push("packed");
    }
    maps
}

pub fn planned_files(project: &Project, settings: &ExportSettings) -> Vec<String> {
    let maps = selected_maps_with_pack(project, settings);
    let req = settings.request(&maps);
    let mut files = match interchange::planned_file_names(&project.name, &req) {
        Ok(f) => f,
        Err(_) => return Vec::new(),
    };
    if settings.previews {
        files.push("preview_tiled.png".to_string());
        files.push("preview_lit.png".to_string());
    }
    files.push("manifest.json".to_string());
    files
}

/// One entry of the exported files list.
#[derive(Debug, Clone)]
pub struct ExportSummary {
    pub out_dir: PathBuf,
    pub files: Vec<String>,
    pub manifest_path: PathBuf,
    pub lit_preview: Option<String>,
    pub adapter: Option<String>,
    pub software: bool,
    pub elapsed_ms: u128,
    /// One-line evaluation device note, for example `CPU` or `GPU compute on <adapter>`.
    pub evaluation: String,
}

impl ExportSummary {
    pub fn one_line(&self) -> String {
        let mut line = format!(
            "Exported {} file(s) to {} in {} ms",
            self.files.len(),
            self.out_dir.display(),
            self.elapsed_ms
        );
        if let Some(adapter) = &self.adapter {
            line.push_str(&format!(" (lit preview via {adapter})"));
        }
        if !self.evaluation.is_empty() {
            line.push_str(&format!(" · evaluation: {}", self.evaluation));
        }
        line
    }
}

/// Run an export: validate, evaluate at the chosen size, write the target maps and
/// material description, manifest, and previews when requested.
pub fn run_export(project: &Project, settings: &ExportSettings) -> Result<ExportSummary> {
    if settings.size < glaze_core::graph::MIN_RESOLUTION
        || settings.size > glaze_core::graph::MAX_RESOLUTION
    {
        return Err(GlazeError::usage(format!(
            "size {} is outside the allowed range {}..={}",
            settings.size,
            glaze_core::graph::MIN_RESOLUTION,
            glaze_core::graph::MAX_RESOLUTION
        )));
    }
    if settings.out_dir.as_os_str().is_empty() {
        return Err(GlazeError::usage("choose an output folder"));
    }
    for key in &settings.maps {
        if !MAP_KEYS.contains(&key.as_str()) {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao or orm"
            )));
        }
    }
    let maps = selected_maps_with_pack(project, settings);
    if maps.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    project.validate_strict()?;
    let started = std::time::Instant::now();
    let evaluated = glaze_render::evaluate_project(
        project,
        Some(settings.size as usize),
        settings.eval_device,
    )?;
    let evaluation = if evaluated.backend.used == EvalDevice::Gpu {
        let mut note = format!(
            "GPU compute on {}",
            evaluated.backend.adapter_summary().unwrap_or_default()
        );
        if evaluated.backend.software {
            note.push_str(" (software rasteriser)");
        }
        note
    } else if let Some(reason) = &evaluated.backend.fallback_reason {
        format!("CPU (GPU path not used: {reason})")
    } else {
        "CPU".to_string()
    };
    let ev = evaluated.evaluation;
    let req = settings.request(&maps);
    let report = interchange::export_target(
        &ev.material,
        &project.name,
        project.seed,
        &settings.out_dir,
        &req,
    )?;
    let mut files: Vec<String> = report.files.iter().map(|f| f.file.clone()).collect();
    if !report.material_file.is_empty() {
        files.push(report.material_file.clone());
    }
    let mut lit_preview = None;
    let mut adapter = None;
    let mut software = false;
    if settings.previews {
        let tiled = ev.material.base_color.tiled(2);
        let bytes = export::encode_png(&tiled, 8, true)?;
        export::write_bytes(&settings.out_dir.join("preview_tiled.png"), &bytes)?;
        files.push("preview_tiled.png".to_string());
        let preview_size = settings.preview_size.clamp(64, 2048);
        let preview = glaze_render::write_preview_png(
            &settings.out_dir.join("preview_lit.png"),
            &ev.material,
            settings.convention,
            preview_size,
            preview_size,
        )?;
        files.push("preview_lit.png".to_string());
        lit_preview = Some(format!("preview_lit.png ({preview_size}x{preview_size})"));
        adapter = Some(preview.info.summary());
        software = preview.info.is_software();
    }
    files.push("manifest.json".to_string());
    Ok(ExportSummary {
        out_dir: settings.out_dir.clone(),
        files,
        manifest_path: settings.out_dir.join("manifest.json"),
        lit_preview,
        adapter,
        software,
        elapsed_ms: started.elapsed().as_millis(),
        evaluation,
    })
}

/// One-click engine preset export: evaluates at 1024, 2048 or 4096 and writes the
/// preset into `<out_dir>/<preset>/`.
pub fn run_preset_export(
    project: &Project,
    out_dir: &std::path::Path,
    preset: ExportPreset,
    size: u32,
) -> Result<PresetReport> {
    run_preset_export_with_mesh(project, out_dir, preset, size, false)
}

/// Engine preset export with an optional displaced OBJ mesh and manifest update.
pub fn run_preset_export_with_mesh(
    project: &Project,
    out_dir: &std::path::Path,
    preset: ExportPreset,
    size: u32,
    with_mesh: bool,
) -> Result<PresetReport> {
    if !(64..=4096).contains(&size) {
        return Err(GlazeError::usage(format!(
            "size {size} is outside the allowed range 64..=4096"
        )));
    }
    project.validate_strict()?;
    let ev = evaluate_auto(project, Some(size as usize))?;
    let dir = out_dir.join(preset.as_str());
    let mut report = export::export_preset(&ev.material, &project.name, preset, &dir)?;
    if with_mesh {
        let settings = Preview3dSettings {
            mesh: PreviewMesh::Sphere,
            environment: PreviewEnvironment::Studio,
            light_yaw: -35.0,
            light_pitch: 40.0,
            displacement_strength: 0.08,
            displacement_midlevel: 0.5,
            mesh_density: 48,
        };
        let mesh_report = export_mesh_obj(
            &ev.material,
            preset.normal_convention(),
            settings,
            &dir,
            &project.name,
        )?;
        let info = export::PresetMeshInfo {
            obj: mesh_report.files.first().cloned().unwrap_or_default(),
            mtl: mesh_report.files.get(1).cloned().unwrap_or_default(),
            vertices: mesh_report.vertices,
            triangles: mesh_report.triangles,
            displaced: mesh_report.displaced,
            files: mesh_report.files,
        };
        export::attach_preset_mesh(&mut report, &dir, info)?;
    }
    Ok(report)
}

/// Channel set export from the panel: writes into `<out_dir>/channels/` either as
/// separate PNGs with channels.json or as one packed ZIP.
pub fn run_channel_export(
    project: &Project,
    out_dir: &std::path::Path,
    packed: bool,
    size: u32,
    convention: NormalConvention,
) -> Result<ChannelExportReport> {
    if !(64..=4096).contains(&size) {
        return Err(GlazeError::usage(format!(
            "size {size} is outside the allowed range 64..=4096"
        )));
    }
    project.validate_strict()?;
    let ev = evaluate_auto(project, Some(size as usize))?;
    export::export_channel_set(
        &ev.material,
        &project.name,
        &out_dir.join("channels"),
        packed,
        8,
        convention,
    )
}

/// Work sent to the background export worker.
#[derive(Clone)]
enum ExportJob {
    Maps(ExportSettings),
    Preset(ExportPreset, u32, bool, PathBuf),
    Channels(bool, u32, NormalConvention, PathBuf),
}

fn job_out_dir(job: &ExportJob) -> PathBuf {
    match job {
        ExportJob::Maps(s) => s.out_dir.clone(),
        ExportJob::Preset(_, _, _, dir) | ExportJob::Channels(_, _, _, dir) => dir.clone(),
    }
}

enum ExportBgMsg {
    Progress {
        label: String,
        size: u32,
        done: usize,
        total: usize,
        elapsed_ms: f64,
    },
    Done {
        job: ExportJob,
        outcome: std::result::Result<ExportOutcome, String>,
        cancelled: bool,
    },
}

enum ExportOutcome {
    Maps(Result<ExportSummary>),
    Quick(std::result::Result<String, String>),
}

struct ExportBg {
    rx: Receiver<ExportBgMsg>,
    cancel: Arc<AtomicBool>,
    label: String,
    size: u32,
    done: usize,
    total: usize,
    elapsed_ms: f64,
    cancel_requested: bool,
}

/// State of the export panel window.
pub struct ExportDialog {
    pub show: bool,
    pub settings: ExportSettings,
    pub last_result: Option<Result<ExportSummary>>,
    pub out_dir_text: String,
    /// Channel-set export option: one packed ZIP instead of separate PNG files.
    pub channel_packed: bool,
    /// Result message of the last one-click preset or channel-set export.
    pub quick_result: Option<std::result::Result<String, String>>,
    /// Include the displaced OBJ mesh next to preset maps (v2.3.0).
    pub preset_mesh: bool,
    /// Plain result message when a background export is cancelled.
    pub cancelled_message: Option<String>,
    /// Background export worker state (v3.1.0).
    worker: Option<ExportBg>,
    initialized_for: Option<String>,
    // Named export presets inside the project (v3.5.0).
    pub preset_selected: Option<String>,
    pub preset_show_name: bool,
    pub preset_name_input: String,
    pub preset_name_error: Option<String>,
    pub preset_message: Option<(bool, String)>,
    pub(crate) preset_pending_save: Option<NamedExportPreset>,
    pub(crate) preset_pending_delete: Option<String>,
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self {
            show: false,
            settings: ExportSettings::for_project(&Project::empty("Untitled")),
            last_result: None,
            out_dir_text: String::new(),
            channel_packed: false,
            quick_result: None,
            preset_mesh: true,
            cancelled_message: None,
            worker: None,
            initialized_for: None,
            preset_selected: None,
            preset_show_name: false,
            preset_name_input: String::new(),
            preset_name_error: None,
            preset_message: None,
            preset_pending_save: None,
            preset_pending_delete: None,
        }
    }
}

impl ExportDialog {
    /// Force the next open to re-derive settings from the project.
    pub fn reset(&mut self) {
        self.initialized_for = None;
        self.last_result = None;
    }

    pub fn open_for(&mut self, project: &Project) {
        if self.initialized_for.as_deref() != Some(project.name.as_str()) {
            self.settings = ExportSettings::for_project(project);
            self.out_dir_text = self.settings.out_dir.display().to_string();
            self.initialized_for = Some(project.name.clone());
            self.preset_selected = None;
            self.preset_show_name = false;
            self.preset_name_input.clear();
            self.preset_name_error = None;
            self.preset_message = None;
            self.preset_pending_save = None;
            self.preset_pending_delete = None;
        }
        self.settings.size = project.resolution.clamp(64, 4096);
        self.last_result = None;
        self.quick_result = None;
        self.show = true;
    }

    /// Take a validated preset captured by the Save preset... form for the app to
    /// persist into the project editor as one undoable edit.
    pub(crate) fn take_pending_save(&mut self) -> Option<NamedExportPreset> {
        self.preset_pending_save.take()
    }

    /// Take a preset name requested for deletion.
    pub(crate) fn take_pending_delete(&mut self) -> Option<String> {
        self.preset_pending_delete.take()
    }

    /// Report a successful save from the editor after the project was updated.
    pub fn note_preset_saved(&mut self, name: &str) {
        self.preset_selected = Some(name.to_string());
        self.preset_message = Some((true, format!("Saved export preset \"{name}\" in the project.")));
        self.preset_name_error = None;
        self.preset_show_name = false;
        self.preset_name_input.clear();
    }

    pub fn note_preset_deleted(&mut self, name: &str) {
        self.preset_selected = None;
        self.preset_message = Some((true, format!("Removed export preset \"{name}\" from the project.")));
        self.preset_name_error = None;
        self.preset_show_name = false;
        self.preset_name_input.clear();
    }

    pub fn note_preset_error(&mut self, error: &str) {
        self.preset_name_error = Some(error.to_string());
    }

    fn start_job(&mut self, ctx: &egui::Context, project: &Project, job: ExportJob) {
        if let Some(worker) = &self.worker {
            worker.cancel.store(true, Ordering::Relaxed);
        }
        self.cancelled_message = None;
        let (label, size) = match &job {
            ExportJob::Maps(s) => ("Export".to_string(), s.size),
            ExportJob::Preset(preset, size, _, _) => {
                (format!("{} preset", preset.as_str()), *size)
            }
            ExportJob::Channels(_, size, _, _) => ("Channel set".to_string(), *size),
        };
        let out_dir = job_out_dir(&job);
        let (tx, rx) = mpsc::channel::<ExportBgMsg>();
        let cancel = Arc::new(AtomicBool::new(false));
        let worker_cancel = cancel.clone();
        let worker_project = project.clone();
        let worker_ctx = ctx.clone();
        let worker_job = job.clone();
        let worker_label = label.clone();
        let worker_out_dir = out_dir;
        let _ = std::thread::Builder::new()
            .name("glaze-export".to_string())
            .spawn(move || {
                let tx_progress = tx.clone();
                let ctx_progress = worker_ctx.clone();
                let progress_label = worker_label.clone();
                let progress = Arc::new(move |p: glaze_core::eval::EvalProgress| {
                    let _ = tx_progress.send(ExportBgMsg::Progress {
                        label: progress_label.clone(),
                        size,
                        done: p.done,
                        total: p.total,
                        elapsed_ms: p.elapsed_ms,
                    });
                    ctx_progress.request_repaint();
                });
                let outcome = glaze_core::eval::with_eval_control(
                    worker_cancel.clone(),
                    Some(progress),
                    || -> Result<ExportOutcome> {
                        match &worker_job {
                            ExportJob::Maps(settings) => {
                                Ok(ExportOutcome::Maps(run_export(&worker_project, settings)))
                            }
                            ExportJob::Preset(preset, size, mesh, _) => {
                                let res = run_preset_export_with_mesh(
                                    &worker_project,
                                    &worker_out_dir,
                                    *preset,
                                    *size,
                                    *mesh,
                                )
                                .map(|r| {
                                    format!(
                                        "{} preset at {} px: {} file(s){} in {}/{} ({})",
                                        r.preset,
                                        r.resolution,
                                        r.files.len() + if r.mesh.is_some() { 2 } else { 0 },
                                        if r.mesh.is_some() { " + OBJ/MTL mesh" } else { "" },
                                        worker_out_dir.display(),
                                        preset.as_str(),
                                        r.memory_path
                                    )
                                })
                                .map_err(|e| e.one_line());
                                Ok(ExportOutcome::Quick(res))
                            }
                            ExportJob::Channels(packed, size, convention, _) => {
                                let res = run_channel_export(
                                    &worker_project,
                                    &worker_out_dir,
                                    *packed,
                                    *size,
                                    *convention,
                                )
                                .map(|r| {
                                    if let Some(archive) = r.archive {
                                        format!(
                                            "Channel set packed into {}/channels/{archive}",
                                            worker_out_dir.display()
                                        )
                                    } else {
                                        format!(
                                            "Channel set: {} PNG files + channels.json in {}/channels",
                                            r.files.len(),
                                            worker_out_dir.display()
                                        )
                                    }
                                })
                                .map_err(|e| e.one_line());
                                Ok(ExportOutcome::Quick(res))
                            }
                        }
                    },
                )
                .map_err(|e| e.one_line());
                let cancelled = worker_cancel.load(Ordering::Relaxed)
                    || outcome
                        .as_ref()
                        .err()
                        .is_some_and(|e| e.contains("evaluation cancelled"));
                let _ = tx.send(ExportBgMsg::Done {
                    job: worker_job,
                    outcome,
                    cancelled,
                });
                worker_ctx.request_repaint();
            });
        self.worker = Some(ExportBg {
            rx,
            cancel,
            label,
            size,
            done: 0,
            total: 0,
            elapsed_ms: 0.0,
            cancel_requested: false,
        });
    }

    fn poll_job(&mut self) {
        let mut done_msg: Option<(ExportJob, std::result::Result<ExportOutcome, String>, bool)> = None;
        let mut terminal = false;
        if let Some(worker) = &mut self.worker {
            loop {
                match worker.rx.try_recv() {
                    Ok(ExportBgMsg::Progress {
                        label,
                        size,
                        done,
                        total,
                        elapsed_ms,
                    }) => {
                        worker.label = label;
                        worker.size = size;
                        worker.done = done;
                        worker.total = total;
                        worker.elapsed_ms = elapsed_ms;
                    }
                    Ok(ExportBgMsg::Done {
                        job,
                        outcome,
                        cancelled,
                    }) => {
                        done_msg = Some((job, outcome, cancelled));
                        terminal = true;
                        break;
                    }
                    Err(TryRecvError::Empty) => break,
                    Err(TryRecvError::Disconnected) => {
                        terminal = true;
                        break;
                    }
                }
            }
            if terminal {
                if done_msg.is_none() {
                    done_msg = Some((
                        ExportJob::Maps(self.settings.clone()),
                        Err("export worker stopped without a result".to_string()),
                        false,
                    ));
                }
            }
        }
        if terminal {
            self.worker = None;
        }
        if let Some((job, outcome, cancelled)) = done_msg {
            if cancelled {
                self.cancelled_message = Some("Export cancelled.".to_string());
                return;
            }
            let outcome = match outcome {
                Ok(o) => o,
                Err(e) => {
                    self.cancelled_message = None;
                    if matches!(job, ExportJob::Maps(_)) {
                        self.last_result = Some(Err(glaze_core::error::GlazeError::evaluation(e)));
                    } else {
                        self.quick_result = Some(Err(e));
                    }
                    return;
                }
            };
            self.cancelled_message = None;
            match outcome {
                ExportOutcome::Maps(res) => {
                    self.last_result = Some(res);
                }
                ExportOutcome::Quick(res) => {
                    self.quick_result = Some(res);
                }
            }
        }
    }

    /// Draw the export panel. Returns true when the project was exported.
    pub fn ui(&mut self, ctx: &egui::Context, project: &Project) -> bool {
        let mut exported = false;
        if !self.show {
            return false;
        }
        self.poll_job();
        let mut open = self.show;
        egui::Window::new("Export interchange")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .frame(primer::dialog_frame(ctx))
            .default_width(940.0)
            .max_height((ctx.screen_rect().height() - 48.0).max(480.0))
            .vscroll(true)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let p = primer::pal(ui);
                ui.set_width(916.0);
                ui.horizontal(|ui| {
                    let (rect, _) =
                        ui.allocate_exact_size(egui::vec2(16.0, 16.0), egui::Sense::hover());
                    primer::paint_icon(ui.painter(), rect, "upload-16", p.fg_muted);
                    ui.add_space(2.0);
                    ui.label(
                        RichText::new("Export interchange")
                            .font(primer::semibold_font(primer::TEXT_MD))
                            .color(p.fg_default),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primer::icon_button(ui, "x-16", "Close").clicked() {
                            self.show = false;
                        }
                    });
                });
                primer::caption(
                    ui,
                    format!(
                        "Project: {} · v2.3.0 engine presets, interchange maps, material description and previews",
                        project.name
                    ),
                );
                ui.add_space(6.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(430.0);
                primer::subheading(ui, "Engine presets (v2.3.0)");
                ui.horizontal_wrapped(|ui| {
                    primer::caption(ui, "Engine-correct maps, green-channel flip and preset.json manifest in");
                    primer::mono(ui, self.settings.out_dir.display().to_string(), p.fg_muted);
                    primer::caption(ui, "/<preset>/");
                });
                ui.horizontal(|ui| {
                    primer::checkbox(ui, &mut self.preset_mesh, "Include displaced OBJ mesh");
                    primer::caption(
                        ui,
                        "Writes <Name>.obj + <Name>.mtl next to the maps and records it in preset.json.",
                    );
                });
                ui.add_space(4.0);
                for (preset, label) in [
                    (ExportPreset::Unity, "Unity"),
                    (ExportPreset::Unreal, "Unreal"),
                    (ExportPreset::Gltf, "glTF"),
                ] {
                    ui.horizontal(|ui| {
                        ui.add_sized(
                            [64.0, 24.0],
                            egui::Label::new(RichText::new(label).small().color(p.fg_default)),
                        );
                        for size in [1024u32, 2048, 4096] {
                            if primer::small_button_icon(ui, &size.to_string(), "download-16")
                                .on_hover_text(format!(
                                    "Export {} preset at {size} px (base colour, normal, ORM)",
                                    preset.as_str()
                                ))
                                .clicked()
                            {
                                self.last_result = None;
                                self.quick_result = None;
                                self.start_job(
                                    ctx,
                                    project,
                                    ExportJob::Preset(
                                        preset,
                                        size,
                                        self.preset_mesh,
                                        self.settings.out_dir.clone(),
                                    ),
                                );
                            }
                        }
                        ui.label(
                            RichText::new(format!(
                                "{} · green flip {}",
                                preset.normal_convention().as_str(),
                                if preset.flips_green() { "yes" } else { "no" }
                            ))
                                .small()
                                .color(p.fg_muted),
                        );
                    });
                    let mut names = export::preset_file_names(&project.name, preset);
                    if self.preset_mesh {
                        let mesh_slug = slug(&project.name);
                        names.push(format!("{mesh_slug}.obj"));
                        names.push(format!("{mesh_slug}.mtl"));
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}: {} · packing: {}",
                            label,
                            names.join(" · "),
                            preset.packing()
                        ))
                        .small()
                        .monospace()
                        .color(p.fg_muted),
                    );
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    primer::caption(ui, format!("Channel set at {} px:", self.settings.size));
                    primer::toggle(ui, &mut self.channel_packed, "One packed ZIP");
                    if primer::small_button_icon(ui, "Export channels", "download-16").clicked() {
                        self.last_result = None;
                        self.quick_result = None;
                        self.start_job(
                            ctx,
                            project,
                            ExportJob::Channels(
                                self.channel_packed,
                                self.settings.size,
                                self.settings.convention,
                                self.settings.out_dir.clone(),
                            ),
                        );
                    }
                });
                if let Some(result) = &self.quick_result {
                    ui.add_space(4.0);
                    match result {
                        Ok(text) => primer::notice(ui, primer::NoticeKind::Success, text),
                        Err(text) => primer::notice(ui, primer::NoticeKind::Danger, text),
                    }
                }
                ui.add_space(8.0);
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width(474.0);
                // Named export presets stored in the project (v3.5.0).
                primer::subheading(ui, "Export presets");
                primer::caption(
                    ui,
                    "Save target, format, size, maps, normal convention and bit depth inside this .glaze project (format v6).",
                );
                ui.add_space(3.0);
                let selected_name = self.preset_selected.clone();
                let has_selected = selected_name
                    .as_deref()
                    .map(|n| project.export_presets.iter().any(|p| p.name == n))
                    .unwrap_or(false);
                let mut chosen: Option<String> = None;
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("export-named-preset")
                        .selected_text(if has_selected {
                            selected_name.clone().unwrap_or_default()
                        } else {
                            "No preset".to_string()
                        })
                        .width(170.0)
                        .show_ui(ui, |ui| {
                            if project.export_presets.is_empty() {
                                ui.label(RichText::new("No saved presets").small().color(p.fg_muted));
                            }
                            for preset in &project.export_presets {
                                let selected = selected_name.as_deref() == Some(preset.name.as_str());
                                if ui.selectable_label(selected, &preset.name).clicked() {
                                    chosen = Some(preset.name.clone());
                                }
                            }
                        })
                        .response
                        .on_hover_text("Choose a saved export preset; selecting it applies its settings below");
                    if primer::small_button_enabled(ui, has_selected, "Delete", Some("trash-16"))
                        .on_hover_text("Delete the selected export preset from the project")
                        .clicked()
                    {
                        if let Some(name) = selected_name.clone() {
                            self.preset_pending_delete = Some(name);
                            self.preset_selected = None;
                            self.preset_message = None;
                            self.preset_name_error = None;
                            self.preset_show_name = false;
                        }
                    }
                    if primer::small_button_icon(
                        ui,
                        if self.preset_show_name { "Cancel preset..." } else { "Save preset..." },
                        if self.preset_show_name { "x-16" } else { "plus-16" },
                    )
                    .on_hover_text("Save the current export settings as a named preset in this project")
                    .clicked()
                    {
                        self.preset_show_name = !self.preset_show_name;
                        self.preset_name_error = None;
                        if !self.preset_show_name {
                            self.preset_name_input.clear();
                        }
                    }
                });
                if let Some(name) = chosen {
                    if let Some(preset) = project.export_presets.iter().find(|p| p.name == name) {
                        apply_preset_to_settings(&mut self.settings, preset);
                        self.preset_selected = Some(name.clone());
                        self.preset_message = Some((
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
                        self.preset_name_error = None;
                        self.last_result = None;
                    }
                }
                if project.export_presets.is_empty() && !self.preset_show_name {
                    primer::caption(ui, "No presets yet. Set the export options below, then choose Save preset...");
                }
                if self.preset_show_name {
                    ui.add_space(3.0);
                    ui.horizontal(|ui| {
                        primer::caption(ui, "NAME");
                        let resp = primer::text_edit(
                            ui,
                            &mut self.preset_name_input,
                            "for example Unity 2K PNG",
                            230.0,
                        );
                        let enter = resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        if primer::primary_button(ui, "Save", Some("check-16")).clicked() || enter {
                            let name = self.preset_name_input.trim().to_string();
                            if name.is_empty() || name.chars().count() > 60 {
                                self.preset_name_error = Some(
                                    "Preset name must be 1..=60 characters.".to_string(),
                                );
                            } else if self.preset_name_input != name {
                                self.preset_name_error = Some(
                                    "Preset name must not start or end with whitespace.".to_string(),
                                );
                            } else if project
                                .export_presets
                                .iter()
                                .any(|p| p.name.eq_ignore_ascii_case(&name))
                            {
                                self.preset_name_error = Some(format!(
                                    "An export preset named \"{name}\" already exists. Choose a different name."
                                ));
                            } else if self.settings.selected_maps().is_empty() {
                                self.preset_name_error = Some(
                                    "Select at least one map before saving a preset.".to_string(),
                                );
                            } else {
                                let preset = preset_from_settings(&name, &self.settings);
                                match validate_export_preset(&preset) {
                                    Ok(()) => {
                                        self.preset_pending_save = Some(preset);
                                        self.preset_name_error = None;
                                        self.preset_name_input.clear();
                                    }
                                    Err(e) => {
                                        self.preset_name_error = Some(e.one_line());
                                    }
                                }
                            }
                        }
                    });
                }
                if let Some(err) = &self.preset_name_error {
                    ui.add_space(3.0);
                    primer::notice(ui, primer::NoticeKind::Danger, err);
                }
                if let Some((ok, msg)) = &self.preset_message {
                    ui.add_space(3.0);
                    primer::notice(
                        ui,
                        if *ok { primer::NoticeKind::Success } else { primer::NoticeKind::Danger },
                        msg,
                    );
                }
                ui.add_space(6.0);
                primer::thin_rule(ui);
                ui.add_space(3.0);
                egui::Grid::new("export-grid")
                    .num_columns(2)
                    .spacing([12.0, 8.0])
                    .show(ui, |ui| {
                        ui.label(RichText::new("Destination").small().color(p.fg_muted));
                        ui.horizontal(|ui| {
                            if primer::text_edit(ui, &mut self.out_dir_text, "export folder", 310.0)
                                .changed()
                            {
                                let trimmed = self.out_dir_text.trim();
                                if !trimmed.is_empty() {
                                    self.settings.out_dir = PathBuf::from(trimmed);
                                }
                            }
                            if primer::small_button_icon(ui, "Browse...", "file-directory-16")
                                .clicked()
                            {
                                if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                    self.settings.out_dir = dir;
                                    self.out_dir_text = self.settings.out_dir.display().to_string();
                                }
                            }
                        });
                        ui.end_row();

                        ui.label(RichText::new("Target").small().color(p.fg_muted));
                        egui::ComboBox::from_id_salt("export-target")
                            .selected_text(self.settings.target.as_str())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for t in [
                                    ExportTarget::Unity,
                                    ExportTarget::Unreal,
                                    ExportTarget::Gltf,
                                    ExportTarget::Usd,
                                    ExportTarget::Generic,
                                ] {
                                    ui.selectable_value(&mut self.settings.target, t, t.as_str());
                                }
                            });
                        ui.end_row();

                        ui.label(RichText::new("Format").small().color(p.fg_muted));
                        egui::ComboBox::from_id_salt("export-format")
                            .selected_text(self.settings.format.as_str())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for f in [
                                    ImageFormat::Png8,
                                    ImageFormat::Png16,
                                    ImageFormat::ExrHalf,
                                    ImageFormat::ExrFloat,
                                    ImageFormat::Tiff8,
                                    ImageFormat::Tiff16,
                                ] {
                                    ui.selectable_value(&mut self.settings.format, f, f.as_str());
                                }
                            });
                        ui.end_row();

                        ui.label(RichText::new("Colour space").small().color(p.fg_muted));
                        egui::ComboBox::from_id_salt("export-color-space")
                            .selected_text(self.settings.color_space.as_str())
                            .width(180.0)
                            .show_ui(ui, |ui| {
                                for c in [
                                    ColorSpaceMode::Auto,
                                    ColorSpaceMode::Linear,
                                    ColorSpaceMode::Srgb,
                                ] {
                                    ui.selectable_value(
                                        &mut self.settings.color_space,
                                        c,
                                        c.as_str(),
                                    );
                                }
                            });
                        ui.end_row();

                        ui.label(RichText::new("Map size").small().color(p.fg_muted));
                        ui.horizontal(|ui| {
                            ui.add(
                                egui::DragValue::new(&mut self.settings.size)
                                    .range(64..=4096)
                                    .speed(8),
                            );
                            primer::caption(ui, "px (square, 64-4096)");
                        });
                        ui.end_row();

                        ui.label(RichText::new("Normal map").small().color(p.fg_muted));
                        ui.horizontal(|ui| {
                            ui.radio_value(
                                &mut self.settings.convention,
                                NormalConvention::OpenGl,
                                "OpenGL",
                            );
                            ui.radio_value(
                                &mut self.settings.convention,
                                NormalConvention::DirectX,
                                "DirectX",
                            );
                            primer::caption(ui, "(engine targets set their convention)");
                        });
                        ui.end_row();

                        ui.label(RichText::new("Material").small().color(p.fg_muted));
                        ui.vertical(|ui| {
                            primer::toggle(
                                ui,
                                &mut self.settings.material,
                                "Write portable material (glTF .gltf / USD .usda)",
                            );
                            ui.add_enabled_ui(self.settings.target == ExportTarget::Gltf, |ui| {
                                primer::toggle(
                                    ui,
                                    &mut self.settings.glb,
                                    "Embed maps + swatch in a .glb (glTF target, PNG)",
                                );
                            });
                        });
                        ui.end_row();

                        ui.label(RichText::new("Previews").small().color(p.fg_muted));
                        ui.horizontal(|ui| {
                            primer::toggle(
                                ui,
                                &mut self.settings.previews,
                                "Write tiled + lit previews",
                            );
                            ui.add_enabled_ui(self.settings.previews, |ui| {
                                primer::caption(ui, "lit size");
                                ui.add(
                                    egui::DragValue::new(&mut self.settings.preview_size)
                                        .range(64..=2048)
                                        .speed(8),
                                );
                            });
                        });
                        ui.end_row();
                    });

                ui.add_space(8.0);
                primer::thin_rule(ui);
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    primer::subheading(ui, "Maps");
                    if primer::small_button(ui, "All").clicked() {
                        self.settings.maps = MAP_KEYS.iter().map(|s| s.to_string()).collect();
                    }
                    if primer::small_button(ui, "None").clicked() {
                        self.settings.maps.clear();
                    }
                });
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    for key in MAP_KEYS {
                        let mut on = self.settings.maps.iter().any(|m| m == key);
                        if primer::toggle(ui, &mut on, key) {
                            if on {
                                self.settings.maps.push(key.to_string());
                            } else {
                                self.settings.maps.retain(|m| m != key);
                            }
                        }
                    }
                });

                ui.add_space(8.0);
                primer::subheading(ui, "Files to write");
                ui.add_space(4.0);
                let planned = planned_files(project, &self.settings);
                if planned.is_empty() {
                    primer::notice(ui, primer::NoticeKind::Warning, "Select at least one map.");
                } else {
                    primer::card(ui).show(ui, |ui| {
                        egui::ScrollArea::vertical()
                            .max_height(112.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for f in &planned {
                                    ui.label(
                                        RichText::new(f).monospace().small().color(p.fg_muted),
                                    );
                                }
                            });
                    });
                }

                ui.add_space(8.0);
                primer::thin_rule(ui);
                ui.add_space(8.0);
                let mut cancel_clicked = false;
                if let Some(worker) = &self.worker {
                    ui.add_space(8.0);
                    let fraction = if worker.total == 0 {
                        0.05
                    } else {
                        (worker.done as f32 / worker.total as f32).clamp(0.0, 1.0)
                    };
                    ui.horizontal_wrapped(|ui| {
                        primer::badge(
                            ui,
                            &format!("{} {} px", worker.label, worker.size),
                            p.fg_accent,
                            p.bg_accent_muted,
                        );
                        primer::caption(
                            ui,
                            format!(
                                "background worker · waves {}/{} · {:.1} s",
                                worker.done,
                                worker.total,
                                worker.elapsed_ms / 1000.0
                            ),
                        );
                        primer::progress_bar(ui, fraction, 180.0);
                        if !worker.cancel_requested {
                            if primer::small_button_icon(ui, "Cancel", "stop-16").clicked() {
                                cancel_clicked = true;
                            }
                        } else {
                            primer::caption(ui, "cancelling...");
                        }
                    });
                }
                if cancel_clicked {
                    if let Some(worker) = &mut self.worker {
                        worker.cancel.store(true, Ordering::Relaxed);
                        worker.cancel_requested = true;
                    }
                }
                let busy = self.worker.is_some();
                ui.horizontal(|ui| {
                    let export_clicked = ui
                        .add_enabled_ui(!busy, |ui| {
                            primer::primary_button(ui, "Export", Some("upload-16")).clicked()
                        })
                        .inner;
                    if export_clicked {
                        self.last_result = None;
                        self.quick_result = None;
                        self.start_job(ctx, project, ExportJob::Maps(self.settings.clone()));
                        exported = false;
                    }
                    if primer::button(ui, "Close").clicked() {
                        self.show = false;
                    }
                });
                if let Some(msg) = &self.cancelled_message {
                    ui.add_space(6.0);
                    primer::notice(ui, primer::NoticeKind::Warning, msg);
                }

                if let Some(result) = &self.last_result {
                    ui.add_space(8.0);
                    match result {
                        Ok(summary) => {
                            primer::notice(ui, primer::NoticeKind::Success, &summary.one_line());
                            ui.add_space(4.0);
                            for f in &summary.files {
                                ui.label(
                                    RichText::new(format!("  {f}"))
                                        .monospace()
                                        .small()
                                        .color(p.fg_muted),
                                );
                            }
                            if summary.software {
                                ui.add_space(4.0);
                                primer::notice(
                                    ui,
                                    primer::NoticeKind::Warning,
                                    "The lit preview used a software rasteriser (no hardware GPU).",
                                );
                            }
                        }
                        Err(e) => {
                            primer::notice(ui, primer::NoticeKind::Danger, &e.one_line());
                        }
                    }
                }
                    });
                });
            });
        if !open {
            self.show = false;
        }
        exported
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use glaze_core::presets::starter_project;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("glaze-app-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn export_preset_settings_round_trip_and_validation() {
        let project = starter_project("App Preset", 64);
        let mut settings = ExportSettings::for_project(&project);
        settings.target = ExportTarget::Unreal;
        settings.format = ImageFormat::Png16;
        settings.size = 1024;
        settings.convention = NormalConvention::DirectX;
        settings.maps = vec!["orm".into(), "basecolor".into(), "normal".into()];
        let preset = preset_from_settings("  Unreal 1K 16-bit  ", &settings);
        assert_eq!(preset.name, "Unreal 1K 16-bit");
        assert_eq!(preset.bit_depth, 16);
        assert_eq!(preset.format, "png16");
        assert_eq!(preset.normal_convention, "directx");
        assert_eq!(preset.maps, vec!["basecolor", "normal", "orm"]);
        validate_export_preset(&preset).unwrap();

        let mut applied = ExportSettings::for_project(&project);
        applied.out_dir = PathBuf::from("keep/me");
        applied.previews = false;
        apply_preset_to_settings(&mut applied, &preset);
        assert_eq!(applied.target, ExportTarget::Unreal);
        assert_eq!(applied.format, ImageFormat::Png16);
        assert_eq!(applied.size, 1024);
        assert_eq!(applied.convention, NormalConvention::DirectX);
        assert_eq!(applied.selected_maps(), vec!["basecolor", "normal", "orm"]);
        assert_eq!(applied.out_dir, PathBuf::from("keep/me"));
        assert!(!applied.previews);

        let mut bad = preset.clone();
        bad.bit_depth = 8;
        assert!(validate_export_preset(&bad).is_err(), "bit depth must match format");
        let mut bad = preset.clone();
        bad.maps.clear();
        assert!(validate_export_preset(&bad).is_err(), "maps must not be empty");
        let mut bad = preset.clone();
        bad.size = 32;
        assert!(validate_export_preset(&bad).is_err(), "size must be 64..=4096");
        let mut bad = preset.clone();
        bad.normal_convention = "y-up".to_string();
        assert!(validate_export_preset(&bad).is_err());
    }

    #[test]
    fn export_runner_uses_target_options_and_previews_planned_files() {
        let project = starter_project("App Export", 64);
        let dir = temp_dir("export");
        let settings = ExportSettings {
            out_dir: dir.clone(),
            size: 64,
            target: ExportTarget::Unreal,
            format: ImageFormat::Png16,
            color_space: ColorSpaceMode::Auto,
            material: false,
            glb: false,
            convention: NormalConvention::OpenGl,
            maps: vec!["height".into(), "normal".into(), "basecolor".into()],
            previews: false,
            preview_size: 128,
            eval_device: EvalDevice::Auto,
        };
        let planned = planned_files(&project, &settings);
        let summary = run_export(&project, &settings).expect("export succeeds");
        assert!(summary.lit_preview.is_none());
        for name in [
            "T_App_Export_BC.png",
            "T_App_Export_N.png",
            "T_App_Export_H.png",
            "manifest.json",
        ] {
            assert!(dir.join(name).is_file(), "missing {name}");
        }
        for name in [
            "T_App_Export_ORM.png",
            "preview_tiled.png",
            "preview_lit.png",
        ] {
            assert!(!dir.join(name).exists(), "{name} should not be written");
        }
        assert_eq!(planned, summary.files);
        let report: interchange::ExportReport =
            serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(report.target, "unreal");
        assert_eq!(report.image_format, "png16");
        assert_eq!(report.normal_convention, "directx");
        assert_eq!(report.files.len(), 3);
        assert_eq!(report.resolution, 64);
        let normal = report.files.iter().find(|f| f.role == "normal").unwrap();
        assert_eq!(normal.file, "T_App_Export_N.png");
        assert_eq!(normal.bit_depth, 16);
        assert_eq!(normal.color_space, "linear");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn quick_preset_and_channel_exports_write_into_subfolders() {
        let project = starter_project("App Quick", 64);
        let dir = temp_dir("quick");
        let preset = run_preset_export(&project, &dir, ExportPreset::Unity, 64).unwrap();
        assert_eq!(preset.preset, "unity");
        assert!(dir
            .join("unity")
            .join("T_App_Quick_BaseColor.png")
            .is_file());
        assert!(dir.join("unity").join("T_App_Quick_Normal.png").is_file());
        assert!(dir
            .join("unity")
            .join("T_App_Quick_MetallicSmoothness.png")
            .is_file());
        assert!(dir.join("unity").join("T_App_Quick_AO.png").is_file());
        let with_mesh =
            run_preset_export_with_mesh(&project, &dir, ExportPreset::Unreal, 64, true).unwrap();
        assert!(with_mesh.mesh.is_some());
        assert!(dir.join("unreal").join("App_Quick.obj").is_file());
        assert!(dir.join("unreal").join("App_Quick.mtl").is_file());
        let manifest = std::fs::read_to_string(dir.join("unreal").join("preset.json")).unwrap();
        assert!(manifest.contains("\"mesh\""));
        let unreal = run_preset_export(&project, &dir, ExportPreset::Unreal, 64).unwrap();
        assert_eq!(unreal.normal_convention, NormalConvention::DirectX);
        assert!(dir.join("unreal").join("T_App_Quick_N.png").is_file());
        assert!(run_preset_export(&project, &dir, ExportPreset::Gltf, 4097)
            .unwrap_err()
            .message
            .contains("outside"));
        let loose =
            run_channel_export(&project, &dir, false, 64, NormalConvention::OpenGl).unwrap();
        assert_eq!(loose.files.len(), 7);
        assert!(dir.join("channels").join("channels.json").is_file());
        let packed =
            run_channel_export(&project, &dir, true, 64, NormalConvention::OpenGl).unwrap();
        assert!(packed.archive.is_some());
        let archive = packed.archive.unwrap();
        let bytes = std::fs::read(dir.join("channels").join(&archive)).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn export_rejects_bad_settings_and_invalid_projects() {
        let project = starter_project("App Export", 64);
        let dir = temp_dir("bad");
        let mut settings = ExportSettings::for_project(&project);
        settings.out_dir = dir.clone();
        settings.maps = vec![];
        assert!(run_export(&project, &settings)
            .unwrap_err()
            .message
            .contains("at least one map"));
        settings.maps = vec!["nope".into()];
        assert!(run_export(&project, &settings)
            .unwrap_err()
            .message
            .contains("unknown map"));
        settings.maps = vec!["height".into()];
        settings.size = 32;
        assert!(run_export(&project, &settings)
            .unwrap_err()
            .message
            .contains("outside"));
        settings.size = 64;
        let mut invalid = project.clone();
        invalid
            .connections
            .retain(|c| !(c.to_node == "material" && c.to_port == "roughness"));
        let err = run_export(&invalid, &settings).unwrap_err();
        assert!(err.message.contains("missing input 'roughness'"));
        assert_eq!(err.node.as_deref(), Some("material"));
        assert_eq!(err.port.as_deref(), Some("roughness"));
    }

    #[test]
    fn settings_defaults_follow_project_and_canonical_order() {
        let project = starter_project("My Material!", 256);
        let s = ExportSettings::for_project(&project);
        assert_eq!(s.size, 256);
        assert_eq!(s.target, ExportTarget::Unity);
        assert_eq!(s.format, ImageFormat::Png8);
        assert_eq!(s.color_space, ColorSpaceMode::Auto);
        assert!(s.material);
        assert_eq!(s.convention, NormalConvention::OpenGl);
        assert_eq!(s.selected_maps(), MAP_KEYS.to_vec());
        assert_eq!(slug("My Material!"), "My_Material");
    }
}
