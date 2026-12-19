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

#[cfg(test)]
mod tests {
    use super::*;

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
