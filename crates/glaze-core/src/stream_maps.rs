//! Row-streamed final map composition (v2.8.0).
//!
//! The evaluator spills pinned material node outputs to temporary files during
//! graph evaluation and composes the final canonical maps and the packed map one
//! scanline at a time. Final maps are never materialised as whole f32 images; the
//! PNG writers encode each row directly from the row generator here. Values match
//! the in-memory blend path in [`crate::layers::blend_layer_into`] and
//! [`crate::channel_pack::render_channel_pack`] bit for bit.

use crate::channel_pack::{quantize, ChannelPack};
use crate::error::{GlazeError, Result};
use crate::eval::MaterialMaps;
use crate::image::Image;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

const MAP_KEYS: [&str; 7] = [
    "basecolor",
    "height",
    "normal",
    "roughness",
    "metallic",
    "ao",
    "orm",
];

fn map_index(key: &str) -> Option<usize> {
    match key {
        "basecolor" | "base_color" => Some(0),
        "height" => Some(1),
        "normal" => Some(2),
        "roughness" => Some(3),
        "metallic" => Some(4),
        "ao" => Some(5),
        "orm" => Some(6),
        _ => None,
    }
}

fn is_color_key(key: &str) -> bool {
    matches!(key, "basecolor" | "base_color" | "normal" | "orm")
}

fn map_ref<'a>(maps: &'a MaterialMaps, key: &str) -> Option<&'a Image> {
    match key {
        "basecolor" | "base_color" => Some(&maps.base_color),
        "height" => Some(&maps.height),
        "normal" => Some(&maps.normal),
        "roughness" => Some(&maps.roughness),
        "metallic" => Some(&maps.metallic),
        "ao" => Some(&maps.ao),
        "orm" => Some(&maps.orm),
        _ => None,
    }
}

static SPILL_OVERRIDE: OnceLock<Mutex<Option<PathBuf>>> = OnceLock::new();
static LAST_SPILL_WRITTEN: AtomicU64 = AtomicU64::new(0);
static LAST_SPILL_PEAK: AtomicU64 = AtomicU64::new(0);

/// Set an explicit spill root folder (CLI `--spill-dir` or the editor Settings
/// field). `None` falls back to `GLAZE_SPILL_DIR`, then the system temp folder.
pub fn set_spill_dir_override(dir: Option<PathBuf>) {
    let slot = SPILL_OVERRIDE.get_or_init(|| Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = dir.filter(|p| !p.as_os_str().is_empty());
    }
}

/// Configured spill root: the explicit override, then `GLAZE_SPILL_DIR`, then
/// the system temp folder.
pub fn spill_root() -> PathBuf {
    if let Some(slot) = SPILL_OVERRIDE.get() {
        if let Ok(guard) = slot.lock() {
            if let Some(dir) = guard.as_ref() {
                return dir.clone();
            }
        }
    }
    if let Ok(value) = std::env::var("GLAZE_SPILL_DIR") {
        let value = value.trim();
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    std::env::temp_dir()
}

/// Check that a spill folder is usable. A path that exists and is a file is
/// refused before any evaluation starts.
pub fn check_spill_dir(dir: &std::path::Path) -> Result<()> {
    if dir.exists() && !dir.is_dir() {
        return Err(GlazeError::usage(format!(
            "spill path '{}' is a file; choose a folder or clear the setting to use the system temp folder",
            dir.display()
        )));
    }
    if !dir.exists() {
        std::fs::create_dir_all(dir).map_err(|e| {
            GlazeError::io(format!(
                "cannot create streaming spill folder '{}': {e}",
                dir.display()
            ))
        })?;
    }
    Ok(())
}

/// Spill bytes written and peak spill size from the most recent streamed
/// evaluation in this process (0, 0 when nothing has spilled yet).
pub fn last_spill_stats() -> (u64, u64) {
    (
        LAST_SPILL_WRITTEN.load(Ordering::Relaxed),
        LAST_SPILL_PEAK.load(Ordering::Relaxed),
    )
}

#[derive(Debug, Default)]
struct SpillMetrics {
    written: AtomicU64,
    current: AtomicU64,
    peak: AtomicU64,
}

impl SpillMetrics {
    fn add(&self, bytes: u64) {
        let written = self.written.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let current = self.current.fetch_add(bytes, Ordering::Relaxed) + bytes;
        let prev = self.peak.load(Ordering::Relaxed);
        if current > prev {
            let _ = self.peak.fetch_max(current, Ordering::Relaxed);
        }
        LAST_SPILL_WRITTEN.store(written, Ordering::Relaxed);
        LAST_SPILL_PEAK.store(self.peak.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    fn totals(&self) -> (u64, u64) {
        (
            self.written.load(Ordering::Relaxed),
            self.peak.load(Ordering::Relaxed),
        )
    }
}

/// Temporary directory removed when the last streamed plan using it is dropped.
#[derive(Debug)]
pub struct SpillDir {
    path: PathBuf,
    metrics: Arc<SpillMetrics>,
}

impl Drop for SpillDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
        // Every spill file lives until this folder is removed, so the bytes
        // written equal the peak live size. Publish both totals for the editor.
        let _ = self.metrics.totals();
    }
}

/// Session that writes pinned material node outputs to temporary row files.
#[derive(Debug)]
pub struct SpillSession {
    dir: Arc<SpillDir>,
    counter: usize,
    metrics: Arc<SpillMetrics>,
}

impl SpillSession {
    /// Create a new unique spill directory under the configured spill root.
    pub fn new() -> Result<Self> {
        let root = spill_root();
        check_spill_dir(&root)?;
        let stamp = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let path = root.join(format!(
            "glaze-stream-{}-{stamp}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).map_err(|e| {
            GlazeError::io(format!(
                "cannot create streaming spill folder '{}': {e}",
                path.display()
            ))
        })?;
        let metrics = Arc::new(SpillMetrics::default());
        Ok(Self {
            dir: Arc::new(SpillDir {
                path,
                metrics: Arc::clone(&metrics),
            }),
            counter: 0,
            metrics,
        })
    }

    /// Directory created for this session (used by tests and diagnostics).
    pub fn path_for_test(&self) -> PathBuf {
        self.dir.path.clone()
    }

    /// Bytes written to spill files and peak spill size for this session.
    pub fn spill_totals(&self) -> (u64, u64) {
        self.metrics.totals()
    }

    /// Write every map of one material to row files and release the in-memory
    /// buffers. Returns an in-memory source when a map buffer is missing.
    pub fn spill_material(&mut self, maps: MaterialMaps, tag: &str) -> Result<StreamedSource> {
        if maps.base_color.rgba_data().len() != maps.base_color.width * maps.base_color.height
            || maps.base_color.rgba_data().is_empty()
        {
            return Ok(StreamedSource::from_maps(maps));
        }
        let index = self.counter;
        self.counter += 1;
        let safe: String = tag
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        let width = maps.base_color.width;
        let height = maps.base_color.height;
        let mut paths: [PathBuf; 7] = std::array::from_fn(|_| PathBuf::new());
        for (kind, key) in MAP_KEYS.iter().enumerate() {
            let Some(img) = map_ref(&maps, key) else {
                return Ok(StreamedSource::from_maps(maps));
            };
            if img.width != width || img.height != height {
                return Ok(StreamedSource::from_maps(maps));
            }
            let path = self
                .dir
                .path
                .join(format!("{index:04}-{safe}-{key}.f32"));
            let file = File::create(&path).map_err(|e| {
                GlazeError::io(format!(
                    "cannot create spill file '{}': {e}",
                    path.display()
                ))
            })?;
            let mut w = BufWriter::new(file);
            if is_color_key(key) {
                for px in img.rgba_data() {
                    let mut buf = [0u8; 16];
                    for k in 0..4 {
                        buf[k * 4..k * 4 + 4].copy_from_slice(&px[k].to_le_bytes());
                    }
                    w.write_all(&buf)
                        .map_err(|e| GlazeError::io(format!("spill write failed: {e}")))?;
                }
            } else {
                for &v in img.gray_data() {
                    w.write_all(&v.to_le_bytes())
                        .map_err(|e| GlazeError::io(format!("spill write failed: {e}")))?;
                }
            }
            w.flush()
                .map_err(|e| GlazeError::io(format!("spill flush failed: {e}")))?;
            drop(w);
            self.metrics.add(
                std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0),
            );
            paths[kind] = path;
        }
        drop(maps);
        Ok(StreamedSource::Spilled(Arc::new(SpilledMaps {
            _dir: Arc::clone(&self.dir),
            files: paths,
            width,
            height,
            readers: Mutex::new(HashMap::new()),
        })))
    }
}

/// Material maps stored as row files in a temporary folder.
#[derive(Debug)]
pub struct SpilledMaps {
    _dir: Arc<SpillDir>,
    files: [PathBuf; 7],
    width: usize,
    height: usize,
    readers: Mutex<HashMap<usize, File>>,
}

impl SpilledMaps {
    fn read_row_bytes(&self, key: &str, y: usize, bytes: &mut [u8]) -> Result<()> {
        let idx =
            map_index(key).ok_or_else(|| GlazeError::usage(format!("unknown map '{key}'")))?;
        if y >= self.height {
            return Err(GlazeError::evaluation(format!(
                "row {y} is outside the {} px map",
                self.height
            )));
        }
        let mut readers = self
            .readers
            .lock()
            .map_err(|_| GlazeError::evaluation("spill reader lock was poisoned"))?;
        if !readers.contains_key(&idx) {
            let file = File::open(&self.files[idx]).map_err(|e| {
                GlazeError::io(format!(
                    "cannot open spill file '{}': {e}",
                    self.files[idx].display()
                ))
            })?;
            readers.insert(idx, file);
        }
        let file = readers.get_mut(&idx).unwrap();
        let offset = (y * bytes.len()) as u64;
        file.seek(SeekFrom::Start(offset))
            .map_err(|e| GlazeError::io(format!("spill seek failed: {e}")))?;
        file.read_exact(bytes)
            .map_err(|e| GlazeError::io(format!("spill read failed: {e}")))?;
        Ok(())
    }
}

/// Source of one material's seven canonical maps: either in memory or spilled
/// row files.
#[derive(Debug, Clone)]
pub enum StreamedSource {
    /// In-memory maps (prebuilt / channel / marker graphs and small plans).
    Memory(Arc<MaterialMaps>),
    /// Maps written to temporary row files during evaluation.
    Spilled(Arc<SpilledMaps>),
}

impl StreamedSource {
    /// Wrap in-memory material maps.
    pub fn from_maps(maps: MaterialMaps) -> Self {
        Self::Memory(Arc::new(maps))
    }

    fn gray_row(&self, key: &str, y: usize) -> Result<Vec<f32>> {
        match self {
            StreamedSource::Memory(maps) => {
                let Some(img) = map_ref(maps, key) else {
                    return Err(GlazeError::usage(format!("unknown map '{key}'")));
                };
                let w = img.width;
                if y >= img.height || img.gray_data().len() < w * img.height {
                    return Err(GlazeError::evaluation(format!(
                        "row {y} is outside the {} px map",
                        img.height
                    )));
                }
                Ok(img.gray_data()[y * w..(y + 1) * w].to_vec())
            }
            StreamedSource::Spilled(spilled) => {
                if is_color_key(key) {
                    return Err(GlazeError::usage(format!(
                        "map '{key}' is not a single-channel map"
                    )));
                }
                let w = spilled.width;
                let mut bytes = vec![0u8; w * 4];
                spilled.read_row_bytes(key, y, &mut bytes)?;
                let mut out = Vec::with_capacity(w);
                for chunk in bytes.chunks_exact(4) {
                    out.push(f32::from_le_bytes([
                        chunk[0], chunk[1], chunk[2], chunk[3],
                    ]));
                }
                Ok(out)
            }
        }
    }

    fn rgba_row(&self, key: &str, y: usize) -> Result<Vec<[f32; 4]>> {
        match self {
            StreamedSource::Memory(maps) => {
                let Some(img) = map_ref(maps, key) else {
                    return Err(GlazeError::usage(format!("unknown map '{key}'")));
                };
                let w = img.width;
                if y >= img.height || img.rgba_data().len() < w * img.height {
                    return Err(GlazeError::evaluation(format!(
                        "row {y} is outside the {} px map",
                        img.height
                    )));
                }
                Ok(img.rgba_data()[y * w..(y + 1) * w].to_vec())
            }
            StreamedSource::Spilled(spilled) => {
                if !is_color_key(key) {
                    return Err(GlazeError::usage(format!(
                        "map '{key}' is not a colour map"
                    )));
                }
                let w = spilled.width;
                let mut bytes = vec![0u8; w * 16];
                spilled.read_row_bytes(key, y, &mut bytes)?;
                let mut out = Vec::with_capacity(w);
                for chunk in bytes.chunks_exact(16) {
                    let mut px = [0.0f32; 4];
                    for k in 0..4 {
                        px[k] = f32::from_le_bytes([
                            chunk[k * 4],
                            chunk[k * 4 + 1],
                            chunk[k * 4 + 2],
                            chunk[k * 4 + 3],
                        ]);
                    }
                    out.push(px);
                }
                Ok(out)
            }
        }
    }
}

/// One final scanline of float samples before PNG quantisation.
#[derive(Debug, Clone)]
pub struct MapRow {
    /// True for RGB/RGBA maps, false for single-channel maps.
    pub color: bool,
    /// One sample per pixel. Gray maps use component 0.
    pub pixels: Vec<[f32; 4]>,
}

/// One active layer in the streaming plan: its material maps plus blend settings.
#[derive(Debug, Clone)]
pub struct StreamedLayer {
    /// Source of the layer material maps.
    pub source: StreamedSource,
    /// Layer blend mode.
    pub mode: String,
    /// Layer opacity.
    pub opacity: f32,
    /// Optional mask image (gray).
    pub mask: Option<Arc<Image>>,
}

impl StreamedLayer {
    /// Create one active layer entry from in-memory material maps.
    pub fn new(maps: MaterialMaps, mode: String, opacity: f32, mask: Option<Image>) -> Self {
        Self {
            source: StreamedSource::from_maps(maps),
            mode,
            opacity,
            mask: mask.map(Arc::new),
        }
    }

    /// Create one active layer entry from an in-memory or spilled source.
    pub fn from_source(
        source: StreamedSource,
        mode: String,
        opacity: f32,
        mask: Option<Image>,
    ) -> Self {
        Self {
            source,
            mode,
            opacity,
            mask: mask.map(Arc::new),
        }
    }
}

/// Plan for composing final maps one row at a time from pinned node outputs.
#[derive(Debug, Clone)]
pub struct StreamedMaps {
    /// Output edge length in pixels.
    pub width: usize,
    /// Output edge length in pixels.
    pub height: usize,
    /// Base material maps (or the already resolved base for channel/marker graphs).
    pub base: StreamedSource,
    /// Active layers in stack order.
    pub layers: Vec<StreamedLayer>,
    /// Extra node outputs kept for custom channel-pack sources.
    pub extra_outputs: BTreeMap<(String, String), Image>,
    /// Optional enabled custom channel pack.
    pub channel_pack: Option<ChannelPack>,
    /// True when `base` already holds the final maps (channel/marker fallback).
    pub prebuilt: bool,
}

fn clamp01(v: f32) -> f32 {
    v.clamp(0.0, 1.0)
}

fn blend_channel(a: f32, b: f32, mode: &str, eff: f32) -> f32 {
    let f = match mode {
        "normal" => b,
        "add" => (a + b).min(1.0),
        "multiply" => a * b,
        "screen" => 1.0 - (1.0 - a) * (1.0 - b),
        "overlay" => {
            if a < 0.5 {
                2.0 * a * b
            } else {
                1.0 - 2.0 * (1.0 - a) * (1.0 - b)
            }
        }
        "max" => a.max(b),
        "min" => a.min(b),
        _ => b,
    };
    a + (clamp01(f) - a) * eff
}

impl StreamedMaps {
    /// Materialise the final maps in memory. Only used for target or format
    /// combinations that have no row-streamed writer (v2.9.0).
    pub fn materialize(&self) -> Result<MaterialMaps> {
        let (w, h) = (self.width, self.height);
        let mut base = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
        let mut height = Image::new_gray(w, h, 0.0);
        let mut normal = Image::new_rgba(w, h, [0.0, 0.0, 1.0, 1.0]);
        let mut roughness = Image::new_gray(w, h, 0.0);
        let mut metallic = Image::new_gray(w, h, 0.0);
        let mut ao = Image::new_gray(w, h, 0.0);
        let mut orm = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
        for y in 0..h {
            let row = self.map_row("basecolor", y)?;
            base.rgba_data_mut()[y * w..(y + 1) * w].copy_from_slice(&row.pixels);
            let row = self.map_row("height", y)?;
            for x in 0..w {
                height.gray_data_mut()[y * w + x] = row.pixels[x][0];
            }
            let row = self.map_row("normal", y)?;
            normal.rgba_data_mut()[y * w..(y + 1) * w].copy_from_slice(&row.pixels);
            let row = self.map_row("roughness", y)?;
            for x in 0..w {
                roughness.gray_data_mut()[y * w + x] = row.pixels[x][0];
            }
            let row = self.map_row("metallic", y)?;
            for x in 0..w {
                metallic.gray_data_mut()[y * w + x] = row.pixels[x][0];
            }
            let row = self.map_row("ao", y)?;
            for x in 0..w {
                ao.gray_data_mut()[y * w + x] = row.pixels[x][0];
            }
            let row = self.map_row("orm", y)?;
            orm.rgba_data_mut()[y * w..(y + 1) * w].copy_from_slice(&row.pixels);
        }
        let packed = match &self.channel_pack {
            Some(pack) if pack.enabled => {
                let w = self.width;
                let h = self.height;
                let mut img = Image::new_rgba(w, h, [0.0, 0.0, 0.0, 1.0]);
                for y in 0..h {
                    let row = self.packed_row(y, pack.bit_depth)?;
                    img.rgba_data_mut()[y * w..(y + 1) * w].copy_from_slice(&row.pixels);
                }
                Some(img)
            }
            _ => None,
        };
        Ok(MaterialMaps {
            base_color: base,
            height,
            normal,
            roughness,
            metallic,
            ao,
            orm,
            packed,
        })
    }

    /// Output width in pixels.
    pub fn resolution(&self) -> usize {
        self.width
    }

    /// True when the plan has no whole final map buffers and composes rows.
    pub fn is_row_streamed(&self) -> bool {
        !self.prebuilt
    }

    /// Per-layer effective weights for row `y`, plus the final height row.
    fn eff_rows(&self, y: usize) -> Result<(Vec<Vec<f32>>, Vec<f32>)> {
        let w = self.width;
        let mut height = self.base.gray_row("height", y)?;
        let mut effs: Vec<Vec<f32>> = Vec::with_capacity(self.layers.len());
        for layer in &self.layers {
            let mode_is_height = layer.mode == "height";
            let mode_name = if mode_is_height {
                "normal"
            } else {
                layer.mode.as_str()
            };
            let top_h = layer.source.gray_row("height", y)?;
            let mask_row: Option<&[f32]> = layer
                .mask
                .as_ref()
                .map(|m| &m.gray_data()[y * w..(y + 1) * w]);
            let mut eff_row = vec![0.0f32; w];
            for x in 0..w {
                let m = mask_row.map(|row| row[x]).unwrap_or(1.0);
                let base_h = height[x];
                let mut eff = (layer.opacity * m).clamp(0.0, 1.0);
                if mode_is_height {
                    eff = (eff * clamp01(0.5 + (top_h[x] - base_h) * 2.0)).clamp(0.0, 1.0);
                }
                if eff <= 0.0 {
                    continue;
                }
                eff_row[x] = eff;
                height[x] = clamp01(blend_channel(base_h, top_h[x], mode_name, eff));
            }
            effs.push(eff_row);
        }
        Ok((effs, height))
    }

    fn gray_layer_rows(&self, y: usize, effs: &[Vec<f32>], key: &str) -> Result<Vec<f32>> {
        let w = self.width;
        let mut row = self.base.gray_row(key, y)?;
        for (layer, eff_row) in self.layers.iter().zip(effs.iter()) {
            let mode_name = if layer.mode == "height" {
                "normal"
            } else {
                layer.mode.as_str()
            };
            let top = layer.source.gray_row(key, y)?;
            for x in 0..w {
                let eff = eff_row[x];
                if eff <= 0.0 {
                    continue;
                }
                row[x] = clamp01(blend_channel(row[x], top[x], mode_name, eff));
            }
        }
        Ok(row)
    }

    fn basecolor_row(&self, y: usize, effs: &[Vec<f32>]) -> Result<Vec<[f32; 4]>> {
        let w = self.width;
        let mut row = self.base.rgba_row("basecolor", y)?;
        for (layer, eff_row) in self.layers.iter().zip(effs.iter()) {
            let mode_name = if layer.mode == "height" {
                "normal"
            } else {
                layer.mode.as_str()
            };
            let top = layer.source.rgba_row("basecolor", y)?;
            for x in 0..w {
                let eff = eff_row[x];
                if eff <= 0.0 {
                    continue;
                }
                for k in 0..3 {
                    row[x][k] = clamp01(blend_channel(row[x][k], top[x][k], mode_name, eff));
                }
            }
        }
        Ok(row)
    }

    fn normal_row(&self, y: usize, effs: &[Vec<f32>]) -> Result<Vec<[f32; 4]>> {
        let w = self.width;
        let mut row = self.base.rgba_row("normal", y)?;
        for (layer, eff_row) in self.layers.iter().zip(effs.iter()) {
            let top = layer.source.rgba_row("normal", y)?;
            for x in 0..w {
                let eff = eff_row[x];
                if eff <= 0.0 {
                    continue;
                }
                let bn = row[x];
                let tn = top[x];
                let mut n = [0.0f32; 3];
                for k in 0..3 {
                    let a = bn[k] * 2.0 - 1.0;
                    let b = tn[k] * 2.0 - 1.0;
                    n[k] = a + (b - a) * eff;
                }
                let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                if len > 1e-8 {
                    for k in 0..3 {
                        n[k] /= len;
                    }
                } else {
                    n = [0.0, 0.0, 1.0];
                }
                row[x] = [
                    clamp01(n[0] * 0.5 + 0.5),
                    clamp01(n[1] * 0.5 + 0.5),
                    clamp01(n[2] * 0.5 + 0.5),
                    1.0,
                ];
            }
        }
        Ok(row)
    }

    fn orm_row(&self, y: usize) -> Result<Vec<[f32; 4]>> {
        let w = self.width;
        if self.layers.is_empty() {
            return Ok(self
                .base
                .rgba_row("orm", y)?
                .into_iter()
                .map(|p| [p[0], p[1], p[2], p[3]])
                .collect());
        }
        let (effs, _) = self.eff_rows(y)?;
        let ao = self.gray_layer_rows(y, &effs, "ao")?;
        let rough = self.gray_layer_rows(y, &effs, "roughness")?;
        let metal = self.gray_layer_rows(y, &effs, "metallic")?;
        Ok((0..w)
            .map(|x| {
                [
                    ao[x].clamp(0.0, 1.0),
                    rough[x].clamp(0.0, 1.0),
                    metal[x].clamp(0.0, 1.0),
                    1.0,
                ]
            })
            .collect())
    }

    /// Compose one final scanline of a canonical map (`basecolor`, `height`,
    /// `normal`, `roughness`, `metallic`, `ao` or `orm`).
    pub fn map_row(&self, key: &str, y: usize) -> Result<MapRow> {
        if y >= self.height {
            return Err(GlazeError::evaluation(format!(
                "row {y} is outside the {} px map",
                self.height
            )));
        }
        let (effs, height_row) = self.eff_rows(y)?;
        if self.prebuilt && self.layers.is_empty() {
            let norm = if key == "base_color" { "basecolor" } else { key };
            if map_index(norm).is_some() {
                if is_color_key(norm) {
                    return Ok(MapRow {
                        color: true,
                        pixels: self.base.rgba_row(norm, y)?,
                    });
                }
                return Ok(MapRow {
                    color: false,
                    pixels: self
                        .base
                        .gray_row(norm, y)?
                        .iter()
                        .map(|&v| [v, 0.0, 0.0, 1.0])
                        .collect(),
                });
            }
            return Err(GlazeError::usage(format!(
                "unknown map '{key}'; choose basecolor, height, normal, roughness, metallic, ao or orm"
            )));
        }
        let row = match key {
            "basecolor" | "base_color" => MapRow {
                color: true,
                pixels: if self.layers.is_empty() {
                    self.base.rgba_row("basecolor", y)?
                } else {
                    self.basecolor_row(y, &effs)?
                },
            },
            "height" => MapRow {
                color: false,
                pixels: height_row
                    .iter()
                    .map(|&v| [v, 0.0, 0.0, 1.0])
                    .collect(),
            },
            "normal" => MapRow {
                color: true,
                pixels: if self.layers.is_empty() {
                    self.base.rgba_row("normal", y)?
                } else {
                    self.normal_row(y, &effs)?
                },
            },
            "roughness" => MapRow {
                color: false,
                pixels: self
                    .gray_layer_rows(y, &effs, "roughness")?
                    .iter()
                    .map(|&v| [v, 0.0, 0.0, 1.0])
                    .collect(),
            },
            "metallic" => MapRow {
                color: false,
                pixels: self
                    .gray_layer_rows(y, &effs, "metallic")?
                    .iter()
                    .map(|&v| [v, 0.0, 0.0, 1.0])
                    .collect(),
            },
            "ao" => MapRow {
                color: false,
                pixels: self
                    .gray_layer_rows(y, &effs, "ao")?
                    .iter()
                    .map(|&v| [v, 0.0, 0.0, 1.0])
                    .collect(),
            },
            "orm" => MapRow {
                color: true,
                pixels: self.orm_row(y)?,
            },
            other => {
                return Err(GlazeError::usage(format!(
                    "unknown map '{other}'; choose basecolor, height, normal, roughness, metallic, ao or orm"
                )))
            }
        };
        Ok(row)
    }

    fn pack_source_row(
        &self,
        source: &str,
        y: usize,
        cache: &mut BTreeMap<String, MapRow>,
    ) -> Result<Option<MapRow>> {
        let source = source.trim();
        if source.is_empty() {
            return Ok(None);
        }
        if let Some((node_id, port)) = source.split_once(':') {
            let key = (node_id.trim().to_string(), port.trim().to_string());
            let img = self.extra_outputs.get(&key).ok_or_else(|| {
                GlazeError::evaluation(format!(
                    "channel pack source '{source}' has no evaluated output '{}.{}'",
                    key.0, key.1
                ))
                .with_node(key.0.clone())
                .with_port(key.1.clone())
            })?;
            let w = self.width;
            let pixels = (0..w)
                .map(|x| img.pixel(x as isize, y as isize))
                .collect();
            Ok(Some(MapRow {
                color: img.color,
                pixels,
            }))
        } else {
            let map_key = match source {
                "basecolor" | "base_color" | "baseColor" => "basecolor",
                "height" => "height",
                "normal" => "normal",
                "roughness" => "roughness",
                "metallic" | "metalness" => "metallic",
                "ao" => "ao",
                "orm" => "orm",
                other => {
                    return Err(GlazeError::usage(format!(
                        "unknown channel pack source '{other}': use a map name or node:port"
                    )))
                }
            };
            if !cache.contains_key(source) {
                let row = self.map_row(map_key, y)?;
                cache.insert(source.to_string(), row);
            }
            Ok(Some(cache.get(source).unwrap().clone()))
        }
    }

    /// Compose one final scanline of the enabled custom channel pack as
    /// quantised RGBA samples. `bit_depth` is the pack's 8 or 16 bit setting.
    pub fn packed_row(&self, y: usize, bit_depth: u8) -> Result<MapRow> {
        let pack = self.channel_pack.as_ref().ok_or_else(|| {
            GlazeError::usage(
                "map 'packed' selected but the project has no enabled channel_pack; enable or add one first",
            )
        })?;
        if bit_depth != 8 && bit_depth != 16 {
            return Err(GlazeError::usage(format!(
                "channel pack bit_depth must be 8 or 16, got {bit_depth}"
            )));
        }
        if y >= self.height {
            return Err(GlazeError::evaluation(format!(
                "row {y} is outside the {} px map",
                self.height
            )));
        }
        let w = self.width;
        let mut cache: BTreeMap<String, MapRow> = BTreeMap::new();
        let mut rows: [Option<MapRow>; 4] = [None, None, None, None];
        for (i, slot) in rows.iter_mut().enumerate() {
            let cfg = pack.channel(i);
            *slot = self.pack_source_row(&cfg.source, y, &mut cache)?;
        }
        let mut pixels = Vec::with_capacity(w);
        for x in 0..w {
            let mut px = [0.0f32; 4];
            for (i, px_ch) in px.iter_mut().enumerate() {
                let cfg = pack.channel(i);
                let raw = match &rows[i] {
                    None => {
                        if i == 3 {
                            1.0
                        } else {
                            0.0
                        }
                    }
                    Some(row) => {
                        let p = row.pixels[x];
                        if row.color {
                            if i == 3 {
                                p[3]
                            } else {
                                p[i]
                            }
                        } else {
                            p[0]
                        }
                    }
                };
                let v = if cfg.invert { 1.0 - raw } else { raw };
                *px_ch = quantize(v, bit_depth);
            }
            pixels.push(px);
        }
        Ok(MapRow {
            color: true,
            pixels,
        })
    }
}
