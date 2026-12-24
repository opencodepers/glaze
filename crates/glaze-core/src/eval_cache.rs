//! On-disk incremental node cache (v3.0.0, project namespaces in v3.1.0).
//!
//! Each evaluated node output set is stored under a content key that covers the
//! node graph hash (node id, type, parameters and upstream keys), resolution,
//! project seed and evaluation mode (standard or streamed). Re-rendering a graph
//! after a small edit reuses every unchanged branch, and the loaded pixels are
//! bit-identical to a fresh evaluation because the raw `f32` samples are stored.
//!
//! Entries live in one namespace folder per project under `namespaces/<id>/`.
//! The size cap is applied to each namespace on its own, so writing a second
//! project can never prune the first project's entries. A small `meta.json`
//! records the project name, cumulative hits and misses and the last used time
//! for the cache inspector.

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
const META: &str = "meta.json";
const NAMESPACES: &str = "namespaces";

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
    /// (default 1024 per project namespace).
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

fn hash64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Stable namespace id for a project name: readable slug plus a short hash so
/// two projects with similar names never share a folder.
pub fn namespace_id(project: &str) -> String {
    let mut slug = String::new();
    for c in project.trim().chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.ends_with('_') && !slug.is_empty() {
            slug.push('_');
        }
        if slug.len() >= 32 {
            break;
        }
    }
    let slug = slug.trim_matches('_');
    let slug = if slug.is_empty() { "project" } else { slug };
    let hash = hash64(project.trim().as_bytes());
    format!("{slug}-{:08x}", (hash >> 32) as u32)
}

fn namespace_dir(root: &Path, project: &str) -> PathBuf {
    root.join(NAMESPACES).join(namespace_id(project))
}

struct RunState {
    config: IncrementalCacheConfig,
    mode: String,
    project: String,
    ns_id: String,
    ns_dir: PathBuf,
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

/// Start a cache run for one top-level evaluation in the `default` namespace.
/// Prefer [`begin_run_for`] so the run is namespaced by project name.
pub fn begin_run(mode: &str) -> bool {
    begin_run_for(mode, "default")
}

/// Start a cache run for one top-level evaluation in a project namespace.
/// Returns true when the disk cache is active. Nested calls keep the outer run.
pub fn begin_run_for(mode: &str, project: &str) -> bool {
    let config = IncrementalCacheConfig::from_env();
    let name = if project.trim().is_empty() {
        "default".to_string()
    } else {
        project.trim().to_string()
    };
    let ns_id = namespace_id(&name);
    let ns_dir = namespace_dir(&config.dir, &name);
    let mut started = false;
    ACTIVE.with(|slot| {
        let mut guard = slot.borrow_mut();
        if let Some(state) = guard.as_mut() {
            state.depth += 1;
        } else {
            guard.replace(RunState {
                config: config.clone(),
                mode: mode.to_string(),
                project: name.clone(),
                ns_id: ns_id.clone(),
                ns_dir: ns_dir.clone(),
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
    let mut finished_state: Option<(IncrementalCacheConfig, String, String, PathBuf, CacheRunStats)> =
        None;
    ACTIVE.with(|slot| {
        let mut guard = slot.borrow_mut();
        let done = match guard.as_mut() {
            Some(state) if state.depth <= 1 => {
                let enabled = state.config.enabled;
                let stats = if enabled {
                    CacheRunStats {
                        hits: state.hits,
                        misses: state.misses,
                        hit_ms: state.hit_ms,
                        store_ms: state.store_ms,
                        bytes_written: state.bytes_written,
                    }
                } else {
                    CacheRunStats::default()
                };
                finished_state = Some((
                    state.config.clone(),
                    state.project.clone(),
                    state.ns_id.clone(),
                    state.ns_dir.clone(),
                    stats,
                ));
                Some(stats)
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
    let nested = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| s.depth > 0)
            .unwrap_or(false)
    });
    if nested {
        // Nested end: do not overwrite the last published readout.
        return stats;
    }
    if let Some((config, project, ns_id, ns_dir, stats)) = finished_state {
        if config.enabled && (stats.hits > 0 || stats.misses > 0 || stats.bytes_written > 0) {
            update_meta(&config, &ns_dir, &ns_id, &project, stats.hits, stats.misses);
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
    let (config, enabled, ns_dir) = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.config.clone(), s.config.enabled, s.ns_dir.clone()))
            .unwrap_or_else(|| (IncrementalCacheConfig::from_env(), false, PathBuf::new()))
    });
    if !enabled || config.max_bytes == 0 || !active() || ns_dir.as_os_str().is_empty() {
        return None;
    }
    let path = entry_path(&ns_dir, key);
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
    let (config, enabled, ns_dir) = ACTIVE.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.config.clone(), s.config.enabled, s.ns_dir.clone()))
            .unwrap_or_else(|| (IncrementalCacheConfig::from_env(), false, PathBuf::new()))
    });
    if !enabled || config.max_bytes == 0 || !active() || images.is_empty() {
        return;
    }
    let started = Instant::now();
    let bytes = encode_entry(images);
    if bytes.len() as u64 > config.max_bytes {
        return;
    }
    if std::fs::create_dir_all(&ns_dir).is_err() {
        return;
    }
    let path = entry_path(&ns_dir, key);
    let tmp = ns_dir.join(format!(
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
        prune_to_cap(&ns_dir, config.max_bytes, Some(&path));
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
                        let bits = u32::from_le_bytes(
                            bytes[pos + idx * 4..pos + idx * 4 + 4].try_into().ok()?,
                        );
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

/// Current on-disk incremental cache state (kept compatible with v3.0.0 fields,
/// with project namespaces added in v3.1.0).
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IncrementalCacheInfo {
    pub dir: String,
    pub exists: bool,
    pub files: usize,
    pub bytes: u64,
    pub max_bytes: u64,
    pub max_mb: u64,
    #[serde(default)]
    pub total_projects: usize,
    #[serde(default)]
    pub hit_rate: f64,
    #[serde(default)]
    pub namespaces: Vec<CacheNamespaceInfo>,
}

/// One project namespace in the cache inspector.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheNamespaceInfo {
    pub id: String,
    pub project: String,
    pub dir: String,
    pub files: usize,
    pub bytes: u64,
    pub max_bytes: u64,
    pub max_mb: u64,
    pub hits: u64,
    pub misses: u64,
    pub hit_rate: f64,
    pub last_used_unix: u64,
    pub last_used: String,
}

/// Result of clearing the incremental cache.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct IncrementalCacheCleared {
    pub dir: String,
    pub files_removed: usize,
    pub bytes_removed: u64,
    #[serde(default)]
    pub projects_cleared: Vec<String>,
}

/// Result of pruning oldest entries.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachePruneReport {
    pub dir: String,
    pub files_removed: usize,
    pub bytes_removed: u64,
    #[serde(default)]
    pub projects: Vec<CachePruneProject>,
}

/// Per-project prune detail.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CachePruneProject {
    pub id: String,
    pub project: String,
    pub files_removed: usize,
    pub bytes_removed: u64,
}

/// Result of clearing one project namespace.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct CacheProjectCleared {
    pub dir: String,
    pub id: String,
    pub project: String,
    pub files_removed: usize,
    pub bytes_removed: u64,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
struct NamespaceMeta {
    project: String,
    #[serde(default)]
    hits: u64,
    #[serde(default)]
    misses: u64,
    #[serde(default)]
    last_used_unix: u64,
    #[serde(default)]
    created_unix: u64,
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Format a Unix timestamp as `YYYY-MM-DD HH:MM:SS UTC` without external crates.
pub fn format_unix_utc(unix: u64) -> String {
    let days = (unix / 86400) as i64;
    let rem = unix % 86400;
    let (h, m, s) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{d:02} {h:02}:{m:02}:{s:02} UTC")
}

fn read_meta(dir: &Path) -> Option<NamespaceMeta> {
    let bytes = std::fs::read(dir.join(META)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_meta(dir: &Path, meta: &NamespaceMeta) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(bytes) = serde_json::to_vec_pretty(meta) else {
        return;
    };
    let tmp = dir.join(format!("{META}.{}.tmp", std::process::id()));
    if std::fs::write(&tmp, bytes).is_ok() && std::fs::rename(&tmp, dir.join(META)).is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
}

fn update_meta(
    config: &IncrementalCacheConfig,
    dir: &Path,
    _id: &str,
    project: &str,
    hits: usize,
    misses: usize,
) {
    if !config.enabled {
        return;
    }
    let now = now_unix();
    let mut meta = read_meta(dir).unwrap_or_else(|| NamespaceMeta {
        project: project.to_string(),
        hits: 0,
        misses: 0,
        last_used_unix: now,
        created_unix: now,
    });
    meta.project = project.to_string();
    meta.hits = meta.hits.saturating_add(hits as u64);
    meta.misses = meta.misses.saturating_add(misses as u64);
    meta.last_used_unix = now;
    write_meta(dir, &meta);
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

fn namespaces_root(config: &IncrementalCacheConfig) -> PathBuf {
    config.dir.join(NAMESPACES)
}

fn collect_namespace(config: &IncrementalCacheConfig, dir: &Path, id: &str) -> CacheNamespaceInfo {
    let entries = list_entries(dir);
    let bytes: u64 = entries.iter().map(|(_, len, _)| *len).sum();
    let meta = read_meta(dir).unwrap_or_else(|| NamespaceMeta {
        project: id.to_string(),
        hits: 0,
        misses: 0,
        last_used_unix: 0,
        created_unix: 0,
    });
    let denom = meta.hits + meta.misses;
    let hit_rate = if denom > 0 {
        meta.hits as f64 / denom as f64
    } else {
        0.0
    };
    CacheNamespaceInfo {
        id: id.to_string(),
        project: meta.project.clone(),
        dir: dir.display().to_string(),
        files: entries.len(),
        bytes,
        max_bytes: config.max_bytes,
        max_mb: config.max_bytes / (1024 * 1024),
        hits: meta.hits,
        misses: meta.misses,
        hit_rate: (hit_rate * 10000.0).round() / 10000.0,
        last_used_unix: meta.last_used_unix,
        last_used: if meta.last_used_unix > 0 {
            format_unix_utc(meta.last_used_unix)
        } else {
            "never".to_string()
        },
    }
}

/// List every project namespace with entry counts, bytes, hit rate and last use.
pub fn list_namespaces_for(config: &IncrementalCacheConfig) -> Vec<CacheNamespaceInfo> {
    let mut out = Vec::new();
    let root = namespaces_root(config);
    let Ok(entries) = std::fs::read_dir(&root) else {
        return out;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(id) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let info = collect_namespace(config, &path, id);
        if info.files > 0 || path.join(META).is_file() {
            out.push(info);
        }
    }
    out.sort_by(|a, b| {
        b.last_used_unix
            .cmp(&a.last_used_unix)
            .then_with(|| a.project.cmp(&b.project))
            .then_with(|| a.id.cmp(&b.id))
    });
    out
}

/// List namespaces using the environment configuration.
pub fn list_namespaces() -> Vec<CacheNamespaceInfo> {
    list_namespaces_for(&IncrementalCacheConfig::from_env())
}

/// Current on-disk incremental cache state using the environment defaults.
pub fn incremental_cache_info() -> Result<IncrementalCacheInfo> {
    Ok(incremental_cache_info_for(&IncrementalCacheConfig::from_env()))
}

/// Current on-disk incremental cache state for an explicit configuration.
pub fn incremental_cache_info_for(config: &IncrementalCacheConfig) -> IncrementalCacheInfo {
    let legacy = list_entries(&config.dir);
    let namespaces = list_namespaces_for(config);
    let files = legacy.len() + namespaces.iter().map(|n| n.files).sum::<usize>();
    let bytes = legacy.iter().map(|(_, len, _)| *len).sum::<u64>()
        + namespaces.iter().map(|n| n.bytes).sum::<u64>();
    let hits: u64 = namespaces.iter().map(|n| n.hits).sum();
    let misses: u64 = namespaces.iter().map(|n| n.misses).sum();
    let denom = hits + misses;
    let hit_rate = if denom > 0 {
        hits as f64 / denom as f64
    } else {
        0.0
    };
    IncrementalCacheInfo {
        dir: config.dir.display().to_string(),
        exists: config.dir.is_dir(),
        files,
        bytes,
        max_bytes: config.max_bytes,
        max_mb: config.max_bytes / (1024 * 1024),
        total_projects: namespaces.len(),
        hit_rate: (hit_rate * 10000.0).round() / 10000.0,
        namespaces,
    }
}

fn find_namespace<'a>(
    namespaces: &'a [CacheNamespaceInfo],
    project: &str,
) -> Option<&'a CacheNamespaceInfo> {
    let needle = project.trim();
    namespaces.iter().find(|n| {
        n.project.eq_ignore_ascii_case(needle) || n.id.eq_ignore_ascii_case(needle)
    })
}

/// Remove the oldest quarter of entries from every matching namespace, or from
/// all namespaces when `project` is None.
pub fn prune_incremental_cache(project: Option<&str>) -> Result<CachePruneReport> {
    prune_incremental_cache_for(&IncrementalCacheConfig::from_env(), project)
}

/// Prune oldest entries for an explicit configuration.
pub fn prune_incremental_cache_for(
    config: &IncrementalCacheConfig,
    project: Option<&str>,
) -> Result<CachePruneReport> {
    let namespaces = list_namespaces_for(config);
    let selected: Vec<&CacheNamespaceInfo> = match project {
        Some(name) => match find_namespace(&namespaces, name) {
            Some(ns) => vec![ns],
            None => {
                return Err(GlazeError::usage(format!(
                    "no cache namespace for project '{name}'; use `glaze cache list`"
                )))
            }
        },
        None => namespaces.iter().collect(),
    };
    let mut report = CachePruneReport {
        dir: config.dir.display().to_string(),
        files_removed: 0,
        bytes_removed: 0,
        projects: Vec::new(),
    };
    for ns in selected {
        let dir = PathBuf::from(&ns.dir);
        let mut entries = list_entries(&dir);
        entries.sort_by_key(|(_, _, modified)| *modified);
        let remove_count = ((entries.len() + 3) / 4).max(if entries.is_empty() { 0 } else { 1 });
        let mut removed_files = 0usize;
        let mut removed_bytes = 0u64;
        for (path, len, _) in entries.into_iter().take(remove_count) {
            if std::fs::remove_file(&path).is_ok() {
                removed_files += 1;
                removed_bytes += len;
            }
        }
        report.files_removed += removed_files;
        report.bytes_removed += removed_bytes;
        report.projects.push(CachePruneProject {
            id: ns.id.clone(),
            project: ns.project.clone(),
            files_removed: removed_files,
            bytes_removed: removed_bytes,
        });
    }
    Ok(report)
}

/// Remove a cache directory, retrying on Windows when another process is
/// still closing or creating entries inside it (os error 145 / 5 / 32).
fn remove_dir_all_retry(path: &std::path::Path) -> std::io::Result<()> {
    let mut last = None;
    for attempt in 0..20 {
        match std::fs::remove_dir_all(path) {
            Ok(()) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e)
                if attempt < 19
                    && matches!(e.raw_os_error(), Some(145) | Some(5) | Some(32)) =>
            {
                last = Some(e);
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(e) => return Err(e),
        }
    }
    Err(last.unwrap())
}

/// Clear one project namespace. Returns an error when no namespace matches.
pub fn clear_project_incremental_cache(project: &str) -> Result<CacheProjectCleared> {
    clear_project_incremental_cache_for(&IncrementalCacheConfig::from_env(), project)
}

/// Clear one project namespace for an explicit configuration.
pub fn clear_project_incremental_cache_for(
    config: &IncrementalCacheConfig,
    project: &str,
) -> Result<CacheProjectCleared> {
    let namespaces = list_namespaces_for(config);
    let Some(ns) = find_namespace(&namespaces, project) else {
        return Err(GlazeError::usage(format!(
            "no cache namespace for project '{project}'; use `glaze cache list`"
        )));
    };
    let dir = PathBuf::from(&ns.dir);
    let entries = list_entries(&dir);
    let files_removed = entries.len();
    let bytes_removed: u64 = entries.iter().map(|(_, len, _)| *len).sum();
    if dir.exists() {
        remove_dir_all_retry(&dir).map_err(|e| {
            GlazeError::io(format!(
                "cannot remove cache namespace '{}': {e}",
                dir.display()
            ))
        })?;
    }
    Ok(CacheProjectCleared {
        dir: config.dir.display().to_string(),
        id: ns.id.clone(),
        project: ns.project.clone(),
        files_removed,
        bytes_removed,
    })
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
            projects_cleared: Vec::new(),
        });
    }
    let mut files_removed = 0usize;
    let mut bytes_removed = 0u64;
    let mut projects_cleared = Vec::new();
    let root = namespaces_root(config);
    if root.is_dir() {
        if let Ok(entries) = std::fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let ns_entries = list_entries(&path);
                files_removed += ns_entries.len();
                bytes_removed += ns_entries.iter().map(|(_, len, _)| *len).sum::<u64>();
                projects_cleared.push(
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("project")
                        .to_string(),
                );
                remove_dir_all_retry(&path).map_err(|e| {
                    GlazeError::io(format!(
                        "cannot remove cache namespace '{}': {e}",
                        path.display()
                    ))
                })?;
            }
        }
    }
    for (path, len, _) in list_entries(dir) {
        std::fs::remove_file(&path).map_err(|e| {
            GlazeError::io(format!(
                "cannot remove incremental cache entry '{}': {e}",
                path.display()
            ))
        })?;
        files_removed += 1;
        bytes_removed += len;
    }
    Ok(IncrementalCacheCleared {
        dir: dir.display().to_string(),
        files_removed,
        bytes_removed,
        projects_cleared,
    })
}
