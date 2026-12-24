//! Image file input for the `image` node (v2.5.0).
//!
//! Reads PNG (8-bit and 16-bit), TIFF (8-bit and 16-bit) and OpenEXR
//! (half-float and float) files into an in-memory [`LoadedImage`]. The loader
//! keeps the raw decoded values in Glaze's colour image space (RGBA, values
//! clamped to 0..=1) and records the file format, bit depth, sample type and
//! channel count. [`evaluate_image_node`] resamples a loaded image to a node
//! output size with tileable wrap or clamped edges and applies the requested
//! colour space: sRGB input is copied as-is, linear input is converted to
//! sRGB-encoded colour values so the downstream graph keeps Glaze's colour
//! convention. [`linear_gray_from_color`] produces the linear grayscale output.

use crate::error::{GlazeError, Result};
use crate::image::Image;
use crate::interchange::{linear_to_srgb, srgb_to_linear};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufReader, Read};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

static IMAGE_DECODES: AtomicU64 = AtomicU64::new(0);
static IMAGE_CACHE_HITS: AtomicU64 = AtomicU64::new(0);
static IMAGE_DISK_HITS: AtomicU64 = AtomicU64::new(0);
static IMAGE_DISK_MISSES: AtomicU64 = AtomicU64::new(0);
static IMAGE_DISK_HIT_NS: AtomicU64 = AtomicU64::new(0);
static IMAGE_DISK_MISS_NS: AtomicU64 = AtomicU64::new(0);

/// Process-wide image decode counters since the last [`reset_image_decode_counters`].
/// `decodes` counts real file decodes; `hits` counts image nodes that reused a
/// decoded image from the cache of the same evaluation run.
pub fn image_decode_counters() -> (u64, u64) {
    (
        IMAGE_DECODES.load(Ordering::Relaxed),
        IMAGE_CACHE_HITS.load(Ordering::Relaxed),
    )
}

/// Reset the process-wide image decode counters to zero.
pub fn reset_image_decode_counters() {
    IMAGE_DECODES.store(0, Ordering::Relaxed);
    IMAGE_CACHE_HITS.store(0, Ordering::Relaxed);
}

/// Process-wide on-disk image cache counters since the last reset:
/// `(hits, misses, hit_nanos, miss_nanos)`. `misses` counts cache lookups that
/// had to decode the file; `miss_nanos` covers decode plus cache store.
pub fn image_disk_cache_counters() -> (u64, u64, u64, u64) {
    (
        IMAGE_DISK_HITS.load(Ordering::Relaxed),
        IMAGE_DISK_MISSES.load(Ordering::Relaxed),
        IMAGE_DISK_HIT_NS.load(Ordering::Relaxed),
        IMAGE_DISK_MISS_NS.load(Ordering::Relaxed),
    )
}

/// Reset the process-wide on-disk image cache hit/miss counters and timings.
pub fn reset_image_disk_cache_counters() {
    IMAGE_DISK_HITS.store(0, Ordering::Relaxed);
    IMAGE_DISK_MISSES.store(0, Ordering::Relaxed);
    IMAGE_DISK_HIT_NS.store(0, Ordering::Relaxed);
    IMAGE_DISK_MISS_NS.store(0, Ordering::Relaxed);
}

/// Resolve an image node path against the project folder.
///
/// An absolute path is used as written. A relative path is resolved against the
/// project folder when the file exists there; otherwise it falls back to the
/// current working directory. The returned path is the one actually loaded (or the
/// project-relative candidate when neither location has the file).
pub fn resolve_image_path(project_base: Option<&Path>, raw: &str) -> PathBuf {
    let path = Path::new(raw);
    if path.is_absolute() {
        return path.to_path_buf();
    }
    if let Some(base) = project_base {
        let candidate = base.join(path);
        if candidate.is_file() {
            return candidate;
        }
        if path.is_file() {
            return path.to_path_buf();
        }
        return candidate;
    }
    path.to_path_buf()
}

/// Rewrite an absolute image path to a project-relative path when the image lives
/// inside the folder that contains the project file (or a subfolder of it).
/// Returns `None` when the image is outside that folder, so the caller keeps the
/// absolute path unchanged and resolution stays lossless.
pub fn relativize_image_path(project_file: &Path, raw: &str) -> Option<String> {
    let image = Path::new(raw);
    if !image.is_absolute() {
        return None;
    }
    let project_dir = match project_file.parent() {
        Some(p) if !p.as_os_str().is_empty() => p.to_path_buf(),
        _ => PathBuf::from("."),
    };
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let dir_abs = std::fs::canonicalize(&project_dir).unwrap_or_else(|_| {
        if project_dir.is_absolute() {
            project_dir.clone()
        } else {
            cwd.join(&project_dir)
        }
    });
    let image_abs = std::fs::canonicalize(image).unwrap_or_else(|_| image.to_path_buf());
    let dir_parts: Vec<Component<'_>> = dir_abs.components().collect();
    let img_parts: Vec<Component<'_>> = image_abs.components().collect();
    if dir_parts.is_empty() || img_parts.len() <= dir_parts.len() {
        return None;
    }
    if img_parts[..dir_parts.len()] != dir_parts[..] {
        return None;
    }
    let rel: PathBuf = img_parts[dir_parts.len()..].iter().collect();
    if rel.as_os_str().is_empty() {
        return None;
    }
    Some(rel.to_string_lossy().replace('\\', "/"))
}

/// Decoded-image cache shared by every node of one evaluation run.
#[derive(Default)]
pub struct ImageDecodeCache {
    entries: HashMap<PathBuf, Arc<LoadedImage>>,
    /// Real file decodes made through this cache.
    pub decodes: u64,
    /// Image nodes served from this cache without a new decode.
    pub hits: u64,
}

/// Shared handle to a per-evaluation image decode cache.
pub type SharedImageCache = Arc<Mutex<ImageDecodeCache>>;

/// Create an empty decode cache for one evaluation run.
pub fn new_image_cache() -> SharedImageCache {
    Arc::new(Mutex::new(ImageDecodeCache::default()))
}

/// Load an image node path with the per-evaluation decode cache. Multiple image
/// nodes, or one image node evaluated several times (layers, baked stacks,
/// iterations), that resolve to the same file decode it once per run.
pub fn load_image_cached(
    project_base: Option<&Path>,
    raw: &str,
    cache: &SharedImageCache,
) -> Result<(Arc<LoadedImage>, PathBuf)> {
    let resolved = resolve_image_path(project_base, raw);
    let key = std::fs::canonicalize(&resolved).unwrap_or_else(|_| resolved.clone());
    // Decode while holding the cache lock: concurrent image nodes that resolve to the
    // same file in one evaluation wave wait, then reuse the decoded image, so the file
    // is decoded exactly once per run.
    let mut guard = cache.lock().map_err(|_| {
        GlazeError::evaluation("image decode cache lock was poisoned")
    })?;
    if let Some(hit) = guard.entries.get(&key).cloned() {
        guard.hits += 1;
        IMAGE_CACHE_HITS.fetch_add(1, Ordering::Relaxed);
        return Ok((hit, resolved));
    }
    guard.decodes += 1;
    IMAGE_DECODES.fetch_add(1, Ordering::Relaxed);
    let config = crate::image_cache::ImageCacheConfig::from_env();
    let loaded = if config.max_bytes == 0 {
        load_image_file(&resolved)?
    } else {
        let hash = crate::image_cache::sha256_file_hex(&resolved)?;
        let started = Instant::now();
        if let Some(cached) = crate::image_cache::load_cached_image(&hash, &config) {
            let elapsed = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            IMAGE_DISK_HITS.fetch_add(1, Ordering::Relaxed);
            IMAGE_DISK_HIT_NS.fetch_add(elapsed, Ordering::Relaxed);
            cached
        } else {
            let decoded = load_image_file(&resolved)?;
            // Cache writes are best effort: a read-only cache folder must not fail evaluation.
            let _ = crate::image_cache::store_cached_image(&hash, &decoded, &config);
            let elapsed = started.elapsed().as_nanos().min(u64::MAX as u128) as u64;
            IMAGE_DISK_MISSES.fetch_add(1, Ordering::Relaxed);
            IMAGE_DISK_MISS_NS.fetch_add(elapsed, Ordering::Relaxed);
            decoded
        }
    };
    let loaded = Arc::new(loaded);
    guard.entries.insert(key, loaded.clone());
    Ok((loaded, resolved))
}

/// Colour space of the values stored in an image file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageColorSpace {
    /// Values are sRGB-encoded colour (the default for colour textures).
    Srgb,
    /// Values are linear light; converted to sRGB when stored in colour images.
    Linear,
}

impl ImageColorSpace {
    /// Parse `srgb` or `linear` (case-insensitive).
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "srgb" | "s-rgb" | "color" | "colour" => Ok(ImageColorSpace::Srgb),
            "linear" | "lin" | "raw" => Ok(ImageColorSpace::Linear),
            other => Err(GlazeError::usage(format!(
                "unknown image colour space '{other}': use srgb or linear"
            ))),
        }
    }

    /// Lowercase name used in project files, CLI flags and JSON reports.
    pub fn as_str(self) -> &'static str {
        match self {
            ImageColorSpace::Srgb => "srgb",
            ImageColorSpace::Linear => "linear",
        }
    }
}

/// How out-of-range sample coordinates behave when an image node resamples.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageWrap {
    /// Tileable wrap: sampling crosses edges continuously (default).
    Tile,
    /// Clamp to the edge pixels.
    Clamp,
}

impl ImageWrap {
    /// Parse `tile`/`wrap` or `clamp`/`edge` (case-insensitive).
    pub fn parse(text: &str) -> Result<Self> {
        match text.trim().to_ascii_lowercase().as_str() {
            "tile" | "wrap" | "repeat" => Ok(ImageWrap::Tile),
            "clamp" | "edge" | "clamped" => Ok(ImageWrap::Clamp),
            other => Err(GlazeError::usage(format!(
                "unknown image wrap mode '{other}': use tile or clamp"
            ))),
        }
    }

    /// Lowercase name used in project files, CLI flags and JSON reports.
    pub fn as_str(self) -> &'static str {
        match self {
            ImageWrap::Tile => "tile",
            ImageWrap::Clamp => "clamp",
        }
    }
}

/// Largest accepted image dimension in pixels.
pub const MAX_IMAGE_DIMENSION: usize = 16384;

/// A decoded image file: raw samples as an RGBA colour [`Image`] plus source metadata.
#[derive(Debug, Clone, PartialEq)]
pub struct LoadedImage {
    /// Decoded pixels as RGBA colour, raw sample values clamped to 0..=1.
    pub image: Image,
    pub width: usize,
    pub height: usize,
    /// `png`, `tiff` or `exr`.
    pub format: String,
    /// Bits per sample: 8, 16 or 32.
    pub bit_depth: u8,
    /// `uint`, `float16`, `float32` or `uint32`.
    pub sample_type: String,
    /// Source channel count (1..=4).
    pub channels: u8,
    /// True when the source file has an alpha channel.
    pub has_alpha: bool,
}

fn check_dimensions(path: &Path, width: usize, height: usize) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(GlazeError::parse(format!(
            "image '{}' has an empty size ({}x{})",
            path.display(),
            width,
            height
        )));
    }
    if width > MAX_IMAGE_DIMENSION || height > MAX_IMAGE_DIMENSION {
        return Err(GlazeError::validation(format!(
            "image '{}' is {}x{}, larger than the {} px limit",
            path.display(),
            width,
            height,
            MAX_IMAGE_DIMENSION
        )));
    }
    Ok(())
}

/// Detect the image format from the file extension, falling back to magic bytes.
fn detect_format(path: &Path) -> Option<&'static str> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "png" => return Some("png"),
        "tif" | "tiff" => return Some("tiff"),
        "exr" => return Some("exr"),
        _ => {}
    }
    let mut head = [0u8; 4];
    let mut file = std::fs::File::open(path).ok()?;
    let n = file.read(&mut head).ok()?;
    if n >= 4 {
        if &head[..4] == b"\x89PNG" {
            return Some("png");
        }
        if &head[..2] == b"II" && head[2] == 0x2a && head[3] == 0x00 {
            return Some("tiff");
        }
        if &head[..2] == b"MM" && head[2] == 0x00 && head[3] == 0x2a {
            return Some("tiff");
        }
        if head == [0x76, 0x2f, 0x31, 0x01] {
            return Some("exr");
        }
    }
    None
}

/// Load and decode a PNG, TIFF or OpenEXR file from disk.
///
/// The format is chosen by extension (`.png`, `.tif`/`.tiff`, `.exr`) and falls
/// back to the file signature. The returned image is always an RGBA colour
/// [`Image`] with the raw decoded sample values clamped to 0..=1.
pub fn load_image_file(path: &Path) -> Result<LoadedImage> {
    let meta = std::fs::metadata(path).map_err(|e| {
        GlazeError::io(format!("cannot read image '{}': {e}", path.display()))
    })?;
    if !meta.is_file() {
        return Err(GlazeError::io(format!(
            "image path '{}' is not a file",
            path.display()
        )));
    }
    if meta.len() == 0 {
        return Err(GlazeError::parse(format!(
            "image '{}' is empty",
            path.display()
        )));
    }
    let format = detect_format(path).ok_or_else(|| {
        GlazeError::usage(format!(
            "unsupported image '{}': use a PNG (.png), TIFF (.tif/.tiff) or OpenEXR (.exr) file",
            path.display()
        ))
    })?;
    let loaded = match format {
        "png" => load_png(path)?,
        "tiff" => load_tiff(path)?,
        "exr" => load_exr(path)?,
        _ => unreachable!(),
    };
    check_dimensions(path, loaded.width, loaded.height)?;
    Ok(loaded)
}

fn rgba_from_channels(
    width: usize,
    height: usize,
    format: &str,
    bit_depth: u8,
    sample_type: &str,
    channels: u8,
    values: &[f32],
) -> LoadedImage {
    let n = width * height;
    let mut image = Image::new_rgba(width, height, [0.0, 0.0, 0.0, 1.0]);
    let data = image.rgba_data_mut();
    match channels {
        1 => {
            for i in 0..n {
                let g = values[i].clamp(0.0, 1.0);
                data[i] = [g, g, g, 1.0];
            }
        }
        2 => {
            for i in 0..n {
                let g = values[i * 2].clamp(0.0, 1.0);
                let a = values[i * 2 + 1].clamp(0.0, 1.0);
                data[i] = [g, g, g, a];
            }
        }
        3 => {
            for i in 0..n {
                data[i] = [
                    values[i * 3].clamp(0.0, 1.0),
                    values[i * 3 + 1].clamp(0.0, 1.0),
                    values[i * 3 + 2].clamp(0.0, 1.0),
                    1.0,
                ];
            }
        }
        _ => {
            for i in 0..n {
                data[i] = [
                    values[i * 4].clamp(0.0, 1.0),
                    values[i * 4 + 1].clamp(0.0, 1.0),
                    values[i * 4 + 2].clamp(0.0, 1.0),
                    values[i * 4 + 3].clamp(0.0, 1.0),
                ];
            }
        }
    }
    LoadedImage {
        image,
        width,
        height,
        format: format.to_string(),
        bit_depth,
        sample_type: sample_type.to_string(),
        channels,
        has_alpha: channels == 2 || channels == 4,
    }
}

fn load_png(path: &Path) -> Result<LoadedImage> {
    let file = std::fs::File::open(path)
        .map_err(|e| GlazeError::io(format!("cannot read image '{}': {e}", path.display())))?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    // Expand palette and low bit-depth grayscale to 8/16-bit gray/RGB/RGBA and
    // turn tRNS chunks into a real alpha channel.
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(|e| {
        GlazeError::parse(format!("cannot decode PNG '{}': {e}", path.display()))
    })?;
    let info = reader.info();
    let width = info.width as usize;
    let height = info.height as usize;
    check_dimensions(path, width, height)?;
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let frame = reader.next_frame(&mut buf).map_err(|e| {
        GlazeError::parse(format!("cannot decode PNG '{}': {e}", path.display()))
    })?;
    let bytes = &buf[..frame.buffer_size()];
    let (channels, bit_depth) = match frame.color_type {
        png::ColorType::Grayscale => (1u8, frame.bit_depth),
        png::ColorType::GrayscaleAlpha => (2u8, frame.bit_depth),
        png::ColorType::Rgb => (3u8, frame.bit_depth),
        png::ColorType::Rgba => (4u8, frame.bit_depth),
        png::ColorType::Indexed => {
            return Err(GlazeError::parse(format!(
                "PNG '{}' uses an indexed palette that could not be expanded",
                path.display()
            )))
        }
    };
    let n = width * height * channels as usize;
    let mut values = Vec::with_capacity(n);
    match bit_depth {
        png::BitDepth::Eight => {
            if bytes.len() < n {
                return Err(GlazeError::parse(format!(
                    "PNG '{}' decoded fewer samples than expected",
                    path.display()
                )));
            }
            values.extend(bytes[..n].iter().map(|&b| b as f32 / 255.0));
            Ok(rgba_from_channels(
                width, height, "png", 8, "uint", channels, &values,
            ))
        }
        png::BitDepth::Sixteen => {
            if bytes.len() < n * 2 {
                return Err(GlazeError::parse(format!(
                    "PNG '{}' decoded fewer 16-bit samples than expected",
                    path.display()
                )));
            }
            for pair in bytes[..n * 2].chunks_exact(2) {
                let v = u16::from_be_bytes([pair[0], pair[1]]);
                values.push(v as f32 / 65535.0);
            }
            Ok(rgba_from_channels(
                width, height, "png", 16, "uint", channels, &values,
            ))
        }
        other => Err(GlazeError::parse(format!(
            "PNG '{}' has unsupported bit depth {:?}: use 8-bit or 16-bit",
            path.display(),
            other
        ))),
    }
}

fn load_tiff(path: &Path) -> Result<LoadedImage> {
    let file = std::fs::File::open(path)
        .map_err(|e| GlazeError::io(format!("cannot read image '{}': {e}", path.display())))?;
    let mut dec = tiff::decoder::Decoder::new(BufReader::new(file)).map_err(|e| {
        GlazeError::parse(format!("cannot decode TIFF '{}': {e}", path.display()))
    })?;
    let (w, h) = dec.dimensions().map_err(|e| {
        GlazeError::parse(format!("cannot decode TIFF '{}': {e}", path.display()))
    })?;
    let (width, height) = (w as usize, h as usize);
    check_dimensions(path, width, height)?;
    let color = dec.colortype().map_err(|e| {
        GlazeError::parse(format!("cannot decode TIFF '{}': {e}", path.display()))
    })?;
    let channels: u8 = match color {
        tiff::ColorType::Gray(_) => 1,
        tiff::ColorType::GrayA(_) => 2,
        tiff::ColorType::RGB(_) => 3,
        tiff::ColorType::RGBA(_) => 4,
        other => {
            return Err(GlazeError::parse(format!(
                "TIFF '{}' has unsupported colour type {:?}: use grayscale, RGB or RGBA",
                path.display(),
                other
            )))
        }
    };
    let result = dec.read_image().map_err(|e| {
        GlazeError::parse(format!("cannot decode TIFF '{}': {e}", path.display()))
    })?;
    let n = width * height * channels as usize;
    let (bit_depth, sample_type, values): (u8, &str, Vec<f32>) = match result {
        tiff::decoder::DecodingResult::U8(v) => {
            if v.len() < n {
                return Err(GlazeError::parse(format!(
                    "TIFF '{}' decoded fewer samples than expected",
                    path.display()
                )));
            }
            (8, "uint", v[..n].iter().map(|&b| b as f32 / 255.0).collect())
        }
        tiff::decoder::DecodingResult::U16(v) => {
            if v.len() < n {
                return Err(GlazeError::parse(format!(
                    "TIFF '{}' decoded fewer samples than expected",
                    path.display()
                )));
            }
            (
                16,
                "uint",
                v[..n].iter().map(|&b| b as f32 / 65535.0).collect(),
            )
        }
        other => {
            let _ = other;
            return Err(GlazeError::parse(format!(
                "TIFF '{}' has unsupported sample storage: use 8-bit or 16-bit unsigned integer samples",
                path.display()
            )));
        }
    };
    Ok(rgba_from_channels(
        width,
        height,
        "tiff",
        bit_depth,
        sample_type,
        channels,
        &values,
    ))
}

fn load_exr(path: &Path) -> Result<LoadedImage> {
    use exr::prelude::*;
    let file = std::fs::File::open(path)
        .map_err(|e| GlazeError::io(format!("cannot read image '{}': {e}", path.display())))?;
    let read_result = read()
        .no_deep_data()
        .largest_resolution_level()
        .all_channels()
        .first_valid_layer()
        .all_attributes()
        .from_buffered(BufReader::new(file));
    let image = read_result.map_err(|e| {
        GlazeError::parse(format!("cannot decode OpenEXR '{}': {e}", path.display()))
    })?;
    let layer = &image.layer_data;
    let width = layer.size.width();
    let height = layer.size.height();
    check_dimensions(path, width, height)?;
    let n = width * height;
    // Index channels by lowercase name; also keep the sorted order as a fallback.
    let mut by_name: BTreeMap<String, &FlatSamples> = BTreeMap::new();
    let mut ordered: Vec<(String, &FlatSamples)> = Vec::new();
    let mut all_half = true;
    let mut all_float = true;
    for ch in &layer.channel_data.list {
        let name = ch.name.to_string();
        let key = name.to_ascii_lowercase();
        by_name.insert(key.clone(), &ch.sample_data);
        ordered.push((key, &ch.sample_data));
        match ch.sample_data {
            FlatSamples::F16(_) => all_float = false,
            FlatSamples::F32(_) => all_half = false,
            FlatSamples::U32(_) => {
                all_half = false;
                all_float = false;
            }
        }
    }
    let get = |name: &str| by_name.get(name).copied();
    let r_ch = get("r").or_else(|| get("red"));
    let g_ch = get("g").or_else(|| get("green"));
    let b_ch = get("b").or_else(|| get("blue"));
    let a_ch = get("a").or_else(|| get("alpha"));
    let y_ch = get("y").or_else(|| get("luma")).or_else(|| get("luminance"));

    let (channels, pick): (u8, Vec<&FlatSamples>) = if let (Some(r), Some(g), Some(b)) =
        (r_ch, g_ch, b_ch)
    {
        if let Some(a) = a_ch {
            (4, vec![r, g, b, a])
        } else {
            (3, vec![r, g, b])
        }
    } else if let Some(y) = y_ch {
        if let Some(a) = a_ch {
            (2, vec![y, a])
        } else {
            (1, vec![y])
        }
    } else if ordered.len() == 1 && ordered[0].0 == "a" {
        (1, vec![ordered[0].1])
    } else if ordered.len() >= 3 {
        let list: Vec<&FlatSamples> = ordered.iter().take(4).map(|(_, s)| *s).collect();
        (list.len() as u8, list)
    } else if !ordered.is_empty() {
        let list: Vec<&FlatSamples> = ordered.iter().map(|(_, s)| *s).collect();
        (list.len() as u8, list)
    } else {
        return Err(GlazeError::parse(format!(
            "OpenEXR '{}' has no channels",
            path.display()
        )));
    };

    // Convert each chosen channel to f32 samples in row-major order (row 0 = top).
    let mut planes: Vec<Vec<f32>> = Vec::with_capacity(pick.len());
    let mut used_half = true;
    let mut used_float = true;
    let mut used_uint = false;
    for samples in &pick {
        let expected = samples.len();
        if expected != n {
            return Err(GlazeError::parse(format!(
                "OpenEXR '{}' channel has {} samples, expected {}x{} = {}",
                path.display(),
                expected,
                width,
                height,
                n
            )));
        }
        match samples {
            FlatSamples::F16(_) => used_float = false,
            FlatSamples::F32(_) => used_half = false,
            FlatSamples::U32(_) => {
                used_half = false;
                used_float = false;
                used_uint = true;
            }
        }
        planes.push(samples.values_as_f32().collect());
    }
    let mut values = vec![0.0f32; n * channels as usize];
    let ch_count = channels as usize;
    for y in 0..height {
        for x in 0..width {
            let idx = y * width + x;
            let out = idx * ch_count;
            match channels {
                1 => {
                    let v = planes[0][idx].clamp(0.0, 1.0);
                    values[out] = v;
                }
                2 => {
                    let v = planes[0][idx].clamp(0.0, 1.0);
                    values[out] = v;
                    values[out + 1] = planes[1][idx].clamp(0.0, 1.0);
                }
                3 => {
                    for c in 0..3 {
                        values[out + c] = planes[c][idx].clamp(0.0, 1.0);
                    }
                }
                _ => {
                    for c in 0..4 {
                        values[out + c] = planes[c][idx].clamp(0.0, 1.0);
                    }
                }
            }
        }
    }
    let (bit_depth, sample_type) = if used_uint {
        (32u8, "uint32")
    } else if used_half && !used_float {
        (16, "float16")
    } else {
        (32, "float32")
    };
    let _ = (all_half, all_float);
    Ok(rgba_from_channels(
        width,
        height,
        "exr",
        bit_depth,
        sample_type,
        channels,
        &values,
    ))
}

/// Bilinear sample with coordinates clamped to the image edges.
fn sample_clamped(image: &Image, u: f32, v: f32) -> [f32; 4] {
    let w = image.width as f32;
    let h = image.height as f32;
    let x = (u * w - 0.5).clamp(0.0, (image.width.saturating_sub(1)) as f32);
    let y = (v * h - 0.5).clamp(0.0, (image.height.saturating_sub(1)) as f32);
    let x0 = x.floor();
    let y0 = y.floor();
    let fx = x - x0;
    let fy = y - y0;
    let (xi, yi) = (x0 as isize, y0 as isize);
    let xmax = image.width.saturating_sub(1) as isize;
    let ymax = image.height.saturating_sub(1) as isize;
    let clamp_x = |i: isize| i.clamp(0, xmax);
    let clamp_y = |i: isize| i.clamp(0, ymax);
    let p00 = image.pixel(clamp_x(xi), clamp_y(yi));
    let p10 = image.pixel(clamp_x(xi + 1), clamp_y(yi));
    let p01 = image.pixel(clamp_x(xi), clamp_y(yi + 1));
    let p11 = image.pixel(clamp_x(xi + 1), clamp_y(yi + 1));
    let mut out = [0.0f32; 4];
    for c in 0..4 {
        let top = p00[c] + (p10[c] - p00[c]) * fx;
        let bot = p01[c] + (p11[c] - p01[c]) * fx;
        out[c] = top + (bot - top) * fy;
    }
    out
}

/// Resample a loaded image to `width x height` pixels for an image node.
///
/// Sampling uses bilinear filtering at pixel centres. `ImageWrap::Tile` wraps
/// continuously at the edges (the image tiles seamlessly by construction);
/// `ImageWrap::Clamp` repeats the edge pixels. With `ImageColorSpace::Srgb` the
/// raw file values are copied into the colour channels as-is. With
/// `ImageColorSpace::Linear` each RGB channel is converted from linear light to
/// sRGB so the returned RGBA [`Image`] follows Glaze's colour convention; alpha
/// stays unchanged.
pub fn evaluate_image_node(
    loaded: &LoadedImage,
    width: usize,
    height: usize,
    color_space: ImageColorSpace,
    wrap: ImageWrap,
) -> Image {
    let mut out = Image::new_rgba(width, height, [0.0, 0.0, 0.0, 1.0]);
    let data = out.rgba_data_mut();
    let convert = color_space == ImageColorSpace::Linear;
    let mut idx = 0usize;
    for y in 0..height {
        let v = (y as f32 + 0.5) / height as f32;
        for x in 0..width {
            let u = (x as f32 + 0.5) / width as f32;
            let src = match wrap {
                ImageWrap::Tile => loaded.image.sample(u, v),
                ImageWrap::Clamp => sample_clamped(&loaded.image, u, v),
            };
            let mut px = [0.0f32; 4];
            if convert {
                px[0] = linear_to_srgb(src[0]);
                px[1] = linear_to_srgb(src[1]);
                px[2] = linear_to_srgb(src[2]);
            } else {
                px[0] = src[0];
                px[1] = src[1];
                px[2] = src[2];
            }
            px[3] = src[3];
            data[idx] = [
                px[0].clamp(0.0, 1.0),
                px[1].clamp(0.0, 1.0),
                px[2].clamp(0.0, 1.0),
                px[3].clamp(0.0, 1.0),
            ];
            idx += 1;
        }
    }
    out
}

/// Build a linear grayscale image from a colour image that stores sRGB-encoded
/// RGB values: decode each channel to linear light, then take the Rec. 709 luma.
pub fn linear_gray_from_color(image: &Image) -> Image {
    let w = image.width;
    let h = image.height;
    let mut out = Image::new_gray(w, h, 0.0);
    if !image.color {
        return image.clone();
    }
    let data = out.gray_data_mut();
    for (i, px) in image.rgba_data().iter().enumerate() {
        let r = srgb_to_linear(px[0].clamp(0.0, 1.0));
        let g = srgb_to_linear(px[1].clamp(0.0, 1.0));
        let b = srgb_to_linear(px[2].clamp(0.0, 1.0));
        data[i] = (0.2126 * r + 0.7152 * g + 0.0722 * b).clamp(0.0, 1.0);
    }
    out
}

/// Alias of [`linear_gray_from_color`] for callers that work with RGBA images.
pub fn linear_gray_from_rgba(image: &Image) -> Image {
    linear_gray_from_color(image)
}

/// Extract the alpha channel of an RGBA image as a linear grayscale image
/// (alpha 1.0 for grayscale images).
pub fn alpha_from_rgba(image: &Image) -> Image {
    let w = image.width;
    let h = image.height;
    let mut out = Image::new_gray(w, h, 1.0);
    if image.color {
        let data = out.gray_data_mut();
        for (i, px) in image.rgba_data().iter().enumerate() {
            data[i] = px[3].clamp(0.0, 1.0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::interchange::{encode_raster, ImageFormat, Raster};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    struct TempFile {
        path: PathBuf,
    }

    impl TempFile {
        fn new(ext: &str) -> Self {
            let n = COUNTER.fetch_add(1, Ordering::SeqCst);
            let path = std::env::temp_dir().join(format!(
                "glaze-image-input-{}-{}-{}.{}",
                std::process::id(),
                n,
                std::thread::current().name().unwrap_or("t").replace("::", "_"),
                ext
            ));
            Self { path }
        }
    }

    impl Drop for TempFile {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.path);
        }
    }

    fn gradient_raster(channels: u8) -> Raster {
        let (w, h) = (4usize, 2usize);
        let mut data = Vec::new();
        for y in 0..h {
            for x in 0..w {
                let r = x as f32 / 3.0;
                let g = y as f32;
                let b = 0.5f32;
                let a = 0.75f32;
                match channels {
                    1 => data.push(r),
                    3 => data.extend_from_slice(&[r, g, b]),
                    _ => data.extend_from_slice(&[r, g, b, a]),
                }
            }
        }
        Raster::new(w, h, channels, data)
    }

    fn write_temp(path: &Path, bytes: &[u8]) {
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn png_round_trip_8_and_16() {
        for (fmt, depth, tol) in [
            (ImageFormat::Png8, 8u8, 1.0 / 255.0 + 1e-6),
            (ImageFormat::Png16, 16u8, 1.0 / 65535.0 + 1e-6),
        ] {
            let file = TempFile::new("png");
            let bytes = encode_raster(&gradient_raster(4), fmt).unwrap();
            write_temp(&file.path, &bytes);
            let loaded = load_image_file(&file.path).unwrap();
            assert_eq!(loaded.format, "png");
            assert_eq!(loaded.bit_depth, depth);
            assert_eq!(loaded.sample_type, "uint");
            assert_eq!(loaded.channels, 4);
            assert!(loaded.has_alpha);
            assert_eq!((loaded.width, loaded.height), (4, 2));
            assert_eq!(loaded.image.color, true);
            let rgba = loaded.image.rgba_data();
            // Top-left pixel: (0, 0, 0.5, 0.75)
            assert!((rgba[0][0] - 0.0).abs() < tol);
            assert!((rgba[0][2] - 0.5).abs() < tol);
            assert!((rgba[0][3] - 0.75).abs() < tol);
            // Top-right pixel: (1, 0, 0.5, 0.75)
            assert!((rgba[3][0] - 1.0).abs() < tol);
            assert!((rgba[3][1] - 0.0).abs() < tol);
            // Bottom row y = 1: green channel 1.0, red still x/3.
            let bottom_left = rgba[4];
            assert!((bottom_left[0] - 0.0).abs() < tol);
            assert!((bottom_left[1] - 1.0).abs() < tol);
        }
    }

    #[test]
    fn png_gray_and_rgb_channels() {
        let gray_file = TempFile::new("png");
        write_temp(
            &gray_file.path,
            &encode_raster(&gradient_raster(1), ImageFormat::Png16).unwrap(),
        );
        let loaded = load_image_file(&gray_file.path).unwrap();
        assert_eq!(loaded.channels, 1);
        assert!(!loaded.has_alpha);
        assert_eq!(loaded.bit_depth, 16);
        // Gray is replicated into RGB with alpha 1.
        let px = loaded.image.pixel(3, 0);
        assert!((px[0] - 1.0).abs() < 1e-4);
        assert!((px[1] - 1.0).abs() < 1e-4);
        assert!((px[2] - 1.0).abs() < 1e-4);
        assert_eq!(px[3], 1.0);

        let rgb_file = TempFile::new("png");
        write_temp(
            &rgb_file.path,
            &encode_raster(&gradient_raster(3), ImageFormat::Png8).unwrap(),
        );
        let loaded = load_image_file(&rgb_file.path).unwrap();
        assert_eq!(loaded.channels, 3);
        assert!(!loaded.has_alpha);
        assert_eq!(loaded.bit_depth, 8);
        assert_eq!(loaded.image.pixel(3, 1)[3], 1.0);
    }

    #[test]
    fn tiff_round_trip_8_and_16() {
        for (fmt, channels, depth, tol) in [
            (ImageFormat::Tiff8, 1u8, 8u8, 1.0 / 255.0 + 1e-6),
            (ImageFormat::Tiff16, 3u8, 16u8, 1.0 / 65535.0 + 1e-6),
            (ImageFormat::Tiff8, 4u8, 8u8, 1.0 / 255.0 + 1e-6),
        ] {
            let file = TempFile::new("tif");
            let bytes = encode_raster(&gradient_raster(channels), fmt).unwrap();
            write_temp(&file.path, &bytes);
            let loaded = load_image_file(&file.path).unwrap();
            assert_eq!(loaded.format, "tiff");
            assert_eq!(loaded.bit_depth, depth);
            assert_eq!(loaded.sample_type, "uint");
            assert_eq!(loaded.channels, channels);
            assert_eq!(loaded.has_alpha, channels == 4);
            assert_eq!((loaded.width, loaded.height), (4, 2));
            let px = loaded.image.pixel(3, 1);
            assert!((px[0] - 1.0).abs() < tol);
            assert!((px[1] - 1.0).abs() < tol);
            if channels >= 3 {
                assert!((px[2] - 0.5).abs() < tol);
            } else {
                // Grayscale is replicated into R, G and B.
                assert!((px[2] - 1.0).abs() < tol);
            }
            if channels == 4 {
                assert!((px[3] - 0.75).abs() < tol);
            } else {
                assert_eq!(px[3], 1.0);
            }
        }
    }

    #[test]
    fn exr_round_trip_half_and_float() {
        for (fmt, sample_type, depth, tol) in [
            (ImageFormat::ExrHalf, "float16", 16u8, 2e-3f32),
            (ImageFormat::ExrFloat, "float32", 32u8, 1e-5f32),
        ] {
            for channels in [1u8, 3u8, 4u8] {
                let file = TempFile::new("exr");
                let bytes = encode_raster(&gradient_raster(channels), fmt).unwrap();
                write_temp(&file.path, &bytes);
                let loaded = load_image_file(&file.path).unwrap();
                assert_eq!(loaded.format, "exr");
                assert_eq!(loaded.sample_type, sample_type);
                assert_eq!(loaded.bit_depth, depth);
                assert_eq!(loaded.channels, channels);
                assert_eq!(loaded.has_alpha, channels == 4);
                assert_eq!((loaded.width, loaded.height), (4, 2));
                // Row order: top row green = 0.0, bottom row green = 1.0 for colour.
                let top = loaded.image.pixel(3, 0);
                let bottom = loaded.image.pixel(3, 1);
                assert!((top[0] - 1.0).abs() < tol, "channels={channels} top={top:?}");
                assert!((bottom[0] - 1.0).abs() < tol);
                if channels >= 3 {
                    assert!((top[1] - 0.0).abs() < tol, "channels={channels} top={top:?}");
                    assert!((bottom[1] - 1.0).abs() < tol);
                    assert!((bottom[2] - 0.5).abs() < tol);
                } else {
                    // Grayscale (Y) is replicated and does not depend on the row.
                    assert!((top[1] - 1.0).abs() < tol, "channels={channels} top={top:?}");
                    assert!((bottom[1] - 1.0).abs() < tol);
                    assert!((bottom[2] - 1.0).abs() < tol);
                }
                if channels == 4 {
                    assert!((bottom[3] - 0.75).abs() < tol);
                } else {
                    assert_eq!(bottom[3], 1.0);
                }
            }
        }
    }

    #[test]
    fn color_space_conversion_and_linear_gray() {
        // 1x1 file with raw linear value 0.2140 in R, G and B.
        let file = TempFile::new("png");
        let raster = Raster::new(1, 1, 3, vec![0.2140, 0.2140, 0.2140]);
        write_temp(
            &file.path,
            &encode_raster(&raster, ImageFormat::Png16).unwrap(),
        );
        let loaded = load_image_file(&file.path).unwrap();
        let linear = evaluate_image_node(&loaded, 2, 2, ImageColorSpace::Linear, ImageWrap::Tile);
        let px = linear.pixel(0, 0);
        // 0.2140 linear -> sRGB ~= 0.5
        assert!((px[0] - 0.5).abs() < 0.01, "px={px:?}");
        assert!((px[1] - 0.5).abs() < 0.01);
        assert!((px[2] - 0.5).abs() < 0.01);

        let srgb = evaluate_image_node(&loaded, 2, 2, ImageColorSpace::Srgb, ImageWrap::Tile);
        let px = srgb.pixel(0, 0);
        assert!((px[0] - 0.2140).abs() < 1e-3, "px={px:?}");

        // The stored sRGB value 0.5 decodes back to ~0.2140 linear gray.
        let gray = linear_gray_from_color(&linear);
        assert!(!gray.color);
        let g = gray.gray_data()[0];
        assert!((g - 0.2140).abs() < 0.002, "gray={g}");
    }

    fn loaded_two_pixels() -> LoadedImage {
        let mut image = Image::new_rgba(2, 1, [0.0, 0.0, 0.0, 1.0]);
        image.rgba_data_mut()[0] = [0.0, 0.0, 0.0, 1.0];
        image.rgba_data_mut()[1] = [1.0, 1.0, 1.0, 1.0];
        LoadedImage {
            image,
            width: 2,
            height: 1,
            format: "png".to_string(),
            bit_depth: 8,
            sample_type: "uint".to_string(),
            channels: 3,
            has_alpha: false,
        }
    }

    #[test]
    fn tile_wrap_and_clamp_differ_at_edges() {
        let loaded = loaded_two_pixels();
        let tile = evaluate_image_node(&loaded, 4, 1, ImageColorSpace::Srgb, ImageWrap::Tile);
        let clamp = evaluate_image_node(&loaded, 4, 1, ImageColorSpace::Srgb, ImageWrap::Clamp);
        // Left edge: tile blends last pixel (1.0) with first (0.0) -> 0.25;
        // clamp repeats the first pixel -> 0.0.
        assert!((tile.pixel(0, 0)[0] - 0.25).abs() < 1e-5, "tile={:?}", tile.pixel(0, 0));
        assert!((clamp.pixel(0, 0)[0] - 0.0).abs() < 1e-5, "clamp={:?}", clamp.pixel(0, 0));
        // Right edge: tile blends pixel 1 (1.0) with wrapped pixel 0 (0.0) at 0.75;
        // clamp repeats the last pixel -> 1.0.
        assert!((tile.pixel(3, 0)[0] - 0.75).abs() < 1e-5, "tile={:?}", tile.pixel(3, 0));
        assert!((clamp.pixel(3, 0)[0] - 1.0).abs() < 1e-5, "clamp={:?}", clamp.pixel(3, 0));
        // Middle pixels agree.
        for x in 1..=2 {
            assert!((tile.pixel(x, 0)[0] - clamp.pixel(x, 0)[0]).abs() < 1e-5);
        }
        // Deterministic: the same call twice gives identical images.
        let again = evaluate_image_node(&loaded, 4, 1, ImageColorSpace::Srgb, ImageWrap::Tile);
        assert_eq!(tile, again);
    }

    #[test]
    fn missing_file_is_an_error() {
        let path = std::env::temp_dir().join(format!(
            "glaze-image-input-missing-{}.png",
            std::process::id()
        ));
        let _ = std::fs::remove_file(&path);
        let err = load_image_file(&path).unwrap_err();
        let text = err.one_line();
        assert!(text.contains("cannot read image"), "{text}");
        assert!(text.contains("missing"), "{text}");
        assert_eq!(err.kind, crate::error::ErrorKind::Io);
    }

    #[test]
    fn unsupported_or_corrupt_file_is_a_clear_error() {
        let bmp = TempFile::new("bmp");
        write_temp(&bmp.path, b"BM not really an image");
        let err = load_image_file(&bmp.path).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::Usage);
        assert!(err.one_line().contains("unsupported image"), "{}", err.one_line());

        let corrupt = TempFile::new("png");
        write_temp(&corrupt.path, b"not a png file at all");
        let err = load_image_file(&corrupt.path).unwrap_err();
        assert_eq!(err.kind, crate::error::ErrorKind::Parse);
        assert!(err.one_line().contains("cannot decode PNG"), "{}", err.one_line());

        let empty = TempFile::new("png");
        write_temp(&empty.path, b"");
        let err = load_image_file(&empty.path).unwrap_err();
        assert!(err.one_line().contains("empty"), "{}", err.one_line());
    }

    #[test]
    fn parse_helpers_and_format_detection() {
        assert_eq!(ImageColorSpace::parse("sRGB").unwrap(), ImageColorSpace::Srgb);
        assert_eq!(ImageColorSpace::parse("linear").unwrap(), ImageColorSpace::Linear);
        assert!(ImageColorSpace::parse("aces").is_err());
        assert_eq!(ImageWrap::parse("tile").unwrap(), ImageWrap::Tile);
        assert_eq!(ImageWrap::parse("wrap").unwrap(), ImageWrap::Tile);
        assert_eq!(ImageWrap::parse("clamp").unwrap(), ImageWrap::Clamp);
        assert!(ImageWrap::parse("mirror").is_err());
        assert_eq!(ImageColorSpace::Srgb.as_str(), "srgb");
        assert_eq!(ImageWrap::Clamp.as_str(), "clamp");

        // Magic-byte fallback when the extension is not recognised.
        let noext = TempFile::new("bin");
        write_temp(
            &noext.path,
            &encode_raster(&gradient_raster(3), ImageFormat::Png8).unwrap(),
        );
        let loaded = load_image_file(&noext.path).unwrap();
        assert_eq!(loaded.format, "png");
    }
}
