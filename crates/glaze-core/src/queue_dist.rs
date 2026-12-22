//! Distributed render queue (v2.1.0).
//!
//! One process runs the queue and listens on a TCP socket. Worker processes join
//! with `glaze queue worker --coordinator ADDR` (or local workers started by
//! `glaze queue run --workers N`). Each job is split into four pixel tiles
//! (2 x 2 halves of the output). Workers render a tile, send the tile pixels
//! back, and the coordinator assembles the maps and writes the final export.
//! When a worker drops its connection, its unfinished tile goes back to the
//! queue and another worker can pick it up. The state file is written after
//! every finished job, so `--resume` works after a full stop.

use crate::batch::BatchFile;
use crate::error::{GlazeError, Result};
use crate::eval::{evaluate_auto_with_threads, Evaluation};
use crate::export::NormalConvention;
use crate::graph::{load_project, parse_project_str};
use crate::image::Image;
use crate::interchange::{export_target, ColorSpaceMode, ExportRequest, ExportTarget, ImageFormat};
use crate::queue::{
    base_dir, default_state_path, load_queue_file, load_queue_state, resolve_path,
    state_to_summary, summarize, write_state, QueueFile, QueueJob, QueueJobRecord, QueueProgress,
    QueueRunSummary, QueueState,
};
use crate::MAP_KEYS;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::fs;
use std::io::{BufRead, BufReader, ErrorKind, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

/// Tiles per job in the distributed queue (2 columns x 2 rows).
pub const TILES_PER_JOB: usize = 4;
/// Tile columns.
pub const TILE_COLS: usize = 2;
/// Tile rows.
pub const TILE_ROWS: usize = 2;

fn tile_rect(size: usize, tile: usize) -> (usize, usize, usize, usize) {
    let tx = tile % TILE_COLS;
    let ty = tile / TILE_COLS;
    let mid_x = size / 2;
    let mid_y = size / 2;
    let (x0, x1) = if tx == 0 { (0, mid_x) } else { (mid_x, size) };
    let (y0, y1) = if ty == 0 { (0, mid_y) } else { (mid_y, size) };
    (x0, y0, x1, y1)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum CoordMsg {
    Welcome {
        worker_id: String,
        cols: usize,
        rows: usize,
    },
    Task {
        task: TileTask,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum WorkerMsg {
    Hello {
        worker_id: String,
    },
    Result {
        task_id: u64,
        job_index: usize,
        tile_index: u8,
        ok: bool,
        #[serde(default)]
        maps: BTreeMap<String, String>,
        #[serde(default)]
        error: Option<String>,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TileTask {
    task_id: u64,
    job_index: usize,
    job_id: String,
    document_json: String,
    size: u32,
    tile_index: u8,
}

fn send_line<W: Write, T: Serialize>(writer: &mut W, value: &T) -> std::io::Result<()> {
    let mut text =
        serde_json::to_string(value).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))?;
    text.push('\n');
    writer.write_all(text.as_bytes())?;
    writer.flush()
}

fn read_line<R: BufRead, T: for<'de> Deserialize<'de>>(
    reader: &mut R,
) -> std::io::Result<Option<T>> {
    let mut line = String::new();
    let n = reader.read_line(&mut line)?;
    if n == 0 {
        return Ok(None);
    }
    let value =
        serde_json::from_str(&line).map_err(|e| std::io::Error::new(ErrorKind::InvalidData, e))?;
    Ok(Some(value))
}

fn b64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 {
            TABLE[((n >> 6) & 63) as usize] as char
        } else {
            '='
        });
        out.push(if chunk.len() > 2 {
            TABLE[(n & 63) as usize] as char
        } else {
            '='
        });
    }
    out
}

fn b64_decode(text: &str) -> std::result::Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for c in text.bytes() {
        if c == b'=' || c == b'\n' || c == b'\r' {
            continue;
        }
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return Err("invalid base64 character".to_string()),
        };
        buffer = (buffer << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buffer >> bits) & 0xff) as u8);
        }
    }
    Ok(out)
}

fn f32s_to_b64(bytes: &[u8]) -> String {
    b64_encode(bytes)
}

fn b64_to_f32s(text: &str) -> std::result::Result<Vec<f32>, String> {
    let bytes = b64_decode(text)?;
    if bytes.len() % 4 != 0 {
        return Err("tile float data is not a multiple of 4 bytes".to_string());
    }
    Ok(bytes
        .chunks(4)
        .map(|c| f32::from_le_bytes([c[0], c[1], c[2], c[3]]))
        .collect())
}

fn crop_map_b64(image: &Image, size: usize, tile: usize) -> String {
    let (x0, y0, x1, y1) = tile_rect(size, tile);
    let mut bytes = Vec::new();
    if image.color {
        for y in y0..y1 {
            for x in x0..x1 {
                let p = image.rgba_data()[y * size + x];
                for v in p {
                    bytes.extend_from_slice(&v.to_le_bytes());
                }
            }
        }
    } else {
        for y in y0..y1 {
            for x in x0..x1 {
                bytes.extend_from_slice(&image.gray_data()[y * size + x].to_le_bytes());
            }
        }
    }
    f32s_to_b64(&bytes)
}

fn tile_maps(evaluation: &Evaluation, size: usize, tile: usize) -> BTreeMap<String, String> {
    let mut maps = BTreeMap::new();
    for key in MAP_KEYS {
        if let Some(image) = evaluation.material.map(key) {
            maps.insert(key.to_string(), crop_map_b64(image, size, tile));
        }
    }
    maps
}

/// Run one worker loop on an existing TCP stream. Sends `Hello`, waits for
/// `Welcome`, then serves tile tasks until the coordinator shuts down or closes
/// the socket. `drop_after_tasks = Some(n)` closes the connection without a
/// result on the n-th task (used by tests to simulate a worker that drops out).
pub fn run_worker_stream(
    stream: TcpStream,
    worker_id: &str,
    drop_after_tasks: Option<usize>,
) -> Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(30))).ok();
    let write_stream = stream
        .try_clone()
        .map_err(|e| GlazeError::io(format!("cannot clone worker socket: {e}")))?;
    let mut writer = write_stream;
    let mut reader = BufReader::new(stream);
    send_line(
        &mut writer,
        &WorkerMsg::Hello {
            worker_id: worker_id.to_string(),
        },
    )
    .map_err(|e| GlazeError::io(format!("cannot register worker: {e}")))?;
    let welcome: CoordMsg = read_line(&mut reader)
        .map_err(|e| GlazeError::io(format!("cannot read welcome: {e}")))?
        .ok_or_else(|| GlazeError::io("coordinator closed the socket before welcome"))?;
    if !matches!(welcome, CoordMsg::Welcome { .. }) {
        return Err(GlazeError::parse("unexpected first coordinator message"));
    }
    let mut seen = 0usize;
    // Cache the last evaluated job so all four tiles of one job share one
    // evaluation in this worker.
    let mut cached: Option<(String, u32, Evaluation)> = None;
    loop {
        let msg: CoordMsg = match read_line(&mut reader) {
            Ok(Some(m)) => m,
            Ok(None) => return Ok(()),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
            Err(e) => {
                return Err(GlazeError::io(format!(
                    "worker '{}' lost coordinator: {e}",
                    worker_id
                )))
            }
        };
        match msg {
            CoordMsg::Shutdown => return Ok(()),
            CoordMsg::Welcome { .. } => continue,
            CoordMsg::Task { task } => {
                seen += 1;
                if drop_after_tasks.is_some_and(|n| seen >= n) {
                    // Simulate a crashed worker: close the socket without a result.
                    return Ok(());
                }
                let size = task.size as usize;
                let result = (|| -> Result<BTreeMap<String, String>> {
                    let hit = cached.as_ref().is_some_and(|(json, sz, _)| {
                        json == &task.document_json && *sz == task.size
                    });
                    if !hit {
                        let project = parse_project_str(&task.document_json).map_err(|e| {
                            GlazeError::validation(format!(
                                "worker '{}': invalid project for job '{}': {}",
                                worker_id,
                                task.job_id,
                                e.one_line()
                            ))
                        })?;
                        let evaluation = evaluate_auto_with_threads(&project, Some(size), 1)?;
                        cached = Some((task.document_json.clone(), task.size, evaluation));
                    }
                    let evaluation = &cached.as_ref().expect("cached evaluation").2;
                    Ok(tile_maps(evaluation, size, task.tile_index as usize))
                })();
                let response = match result {
                    Ok(maps) => WorkerMsg::Result {
                        task_id: task.task_id,
                        job_index: task.job_index,
                        tile_index: task.tile_index,
                        ok: true,
                        maps,
                        error: None,
                    },
                    Err(e) => WorkerMsg::Result {
                        task_id: task.task_id,
                        job_index: task.job_index,
                        tile_index: task.tile_index,
                        ok: false,
                        maps: BTreeMap::new(),
                        error: Some(e.one_line()),
                    },
                };
                if send_line(&mut writer, &response).is_err() {
                    return Ok(());
                }
            }
        }
    }
}

/// Connect a worker to a coordinator and serve tasks until shutdown.
pub fn run_worker(coordinator: &str, worker_id: &str) -> Result<()> {
    run_worker_with_drop(coordinator, worker_id, None)
}

/// Worker entry with an optional simulated dropout after N tasks.
pub fn run_worker_with_drop(
    coordinator: &str,
    worker_id: &str,
    drop_after_tasks: Option<usize>,
) -> Result<()> {
    use std::net::ToSocketAddrs;
    let addrs: Vec<std::net::SocketAddr> = coordinator
        .to_socket_addrs()
        .map_err(|e| {
            GlazeError::io(format!(
                "cannot connect worker to coordinator '{coordinator}': {e}"
            ))
        })?
        .collect();
    let mut last_err = None;
    let mut stream = None;
    for attempt in 0..10 {
        for addr in &addrs {
            match TcpStream::connect_timeout(addr, Duration::from_millis(350)) {
                Ok(s) => {
                    stream = Some(s);
                    break;
                }
                Err(e) => last_err = Some(e),
            }
        }
        if stream.is_some() {
            break;
        }
        if attempt < 9 {
            std::thread::sleep(Duration::from_millis(150));
        }
    }
    let stream = stream.ok_or_else(|| {
        GlazeError::io(format!(
            "cannot connect worker to coordinator '{coordinator}': {}",
            last_err
                .map(|e| e.to_string())
                .unwrap_or_else(|| "connection failed".to_string())
        ))
    })?;
    run_worker_stream(stream, worker_id, drop_after_tasks)
}

#[derive(Debug, Clone)]
struct TileData {
    maps: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
struct WorkerInfo {
    alive: bool,
    tasks_done: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WorkerState {
    Idle,
    Busy(usize, u8),
}

struct CoordState {
    pending: BTreeMap<usize, VecDeque<u8>>,
    worker_task: HashMap<String, WorkerState>,
    preferred_job: HashMap<String, usize>,
    workers: BTreeMap<String, WorkerInfo>,
    tiles: Vec<Vec<Option<TileData>>>,
    job_started: Vec<Option<Instant>>,
    job_error: BTreeMap<usize, String>,
    ready_jobs: VecDeque<usize>,
    requeues: usize,
    tiles_done: usize,
    shutdown: bool,
    next_task_id: u64,
    task_payloads: HashMap<(usize, u8), (String, String, u32)>,
}

struct Shared {
    state: Mutex<CoordState>,
    cv: Condvar,
}

impl CoordState {
    fn alive_workers(&self) -> usize {
        self.workers.values().filter(|w| w.alive).count()
    }

    fn pending_tiles(&self) -> usize {
        self.pending.values().map(VecDeque::len).sum()
    }

    fn take_next_task(&mut self, worker_id: &str) -> Option<(usize, u8)> {
        // Job affinity: keep serving the same job's remaining tiles first.
        let preferred = self.preferred_job.get(worker_id).copied();
        let mut chosen: Option<usize> = None;
        if let Some(job) = preferred {
            if self.pending.get(&job).is_some_and(|q| !q.is_empty()) {
                chosen = Some(job);
            }
        }
        if chosen.is_none() {
            // Choose a job with pending tiles that no other alive worker prefers.
            let mut best: Option<(usize, usize)> = None;
            for (&job, q) in self.pending.iter() {
                if q.is_empty() {
                    continue;
                }
                let claimed = self.preferred_job.iter().any(|(w, &j)| {
                    w != worker_id && j == job && self.workers.get(w).is_some_and(|i| i.alive)
                });
                let score = if claimed { 0 } else { q.len() };
                if best.is_none() || score > best.expect("checked").1 {
                    best = Some((job, score));
                }
            }
            chosen = best.map(|(job, _)| job);
        }
        let job = chosen?;
        let tile = self.pending.get_mut(&job)?.pop_front()?;
        self.preferred_job.insert(worker_id.to_string(), job);
        if self.job_started[job].is_none() {
            self.job_started[job] = Some(Instant::now());
        }
        Some((job, tile))
    }

    fn requeue_worker(&mut self, worker_id: &str) -> bool {
        let task = self
            .worker_task
            .remove(worker_id)
            .unwrap_or(WorkerState::Idle);
        let was_alive = self.workers.get(worker_id).is_some_and(|w| w.alive);
        if let Some(info) = self.workers.get_mut(worker_id) {
            info.alive = false;
        }
        if let WorkerState::Busy(job, tile) = task {
            self.pending.entry(job).or_default().push_front(tile);
            self.requeues += 1;
        }
        was_alive
    }
}

fn unique_worker_id(state: &mut CoordState, wanted: &str) -> String {
    if !state.workers.contains_key(wanted) {
        return wanted.to_string();
    }
    let mut n = 2usize;
    loop {
        let candidate = format!("{wanted}-{n}");
        if !state.workers.contains_key(&candidate) {
            return candidate;
        }
        n += 1;
    }
}

fn worker_handler(
    stream: TcpStream,
    shared: Arc<Shared>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
) {
    let write_stream = match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    };
    let mut writer = write_stream;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
    let mut reader = BufReader::new(stream);
    let hello: WorkerMsg = match read_line(&mut reader) {
        Ok(Some(m)) => m,
        _ => return,
    };
    let wanted = match hello {
        WorkerMsg::Hello { worker_id } => worker_id,
        _ => return,
    };
    let worker_id = {
        let mut st = shared.state.lock().unwrap();
        let id = unique_worker_id(&mut st, &wanted);
        st.workers.insert(
            id.clone(),
            WorkerInfo {
                alive: true,
                tasks_done: 0,
            },
        );
        st.worker_task.insert(id.clone(), WorkerState::Idle);
        id
    };
    if send_line(
        &mut writer,
        &CoordMsg::Welcome {
            worker_id: worker_id.clone(),
            cols: TILE_COLS,
            rows: TILE_ROWS,
        },
    )
    .is_err()
    {
        let mut st = shared.state.lock().unwrap();
        st.requeue_worker(&worker_id);
        shared.cv.notify_all();
        return;
    }
    if let Some(cb) = &progress {
        cb(QueueProgress::WorkerJoined {
            worker_id: worker_id.clone(),
        });
    }
    loop {
        let next = {
            let mut st = shared.state.lock().unwrap();
            loop {
                if st.shutdown {
                    break None;
                }
                if let Some((job, tile)) = st.take_next_task(&worker_id) {
                    st.worker_task
                        .insert(worker_id.clone(), WorkerState::Busy(job, tile));
                    let task_id = (job * TILES_PER_JOB + tile as usize) as u64;
                    let _ = &mut st.next_task_id;
                    break Some((job, tile, task_id));
                }
                // Nothing to do now. Exit if no pending tiles and no job is in flight.
                let in_flight = st
                    .worker_task
                    .values()
                    .filter(|s| matches!(s, WorkerState::Busy(..)))
                    .count();
                if st.pending_tiles() == 0 && in_flight == 0 && st.ready_jobs.is_empty() {
                    break None;
                }
                let (guard, timeout) = shared
                    .cv
                    .wait_timeout(st, Duration::from_millis(50))
                    .unwrap();
                st = guard;
                if timeout.timed_out() {
                    continue;
                }
            }
        };
        let Some((job, tile, task_id)) = next else {
            let st = shared.state.lock().unwrap();
            let shutdown = st.shutdown;
            drop(st);
            if shutdown {
                let _ = send_line(&mut writer, &CoordMsg::Shutdown);
            }
            return;
        };
        let task = {
            let st = shared.state.lock().unwrap();
            let task = st.task_payloads.get(&(job, tile)).cloned();
            task.map(|(job_id, document_json, size)| TileTask {
                task_id,
                job_index: job,
                job_id,
                document_json,
                size,
                tile_index: tile,
            })
        };
        let Some(task) = task else {
            let mut st = shared.state.lock().unwrap();
            st.worker_task.insert(worker_id.clone(), WorkerState::Idle);
            continue;
        };
        if send_line(&mut writer, &CoordMsg::Task { task }).is_err() {
            let mut st = shared.state.lock().unwrap();
            st.requeue_worker(&worker_id);
            shared.cv.notify_all();
            return;
        }
        if let Some(cb) = &progress {
            cb(QueueProgress::TileStarted {
                job_index: job,
                tile_index: tile,
                worker_id: worker_id.clone(),
            });
        }
        let response: WorkerMsg = match read_line(&mut reader) {
            Ok(Some(m)) => m,
            Ok(None) => {
                let mut st = shared.state.lock().unwrap();
                st.requeue_worker(&worker_id);
                shared.cv.notify_all();
                return;
            }
            Err(_e) => {
                let mut st = shared.state.lock().unwrap();
                st.requeue_worker(&worker_id);
                shared.cv.notify_all();
                return;
            }
        };
        match response {
            WorkerMsg::Result {
                task_id: _,
                job_index,
                tile_index,
                ok,
                maps,
                error,
            } => {
                let mut ready = false;
                {
                    let mut st = shared.state.lock().unwrap();
                    st.worker_task.insert(worker_id.clone(), WorkerState::Idle);
                    if let Some(info) = st.workers.get_mut(&worker_id) {
                        info.tasks_done += 1;
                    }
                    if !ok {
                        st.job_error.entry(job_index).or_insert_with(|| {
                            error.unwrap_or_else(|| "worker tile failed".to_string())
                        });
                        if let Some(q) = st.pending.get_mut(&job_index) {
                            q.clear();
                        }
                        ready = true;
                    } else if !st.job_error.contains_key(&job_index) {
                        st.tiles[job_index][tile_index as usize] = Some(TileData { maps });
                        st.tiles_done += 1;
                        if st.tiles[job_index].iter().all(|t| t.is_some()) {
                            ready = true;
                        }
                    }
                    if ready {
                        st.ready_jobs.push_back(job_index);
                        shared.cv.notify_all();
                    }
                }
                if let Some(cb) = &progress {
                    cb(QueueProgress::TileFinished {
                        job_index,
                        tile_index,
                        worker_id: worker_id.clone(),
                    });
                }
            }
            WorkerMsg::Hello { .. } => {}
        }
    }
}

fn assemble_maps(
    tiles: &[Option<TileData>],
    size: usize,
) -> std::result::Result<crate::eval::MaterialMaps, String> {
    let color_keys = ["basecolor", "normal", "orm"];
    let mut images: BTreeMap<&'static str, Image> = BTreeMap::new();
    for key in MAP_KEYS {
        let color = color_keys.contains(&key);
        let mut image = if color {
            Image::new_rgba(size, size, [0.0, 0.0, 0.0, 1.0])
        } else {
            Image::new_gray(size, size, 0.0)
        };
        for (tile_idx, slot) in tiles.iter().enumerate() {
            let data = slot
                .as_ref()
                .ok_or_else(|| format!("missing tile {tile_idx} for map '{key}'"))?;
            let text = data
                .maps
                .get(key)
                .ok_or_else(|| format!("tile {tile_idx} is missing map '{key}'"))?;
            let values = b64_to_f32s(text)?;
            let (x0, y0, x1, y1) = tile_rect(size, tile_idx);
            let expected = (x1 - x0) * (y1 - y0) * if color { 4 } else { 1 };
            if values.len() != expected {
                return Err(format!(
                    "tile {tile_idx} map '{key}' has {} floats, expected {expected}",
                    values.len()
                ));
            }
            let mut k = 0usize;
            if color {
                let dst = image.rgba_data_mut();
                for y in y0..y1 {
                    for x in x0..x1 {
                        dst[y * size + x] =
                            [values[k], values[k + 1], values[k + 2], values[k + 3]];
                        k += 4;
                    }
                }
            } else {
                let dst = image.gray_data_mut();
                for y in y0..y1 {
                    for x in x0..x1 {
                        dst[y * size + x] = values[k];
                        k += 1;
                    }
                }
            }
        }
        images.insert(key, image);
    }
    Ok(crate::eval::MaterialMaps {
        base_color: images.remove("basecolor").expect("basecolor"),
        height: images.remove("height").expect("height"),
        normal: images.remove("normal").expect("normal"),
        roughness: images.remove("roughness").expect("roughness"),
        metallic: images.remove("metallic").expect("metallic"),
        ao: images.remove("ao").expect("ao"),
        orm: images.remove("orm").expect("orm"),
    })
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325u64;
    for b in bytes {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn export_tiles(
    job: &QueueJob,
    id: &str,
    document_json: &str,
    tiles: &[Option<TileData>],
    base: &Path,
    _job_started: Instant,
) -> QueueJobRecord {
    let project = match load_project(resolve_path(base, &job.document)) {
        Ok(p) => p,
        Err(e) => return failed_record(job, id, e.one_line()),
    };
    let size = job.size as usize;
    let maps = match assemble_maps(tiles, size) {
        Ok(m) => m,
        Err(e) => return failed_record(job, id, e),
    };
    let target = match ExportTarget::parse(&job.effective_target()) {
        Ok(t) => t,
        Err(e) => return failed_record(job, id, e.one_line()),
    };
    let format = match ImageFormat::parse(&if job.format.trim().is_empty() {
        "png8".to_string()
    } else {
        job.format.clone()
    }) {
        Ok(f) => f,
        Err(e) => return failed_record(job, id, e.one_line()),
    };
    let selected = job.effective_maps();
    let selected_refs: Vec<&str> = selected.iter().map(String::as_str).collect();
    let request = ExportRequest {
        target,
        format,
        color_space: ColorSpaceMode::Auto,
        normal_convention: NormalConvention::OpenGl,
        selected: &selected_refs,
        material: job.material,
        glb: false,
    };
    let out_dir = resolve_path(base, &job.out);
    let export_started = Instant::now();
    let report = match export_target(&maps, &project.name, project.seed, &out_dir, &request) {
        Ok(r) => r,
        Err(e) => return failed_record(job, id, e.one_line()),
    };
    let export_ms = export_started.elapsed().as_millis() as u64;
    let mut names: BTreeSet<String> = report.files.iter().map(|f| f.file.clone()).collect();
    names.insert("manifest.json".to_string());
    if !report.material_file.is_empty() {
        names.insert(report.material_file.clone());
    }
    let _ = document_json;
    let mut files = Vec::new();
    let mut output_bytes = 0u64;
    for name in names {
        match fs::read(out_dir.join(&name)) {
            Ok(bytes) => {
                output_bytes += bytes.len() as u64;
                files.push(BatchFile {
                    name,
                    size: bytes.len() as u64,
                    fnv1a64: format!("{:016x}", fnv1a64(&bytes)),
                });
            }
            Err(e) => {
                return failed_record(job, id, format!("cannot read exported file '{name}': {e}"))
            }
        }
    }
    QueueJobRecord {
        id: id.to_string(),
        document: job.document.clone(),
        out: job.out.clone(),
        target: job.effective_target(),
        format: file_format(&job.format),
        size: job.size,
        status: "ok".to_string(),
        wall_ms: job_wall_ms(_job_started),
        export_ms,
        output_bytes,
        files,
        error: None,
        resumed: false,
    }
}

fn file_format(format: &str) -> String {
    if format.trim().is_empty() {
        "png8".to_string()
    } else {
        format.to_string()
    }
}

fn job_wall_ms(started: Instant) -> u64 {
    started.elapsed().as_millis() as u64
}

fn failed_record(job: &QueueJob, id: &str, error: String) -> QueueJobRecord {
    QueueJobRecord {
        id: id.to_string(),
        document: job.document.clone(),
        out: job.out.clone(),
        target: job.effective_target(),
        format: file_format(&job.format),
        size: job.size,
        status: "failed".to_string(),
        wall_ms: 0,
        export_ms: 0,
        output_bytes: 0,
        files: Vec::new(),
        error: Some(error),
        resumed: false,
    }
}

/// Run the queue coordinator on an already bound listener. Workers may connect
/// at any time while the queue runs. Returns when every job is final.
#[allow(clippy::too_many_arguments)]
pub fn run_queue_on_listener(
    listener: TcpListener,
    queue_file: &Path,
    state_override: Option<&Path>,
    resume: bool,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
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
    let total = queue.jobs.len();
    let mut records: Vec<Option<QueueJobRecord>> = (0..total).map(|_| None).collect();
    let mut job_ids: Vec<String> = Vec::with_capacity(total);
    let mut job_docs: Vec<String> = Vec::with_capacity(total);
    let mut pending: BTreeMap<usize, VecDeque<u8>> = BTreeMap::new();
    let mut payload_map: HashMap<(usize, u8), (String, String, u32)> = HashMap::new();
    let mut total_export_ms = 0u64;
    let mut resumed_count = 0usize;

    for (index, job) in queue.jobs.iter().enumerate() {
        let id = job.effective_id(index);
        job_ids.push(id.clone());
        let document_path = resolve_path(&base, &job.document);
        let json = fs::read_to_string(&document_path).map_err(|e| {
            GlazeError::io(format!("cannot read '{}': {e}", document_path.display()))
        })?;
        job_docs.push(json.clone());
        let mut reused = false;
        if let Some(prev) = previous.get(&id) {
            let same_job = prev.status == "ok"
                && prev.document == job.document
                && prev.out == job.out
                && prev.target == job.effective_target()
                && prev.format == file_format(&job.format)
                && prev.size == job.size;
            let intact = same_job
                && prev.files.iter().all(|f| {
                    fs::metadata(resolve_path(&base, &job.out).join(&f.name))
                        .map(|m| m.len() == f.size)
                        .unwrap_or(false)
                });
            if intact {
                let mut rec = prev.clone();
                rec.resumed = true;
                records[index] = Some(rec);
                resumed_count += 1;
                reused = true;
                if let Some(cb) = &progress {
                    cb(QueueProgress::Finished {
                        index,
                        total,
                        id: id.clone(),
                        status: "ok".to_string(),
                    });
                }
            }
        }
        if !reused {
            let mut q = VecDeque::new();
            for t in 0..TILES_PER_JOB {
                q.push_back(t as u8);
                payload_map.insert((index, t as u8), (id.clone(), json.clone(), job.size));
            }
            pending.insert(index, q);
        }
    }
    let total_tiles = pending.values().map(VecDeque::len).sum::<usize>();

    let shared = Arc::new(Shared {
        state: Mutex::new(CoordState {
            pending,
            worker_task: HashMap::new(),
            preferred_job: HashMap::new(),
            workers: BTreeMap::new(),
            tiles: vec![vec![None; TILES_PER_JOB]; total],
            job_started: vec![None; total],
            job_error: BTreeMap::new(),
            ready_jobs: VecDeque::new(),
            requeues: 0,
            tiles_done: 0,
            shutdown: false,
            next_task_id: 0,
            task_payloads: payload_map,
        }),
        cv: Condvar::new(),
    });

    // Listener is non-blocking so the main loop can both accept workers and
    // export finished jobs.
    listener
        .set_nonblocking(true)
        .map_err(|e| GlazeError::io(format!("cannot configure coordinator listener: {e}")))?;
    let mut handlers: Vec<std::thread::JoinHandle<()>> = Vec::new();
    let mut worker_names: Vec<String> = Vec::new();
    let worker_timeout = std::env::var("GLAZE_QUEUE_WORKER_TIMEOUT_MS")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .map(Duration::from_millis)
        .unwrap_or_else(|| Duration::from_secs(15));
    let mut last_worker_count = 0usize;
    let mut no_worker_since: Option<Instant> = None;

    let write_current = |state_file: &Path,
                         records: &[Option<QueueJobRecord>],
                         queue: &QueueFile,
                         total_export_ms: u64|
     -> Result<()> {
        let mut list: Vec<QueueJobRecord> = Vec::with_capacity(records.len());
        for (i, job) in queue.jobs.iter().enumerate() {
            match &records[i] {
                Some(r) => list.push(r.clone()),
                None => list.push(QueueJobRecord::pending(job, &job.effective_id(i))),
            }
        }
        let state = summarize(
            queue_file,
            state_file,
            &list,
            started.elapsed().as_millis() as u64,
            total_export_ms,
        );
        write_state(state_file, &state)
    };

    loop {
        // Accept new workers.
        loop {
            match listener.accept() {
                Ok((stream, _addr)) => {
                    // Windows inherits the non-blocking mode from the listener on
                    // accept; worker handlers need blocking reads and writes.
                    let _ = stream.set_nonblocking(false);
                    let s = shared.clone();
                    let cb = progress.clone();
                    handlers.push(std::thread::spawn(move || worker_handler(stream, s, cb)));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
        // Export ready jobs and check cancellation.
        loop {
            let ready = {
                let mut st = shared.state.lock().unwrap();
                let ready = st.ready_jobs.pop_front();
                if ready.is_some() {
                    st.workers.retain(|_, w| w.alive);
                }
                let alive: Vec<String> = st.workers.keys().cloned().collect();
                if !alive.is_empty() && worker_names.len() != alive.len() {
                    worker_names = alive;
                }
                ready
            };
            let Some(job_index) = ready else { break };
            let job = &queue.jobs[job_index];
            let id = job.effective_id(job_index);
            let (tiles, err, job_started, requeues_so_far) = {
                let mut st = shared.state.lock().unwrap();
                let tiles = std::mem::take(&mut st.tiles[job_index]);
                let err = st.job_error.remove(&job_index);
                if err.is_some() {
                    // Clear any pending tiles from the failed job.
                    st.pending.remove(&job_index);
                }
                let js = st.job_started[job_index].unwrap_or(started);
                (tiles, err, js, st.requeues)
            };
            let _ = requeues_so_far;
            if let Some(cb) = &progress {
                cb(QueueProgress::Started {
                    index: job_index,
                    total,
                    id: id.clone(),
                });
            }
            let record = if let Some(e) = err {
                failed_record(job, &id, e)
            } else {
                export_tiles(job, &id, &job_docs[job_index], &tiles, &base, job_started)
            };
            total_export_ms += record.export_ms;
            let status = record.status.clone();
            records[job_index] = Some(record);
            if let Some(cb) = &progress {
                cb(QueueProgress::Finished {
                    index: job_index,
                    total,
                    id,
                    status,
                });
            }
            write_current(&state_file, &records, &queue, total_export_ms)?;
            let all_done = records.iter().all(|r| r.is_some());
            let mut st = shared.state.lock().unwrap();
            st.pending.remove(&job_index);
            st.preferred_job.retain(|_, &mut j| j != job_index);
            shared.cv.notify_all();
            drop(st);
            if all_done {
                let mut st = shared.state.lock().unwrap();
                st.shutdown = true;
                shared.cv.notify_all();
                break;
            }
        }

        // Cancellation: stop dispatch and mark unfinished jobs cancelled.
        if cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed)) {
            let mut st = shared.state.lock().unwrap();
            st.shutdown = true;
            shared.cv.notify_all();
            drop(st);
            for index in 0..total {
                if records[index].is_none() {
                    let job = &queue.jobs[index];
                    let mut rec = failed_record(
                        job,
                        &job.effective_id(index),
                        "queue stopped before this job finished".to_string(),
                    );
                    rec.status = "cancelled".to_string();
                    records[index] = Some(rec);
                }
            }
            write_current(&state_file, &records, &queue, total_export_ms)?;
            break;
        }

        // Completion / no-worker timeout.
        let (done_count, pending_count, in_flight, alive) = {
            let st = shared.state.lock().unwrap();
            (
                records.iter().filter(|r| r.is_some()).count(),
                st.pending_tiles(),
                st.worker_task
                    .values()
                    .filter(|s| matches!(s, WorkerState::Busy(..)))
                    .count(),
                st.alive_workers(),
            )
        };
        if done_count == total {
            let mut st = shared.state.lock().unwrap();
            st.shutdown = true;
            shared.cv.notify_all();
            break;
        }
        if alive == 0 && (pending_count > 0 || in_flight > 0) {
            let since = *no_worker_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= worker_timeout {
                let mut st = shared.state.lock().unwrap();
                st.shutdown = true;
                for index in 0..total {
                    if records[index].is_none() {
                        let job = &queue.jobs[index];
                        records[index] = Some(failed_record(
                            job,
                            &job.effective_id(index),
                            "no workers connected before the timeout".to_string(),
                        ));
                    }
                }
                shared.cv.notify_all();
                write_current(&state_file, &records, &queue, total_export_ms)?;
                break;
            }
        } else {
            no_worker_since = None;
        }
        if alive != last_worker_count {
            last_worker_count = alive;
        }
        std::thread::sleep(Duration::from_millis(10));
    }

    // Stop idle handlers cleanly.
    {
        let mut st = shared.state.lock().unwrap();
        st.shutdown = true;
        shared.cv.notify_all();
    }
    for handle in handlers {
        let _ = handle.join();
    }

    let list: Vec<QueueJobRecord> = queue
        .jobs
        .iter()
        .enumerate()
        .map(|(i, job)| {
            records[i]
                .clone()
                .unwrap_or_else(|| QueueJobRecord::pending(job, &job.effective_id(i)))
        })
        .collect();
    let dist_workers = {
        let st = shared.state.lock().unwrap();
        st.workers.keys().cloned().collect::<Vec<_>>()
    };
    let (tiles_done, requeues, tiles_total) = {
        let st = shared.state.lock().unwrap();
        (
            st.tiles_done,
            st.requeues,
            if total_tiles == 0 { 0 } else { total_tiles },
        )
    };
    let mut state: QueueState = summarize(
        queue_file,
        &state_file,
        &list,
        started.elapsed().as_millis() as u64,
        total_export_ms,
    );
    state.workers = dist_workers.clone();
    state.tiles_total = tiles_total;
    state.tiles_done = tiles_done;
    state.requeues = requeues;
    write_state(&state_file, &state)?;
    let mut summary = state_to_summary(state, &state_file);
    summary.resumed = resumed_count.max(summary.resumed);
    summary.workers = dist_workers;
    summary.tiles_total = tiles_total;
    summary.tiles_done = tiles_done;
    summary.requeues = requeues;
    Ok(summary)
}

/// Start a listener on `addr`, spawn `workers` in-process worker threads over
/// loopback sockets, and run the queue. Used by the editor and MCP tools.
#[allow(clippy::too_many_arguments)]
pub fn run_queue_distributed_local(
    queue_file: &Path,
    state_override: Option<&Path>,
    resume: bool,
    cancel: Option<Arc<AtomicBool>>,
    progress: Option<Arc<dyn Fn(QueueProgress) + Send + Sync>>,
    workers: usize,
) -> Result<QueueRunSummary> {
    let workers = workers.clamp(1, 16);
    let listener = TcpListener::bind("127.0.0.1:0")
        .map_err(|e| GlazeError::io(format!("cannot bind coordinator socket: {e}")))?;
    let addr: SocketAddr = listener
        .local_addr()
        .map_err(|e| GlazeError::io(format!("cannot read coordinator address: {e}")))?;
    let mut threads = Vec::new();
    for i in 0..workers {
        let id = format!("local-{}", i + 1);
        let addr_text = addr.to_string();
        threads.push(std::thread::spawn(move || {
            let _ = run_worker_with_drop(&addr_text, &id, None);
        }));
    }
    // Give the loopback workers a moment to connect before the run loop starts;
    // the coordinator also accepts them later if they arrive while dispatching.
    std::thread::sleep(Duration::from_millis(30));
    let summary = run_queue_on_listener(
        listener,
        queue_file,
        state_override,
        resume,
        cancel,
        progress,
    )?;
    for t in threads {
        let _ = t.join();
    }
    Ok(summary)
}
