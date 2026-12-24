//! On-disk incremental node cache (v3.0.0).
//!
//! Each evaluated node output set is stored under a content key that covers the
//! node graph hash (node id, type, parameters and upstream keys), resolution,
//! project seed and evaluation mode (standard or streamed). Re-rendering a graph
//! after a small edit reuses every unchanged branch, and the loaded pixels are
//! bit-identical to a fresh evaluation because the raw `f32` samples are stored.
//!
//! The cache is size-capped (oldest entries are pruned first) and can be cleared
//! with `glaze cache clear` or from the editor Settings panel.

use crate::error::{GlazeError, Result};
use crate::eval::CacheRunStats;
use crate::image::Image;
use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

const MAGIC: &[u8; 8] = b"GZNC2\0\0\0";
const EXT: &str = "gnc";
const DEFAULT_MAX_MB: u64 = 1024;

/// Configuration for the on-disk incremental node cache.
#[derive(Debug, Clone)]
pub struct IncrementalCacheConfig {
    pub dir: PathBuf,
    pub max_bytes: u64,
    pub enabled: bool,
}

impl IncrementalCacheConfig {
    /// Resolve the cache folder and size cap from the environment.
    ///
    /// `GLAZE_INCREMENTAL_CACHE=0` disables the cache. `GLAZE_INCREMENTAL_CACHE_DIR`
    /// sets the folder; `GLAZE_INCREMENTAL_CACHE_MAX_MB` sets the cap in MiB
    /// (default 1024).
    pub fn from_env() -> Self {
        let dir = match std::env::var("GLAZE_INCREMENTAL_CACHE_DIR") {
            Ok(v) if !v.trim().is_empty() => PathBuf::from(v.trim()),
            _ => default_cache_dir(),
        };
        let max_mb = std::env::var("GLAZE_INCREMENTAL_CACHE_MAX_MB")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_MAX_MB);
        let disabled = std::env::var("GLAZE_INCREMENTAL_CACHE")
            .map(|v| v.trim() == "0" || v.eq_ignore_ascii_case("false"))
            .unwrap_or(false);
        Self {
            dir,
            max_bytes: max_mb.saturating_mul(1024 * 1024),
            enabled: !disabled && max_mb > 0,
        }
    }
}

fn default_cache_dir() -> PathBuf {
    if let Ok(v) = std::env::var("GLAZE_CACHE_DIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v.trim()).join("incremental-nodes");
        }
    }
    let base = if cfg!(target_os = "windows") {
        std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
    } else if cfg!(target_os = "macos") {
        std::env::var("HOME")
            .map(|h| PathBuf::from(h).join("Library/Caches"))
            .unwrap_or_else(|_| std::env::temp_dir())
    } else {
        std::env::var("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .or_else(|_| std::env::var("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(|_| std::env::temp_dir())
    };
    base.join("glaze").join("incremental-nodes")
}

struct RunState {
    config: IncrementalCacheConfig,
    mode: String,
    hits: usize,
    misses: usize,
    hit_ms: f64,
    store_ms: f64,
    bytes_written: u64,
    depth: usize,
}

thread_local! {
    static ACTIVE: RefCell<Option<RunState>> = const { RefCell::new(None) };
    static SUSPEND: Cell<u32> = const { Cell::new(0) };
}

static LAST_STATS: Mutex<Option<CacheRunStats>> = Mutex::new(None);

/// Start a cache run for one top-level evaluation. Returns true when the disk
/// cache is active. Nested calls keep the outer run.
pub fn begin_run(mode: &str) -> bool {
    let config = IncrementalCacheConfig::from_env();
    let mut started = false;
    ACTIVE.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(state) = guard.as_mut() {
            state.depth += 1;
        } else {
            guard.replace(RunState {
                config: config.clone(),
                mode: mode.to_string(),
                hits: 0,
                misses: 0,
                hit_ms: 0.0,
                store_ms: 0.0,
                bytes_written: 0,
                depth: 1,
            });
            started = true;
        }
    });
    started && config.enabled
}

/// Finish a cache run and return its hit/miss and timing totals. The totals are
/// also published as [`last_stats`] for the editor readout.
pub fn end_run() -> CacheRunStats {
    let mut finished: Option<CacheRunStats> = None;
    ACTIVE.with(|slot| {
        let mut guard = slot.borrow_mut();
        let done = match guard.as_mut() {
            Some(state) if state.depth <= 1 => {
                let enabled = state.config.enabled;
                Some(if enabled {
                    CacheRunStats {
                        hits: state.hits,
                        misses: state.misses,
                        hit_ms: state.hit_ms,
                        store_ms: state.store_ms,
                        bytes_written: state.bytes_written,
                    }
                } else {
                    CacheRunStats::default()
                })
            }
            Some(state) => {
                state.depth -= 1;
                None
            }
            None => None,
        };
        if done.is_some() {
            *guard = None;
        }
        finished = done;
    });
    let stats = finished.unwrap_or_default();
    if let Some(state) = ACTIVE.with(|slot| slot.borrow().as_ref().map(|s| s.depth)) {
        if state > 0 {
            // Nested end: do not overwrite the last published readout.
            return stats;
        }
    }
    if let Ok(mut guard) = LAST_STATS.lock() {
        *guard = Some(stats);
    }
    stats
}

/// True when a cache run is active in this thread.
pub fn active() -> bool {
    ACTIVE.with(|slot| slot.borrow().is_some())
}

/// True when a cache run is active and not suspended for a feedback evaluation.
pub fn disk_cache_allowed() -> bool {
    active() && SUSPEND.with(|c| c.get() == 0)
}

/// RAII guard that suspends disk cache reads and writes in this thread. Used by
/// `graph_iterate`, whose subgraph result depends on the previous iteration
/// through a thread-local feedback input that is not part of the graph keys.
pub struct SuspendGuard;
impl Drop for SuspendGuard {
    fn drop(&mut self) {
        SUSPEND.with(|c| c.set(c.get().saturating_sub(1)));
    }
}

/// Suspend the disk cache until the returned guard is dropped.
pub fn suspend() -> SuspendGuard {
    SUSPEND.with(|c| c.set(c.get() + 1));
    SuspendGuard
}

/// Evaluation mode tag mixed into every node cache key.
pub fn mode_tag() -> String {
    ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| s.mode.clone())
            .unwrap_or_else(|| "standard".to_string())
    })
}

/// Last completed cache run totals (used by the editor readout).
pub fn last_stats() -> CacheRunStats {
    LAST_STATS
        .lock()
        .ok()
        .and_then(|g| *g)
        .unwrap_or_default()
}

fn entry_path(dir: &Path, key: u64) -> PathBuf {
    dir.join(format!("{key:016x}.{EXT}"))
}

/// Try to load a cached node output set for `key`.
pub fn lookup(key: u64, expected_outputs: usize, expected_size: usize) -> Option<Vec<Image>> {
    let (config, enabled) = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.config.clone(), s.config.enabled))
            .unwrap_or_else(|| (IncrementalCacheConfig::from_env(), false))
    });
    if !enabled || config.max_bytes == 0 || !active() {
        return None;
    }
    let path = entry_path(&config.dir, key);
    let started = Instant::now();
    let bytes = match std::fs::read(&path) {
        Ok(b) => b,
        Err(_) => {
            record_miss(started.elapsed().as_secs_f64() * 1000.0);
            return None;
        }
    };
    match decode_entry(&bytes, expected_outputs, expected_size) {
        Some(images) => {
            record_hit(started.elapsed().as_secs_f64() * 1000.0);
            Some(images)
        }
        None => {
            // Corrupt or stale entry: remove it and evaluate the node again.
            let _ = std::fs::remove_file(&path);
            record_miss(started.elapsed().as_secs_f64() * 1000.0);
            None
        }
    }
}

/// Store one evaluated node output set. Fails silently when the entry is bigger
/// than the cache cap or the folder cannot be written.
pub fn store(key: u64, images: &[Image]) {
    let (config, enabled) = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.config.clone(), s.config.enabled))
            .unwrap_or_else(|| (IncrementalCacheConfig::from_env(), false))
    });
    if !enabled || config.max_bytes == 0 || !active() || images.is_empty() {
        return;
    }
    let started = Instant::now();
    let bytes = encode_entry(images);
    if bytes.len() as u64 > config.max_bytes {
        return;
    }
    if std::fs::create_dir_all(&config.dir).is_err() {
        return;
    }
    let path = entry_path(&config.dir, key);
    let tmp = config.dir.join(format!(
        "{key:016x}.{}.{}.tmp",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    let ok = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&tmp)?;
        file.write_all(&bytes)?;
        file.flush()?;
        drop(file);
        if std::fs::rename(&tmp, &path).is_err() {
            let _ = std::fs::remove_file(&tmp);
            if !path.is_file() {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Other,
                    "cache rename failed",
                ));
            }
        }
        Ok(())
    })();
    if ok.is_ok() {
        prune_to_cap(&config.dir, config.max_bytes, Some(&path));
        record_store(started.elapsed().as_secs_f64() * 1000.0, bytes.len() as u64);
    }
}

fn record_hit(ms: f64) {
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.hits += 1;
            state.hit_ms += ms;
        }
    });
}

fn record_miss(ms: f64) {
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.misses += 1;
            // Miss lookup time is not counted as hit time; callers report total lookup.
            let _ = ms;
        }
    });
}

fn record_store(ms: f64, bytes: u64) {
    ACTIVE.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.store_ms += ms;
            state.bytes_written += bytes;
        }
    });
}

fn encode_entry(images: &[Image]) -> Vec<u8> {
    let pixel_bytes: usize = images
        .iter()
        .map(|img| {
            let values = img.width * img.height * if img.color { 4 } else { 1 };
            values * 4
        })
        .sum();
    let mut out = Vec::with_capacity(24 + images.len() * 13 + pixel_bytes);
    out.extend_from_slice(MAGIC);
    out.extend_from_slice(&(images.len() as u32).to_le_bytes());
    for img in images {
        out.extend_from_slice(&(img.width as u32).to_le_bytes());
        out.extend_from_slice(&(img.height as u32).to_le_bytes());
        out.push(if img.color { 1 } else { 0 });
        if img.color {
            for p in img.rgba_data() {
                for v in p {
                    out.extend_from_slice(&v.to_bits().to_le_bytes());
                }
            }
        } else {
            for v in img.gray_data() {
                out.extend_from_slice(&v.to_bits().to_le_bytes());
            }
        }
    }
    out
}

fn decode_entry(bytes: &[u8], expected_outputs: usize, expected_size: usize) -> Option<Vec<Image>> {
    if bytes.len() < 16 || &bytes[0..8] != MAGIC {
        return None;
    }
    let mut pos = 8usize;
    let count = u32::from_le_bytes(bytes.get(pos..pos + 4)?.try_into().ok()?) as usize;
    pos += 4;
    if count == 0 || count != expected_outputs {
        return None;
    }
    let mut images = Vec::with_capacity(count);
    for _ in 0..count {
        if bytes.len() < pos + 9 {
            return None;
        }
        let width = u32::from_le_bytes(bytes[pos..pos + 4].try_into().ok()?) as usize;
        let height = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
        let color = match bytes[pos + 8] {
            0 => false,
            1 => true,
            _ => return None,
        };
        pos += 9;
        if width != expected_size || height != expected_size || width == 0 || height == 0 {
            return None;
        }
        let values = width.checked_mul(height)?.checked_mul(if color { 4 } else { 1 })?;
        let bytes_needed = values.checked_mul(4)?;
        if bytes.len() < pos + bytes_needed {
            return None;
        }
        if color {
            let mut img = Image::new_rgba(width, height, [0.0; 4]);
            {
                let data = img.rgba_data_mut();
                let mut idx = 0usize;
                for px in data.iter_mut() {
                    for c in px.iter_mut() {
                        let bits = u32::from_le_bytes(bytes[pos + idx * 4..pos + idx * 4 + 4].try_into().ok()?);
                        let v = f32::from_bits(bits);
                        if !v.is_finite() {
                            return None;
                        }
                        *c = v;
                        idx += 1;
                    }
                }
            }
            images.push(img);
        } else {
            let mut img = Image::new_gray(width, height, 0.0);
            {
                let data = img.gray_data_mut();
                for (i, slot) in data.iter_mut().enumerate() {
                    let bits = u32::from_le_bytes(
                        bytes[pos + i * 4..pos + i * 4 + 4].try_into().ok()?,
                    );
                    let v = f32::from_bits(bits);
                    if !v.is_finite() {
                        return None;
                    }
                    *slot = v;
                }
            }
            images.push(img);
        }
        pos += bytes_needed;
    }
    if pos != bytes.len() {
        return None;
    }
    Some(images)
}

/// Current on-disk incremental cache state.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IncrementalCacheInfo {
    pub dir: String,
    pub exists: bool,
    pub files: usize,
    pub bytes: u64,
    pub max_bytes: u64,
    pub max_mb: u64,
}

/// Result of clearing the incremental cache.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IncrementalCacheCleared {
    pub dir: String,
    pub files_removed: usize,
    pub bytes_removed: u64,
}

fn list_entries(dir: &Path) -> Vec<(PathBuf, u64, SystemTime)> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some(EXT) {
            continue;
        }
        let Ok(meta) = entry.metadata() else { continue };
        if !meta.is_file() {
            continue;
        }
        let modified = meta.modified().unwrap_or(UNIX_EPOCH);
        out.push((path, meta.len(), modified));
    }
    out
}

fn prune_to_cap(dir: &Path, max_bytes: u64, keep: Option<&Path>) {
    let mut entries = list_entries(dir);
    let mut total: u64 = entries.iter().map(|(_, len, _)| *len).sum();
    if total <= max_bytes {
        return;
    }
    entries.sort_by_key(|(_, _, modified)| *modified);
    for (path, len, _) in entries {
        if total <= max_bytes {
            break;
        }
        if keep.is_some_and(|k| k == path.as_path()) {
            continue;
        }
        if std::fs::remove_file(&path).is_ok() {
            total = total.saturating_sub(len);
        }
    }
}

/// Current on-disk incremental cache state using the environment defaults.
pub fn incremental_cache_info() -> Result<IncrementalCacheInfo> {
    Ok(incremental_cache_info_for(&IncrementalCacheConfig::from_env()))
}

/// Current on-disk incremental cache state for an explicit configuration.
pub fn incremental_cache_info_for(config: &IncrementalCacheConfig) -> IncrementalCacheInfo {
    let entries = list_entries(&config.dir);
    IncrementalCacheInfo {
        dir: config.dir.display().to_string(),
        exists: config.dir.is_dir(),
        files: entries.len(),
        bytes: entries.iter().map(|(_, len, _)| *len).sum(),
        max_bytes: config.max_bytes,
        max_mb: config.max_bytes / (1024 * 1024),
    }
}

/// Clear every cached node output under the incremental cache folder.
pub fn clear_incremental_cache() -> Result<IncrementalCacheCleared> {
    clear_incremental_cache_for(&IncrementalCacheConfig::from_env())
}

/// Clear the incremental cache for an explicit configuration.
pub fn clear_incremental_cache_for(config: &IncrementalCacheConfig) -> Result<IncrementalCacheCleared> {
    let dir = &config.dir;
    if !dir.exists() {
        return Ok(IncrementalCacheCleared {
            dir: dir.display().to_string(),
            files_removed: 0,
            bytes_removed: 0,
        });
    }
    let before = list_entries(dir);
    let files_removed = before.len();
    let bytes_removed = before.iter().map(|(_, len, _)| *len).sum();
    for (path, _, _) in &before {
        std::fs::remove_file(path).map_err(|e| {
            GlazeError::io(format!(
                "cannot remove incremental cache entry '{}': {e}",
                path.display()
            ))
        })?;
    }
    Ok(IncrementalCacheCleared {
        dir: dir.display().to_string(),
        files_removed,
        bytes_removed,
    })
}
