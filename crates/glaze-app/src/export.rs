//! Export dialog for the editor. It mirrors the CLI export options (size, bit depth,
//! OpenGL/DirectX normals, previews) and adds per-map selection.
//!
//! [`run_export`] is pure filesystem work over a [`Project`] and is unit tested
//! headless; the dialog in [`ExportDialog::ui`] only edits [`ExportSettings`].

use eframe::egui;
use egui::{Color32, RichText};
use glaze_core::error::{GlazeError, Result};
use glaze_core::eval::evaluate;
use glaze_core::export::{self, NormalConvention};
use glaze_core::graph::Project;
use glaze_core::MAP_KEYS;
use std::path::PathBuf;

/// Editor export options. Defaults match the CLI defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportSettings {
    pub out_dir: PathBuf,
    /// Square map size in pixels (64..=4096).
    pub size: u32,
    /// Bit depth for linear data maps: 8 or 16. Base colour is always 8-bit sRGB.
    pub bit_depth: u8,
    pub convention: NormalConvention,
    /// Selected maps, in any order (written in canonical order).
    pub maps: Vec<String>,
    /// Write `preview_tiled.png` and the wgpu lit `preview_lit.png`.
    pub previews: bool,
    /// Lit preview size in pixels.
    pub preview_size: u32,
}

impl ExportSettings {
    /// Defaults for a project: its resolution, all maps, 8-bit, OpenGL, previews on.
    pub fn for_project(project: &Project) -> Self {
        Self {
            out_dir: PathBuf::from(format!("export/{}", slug(&project.name))),
            size: project.resolution.clamp(64, 4096),
            bit_depth: 8,
            convention: NormalConvention::OpenGl,
            maps: MAP_KEYS.iter().map(|s| s.to_string()).collect(),
            previews: true,
            preview_size: 768,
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
}

fn slug(name: &str) -> String {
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
        line
    }
}

/// Run an export: validate, evaluate at the chosen size, write the selected maps and
/// manifest, and render previews when requested.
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
    if settings.bit_depth != 8 && settings.bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "bit depth must be 8 or 16, got {}",
            settings.bit_depth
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
    let maps = settings.selected_maps();
    if maps.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    project.validate_strict()?;
    let started = std::time::Instant::now();
    let ev = evaluate(project, Some(settings.size as usize))?;
    let manifest = export::export_map_set_selected(
        &ev.material,
        &project.name,
        project.seed,
        &settings.out_dir,
        settings.bit_depth,
        settings.convention,
        &maps,
        settings.previews,
    )?;
    let mut files: Vec<String> = manifest.files.iter().map(|f| f.file.clone()).collect();
    let mut lit_preview = None;
    let mut adapter = None;
    let mut software = false;
    if settings.previews {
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
    })
}

/// State of the export dialog window.
#[derive(Debug, Clone)]
pub struct ExportDialog {
    pub show: bool,
    pub settings: ExportSettings,
    pub last_result: Option<Result<ExportSummary>>,
    pub out_dir_text: String,
    initialized_for: Option<String>,
}

impl Default for ExportDialog {
    fn default() -> Self {
        Self {
            show: false,
            settings: ExportSettings::for_project(&Project::empty("Untitled")),
            last_result: None,
            out_dir_text: String::new(),
            initialized_for: None,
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
        }
        self.settings.size = project.resolution.clamp(64, 4096);
        self.last_result = None;
        self.show = true;
    }

    /// Draw the export dialog. Returns true when the project was exported.
    pub fn ui(&mut self, ctx: &egui::Context, project: &Project) -> bool {
        let mut exported = false;
        if !self.show {
            return false;
        }
        let mut open = self.show;
        egui::Window::new("Export map set")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(430.0)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(RichText::new(format!("Project: {}", project.name)).strong());
                ui.add_space(4.0);
                egui::Grid::new("export-grid").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                    ui.label("Output folder");
                    ui.horizontal(|ui| {
                        if ui.add(egui::TextEdit::singleline(&mut self.out_dir_text).desired_width(245.0)).changed() {
                            let trimmed = self.out_dir_text.trim();
                            if !trimmed.is_empty() {
                                self.settings.out_dir = PathBuf::from(trimmed);
                            }
                        }
                        if ui.button("Browse...").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.settings.out_dir = dir;
                                self.out_dir_text = self.settings.out_dir.display().to_string();
                            }
                        }
                    });
                    ui.end_row();

                    ui.label("Map size");
                    ui.horizontal(|ui| {
                        ui.add(egui::DragValue::new(&mut self.settings.size).range(64..=4096).speed(8));
                        ui.label("px (square, 64-4096)");
                    });
                    ui.end_row();

                    ui.label("Data bit depth");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.settings.bit_depth, 8, "8-bit");
                        ui.radio_value(&mut self.settings.bit_depth, 16, "16-bit");
                        ui.label("base colour is always 8-bit");
                    });
                    ui.end_row();

                    ui.label("Normal map");
                    ui.horizontal(|ui| {
                        ui.radio_value(&mut self.settings.convention, NormalConvention::OpenGl, "OpenGL");
                        ui.radio_value(&mut self.settings.convention, NormalConvention::DirectX, "DirectX");
                    });
                    ui.end_row();

                    ui.label("Previews");
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut self.settings.previews, "Write tiled + lit previews");
                        ui.add_enabled_ui(self.settings.previews, |ui| {
                            ui.label("lit size");
                            ui.add(egui::DragValue::new(&mut self.settings.preview_size).range(64..=2048).speed(8));
                        });
                    });
                    ui.end_row();
                });

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Maps").strong());
                    if ui.small_button("All").clicked() {
                        self.settings.maps = MAP_KEYS.iter().map(|s| s.to_string()).collect();
                    }
                    if ui.small_button("None").clicked() {
                        self.settings.maps.clear();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    for key in MAP_KEYS {
                        let mut on = self.settings.maps.iter().any(|m| m == key);
                        if ui.checkbox(&mut on, key).changed() {
                            if on {
                                self.settings.maps.push(key.to_string());
                            } else {
                                self.settings.maps.retain(|m| m != key);
                            }
                        }
                    }
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Export").strong()).clicked() {
                        self.last_result = Some(run_export(project, &self.settings));
                        exported = self.last_result.as_ref().map(|r| r.is_ok()).unwrap_or(false);
                    }
                    if ui.button("Close").clicked() {
                        self.show = false;
                    }
                });

                if let Some(result) = &self.last_result {
                    ui.add_space(4.0);
                    match result {
                        Ok(summary) => {
                            ui.colored_label(Color32::from_rgb(120, 210, 140), summary.one_line());
                            for f in &summary.files {
                                ui.monospace(format!("  {f}"));
                            }
                            if summary.software {
                                ui.label(
                                    RichText::new("Note: the lit preview used a software rasteriser (no hardware GPU).")
                                        .small()
                                        .color(Color32::from_rgb(220, 190, 120)),
                                );
                            }
                        }
                        Err(e) => {
                            ui.colored_label(Color32::from_rgb(240, 100, 100), e.one_line());
                        }
                    }
                }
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
    fn export_runner_matches_cli_options_and_map_selection() {
        let project = starter_project("App Export", 64);
        let dir = temp_dir("export");
        let settings = ExportSettings {
            out_dir: dir.clone(),
            size: 64,
            bit_depth: 16,
            convention: NormalConvention::DirectX,
            maps: vec!["height".into(), "normal".into(), "basecolor".into()],
            previews: false,
            preview_size: 128,
        };
        let summary = run_export(&project, &settings).expect("export succeeds");
        assert!(summary.lit_preview.is_none());
        for name in ["basecolor.png", "height.png", "normal.png", "manifest.json"] {
            assert!(dir.join(name).is_file(), "missing {name}");
        }
        for name in [
            "roughness.png",
            "metallic.png",
            "ao.png",
            "orm.png",
            "preview_tiled.png",
            "preview_lit.png",
        ] {
            assert!(!dir.join(name).exists(), "{name} should not be written");
        }
        let manifest: export::ExportManifest =
            serde_json::from_str(&std::fs::read_to_string(dir.join("manifest.json")).unwrap())
                .unwrap();
        assert_eq!(manifest.normal_convention, NormalConvention::DirectX);
        assert_eq!(manifest.data_bit_depth, 16);
        assert_eq!(manifest.files.len(), 3);
        assert_eq!(manifest.resolution, 64);
        let normal = manifest.files.iter().find(|f| f.name == "normal").unwrap();
        assert_eq!(normal.bit_depth, 16);
        let base = manifest
            .files
            .iter()
            .find(|f| f.name == "basecolor")
            .unwrap();
        assert_eq!(base.bit_depth, 8);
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
        settings.bit_depth = 12;
        assert!(run_export(&project, &settings)
            .unwrap_err()
            .message
            .contains("bit depth"));
        settings.bit_depth = 8;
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
        assert_eq!(s.bit_depth, 8);
        assert_eq!(s.convention, NormalConvention::OpenGl);
        assert_eq!(s.selected_maps(), MAP_KEYS.to_vec());
        assert_eq!(slug("My Material!"), "my_material");
    }
}
