//! Named export presets stored inside a `.glaze` project (format v6, v3.5.0).
//!
//! A preset records target, image format, size, map selection, normal convention
//! and bit depth. Presets are validated strictly and round-trip through the project
//! JSON. `apply_export_preset` runs a real target export with the saved settings.

use crate::error::{GlazeError, Result};
use crate::eval::MAP_KEYS;
use crate::export::NormalConvention;
use crate::graph::Project;
use crate::interchange::{ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// One named export preset saved inside the project document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NamedExportPreset {
    /// Unique display name inside the project.
    pub name: String,
    /// Export target layout: generic, unity, unreal, gltf or usd.
    pub target: String,
    /// Image format: png8, png16, exr-half, exr-float, tiff8 or tiff16.
    pub format: String,
    /// Bit depth of the chosen format (8, 16 or 32 for exr-float).
    pub bit_depth: u8,
    /// Square map size in pixels, 64..=4096.
    pub size: u32,
    /// Selected map keys in canonical order.
    pub maps: Vec<String>,
    /// Normal map green-channel convention: opengl or directx.
    pub normal_convention: String,
}

impl NamedExportPreset {
    pub fn parsed_target(&self) -> Result<ExportTarget> {
        ExportTarget::parse(&self.target)
    }

    pub fn parsed_format(&self) -> Result<ImageFormat> {
        ImageFormat::parse(&self.format)
    }

    pub fn parsed_convention(&self) -> Result<NormalConvention> {
        NormalConvention::parse(&self.normal_convention)
    }
}

/// Validate one named export preset.
pub fn validate_export_preset(preset: &NamedExportPreset) -> Result<()> {
    let name = preset.name.trim();
    if name.is_empty() || name.chars().count() > 60 {
        return Err(GlazeError::validation(
            "export preset name must be 1..=60 characters",
        ));
    }
    if name != preset.name {
        return Err(GlazeError::validation(
            "export preset name must not start or end with whitespace",
        ));
    }
    ExportTarget::parse(&preset.target).map_err(|_| {
        GlazeError::validation(format!(
            "export preset \"{}\": target must be generic, unity, unreal, gltf or usd, got \"{}\"",
            preset.name, preset.target
        ))
    })?;
    let format = ImageFormat::parse(&preset.format).map_err(|_| {
        GlazeError::validation(format!(
            "export preset \"{}\": format must be png8, png16, exr-half, exr-float, tiff8 or tiff16, got \"{}\"",
            preset.name, preset.format
        ))
    })?;
    if format.as_str() != preset.format {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": format must use its canonical name \"{}\"",
            preset.name,
            format.as_str()
        )));
    }
    if preset.bit_depth != format.bits() {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": bit_depth {} does not match format {} ({} bits)",
            preset.name,
            preset.bit_depth,
            format.as_str(),
            format.bits()
        )));
    }
    if !(64..=4096).contains(&preset.size) {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": size must be in 64..=4096, got {}",
            preset.name, preset.size
        )));
    }
    if preset.maps.is_empty() {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": maps must contain at least one map",
            preset.name
        )));
    }
    if preset.maps.len() > MAP_KEYS.len() {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": maps may contain at most {} maps",
            preset.name,
            MAP_KEYS.len()
        )));
    }
    let mut seen = std::collections::BTreeSet::new();
    for m in &preset.maps {
        if !MAP_KEYS.contains(&m.as_str()) {
            return Err(GlazeError::validation(format!(
                "export preset \"{}\": unknown map \"{}\"; choose basecolor, height, normal, roughness, metallic, ao or orm",
                preset.name, m
            )));
        }
        if !seen.insert(m.clone()) {
            return Err(GlazeError::validation(format!(
                "export preset \"{}\": duplicate map \"{}\"",
                preset.name, m
            )));
        }
    }
    NormalConvention::parse(&preset.normal_convention).map_err(|_| {
        GlazeError::validation(format!(
            "export preset \"{}\": normal_convention must be opengl or directx, got \"{}\"",
            preset.name, preset.normal_convention
        ))
    })?;
    if preset.normal_convention != "opengl" && preset.normal_convention != "directx" {
        return Err(GlazeError::validation(format!(
            "export preset \"{}\": normal_convention must use its canonical name opengl or directx",
            preset.name
        )));
    }
    Ok(())
}

/// Validate every preset stored in a project and reject duplicate names.
pub fn validate_export_presets(presets: &[NamedExportPreset]) -> Result<()> {
    let mut seen = std::collections::BTreeSet::new();
    for p in presets {
        validate_export_preset(p)?;
        let key = p.name.to_ascii_lowercase();
        if !seen.insert(key) {
            return Err(GlazeError::validation(format!(
                "duplicate export preset name \"{}\"",
                p.name
            )));
        }
    }
    Ok(())
}

/// List the named export presets stored in a project.
pub fn list_export_presets(project: &Project) -> &[NamedExportPreset] {
    &project.export_presets
}

/// Find one named preset. Missing names return a plain not-found error.
pub fn find_export_preset<'a>(project: &'a Project, name: &str) -> Result<&'a NamedExportPreset> {
    project
        .export_presets
        .iter()
        .find(|p| p.name == name || p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            let available = if project.export_presets.is_empty() {
                "none".to_string()
            } else {
                project
                    .export_presets
                    .iter()
                    .map(|p| p.name.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            GlazeError::not_found(format!(
                "export preset \"{name}\" does not exist (available: {available})"
            ))
        })
}

/// Add or replace a named export preset in the project. Returns the preset index.
pub fn save_export_preset(project: &mut Project, preset: NamedExportPreset) -> Result<usize> {
    validate_export_preset(&preset)?;
    let canonical = ImageFormat::parse(&preset.format)?.as_str().to_string();
    let mut preset = preset;
    preset.format = canonical;
    // Canonical map order, no duplicates (validated above).
    preset.maps = MAP_KEYS
        .iter()
        .filter(|k| preset.maps.iter().any(|m| m == *k))
        .map(|k| k.to_string())
        .collect();
    preset.normal_convention = NormalConvention::parse(&preset.normal_convention)?
        .as_str()
        .to_string();
    preset.target = ExportTarget::parse(&preset.target)?.as_str().to_string();
    if let Some(idx) = project
        .export_presets
        .iter()
        .position(|p| p.name.eq_ignore_ascii_case(&preset.name))
    {
        project.export_presets[idx] = preset;
        Ok(idx)
    } else {
        project.export_presets.push(preset);
        Ok(project.export_presets.len() - 1)
    }
}

/// Remove a named export preset from the project.
pub fn remove_export_preset(project: &mut Project, name: &str) -> Result<NamedExportPreset> {
    let idx = project
        .export_presets
        .iter()
        .position(|p| p.name == name || p.name.eq_ignore_ascii_case(name))
        .ok_or_else(|| {
            GlazeError::not_found(format!(
                "export preset \"{name}\" does not exist in this project"
            ))
        })?;
    Ok(project.export_presets.remove(idx))
}

/// Summary of applying a saved preset as a real export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExportPresetApplyReport {
    pub preset: String,
    pub target: String,
    pub format: String,
    pub bit_depth: u8,
    pub size: u32,
    pub maps: Vec<String>,
    pub normal_convention: String,
    pub out_dir: String,
    pub manifest: String,
    pub files: Vec<String>,
}

/// Apply a named export preset: evaluate at its saved size and run a real target
/// export with its target, format, maps and normal convention.
pub fn apply_export_preset(
    project: &Project,
    name: &str,
    out_dir: &Path,
) -> Result<ExportPresetApplyReport> {
    project.validate_strict()?;
    let preset = find_export_preset(project, name)?;
    validate_export_preset(preset)?;
    let target = preset.parsed_target()?;
    let format = preset.parsed_format()?;
    let convention = preset.parsed_convention()?;
    let selected: Vec<&str> = preset.maps.iter().map(|s| s.as_str()).collect();
    let ev = crate::eval::evaluate_auto(project, Some(preset.size as usize))?;
    let req = ExportRequest {
        target,
        format,
        color_space: ColorSpaceMode::Auto,
        normal_convention: convention,
        selected: &selected,
        material: matches!(target, ExportTarget::Gltf | ExportTarget::Usd),
        glb: false,
    };
    let report = crate::interchange::export_target(
        &ev.material,
        &project.name,
        project.seed,
        out_dir,
        &req,
    )?;
    let mut files: Vec<String> = report.files.iter().map(|f| f.file.clone()).collect();
    if !report.material_file.is_empty() {
        files.push(report.material_file.clone());
    }
    files.push("manifest.json".to_string());
    Ok(ExportPresetApplyReport {
        preset: preset.name.clone(),
        target: target.as_str().to_string(),
        format: format.as_str().to_string(),
        bit_depth: preset.bit_depth,
        size: preset.size,
        maps: preset.maps.clone(),
        normal_convention: convention.as_str().to_string(),
        out_dir: out_dir.display().to_string(),
        manifest: out_dir.join("manifest.json").display().to_string(),
        files,
    })
}
