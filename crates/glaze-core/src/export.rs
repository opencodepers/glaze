//! PNG export of PBR map sets and `.glaze` playback manifests.

use crate::error::{GlazeError, Result};
use crate::eval::{MaterialMaps, MAP_KEYS};
use crate::image::{to_u16, to_u8, Image};
use crate::stream_maps::{MapRow, StreamedMaps};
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
            // Read colour buffers directly; only grayscale images need expansion.
            let rgba_owned;
            let rgba: &Image = if image.color {
                image
            } else {
                rgba_owned = image.to_rgba();
                &rgba_owned
            };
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

/// Write a 2x2 tiled 8-bit RGB preview PNG by streaming one scanline at a time.
/// The 4x larger f32 tiled image and the full RGB byte buffer are never allocated
/// (v2.7.0). The PNG bytes match encoding the tiled base colour directly.
pub fn write_tiled_preview_png(path: &Path, base_color: &Image) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    let file = std::fs::File::create(path)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", path.display())))?;
    let w = base_color.width;
    let h = base_color.height;
    let out_w = w * 2;
    let out_h = h * 2;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), out_w as u32, out_h as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
    let mut stream = writer
        .stream_writer()
        .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
    let gray_owned;
    let rgba: &Image = if base_color.color {
        base_color
    } else {
        gray_owned = base_color.to_rgba();
        &gray_owned
    };
    let pixels = rgba.rgba_data();
    let mut row = vec![0u8; out_w * 3];
    // 2x2 tiles: repeat the full source block vertically (rows 0..h twice) and
    // each source row horizontally side by side.
    for _oy in 0..2 {
        for y in 0..h {
            let src = &pixels[y * w..(y + 1) * w];
            for x in 0..w {
                let p = src[x];
                let rgb = [to_u8(p[0]), to_u8(p[1]), to_u8(p[2])];
                row[x * 3..x * 3 + 3].copy_from_slice(&rgb);
                row[(x + w) * 3..(x + w) * 3 + 3].copy_from_slice(&rgb);
            }
            use std::io::Write as _;
            stream
                .write_all(&row)
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        }
    }
    stream
        .finish()
        .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
    Ok(())
}

fn fnv1a64_file(path: &Path) -> Result<u64> {
    use std::io::Read as _;
    let mut file = std::fs::File::open(path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file
            .read(&mut buf)
            .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
        if n == 0 {
            break;
        }
        for &b in &buf[..n] {
            h ^= b as u64;
            h = h.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    Ok(h)
}

/// How compressed PNG data is produced. `WholeZlib` matches `png`'s
/// `write_image_data` byte for byte (one zlib stream, Sub filter, one IDAT)
/// while rows are generated on the fly; `ChunkedStream` matches the existing
/// row-streamed tiled preview writer.
#[derive(Clone, Copy, PartialEq, Eq)]
enum RowPngMode {
    WholeZlib,
    ChunkedStream,
}

fn png_color_number(color: png::ColorType) -> u8 {
    match color {
        png::ColorType::Grayscale => 0,
        png::ColorType::Rgb => 2,
        png::ColorType::Indexed => 3,
        png::ColorType::GrayscaleAlpha => 4,
        png::ColorType::Rgba => 6,
    }
}

fn png_channels(color: png::ColorType) -> usize {
    match color {
        png::ColorType::Grayscale => 1,
        png::ColorType::Rgb => 3,
        png::ColorType::Indexed => 1,
        png::ColorType::GrayscaleAlpha => 2,
        png::ColorType::Rgba => 4,
    }
}

fn png_bit_depth_number(depth: png::BitDepth) -> u8 {
    match depth {
        png::BitDepth::One => 1,
        png::BitDepth::Two => 2,
        png::BitDepth::Four => 4,
        png::BitDepth::Eight => 8,
        png::BitDepth::Sixteen => 16,
    }
}

fn fnv1a64_update(mut h: u64, bytes: &[u8]) -> u64 {
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

fn write_chunk(out: &mut Vec<u8>, kind: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let start = out.len();
    out.extend_from_slice(kind);
    out.extend_from_slice(data);
    let mut hasher = crc32fast::Hasher::new();
    hasher.update(&out[start..]);
    out.extend_from_slice(&hasher.finalize().to_be_bytes());
}

fn write_row_stream<F>(
    path: &Path,
    width: usize,
    height: usize,
    color: png::ColorType,
    depth: png::BitDepth,
    mut fill: F,
) -> Result<u64>
where
    F: FnMut(usize, &mut Vec<u8>) -> Result<()>,
{
    write_row_stream_mode(path, width, height, color, depth, RowPngMode::WholeZlib, &mut fill)
}

fn write_row_stream_mode<F>(
    path: &Path,
    width: usize,
    height: usize,
    color: png::ColorType,
    depth: png::BitDepth,
    mode: RowPngMode,
    fill: &mut F,
) -> Result<u64>
where
    F: FnMut(usize, &mut Vec<u8>) -> Result<()>,
{
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!("cannot create '{}': {e}", parent.display()))
            })?;
        }
    }
    if mode == RowPngMode::ChunkedStream {
        let file = std::fs::File::create(path)
            .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", path.display())))?;
        let mut encoder =
            png::Encoder::new(std::io::BufWriter::new(file), width as u32, height as u32);
        encoder.set_color(color);
        encoder.set_depth(depth);
        let mut writer = encoder
            .write_header()
            .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
        let mut stream = writer
            .stream_writer()
            .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
        use std::io::Write as _;
        let mut row: Vec<u8> = Vec::new();
        for y in 0..height {
            row.clear();
            fill(y, &mut row)?;
            stream
                .write_all(&row)
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        }
        stream
            .finish()
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        return fnv1a64_file(path);
    }
    let bytes_per_sample = if depth == png::BitDepth::Sixteen { 2 } else { 1 };
    let channels = png_channels(color);
    let row_len = width * channels * bytes_per_sample;
    let bpp = channels * bytes_per_sample;
    // png 0.17 defaults to Compression::Fast, which feeds each filtered row to
    // fdeflate (with a stored-only fallback when that would be smaller).
    let mut compressor = fdeflate::Compressor::new(std::io::Cursor::new(Vec::new()))
        .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
    let mut row: Vec<u8> = Vec::new();
    let mut current = vec![0u8; row_len + 1];
    for y in 0..height {
        row.clear();
        fill(y, &mut row)?;
        if row.len() != row_len {
            return Err(GlazeError::evaluation(format!(
                "PNG row {y} has {} bytes, expected {row_len}",
                row.len()
            )));
        }
        current[0] = 1; // Sub filter
        for i in 0..row_len {
            current[1 + i] = if i >= bpp {
                row[i].wrapping_sub(row[i - bpp])
            } else {
                row[i]
            };
        }
        compressor
            .write_data(&current)
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
    }
    let mut compressed = compressor
        .finish()
        .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?
        .into_inner();
    if compressed.len()
        > fdeflate::StoredOnlyCompressor::<()>::compressed_size((row_len + 1) * height)
    {
        let mut stored = fdeflate::StoredOnlyCompressor::new(std::io::Cursor::new(Vec::new()))
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        for y in 0..height {
            row.clear();
            fill(y, &mut row)?;
            stored
                .write_data(&[0u8])
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
            stored
                .write_data(&row)
                .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
        }
        compressed = stored
            .finish()
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?
            .into_inner();
    }
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&(width as u32).to_be_bytes());
    ihdr.extend_from_slice(&(height as u32).to_be_bytes());
    ihdr.push(png_bit_depth_number(depth));
    ihdr.push(png_color_number(color));
    ihdr.push(0);
    ihdr.push(0);
    ihdr.push(0);
    let mut out = Vec::with_capacity(compressed.len() + 64);
    out.extend_from_slice(b"\x89PNG\r\n\x1a\n");
    write_chunk(&mut out, b"IHDR", &ihdr);
    // png's write_zlib_encoded_idat splits only above u32::MAX / 2 bytes.
    const MAX_IDAT: usize = (u32::MAX >> 1) as usize;
    for chunk in compressed.chunks(MAX_IDAT) {
        write_chunk(&mut out, b"IDAT", chunk);
    }
    write_chunk(&mut out, b"IEND", &[]);
    std::fs::write(path, &out)
        .map_err(|e| GlazeError::io(format!("cannot write '{}': {e}", path.display())))?;
    Ok(fnv1a64_update(0xcbf2_9ce4_8422_2325, &out))
}

fn push_rgb_row(row: &MapRow, depth: u8, flip_green: bool, out: &mut Vec<u8>) {
    if depth == 16 {
        for p in &row.pixels {
            let g = if flip_green { 1.0 - p[1] } else { p[1] };
            out.extend_from_slice(&to_u16(p[0]).to_be_bytes());
            out.extend_from_slice(&to_u16(g).to_be_bytes());
            out.extend_from_slice(&to_u16(p[2]).to_be_bytes());
        }
    } else {
        for p in &row.pixels {
            let g = if flip_green { 1.0 - p[1] } else { p[1] };
            out.extend_from_slice(&[to_u8(p[0]), to_u8(g), to_u8(p[2])]);
        }
    }
}

fn push_gray_row(row: &MapRow, depth: u8, out: &mut Vec<u8>) {
    if depth == 16 {
        for p in &row.pixels {
            out.extend_from_slice(&to_u16(p[0]).to_be_bytes());
        }
    } else {
        for p in &row.pixels {
            out.push(to_u8(p[0]));
        }
    }
}

fn write_streamed_map_row(
    maps: &StreamedMaps,
    key: &str,
    path: &Path,
    bit_depth: u8,
    convention: NormalConvention,
) -> Result<(usize, usize, u8, &'static str, &'static str, u64)> {
    let (color_space, channels, depth, force_rgb8, is_normal) = match key {
        "basecolor" => ("srgb", "rgb", 8u8, true, false),
        "height" => ("linear", "gray", bit_depth, false, false),
        "normal" => ("linear", "rgb", bit_depth, false, true),
        "roughness" => ("linear", "gray", bit_depth, false, false),
        "metallic" => ("linear", "gray", bit_depth, false, false),
        "ao" => ("linear", "gray", bit_depth, false, false),
        _ => ("linear", "rgb", bit_depth, false, false),
    };
    let flip_green = is_normal && convention == NormalConvention::DirectX;
    let rgb = force_rgb8 || maps.map_row(key, 0)?.color;
    let (color_type, png_depth) = if rgb {
        (
            png::ColorType::Rgb,
            if depth == 16 {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            },
        )
    } else {
        (
            png::ColorType::Grayscale,
            if depth == 16 {
                png::BitDepth::Sixteen
            } else {
                png::BitDepth::Eight
            },
        )
    };
    let hash = write_row_stream(
        path,
        maps.width,
        maps.height,
        color_type,
        png_depth,
        |y, out| {
            let row = maps.map_row(key, y)?;
            if rgb {
                push_rgb_row(&row, depth, flip_green, out);
            } else {
                push_gray_row(&row, depth, out);
            }
            Ok(())
        },
    )?;
    Ok((maps.width, maps.height, depth, color_space, channels, hash))
}

/// Write the custom packed RGBA map by streaming rows from the plan (v2.8.0).
/// Returns `(width, height, bit_depth, fnv1a64)`.
pub fn write_streamed_packed_png(
    path: &Path,
    maps: &StreamedMaps,
) -> Result<(usize, usize, u8, u64)> {
    let pack = maps.channel_pack.as_ref().ok_or_else(|| {
        GlazeError::usage(
            "map 'packed' selected but the project has no enabled channel_pack; enable or add one first",
        )
    })?;
    let depth = if pack.bit_depth == 16 { 16u8 } else { 8u8 };
    let png_depth = if depth == 16 {
        png::BitDepth::Sixteen
    } else {
        png::BitDepth::Eight
    };
    let hash = write_row_stream(
        path,
        maps.width,
        maps.height,
        png::ColorType::Rgba,
        png_depth,
        |y, out| {
            let row = maps.packed_row(y, depth)?;
            if depth == 16 {
                for p in &row.pixels {
                    for c in 0..4 {
                        out.extend_from_slice(&to_u16(p[c].clamp(0.0, 1.0)).to_be_bytes());
                    }
                }
            } else {
                for p in &row.pixels {
                    for c in 0..4 {
                        out.push(to_u8(p[c].clamp(0.0, 1.0)));
                    }
                }
            }
            Ok(())
        },
    )?;
    Ok((maps.width, maps.height, depth, hash))
}

/// Write a PNG row by row for a selected map from a streamed plan using the
/// same single-zlib encoder as `encode_png` (v2.9.0).
pub fn write_streamed_map_png(
    maps: &StreamedMaps,
    key: &str,
    path: &Path,
    bit_depth: u8,
    convention: NormalConvention,
) -> Result<(usize, usize, u8, &'static str, &'static str, u64)> {
    write_streamed_map_row(maps, key, path, bit_depth, convention)
}

/// Row-streamed RGBA/RGB/gray PNG writer that produces the same bytes as
/// `encode_png` for an in-memory `Image` with the same samples (v2.9.0).
pub fn write_streamed_png_rows<F>(
    path: &Path,
    width: usize,
    height: usize,
    color: png::ColorType,
    bit_depth: u8,
    mut fill: F,
) -> Result<u64>
where
    F: FnMut(usize, &mut Vec<u8>) -> Result<()>,
{
    if bit_depth != 8 && bit_depth != 16 {
        return Err(GlazeError::usage(format!(
            "bit depth must be 8 or 16, got {bit_depth}"
        )));
    }
    let depth = if bit_depth == 16 {
        png::BitDepth::Sixteen
    } else {
        png::BitDepth::Eight
    };
    write_row_stream(path, width, height, color, depth, &mut fill)
}

/// Write one 8-bit RGBA/BGRA preset helper PNG row by row (v2.9.0).
pub fn write_streamed_preset_png<F>(
    path: &Path,
    width: usize,
    height: usize,
    color: png::ColorType,
    mut fill: F,
) -> Result<u64>
where
    F: FnMut(usize, &mut Vec<u8>) -> Result<()>,
{
    write_row_stream(
        path,
        width,
        height,
        color,
        png::BitDepth::Eight,
        &mut fill,
    )
}

/// Write the 2x2 tiled base colour preview PNG row by row from the streamed plan.
pub fn write_tiled_preview_streamed_png(path: &Path, maps: &StreamedMaps) -> Result<()> {
    let w = maps.width;
    let h = maps.height;
    let mut fill = |y: usize, out: &mut Vec<u8>| -> Result<()> {
        let src_y = y % h;
        let row = maps.map_row("basecolor", src_y)?;
        let start = out.len();
        push_rgb_row(&row, 8, false, out);
        let half = out[start..].to_vec();
        out.extend_from_slice(&half);
        Ok(())
    };
    write_row_stream_mode(
        path,
        w * 2,
        h * 2,
        png::ColorType::Rgb,
        png::BitDepth::Eight,
        RowPngMode::ChunkedStream,
        &mut fill,
    )?;
    Ok(())
}

/// Write all seven PBR maps from a row-streamed plan, plus a 2x2 tiled base
/// colour preview and `manifest.json`. No whole final f32 map or whole PNG byte
/// buffer exists; every PNG row is encoded directly from the row generator and
/// the FNV-1a manifest hash is computed over the written file (v2.8.0).
pub fn export_streamed_map_set(
    maps: &StreamedMaps,
    name: &str,
    seed: u64,
    out_dir: &Path,
    bit_depth: u8,
    convention: NormalConvention,
) -> Result<ExportManifest> {
    export_streamed_map_set_selected(
        maps, name, seed, out_dir, bit_depth, convention, &MAP_KEYS, true,
    )
}

/// Write a selected subset of the PBR maps from a row-streamed plan.
pub fn export_streamed_map_set_selected(
    maps: &StreamedMaps,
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
    let mut files = Vec::new();
    for key in keys {
        let file = format!("{key}.png");
        let (width, height, depth, color_space, channels, hash) = write_streamed_map_row(
            maps,
            key,
            &out_dir.join(&file),
            bit_depth,
            convention,
        )?;
        files.push(MapEntry {
            name: key.to_string(),
            file,
            channels: channels.to_string(),
            bit_depth: depth,
            color_space: color_space.to_string(),
            width,
            height,
            fnv1a64: format!("{hash:016x}"),
        });
    }
    let preview_tiled = if write_tiled_preview {
        write_tiled_preview_streamed_png(&out_dir.join("preview_tiled.png"), maps)?;
        "preview_tiled.png".to_string()
    } else {
        String::new()
    };
    let manifest = ExportManifest {
        format: "glaze-maps".to_string(),
        version: 1,
        generator: format!("glaze {}", env!("CARGO_PKG_VERSION")),
        material: name.to_string(),
        resolution: maps.height,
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
    // DirectX flips the green channel; OpenGL uses the internal normal map directly.
    let mut normal_owned: Option<Image> = None;
    if convention != NormalConvention::OpenGl {
        normal_owned = Some(normal_for_convention(maps, convention));
    }
    let mut files = Vec::new();
    for key in keys {
        let (image, color_space, channels, depth, force_rgb8): (&Image, &str, &str, u8, bool) =
            match key {
                "basecolor" => (&maps.base_color, "srgb", "rgb", 8, true),
                "height" => (&maps.height, "linear", "gray", bit_depth, false),
                "normal" => (
                    normal_owned.as_ref().unwrap_or(&maps.normal),
                    "linear",
                    "rgb",
                    bit_depth,
                    false,
                ),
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

    // 2x2 tiled base colour preview, written row by row through a streaming PNG
    // writer so the full 8192x8192 image never exists in memory as f32 samples.
    let preview_tiled = if write_tiled_preview {
        write_tiled_preview_png(&out_dir.join("preview_tiled.png"), &maps.base_color)?;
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
            ExportPreset::Unity => "Unity URP/HDRP preset: T_<Name>_BaseColor.png (sRGB RGB), T_<Name>_Normal.png (OpenGL, green up), T_<Name>_MetallicSmoothness.png (linear RGBA: R=metallic, G=AO, B=detail 0.5, A=smoothness=1-roughness) and T_<Name>_AO.png (linear grayscale ambient occlusion). URP: import BaseColor as sRGB, Normal as Normal Map, MetallicSmoothness with R=metallic and A=smoothness (the whole RGBA texture works as a URP metallic map), and AO as a separate occlusion texture. HDRP: assign MetallicSmoothness directly as MaskMap (R=metallic, G=AO, B=detail, A=smoothness). No channel repacking is needed.",
            ExportPreset::Unreal => "Unreal Engine preset: T_<Name>_BC.png (sRGB RGB), T_<Name>_N.png (DirectX normal, green down) and T_<Name>_ORM.png (linear RGB packed ORM: R=ambient occlusion, G=roughness, B=metallic). Import BC with sRGB on, N as Normal Map (DirectX), and ORM with sRGB off and channel packing R=Occlusion, G=Roughness, B=Metallic. No channel repacking is needed.",
            ExportPreset::Gltf => "glTF 2.0 preset: <name>_baseColor.png (sRGB RGB), <name>_normal.png (OpenGL, green up) and <name>_orm.png (linear RGB: R=occlusion, G=roughness, B=metallic). Use <name>_orm.png as both occlusionTexture (R) and metallicRoughnessTexture (G=roughness, B=metallic) in a glTF 2.0 metallic-roughness material. No channel repacking is needed.",
        }
    }

    /// Short machine-readable description of the channel packing written for this preset.
    pub fn packing(self) -> &'static str {
        match self {
            ExportPreset::Unity => {
                "BaseColor=sRGB RGB; Normal=OpenGL RGB; MetallicSmoothness=RGBA(R=metallic,G=AO,B=detail,A=smoothness); AO=linear gray"
            }
            ExportPreset::Unreal => {
                "BC=sRGB RGB; N=DirectX RGB; ORM=linear RGB(R=AO,G=roughness,B=metallic)"
            }
            ExportPreset::Gltf => {
                "baseColor=sRGB RGB; normal=OpenGL RGB; orm=linear RGB(R=occlusion,G=roughness,B=metallic); metallicRoughnessTexture=G=roughness,B=metallic; occlusionTexture=R"
            }
        }
    }

    /// True when this preset flips the green channel of the internal OpenGL normal map.
    pub fn flips_green(self) -> bool {
        self.normal_convention() == NormalConvention::DirectX
    }

    /// Engine family written by this preset.
    pub fn engine(self) -> &'static str {
        match self {
            ExportPreset::Unity => "unity",
            ExportPreset::Unreal => "unreal",
            ExportPreset::Gltf => "gltf",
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

/// Geometry written next to a preset's maps when a displaced OBJ mesh is included.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct PresetMeshInfo {
    pub obj: String,
    pub mtl: String,
    pub vertices: usize,
    pub triangles: usize,
    pub displaced: bool,
    pub files: Vec<String>,
}

/// Result of writing an engine preset.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PresetReport {
    pub preset: String,
    pub engine: String,
    pub material: String,
    pub resolution: usize,
    pub normal_convention: NormalConvention,
    pub normal_flips_green: bool,
    pub packing: String,
    pub files: Vec<PresetFile>,
    pub notes: String,
    pub memory_path: String,
    /// Manifest file written in the export folder (`preset.json`).
    #[serde(default = "default_preset_manifest")]
    pub manifest: String,
    /// Optional displaced OBJ mesh written next to the maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mesh: Option<PresetMeshInfo>,
}

fn default_preset_manifest() -> String {
    "preset.json".to_string()
}

/// Record a displaced OBJ mesh export in the preset manifest (`preset.json`).
/// The mesh files must already be written in `out_dir`.
pub fn attach_preset_mesh(
    report: &mut PresetReport,
    out_dir: &Path,
    mesh: PresetMeshInfo,
) -> Result<()> {
    report.mesh = Some(mesh.clone());
    report.notes = format!(
        "{} Displaced mesh written next to the maps: {} (OBJ + MTL, {} vertices, {} triangles, displaced={}).",
        report.notes, mesh.obj, mesh.vertices, mesh.triangles, mesh.displaced
    );
    let json = serde_json::to_string_pretty(report)
        .map_err(|e| GlazeError::io(format!("cannot serialize preset report: {e}")))?;
    write_bytes(
        &out_dir.join(&report.manifest),
        format!("{json}\n").as_bytes(),
    )?;
    Ok(())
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
            format!("T_{s}_MetallicSmoothness.png"),
            format!("T_{s}_AO.png"),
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

/// Encode an RGBA image as 8-bit PNG with a real alpha channel (all four
/// channels preserved). Used for Unity's MetallicSmoothness mask map.
fn encode_rgba_png(image: &Image) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width as u32, image.height as u32);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let rgba = image.to_rgba();
        let mut bytes = Vec::with_capacity(image.width * image.height * 4);
        for px in rgba.rgba_data() {
            bytes.extend_from_slice(&[to_u8(px[0]), to_u8(px[1]), to_u8(px[2]), to_u8(px[3])]);
        }
        let mut writer = encoder
            .write_header()
            .map_err(|e| GlazeError::io(format!("PNG header failed: {e}")))?;
        writer
            .write_image_data(&bytes)
            .map_err(|e| GlazeError::io(format!("PNG encoding failed: {e}")))?;
    }
    Ok(out)
}

/// Build the Unity URP/HDRP metallic-smoothness map: R=metallic, G=AO,
/// B=detail (0.5), A=smoothness (1 - roughness).
fn unity_metallic_smoothness(maps: &MaterialMaps) -> Image {
    let w = maps.height.width;
    let h = maps.height.height;
    let mut img = Image::new_rgba(w, h, [0.0, 0.0, 0.5, 1.0]);
    let data = img.rgba_data_mut();
    let mut i = 0usize;
    for y in 0..h {
        for x in 0..w {
            let xi = x as isize;
            let yi = y as isize;
            let metallic = maps.metallic.pixel(xi, yi)[0].clamp(0.0, 1.0);
            let ao = maps.ao.pixel(xi, yi)[0].clamp(0.0, 1.0);
            let roughness = maps.roughness.pixel(xi, yi)[0].clamp(0.0, 1.0);
            data[i] = [metallic, ao, 0.5, 1.0 - roughness];
            i += 1;
        }
    }
    img
}

/// Streamed preset export (v2.9.0): writes the same files and bytes as
/// [`export_preset`] directly from a row-streamed plan.
pub fn export_preset_streamed(
    maps: &StreamedMaps,
    name: &str,
    preset: ExportPreset,
    out_dir: &Path,
) -> Result<PresetReport> {
    std::fs::create_dir_all(out_dir)
        .map_err(|e| GlazeError::io(format!("cannot create '{}': {e}", out_dir.display())))?;
    let s = preset_slug(name);
    let size = maps.width;
    let conv = preset.normal_convention();
    let mut files = Vec::new();
    let (base_name, normal_name) = match preset {
        ExportPreset::Unity => (
            format!("T_{s}_BaseColor.png"),
            format!("T_{s}_Normal.png"),
        ),
        ExportPreset::Unreal => (format!("T_{s}_BC.png"), format!("T_{s}_N.png")),
        ExportPreset::Gltf => (format!("{s}_baseColor.png"), format!("{s}_normal.png")),
    };
    let write_map = |key: &str, file: &str, depth: u8| -> Result<()> {
        let (_, _, _, _, _, _) =
            write_streamed_map_row(maps, key, &out_dir.join(file), depth, conv)?;
        Ok(())
    };
    write_map("basecolor", &base_name, 8)?;
    files.push(PresetFile {
        file: base_name,
        role: "basecolor".to_string(),
        channels: "rgb".to_string(),
        color_space: "srgb".to_string(),
        size,
    });
    write_map("normal", &normal_name, 8)?;
    files.push(PresetFile {
        file: normal_name,
        role: "normal".to_string(),
        channels: "rgb".to_string(),
        color_space: "linear".to_string(),
        size,
    });
    match preset {
        ExportPreset::Unity => {
            let ms_name = format!("T_{s}_MetallicSmoothness.png");
            write_streamed_preset_png(
                &out_dir.join(&ms_name),
                size,
                size,
                png::ColorType::Rgba,
                |y, out| {
                    let metallic = maps.map_row("metallic", y)?;
                    let ao = maps.map_row("ao", y)?;
                    let roughness = maps.map_row("roughness", y)?;
                    for x in 0..size {
                        out.extend_from_slice(&[
                            to_u8(metallic.pixels[x][0].clamp(0.0, 1.0)),
                            to_u8(ao.pixels[x][0].clamp(0.0, 1.0)),
                            to_u8(0.5),
                            to_u8(1.0 - roughness.pixels[x][0].clamp(0.0, 1.0)),
                        ]);
                    }
                    Ok(())
                },
            )?;
            files.push(PresetFile {
                file: ms_name,
                role: "metallic_smoothness".to_string(),
                channels: "R=metallic,G=AO,B=detail,A=smoothness".to_string(),
                color_space: "linear".to_string(),
                size,
            });
            let ao_name = format!("T_{s}_AO.png");
            write_map("ao", &ao_name, 8)?;
            files.push(PresetFile {
                file: ao_name,
                role: "ao".to_string(),
                channels: "gray".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
        ExportPreset::Unreal => {
            let orm_name = format!("T_{s}_ORM.png");
            write_map("orm", &orm_name, 8)?;
            files.push(PresetFile {
                file: orm_name,
                role: "orm".to_string(),
                channels: "R=AO,G=roughness,B=metallic".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
        ExportPreset::Gltf => {
            let orm_name = format!("{s}_orm.png");
            write_map("orm", &orm_name, 8)?;
            files.push(PresetFile {
                file: orm_name,
                role: "orm".to_string(),
                channels: "R=occlusion,G=roughness,B=metallic".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
    }
    let report = PresetReport {
        preset: preset.as_str().to_string(),
        engine: preset.engine().to_string(),
        material: name.to_string(),
        resolution: size,
        normal_convention: preset.normal_convention(),
        normal_flips_green: preset.flips_green(),
        packing: preset.packing().to_string(),
        files,
        notes: preset.notes().to_string(),
        memory_path: if size >= 2048 {
            "streaming evaluation (intermediates released)".to_string()
        } else {
            "standard evaluation".to_string()
        },
        manifest: default_preset_manifest(),
        mesh: None,
    };
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize preset report: {e}")))?;
    write_bytes(&out_dir.join("preset.json"), format!("{json}\n").as_bytes())?;
    Ok(report)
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
    let size = maps.height.width;
    let mut files = Vec::new();
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();
    let (base_name, normal_name) = match preset {
        ExportPreset::Unity => (format!("T_{s}_BaseColor.png"), format!("T_{s}_Normal.png")),
        ExportPreset::Unreal => (format!("T_{s}_BC.png"), format!("T_{s}_N.png")),
        ExportPreset::Gltf => (format!("{s}_baseColor.png"), format!("{s}_normal.png")),
    };
    entries.push((base_name.clone(), base_bytes));
    files.push(PresetFile {
        file: base_name,
        role: "basecolor".to_string(),
        channels: "rgb".to_string(),
        color_space: "srgb".to_string(),
        size,
    });
    entries.push((normal_name.clone(), normal_bytes));
    files.push(PresetFile {
        file: normal_name,
        role: "normal".to_string(),
        channels: "rgb".to_string(),
        color_space: "linear".to_string(),
        size,
    });
    match preset {
        ExportPreset::Unity => {
            let ms_name = format!("T_{s}_MetallicSmoothness.png");
            let ms_bytes = encode_rgba_png(&unity_metallic_smoothness(maps))?;
            entries.push((ms_name.clone(), ms_bytes));
            files.push(PresetFile {
                file: ms_name,
                role: "metallic_smoothness".to_string(),
                channels: "R=metallic,G=AO,B=detail,A=smoothness".to_string(),
                color_space: "linear".to_string(),
                size,
            });
            let ao_name = format!("T_{s}_AO.png");
            let ao_bytes = encode_png(&maps.ao, 8, false)?;
            entries.push((ao_name.clone(), ao_bytes));
            files.push(PresetFile {
                file: ao_name,
                role: "ao".to_string(),
                channels: "gray".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
        ExportPreset::Unreal => {
            let orm_name = format!("T_{s}_ORM.png");
            let orm_bytes = encode_png(&maps.orm, 8, false)?;
            entries.push((orm_name.clone(), orm_bytes));
            files.push(PresetFile {
                file: orm_name,
                role: "orm".to_string(),
                channels: "R=AO,G=roughness,B=metallic".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
        ExportPreset::Gltf => {
            let orm_name = format!("{s}_orm.png");
            let orm_bytes = encode_png(&maps.orm, 8, false)?;
            entries.push((orm_name.clone(), orm_bytes));
            files.push(PresetFile {
                file: orm_name,
                role: "orm".to_string(),
                channels: "R=occlusion,G=roughness,B=metallic".to_string(),
                color_space: "linear".to_string(),
                size,
            });
        }
    }
    for (file, bytes) in &entries {
        write_bytes(&out_dir.join(file), bytes)?;
    }
    let report = PresetReport {
        preset: preset.as_str().to_string(),
        engine: preset.engine().to_string(),
        material: name.to_string(),
        resolution: size,
        normal_convention: preset.normal_convention(),
        normal_flips_green: preset.flips_green(),
        packing: preset.packing().to_string(),
        files,
        notes: preset.notes().to_string(),
        memory_path: if size >= 2048 {
            "streaming evaluation (intermediates released)".to_string()
        } else {
            "standard evaluation".to_string()
        },
        manifest: default_preset_manifest(),
        mesh: None,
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

pub(crate) fn zip_stored(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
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

/// Read a stored-only ZIP archive (as written by [`zip_stored`]) into name/bytes
/// pairs. Rejects truncated data, unsupported compression, CRC mismatches and
/// duplicate names with a plain reason.
pub(crate) fn zip_read_stored(bytes: &[u8]) -> Result<Vec<(String, Vec<u8>)>> {
    let mut out: Vec<(String, Vec<u8>)> = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    let mut pos = 0usize;
    while pos + 4 <= bytes.len() {
        let sig = u32::from_le_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]]);
        if sig == 0x0201_4b50 || sig == 0x0605_4b50 {
            break;
        }
        if sig != 0x0403_4b50 {
            return Err(GlazeError::validation(
                "invalid recipe pack: bad zip local file header",
            ));
        }
        if pos + 30 > bytes.len() {
            return Err(GlazeError::validation(
                "invalid recipe pack: truncated zip header",
            ));
        }
        let method = u16::from_le_bytes([bytes[pos + 8], bytes[pos + 9]]);
        let crc = u32::from_le_bytes([
            bytes[pos + 14],
            bytes[pos + 15],
            bytes[pos + 16],
            bytes[pos + 17],
        ]);
        let comp_size = u32::from_le_bytes([
            bytes[pos + 18],
            bytes[pos + 19],
            bytes[pos + 20],
            bytes[pos + 21],
        ]) as usize;
        let name_len = u16::from_le_bytes([bytes[pos + 26], bytes[pos + 27]]) as usize;
        let extra_len = u16::from_le_bytes([bytes[pos + 28], bytes[pos + 29]]) as usize;
        let data_start = pos + 30 + name_len + extra_len;
        let data_end = data_start + comp_size;
        if data_end > bytes.len() {
            return Err(GlazeError::validation(
                "invalid recipe pack: truncated zip entry data",
            ));
        }
        if method != 0 {
            return Err(GlazeError::validation(
                "invalid recipe pack: compressed zip entries are not supported; use a stored pack",
            ));
        }
        let name = String::from_utf8_lossy(&bytes[pos + 30..pos + 30 + name_len]).to_string();
        let data = bytes[data_start..data_end].to_vec();
        if crc32(&data) != crc {
            return Err(GlazeError::validation(format!(
                "invalid recipe pack: CRC mismatch in entry \"{name}\""
            )));
        }
        if !seen.insert(name.clone()) {
            return Err(GlazeError::validation(format!(
                "invalid recipe pack: duplicate entry \"{name}\""
            )));
        }
        out.push((name, data));
        pos = data_end;
    }
    if out.is_empty() {
        return Err(GlazeError::validation(
            "invalid recipe pack: zip archive has no entries",
        ));
    }
    Ok(out)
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
            packed: None,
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
        for (preset, expected, expected_files) in [
            (ExportPreset::Unity, "T_Hero_Rock_BaseColor.png", 4),
            (ExportPreset::Unreal, "T_Hero_Rock_BC.png", 3),
            (ExportPreset::Gltf, "Hero_Rock_baseColor.png", 3),
        ] {
            let out = dir.join(preset.as_str());
            let report = export_preset(&maps, "Hero Rock", preset, &out).unwrap();
            assert_eq!(report.preset, preset.as_str());
            assert_eq!(report.resolution, 16);
            assert_eq!(report.files.len(), expected_files);
            assert!(out.join(expected).exists(), "missing {expected}");
            assert!(out.join("preset.json").exists());
            let names = preset_file_names("Hero Rock", preset);
            assert_eq!(names[0], expected);
            assert!(report.memory_path.contains("standard"));
            assert_eq!(report.normal_flips_green, preset.flips_green());
            assert!(!report.packing.is_empty());
        }
        let unity = export_preset(&maps, "Hero Rock", ExportPreset::Unity, &dir.join("u")).unwrap();
        assert_eq!(unity.files[1].role, "normal");
        assert_eq!(unity.files[2].role, "metallic_smoothness");
        assert_eq!(
            unity.files[2].channels,
            "R=metallic,G=AO,B=detail,A=smoothness"
        );
        assert_eq!(unity.files[3].role, "ao");
        assert_eq!(
            map_png_size(&dir.join("u").join("T_Hero_Rock_Normal.png")),
            (16, 16)
        );
        let unreal =
            export_preset(&maps, "Hero Rock", ExportPreset::Unreal, &dir.join("e")).unwrap();
        assert!(unreal.normal_flips_green);
        assert_eq!(unreal.files[2].channels, "R=AO,G=roughness,B=metallic");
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
        packed: None };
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
