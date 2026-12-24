//! Batch farm job validation, execution and reporting (v0.7.0).
//!
//! A batch job file is plain JSON with a `jobs` array. Every job names one
//! `.glaze` project, an export target and image format, a resolution, a map
//! selection and an output folder. Paths in the job file are resolved relative
//! to the folder that contains the job file.
//!
//! Independent jobs can run in parallel with `workers > 1`. Each job is still
//! evaluated single-threaded; parallelism is across jobs only. Results are
//! always reported in the original job file order, so output hashes are
//! identical for `--jobs 1` and `--jobs N`.

use crate::error::{GlazeError, Result};
use crate::eval::MAP_KEYS;
use crate::export::{export_preset, export_preset_streamed, fnv1a64, ExportPreset};
use crate::graph::{load_project, MAX_RESOLUTION, MIN_RESOLUTION};
use crate::interchange::{export_target, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Report file written next to the job file after a run.
pub const REPORT_FILE_NAME: &str = "batch-report.json";

/// Canonical target names accepted in job files.
pub const ALLOWED_TARGETS: [&str; 5] = ["generic", "unity", "unreal", "gltf", "usd"];

/// Canonical image format names accepted in job files.
pub const ALLOWED_FORMATS: [&str; 6] =
    ["png8", "png16", "exr-half", "exr-float", "tiff8", "tiff16"];

/// A batch job file. Unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchJobFile {
    /// Optional human description of the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Optional worker count hint, 1..=64. Used by callers when they pass 0 workers.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workers: Option<usize>,
    pub jobs: Vec<BatchJob>,
}

/// One job in a batch farm job file. Unknown fields are rejected.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BatchJob {
    /// Optional unique job id. Defaults to `job_1`, `job_2`, ... in file order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Path to the `.glaze` project, relative to the job file folder.
    pub project: String,
    /// Output folder, relative to the job file folder.
    pub out: String,
    /// Export target: generic, unity, unreal, gltf or usd. May be omitted for preset jobs.
    #[serde(default)]
    pub target: String,
    /// Image format: png8, png16, exr-half, exr-float, tiff8 or tiff16. May be omitted for preset jobs.
    #[serde(default)]
    pub format: String,
    /// Square output resolution in pixels, 64..=4096. Use `resolution` instead if preferred.
    #[serde(default)]
    pub size: u32,
    /// Alias for `size` in v1.7 manifests. When both are set they must agree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolution: Option<u32>,
    /// Selected maps. Missing means all seven maps.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub maps: Option<Vec<String>>,
    /// Selected channels (v1.7 alias for `maps`; same valid names).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channels: Option<Vec<String>>,
    /// One-click engine preset: unity, unreal or gltf.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
    /// Write the portable material description (glTF JSON or USD usda).
    #[serde(default)]
    pub material: bool,
    /// v2.4.0 bake job: bake a texture set (basecolor, normal, roughness,
    /// metalness, ao as PNG and tiled EXR) instead of an export target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bake: Option<bool>,
    /// Bake preset: draft (256), game (512), hero (1024) or film (2048).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bake_preset: Option<String>,
    /// Bake file format: png, exr or both.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bake_format: Option<String>,
}

impl BatchJob {
    /// Effective job id: the given id, or `job_<index>` (1-based).
    pub fn effective_id(&self, index: usize) -> String {
        match &self.id {
            Some(id) if !id.trim().is_empty() => id.clone(),
            _ => format!("job_{}", index + 1),
        }
    }

    /// Effective map selection: explicit channels/maps, or all seven maps.
    pub fn effective_maps(&self) -> Vec<String> {
        match self.channels.as_ref().or(self.maps.as_ref()) {
            Some(maps) => maps.clone(),
            None => MAP_KEYS.iter().map(|k| k.to_string()).collect(),
        }
    }

    /// Output resolution: `resolution` when present, otherwise `size`.
    pub fn effective_size(&self) -> u32 {
        self.resolution.unwrap_or(self.size)
    }

    /// True when this job bakes a texture set (v2.4.0 batch fields
    /// `bake`, `bake_preset`, `bake_format`).
    pub fn is_bake(&self) -> bool {
        self.bake == Some(true)
            || self
                .bake_preset
                .as_ref()
                .is_some_and(|p| !p.trim().is_empty())
            || self
                .bake_format
                .as_ref()
                .is_some_and(|p| !p.trim().is_empty())
    }

    /// Resolve the bake request for a bake job, using `bake_preset`,
    /// `bake_format` and the job size (`size` or `resolution`).
    pub fn bake_request(&self) -> Result<crate::bake::BakeRequest> {
        let size = self.effective_size();
        let size_opt = if size == 0 { None } else { Some(size as usize) };
        crate::bake::BakeRequest::resolve(
            self.bake_preset.as_deref(),
            size_opt,
            self.bake_format.as_deref(),
            None,
        )
    }

    /// Effective export target for reports: `bake` for bake jobs, the preset
    /// name for preset jobs, otherwise the target field.
    pub fn effective_target(&self) -> String {
        if self.is_bake() {
            return "bake".to_string();
        }
        match &self.preset {
            Some(preset) if !preset.trim().is_empty() => preset.clone(),
            _ => self.target.clone(),
        }
    }

    /// Effective image format for reports: bake formats for bake jobs, 8-bit
    /// PNG for preset jobs, otherwise the format field.
    pub fn effective_format(&self) -> String {
        if self.is_bake() {
            return match &self.bake_format {
                Some(f) if !f.trim().is_empty() => f.trim().to_ascii_lowercase(),
                _ => "png+exr".to_string(),
            };
        }
        match &self.preset {
            Some(preset) if !preset.trim().is_empty() => "png8".to_string(),
            _ => self.format.clone(),
        }
    }

    /// True when this job writes an engine preset.
    pub fn is_preset(&self) -> bool {
        self.preset.as_ref().is_some_and(|p| !p.trim().is_empty())
    }
}

/// One validation problem in a batch job file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchIssue {
    /// Job id, or `job_<index>` for a job without an id.
    pub job: String,
    /// Field name, for example `project`, `target` or `size`.
    pub field: String,
    /// Clear human-readable problem description.
    pub message: String,
}

/// Result of validating a job file without rendering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchValidation {
    pub valid: bool,
    pub job_count: usize,
    pub issues: Vec<BatchIssue>,
}

/// Per-job status in a batch report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BatchJobStatus {
    Ok,
    Failed,
    Cancelled,
}

impl BatchJobStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

/// One exported file recorded in a batch report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchFile {
    pub name: String,
    pub size: u64,
    /// FNV-1a 64-bit hash of the file bytes as 16 lowercase hex digits.
    pub fnv1a64: String,
}

/// Result of one batch job.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchJobResult {
    pub id: String,
    /// Project path as written in the job file.
    pub project: String,
    /// Output folder as written in the job file.
    pub out: String,
    pub target: String,
    pub format: String,
    pub size: u32,
    pub status: BatchJobStatus,
    /// Wall time for this job in milliseconds, including load, evaluation and hash read-back.
    pub wall_ms: u64,
    /// Time spent inside the export call only, in milliseconds.
    pub export_ms: u64,
    /// Sum of the sizes of the exported files recorded in `files`.
    pub output_bytes: u64,
    /// Exported files in sorted name order, each with size and FNV-1a 64-bit hash.
    pub files: Vec<BatchFile>,
    /// Error text when the job failed or was cancelled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// True when the result was reused from a previous report by --resume.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub resumed: bool,
    /// Measured process high-water RSS for this job in KiB (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peak_rss_kb: Option<u64>,
    /// Memory report for this job, including streamed spill statistics (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub memory: Option<crate::eval::MemoryReport>,
    /// Log file written for this job when logging is enabled (v2.9.0).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub log: Option<String>,
}

/// Progress event reported while a batch runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BatchProgress {
    Started {
        index: usize,
        total: usize,
        id: String,
    },
    Finished {
        index: usize,
        total: usize,
        id: String,
        status: BatchJobStatus,
    },
}

/// Extra batch run options used by the CLI and other front ends.
#[derive(Clone, Default)]
pub struct BatchRunOptions {
    /// Reuse jobs that were `ok` in an existing `batch-report.json` when their
    /// output files still exist with the recorded sizes.
    pub resume: bool,
    /// Optional folder for one log file per job (`<id>.log`).
    pub log_dir: Option<PathBuf>,
    /// Optional progress callback (start and finish of each job).
    pub progress: Option<Arc<dyn Fn(BatchProgress) + Send + Sync>>,
    /// Optional report destination. `None` writes `batch-report.json` next to
    /// the job file. The report is written to a temporary file and renamed into
    /// place so a farm watcher never reads a partial JSON document.
    pub report_path: Option<PathBuf>,
}

/// Summary report written to `batch-report.json` next to the job file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BatchReport {
    pub version: u32,
    /// Job file path as given to the runner.
    pub job_file: String,
    /// Worker count requested (at least 1).
    pub workers: usize,
    pub total_jobs: usize,
    pub ok: usize,
    pub failed: usize,
    pub cancelled: usize,
    /// Overall wall time for the whole run in milliseconds.
    pub total_wall_ms: u64,
    /// Sum of per-job export times in milliseconds.
    pub total_export_ms: u64,
    /// Sum of per-job output bytes.
    pub total_output_bytes: u64,
    /// Job results in original job file order.
    pub jobs: Vec<BatchJobResult>,
}

/// Standard log folder next to a job file (`batch-logs/`).
pub fn default_log_dir(job_file: &Path) -> PathBuf {
    match job_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("batch-logs"),
        _ => PathBuf::from("batch-logs"),
    }
}

/// Write one job log file into `log_dir` (`<safe id>.log`) and return its path.
/// Used by batch and queue runs so both write the same content class (v2.9.0).
pub fn write_job_log(log_dir: &Path, id: &str, text: &str) -> Result<PathBuf> {
    std::fs::create_dir_all(log_dir).map_err(|e| {
        GlazeError::io(format!(
            "cannot create log folder '{}': {e}",
            log_dir.display()
        ))
    })?;
    let mut safe: String = id
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '.' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() {
        safe.push_str("job");
    }
    let log_path = log_dir.join(format!("{safe}.log"));
    std::fs::write(&log_path, text).map_err(|e| {
        GlazeError::io(format!(
            "cannot write job log '{}': {e}",
            log_path.display()
        ))
    })?;
    Ok(log_path)
}

/// Standard report path next to a job file.
pub fn batch_report_path(job_file: &Path) -> PathBuf {
    match job_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(REPORT_FILE_NAME),
        _ => PathBuf::from(REPORT_FILE_NAME),
    }
}

fn base_dir(job_file: &Path) -> PathBuf {
    match job_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

fn resolve_path(base: &Path, value: &str) -> PathBuf {
    let path = Path::new(value);
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        base.join(path)
    }
}

fn strip_toml_comment(line: &str) -> &str {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, ch) in line.char_indices() {
        if let Some(q) = quote {
            if q == '"' && ch == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if ch == q && !escaped {
                quote = None;
            }
            escaped = false;
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '#' {
            return &line[..i];
        }
    }
    line
}

fn toml_bracket_depth(text: &str) -> i32 {
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if let Some(q) = quote {
            if q == '"' && ch == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if ch == q && !escaped {
                quote = None;
            }
            escaped = false;
        } else if ch == '"' || ch == '\'' {
            quote = Some(ch);
        } else if ch == '[' {
            depth += 1;
        } else if ch == ']' {
            depth -= 1;
        }
    }
    depth
}

fn toml_split_top_level(text: &str, sep: char) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for ch in text.chars() {
        if let Some(q) = quote {
            current.push(ch);
            if q == '"' && ch == '\\' && !escaped {
                escaped = true;
                continue;
            }
            if ch == q && !escaped {
                quote = None;
            }
            escaped = false;
            continue;
        }
        match ch {
            '"' | '\'' => {
                quote = Some(ch);
                current.push(ch);
            }
            '[' | '{' => {
                depth += 1;
                current.push(ch);
            }
            ']' | '}' => {
                depth -= 1;
                current.push(ch);
            }
            c if c == sep && depth == 0 => {
                parts.push(current.trim().to_string());
                current.clear();
            }
            _ => current.push(ch),
        }
    }
    if !current.trim().is_empty() {
        parts.push(current.trim().to_string());
    }
    parts
}

fn toml_parse_string(text: &str, line: usize) -> Result<String> {
    let t = text.trim();
    if t.len() >= 2 && t.starts_with('\'') && t.ends_with('\'') {
        return Ok(t[1..t.len() - 1].to_string());
    }
    if t.len() < 2 || !t.starts_with('"') || !t.ends_with('"') {
        return Err(GlazeError::parse(format!(
            "TOML line {line}: expected a quoted string, got `{t}`"
        )));
    }
    let inner = &t[1..t.len() - 1];
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                return Err(GlazeError::parse(format!(
                    "TOML line {line}: unsupported escape `\\{other}` in string"
                )))
            }
            None => {
                return Err(GlazeError::parse(format!(
                    "TOML line {line}: unterminated escape in string"
                )))
            }
        }
    }
    Ok(out)
}

fn toml_parse_value(text: &str, line: usize) -> Result<Json> {
    let t = text.trim();
    if t.is_empty() {
        return Err(GlazeError::parse(format!(
            "TOML line {line}: missing value"
        )));
    }
    if t.starts_with('"') || t.starts_with('\'') {
        return Ok(Json::String(toml_parse_string(t, line)?));
    }
    if t == "true" {
        return Ok(Json::Bool(true));
    }
    if t == "false" {
        return Ok(Json::Bool(false));
    }
    if t.starts_with('[') {
        if !t.ends_with(']') {
            return Err(GlazeError::parse(format!(
                "TOML line {line}: array is missing its closing `]`"
            )));
        }
        let inner = &t[1..t.len() - 1];
        let mut arr = Vec::new();
        if !inner.trim().is_empty() {
            for part in toml_split_top_level(inner, ',') {
                if part.trim().is_empty() {
                    continue;
                }
                arr.push(toml_parse_value(&part, line)?);
            }
        }
        return Ok(Json::Array(arr));
    }
    if let Ok(i) = t.parse::<i64>() {
        return Ok(Json::Number(i.into()));
    }
    if let Ok(f) = t.parse::<f64>() {
        if f.is_finite() {
            return Ok(Json::Number(serde_json::Number::from_f64(f).unwrap()));
        }
    }
    Err(GlazeError::parse(format!(
        "TOML line {line}: cannot parse value `{t}` (use a string, integer, boolean or array)"
    )))
}

fn toml_parse_to_json(text: &str) -> Result<Json> {
    let raw_lines: Vec<&str> = text.lines().collect();
    let mut root = serde_json::Map::new();
    let mut jobs: Vec<Json> = Vec::new();
    let mut current: Option<serde_json::Map<String, Json>> = None;
    let mut i = 0usize;
    while i < raw_lines.len() {
        let line_no = i + 1;
        let stripped = strip_toml_comment(raw_lines[i]);
        let line = stripped.trim();
        i += 1;
        if line.is_empty() {
            continue;
        }
        if line.starts_with("[[") {
            if !line.ends_with("]]") {
                return Err(GlazeError::parse(format!(
                    "TOML line {line_no}: malformed array-of-tables header `{line}`"
                )));
            }
            let name = line[2..line.len() - 2].trim();
            if name != "jobs" {
                return Err(GlazeError::parse(format!(
                    "TOML line {line_no}: unknown array-of-tables `{name}`; only `[[jobs]]` is supported"
                )));
            }
            if let Some(table) = current.take() {
                jobs.push(Json::Object(table));
            }
            current = Some(serde_json::Map::new());
            continue;
        }
        if line.starts_with('[') {
            return Err(GlazeError::parse(format!(
                "TOML line {line_no}: table headers other than `[[jobs]]` are not supported"
            )));
        }
        let Some(eq) = line.find('=') else {
            return Err(GlazeError::parse(format!(
                "TOML line {line_no}: expected `key = value`, got `{line}`"
            )));
        };
        let key = line[..eq].trim();
        if key.is_empty()
            || !key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return Err(GlazeError::parse(format!(
                "TOML line {line_no}: invalid key `{key}`"
            )));
        }
        let mut value_text = line[eq + 1..].trim().to_string();
        // Multi-line arrays: keep reading until brackets balance.
        while value_text.starts_with('[') && toml_bracket_depth(&value_text) > 0 {
            if i >= raw_lines.len() {
                return Err(GlazeError::parse(format!(
                    "TOML line {line_no}: unterminated array"
                )));
            }
            let next = strip_toml_comment(raw_lines[i]).trim();
            i += 1;
            if !next.is_empty() {
                value_text.push(' ');
                value_text.push_str(next);
            }
        }
        let value = toml_parse_value(&value_text, line_no)?;
        let table = current.as_mut().unwrap_or(&mut root);
        if table.contains_key(key) {
            return Err(GlazeError::parse(format!(
                "TOML line {line_no}: duplicate key `{key}`"
            )));
        }
        table.insert(key.to_string(), value);
    }
    if let Some(table) = current.take() {
        jobs.push(Json::Object(table));
    }
    root.insert("jobs".to_string(), Json::Array(jobs));
    Ok(Json::Object(root))
}

/// Parse a batch manifest from text. `extension_hint` is `Some("toml")` or
/// `Some("json")` when the caller knows the file type; otherwise JSON is tried
/// first and TOML second. Unknown fields are rejected in both formats.
pub fn parse_batch_str(text: &str, extension_hint: Option<&str>) -> Result<BatchJobFile> {
    let hint = extension_hint
        .unwrap_or("")
        .trim_start_matches('.')
        .to_ascii_lowercase();
    let parse_json = || -> std::result::Result<BatchJobFile, serde_json::Error> {
        serde_json::from_str::<BatchJobFile>(text)
    };
    let parse_toml = || -> Result<BatchJobFile> {
        let value = toml_parse_to_json(text)?;
        serde_json::from_value::<BatchJobFile>(value).map_err(|e| {
            GlazeError::parse(format!("TOML manifest does not match the job schema: {e}"))
        })
    };
    match hint.as_str() {
        "toml" => parse_toml(),
        "json" => parse_json()
            .map_err(|e| GlazeError::parse(format!("invalid JSON or job schema mismatch: {e}"))),
        _ => match parse_json() {
            Ok(model) => Ok(model),
            Err(json_err) => match parse_toml() {
                Ok(model) => Ok(model),
                Err(toml_err) => Err(GlazeError::parse(format!(
                    "not valid JSON ({json_err}) and not valid TOML ({})",
                    toml_err.one_line()
                ))),
            },
        },
    }
}

fn expand_directory_jobs(model: &mut BatchJobFile, base: &Path) -> Result<()> {
    let mut expanded = Vec::new();
    for job in &model.jobs {
        let path = resolve_path(base, &job.project);
        if path.is_dir() {
            let mut files: Vec<PathBuf> = std::fs::read_dir(&path)
                .map_err(|e| {
                    GlazeError::io(format!(
                        "cannot read project folder '{}': {e}",
                        path.display()
                    ))
                })?
                .filter_map(|entry| entry.ok().map(|e| e.path()))
                .filter(|p| {
                    p.is_file()
                        && p.extension()
                            .and_then(|s| s.to_str())
                            .is_some_and(|s| s.eq_ignore_ascii_case("glaze"))
                })
                .collect();
            files.sort();
            if files.is_empty() {
                expanded.push(job.clone());
                continue;
            }
            for file in files {
                let stem = file
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("material")
                    .to_string();
                let mut child = job.clone();
                child.id = Some(match job.id.as_deref().map(str::trim) {
                    Some(prefix) if !prefix.is_empty() => format!("{prefix}__{stem}"),
                    _ => stem.clone(),
                });
                // Keep manifest paths portable: expanded entries always use `/`.
                child.project = Path::new(&job.project)
                    .join(file.file_name().unwrap_or_default())
                    .to_string_lossy()
                    .replace('\\', "/");
                child.out = Path::new(&job.out)
                    .join(&stem)
                    .to_string_lossy()
                    .replace('\\', "/");
                expanded.push(child);
            }
        } else {
            expanded.push(job.clone());
        }
    }
    model.jobs = expanded;
    Ok(())
}

/// Load, parse and folder-expand a batch manifest (JSON or TOML). Directory
/// `project` entries expand into one job per direct `.glaze` file, sorted by
/// file name, with id `<prefix>__<stem>` (or `<stem>` when no id was given) and
/// out `<out>/<stem>`.
pub fn load_batch_file(job_file: &Path) -> Result<BatchJobFile> {
    let text = std::fs::read_to_string(job_file)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", job_file.display())))?;
    let ext = job_file
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_string());
    let mut model = parse_batch_str(&text, ext.as_deref())
        .map_err(|e| e.with_subject(job_file.display().to_string()))?;
    expand_directory_jobs(&mut model, &base_dir(job_file))
        .map_err(|e| e.with_subject(job_file.display().to_string()))?;
    Ok(model)
}

fn validate_model(model: &BatchJobFile, base: &Path) -> BatchValidation {
    let mut issues = Vec::new();
    if model.jobs.is_empty() {
        issues.push(BatchIssue {
            job: "*".to_string(),
            field: "jobs".to_string(),
            message: "job file has no jobs".to_string(),
        });
    }
    if let Some(workers) = model.workers {
        if !(1..=64).contains(&workers) {
            issues.push(BatchIssue {
                job: "*".to_string(),
                field: "workers".to_string(),
                message: format!("workers {workers} is outside the allowed range 1..=64"),
            });
        }
    }
    let mut seen_ids: BTreeMap<String, usize> = BTreeMap::new();
    for (index, job) in model.jobs.iter().enumerate() {
        let job_label = if let Some(id) = &job.id {
            if id.trim().is_empty() {
                format!("job_{}", index + 1)
            } else {
                id.clone()
            }
        } else {
            format!("job_{}", index + 1)
        };
        let mut issue = |field: &str, message: String| {
            issues.push(BatchIssue {
                job: job_label.clone(),
                field: field.to_string(),
                message,
            });
        };

        // id
        if let Some(id) = &job.id {
            if id.trim().is_empty() {
                issue("id", "id must not be empty".to_string());
            } else if id.chars().count() > 96 {
                issue("id", "id must be 96 characters or fewer".to_string());
            }
        }
        if seen_ids.insert(job_label.clone(), index).is_some() {
            issue(
                "id",
                format!("duplicate job id '{job_label}'; every job needs a unique id"),
            );
        }

        // project
        if job.project.trim().is_empty() {
            issue("project", "project path must not be empty".to_string());
        } else {
            let path = resolve_path(base, &job.project);
            if !path.exists() {
                issue(
                    "project",
                    format!(
                        "project file '{}' does not exist (resolved to '{}')",
                        job.project,
                        path.display()
                    ),
                );
            } else if path.is_dir() {
                issue(
                    "project",
                    format!(
                        "project folder '{}' contains no .glaze files (resolved to '{}')",
                        job.project,
                        path.display()
                    ),
                );
            } else if !path.is_file() {
                issue(
                    "project",
                    format!(
                        "project path '{}' is not a file (resolved to '{}')",
                        job.project,
                        path.display()
                    ),
                );
            } else {
                match load_project(&path) {
                    Ok(project) => {
                        if let Err(e) = project.validate_strict() {
                            issue(
                                "project",
                                format!("project '{}' is invalid: {}", job.project, e.one_line()),
                            );
                        }
                    }
                    Err(e) => {
                        issue(
                            "project",
                            format!("cannot load project '{}': {}", job.project, e.one_line()),
                        );
                    }
                }
            }
        }

        // out
        if job.out.trim().is_empty() {
            issue("out", "output folder must not be empty".to_string());
        } else {
            let path = resolve_path(base, &job.out);
            if path.exists() && !path.is_dir() {
                issue(
                    "out",
                    format!(
                        "output path '{}' exists and is not a directory (resolved to '{}')",
                        job.out,
                        path.display()
                    ),
                );
            }
        }

        // preset / target / format
        let is_bake = job.is_bake();
        if is_bake {
            if job.is_preset() {
                issue(
                    "preset",
                    "engine preset jobs cannot also bake; use bake_preset for bake jobs".to_string(),
                );
            }
            if let Err(e) = job.bake_request() {
                let field = if job.bake_preset.as_ref().is_some_and(|p| !p.trim().is_empty()) {
                    "bake_preset"
                } else if job.bake_format.as_ref().is_some_and(|p| !p.trim().is_empty()) {
                    "bake_format"
                } else {
                    "size"
                };
                issue(field, e.one_line());
            }
        } else {
        let preset = job
            .preset
            .as_deref()
            .map(str::trim)
            .filter(|p| !p.is_empty());
        if let Some(preset) = preset {
            if let Err(e) = ExportPreset::parse(preset) {
                issue("preset", e.one_line());
            }
        } else {
            if job.target.trim().is_empty() {
                issue("target", "target must not be empty".to_string());
            } else if !ALLOWED_TARGETS.contains(&job.target.as_str()) {
                issue(
                    "target",
                    format!(
                        "unknown export target '{}'; use generic, unity, unreal, gltf or usd",
                        job.target
                    ),
                );
            }
            if job.format.trim().is_empty() {
                issue("format", "format must not be empty".to_string());
            } else if !ALLOWED_FORMATS.contains(&job.format.as_str()) {
                issue(
                    "format",
                    format!(
                        "unknown image format '{}'; use png8, png16, exr-half, exr-float, tiff8 or tiff16",
                        job.format
                    ),
                );
            }
        }
        }

        // size / resolution alias
        if job.size != 0 {
            if let Some(res) = job.resolution {
                if res != job.size {
                    issue(
                        "size",
                        format!(
                            "size {} and resolution {} are both set and differ; set only one",
                            job.size, res
                        ),
                    );
                }
            }
        }
        let size = job.effective_size();
        if is_bake {
            if size != 0 && !crate::bake::BAKE_SIZES.contains(&(size as usize)) {
                issue(
                    "size",
                    format!(
                        "bake size {size} is not supported: use 256, 512, 1024 or 2048 (or set bake_preset)"
                    ),
                );
            }
        } else if !(MIN_RESOLUTION..=MAX_RESOLUTION).contains(&size) {
            issue(
                "size",
                format!(
                    "size {} is outside the allowed range {}..={}",
                    size, MIN_RESOLUTION, MAX_RESOLUTION
                ),
            );
        }

        // maps / channels
        if job.maps.is_some() && job.channels.is_some() {
            issue(
                "channels",
                "set either maps or channels, not both".to_string(),
            );
        }
        let maps_field = if job.channels.is_some() {
            "channels"
        } else {
            "maps"
        };
        if is_bake {
            // Bake jobs always write the five standard bake maps.
        } else if job.preset.as_deref().is_some_and(|p| !p.trim().is_empty()) {
            for source in [job.maps.as_ref(), job.channels.as_ref()]
                .into_iter()
                .flatten()
            {
                for map in source {
                    if !matches!(map.as_str(), "basecolor" | "normal" | "orm") {
                        issue("channels", format!("preset jobs write basecolor, normal and orm only; '{map}' is not valid here"));
                    }
                }
                if source.is_empty() {
                    issue(
                        maps_field,
                        format!("{maps_field} must contain at least one map name"),
                    );
                }
            }
        } else {
            let maps = job.effective_maps();
            if maps.is_empty() {
                issue(
                    maps_field,
                    "maps must contain at least one map name".to_string(),
                );
            }
            let mut seen_maps = BTreeSet::new();
            for map in &maps {
                if !MAP_KEYS.contains(&map.as_str()) {
                    issue(
                        maps_field,
                        format!(
                            "unknown map '{}'; choose basecolor, height, normal, roughness, metallic, ao or orm",
                            map
                        ),
                    );
                } else if !seen_maps.insert(map.clone()) {
                    issue(maps_field, format!("duplicate map '{map}'"));
                }
            }
        }
    }
    BatchValidation {
        valid: issues.is_empty(),
        job_count: model.jobs.len(),
        issues,
    }
}

fn parse_and_validate(job_file: &Path) -> Result<(BatchJobFile, BatchValidation)> {
    let model = load_batch_file(job_file)?;
    let validation = validate_model(&model, &base_dir(job_file));
    Ok((model, validation))
}

/// Validate a batch job file without rendering anything. Paths, targets,
/// formats, map names, sizes, ids and project validity are checked. Nothing is
/// created on disk.
pub fn validate_batch_file(job_file: &Path) -> Result<BatchValidation> {
    let (_model, validation) = parse_and_validate(job_file)?;
    Ok(validation)
}

fn invalid_batch_error(job_file: &Path, validation: &BatchValidation) -> GlazeError {
    let details = validation
        .issues
        .iter()
        .map(|issue| format!("  job {}: {}: {}", issue.job, issue.field, issue.message))
        .collect::<Vec<_>>()
        .join("\n");
    GlazeError::validation(format!(
        "batch job file has {} validation problem(s):\n{}",
        validation.issues.len(),
        details
    ))
    .with_subject(job_file.display().to_string())
}

fn failed_result(
    job: &BatchJob,
    id: String,
    wall_ms: u64,
    export_ms: u64,
    error: String,
) -> BatchJobResult {
    BatchJobResult {
        id,
        project: job.project.clone(),
        out: job.out.clone(),
        target: job.effective_target(),
        format: job.effective_format(),
        size: job.effective_size(),
        status: BatchJobStatus::Failed,
        wall_ms,
        export_ms,
        output_bytes: 0,
        files: Vec::new(),
        error: Some(error),
        resumed: false,
        peak_rss_kb: None,
        memory: None,
        log: None,
    }
}

fn collect_result_files(
    job: &BatchJob,
    id: &str,
    started: Instant,
    export_started: Instant,
    export_ms: u64,
    out_dir: &Path,
    names: BTreeSet<String>,
) -> BatchJobResult {
    let mut files = Vec::new();
    let mut output_bytes = 0u64;
    for name in names {
        let path = out_dir.join(&name);
        match std::fs::read(&path) {
            Ok(bytes) => {
                output_bytes += bytes.len() as u64;
                files.push(BatchFile {
                    name,
                    size: bytes.len() as u64,
                    fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
                });
            }
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    export_ms,
                    format!(
                        "{}: cannot read exported file '{}': {e}",
                        GlazeError::io("").code(),
                        path.display()
                    ),
                );
            }
        }
    }
    let _ = export_started;
    BatchJobResult {
        id: id.to_string(),
        project: job.project.clone(),
        out: job.out.clone(),
        target: job.effective_target(),
        format: job.effective_format(),
        size: job.effective_size(),
        status: BatchJobStatus::Ok,
        wall_ms: started.elapsed().as_millis() as u64,
        export_ms,
        output_bytes,
        files,
        error: None,
        resumed: false,
        peak_rss_kb: None,
        memory: None,
        log: None,
    }
}

pub(crate) fn execute_job(
    job: &BatchJob,
    id: &str,
    base: &Path,
    eval_threads: usize,
) -> BatchJobResult {
    let started = Instant::now();
    let size = job.effective_size();
    let project_path = resolve_path(base, &job.project);
    let project = match load_project(&project_path) {
        Ok(project) => project,
        Err(e) => {
            return failed_result(
                job,
                id.to_string(),
                started.elapsed().as_millis() as u64,
                0,
                e.one_line(),
            );
        }
    };
    let out_dir = resolve_path(base, &job.out);
    if job.is_bake() {
        let request = match job.bake_request() {
            Ok(request) => request,
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    0,
                    e.one_line(),
                );
            }
        };
        let export_started = Instant::now();
        let report = match crate::bake::bake_project(&project, &out_dir, &request) {
            Ok(report) => report,
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    export_started.elapsed().as_millis() as u64,
                    e.one_line(),
                );
            }
        };
        let export_ms = export_started.elapsed().as_millis() as u64;
        let mut names: BTreeSet<String> = report.files.iter().map(|f| f.file.clone()).collect();
        names.insert("bake.json".to_string());
        return collect_result_files(job, id, started, export_started, export_ms, &out_dir, names);
    }
    // v2.9.0: route CPU jobs at 2048 px and above through the streamed map path.
    let streamed = crate::eval::streaming_for_resolution(size as usize);
    let (evaluation_memory, export_result) = if streamed {
        let ev = match crate::eval::evaluate_streamed_maps_with_threads(
            &project,
            Some(size as usize),
            eval_threads,
        ) {
            Ok(ev) => ev,
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    0,
                    e.one_line(),
                );
            }
        };
        let memory = ev.memory.clone();
        let result: Result<()> = (|| {
            if let Some(preset_text) = job
                .preset
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                let preset = ExportPreset::parse(preset_text)?;
                export_preset_streamed(&ev.maps, &project.name, preset, &out_dir)?;
                return Ok(());
            }
            let mut maps = job.effective_maps();
            if project
                .channel_pack
                .as_ref()
                .map(|p| p.enabled)
                .unwrap_or(false)
                && !maps.iter().any(|m| m == "packed")
            {
                maps.push("packed".to_string());
            }
            let selected: Vec<&str> = maps.iter().map(|s| s.as_str()).collect();
            let target = ExportTarget::parse(&job.target)?;
            let format = ImageFormat::parse(&job.format)?;
            let request = ExportRequest {
                target,
                format,
                color_space: ColorSpaceMode::Auto,
                normal_convention: crate::export::NormalConvention::OpenGl,
                selected: &selected,
                material: job.material,
                glb: false,
            };
            if crate::interchange::can_stream_target(&request) {
                let _ = crate::interchange::export_target_streamed(
                    &ev.maps,
                    &project.name,
                    project.seed,
                    &out_dir,
                    &request,
                )?;
            } else {
                // Targets/formats without a row-streamed writer use the same
                // in-memory target exporter after streamed evaluation.
                let material = ev.maps.materialize()?;
                export_target(&material, &project.name, project.seed, &out_dir, &request)?;
            }
            Ok(())
        })();
        match result {
            Ok(()) => (Some(memory), Ok(())),
            Err(e) => (Some(memory), Err(e)),
        }
    } else {
        let ev = match crate::eval::evaluate_auto_with_threads(
            &project,
            Some(size as usize),
            eval_threads,
        ) {
            Ok(ev) => ev,
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    0,
                    e.one_line(),
                );
            }
        };
        let memory = ev.memory.clone();
        let result: Result<()> = (|| {
            if let Some(preset_text) = job
                .preset
                .as_deref()
                .map(str::trim)
                .filter(|p| !p.is_empty())
            {
                let preset = ExportPreset::parse(preset_text)?;
                export_preset(&ev.material, &project.name, preset, &out_dir)?;
                return Ok(());
            }
            let mut maps = job.effective_maps();
            if project
                .channel_pack
                .as_ref()
                .map(|p| p.enabled)
                .unwrap_or(false)
                && !maps.iter().any(|m| m == "packed")
            {
                maps.push("packed".to_string());
            }
            let selected: Vec<&str> = maps.iter().map(|s| s.as_str()).collect();
            let target = ExportTarget::parse(&job.target)?;
            let format = ImageFormat::parse(&job.format)?;
            let request = ExportRequest {
                target,
                format,
                color_space: ColorSpaceMode::Auto,
                normal_convention: crate::export::NormalConvention::OpenGl,
                selected: &selected,
                material: job.material,
                glb: false,
            };
            export_target(
                &ev.material,
                &project.name,
                project.seed,
                &out_dir,
                &request,
            )?;
            Ok(())
        })();
        match result {
            Ok(()) => (Some(memory), Ok(())),
            Err(e) => (Some(memory), Err(e)),
        }
    };
    if let Err(e) = export_result {
        let mut failed = failed_result(
            job,
            id.to_string(),
            started.elapsed().as_millis() as u64,
            0,
            e.one_line(),
        );
        failed.memory = evaluation_memory;
        failed.peak_rss_kb = failed.memory.as_ref().and_then(|m| m.peak_rss_kb);
        return failed;
    }
    let mut names: BTreeSet<String> = BTreeSet::new();
    if job.is_preset() {
        let preset = match ExportPreset::parse(job.preset.as_deref().unwrap_or("")) {
            Ok(p) => p,
            Err(e) => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    0,
                    e.one_line(),
                )
            }
        };
        for f in crate::export::preset_file_names(&project.name, preset) {
            names.insert(f);
        }
    } else {
        let manifest_path = out_dir.join("manifest.json");
        match std::fs::read_to_string(&manifest_path)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        {
            Some(v) => {
                if let Some(files) = v.get("files").and_then(|f| f.as_array()) {
                    for f in files {
                        if let Some(name) = f.get("file").and_then(|n| n.as_str()) {
                            names.insert(name.to_string());
                        }
                    }
                }
                names.insert("manifest.json".to_string());
                if let Some(mf) = v.get("material_file").and_then(|n| n.as_str()) {
                    if !mf.is_empty() {
                        names.insert(mf.to_string());
                    }
                }
            }
            None => {
                return failed_result(
                    job,
                    id.to_string(),
                    started.elapsed().as_millis() as u64,
                    0,
                    format!("cannot read export manifest '{}'", manifest_path.display()),
                )
            }
        }
    }
    let mut result = collect_result_files(job, id, started, Instant::now(), 0, &out_dir, names);
    result.memory = evaluation_memory;
    result.peak_rss_kb = result.memory.as_ref().and_then(|m| m.peak_rss_kb);
    result
}

/// Run every job in a batch job file and write `batch-report.json` next to it.
///
/// `workers` bounds how many independent jobs run at the same time (minimum 1).
/// Each job evaluates single-threaded. Results stay in job file order.
///
/// If `cancel` becomes true, no new job starts; jobs already running finish.
/// Remaining jobs are marked `cancelled`. The partial report is still written.
///
/// A validation failure returns an error before any rendering and writes no
/// report. A runtime failure in one job is recorded in the report; other jobs
/// still run.
pub fn run_batch_file(
    job_file: &Path,
    workers: usize,
    cancel: Option<Arc<AtomicBool>>,
) -> Result<BatchReport> {
    run_batch_file_with_options(job_file, workers, cancel, &BatchRunOptions::default())
}

/// Run a batch with extra options: resumable jobs, per-job log files and a
/// progress callback. The report format is unchanged except that reused jobs
/// carry `"resumed": true`.
pub fn run_batch_file_with_options(
    job_file: &Path,
    workers: usize,
    cancel: Option<Arc<AtomicBool>>,
    options: &BatchRunOptions,
) -> Result<BatchReport> {
    let overall_started = Instant::now();
    let (model, validation) = parse_and_validate(job_file)?;
    if !validation.valid {
        return Err(invalid_batch_error(job_file, &validation));
    }
    // `workers == 0` asks the runner to use the manifest's `workers` hint.
    let workers = if workers == 0 {
        model.workers.unwrap_or(1)
    } else {
        workers
    }
    .clamp(1, 64);
    let base = base_dir(job_file);
    let job_count = model.jobs.len();
    let next = AtomicUsize::new(0);
    let slots: Mutex<Vec<Option<BatchJobResult>>> =
        Mutex::new((0..job_count).map(|_| None).collect());
    let cancel_flag = cancel.as_deref();

    let is_cancelled = || {
        cancel_flag
            .map(|f| f.load(Ordering::SeqCst))
            .unwrap_or(false)
    };

    // Resume: reuse ok jobs from the existing report when the job id matches and
    // every recorded output file is still present with the same size.
    let mut resumed_count = 0usize;
    if options.resume {
        let previous_path = options
            .report_path
            .clone()
            .unwrap_or_else(|| batch_report_path(job_file));
        let previous = std::fs::read_to_string(&previous_path)
            .ok()
            .and_then(|text| serde_json::from_str::<BatchReport>(&text).ok());
        if let Some(previous) = previous {
            for (index, job) in model.jobs.iter().enumerate() {
                let id = job.effective_id(index);
                let Some(prev) = previous
                    .jobs
                    .iter()
                    .find(|r| r.id == id && r.status == BatchJobStatus::Ok)
                else {
                    continue;
                };
                if prev.project != job.project
                    || prev.out != job.out
                    || prev.target != job.effective_target()
                    || prev.format != job.effective_format()
                    || prev.size != job.effective_size()
                {
                    continue;
                }
                let out_dir = resolve_path(&base, &job.out);
                let files_ok = prev.files.iter().all(|f| {
                    std::fs::metadata(out_dir.join(&f.name))
                        .map(|m| m.is_file() && m.len() == f.size)
                        .unwrap_or(false)
                });
                if files_ok {
                    let mut reused = prev.clone();
                    reused.resumed = true;
                    if let Ok(mut guard) = slots.lock() {
                        guard[index] = Some(reused);
                    }
                    resumed_count += 1;
                }
            }
        }
    }

    let progress = options.progress.clone();
    // With more than one batch worker, each job stays on one CPU thread so the
    // workers do not oversubscribe the machine. A single job uses all eval threads.
    let eval_threads = if workers > 1 {
        1
    } else {
        crate::eval::default_eval_threads()
    };
    if !is_cancelled() {
        let thread_count = workers.min(job_count).max(1);
        std::thread::scope(|scope| {
            for _ in 0..thread_count {
                let model = &model;
                let base = &base;
                let next = &next;
                let slots = &slots;
                let progress = progress.as_ref();
                scope.spawn(move || loop {
                    if is_cancelled() {
                        break;
                    }
                    let index = next.fetch_add(1, Ordering::SeqCst);
                    if index >= job_count {
                        break;
                    }
                    if is_cancelled() {
                        break;
                    }
                    if slots.lock().map(|g| g[index].is_some()).unwrap_or(false) {
                        continue;
                    }
                    let job = &model.jobs[index];
                    let id = job.effective_id(index);
                    if let Some(cb) = progress {
                        cb(BatchProgress::Started {
                            index: index + 1,
                            total: job_count,
                            id: id.clone(),
                        });
                    }
                    let result = execute_job(job, &id, base, eval_threads);
                    if let Some(cb) = progress {
                        cb(BatchProgress::Finished {
                            index: index + 1,
                            total: job_count,
                            id: id.clone(),
                            status: result.status,
                        });
                    }
                    if let Ok(mut guard) = slots.lock() {
                        guard[index] = Some(result);
                    }
                });
            }
        });
    }

    let mut results = slots
        .into_inner()
        .map_err(|_| GlazeError::evaluation("batch worker state lock was poisoned"))?;
    for (index, slot) in results.iter_mut().enumerate() {
        if slot.is_none() {
            let job = &model.jobs[index];
            *slot = Some(BatchJobResult {
                id: job.effective_id(index),
                project: job.project.clone(),
                out: job.out.clone(),
                target: job.effective_target(),
                format: job.effective_format(),
                size: job.effective_size(),
                status: BatchJobStatus::Cancelled,
                wall_ms: 0,
                export_ms: 0,
                output_bytes: 0,
                files: Vec::new(),
                error: Some("cancelled before start".to_string()),
                resumed: false,
                peak_rss_kb: None,
                memory: None,
                log: None,
            });
        }
    }
    let jobs: Vec<BatchJobResult> = results.into_iter().flatten().collect();
    let ok = jobs
        .iter()
        .filter(|j| j.status == BatchJobStatus::Ok)
        .count();
    let failed = jobs
        .iter()
        .filter(|j| j.status == BatchJobStatus::Failed)
        .count();
    let cancelled = jobs
        .iter()
        .filter(|j| j.status == BatchJobStatus::Cancelled)
        .count();
    let mut report = BatchReport {
        version: 1,
        job_file: job_file.display().to_string(),
        workers,
        total_jobs: job_count,
        ok,
        failed,
        cancelled,
        total_wall_ms: overall_started.elapsed().as_millis() as u64,
        total_export_ms: jobs.iter().map(|j| j.export_ms).sum(),
        total_output_bytes: jobs.iter().map(|j| j.output_bytes).sum(),
        jobs,
    };
    if let Some(log_dir) = &options.log_dir {
        for job in &mut report.jobs {
            let mut text = format!(
                "job: {}\nproject: {}\nout: {}\ntarget: {} format: {} size: {}\nstatus: {}\nwall_ms: {}\nexport_ms: {}\noutput_bytes: {}\n",
                job.id,
                job.project,
                job.out,
                job.target,
                job.format,
                job.size,
                job.status.as_str(),
                job.wall_ms,
                job.export_ms,
                job.output_bytes
            );
            if job.resumed {
                text.push_str("resumed: true\n");
            }
            if let Some(err) = &job.error {
                text.push_str(&format!("error: {err}\n"));
            }
            if let Some(kb) = job.peak_rss_kb {
                text.push_str(&format!("peak_rss_kb: {kb}\n"));
            }
            if let Some(m) = &job.memory {
                text.push_str(&format!(
                    "memory_mode: {}\nstreamed_maps: {}\nspill_bytes_written: {}\npeak_spill_bytes: {}\n",
                    m.mode, m.streamed_maps, m.spill_bytes_written, m.peak_spill_bytes
                ));
            }
            for f in &job.files {
                text.push_str(&format!("file: {} {} {}\n", f.name, f.size, f.fnv1a64));
            }
            let log_path = write_job_log(log_dir, &job.id, &text)?;
            job.log = Some(log_path.display().to_string());
        }
    }
    let _ = resumed_count;
    let report_path = options
        .report_path
        .clone()
        .unwrap_or_else(|| batch_report_path(job_file));
    let json = serde_json::to_string_pretty(&report)
        .map_err(|e| GlazeError::io(format!("cannot serialize batch report: {e}")))?;
    write_text_atomic(&report_path, &format!("{json}\n"))?;
    Ok(report)
}

/// Write a text file through a temporary sibling and rename it into place.
/// On Unix the rename replaces the old report atomically; on Windows the old
/// file is removed first because rename-over-existing is not supported there.
pub fn write_text_atomic(path: &Path, text: &str) -> Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|e| {
                GlazeError::io(format!(
                    "cannot create report folder '{}': {e}",
                    parent.display()
                ))
            })?;
        }
    }
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("report.json");
    let tmp = path.with_file_name(format!(".{name}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, text).map_err(|e| {
        GlazeError::io(format!(
            "cannot write temporary report '{}': {e}",
            tmp.display()
        ))
    })?;
    if cfg!(windows) && path.exists() {
        let _ = std::fs::remove_file(path);
    }
    std::fs::rename(&tmp, path).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        GlazeError::io(format!("cannot move report into '{}': {e}", path.display()))
    })?;
    Ok(())
}

/// Read a previously written batch report from next to a job file.
pub fn load_batch_report(job_file: &Path) -> Result<BatchReport> {
    let path = batch_report_path(job_file);
    let text = std::fs::read_to_string(&path)
        .map_err(|e| GlazeError::io(format!("cannot read '{}': {e}", path.display())))?;
    serde_json::from_str(&text)
        .map_err(|e| GlazeError::parse(format!("invalid batch report '{}': {e}", path.display())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_path_is_next_to_job_file() {
        assert_eq!(
            batch_report_path(Path::new("/tmp/jobs/a.json")),
            PathBuf::from("/tmp/jobs/batch-report.json")
        );
        assert_eq!(
            batch_report_path(Path::new("jobs.json")),
            PathBuf::from("batch-report.json")
        );
    }

    #[test]
    fn effective_ids_and_maps_defaults() {
        let job = BatchJob {
            id: None,
            project: "p.glaze".into(),
            out: "out".into(),
            target: "generic".into(),
            format: "png8".into(),
            size: 64,
            resolution: None,
            maps: None,
            channels: None,
            preset: None,
            material: false,
            bake: None,
            bake_preset: None,
            bake_format: None,
        };
        assert_eq!(job.effective_id(0), "job_1");
        assert_eq!(job.effective_id(4), "job_5");
        assert_eq!(job.effective_maps().len(), 7);
    }
}
