//! Export interchange: image formats (PNG 8/16, EXR half/float, TIFF), per-map
//! colour-space conversion, engine target layouts and portable material descriptions.
//!
//! The existing [`crate::export::export_map_set`] path is left untouched so v0.4.0
//! 8-bit PNG renders stay byte-identical. New exports go through [`export_target`].

use crate::error::{GlazeError, Result};
use crate::eval::{MaterialMaps, MAP_KEYS};
use crate::export::{fnv1a64, normal_for_convention, write_bytes, NormalConvention};
use crate::stream_maps::StreamedMaps;
use crate::graph::{save_project, Node, Project};
use crate::image::{to_u16, to_u8, Image};
use exr::prelude::Image as ExrImage;
use serde::{Deserialize, Serialize};
use std::io::Cursor;
use std::path::Path;

/// Output image format.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ImageFormat {
    Png8,
    Png16,
    ExrHalf,
    ExrFloat,
    Tiff8,
    Tiff16,
}

impl ImageFormat {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "png" | "png8" => Ok(Self::Png8),
            "png16" => Ok(Self::Png16),
            "exr" | "exr-half" | "half" => Ok(Self::ExrHalf),
            "exr-float" | "float" => Ok(Self::ExrFloat),
            "tiff" | "tif" | "tiff8" => Ok(Self::Tiff8),
            "tiff16" | "tif16" => Ok(Self::Tiff16),
            other => Err(GlazeError::usage(format!(
                "unknown image format '{other}': use png8, png16, exr, exr-half, exr-float, tiff or tiff16"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png8 => "png8",
            Self::Png16 => "png16",
            Self::ExrHalf => "exr-half",
            Self::ExrFloat => "exr-float",
            Self::Tiff8 => "tiff8",
            Self::Tiff16 => "tiff16",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Png8 | Self::Png16 => "png",
            Self::ExrHalf | Self::ExrFloat => "exr",
            Self::Tiff8 | Self::Tiff16 => "tif",
        }
    }

    pub fn bits(self) -> u8 {
        match self {
            Self::Png8 | Self::Tiff8 => 8,
            Self::Png16 | Self::Tiff16 | Self::ExrHalf => 16,
            Self::ExrFloat => 32,
        }
    }

    pub fn sample_type(self) -> &'static str {
        match self {
            Self::Png8 | Self::Png16 | Self::Tiff8 | Self::Tiff16 => "uint",
            Self::ExrHalf => "float16",
            Self::ExrFloat => "float32",
        }
    }
}

/// Colour-space request for exported maps.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorSpaceMode {
    /// Per-map defaults: base colour and AO sRGB; height, normal, roughness, metallic and ORM linear.
    Auto,
    Linear,
    Srgb,
}

impl ColorSpaceMode {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "auto" | "default" => Ok(Self::Auto),
            "linear" => Ok(Self::Linear),
            "srgb" => Ok(Self::Srgb),
            other => Err(GlazeError::usage(format!(
                "unknown colour space '{other}': use auto, linear or srgb"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Linear => "linear",
            Self::Srgb => "srgb",
        }
    }
}

/// Resolved encoding of one exported channel set.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapEncoding {
    Srgb,
    Linear,
}

impl MapEncoding {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::Linear => "linear",
        }
    }
}

/// Default colour encoding for a map key. Glaze's internal base colour is already
/// sRGB-encoded; AO is stored linear and encoded to sRGB on export by default.
pub fn default_encoding(key: &str) -> MapEncoding {
    match key {
        "basecolor" | "ao" => MapEncoding::Srgb,
        _ => MapEncoding::Linear,
    }
}

pub fn resolve_encoding(key: &str, mode: ColorSpaceMode) -> MapEncoding {
    match mode {
        ColorSpaceMode::Auto => default_encoding(key),
        ColorSpaceMode::Linear => MapEncoding::Linear,
        ColorSpaceMode::Srgb => MapEncoding::Srgb,
    }
}

/// Convert one linear 0..1 value to sRGB.
pub fn linear_to_srgb(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    if v >= 1.0 {
        return 1.0;
    }
    if v <= 0.0031308 {
        12.92 * v
    } else {
        1.055 * v.powf(1.0 / 2.4) - 0.055
    }
}

/// Convert one sRGB-encoded 0..1 value to linear.
pub fn srgb_to_linear(v: f32) -> f32 {
    if v <= 0.0 {
        return 0.0;
    }
    if v >= 1.0 {
        return 1.0;
    }
    if v <= 0.04045 {
        v / 12.92
    } else {
        ((v + 0.055) / 1.055).powf(2.4)
    }
}

/// A raster ready for encoding: interleaved f32 samples, 1, 3 or 4 channels.
#[derive(Debug, Clone, PartialEq)]
pub struct Raster {
    pub width: usize,
    pub height: usize,
    pub channels: u8,
    pub data: Vec<f32>,
}

impl Raster {
    pub fn new(width: usize, height: usize, channels: u8, data: Vec<f32>) -> Self {
        Self {
            width,
            height,
            channels,
            data,
        }
    }

    fn sample(&self, x: usize, y: usize, c: usize) -> f32 {
        self.data[(y * self.width + x) * self.channels as usize + c]
    }
}

/// Convert an internal image to a raster in the requested colour encoding.
/// `source_srgb` says whether internal RGB values are already sRGB-encoded.
pub fn image_to_raster(
    image: &Image,
    source_srgb: bool,
    encoding: MapEncoding,
    channels: u8,
) -> Raster {
    let target_srgb = encoding == MapEncoding::Srgb;
    let encode_rgb = |c: [f32; 3]| -> [f32; 3] {
        let mut out = c;
        for v in &mut out {
            if source_srgb && !target_srgb {
                *v = srgb_to_linear(*v);
            } else if !source_srgb && target_srgb {
                *v = linear_to_srgb(*v);
            }
        }
        out
    };
    let n = image.width * image.height;
    let mut data = Vec::with_capacity(n * channels as usize);
    if channels == 1 {
        let gray = if image.color {
            image
                .rgba_data()
                .iter()
                .map(|p| 0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2])
                .collect()
        } else {
            image.gray_data().to_vec()
        };
        let encode_gray = source_srgb && !target_srgb || !source_srgb && target_srgb;
        for v in gray {
            data.push(if encode_gray {
                if target_srgb {
                    linear_to_srgb(v)
                } else {
                    srgb_to_linear(v)
                }
            } else {
                v
            });
        }
        return Raster::new(image.width, image.height, 1, data);
    }
    if image.color {
        for p in image.rgba_data() {
            let rgb = encode_rgb([p[0], p[1], p[2]]);
            data.extend_from_slice(&rgb);
            if channels == 4 {
                data.push(p[3]);
            }
        }
    } else {
        for &g in image.gray_data() {
            let v = if source_srgb && !target_srgb || !source_srgb && target_srgb {
                if target_srgb {
                    linear_to_srgb(g)
                } else {
                    srgb_to_linear(g)
                }
            } else {
                g
            };
            data.extend_from_slice(&[v, v, v]);
            if channels == 4 {
                data.push(1.0);
            }
        }
    }
    Raster::new(image.width, image.height, channels, data)
}

/// Build a packed RGBA raster from image channels. `sources` are `(image, channel_index)`
/// where channel index 0..3 is R,G,B,A on colour images and 0 is gray.
pub fn pack_raster(width: usize, height: usize, sources: [(&Image, usize, f32); 4]) -> Raster {
    let mut data = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            for &(img, ch, inv) in &sources {
                let v = if img.color {
                    img.pixel(x as isize, y as isize)[ch]
                } else {
                    img.pixel(x as isize, y as isize)[0]
                };
                data.push(v * inv);
            }
        }
    }
    Raster::new(width, height, 4, data)
}

fn png_bytes(raster: &Raster, bit_depth: u8) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut out, raster.width as u32, raster.height as u32);
        enc.set_color(match raster.channels {
            1 => png::ColorType::Grayscale,
            3 => png::ColorType::Rgb,
            _ => png::ColorType::Rgba,
        });
        enc.set_depth(if bit_depth == 16 {
            png::BitDepth::Sixteen
        } else {
            png::BitDepth::Eight
        });
        let mut bytes = Vec::with_capacity(
            raster.width
                * raster.height
                * raster.channels as usize
                * if bit_depth == 16 { 2 } else { 1 },
        );
        if bit_depth == 16 {
            for &v in &raster.data {
                bytes.extend_from_slice(&to_u16(v).to_be_bytes());
            }
        } else {
            for &v in &raster.data {
                bytes.push(to_u8(v));
            }
        }
        let mut w = enc
            .write_header()
            .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
        w.write_image_data(&bytes)
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
    }
    Ok(out)
}

fn exr_bytes(raster: &Raster, half: bool) -> Result<Vec<u8>> {
    use exr::prelude::*;
    let w = raster.width;
    let h = raster.height;
    let r = raster.clone();
    let mut buf = Cursor::new(Vec::new());
    let write_res: exr::error::UnitResult = if half {
        match (r.channels, half) {
            (1, _) => {
                let p = SpecificChannels::build()
                    .with_channel::<f16>("Y")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        (f16::from_f32(r.sample(pos.x(), pos.y(), 0)),)
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
            (3, _) => {
                let p = SpecificChannels::build()
                    .with_channel::<f16>("R")
                    .with_channel::<f16>("G")
                    .with_channel::<f16>("B")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        (
                            f16::from_f32(r.sample(pos.x(), pos.y(), 0)),
                            f16::from_f32(r.sample(pos.x(), pos.y(), 1)),
                            f16::from_f32(r.sample(pos.x(), pos.y(), 2)),
                        )
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
            _ => {
                let p = SpecificChannels::build()
                    .with_channel::<f16>("R")
                    .with_channel::<f16>("G")
                    .with_channel::<f16>("B")
                    .with_channel::<f16>("A")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        (
                            f16::from_f32(r.sample(pos.x(), pos.y(), 0)),
                            f16::from_f32(r.sample(pos.x(), pos.y(), 1)),
                            f16::from_f32(r.sample(pos.x(), pos.y(), 2)),
                            f16::from_f32(r.sample(pos.x(), pos.y(), 3)),
                        )
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
        }
    } else {
        match r.channels {
            1 => {
                let p = SpecificChannels::build()
                    .with_channel::<f32>("Y")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        let _ = half;
                        (r.sample(pos.x(), pos.y(), 0),)
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
            3 => {
                let p = SpecificChannels::build()
                    .with_channel::<f32>("R")
                    .with_channel::<f32>("G")
                    .with_channel::<f32>("B")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        (
                            r.sample(pos.x(), pos.y(), 0),
                            r.sample(pos.x(), pos.y(), 1),
                            r.sample(pos.x(), pos.y(), 2),
                        )
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
            _ => {
                let p = SpecificChannels::build()
                    .with_channel::<f32>("R")
                    .with_channel::<f32>("G")
                    .with_channel::<f32>("B")
                    .with_channel::<f32>("A")
                    .with_pixel_fn(move |pos: Vec2<usize>| {
                        (
                            r.sample(pos.x(), pos.y(), 0),
                            r.sample(pos.x(), pos.y(), 1),
                            r.sample(pos.x(), pos.y(), 2),
                            r.sample(pos.x(), pos.y(), 3),
                        )
                    });
                ExrImage::from_channels((w, h), p)
                    .write()
                    .to_buffered(&mut buf)
            }
        }
    };
    write_res.map_err(|e| GlazeError::io(format!("EXR encoding failed: {e}")))?;
    Ok(buf.into_inner())
}

fn tiff_bytes(raster: &Raster, bit16: bool) -> Result<Vec<u8>> {
    use tiff::encoder::colortype as ct;
    use tiff::encoder::{Compression, TiffEncoder};
    let mut buf = Cursor::new(Vec::new());
    let res: std::result::Result<(), tiff::TiffError> = (|| {
        let mut enc = TiffEncoder::new(&mut buf)?;
        let (w, h) = (raster.width as u32, raster.height as u32);
        if bit16 {
            let data: Vec<u16> = raster.data.iter().map(|&v| to_u16(v)).collect();
            match raster.channels {
                1 => enc.write_image::<ct::Gray16>(w, h, &data)?,
                3 => enc.write_image::<ct::RGB16>(w, h, &data)?,
                _ => enc.write_image::<ct::RGBA16>(w, h, &data)?,
            }
        } else {
            let data: Vec<u8> = raster.data.iter().map(|&v| to_u8(v)).collect();
            match raster.channels {
                1 => enc.write_image::<ct::Gray8>(w, h, &data)?,
                3 => enc.write_image::<ct::RGB8>(w, h, &data)?,
                _ => enc.write_image::<ct::RGBA8>(w, h, &data)?,
            }
        }
        let _ = Compression::Uncompressed;
        Ok(())
    })();
    res.map_err(|e| GlazeError::io(format!("TIFF encoding failed: {e}")))?;
    Ok(buf.into_inner())
}

/// Encode a raster in the requested format. Deterministic for equal inputs.
pub fn encode_raster(raster: &Raster, format: ImageFormat) -> Result<Vec<u8>> {
    match format {
        ImageFormat::Png8 => png_bytes(raster, 8),
        ImageFormat::Png16 => png_bytes(raster, 16),
        ImageFormat::ExrHalf => exr_bytes(raster, true),
        ImageFormat::ExrFloat => exr_bytes(raster, false),
        ImageFormat::Tiff8 => tiff_bytes(raster, false),
        ImageFormat::Tiff16 => tiff_bytes(raster, true),
    }
}

/// Build a raster for one canonical map key with colour-space conversion applied.
pub fn raster_for_map(
    maps: &MaterialMaps,
    key: &str,
    convention: NormalConvention,
    mode: ColorSpaceMode,
) -> Result<(Raster, MapEncoding)> {
    let normal = normal_for_convention(maps, convention);
    let (image, source_srgb) = match key {
        "basecolor" => (&maps.base_color, true),
        "height" => (&maps.height, false),
        "normal" => (&normal, false),
        "roughness" => (&maps.roughness, false),
        "metallic" => (&maps.metallic, false),
        "ao" => (&maps.ao, false),
        "orm" => (&maps.orm, false),
        other => {
            return Err(GlazeError::usage(format!(
                "unknown map '{other}'; choose basecolor, height, normal, roughness, metallic, ao or orm"
            )))
        }
    };
    let enc = resolve_encoding(key, mode);
    let channels = if image.color { 3 } else { 1 };
    Ok((image_to_raster(image, source_srgb, enc, channels), enc))
}

/// Export target layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportTarget {
    Generic,
    Unity,
    Unreal,
    Gltf,
    Usd,
}

impl ExportTarget {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "generic" => Ok(Self::Generic),
            "unity" => Ok(Self::Unity),
            "unreal" | "ue" => Ok(Self::Unreal),
            "gltf" => Ok(Self::Gltf),
            "usd" | "usda" => Ok(Self::Usd),
            other => Err(GlazeError::usage(format!(
                "unknown export target '{other}': use generic, unity, unreal, gltf or usd"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Generic => "generic",
            Self::Unity => "unity",
            Self::Unreal => "unreal",
            Self::Gltf => "gltf",
            Self::Usd => "usd",
        }
    }

    /// Normal convention used by the target.
    pub fn normal_convention(self) -> Option<NormalConvention> {
        match self {
            Self::Generic => None,
            Self::Unity | Self::Gltf | Self::Usd => Some(NormalConvention::OpenGl),
            Self::Unreal => Some(NormalConvention::DirectX),
        }
    }
}

/// Request for a target export.
#[derive(Debug, Clone)]
pub struct ExportRequest<'a> {
    pub target: ExportTarget,
    pub format: ImageFormat,
    pub color_space: ColorSpaceMode,
    pub normal_convention: NormalConvention,
    pub selected: &'a [&'a str],
    /// Write the portable material description (glTF JSON or USD usda).
    pub material: bool,
    /// For the glTF target: also write a self-contained `<name>.glb` with embedded
    /// PNG textures and a single material swatch quad.
    pub glb: bool,
}

/// One file written by [`export_target`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportedFile {
    pub role: String,
    pub file: String,
    pub channels: String,
    pub bit_depth: u8,
    pub color_space: String,
    pub width: usize,
    pub height: usize,
    pub fnv1a64: String,
}

/// Manifest written as `manifest.json` by target exports.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportReport {
    pub format: String,
    pub version: u32,
    pub generator: String,
    pub target: String,
    pub material: String,
    pub material_file: String,
    pub resolution: usize,
    pub seed: u64,
    pub normal_convention: String,
    pub color_space: String,
    pub image_format: String,
    pub sample_type: String,
    pub files: Vec<ExportedFile>,
    pub assumptions: Vec<String>,
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.is_empty() && !out.ends_with('_') {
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

struct PendingFile {
    role: String,
    file: String,
    raster: Raster,
    encoding: MapEncoding,
}

fn write_pending(
    out_dir: &Path,
    pending: &PendingFile,
    format: ImageFormat,
) -> Result<ExportedFile> {
    let bytes = encode_raster(&pending.raster, format)?;
    write_bytes(&out_dir.join(&pending.file), &bytes)?;
    Ok(ExportedFile {
        role: pending.role.clone(),
        file: pending.file.clone(),
        channels: match pending.raster.channels {
            1 => "gray".to_string(),
            3 => "rgb".to_string(),
            _ => "rgba".to_string(),
        },
        bit_depth: format.bits(),
        color_space: pending.encoding.as_str().to_string(),
        width: pending.raster.width,
        height: pending.raster.height,
        fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
    })
}

fn append_glb_view(
    bin: &mut Vec<u8>,
    views: &mut Vec<serde_json::Value>,
    bytes: &[u8],
    target: Option<u32>,
) -> usize {
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    let offset = bin.len();
    bin.extend_from_slice(bytes);
    let index = views.len();
    let mut view = serde_json::Map::new();
    view.insert("buffer".into(), serde_json::json!(0));
    view.insert("byteOffset".into(), serde_json::json!(offset));
    view.insert("byteLength".into(), serde_json::json!(bytes.len()));
    if let Some(target) = target {
        view.insert("target".into(), serde_json::json!(target));
    }
    views.push(serde_json::Value::Object(view));
    index
}

/// Write a self-contained binary glTF 2.0 file: embedded PNG maps plus one unit
/// swatch quad that displays the material. Returns the exported-file entry.
fn write_glb_embedded(
    out_dir: &Path,
    stem: &str,
    name: &str,
    files: &[ExportedFile],
    format: ImageFormat,
) -> Result<ExportedFile> {
    if !matches!(format, ImageFormat::Png8 | ImageFormat::Png16) {
        return Err(GlazeError::usage(
            "GLB embedding supports PNG maps only; use png8 or png16 with glb",
        ));
    }
    let mut bin: Vec<u8> = Vec::new();
    let mut views: Vec<serde_json::Value> = Vec::new();

    let indices: [u16; 6] = [0, 1, 2, 0, 2, 3];
    let mut index_bytes = Vec::with_capacity(12);
    for i in indices {
        index_bytes.extend_from_slice(&i.to_le_bytes());
    }
    let positions: [[f32; 3]; 4] = [
        [-0.5, -0.5, 0.0],
        [0.5, -0.5, 0.0],
        [0.5, 0.5, 0.0],
        [-0.5, 0.5, 0.0],
    ];
    let normals: [[f32; 3]; 4] = [[0.0, 0.0, 1.0]; 4];
    let uvs: [[f32; 2]; 4] = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
    let mut pos_bytes = Vec::with_capacity(48);
    for p in positions {
        for v in p {
            pos_bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let mut normal_bytes = Vec::with_capacity(48);
    for n in normals {
        for v in n {
            normal_bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let mut uv_bytes = Vec::with_capacity(32);
    for uv in uvs {
        for v in uv {
            uv_bytes.extend_from_slice(&v.to_le_bytes());
        }
    }
    let index_view = append_glb_view(&mut bin, &mut views, &index_bytes, Some(34963));
    let pos_view = append_glb_view(&mut bin, &mut views, &pos_bytes, Some(34962));
    let normal_view = append_glb_view(&mut bin, &mut views, &normal_bytes, Some(34962));
    let uv_view = append_glb_view(&mut bin, &mut views, &uv_bytes, Some(34962));

    let mut images = Vec::new();
    let mut textures = Vec::new();
    let mut role_texture: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    for f in files {
        if f.role == "glb" {
            continue;
        }
        let bytes = std::fs::read(out_dir.join(&f.file))
            .map_err(|e| GlazeError::io(format!("cannot read '{}' for GLB: {e}", f.file)))?;
        let view = append_glb_view(&mut bin, &mut views, &bytes, None);
        let image_index = images.len();
        images.push(serde_json::json!({
            "name": f.role,
            "mimeType": "image/png",
            "bufferView": view
        }));
        let texture_index = textures.len();
        textures.push(serde_json::json!({"source": image_index, "sampler": 0}));
        role_texture.entry(f.role.clone()).or_insert(texture_index);
    }

    let mut pbr = serde_json::Map::new();
    pbr.insert(
        "baseColorFactor".into(),
        serde_json::json!([1.0, 1.0, 1.0, 1.0]),
    );
    pbr.insert("metallicFactor".into(), serde_json::json!(1.0));
    pbr.insert("roughnessFactor".into(), serde_json::json!(1.0));
    if let Some(&i) = role_texture.get("basecolor") {
        pbr.insert("baseColorTexture".into(), serde_json::json!({"index": i}));
    }
    if let Some(&i) = role_texture.get("orm") {
        pbr.insert(
            "metallicRoughnessTexture".into(),
            serde_json::json!({"index": i}),
        );
    }
    let mut mat = serde_json::Map::new();
    mat.insert("name".into(), serde_json::json!(name));
    mat.insert(
        "pbrMetallicRoughness".into(),
        serde_json::Value::Object(pbr),
    );
    mat.insert("doubleSided".into(), serde_json::json!(true));
    if let Some(&i) = role_texture.get("normal") {
        mat.insert(
            "normalTexture".into(),
            serde_json::json!({"index": i, "scale": 1.0}),
        );
    }
    if let Some(&i) = role_texture.get("orm") {
        mat.insert(
            "occlusionTexture".into(),
            serde_json::json!({"index": i, "strength": 1.0}),
        );
    }
    mat.insert(
        "extras".into(),
        serde_json::json!({
            "glaze": {
                "target": "gltf",
                "normalConvention": "opengl",
                "ormPacking": "R=occlusion,G=roughness,B=metallic",
                "baseColorColorSpace": "srgb",
                "dataColorSpace": "linear",
                "mesh": "single material swatch quad"
            }
        }),
    );

    let mut doc = serde_json::json!({
        "asset": {"version": "2.0", "generator": format!("glaze {}", env!("CARGO_PKG_VERSION"))},
        "scene": 0,
        "scenes": [{"nodes": [0]}],
        "nodes": [{"name": name, "mesh": 0}],
        "meshes": [{
            "name": format!("{stem}_swatch"),
            "primitives": [{
                "attributes": {"POSITION": 1, "NORMAL": 2, "TEXCOORD_0": 3},
                "indices": 0,
                "material": 0,
                "mode": 4
            }]
        }],
        "materials": [mat],
        "textures": textures,
        "images": images,
        "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}],
        "accessors": [
            {"bufferView": index_view, "componentType": 5123, "count": 6, "type": "SCALAR"},
            {"bufferView": pos_view, "componentType": 5126, "count": 4, "type": "VEC3", "min": [-0.5, -0.5, 0.0], "max": [0.5, 0.5, 0.0]},
            {"bufferView": normal_view, "componentType": 5126, "count": 4, "type": "VEC3"},
            {"bufferView": uv_view, "componentType": 5126, "count": 4, "type": "VEC2"}
        ],
        "bufferViews": views
    });
    while !bin.len().is_multiple_of(4) {
        bin.push(0);
    }
    doc["buffers"] = serde_json::json!([{"byteLength": bin.len()}]);
    let mut json = serde_json::to_vec(&doc)
        .map_err(|e| GlazeError::io(format!("cannot serialize GLB JSON: {e}")))?;
    while !json.len().is_multiple_of(4) {
        json.push(b' ');
    }
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let mut glb = Vec::with_capacity(total);
    glb.extend_from_slice(b"glTF");
    glb.extend_from_slice(&2u32.to_le_bytes());
    glb.extend_from_slice(&(total as u32).to_le_bytes());
    glb.extend_from_slice(&(json.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"JSON");
    glb.extend_from_slice(&json);
    glb.extend_from_slice(&(bin.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend_from_slice(&bin);
    let file = format!("{stem}.glb");
    write_bytes(&out_dir.join(&file), &glb)?;
    Ok(ExportedFile {
        role: "glb".to_string(),
        file,
        channels: "binary".to_string(),
        bit_depth: 8,
        color_space: "embedded".to_string(),
        width: 1,
        height: 1,
        fnv1a64: format!("{:016x}", fnv1a64(&glb)),
    })
}

fn selected_has(selected: &[&str], keys: &[&str]) -> bool {
    keys.iter().any(|k| selected.contains(k))
}

fn push_map_file(
    pending: &mut Vec<PendingFile>,
    maps: &MaterialMaps,
    conv: NormalConvention,
    mode: ColorSpaceMode,
    key: &str,
    role: &str,
    file_stem: String,
    ext: &str,
) -> Result<()> {
    let (raster, enc) = raster_for_map(maps, key, conv, mode)?;
    pending.push(PendingFile {
        role: role.to_string(),
        file: format!("{file_stem}.{ext}"),
        raster,
        encoding: enc,
    });
    Ok(())
}

fn push_packed_file(
    pending: &mut Vec<PendingFile>,
    maps: &MaterialMaps,
    file_stem: String,
    ext: &str,
) -> Result<()> {
    let image = maps.packed.as_ref().ok_or_else(|| {
        GlazeError::usage(
            "map 'packed' selected but the project has no enabled channel_pack; enable or add one first",
        )
    })?;
    let rgba = image.to_rgba();
    let mut data = Vec::with_capacity(rgba.width * rgba.height * 4);
    for p in rgba.rgba_data() {
        data.extend_from_slice(&[
            p[0].clamp(0.0, 1.0),
            p[1].clamp(0.0, 1.0),
            p[2].clamp(0.0, 1.0),
            p[3].clamp(0.0, 1.0),
        ]);
    }
    pending.push(PendingFile {
        role: "packed".to_string(),
        file: format!("{file_stem}.{ext}"),
        raster: Raster::new(rgba.width, rgba.height, 4, data),
        encoding: MapEncoding::Linear,
    });
    Ok(())
}

fn is_export_key(key: &str) -> bool {
    MAP_KEYS.contains(&key) || key == "packed"
}

/// Export material maps and (for glTF/USD) a portable material description.
/// Returns the report and writes `manifest.json` in `out_dir`.
pub fn export_target(
    maps: &MaterialMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    req: &ExportRequest,
) -> Result<ExportReport> {
    if req.selected.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    for key in req.selected {
        if !is_export_key(key) {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao, orm or packed"
            )));
        }
    }
    if req.selected.contains(&"packed") && maps.packed.is_none() {
        return Err(GlazeError::usage(
            "map 'packed' selected but the project has no enabled channel_pack; enable or add one first",
        ));
    }
    if req.target == ExportTarget::Gltf
        && req.glb
        && !matches!(req.format, ImageFormat::Png8 | ImageFormat::Png16)
    {
        return Err(GlazeError::usage(
            "GLB embedding supports PNG maps only; use png8 or png16 with --glb",
        ));
    }
    let conv = req
        .target
        .normal_convention()
        .unwrap_or(req.normal_convention);
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let ext = req.format.extension();
    let s = slug(name);
    let mut pending: Vec<PendingFile> = Vec::new();

    match req.target {
        ExportTarget::Generic => {
            for key in MAP_KEYS {
                if req.selected.contains(&key) {
                    push_map_file(
                        &mut pending,
                        maps,
                        conv,
                        req.color_space,
                        key,
                        key,
                        key.to_string(),
                        ext,
                    )?;
                }
            }
        }
        ExportTarget::Unity => {
            if selected_has(req.selected, &["basecolor"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "basecolor",
                    "basecolor",
                    format!("T_{s}_BaseColor"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["normal"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "normal",
                    "normal",
                    format!("T_{s}_Normal"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["height"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "height",
                    "height",
                    format!("T_{s}_Height"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["orm"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "orm",
                    "orm",
                    format!("T_{s}_ORM"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao"]) {
                let (_, enc) = raster_for_map(maps, "roughness", conv, req.color_space)?;
                let mask = pack_raster(
                    maps.ao.width,
                    maps.ao.height,
                    [
                        (&maps.metallic, 0, 1.0),
                        (&maps.ao, 0, 1.0),
                        (&maps.ao, 0, 0.0),
                        (&maps.roughness, 0, 1.0),
                    ],
                );
                let mut mask = mask;
                for i in (0..mask.data.len()).step_by(4) {
                    mask.data[i + 3] = 1.0 - mask.data[i + 3];
                }
                pending.push(PendingFile {
                    role: "mask".to_string(),
                    file: format!("T_{s}_MaskMap.{ext}"),
                    raster: mask,
                    encoding: enc,
                });
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    let cap = format!("{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
                    push_map_file(
                        &mut pending,
                        maps,
                        conv,
                        req.color_space,
                        key,
                        key,
                        format!("T_{s}_{cap}"),
                        ext,
                    )?;
                }
            }
        }
        ExportTarget::Unreal => {
            if selected_has(req.selected, &["basecolor"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "basecolor",
                    "basecolor",
                    format!("T_{s}_BC"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["normal"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "normal",
                    "normal",
                    format!("T_{s}_N"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["height"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "height",
                    "height",
                    format!("T_{s}_H"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao", "orm"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "orm",
                    "orm",
                    format!("T_{s}_ORM"),
                    ext,
                )?;
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    let cap = format!("{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
                    push_map_file(
                        &mut pending,
                        maps,
                        conv,
                        req.color_space,
                        key,
                        key,
                        format!("T_{s}_{cap}"),
                        ext,
                    )?;
                }
            }
        }
        ExportTarget::Gltf => {
            if selected_has(req.selected, &["basecolor"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "basecolor",
                    "basecolor",
                    format!("{s}_baseColor"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["normal"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "normal",
                    "normal",
                    format!("{s}_normal"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["height"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "height",
                    "height",
                    format!("{s}_height"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao", "orm"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "orm",
                    "orm",
                    format!("{s}_orm"),
                    ext,
                )?;
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    push_map_file(
                        &mut pending,
                        maps,
                        conv,
                        req.color_space,
                        key,
                        key,
                        format!("{s}_{key}"),
                        ext,
                    )?;
                }
            }
        }
        ExportTarget::Usd => {
            if selected_has(req.selected, &["basecolor"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "basecolor",
                    "basecolor",
                    format!("{s}_baseColor"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["normal"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "normal",
                    "normal",
                    format!("{s}_normal"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["height"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "height",
                    "height",
                    format!("{s}_height"),
                    ext,
                )?;
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao", "orm"]) {
                push_map_file(
                    &mut pending,
                    maps,
                    conv,
                    req.color_space,
                    "orm",
                    "orm",
                    format!("{s}_orm"),
                    ext,
                )?;
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    push_map_file(
                        &mut pending,
                        maps,
                        conv,
                        req.color_space,
                        key,
                        key,
                        format!("{s}_{key}"),
                        ext,
                    )?;
                }
            }
        }
    }

    if req.selected.contains(&"packed") {
        let stem = match req.target {
            ExportTarget::Generic => "packed".to_string(),
            ExportTarget::Unity => format!("T_{s}_Packed"),
            ExportTarget::Unreal => format!("T_{s}_Packed"),
            ExportTarget::Gltf | ExportTarget::Usd => format!("{s}_packed"),
        };
        push_packed_file(&mut pending, maps, stem, ext)?;
    }

    let mut files = Vec::new();
    for p in &pending {
        files.push(write_pending(out_dir, p, req.format)?);
    }
    let find_file = |role: &str| -> Option<String> {
        files
            .iter()
            .find(|f| f.role == role)
            .map(|f| f.file.clone())
    };

    let material_file = match req.target {
        ExportTarget::Gltf => {
            let file = format!("{s}.gltf");
            if req.material {
                let mut textures = Vec::new();
                let mut images_json = Vec::new();
                for f in &files {
                    if f.file.ends_with(".gltf") {
                        continue;
                    }
                    let idx = textures.len();
                    images_json.push(serde_json::json!({"uri": f.file}));
                    textures.push(serde_json::json!({"source": idx, "sampler": 0}));
                }
                let mut pbr = serde_json::Map::new();
                pbr.insert(
                    "baseColorFactor".into(),
                    serde_json::json!([1.0, 1.0, 1.0, 1.0]),
                );
                pbr.insert("metallicFactor".into(), serde_json::json!(1.0));
                pbr.insert("roughnessFactor".into(), serde_json::json!(1.0));
                if let Some(f) = find_file("basecolor") {
                    if let Some(i) = files.iter().position(|x| x.file == f) {
                        pbr.insert("baseColorTexture".into(), serde_json::json!({"index": i}));
                    }
                }
                if let Some(f) = find_file("orm") {
                    if let Some(i) = files.iter().position(|x| x.file == f) {
                        pbr.insert(
                            "metallicRoughnessTexture".into(),
                            serde_json::json!({"index": i}),
                        );
                    }
                }
                let mut mat = serde_json::Map::new();
                mat.insert("name".into(), serde_json::json!(name));
                mat.insert(
                    "pbrMetallicRoughness".into(),
                    serde_json::Value::Object(pbr),
                );
                if let Some(f) = find_file("normal") {
                    if let Some(i) = files.iter().position(|x| x.file == f) {
                        mat.insert(
                            "normalTexture".into(),
                            serde_json::json!({"index": i, "scale": 1.0}),
                        );
                    }
                }
                if let Some(f) = find_file("orm") {
                    if let Some(i) = files.iter().position(|x| x.file == f) {
                        mat.insert(
                            "occlusionTexture".into(),
                            serde_json::json!({"index": i, "strength": 1.0}),
                        );
                    }
                }
                mat.insert(
                    "extras".into(),
                    serde_json::json!({
                        "glaze": {
                            "target": "gltf",
                            "normalConvention": "opengl",
                            "ormPacking": "R=occlusion,G=roughness,B=metallic",
                            "baseColorColorSpace": "srgb",
                            "dataColorSpace": "linear",
                            "occlusion": "R channel of the ORM texture"
                        }
                    }),
                );
                let doc = serde_json::json!({
                    "asset": {"version": "2.0", "generator": format!("glaze {}", env!("CARGO_PKG_VERSION"))},
                    "scene": 0,
                    "scenes": [{"nodes": [0]}],
                    "nodes": [{"name": name}],
                    "materials": [mat],
                    "textures": textures,
                    "images": images_json,
                    "samplers": [{"magFilter": 9729, "minFilter": 9987, "wrapS": 10497, "wrapT": 10497}]
                });
                let text = serde_json::to_string_pretty(&doc)
                    .map_err(|e| GlazeError::io(format!("cannot serialize glTF: {e}")))?;
                write_bytes(&out_dir.join(&file), text.as_bytes())?;
            }
            if req.material {
                file
            } else {
                String::new()
            }
        }
        ExportTarget::Usd => {
            let file = format!("{s}.usda");
            let mut t = String::new();
            t.push_str("#usda 1.0\n(\n    defaultPrim = \"Material\"\n    metersPerUnit = 1\n    upAxis = \"Y\"\n)\n\n");
            t.push_str(&format!(
                "def Material \"{}\"\n{{\n",
                name.replace('"', "_")
            ));
            t.push_str("    def Shader \"PreviewSurface\"\n    {\n        uniform token info:id = \"UsdPreviewSurface\"\n");
            t.push_str("        color3f inputs:diffuseColor = (1, 1, 1)\n        float inputs:roughness = 1\n        float inputs:metallic = 0\n        float inputs:occlusion = 1\n        int inputs:useSpecularWorkflow = 0\n");
            let tex = |t: &mut String, shader: &str, input: &str, file: &str, cs: &str| {
                t.push_str(&format!(
                    "        def Shader \"{shader}\"\n        {{\n            uniform token info:id = \"UsdUVTexture\"\n            asset inputs:file = @{file}@\n            string inputs:sourceColorSpace = \"{cs}\"\n            float2 inputs:st.connect = </Material/PreviewSurface/uvReader.outputs:result>\n            token outputs:rgb\n        }}\n"
                ));
                let _ = input;
            };
            t.push_str("        def Shader \"uvReader\"\n        {\n            uniform token info:id = \"UsdPrimvarReader_float2\"\n            token inputs:varname = \"st\"\n            float2 outputs:result\n        }\n");
            let mut connect = |input: &str, shader: &str, out: &str| {
                t.push_str(&format!(
                    "        {input}.connect = </Material/PreviewSurface/{shader}.outputs:{out}>\n"
                ));
            };
            let _ = &mut connect;
            if let Some(f) = find_file("basecolor") {
                tex(&mut t, "baseColorTexture", "diffuseColor", &f, "sRGB");
                t.push_str("        color3f inputs:diffuseColor.connect = </Material/PreviewSurface/baseColorTexture.outputs:rgb>\n");
            }
            if let Some(f) = find_file("normal") {
                tex(&mut t, "normalTexture", "normal", &f, "raw");
                t.push_str("        normal3f inputs:normal.connect = </Material/PreviewSurface/normalTexture.outputs:rgb>\n");
            }
            if let Some(f) = find_file("orm") {
                tex(&mut t, "ormTexture", "occlusion", &f, "raw");
                t.push_str("        float inputs:occlusion.connect = </Material/PreviewSurface/ormTexture.outputs:r>\n");
                t.push_str("        float inputs:roughness.connect = </Material/PreviewSurface/ormTexture.outputs:g>\n");
                t.push_str("        float inputs:metallic.connect = </Material/PreviewSurface/ormTexture.outputs:b>\n");
            }
            if let Some(f) = find_file("height") {
                tex(&mut t, "heightTexture", "height", &f, "raw");
            }
            for (role, shader, input, out, cs) in [
                ("roughness", "roughTexture", "roughness", "r", "raw"),
                ("metallic", "metalTexture", "metallic", "r", "raw"),
                ("ao", "aoTexture", "occlusion", "r", "raw"),
            ] {
                if let Some(f) = find_file(role) {
                    tex(&mut t, shader, input, &f, cs);
                    t.push_str(&format!(
                        "        float inputs:{input}.connect = </Material/PreviewSurface/{shader}.outputs:{out}>\n"
                    ));
                }
            }
            t.push_str("    }\n}\n\n# Glaze material description: ");
            t.push_str(name);
            t.push('\n');
            write_bytes(&out_dir.join(&file), t.as_bytes())?;
            file
        }
        ExportTarget::Generic | ExportTarget::Unity | ExportTarget::Unreal => String::new(),
    };

    let mut assumptions = target_assumptions(req.target, req.format, req.color_space);
    if req.target == ExportTarget::Gltf && req.glb {
        let glb = write_glb_embedded(out_dir, &s, name, &files, req.format)?;
        let summary = format!(
            "{} embeds the exported PNG maps and one material swatch quad ({:.1} KiB); base colour, normal and ORM are wired to the material.",
            glb.file,
            std::fs::metadata(out_dir.join(&glb.file))
                .map(|m| m.len() as f64 / 1024.0)
                .unwrap_or(0.0)
        );
        files.push(glb);
        assumptions.push(summary);
    }
    let report = ExportReport {
        format: "glaze-export".to_string(),
        version: 1,
        generator: format!("glaze {}", env!("CARGO_PKG_VERSION")),
        target: req.target.as_str().to_string(),
        material: name.to_string(),
        material_file: material_file.clone(),
        resolution: maps.base_color.width,
        seed,
        normal_convention: conv.as_str().to_string(),
        color_space: req.color_space.as_str().to_string(),
        image_format: req.format.as_str().to_string(),
        sample_type: req.format.sample_type().to_string(),
        files,
        assumptions,
    };
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize export manifest: {e}")))?;
    write_bytes(&out_dir.join("manifest.json"), json.as_bytes())?;
    Ok(report)
}

/// True when [`export_target_streamed`] can write this request directly from
/// streamed map rows (generic target, PNG 8/16-bit). Other targets and formats
/// use the in-memory target writer.
pub fn can_stream_target(req: &ExportRequest) -> bool {
    req.target == ExportTarget::Generic
        && matches!(req.format, ImageFormat::Png8 | ImageFormat::Png16)
        && !req.glb
        && req.selected.iter().all(|k| MAP_KEYS.contains(k) || *k == "packed")
}

fn stream_convert(v: f32, source_srgb: bool, target_srgb: bool) -> f32 {
    if source_srgb && !target_srgb {
        srgb_to_linear(v)
    } else if !source_srgb && target_srgb {
        linear_to_srgb(v)
    } else {
        v
    }
}

/// Generic-target PNG export streamed row by row from a v2.9.0 plan. No whole
/// final map or PNG byte buffer exists; output bytes match [`export_target`].
pub fn export_target_streamed(
    maps: &StreamedMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    req: &ExportRequest,
) -> Result<Option<ExportReport>> {
    if !can_stream_target(req) {
        return Ok(None);
    }
    if req.selected.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    for key in req.selected {
        if !is_export_key(key) {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao, orm or packed"
            )));
        }
    }
    if req.selected.contains(&"packed") && maps.channel_pack.is_none() {
        return Err(GlazeError::usage(
            "map 'packed' selected but the project has no enabled channel_pack; enable or add one first",
        ));
    }
    let conv = req.normal_convention;
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let depth = req.format.bits();
    let ext = req.format.extension();
    let mut files = Vec::new();
    for key in MAP_KEYS {
        if !req.selected.contains(&key) {
            continue;
        }
        let enc = resolve_encoding(key, req.color_space);
        let target_srgb = enc == MapEncoding::Srgb;
        let source_srgb = key == "basecolor";
        let row_color = maps.map_row(key, 0)?.color;
        let color_type = if row_color {
            png::ColorType::Rgb
        } else {
            png::ColorType::Grayscale
        };
        let file = format!("{key}.{ext}");
        let path = out_dir.join(&file);
        let hash = crate::export::write_streamed_png_rows(
            &path,
            maps.width,
            maps.height,
            color_type,
            depth,
            |y, out| {
                let mut row = maps.map_row(key, y)?;
                if key == "normal" && conv == NormalConvention::DirectX {
                    for p in &mut row.pixels {
                        p[1] = 1.0 - p[1];
                    }
                }
                if row_color {
                    for p in &row.pixels {
                        for c in 0..3 {
                            let v = stream_convert(p[c], source_srgb, target_srgb);
                            if depth == 16 {
                                out.extend_from_slice(&to_u16(v).to_be_bytes());
                            } else {
                                out.push(to_u8(v));
                            }
                        }
                    }
                } else {
                    for p in &row.pixels {
                        let v = stream_convert(p[0], source_srgb, target_srgb);
                        if depth == 16 {
                            out.extend_from_slice(&to_u16(v).to_be_bytes());
                        } else {
                            out.push(to_u8(v));
                        }
                    }
                }
                Ok(())
            },
        )?;
        files.push(ExportedFile {
            role: key.to_string(),
            file,
            channels: if row_color { "rgb" } else { "gray" }.to_string(),
            bit_depth: depth,
            color_space: enc.as_str().to_string(),
            width: maps.width,
            height: maps.height,
            fnv1a64: format!("{hash:016x}"),
        });
    }
    if req.selected.contains(&"packed") {
        let pack = maps.channel_pack.as_ref().unwrap();
        let file = format!("packed.{ext}");
        let path = out_dir.join(&file);
        let hash = crate::export::write_streamed_png_rows(
            &path,
            maps.width,
            maps.height,
            png::ColorType::Rgba,
            depth,
            |y, out| {
                let row = maps.packed_row(y, pack.bit_depth)?;
                for p in &row.pixels {
                    for c in 0..4 {
                        if depth == 16 {
                            out.extend_from_slice(&to_u16(p[c]).to_be_bytes());
                        } else {
                            out.push(to_u8(p[c]));
                        }
                    }
                }
                Ok(())
            },
        )?;
        files.push(ExportedFile {
            role: "packed".to_string(),
            file,
            channels: "rgba".to_string(),
            bit_depth: depth,
            color_space: MapEncoding::Linear.as_str().to_string(),
            width: maps.width,
            height: maps.height,
            fnv1a64: format!("{hash:016x}"),
        });
    }
    let report = ExportReport {
        format: "glaze-export".to_string(),
        version: 1,
        generator: format!("glaze {}", env!("CARGO_PKG_VERSION")),
        target: req.target.as_str().to_string(),
        material: name.to_string(),
        material_file: String::new(),
        resolution: maps.width,
        seed,
        normal_convention: conv.as_str().to_string(),
        color_space: req.color_space.as_str().to_string(),
        image_format: req.format.as_str().to_string(),
        sample_type: req.format.sample_type().to_string(),
        files,
        assumptions: target_assumptions(req.target, req.format, req.color_space),
    };
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize export manifest: {e}")))?;
    write_bytes(&out_dir.join("manifest.json"), json.as_bytes())?;
    Ok(Some(report))
}

fn target_assumptions(
    target: ExportTarget,
    format: ImageFormat,
    color_space: ColorSpaceMode,
) -> Vec<String> {
    let mut v = vec![
        format!(
            "Image format {} ({}), colour-space mode {}.",
            format.as_str(),
            format.sample_type(),
            color_space.as_str()
        ),
        "No decals, baked lighting, shader graph, Unreal material instance or FBX/OBJ mesh are generated.".to_string(),
    ];
    match target {
        ExportTarget::Generic => v.push(
            "Canonical map names (basecolor, height, normal, roughness, metallic, ao, orm); basecolor and ao default to sRGB, data maps to linear; ORM packs R=AO, G=roughness, B=metallic."
                .to_string(),
        ),
        ExportTarget::Unity => v.push(
            "Unity URP/HDRP assumption: textures are named T_<Name>_<Role>. Normal uses OpenGL (green up). T_<Name>_MaskMap packs R=metallic, G=AO, B=detail mask (0), A=smoothness (1-roughness), the HDRP mask layout; height is written separately as T_<Name>_Height because Unity mask maps have no height channel. BaseColor is sRGB; mask, normal, height and ORM are linear. Importer settings must be set by hand."
                .to_string(),
        ),
        ExportTarget::Unreal => v.push(
            "Unreal assumption: T_<Name>_BC (sRGB base colour), T_<Name>_N (DirectX green-down normal), T_<Name>_ORM (R=AO, G=roughness, B=metallic, linear), T_<Name>_H (height, linear). Separate Roughness/Metallic/AO files are also written when those maps are selected. No .uasset/material instance is generated."
                .to_string(),
        ),
        ExportTarget::Gltf => v.push(
            "glTF 2.0 assumption: <name>_baseColor (sRGB), <name>_normal (OpenGL), <name>_orm (linear, R=occlusion, G=roughness, B=metallic). With --material a <name>.gltf JSON material description references these textures; no mesh geometry is included. Normal maps use OpenGL convention as glTF 2.0 expects."
                .to_string(),
        ),
        ExportTarget::Usd => v.push(
            "USD assumption: <name>.usda is an ASCII UsdPreviewSurface material referencing the exported textures relative to the same folder. Base colour uses sourceColorSpace sRGB; normal and ORM use raw/linear; ORM channels feed occlusion (R), roughness (G), metallic (B). No USD stage geometry or render delegate render is included."
                .to_string(),
        ),
    }
    v
}

/// Portable material description read back from a glTF material or USD usda file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MaterialDescription {
    pub name: String,
    pub source_format: String,
    pub base_color: Option<String>,
    pub normal: Option<String>,
    pub orm: Option<String>,
    pub height: Option<String>,
    pub roughness: Option<String>,
    pub metallic: Option<String>,
    pub ao: Option<String>,
    pub base_color_factor: [f32; 4],
    pub metallic_factor: f32,
    pub roughness_factor: f32,
    pub normal_scale: f32,
    pub occlusion_strength: f32,
    pub notes: Vec<String>,
}

fn clean_uri(uri: &str) -> String {
    uri.trim_start_matches("./").to_string()
}

/// Parse a portable material description written by Glaze (`.gltf` JSON or `.usda` ASCII).
pub fn read_material_description(path: &Path) -> Result<MaterialDescription> {
    let text = std::fs::read_to_string(path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    if ext == "gltf" || text.trim_start().starts_with('{') {
        parse_gltf_material(&text)
    } else if ext == "usda" || ext == "usd" || text.trim_start().starts_with("#usda") {
        parse_usd_material(&text)
    } else {
        Err(GlazeError::usage(format!(
            "unsupported material description '{}': use a Glaze .gltf or .usda file",
            path.display()
        )))
    }
}

fn find_role(images: &[String], suffix: &str) -> Option<String> {
    images
        .iter()
        .find(|u| u.to_ascii_lowercase().contains(suffix))
        .cloned()
}

fn parse_gltf_material(text: &str) -> Result<MaterialDescription> {
    let v: serde_json::Value = serde_json::from_str(text)
        .map_err(|e| GlazeError::validation(format!("invalid glTF JSON: {e}")))?;
    let mat = v
        .get("materials")
        .and_then(|m| m.get(0))
        .ok_or_else(|| GlazeError::validation("glTF file has no material"))?;
    let images: Vec<String> = v
        .get("images")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|i| i.get("uri").and_then(|u| u.as_str()))
                .map(clean_uri)
                .collect()
        })
        .unwrap_or_default();
    let textures: Vec<usize> = v
        .get("textures")
        .and_then(|a| a.as_array())
        .map(|a| {
            a.iter()
                .map(|t| t.get("source").and_then(|s| s.as_u64()).unwrap_or(0) as usize)
                .collect()
        })
        .unwrap_or_default();
    let uri_for = |tex_ref: Option<&serde_json::Value>| -> Option<String> {
        let idx = tex_ref?.get("index")?.as_u64()? as usize;
        let src = *textures.get(idx)?;
        images.get(src).cloned()
    };
    let pbr = mat.get("pbrMetallicRoughness");
    let base_color = uri_for(pbr.and_then(|p| p.get("baseColorTexture")));
    let orm = uri_for(pbr.and_then(|p| p.get("metallicRoughnessTexture")));
    let normal = uri_for(mat.get("normalTexture"));
    let mut ao = None;
    if let Some(f) = orm.clone() {
        ao = Some(f);
    }
    let base_color_factor = pbr
        .and_then(|p| p.get("baseColorFactor"))
        .and_then(|a| a.as_array())
        .map(|a| {
            let mut out = [1.0f32; 4];
            for (i, x) in a.iter().take(4).enumerate() {
                out[i] = x.as_f64().unwrap_or(1.0) as f32;
            }
            out
        })
        .unwrap_or([1.0; 4]);
    Ok(MaterialDescription {
        name: mat
            .get("name")
            .and_then(|n| n.as_str())
            .unwrap_or("Imported glTF material")
            .to_string(),
        source_format: "gltf".to_string(),
        base_color,
        normal,
        orm,
        height: find_role(&images, "_height."),
        roughness: find_role(&images, "_roughness."),
        metallic: find_role(&images, "_metallic."),
        ao: find_role(&images, "_ao.").or(ao),
        base_color_factor,
        metallic_factor: pbr
            .and_then(|p| p.get("metallicFactor"))
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0) as f32,
        roughness_factor: pbr
            .and_then(|p| p.get("roughnessFactor"))
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0) as f32,
        normal_scale: mat
            .get("normalTexture")
            .and_then(|t| t.get("scale"))
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0) as f32,
        occlusion_strength: mat
            .get("occlusionTexture")
            .and_then(|t| t.get("strength"))
            .and_then(|x| x.as_f64())
            .unwrap_or(1.0) as f32,
        notes: vec![
            "Texture URIs are relative to the material file folder.".to_string(),
            "ORM packs R=occlusion, G=roughness, B=metallic; normal is OpenGL convention."
                .to_string(),
        ],
    })
}

fn parse_usd_material(text: &str) -> Result<MaterialDescription> {
    if !text.contains("UsdPreviewSurface") {
        return Err(GlazeError::validation(
            "USD file has no UsdPreviewSurface shader",
        ));
    }
    let name = text
        .lines()
        .find_map(|l| {
            let t = l.trim();
            t.strip_prefix("def Material \"")
                .and_then(|r| r.split('"').next())
                .map(|s| s.to_string())
        })
        .unwrap_or_else(|| "Imported USD material".to_string());
    let asset = |shader: &str| -> Option<String> {
        let idx = text.find(&format!("def Shader \"{shader}\""))?;
        let rest = &text[idx..];
        let end = rest[10..]
            .find("def Shader")
            .map(|p| p + 10)
            .unwrap_or(rest.len());
        let block = &rest[..end];
        let line = block.lines().find(|l| l.contains("asset inputs:file"))?;
        let a = line.find('@')?;
        let b = line[a + 1..].find('@')?;
        Some(clean_uri(&line[a + 1..a + 1 + b]))
    };
    let mut base_color = asset("baseColorTexture");
    let normal = asset("normalTexture");
    let orm = asset("ormTexture");
    let height = asset("heightTexture");
    let roughness = asset("roughTexture");
    let metallic = asset("metalTexture");
    let all_assets: Vec<String> = text
        .split("asset inputs:file = @")
        .skip(1)
        .filter_map(|chunk| chunk.split('@').next().map(clean_uri))
        .collect();
    let height = height.or_else(|| find_role(&all_assets, "_height."));
    let roughness = roughness.or_else(|| find_role(&all_assets, "_roughness."));
    let metallic = metallic.or_else(|| find_role(&all_assets, "_metallic."));
    let mut ao = asset("aoTexture").or_else(|| find_role(&all_assets, "_ao."));
    if ao.is_none() {
        if let Some(f) = &orm {
            ao = Some(f.clone());
        }
    }
    let _ = &mut base_color;
    let factor = |input: &str, default: f32| -> f32 {
        text.lines()
            .find_map(|l| {
                let t = l.trim();
                let prefix = format!("float inputs:{input} = ");
                t.strip_prefix(&prefix)
                    .and_then(|v| v.split_whitespace().next())
                    .and_then(|v| v.parse::<f32>().ok())
            })
            .unwrap_or(default)
    };
    let diffuse = text
        .lines()
        .find_map(|l| {
            let t = l.trim();
            t.strip_prefix("color3f inputs:diffuseColor = (")
                .and_then(|r| r.split(')').next())
                .map(|values| {
                    let mut out = [1.0f32; 4];
                    for (i, p) in values.split(',').take(3).enumerate() {
                        out[i] = p.trim().parse::<f32>().unwrap_or(1.0);
                    }
                    out
                })
        })
        .unwrap_or([1.0; 4]);
    let _ = &mut base_color;
    Ok(MaterialDescription {
        name,
        source_format: "usd".to_string(),
        base_color,
        normal,
        orm,
        height,
        roughness,
        metallic,
        ao,
        base_color_factor: diffuse,
        metallic_factor: factor("metallic", 0.0),
        roughness_factor: factor("roughness", 1.0),
        normal_scale: 1.0,
        occlusion_strength: 1.0,
        notes: vec![
            "Asset paths are relative to the USDA file folder.".to_string(),
            "UsdPreviewSurface references baseColor (sRGB), normal (raw), and ORM (raw, R=occlusion, G=roughness, B=metallic).".to_string(),
        ],
    })
}

fn import_texture_path(base_dir: &Path, uri: &str) -> String {
    let p = Path::new(uri);
    let joined = if p.is_absolute() {
        p.to_path_buf()
    } else {
        base_dir.join(p)
    };
    match std::fs::canonicalize(&joined) {
        Ok(canonical) => canonical.display().to_string(),
        Err(_) => joined.display().to_string(),
    }
}

/// Create a valid `.glaze` v5 project from a material description. Every recorded
/// texture reference becomes an `image` node with its path resolved relative to the
/// description file folder; `image` nodes feed the material node directly, and a
/// packed ORM texture is unpacked through `channel_split` (R = AO, G = roughness,
/// B = metallic). Missing required maps fall back to uniform constants. The factors
/// and source notes stay in the project description.
pub fn import_material(path: &Path, out: &Path, name_override: Option<&str>) -> Result<Project> {
    let desc = read_material_description(path)?;
    let name = name_override.unwrap_or(&desc.name);
    let base_dir = path.parent().filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut project = Project::empty(name);
    project.resolution = 512;
    project.seed = 1;
    let mut wired: Vec<String> = Vec::new();

    let add_image = |project: &mut Project,
                         id: &str,
                         uri: &str,
                         color_space: &str,
                         pos: [f32; 2],
                         wired: &mut Vec<String>| {
        let resolved = import_texture_path(base_dir, uri);
        project.add_node(
            Node::new(id, "image")
                .with_param("path", resolved.clone())
                .with_param("color_space", color_space)
                .with_param("wrap", "tile")
                .with_position(pos[0], pos[1]),
        );
        wired.push(format!("{id} <- {uri}"));
        resolved
    };

    let add_uniform = |project: &mut Project, id: &str, value: f64, pos: [f32; 2]| {
        project.add_node(
            Node::new(id, "uniform")
                .with_param("value", value)
                .with_position(pos[0], pos[1]),
        );
    };

    project.add_node(
        Node::new("material", "material")
            .with_param("normal_strength", 4.0)
            .with_position(560.0, 260.0),
    );

    // Base colour (sRGB colour texture) or neutral grey.
    if let Some(uri) = &desc.base_color {
        add_image(&mut project, "img_basecolor", uri, "srgb", [40.0, 40.0], &mut wired);
        project.connect("img_basecolor", "color", "material", "base_color");
    } else {
        add_uniform(&mut project, "default_base_color", 0.5, [40.0, 40.0]);
        project.connect("default_base_color", "out", "material", "base_color");
    }
    // Height (linear data texture) or flat 0.5.
    if let Some(uri) = &desc.height {
        add_image(&mut project, "img_height", uri, "linear", [40.0, 160.0], &mut wired);
        project.connect("img_height", "gray", "material", "height");
    } else {
        add_uniform(&mut project, "default_height", 0.5, [40.0, 160.0]);
        project.connect("default_height", "out", "material", "height");
    }
    // Normal map (linear data texture); unconnected lets the material derive it from height.
    if let Some(uri) = &desc.normal {
        add_image(&mut project, "img_normal", uri, "linear", [40.0, 280.0], &mut wired);
        project.connect("img_normal", "color", "material", "normal");
    }
    // Packed ORM texture (R = AO, G = roughness, B = metallic) split into channels.
    let orm = match &desc.orm {
        Some(uri) => {
            add_image(&mut project, "img_orm", uri, "linear", [40.0, 400.0], &mut wired);
            project.add_node(
                Node::new("orm_split", "channel_split").with_position(300.0, 400.0),
            );
            project.connect("img_orm", "color", "orm_split", "in");
            true
        }
        None => false,
    };
    let wire_scalar = |project: &mut Project,
                       id: &str,
                       uri: &Option<String>,
                       orm_port: &str,
                       default_value: f64,
                       material_port: &str,
                       y: f32,
                       wired: &mut Vec<String>|
     -> Result<()> {
        if let Some(uri) = uri {
            add_image(project, id, uri, "linear", [40.0, y], wired);
            project.connect(id, "gray", "material", material_port);
        } else if orm {
            project.connect("orm_split", orm_port, "material", material_port);
        } else {
            let fallback = format!("{id}_default");
            add_uniform(project, &fallback, default_value, [40.0, y]);
            project.connect(&fallback, "out", "material", material_port);
        }
        Ok(())
    };
    wire_scalar(
        &mut project,
        "img_roughness",
        &desc.roughness,
        "g",
        0.5,
        "roughness",
        520.0,
        &mut wired,
    )?;
    wire_scalar(
        &mut project,
        "img_metallic",
        &desc.metallic,
        "b",
        0.0,
        "metallic",
        640.0,
        &mut wired,
    )?;
    wire_scalar(
        &mut project,
        "img_ao",
        &desc.ao,
        "r",
        1.0,
        "ao",
        760.0,
        &mut wired,
    )?;

    let mut lines = vec![format!(
        "Imported {} material '{}'. {} texture reference(s) wired into image nodes: {}. Factors recorded: baseColor={:?}, metallic={}, roughness={}, normalScale={}, occlusionStrength={}. Texture paths are resolved relative to the imported description file; missing files are reported when the project is evaluated.",
        desc.source_format,
        desc.name,
        wired.len(),
        if wired.is_empty() {
            "none".to_string()
        } else {
            wired.join(", ")
        },
        desc.base_color_factor,
        desc.metallic_factor,
        desc.roughness_factor,
        desc.normal_scale,
        desc.occlusion_strength
    )];
    lines.extend(desc.notes.iter().cloned());
    project.description = lines.join("\n");
    project.validate_strict()?;
    save_project(out, &project)?;
    Ok(project)
}

/// Predict the file names [`export_target`] will write (without the manifest). Used by
/// the editor's Export panel for its file-name preview and tested against the real export.
pub fn planned_file_names(name: &str, req: &ExportRequest) -> Result<Vec<String>> {
    if req.selected.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    for key in req.selected {
        if !is_export_key(key) {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao, orm or packed"
            )));
        }
    }
    let ext = req.format.extension();
    let s = slug(name);
    let mut files: Vec<String> = Vec::new();
    let mut push = |stem: String| files.push(format!("{stem}.{ext}"));
    match req.target {
        ExportTarget::Generic => {
            for key in MAP_KEYS {
                if req.selected.contains(&key) {
                    push(key.to_string());
                }
            }
        }
        ExportTarget::Unity => {
            if selected_has(req.selected, &["basecolor"]) {
                push(format!("T_{s}_BaseColor"));
            }
            if selected_has(req.selected, &["normal"]) {
                push(format!("T_{s}_Normal"));
            }
            if selected_has(req.selected, &["height"]) {
                push(format!("T_{s}_Height"));
            }
            if selected_has(req.selected, &["orm"]) {
                push(format!("T_{s}_ORM"));
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao"]) {
                push(format!("T_{s}_MaskMap"));
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    let cap = format!("{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
                    push(format!("T_{s}_{cap}"));
                }
            }
        }
        ExportTarget::Unreal => {
            if selected_has(req.selected, &["basecolor"]) {
                push(format!("T_{s}_BC"));
            }
            if selected_has(req.selected, &["normal"]) {
                push(format!("T_{s}_N"));
            }
            if selected_has(req.selected, &["height"]) {
                push(format!("T_{s}_H"));
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao", "orm"]) {
                push(format!("T_{s}_ORM"));
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    let cap = format!("{}{}", key[..1].to_ascii_uppercase(), &key[1..]);
                    push(format!("T_{s}_{cap}"));
                }
            }
        }
        ExportTarget::Gltf | ExportTarget::Usd => {
            if selected_has(req.selected, &["basecolor"]) {
                push(format!("{s}_baseColor"));
            }
            if selected_has(req.selected, &["normal"]) {
                push(format!("{s}_normal"));
            }
            if selected_has(req.selected, &["height"]) {
                push(format!("{s}_height"));
            }
            if selected_has(req.selected, &["roughness", "metallic", "ao", "orm"]) {
                push(format!("{s}_orm"));
            }
            for key in ["roughness", "metallic", "ao"] {
                if req.selected.contains(&key) {
                    push(format!("{s}_{key}"));
                }
            }
        }
    }
    match req.target {
        ExportTarget::Gltf => {
            if req.material {
                files.push(format!("{s}.gltf"));
            }
            if req.glb {
                files.push(format!("{s}.glb"));
            }
        }
        ExportTarget::Usd => files.push(format!("{s}.usda")),
        _ => {}
    }
    if req.selected.contains(&"packed") {
        let stem = match req.target {
            ExportTarget::Generic => "packed".to_string(),
            ExportTarget::Unity => format!("T_{s}_Packed"),
            ExportTarget::Unreal => format!("T_{s}_Packed"),
            ExportTarget::Gltf | ExportTarget::Usd => format!("{s}_packed"),
        };
        files.push(format!("{stem}.{ext}"));
    }
    Ok(files)
}
