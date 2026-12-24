//! Resumable render queue (v2.0.0).
//!
//! A queue file is strict JSON with a list of jobs. Each job names a document
//! (`.glaze` project), an output folder, a size, a map selection and an export
//! target. Running the queue writes a state file after every job so a stopped
//! or interrupted run can resume without repeating finished jobs.

use crate::batch::{self, BatchFile, BatchJob};
use crate::error::{GlazeError, Result};
use crate::graph::load_validated;
use crate::MAP_KEYS;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

/// Format identifier in every queue file.
pub const QUEUE_FORMAT: &str = "glaze-queue";
/// Supported queue file version.
pub const QUEUE_VERSION: u32 = 1;
/// Format identifier in every queue state file.
pub const QUEUE_STATE_FORMAT: &str = "glaze-queue-state";
/// Allowed export targets.
pub const QUEUE_TARGETS: [&str; 5] = ["generic", "unity", "unreal", "gltf", "usd"];
/// Allowed image formats.
pub const QUEUE_FORMATS: [&str; 6] = ["png8", "png16", "exr-half", "exr-float", "tiff8", "tiff16"];

fn default_format() -> String {
    "png8".to_string()
}

fn is_zero_i32(v: &i32) -> bool {
    *v == 0
}

/// A queue file with its jobs. Unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueFile {
    pub format: String,
    pub version: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub jobs: Vec<QueueJob>,
}

/// One render job in a queue file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QueueJob {
    /// Optional job id. Defaults to `job_<index>` (1-based).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Path to the `.glaze` document, relative to the queue file folder.
    pub document: String,
    /// Output folder, relative to the queue file folder.
    pub out: String,
    /// Export target: generic, unity, unreal, gltf or usd.
    #[serde(default)]
    pub target: String,
    /// Image format: png8, png16, exr-half, exr-float, tiff8 or tiff16.
    #[serde(default = "default_format")]
    pub format: String,
    /// Square output resolution, 64..=4096.
    pub size: u32,
    /// Selected maps. Missing means all seven maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps: Option<Vec<String>>,
    /// Write the portable material description for glTF or USD targets.
    #[serde(default)]
    pub material: bool,
    /// Scheduling priority from -100 to 100. Higher values run first; 0 is normal.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub priority: i32,
}

impl QueueJob {
    pub fn effective_id(&self, index: usize) -> String {
        match &self.id {
            Some(id) if !id.trim().is_empty() => id.clone(),
            _ => format!("job_{}", index + 1),
        }
    }

    pub fn effective_target(&self) -> String {
        if self.target.trim().is_empty() {
            "generic".to_string()
        } else {
            self.target.clone()
        }
    }

    pub fn effective_maps(&self) -> Vec<String> {
        match &self.maps {
            Some(maps) => maps.clone(),
            None => MAP_KEYS.iter().map(|k| k.to_string()).collect(),
        }
    }

    pub(crate) fn to_batch_job(&self, index: usize) -> BatchJob {
        let mut job = BatchJob {
            id: Some(self.effective_id(index)),
            project: self.document.clone(),
            out: self.out.clone(),
            target: self.effective_target(),
            format: self.format.clone(),
            size: self.size,
            resolution: None,
            maps: self.maps.clone(),
            channels: None,
            preset: None,
            material: self.material,
            bake: None,
            bake_preset: None,
            bake_format: None,
        };
        if job.format.trim().is_empty() {
            job.format = default_format();
        }
        job
    }
}

/// Result of one queue job as recorded in the queue state file.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueJobRecord {
    pub id: String,
    pub document: String,
    pub out: String,
    pub target: String,
    pub format: String,
    pub size: u32,
    /// `ok`, `failed`, `cancelled` or `pending`.
    pub status: String,
    #[serde(default)]
    pub wall_ms: u64,
    #[serde(default)]
    pub export_ms: u64,
    #[serde(default)]
    pub output_bytes: u64,
    #[serde(default)]
    pub files: Vec<BatchFile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumed: bool,
    /// Job scheduling priority copied from the queue file.
    #[serde(default, skip_serializing_if = "is_zero_i32")]
    pub priority: i32,
    /// Measured process high-water RSS for this job in KiB (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_kb: Option<u64>,
    /// Memory report for this job, including streamed spill statistics (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<crate::eval::MemoryReport>,
    /// Log file written for this job (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

impl QueueJobRecord {
    pub(crate) fn pending(job: &QueueJob, id: &str) -> Self {
        Self {
            id: id.to_string(),
            document: job.document.clone(),
            out: job.out.clone(),
            target: job.effective_target(),
            format: if job.format.trim().is_empty() {
                default_format()
            } else {
                job.format.clone()
            },
            size: job.size,
            status: "pending".to_string(),
            wall_ms: 0,
            export_ms: 0,
            output_bytes: 0,
            files: Vec::new(),
            error: None,
            resumed: false,
            priority: job.priority,
            peak_rss_kb: None,
            memory: None,
            log: None,
        }
    }
}

/// Queue state file written after every job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueState {
    pub format: String,
    pub version: u32,
    pub queue_file: String,
    pub total_jobs: usize,
    pub ok: usize,
    pub failed: usize,
    pub pending: usize,
    #[serde(default)]
    pub cancelled: usize,
    pub total_wall_ms: u64,
    pub total_export_ms: u64,
    pub total_output_bytes: u64,
    pub jobs: Vec<QueueJobRecord>,
    /// Worker ids that served the last distributed run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<String>,
    /// Pixel tiles scheduled by the last distributed run.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_total: usize,
    /// Pixel tiles finished by distributed workers.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_done: usize,
    /// Tile tasks returned to the queue after a worker dropped out.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub requeues: usize,
}

/// Summary printed or returned by a queue run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueRunSummary {
    pub queue_file: String,
    pub state_file: String,
    pub total_jobs: usize,
    pub ok: usize,
    pub failed: usize,
    pub pending: usize,
    pub cancelled: usize,
    #[serde(default)]
    pub resumed: usize,
    pub total_wall_ms: u64,
    pub total_export_ms: u64,
    pub total_output_bytes: u64,
    pub jobs: Vec<QueueJobRecord>,
    /// Worker ids that served the distributed run (empty for a sequential run).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<String>,
    /// Pixel tiles scheduled by the distributed run (0 for a sequential run).
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_total: usize,
    /// Pixel tiles finished by distributed workers.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_done: usize,
    /// Tile tasks returned to the queue after a worker dropped out.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub requeues: usize,
}

fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

impl QueueRunSummary {
    /// Exit code for supervisors: 0 when every job is ok, 2 when any job failed or
    /// was cancelled (or is still pending), 1 is reserved for usage errors.
    pub fn exit_code(&self) -> i32 {
        if self.failed == 0 && self.cancelled == 0 && self.pending == 0 {
            0
        } else {
            2
        }
    }
}

/// Progress callback events for a queue run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum QueueProgress {
    Started {
        index: usize,
        total: usize,
        id: String,
    },
    Finished {
        index: usize,
        total: usize,
        id: String,
        status: String,
    },
    /// A worker connected to the distributed coordinator.
    WorkerJoined { worker_id: String },
    /// A worker started a pixel tile.
    TileStarted {
        job_index: usize,
        tile_index: u8,
        worker_id: String,
    },
    /// A worker finished a pixel tile (or failed it).
    TileFinished {
        job_index: usize,
        tile_index: u8,
        worker_id: String,
    },
}

/// Queue status report: the queue definition plus the latest recorded state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct QueueStatus {
    pub queue_file: String,
    pub state_file: String,
    pub total_jobs: usize,
    pub ok: usize,
    pub failed: usize,
    pub pending: usize,
    pub cancelled: usize,
    pub has_state: bool,
    pub total_wall_ms: u64,
    pub total_export_ms: u64,
    pub total_output_bytes: u64,
    pub jobs: Vec<QueueJobRecord>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub workers: Vec<String>,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_total: usize,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub tiles_done: usize,
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub requeues: usize,
}

pub(crate) fn base_dir(queue_file: &Path) -> PathBuf {
    match queue_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

pub(crate) fn resolve_path(base: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

/// Default state file path: `<stem>.state.json` next to the queue file.
pub fn default_state_path(queue_file: &Path) -> PathBuf {
    let stem = queue_file
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("queue");
    match queue_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(format!("{stem}.state.json")),
        _ => PathBuf::from(format!("{stem}.state.json")),
    }
}

static QUEUE_LOG_OVERRIDE: std::sync::OnceLock<std::sync::Mutex<Option<PathBuf>>> =
    std::sync::OnceLock::new();

/// Set an explicit queue log folder (CLI `--queue-log-dir` or the editor Queue
/// panel). `None` falls back to `GLAZE_QUEUE_LOG_DIR`, then `batch-logs/` next
/// to the queue file.
pub fn set_queue_log_dir_override(dir: Option<PathBuf>) {
    let slot = QUEUE_LOG_OVERRIDE.get_or_init(|| std::sync::Mutex::new(None));
    if let Ok(mut guard) = slot.lock() {
        *guard = dir.filter(|p| !p.as_os_str().is_empty());
    }
}

/// Resolved queue log folder: explicit override, then `GLAZE_QUEUE_LOG_DIR`,
/// then `batch-logs/` next to the queue file.
pub fn queue_log_dir(queue_file: &Path) -> PathBuf {
    if let Some(slot) = QUEUE_LOG_OVERRIDE.get() {
        if let Ok(guard) = slot.lock() {
            if let Some(dir) = guard.as_ref() {
                return dir.clone();
            }
        }
    }
    if let Ok(value) = std::env::var("GLAZE_QUEUE_LOG_DIR") {
        let value = value.trim();
        if !value.is_empty() {
            return PathBuf::from(value);
        }
    }
    batch::default_log_dir(queue_file)
}

/// Write one queue job log in the same content class as batch logs and record
/// its path on `record.log`.
pub(crate) fn ensure_record_log(log_dir: &Path, record: &mut QueueJobRecord) -> Result<()> {
    let mut text = format!(
        "job: {}\nproject: {}\ndocument: {}\nout: {}\ntarget: {} format: {} size: {}\nstatus: {}\nwall_ms: {}\nexport_ms: {}\noutput_bytes: {}\n",
        record.id,
        record.document,
        record.document,
        record.out,
        record.target,
        record.format,
        record.size,
        record.status,
        record.wall_ms,
        record.export_ms,
        record.output_bytes
    );
    if record.resumed {
        text.push_str("resumed: true\n");
    }
    if let Some(err) = &record.error {
        text.push_str(&format!("error: {err}\n"));
    }
    if let Some(kb) = record.peak_rss_kb {
        text.push_str(&format!("peak_rss_kb: {kb}\n"));
    }
    if let Some(m) = &record.memory {
        text.push_str(&format!(
            "memory_mode: {}\nstreamed_maps: {}\nspill_bytes_written: {}\npeak_spill_bytes: {}\n",
            m.mode, m.streamed_maps, m.spill_bytes_written, m.peak_spill_bytes
        ));
    }
    for f in &record.files {
        text.push_str(&format!("file: {} {} {}\n", f.name, f.size, f.fnv1a64));
    }
    let path = batch::write_job_log(log_dir, &record.id, &text)?;
    record.log = Some(path.display().to_string());
    Ok(())
}

pub(crate) fn ensure_logs(log_dir: &Path, records: &mut [QueueJobRecord]) -> Result<()> {
    for record in records {
        ensure_record_log(log_dir, record)?;
    }
    Ok(())
}

/// Parse and validate a queue file from text. Relative paths are checked by
/// [`validate_queue_file`].
pub fn parse_queue_str(text: &str) -> Result<QueueFile> {
    let queue: QueueFile = serde_json::from_str(text)
        .map_err(|e| GlazeError::parse(format!("invalid queue file: {e}")))?;
    validate_queue_shape(&queue)?;
    Ok(queue)
}

fn validate_queue_shape(queue: &QueueFile) -> Result<()> {
    if queue.format != QUEUE_FORMAT {
        return Err(GlazeError::parse(format!(
            "queue format must be '{QUEUE_FORMAT}', got '{}'",
            queue.format
        )));
    }
    if queue.version != QUEUE_VERSION {
        return Err(GlazeError::parse(format!(
            "unsupported queue version {} (supported: {QUEUE_VERSION})",
            queue.version
        )));
    }
    if queue.jobs.is_empty() {
        return Err(GlazeError::validation(
            "queue must contain at least one job",
        ));
    }
    let mut ids = BTreeSet::new();
    for (i, job) in queue.jobs.iter().enumerate() {
        let id = job.effective_id(i);
        if !ids.insert(id.clone()) {
            return Err(GlazeError::validation(format!(
                "duplicate job id '{id}' in queue"
            )));
        }
        if job.document.trim().is_empty() {
            return Err(GlazeError::validation(format!(
                "job '{id}': document must not be empty"
            )));
        }
        if job.out.trim().is_empty() {
            return Err(GlazeError::validation(format!(
                "job '{id}': out must not be empty"
            )));
        }
        let target = job.effective_target();
        if !QUEUE_TARGETS.contains(&target.as_str()) {
            return Err(GlazeError::validation(format!(
                "job '{id}': unknown target '{target}' (valid: {})",
                QUEUE_TARGETS.join(", ")
            )));
        }
        let format = if job.format.trim().is_empty() {
            default_format()
        } else {
            job.format.clone()
        };
        if !QUEUE_FORMATS.contains(&format.as_str()) {
            return Err(GlazeError::validation(format!(
                "job '{id}': unknown format '{format}' (valid: {})",
                QUEUE_FORMATS.join(", ")
            )));
        }
        if !(64..=4096).contains(&job.size) {
            return Err(GlazeError::validation(format!(
                "job '{id}': size {} is outside the allowed range 64..=4096",
                job.size
            )));
        }
        if !(-100..=100).contains(&job.priority) {
            return Err(GlazeError::validation(format!(
                "job '{id}': priority {} is outside the allowed range -100..=100",
                job.priority
            )));
        }
        if let Some(maps) = &job.maps {
            let mut seen = BTreeSet::new();
            if maps.is_empty() {
                return Err(GlazeError::validation(format!(
                    "job '{id}': maps must not be empty"
                )));
            }
            for m in maps {
                if !MAP_KEYS.contains(&m.as_str()) {
                    return Err(GlazeError::validation(format!(
                        "job '{id}': unknown map '{m}' (valid: {})",
                        MAP_KEYS.join(", ")
                    )));
                }
                if !seen.insert(m.clone()) {
                    return Err(GlazeError::validation(format!(
                        "job '{id}': duplicate map '{m}'"
                    )));
                }
            }
        }
    }
    Ok(())
}

/// Load and fully validate a queue file, including its documents and output paths.
pub fn load_queue_file(queue_file: &Path) -> Result<QueueFile> {
    let text = fs::read_to_string(queue_file)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", queue_file.display())))?;
    let queue = parse_queue_str(&text)
        .map_err(|e| GlazeError::parse(format!("'{}': {}", queue_file.display(), e.one_line())))?;
    validate_queue_paths(&queue, queue_file)?;
    Ok(queue)
}

fn validate_queue_paths(queue: &QueueFile, queue_file: &Path) -> Result<()> {
    let base = base_dir(queue_file);
    for (i, job) in queue.jobs.iter().enumerate() {
        let id = job.effective_id(i);
        let document = resolve_path(&base, &job.document);
        if !document.is_file() {
            return Err(GlazeError::validation(format!(
                "job '{id}': document '{}' does not exist",
                job.document
            )));
        }
        load_validated(&document).map_err(|e| {
            GlazeError::validation(format!(
                "job '{id}': document '{}' is invalid: {}",
                job.document,
                e.one_line()
            ))
        })?;
        let out = resolve_path(&base, &job.out);
        if out.is_file() {
            return Err(GlazeError::validation(format!(
                "job '{id}': out '{}' is an existing file",
                job.out
            )));
        }
    }
    Ok(())
}

pub(crate) fn summarize(
    queue_file: &Path,
    _state_file: &Path,
    jobs: &[QueueJobRecord],
    total_wall_ms: u64,
    total_export_ms: u64,
) -> QueueState {
    let ok = jobs.iter().filter(|j| j.status == "ok").count();
    let failed = jobs.iter().filter(|j| j.status == "failed").count();
    let pending = jobs.iter().filter(|j| j.status == "pending").count();
    let cancelled = jobs.iter().filter(|j| j.status == "cancelled").count();
    let total_output_bytes = jobs
        .iter()
        .filter(|j| j.status == "ok")
        .map(|j| j.output_bytes)
        .sum();
    QueueState {
        format: QUEUE_STATE_FORMAT.to_string(),
        version: 1,
        queue_file: queue_file.display().to_string(),
        total_jobs: jobs.len(),
        ok,
        failed,
        pending,
        cancelled,
        total_wall_ms,
        total_export_ms,
        total_output_bytes,
        jobs: jobs.to_vec(),
        workers: Vec::new(),
        tiles_total: 0,
        tiles_done: 0,
        requeues: 0,
    }
}

pub(crate) fn state_to_summary(state: QueueState, state_file: &Path) -> QueueRunSummary {
    let resumed = state.jobs.iter().filter(|j| j.resumed).count();
    QueueRunSummary {
        queue_file: state.queue_file,
        state_file: state_file.display().to_string(),
        total_jobs: state.total_jobs,
        ok: state.ok,
        failed: state.failed,
        pending: state.pending,
        cancelled: state.cancelled,
        resumed,
        total_wall_ms: state.total_wall_ms,
        total_export_ms: state.total_export_ms,
        total_output_bytes: state.total_output_bytes,
        jobs: state.jobs,
        workers: state.workers,
        tiles_total: state.tiles_total,
        tiles_done: state.tiles_done,
        requeues: state.requeues,
    }
}

pub(crate) fn write_state(state_file: &Path, state: &QueueState) -> Result<()> {
    let text = serde_json::to_string_pretty(state)
        .map_err(|e| GlazeError::io(format!("cannot serialise queue state: {e}")))?;
    batch::write_text_atomic(state_file, &format!("{text}\n"))
}

/// Load a queue state file.
pub fn load_queue_state(state_file: &Path) -> Result<QueueState> {
    let text = fs::read_to_string(state_file)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", state_file.display())))?;
    let state: QueueState = serde_json::from_str(&text).map_err(|e| {
        GlazeError::parse(format!(
            "invalid queue state '{}': {e}",
            state_file.display()
        ))
    })?;
    if state.format != QUEUE_STATE_FORMAT {
        return Err(GlazeError::parse(format!(
            "queue state '{}' has format '{}', expected '{QUEUE_STATE_FORMAT}'",
            state_file.display(),
            state.format
        )));
    }
    Ok(state)
}

/// Queue status: job states from the recorded state file (or all pending when the
/// queue has not run yet). Never renders anything.
pub fn queue_status(queue_file: &Path, state_override: Option<&Path>) -> Result<QueueStatus> {
    let queue = load_queue_file(queue_file)?;
    let state_file = state_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_state_path(queue_file));
    let mut records = Vec::new();
    let mut state_total_wall = 0;
    let mut state_total_export = 0;
    let mut has_state = false;
    let mut state_workers = Vec::new();
    let mut state_tiles_total = 0;
    let mut state_tiles_done = 0;
    let mut state_requeues = 0;
    if state_file.is_file() {
        if let Ok(state) = load_queue_state(&state_file) {
            has_state = true;
            state_total_wall = state.total_wall_ms;
            state_total_export = state.total_export_ms;
            state_workers = state.workers.clone();
            state_tiles_total = state.tiles_total;
            state_tiles_done = state.tiles_done;
            state_requeues = state.requeues;
            let by_id: BTreeMap<&str, &QueueJobRecord> =
                state.jobs.iter().map(|j| (j.id.as_str(), j)).collect();
            for (i, job) in queue.jobs.iter().enumerate() {
                let id = job.effective_id(i);
                match by_id.get(id.as_str()) {
                    Some(rec) if rec.document == job.document && rec.size == job.size => {
                        records.push((*rec).clone())
                    }
                    _ => records.push(QueueJobRecord::pending(job, &id)),
                }
            }
        }
    }
    if !has_state {
        for (i, job) in queue.jobs.iter().enumerate() {
            let id = job.effective_id(i);
            records.push(QueueJobRecord::pending(job, &id));
        }
    }
    let state = summarize(
        queue_file,
        &state_file,
        &records,
        state_total_wall,
        state_total_export,
    );
    Ok(QueueStatus {
        queue_file: queue_file.display().to_string(),
        state_file: state_file.display().to_string(),
        total_jobs: state.total_jobs,
        ok: state.ok,
        failed: state.failed,
        pending: state.pending,
        cancelled: state.cancelled,
        has_state,
        total_wall_ms: state.total_wall_ms,
        total_export_ms: state.total_export_ms,
        total_output_bytes: state.total_output_bytes,
        jobs: state.jobs,
        workers: state_workers,
        tiles_total: state_tiles_total,
        tiles_done: state_tiles_done,
        requeues: state_requeues,
    })
}

/// Extra queue run options (v2.9.0).
#[derive(Clone, Default, Debug)]
pub struct QueueRunOptions {
    /// Folder for one log file per job. `None` uses [`queue_log_dir`].
    pub log_dir: Option<PathBuf>,
}

/// Run a queue file headlessly. Writes the state file after every job so a stop or
/// crash leaves a resumable state. With `resume = true`, jobs recorded as `ok` keep
/// their recorded outputs when every recorded output file still exists with the
/// recorded size. One log file per job is written under [`queue_log_dir`].
#[allow(clippy::too_many_arguments)]
pub fn run_queue_file(
    queue_file: &Path,
    state_override: Option<&Path>,
    resume: bool,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
) -> Result<QueueRunSummary> {
    run_queue_file_with_options(
        queue_file,
        state_override,
        resume,
        cancel,
        progress,
        &QueueRunOptions::default(),
    )
}

/// Run a queue file with explicit options (v2.9.0).
pub fn run_queue_file_with_options(
    queue_file: &Path,
    state_override: Option<&Path>,
    resume: bool,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
    options: &QueueRunOptions,
) -> Result<QueueRunSummary> {
    let started = Instant::now();
    let queue = load_queue_file(queue_file)?;
    let base = base_dir(queue_file);
    let state_file = state_override
        .map(Path::to_path_buf)
        .unwrap_or_else(|| default_state_path(queue_file));
    let previous: BTreeMap<String, QueueJobRecord> = if resume && state_file.is_file() {
        load_queue_state(&state_file)
            .map(|s| s.jobs.into_iter().map(|j| (j.id.clone(), j)).collect())
            .unwrap_or_default()
    } else {
        BTreeMap::new()
    };
    let mut records: Vec<QueueJobRecord> = queue
        .jobs
        .iter()
        .enumerate()
        .map(|(i, job)| QueueJobRecord::pending(job, &job.effective_id(i)))
        .collect();
    let log_dir = options
        .log_dir
        .clone()
        .unwrap_or_else(|| queue_log_dir(queue_file));
    let total = records.len();
    let mut total_export_ms = 0u64;
    let mut stopped = false;
    for index in 0..total {
        let job = &queue.jobs[index];
        let id = job.effective_id(index);
        let stopped_now = stopped || cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed));
        if stopped_now {
            stopped = true;
            records[index].status = "cancelled".to_string();
            records[index].error = Some("queue stopped before this job started".to_string());
            continue;
        }
        // Resume: reuse an ok job when its definition matches and its files are intact.
        if let Some(prev) = previous.get(&id) {
            let same_job = prev.status == "ok"
                && prev.document == job.document
                && prev.out == job.out
                && prev.target == job.effective_target()
                && prev.format == job.format
                && prev.size == job.size;
            let files_intact = same_job
                && prev.files.iter().all(|f| {
                    let path = resolve_path(&base, &job.out).join(&f.name);
                    fs::metadata(&path)
                        .map(|m| m.len() == f.size)
                        .unwrap_or(false)
                });
            if files_intact {
                let mut rec = prev.clone();
                rec.resumed = true;
                ensure_record_log(&log_dir, &mut rec)?;
                records[index] = rec;
                if let Some(cb) = &progress {
                    cb(QueueProgress::Finished {
                        index,
                        total,
                        id,
                        status: "ok".to_string(),
                    });
                }
                let state = summarize(
                    queue_file,
                    &state_file,
                    &records,
                    started.elapsed().as_millis() as u64,
                    total_export_ms,
                );
                write_state(&state_file, &state)?;
                continue;
            }
        }
        if let Some(cb) = &progress {
            cb(QueueProgress::Started {
                index,
                total,
                id: id.clone(),
            });
        }
        let batch_job = job.to_batch_job(index);
        let result = batch::execute_job(&batch_job, &id, &base, crate::eval::default_eval_threads());
        total_export_ms += result.export_ms;
        let status = result.status.as_str().to_string();
        let mut record = QueueJobRecord {
            id: id.clone(),
            document: job.document.clone(),
            out: job.out.clone(),
            target: job.effective_target(),
            format: batch_job.format.clone(),
            size: job.size,
            status: status.clone(),
            wall_ms: result.wall_ms,
            export_ms: result.export_ms,
            output_bytes: result.output_bytes,
            files: result.files,
            error: result.error,
            resumed: false,
            priority: job.priority,
            peak_rss_kb: result.peak_rss_kb,
            memory: result.memory,
            log: None,
        };
        ensure_record_log(&log_dir, &mut record)?;
        records[index] = record;
        if let Some(cb) = &progress {
            cb(QueueProgress::Finished {
                index,
                total,
                id,
                status,
            });
        }
        let state = summarize(
            queue_file,
            &state_file,
            &records,
            started.elapsed().as_millis() as u64,
            total_export_ms,
        );
        write_state(&state_file, &state)?;
    }
    ensure_logs(&log_dir, &mut records)?;
    let state = summarize(
        queue_file,
        &state_file,
        &records,
        started.elapsed().as_millis() as u64,
        total_export_ms,
    );
    write_state(&state_file, &state)?;
    Ok(state_to_summary(state, &state_file))
}

/// Drain a queue file: finish every job that is not already done with intact
/// outputs, write the state file, and stop. Equivalent to a resumed run of the
/// whole queue. Distributed callers use `queue_dist::drain_queue_distributed_local`
/// so connected workers receive `Shutdown` when the last job finishes.
pub fn drain_queue_file(
    queue_file: &Path,
    state_override: Option<&Path>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
) -> Result<QueueRunSummary> {
    run_queue_file(queue_file, state_override, true, None, progress)
}
