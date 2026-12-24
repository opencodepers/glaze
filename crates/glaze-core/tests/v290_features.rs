//! v2.9.0 core checks: streamed export/batch/queue, real queue logs, spill
//! control and cleanup, and pinned v2.8.0 map SHA-256 at 4096 px.

use glaze_core::batch::{run_batch_file_with_options, BatchRunOptions};
use glaze_core::eval::{
    evaluate_streamed_maps, evaluate_with_threads, streaming_for_resolution,
};
use glaze_core::export::NormalConvention;
use glaze_core::interchange::{
    can_stream_target, export_target, export_target_streamed, ColorSpaceMode, ExportRequest,
    ExportTarget, ImageFormat,
};
use glaze_core::queue::{run_queue_file_with_options, set_queue_log_dir_override, QueueRunOptions};
use glaze_core::stream_maps::{
    check_spill_dir, last_spill_stats, set_spill_dir_override, spill_root, SpillSession,
};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

static SPILL_LOCK: Mutex<()> = Mutex::new(());
fn spill_lock() -> MutexGuard<'static, ()> {
    SPILL_LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "glaze-v290-{tag}-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64) * 8;
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    h.iter().map(|w| format!("{w:08x}")).collect()
}

fn sha256_file(path: &Path) -> String {
    sha256_hex(&std::fs::read(path).unwrap())
}

#[test]
fn spill_dir_check_cleanup_and_last_stats() {
    let _guard = spill_lock();
    set_spill_dir_override(None);
    let dir = temp_dir("spill");
    let custom = dir.join("spill-root");
    set_spill_dir_override(Some(custom.clone()));
    assert_eq!(spill_root(), custom);
    // A path that is a file is refused.
    let file = dir.join("not-a-folder");
    std::fs::write(&file, b"x").unwrap();
    assert!(check_spill_dir(&file).is_err());
    assert!(SpillSession::new().is_ok());
    let session = SpillSession::new().unwrap();
    let path = session.path_for_test();
    assert!(path.starts_with(&custom));
    let before: Vec<_> = std::fs::read_dir(&custom)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name())
        .collect();
    assert!(!before.is_empty());
    drop(session);
    let after: Vec<_> = std::fs::read_dir(&custom)
        .unwrap()
        .filter_map(|e| e.ok())
        .map(|e| e.file_name())
        .collect();
    assert!(after.len() < before.len(), "spill folder must be removed on drop");
    // Evaluations forced through the streamed path report spill bytes and clean up.
    let project = glaze_core::graph::load_validated(root().join("examples/materials/painted_metal.glaze")).unwrap();
    let ev = evaluate_streamed_maps(&project, Some(256)).unwrap();
    assert!(ev.memory.streamed_maps);
    assert!(ev.memory.spill_bytes_written > 0, "spill bytes written must be measured");
    assert!(ev.memory.peak_spill_bytes > 0);
    assert!(ev.memory.peak_spill_bytes <= ev.memory.spill_bytes_written);
    let (written, peak) = last_spill_stats();
    assert_eq!(written, ev.memory.spill_bytes_written);
    assert_eq!(peak, ev.memory.peak_spill_bytes);
    drop(ev);
    // Error path: malformed project fails after the spill root is configured; no residue.
    let bad_path = dir.join("bad.glaze");
    std::fs::write(&bad_path, "not a project").unwrap();
    let _ = glaze_core::graph::load_validated(&bad_path);
    let leftovers: Vec<_> = std::fs::read_dir(&custom)
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with("glaze-stream-"))
        .collect();
    assert!(leftovers.is_empty(), "no spill folder may remain after evaluation");
    set_spill_dir_override(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn streamed_generic_export_matches_legacy_bytes_and_manifest() {
    let _guard = spill_lock();
    set_spill_dir_override(None);
    let dir = temp_dir("export");
    let project = glaze_core::graph::load_validated(root().join("examples/materials/v250_channel_pack.glaze")).unwrap();
    let full = evaluate_with_threads(&project, Some(96), 2).unwrap();
    let streamed = evaluate_streamed_maps(&project, Some(96)).unwrap();
    let maps = ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm", "packed"];
    let req = ExportRequest {
        target: ExportTarget::Generic,
        format: ImageFormat::Png8,
        color_space: ColorSpaceMode::Auto,
        normal_convention: NormalConvention::OpenGl,
        selected: &maps,
        material: false,
        glb: false,
    };
    assert!(can_stream_target(&req));
    let legacy_dir = dir.join("legacy");
    let stream_dir = dir.join("stream");
    export_target(&full.material, "pack_test", project.seed, &legacy_dir, &req).unwrap();
    let report = export_target_streamed(&streamed.maps, "pack_test", project.seed, &stream_dir, &req)
        .unwrap()
        .expect("generic PNG request must stream");
    assert_eq!(report.files.len(), maps.len());
    for name in maps.iter().map(|m| format!("{m}.png")).chain(["manifest.json".to_string()]) {
        let a = std::fs::read(legacy_dir.join(&name)).unwrap();
        let b = std::fs::read(stream_dir.join(&name)).unwrap();
        assert_eq!(a, b, "{name} must be byte-identical between legacy and streamed export");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn streamed_presets_match_legacy_preset_bytes_for_all_engines() {
    let _guard = spill_lock();
    set_spill_dir_override(None);
    let dir = temp_dir("preset");
    let project = glaze_core::graph::load_validated(root().join("examples/materials/painted_metal.glaze")).unwrap();
    let full = evaluate_with_threads(&project, Some(96), 2).unwrap();
    let streamed = evaluate_streamed_maps(&project, Some(96)).unwrap();
    for preset in [
        glaze_core::export::ExportPreset::Unity,
        glaze_core::export::ExportPreset::Unreal,
        glaze_core::export::ExportPreset::Gltf,
    ] {
        let a = dir.join(format!("legacy-{}", preset.as_str()));
        let b = dir.join(format!("stream-{}", preset.as_str()));
        glaze_core::export::export_preset(&full.material, &project.name, preset, &a).unwrap();
        glaze_core::export::export_preset_streamed(&streamed.maps, &project.name, preset, &b)
            .unwrap();
        let names = glaze_core::export::preset_file_names(&project.name, preset);
        for name in names {
            let fa = std::fs::read(a.join(&name)).unwrap();
            let fb = std::fs::read(b.join(&name)).unwrap();
            assert_eq!(fa, fb, "{} preset {name} must be byte-identical", preset.as_str());
        }
    }
    drop(streamed);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn queue_writes_one_log_per_job_with_path_memory_and_resume() {
    let _guard = spill_lock();
    set_spill_dir_override(None);
    let dir = temp_dir("queue");
    let project = root().join("examples/materials/marble.glaze");
    let queue_file = dir.join("jobs.json");
    let jobs = serde_json::json!({
        "format": "glaze-queue",
        "version": 1,
        "jobs": [
            {"id": "one", "document": project.display().to_string(), "out": "out/one", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor", "normal"]},
            {"id": "two", "document": project.display().to_string(), "out": "out/two", "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor"]}
        ]
    });
    std::fs::write(&queue_file, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    let log_dir = dir.join("custom-logs");
    set_queue_log_dir_override(Some(log_dir.clone()));
    let summary = run_queue_file_with_options(
        &queue_file,
        None,
        false,
        None,
        None,
        &QueueRunOptions { log_dir: Some(log_dir.clone()) },
    )
    .unwrap();
    assert_eq!(summary.ok, 2, "{summary:?}");
    for job in &summary.jobs {
        let log = job.log.as_ref().expect("queue job must name its log path");
        let path = PathBuf::from(log);
        assert!(path.is_file(), "missing queue log {log}");
        assert!(path.starts_with(&log_dir));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains(&format!("job: {}", job.id)), "{text}");
        assert!(text.contains("status: ok"), "{text}");
        assert!(text.contains("file: "), "{text}");
        assert!(text.contains("peak_rss_kb: "), "{text}");
        assert!(text.contains("spill_bytes_written: "), "{text}");
        let memory = job.memory.as_ref().expect("per-job MemoryReport");
        assert!(memory.peak_rss_kb.is_some() || cfg!(not(target_os = "linux")));
        assert!(job.peak_rss_kb.is_some());
    }
    // Resume must reuse ok jobs and still name log files.
    let resumed = run_queue_file_with_options(
        &queue_file,
        None,
        true,
        None,
        None,
        &QueueRunOptions { log_dir: Some(log_dir.clone()) },
    )
    .unwrap();
    assert_eq!(resumed.resumed, 2);
    for job in &resumed.jobs {
        assert!(PathBuf::from(job.log.as_ref().unwrap()).is_file());
    }
    set_queue_log_dir_override(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn batch_and_distributed_queue_stream_at_2048_with_memory_and_logs() {
    let _guard = spill_lock();
    set_spill_dir_override(None);
    let dir = temp_dir("batch");
    let project = root().join("examples/materials/sandstone.glaze");
    let jobs_file = dir.join("jobs.json");
    let jobs = serde_json::json!({
        "jobs": [{
            "id": "sand_2048",
            "project": project.display().to_string(),
            "out": "out/sand",
            "target": "generic",
            "format": "png8",
            "size": 2048,
            "maps": ["basecolor"]
        }]
    });
    std::fs::write(&jobs_file, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    let log_dir = dir.join("batch-logs");
    let report = run_batch_file_with_options(
        &jobs_file,
        1,
        None,
        &BatchRunOptions {
            resume: false,
            log_dir: Some(log_dir.clone()),
            progress: None,
            report_path: None,
        },
    )
    .unwrap();
    assert_eq!(report.ok, 1);
    let job = &report.jobs[0];
    let memory = job.memory.as_ref().expect("batch job memory report");
    assert!(memory.streamed_maps, "2048 px batch job must use streamed maps");
    assert!(memory.spill_bytes_written > 0, "spill bytes must be reported");
    assert!(memory.peak_spill_bytes > 0);
    assert!(job.peak_rss_kb.is_some());
    assert!(PathBuf::from(job.log.as_ref().unwrap()).is_file());
    let report_json = std::fs::read_to_string(dir.join("batch-report.json")).unwrap();
    assert!(report_json.contains("peak_rss_kb"));
    assert!(report_json.contains("spill_bytes_written"));
    // Same work through the queue worker coordinator at 2048 px.
    let queue_file = dir.join("queue.json");
    let queue = serde_json::json!({
        "format": "glaze-queue",
        "version": 1,
        "jobs": [{
            "id": "sand_queue_2048",
            "document": project.display().to_string(),
            "out": "out/q",
            "target": "generic",
            "format": "png8",
            "size": 2048,
            "maps": ["basecolor"]
        }]
    });
    std::fs::write(&queue_file, serde_json::to_string_pretty(&queue).unwrap()).unwrap();
    let qlog = dir.join("qlogs");
    set_queue_log_dir_override(Some(qlog.clone()));
    let summary = glaze_core::queue_dist::run_queue_distributed_local(
        &queue_file,
        None,
        false,
        None,
        None,
        1,
    )
    .unwrap();
    assert_eq!(summary.ok, 1, "{summary:?}");
    let rec = &summary.jobs[0];
    let memory = rec.memory.as_ref().expect("queue job MemoryReport");
    assert!(memory.streamed_maps, "2048 px queue job must use the streamed path");
    assert!(memory.spill_bytes_written > 0);
    assert!(rec.peak_rss_kb.is_some());
    let log = rec.log.as_ref().expect("queue log path");
    assert!(PathBuf::from(log).is_file());
    assert!(PathBuf::from(log).starts_with(&qlog));
    set_queue_log_dir_override(None);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[ignore = "heavy 4096 px batch; run in the release CI job on Linux"]
fn heavy_4096_batch_streamed_matches_v280_sha256() {
    let _guard = spill_lock();
    let golden: [(&str, &str); 7] = [
        ("basecolor.png", "51ec47478bf104b5bbd8c11b8f1a70954c101d46bbad938470ef53a27bdcd864"),
        ("height.png", "dd08a1f7e3abe5cdc32a7651eabe98225f2d6f3cbd4282b2fcfbf627f151e0bc"),
        ("normal.png", "5e33b7f1ea42de4bd6afa1f1997a68a24ec20f9a43bc6c27f31a334104eefb53"),
        ("roughness.png", "d08c281fa6e4bc60b439fe8624650415fc98ba430018975a68f2b64d52695d19"),
        ("metallic.png", "4d5a91dcc49c64b1529d574e1642a273a223a70be852c762cbc0b6243bbffa1d"),
        ("ao.png", "a549257907fdf0fcd200741d22c17253870ee6963ffd35a503ebfcc1be3cb051"),
        ("orm.png", "24282ceeae9a628c687833aa86d339d861c7437cb75d169bf943cabb39bcf114"),
    ];
    set_spill_dir_override(None);
    let dir = temp_dir("heavy");
    let project = root().join("examples/materials/painted_metal.glaze");
    let out = dir.join("out");
    let jobs_file = dir.join("jobs.json");
    let maps = ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"];
    let jobs = serde_json::json!({
        "jobs": [{
            "id": "painted_4096",
            "project": project.display().to_string(),
            "out": out.display().to_string(),
            "target": "generic",
            "format": "png8",
            "size": 4096,
            "maps": maps
        }]
    });
    std::fs::write(&jobs_file, serde_json::to_string_pretty(&jobs).unwrap()).unwrap();
    let report = run_batch_file_with_options(
        &jobs_file,
        1,
        None,
        &BatchRunOptions {
            resume: false,
            log_dir: Some(dir.join("logs")),
            progress: None,
            report_path: None,
        },
    )
    .unwrap();
    assert_eq!(report.ok, 1, "{report:?}");
    let memory = report.jobs[0].memory.as_ref().unwrap();
    assert!(streaming_for_resolution(4096));
    assert!(memory.streamed_maps);
    assert!(memory.spill_bytes_written >= 1_000_000_000, "4096 spill report must show the real spill volume");
    for (name, hash) in golden {
        assert_eq!(sha256_file(&out.join(name)), hash, "painted_metal {name} at 4096 px must match v2.8.0");
    }
    let _ = std::fs::remove_dir_all(&dir);
}
