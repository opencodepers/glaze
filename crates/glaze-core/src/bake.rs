//! Texture-set baking from a material graph (v2.4.0).
//!
//! The baker evaluates a `.glaze` project at one of the four supported bake
//! sizes (256, 512, 1024 or 2048 px) and writes a texture set with the five
//! standard PBR maps — base colour, normal, roughness, metalness and ambient
//! occlusion — as lossless PNG files and as half-float tiled OpenEXR files
//! (64x64 tile blocks, RLE lossless). A `bake.json` manifest records file
//! sizes, hashes, formats and the measured evaluation and encode times.

use crate::error::{GlazeError, Result};
use crate::eval::{evaluate_auto_with_threads, MaterialMaps};
use crate::export::{fnv1a64, write_bytes, NormalConvention};
use crate::graph::{load_validated, Project};
use crate::interchange::{encode_raster, raster_for_map, ColorSpaceMode, ImageFormat};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Instant;

/// Supported bake resolutions in pixels.
pub const BAKE_SIZES: [usize; 4] = [256, 512, 1024, 2048];

/// Canonical baked map names. `metalness` is the exported name of the core
/// `metallic` map.
pub const BAKE_MAPS: [&str; 5] = ["basecolor", "normal", "roughness", "metalness", "ao"];

/// EXR tile edge in pixels for the tiled EXR files.
pub const EXR_TILE_SIZE: usize = 64;

/// Named bake presets. Each preset selects one of the four bake sizes and
/// writes both PNG and tiled EXR files.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BakePreset {
    /// 256 px draft bake.
    Draft,
    /// 512 px game-resolution bake.
    Game,
    /// 1024 px hero bake.
    Hero,
    /// 2048 px film-resolution bake.
    Film,
}

impl BakePreset {
    /// All presets in ascending resolution order.
    pub const ALL: [BakePreset; 4] = [
        BakePreset::Draft,
        BakePreset::Game,
        BakePreset::Hero,
        BakePreset::Film,
    ];

    /// Parse a preset name or one of the sizes `256`, `512`, `1024`, `2048`.
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "draft" | "256" => Ok(BakePreset::Draft),
            "game" | "512" => Ok(BakePreset::Game),
            "hero" | "1024" => Ok(BakePreset::Hero),
            "film" | "2048" => Ok(BakePreset::Film),
            other => Err(GlazeError::usage(format!(
                "unknown bake preset '{other}': use draft (256), game (512), hero (1024) or film (2048)"
            ))),
        }
    }

    /// Lowercase preset name.
    pub fn as_str(self) -> &'static str {
        match self {
            BakePreset::Draft => "draft",
            BakePreset::Game => "game",
            BakePreset::Hero => "hero",
            BakePreset::Film => "film",
        }
    }

    /// Display label with the size, for example `Hero 1024`.
    pub fn label(self) -> &'static str {
        match self {
            BakePreset::Draft => "Draft 256",
            BakePreset::Game => "Game 512",
            BakePreset::Hero => "Hero 1024",
            BakePreset::Film => "Film 2048",
        }
    }

    /// Resolution in pixels selected by this preset.
    pub fn size(self) -> usize {
        match self {
            BakePreset::Draft => 256,
            BakePreset::Game => 512,
            BakePreset::Hero => 1024,
            BakePreset::Film => 2048,
        }
    }

    /// Preset for a supported bake size.
    pub fn from_size(size: usize) -> Option<Self> {
        match size {
            256 => Some(BakePreset::Draft),
            512 => Some(BakePreset::Game),
            1024 => Some(BakePreset::Hero),
            2048 => Some(BakePreset::Film),
            _ => None,
        }
    }
}

/// File formats written by a bake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BakeFormat {
    /// Lossless 8-bit PNG only.
    Png,
    /// Half-float tiled EXR only.
    Exr,
    /// Both PNG and tiled EXR files.
    Both,
}

impl BakeFormat {
    /// Parse `png`, `exr`, `both` or `png+exr`.
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(BakeFormat::Png),
            "exr" | "exr-half" => Ok(BakeFormat::Exr),
            "both" | "png+exr" | "png-exr" | "all" => Ok(BakeFormat::Both),
            other => Err(GlazeError::usage(format!(
                "unknown bake format '{other}': use png, exr or both"
            ))),
        }
    }

    /// Lowercase format name.
    pub fn as_str(self) -> &'static str {
        match self {
            BakeFormat::Png => "png",
            BakeFormat::Exr => "exr",
            BakeFormat::Both => "png+exr",
        }
    }

    /// True when PNG files are written.
    pub fn writes_png(self) -> bool {
        matches!(self, BakeFormat::Png | BakeFormat::Both)
    }

    /// True when tiled EXR files are written.
    pub fn writes_exr(self) -> bool {
        matches!(self, BakeFormat::Exr | BakeFormat::Both)
    }
}

/// Resolved bake request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakeRequest {
    /// Output resolution in pixels; one of [`BAKE_SIZES`].
    pub size: usize,
    /// File formats to write.
    pub format: BakeFormat,
    /// Normal map convention.
    pub normal_convention: NormalConvention,
    /// Named preset used for this bake, when one was given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

impl BakeRequest {
    /// Resolve a request from optional preset, size, format and normal flags.
    /// The default is a 512 px `both` bake with OpenGL normals.
    pub fn resolve(
        preset: Option<&str>,
        size: Option<usize>,
        format: Option<&str>,
        normal: Option<&str>,
    ) -> Result<Self> {
        let parsed_preset = match preset {
            Some(text) if !text.trim().is_empty() => Some(BakePreset::parse(text)?),
            _ => None,
        };
        let resolved_size = match (size, parsed_preset) {
            (Some(size), _) => size,
            (None, Some(preset)) => preset.size(),
            (None, None) => 512,
        };
        if !BAKE_SIZES.contains(&resolved_size) {
            return Err(GlazeError::usage(format!(
                "bake size {resolved_size} is not supported: use 256, 512, 1024 or 2048"
            )));
        }
        let format = match format {
            Some(text) => BakeFormat::parse(text)?,
            None => BakeFormat::Both,
        };
        let normal_convention = match normal {
            Some(text) => NormalConvention::parse(text)?,
            None => NormalConvention::OpenGl,
        };
        Ok(Self {
            size: resolved_size,
            format,
            normal_convention,
            preset: parsed_preset.map(|p| p.as_str().to_string()),
        })
    }
}

impl Default for BakeRequest {
    fn default() -> Self {
        Self {
            size: 512,
            format: BakeFormat::Both,
            normal_convention: NormalConvention::OpenGl,
            preset: None,
        }
    }
}

/// One file written by a bake.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakeFile {
    /// Canonical map name (`basecolor`, `normal`, `roughness`, `metalness`, `ao`).
    pub map: String,
    /// File name inside the output folder.
    pub file: String,
    /// `png` or `exr`.
    pub format: String,
    /// Channel layout: `rgb` or `gray`.
    pub channels: String,
    /// Colour space of the stored values.
    pub color_space: String,
    /// Bits per sample in memory: 8 for PNG, 16 for half-float EXR.
    pub bit_depth: u8,
    /// Square dimension in pixels.
    pub width: usize,
    pub height: usize,
    /// Real file size in bytes as written.
    pub bytes: u64,
    /// FNV-1a 64-bit fingerprint of the file bytes.
    pub fnv1a64: String,
    /// True for tiled EXR files (64x64 tile blocks).
    #[serde(default)]
    pub tiled: bool,
}

/// Per-map summary in a bake report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BakeMapInfo {
    pub map: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exr: Option<String>,
    pub bytes: u64,
}

/// Result of a bake, also written as `bake.json` in the output folder.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BakeReport {
    pub format: String,
    pub version: u32,
    pub generator: String,
    pub material: String,
    pub resolution: usize,
    pub seed: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    pub image_format: String,
    pub normal_convention: NormalConvention,
    pub exr_tiled: bool,
    pub exr_tile_size: usize,
    pub maps: Vec<String>,
    pub files: Vec<BakeFile>,
    pub maps_info: Vec<BakeMapInfo>,
    /// Sum of the map file bytes (PNG + EXR).
    pub total_bytes: u64,
    /// Size of `bake.json`.
    pub manifest_bytes: u64,
    /// Output folder bytes including the manifest.
    pub output_bytes: u64,
    /// Wall milliseconds spent evaluating the graph.
    pub eval_ms: f64,
    /// Wall milliseconds spent encoding and writing map files.
    pub encode_ms: f64,
    /// Total wall milliseconds for the bake.
    pub total_ms: f64,
    pub notes: String,
}

fn core_map_key(map: &str) -> &str {
    match map {
        "metalness" => "metallic",
        other => other,
    }
}

fn write_bake_files(
    maps: &MaterialMaps,
    out_dir: &Path,
    request: &BakeRequest,
) -> Result<(Vec<BakeFile>, Vec<BakeMapInfo>, f64)> {
    let started = Instant::now();
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let mut files = Vec::new();
    let mut maps_info = Vec::new();
    for map in BAKE_MAPS {
        let key = core_map_key(map);
        let (raster, enc) = raster_for_map(
            maps,
            key,
            request.normal_convention,
            ColorSpaceMode::Auto,
        )?;
        let channels = if raster.channels == 1 { "gray" } else { "rgb" };
        let color_space = enc.as_str();
        let width = raster.width;
        let height = raster.height;
        let mut info = BakeMapInfo {
            map: map.to_string(),
            png: None,
            exr: None,
            bytes: 0,
        };
        if request.format.writes_png() {
            let bytes = encode_raster(&raster, ImageFormat::Png8)?;
            let file = format!("{map}.png");
            write_bytes(&out_dir.join(&file), &bytes)?;
            let size = bytes.len() as u64;
            info.png = Some(file.clone());
            info.bytes += size;
            files.push(BakeFile {
                map: map.to_string(),
                file,
                format: "png".to_string(),
                channels: channels.to_string(),
                color_space: color_space.to_string(),
                bit_depth: 8,
                width,
                height,
                bytes: size,
                fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
                tiled: false,
            });
        }
        if request.format.writes_exr() {
            // The exr crate writes half-float images with FAST_LOSSLESS
            // encoding: 64x64 tile blocks and lossless RLE compression.
            let bytes = encode_raster(&raster, ImageFormat::ExrHalf)?;
            let file = format!("{map}.exr");
            write_bytes(&out_dir.join(&file), &bytes)?;
            let size = bytes.len() as u64;
            info.exr = Some(file.clone());
            info.bytes += size;
            files.push(BakeFile {
                map: map.to_string(),
                file,
                format: "exr".to_string(),
                channels: channels.to_string(),
                color_space: color_space.to_string(),
                bit_depth: 16,
                width,
                height,
                bytes: size,
                fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
                tiled: true,
            });
        }
        maps_info.push(info);
    }
    let encode_ms = started.elapsed().as_secs_f64() * 1000.0;
    Ok((files, maps_info, encode_ms))
}

fn build_report(
    material: &str,
    seed: u64,
    request: &BakeRequest,
    files: Vec<BakeFile>,
    maps_info: Vec<BakeMapInfo>,
    eval_ms: f64,
    encode_ms: f64,
    total_ms: f64,
) -> BakeReport {
    let total_bytes = files.iter().map(|f| f.bytes).sum();
    let mut report = BakeReport {
        format: "glaze-bake".to_string(),
        version: 1,
        generator: format!("glaze {}", env!("CARGO_PKG_VERSION")),
        material: material.to_string(),
        resolution: request.size,
        seed,
        preset: request.preset.clone(),
        image_format: request.format.as_str().to_string(),
        normal_convention: request.normal_convention,
        exr_tiled: true,
        exr_tile_size: EXR_TILE_SIZE,
        maps: BAKE_MAPS.iter().map(|m| m.to_string()).collect(),
        files,
        maps_info,
        total_bytes,
        manifest_bytes: 0,
        output_bytes: total_bytes,
        eval_ms,
        encode_ms,
        total_ms,
        notes: String::new(),
    };
    report.notes = format!(
        "Baked {} maps ({}) at {}x{} from the material graph. PNG files are lossless 8-bit (sRGB base colour, OpenGL/DirectX normal per normal_convention, linear roughness/metalness/AO). EXR files are half-float tiled OpenEXR with {EXR_TILE_SIZE}x{EXR_TILE_SIZE} tile blocks and lossless RLE compression; base colour and AO follow the interchange colour space defaults. Times are wall-clock milliseconds measured on this machine.",
        BAKE_MAPS.len(),
        BAKE_MAPS.join(", "),
        request.size,
        request.size
    );
    report
}

fn write_manifest(out_dir: &Path, report: &mut BakeReport) -> Result<()> {
    let mut manifest_bytes = 0u64;
    for _ in 0..3 {
        if report.manifest_bytes == manifest_bytes && manifest_bytes > 0 {
            break;
        }
        report.manifest_bytes = manifest_bytes;
        report.output_bytes = report.total_bytes + manifest_bytes;
        let json = serde_json::to_string_pretty(&*report)
            .map_err(|e| GlazeError::io(format!("cannot serialize bake manifest: {e}")))?;
        let bytes = format!("{json}\n").into_bytes();
        manifest_bytes = bytes.len() as u64;
        write_bytes(&out_dir.join("bake.json"), &bytes)?;
    }
    report.manifest_bytes = manifest_bytes;
    report.output_bytes = report.total_bytes + manifest_bytes;
    Ok(())
}

/// Bake a texture set from already evaluated material maps. Measures encode
/// time only; [`bake_project`] also measures evaluation time.
pub fn bake_maps(
    maps: &MaterialMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    request: &BakeRequest,
) -> Result<BakeReport> {
    if !BAKE_SIZES.contains(&request.size) {
        return Err(GlazeError::usage(format!(
            "bake size {} is not supported: use 256, 512, 1024 or 2048",
            request.size
        )));
    }
    let started = Instant::now();
    let (files, maps_info, encode_ms) = write_bake_files(maps, out_dir, request)?;
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut report = build_report(
        name, seed, request, files, maps_info, 0.0, encode_ms, total_ms,
    );
    write_manifest(out_dir, &mut report)?;
    Ok(report)
}

/// Evaluate a loaded project at the requested bake size and write the texture
/// set plus `bake.json`. The report records real file sizes and measured
/// evaluation, encode and total wall times.
pub fn bake_project(
    project: &Project,
    out_dir: &Path,
    request: &BakeRequest,
) -> Result<BakeReport> {
    if !BAKE_SIZES.contains(&request.size) {
        return Err(GlazeError::usage(format!(
            "bake size {} is not supported: use 256, 512, 1024 or 2048",
            request.size
        )));
    }
    let started = Instant::now();
    let eval_started = Instant::now();
    let evaluation = evaluate_auto_with_threads(project, Some(request.size), 1)?;
    let eval_ms = eval_started.elapsed().as_secs_f64() * 1000.0;
    let (files, maps_info, encode_ms) = write_bake_files(&evaluation.material, out_dir, request)?;
    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    let mut report = build_report(
        &project.name,
        project.seed,
        request,
        files,
        maps_info,
        eval_ms,
        encode_ms,
        total_ms,
    );
    write_manifest(out_dir, &mut report)?;
    Ok(report)
}

/// Load, validate and bake a `.glaze` project file.
pub fn bake_file(path: &Path, out_dir: &Path, request: &BakeRequest) -> Result<BakeReport> {
    let project = load_validated(path)?;
    bake_project(&project, out_dir, request)
}

/// File names a bake writes for a request, for previews and docs.
pub fn bake_file_names(request: &BakeRequest) -> Vec<String> {
    let mut names = Vec::new();
    for map in BAKE_MAPS {
        if request.format.writes_png() {
            names.push(format!("{map}.png"));
        }
        if request.format.writes_exr() {
            names.push(format!("{map}.exr"));
        }
    }
    names.push("bake.json".to_string());
    names
}
