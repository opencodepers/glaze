//! PNG export of PBR map sets and `.glaze` playback manifests.

use crate::error::{GlazeError, Result};
use crate::eval::{MaterialMaps, MAP_KEYS};
use crate::image::{to_u16, to_u8, Image};
use serde::{Deserialize, Serialize};
use std::path::Path;

/// Tangent-space normal map green-channel convention.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NormalConvention {
    /// OpenGL / glTF style: green points up (+Y).
    #[serde(alias = "opengl", alias = "OpenGL", alias = "gl")]
    OpenGl,
    /// DirectX style: green points down (-Y). Export flips green.
    #[serde(alias = "directx", alias = "DirectX", alias = "dx")]
    DirectX,
}

impl NormalConvention {
    pub fn as_str(self) -> &'static str {
        match self {
            NormalConvention::OpenGl => "opengl",
            NormalConvention::DirectX => "directx",
        }
    }

    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "opengl" | "gl" => Ok(NormalConvention::OpenGl),
            "directx" | "dx" => Ok(NormalConvention::DirectX),
            other => Err(GlazeError::usage(format!(
                "unknown normal convention '{other}': use 'opengl' or 'directx'"
            ))),
        }
    }
}

/// Encode an image as PNG bytes. Base colour is always written as 8-bit RGB. Data maps
/// use grayscale for single-channel images and RGB for colour images at 8 or 16 bits.
pub fn encode_png(image: &Image, bit_depth: u8, force_rgb8: bool) -> Result<Vec<u8>> {
    if bit_depth != 8 && bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "bit depth must be 8 or 16, got {bit_depth}"
        )));
    }
    let depth = if force_rgb8 { 8 } else { bit_depth };
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width as u32, image.height as u32);
        if image.color || force_rgb8 {
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(if depth == 16 {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            });
            let rgba = image.to_rgba();
            let mut bytes = Vec::with_capacity(
                image.width * image.height * 3 * if depth == 16 { 2 } else { 1 },
            );
            if depth == 16 {
                for px in rgba.rgba_data() {
                    for c in 0..3 {
                        bytes.extend_from_slice(&to_u16(px[c]).to_be_bytes());
                    }
                }
            } else {
                for px in rgba.rgba_data() {
                    bytes.extend_from_slice(&[to_u8(px[0]), to_u8(px[1]), to_u8(px[2])]);
                }
            }
            let mut writer = encoder
                .write_header()
                .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
            writer
                .write_image_data(&bytes)
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        } else {
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(if depth == 16 {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            });
            let gray = image.gray_data();
            let mut bytes = Vec::with_capacity(gray.len() * if depth == 16 { 2 } else { 1 });
            if depth == 16 {
                for &v in gray {
                    bytes.extend_from_slice(&to_u16(v).to_be_bytes());
                }
            } else {
                for &v in gray {
                    bytes.push(to_u8(v));
                }
            }
            let mut writer = encoder
                .write_header()
                .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
            writer
                .write_image_data(&bytes)
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        }
    }
    Ok(out)
}

/// Write PNG bytes to a file, creating parent folders.
pub fn write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    std::fs::write(path, bytes)
        .map_err(|e| GlazeError::io(format!("cannot write '{}': {e}", path.display())))
}

/// Write a single image as PNG (8-bit RGB for colour, bit_depth grayscale for gray).
pub fn write_png(path: &Path, image: &Image, bit_depth: u8) -> Result<()> {
    let bytes = encode_png(image, bit_depth, false)?;
    write_bytes(path, &bytes)
}

/// Return the normal map in the requested convention. The internal map is OpenGL.
pub fn normal_for_convention(maps: &MaterialMaps, convention: NormalConvention) -> Image {
    let mut normal = maps.normal.clone();
    if convention == NormalConvention::DirectX {
        for px in normal.rgba_data_mut() {
            px[1] = 1.0 - px[1];
        }
    }
    normal
}

/// Description of one exported map.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MapEntry {
    pub name: String,
    pub file: String,
    pub channels: String,
    pub bit_depth: u8,
    pub color_space: String,
    pub width: usize,
    pub height: usize,
    pub fnv1a64: String,
}

/// `manifest.json` written next to an exported map set.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExportManifest {
    pub format: String,
    pub version: u32,
    pub generator: String,
    pub material: String,
    pub resolution: usize,
    pub seed: u64,
    pub normal_convention: NormalConvention,
    pub data_bit_depth: u8,
    pub files: Vec<MapEntry>,
    pub preview_tiled: String,
    pub notes: String,
}

/// 64-bit FNV-1a, used for deterministic fingerprints in tests and manifests.
pub fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Stable fingerprint of all floating point material buffers.
pub fn material_fingerprint(maps: &MaterialMaps) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for (_, img) in maps.maps() {
        let bytes: Vec<u8> = if img.color {
            img.rgba_data()
                .iter()
                .flat_map(|p| p.iter().flat_map(|v| v.to_le_bytes()))
                .collect()
        } else {
            img.gray_data()
                .iter()
                .flat_map(|v| v.to_le_bytes())
                .collect()
        };
        for b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// Write all seven PBR maps (PNG), a 2x2 tiled preview of the base colour and
/// `manifest.json` into `out_dir`. The lit preview is written by `glaze-render`.
pub fn export_map_set(
    maps: &MaterialMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    bit_depth: u8,
    convention: NormalConvention,
) -> Result<ExportManifest> {
    export_map_set_selected(
        maps, name, seed, out_dir, bit_depth, convention, &MAP_KEYS, true,
    )
}

/// Write a selected subset of the PBR maps (PNG), an optional 2x2 tiled base colour
/// preview and `manifest.json` into `out_dir`. Used by the editor's export dialog so its
/// options match the CLI (size, bit depth, normal convention, previews) plus map choice.
pub fn export_map_set_selected(
    maps: &MaterialMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    bit_depth: u8,
    convention: NormalConvention,
    selected: &[&str],
    write_tiled_preview: bool,
) -> Result<ExportManifest> {
    if bit_depth != 8 && bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "bit depth must be 8 or 16, got {bit_depth}"
        )));
    }
    if selected.is_empty() {
        return Err(GlazeError::usage("select at least one map to export"));
    }
    let mut keys: Vec<&str> = Vec::new();
    for key in MAP_KEYS {
        if selected.contains(&key) {
            keys.push(key);
        }
    }
    for key in selected {
        if !MAP_KEYS.contains(key) {
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao or orm"
            )));
        }
    }
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let normal = normal_for_convention(maps, convention);
    let mut files = Vec::new();
    for key in keys {
        let (image, color_space, channels, depth, force_rgb8): (&Image, &str, &str, u8, bool) =
            match key {
                "basecolor" => (&maps.base_color, "srgb", "rgb", 8, true),
                "height" => (&maps.height, "linear", "gray", bit_depth, false),
                "normal" => (&normal, "linear", "rgb", bit_depth, false),
                "roughness" => (&maps.roughness, "linear", "gray", bit_depth, false),
                "metallic" => (&maps.metallic, "linear", "gray", bit_depth, false),
                "ao" => (&maps.ao, "linear", "gray", bit_depth, false),
                _ => (&maps.orm, "linear", "rgb", bit_depth, false),
            };
        let bytes = encode_png(image, depth, force_rgb8)?;
        let file = format!("{key}.png");
        write_bytes(&out_dir.join(&file), &bytes)?;
        files.push(MapEntry {
            name: key.to_string(),
            file,
            channels: channels.to_string(),
            bit_depth: depth,
            color_space: color_space.to_string(),
            width: image.width,
            height: image.height,
            fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
        });
    }

    // 2x2 tiled base colour preview. Keep it small enough to inspect seams at a glance.
    let preview_tiled = if write_tiled_preview {
        let tiled = maps.base_color.tiled(2);
        let preview_bytes = encode_png(&tiled, 8, true)?;
        write_bytes(&out_dir.join("preview_tiled.png"), &preview_bytes)?;
        "preview_tiled.png".to_string()
    } else {
        String::new()
    };

    let manifest = ExportManifest {
        format: "glaze-maps".to_string(),
        version: 1,
        generator: format!("glaze {}", env!("CARGO_PKG_VERSION")),
        material: name.to_string(),
        resolution: maps.height.width,
        seed,
        normal_convention: convention,
        data_bit_depth: bit_depth,
        files,
        preview_tiled,
        notes: "basecolor is 8-bit sRGB RGB. Data maps are linear 8/16-bit PNG (grayscale for height/roughness/metallic/ao, RGB for normal/orm). normal follows normal_convention. orm packs R=AO, G=roughness, B=metallic. preview_lit.png is a wgpu lit preview written alongside this manifest when previews are enabled.".to_string(),
    };
    let json = serde_json::to_string_pretty(&manifest)
        .map_err(|e| GlazeError::io(format!("cannot serialize manifest: {e}")))?;
    write_bytes(
        &out_dir.join("manifest.json"),
        format!("{json}\n").as_bytes(),
    )?;
    Ok(manifest)
}

/// One-click engine export presets for v1.6.0.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ExportPreset {
    /// Unity URP/HDRP: sRGB base colour, OpenGL normal, packed ORM (R=AO, G=roughness, B=metallic).
    Unity,
    /// Unreal Engine: sRGB base colour, DirectX normal, packed ORM.
    Unreal,
    /// glTF 2.0: sRGB base colour, OpenGL normal, packed ORM (R=occlusion, G=roughness, B=metallic).
    Gltf,
}

impl ExportPreset {
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "unity" | "urp" | "hdrp" => Ok(ExportPreset::Unity),
            "unreal" | "ue" | "ue5" => Ok(ExportPreset::Unreal),
            "gltf" | "gltf2" => Ok(ExportPreset::Gltf),
            other => Err(GlazeError::usage(format!(
                "unknown preset '{other}': use unity, unreal or gltf"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            ExportPreset::Unity => "unity",
            ExportPreset::Unreal => "unreal",
            ExportPreset::Gltf => "gltf",
        }
    }

    pub fn normal_convention(self) -> NormalConvention {
        match self {
            ExportPreset::Unity | ExportPreset::Gltf => NormalConvention::OpenGl,
            ExportPreset::Unreal => NormalConvention::DirectX,
        }
    }

    pub fn notes(self) -> &'static str {
        match self {
            ExportPreset::Unity => "Unity preset: T_<Name>_BaseColor.png (sRGB RGB), T_<Name>_Normal.png (OpenGL, green up), T_<Name>_ORM.png (linear RGB: R=AO, G=roughness, B=metallic). Import BaseColor as sRGB, Normal as Normal Map, ORM as linear. For HDRP MaskMap, split or repack ORM by hand (HDRP wants R=metallic, G=AO, B=detail, A=smoothness).",
            ExportPreset::Unreal => "Unreal preset: T_<Name>_BC.png (sRGB RGB), T_<Name>_N.png (DirectX, green down), T_<Name>_ORM.png (linear RGB: R=ambient occlusion, G=roughness, B=metallic). Import BC with sRGB on, N as Normal Map, ORM with sRGB off and channel packing R=Occlusion, G=Roughness, B=Metallic.",
            ExportPreset::Gltf => "glTF 2.0 preset: <name>_baseColor.png (sRGB RGB), <name>_normal.png (OpenGL), <name>_orm.png (linear RGB: R=occlusion, G=roughness, B=metallic). The material uses these names in glTF's occlusionTexture/roughnessMetallic packing; no GLB mesh is generated.",
        }
    }
}

/// One file written by an engine preset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetFile {
    pub file: String,
    pub role: String,
    pub channels: String,
    pub color_space: String,
    pub size: usize,
}

/// Result of writing an engine preset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetReport {
    pub preset: String,
    pub material: String,
    pub resolution: usize,
    pub normal_convention: NormalConvention,
    pub files: Vec<PresetFile>,
    pub notes: String,
    pub memory_path: String,
}

fn preset_slug(name: &str) -> String {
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

/// File names that an engine preset writes, for previews and docs.
pub fn preset_file_names(name: &str, preset: ExportPreset) -> Vec<String> {
    let s = preset_slug(name);
    let mut files = match preset {
        ExportPreset::Unity => vec![
            format!("T_{s}_BaseColor.png"),
            format!("T_{s}_Normal.png"),
            format!("T_{s}_ORM.png"),
        ],
        ExportPreset::Unreal => vec![
            format!("T_{s}_BC.png"),
            format!("T_{s}_N.png"),
            format!("T_{s}_ORM.png"),
        ],
        ExportPreset::Gltf => vec![
            format!("{s}_baseColor.png"),
            format!("{s}_normal.png"),
            format!("{s}_orm.png"),
        ],
    };
    files.push("preset.json".to_string());
    files
}

/// Write base colour (sRGB), normal in the preset convention and packed ORM.
pub fn export_preset(
    maps: &MaterialMaps,
    name: &str,
    preset: ExportPreset,
    out_dir: &Path,
) -> Result<PresetReport> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let s = preset_slug(name);
    let normal_img = normal_for_convention(maps, preset.normal_convention());
    let base_bytes = encode_png(&maps.base_color, 8, true)?;
    let normal_bytes = encode_png(&normal_img, 8, false)?;
    let orm_bytes = encode_png(&maps.orm, 8, false)?;
    let (base_name, normal_name, orm_name) = match preset {
        ExportPreset::Unity => (
            format!("T_{s}_BaseColor.png"),
            format!("T_{s}_Normal.png"),
            format!("T_{s}_ORM.png"),
        ),
        ExportPreset::Unreal => (
            format!("T_{s}_BC.png"),
            format!("T_{s}_N.png"),
            format!("T_{s}_ORM.png"),
        ),
        ExportPreset::Gltf => (
            format!("{s}_baseColor.png"),
            format!("{s}_normal.png"),
            format!("{s}_orm.png"),
        ),
    };
    write_bytes(&out_dir.join(&base_name), &base_bytes)?;
    write_bytes(&out_dir.join(&normal_name), &normal_bytes)?;
    write_bytes(&out_dir.join(&orm_name), &orm_bytes)?;
    let size = maps.height.width;
    let files = vec![
        PresetFile {
            file: base_name.clone(),
            role: "basecolor".to_string(),
            channels: "rgb".to_string(),
            color_space: "srgb".to_string(),
            size,
        },
        PresetFile {
            file: normal_name.clone(),
            role: "normal".to_string(),
            channels: "rgb".to_string(),
            color_space: "linear".to_string(),
            size,
        },
        PresetFile {
            file: orm_name.clone(),
            role: "orm".to_string(),
            channels: "R=AO,G=roughness,B=metallic".to_string(),
            color_space: "linear".to_string(),
            size,
        },
    ];
    let report = PresetReport {
        preset: preset.as_str().to_string(),
        material: name.to_string(),
        resolution: size,
        normal_convention: preset.normal_convention(),
        files,
        notes: preset.notes().to_string(),
        memory_path: if size >= 2048 {
            "streaming evaluation (intermediates released)".to_string()
        } else {
            "standard evaluation".to_string()
        },
    };
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize preset report: {e}")))?;
    write_bytes(&out_dir.join("preset.json"), format!("{json}\n").as_bytes())?;
    Ok(report)
}

/// One file in a channel-set export.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelFile {
    pub channel: String,
    pub file: String,
    pub channels: String,
    pub color_space: String,
    pub size: usize,
}

/// Result of writing a channel set as separate files or one packed ZIP.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelExportReport {
    pub material: String,
    pub resolution: usize,
    pub packed: bool,
    pub archive: Option<String>,
    pub files: Vec<ChannelFile>,
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xffff_ffffu32;
    for &b in bytes {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xedb8_8320 & mask);
        }
    }
    !crc
}

fn zip_stored(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let name_bytes = name.as_bytes();
        let offset = out.len() as u32;
        let crc = crc32(data);
        let size = data.len() as u32;
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&size.to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(data);
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }
    let central_offset = out.len() as u32;
    out.extend_from_slice(&central);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(central.len() as u32).to_le_bytes());
    out.extend_from_slice(&central_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

/// Write the five channels plus AO and packed ORM as separate PNG files, or all
/// of them inside one ZIP archive (`<name>_channels.zip`).
pub fn export_channel_set(
    maps: &MaterialMaps,
    name: &str,
    out_dir: &Path,
    packed: bool,
    bit_depth: u8,
    convention: NormalConvention,
) -> Result<ChannelExportReport> {
    if bit_depth != 8 && bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "bit depth must be 8 or 16, got {bit_depth}"
        )));
    }
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let normal = normal_for_convention(maps, convention);
    let items: Vec<(&str, &Image, &str, &str, bool, u8)> = vec![
        ("basecolor", &maps.base_color, "rgb", "srgb", true, 8),
        (
            "roughness",
            &maps.roughness,
            "gray",
            "linear",
            false,
            bit_depth,
        ),
        (
            "metallic",
            &maps.metallic,
            "gray",
            "linear",
            false,
            bit_depth,
        ),
        ("height", &maps.height, "gray", "linear", false, bit_depth),
        ("normal", &normal, "rgb", "linear", false, bit_depth),
        ("ao", &maps.ao, "gray", "linear", false, bit_depth),
        ("orm", &maps.orm, "rgb", "linear", false, bit_depth),
    ];
    let mut files = Vec::new();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    for (channel, image, channels, color_space, force_rgb8, depth) in items {
        let bytes = encode_png(image, depth, force_rgb8)?;
        let file = format!("{channel}.png");
        files.push(ChannelFile {
            channel: channel.to_string(),
            file: file.clone(),
            channels: channels.to_string(),
            color_space: color_space.to_string(),
            size: image.width,
        });
        entries.push((file, bytes));
    }
    let slug = preset_slug(name);
    let manifest = serde_json::json!({
        "format": "glaze-channels",
        "version": 1,
        "material": name,
        "resolution": maps.height.width,
        "normal_convention": convention.as_str(),
        "data_bit_depth": bit_depth,
        "packed": packed,
        "channels": files,
    });
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| GlazeError::io(format!("cannot serialize channel manifest: {e}")))?;
    if packed {
        entries.push(("channels.json".to_string(), manifest_text.into_bytes()));
        let archive_name = format!("{slug}_channels.zip");
        let zip = zip_stored(&entries);
        write_bytes(&out_dir.join(&archive_name), &zip)?;
        Ok(ChannelExportReport {
            material: name.to_string(),
            resolution: maps.height.width,
            packed: true,
            archive: Some(archive_name),
            files,
        })
    } else {
        for (file, bytes) in &entries {
            write_bytes(&out_dir.join(file), bytes)?;
        }
        write_bytes(
            &out_dir.join("channels.json"),
            format!("{manifest_text}\n").as_bytes(),
        )?;
        Ok(ChannelExportReport {
            material: name.to_string(),
            resolution: maps.height.width,
            packed: false,
            archive: None,
            files,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_maps(n: usize) -> MaterialMaps {
        let base = Image::new_rgba(n, n, [0.7, 0.3, 0.15, 1.0]);
        let height = Image::new_gray(n, n, 0.4);
        let normal = Image::new_rgba(n, n, [0.6, 0.5, 0.9, 1.0]);
        let roughness = Image::new_gray(n, n, 0.35);
        let metallic = Image::new_gray(n, n, 0.2);
        let ao = Image::new_gray(n, n, 0.85);
        let orm = Image::new_rgba(n, n, [0.85, 0.35, 0.2, 1.0]);
        MaterialMaps {
            base_color: base,
            height,
            normal,
            roughness,
            metallic,
            ao,
            orm,
        }
    }

    fn temp_dir(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("glaze-export-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn presets_write_expected_files_and_conventions() {
        let maps = test_maps(16);
        let dir = temp_dir("presets");
        for (preset, expected) in [
            (ExportPreset::Unity, "T_Hero_Rock_BaseColor.png"),
            (ExportPreset::Unreal, "T_Hero_Rock_BC.png"),
            (ExportPreset::Gltf, "Hero_Rock_baseColor.png"),
        ] {
            let out = dir.join(preset.as_str());
            let report = export_preset(&maps, "Hero Rock", preset, &out).unwrap();
            assert_eq!(report.preset, preset.as_str());
            assert_eq!(report.resolution, 16);
            assert_eq!(report.files.len(), 3);
            assert!(out.join(expected).exists(), "missing {expected}");
            assert!(out.join("preset.json").exists());
            let names = preset_file_names("Hero Rock", preset);
            assert_eq!(names[0], expected);
            assert!(report.memory_path.contains("standard"));
        }
        let unity = export_preset(&maps, "Hero Rock", ExportPreset::Unity, &dir.join("u")).unwrap();
        assert_eq!(unity.files[1].role, "normal");
        assert_eq!(unity.files[2].channels, "R=AO,G=roughness,B=metallic");
        assert_eq!(
            map_png_size(&dir.join("u").join("T_Hero_Rock_Normal.png")),
            (16, 16)
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn channel_set_exports_separate_files_or_one_packed_zip() {
        let maps = test_maps(16);
        let dir = temp_dir("channels");
        let separate = export_channel_set(
            &maps,
            "Hero Rock",
            &dir.join("loose"),
            false,
            8,
            NormalConvention::OpenGl,
        )
        .unwrap();
        assert!(!separate.packed);
        assert_eq!(separate.files.len(), 7);
        for f in &separate.files {
            assert!(
                dir.join("loose").join(&f.file).exists(),
                "missing {}",
                f.file
            );
        }
        assert!(dir.join("loose").join("channels.json").exists());
        let packed = export_channel_set(
            &maps,
            "Hero Rock",
            &dir.join("packed"),
            true,
            16,
            NormalConvention::DirectX,
        )
        .unwrap();
        assert!(packed.packed);
        let archive = packed.archive.clone().unwrap();
        assert_eq!(archive, "Hero_Rock_channels.zip");
        let bytes = std::fs::read(dir.join("packed").join(&archive)).unwrap();
        assert_eq!(&bytes[..4], b"PK\x03\x04");
        assert!(bytes.windows(13).any(|w| w == b"channels.json"));
        assert!(!dir.join("packed").join("basecolor.png").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn map_png_size(path: &std::path::Path) -> (u32, u32) {
        let data = std::fs::read(path).unwrap();
        (
            u32::from_be_bytes([data[16], data[17], data[18], data[19]]),
            u32::from_be_bytes([data[20], data[21], data[22], data[23]]),
        )
    }

    #[test]
    fn convention_flip_changes_only_green() {
        let maps = MaterialMaps {
            base_color: Image::new_rgba(2, 2, [0.5, 0.5, 0.5, 1.0]),
            height: Image::new_gray(2, 2, 0.5),
            normal: Image::new_rgba(2, 2, [0.25, 0.75, 0.9, 1.0]),
            roughness: Image::new_gray(2, 2, 0.5),
            metallic: Image::new_gray(2, 2, 0.0),
            ao: Image::new_gray(2, 2, 1.0),
            orm: Image::new_rgba(2, 2, [1.0, 0.5, 0.0, 1.0]),
        };
        let gl = normal_for_convention(&maps, NormalConvention::OpenGl);
        let dx = normal_for_convention(&maps, NormalConvention::DirectX);
        assert_eq!(gl.rgba_data()[0][0], 0.25);
        assert_eq!(dx.rgba_data()[0][1], 0.25);
        assert_eq!(dx.rgba_data()[0][0], 0.25);
        assert_eq!(dx.rgba_data()[0][2], 0.9);
    }

    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv1a64(b"glaze"), fnv1a64(b"glaze"));
        assert_ne!(fnv1a64(b"glaze"), fnv1a64(b"glazf"));
    }
}
