//! Window and UI smoke tests for the native editor.
//!
//! These tests open the real `glaze-app` window (wgpu + egui), build a graph, edit a
//! parameter, render frames and capture real screenshots. They need an X display and
//! a wgpu adapter, so on Linux CI they run under Xvfb with Mesa llvmpipe:
//!
//! ```bash
//! xvfb-run -a -s "-screen 0 1280x800x24" \
//!   cargo test -p glaze-app --test ui_smoke --locked -- --nocapture
//! ```
//!
//! Without `DISPLAY` (for example on macOS/Windows CI runners or a plain
//! `cargo test --workspace`) the window tests skip themselves with a clear message
//! instead of failing for lack of a display. Set `GLAZE_REQUIRE_DISPLAY=1` to turn a
//! missing display into a failure.

use std::path::{Path, PathBuf};
use std::process::Command;

fn app_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_glaze-app"))
}

fn have_display() -> bool {
    if std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some() {
        return true;
    }
    if std::env::var("GLAZE_REQUIRE_DISPLAY").is_ok() {
        panic!("GLAZE_REQUIRE_DISPLAY is set but DISPLAY/WAYLAND_DISPLAY is not available");
    }
    eprintln!("skipping window smoke test: no DISPLAY (run under xvfb-run on headless Linux)");
    false
}

fn temp_out(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("glaze-app-ui-{}-{}", std::process::id(), name));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{name}.png"))
}

fn read_png(path: &Path) -> (u32, u32, Vec<u8>) {
    let file =
        std::fs::File::open(path).unwrap_or_else(|e| panic!("cannot open {}: {e}", path.display()));
    let decoder = png::Decoder::new(std::io::BufReader::new(file));
    let mut reader = decoder.read_info().expect("png header");
    let mut buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).expect("png frame");
    (info.width, info.height, buf[..info.buffer_size()].to_vec())
}

fn assert_real_ui_screenshot(path: &Path, width: u32, height: u32) {
    let (w, h, pixels) = read_png(path);
    assert_eq!((w, h), (width, height), "screenshot size must match --size");
    assert!(pixels.len() >= (w * h) as usize, "pixel buffer too small");
    // A real UI frame is not a flat colour: check colour variance and a few samples.
    let first = pixels[0];
    let mut distinct = std::collections::BTreeSet::new();
    let step = (pixels.len() / 4096).max(1);
    let mut i = 0;
    let mut non_uniform_blocks = 0usize;
    while i + 2 < pixels.len() {
        let key = (pixels[i], pixels[i + 1], pixels[i + 2]);
        distinct.insert(key);
        if key.0 != first && key.1 != first && key.2 != first {
            non_uniform_blocks += 1;
        }
        i += step;
    }
    assert!(
        distinct.len() > 25,
        "screenshot looks blank: only {} distinct sampled colours",
        distinct.len()
    );
    assert!(
        non_uniform_blocks > 20,
        "screenshot looks mostly uniform: {} differing samples",
        non_uniform_blocks
    );
}

fn run_automated(args: &[&str]) -> String {
    run_automated_env(args, &[])
}

fn run_automated_env(args: &[&str], envs: &[(&str, String)]) -> String {
    let mut command = Command::new(app_bin());
    command.args(args);
    command.current_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../.."));
    for (key, value) in envs {
        command.env(key, value);
    }
    // The software Vulkan (llvmpipe) screenshot path can die from SIGSEGV
    // during startup or teardown; retry signal deaths a few times, as the
    // Showcase capture guard does.
    let mut attempt = 1;
    loop {
        let output = command.output().expect("failed to launch glaze-app");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        if output.status.success() {
            return stdout.to_string();
        }
        if output.status.code().is_none() && attempt < 3 {
            if let Some(pos) = args.iter().position(|a| *a == "--screenshot") {
                if let Some(path) = args.get(pos + 1) {
                    let _ = std::fs::remove_file(path);
                }
            } else if let Some(path) = args
                .iter()
                .find_map(|a| a.strip_prefix("--screenshot="))
            {
                let _ = std::fs::remove_file(path);
            }
            attempt += 1;
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        }
        panic!(
            "glaze-app {:?} failed with {:?} after {} attempt(s)\nstdout:\n{}\nstderr:\n{}",
            args,
            output.status.code(),
            attempt,
            stdout,
            stderr
        );
    }
}

fn smoke_fields(line: &str) -> std::collections::BTreeMap<String, String> {
    let rest = line.trim_start_matches("glaze-app smoke:").trim_start();
    let bytes = rest.as_bytes();
    let mut out = std::collections::BTreeMap::new();
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let key_start = i;
        while i < bytes.len() && bytes[i] != b'=' && !bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        if i >= bytes.len() || bytes[i] != b'=' {
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }
        let key = &rest[key_start..i];
        i += 1;
        let value = if i < bytes.len() && bytes[i] == b'"' {
            i += 1;
            let value_start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let value = &rest[value_start..i];
            if i < bytes.len() {
                i += 1;
            }
            value
        } else {
            let value_start = i;
            while i < bytes.len() && !bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            &rest[value_start..i]
        };
        out.insert(key.to_string(), value.to_string());
    }
    out
}

fn smoke_line(stdout: &str) -> std::collections::BTreeMap<String, String> {
    let line = stdout
        .lines()
        .find(|l| l.starts_with("glaze-app smoke:"))
        .unwrap_or_else(|| panic!("no smoke summary printed:\n{stdout}"));
    smoke_fields(line)
}

#[test]
fn version_flag_needs_no_window() {
    let output = Command::new(app_bin())
        .arg("--version")
        .output()
        .expect("run glaze-app --version");
    assert!(output.status.success());
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(
        text.starts_with(concat!("glaze-app ", env!("CARGO_PKG_VERSION"))),
        "unexpected version line: {text}"
    );
}

#[test]
fn window_opens_preset_and_captures_editor_open() {
    if !have_display() {
        return;
    }
    let shot = temp_out("editor-open");
    let stdout = run_automated(&[
        "--preset",
        "brick_wall",
        "--view",
        "open",
        "--size",
        "1280x800",
        "--screenshot",
        shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("open"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert!(
        fields["nodes"].parse::<usize>().unwrap() >= 20,
        "brick_wall graph should be loaded"
    );
    assert_eq!(fields.get("dirty").map(String::as_str), Some("false"));
    assert_real_ui_screenshot(&shot, 1280, 800);
    let _ = std::fs::remove_file(&shot);
}

#[test]
fn window_builds_graph_edits_parameter_and_renders_frames() {
    if !have_display() {
        return;
    }
    let shot = temp_out("editor-node-edit");
    let stdout = run_automated(&[
        "--preset",
        "brick_wall",
        "--view",
        "edit",
        "--size",
        "1280x800",
        "--screenshot",
        shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("edit"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    // Graph build: brick_wall has 21 nodes / 29 connections; the edit view adds a
    // uniform node and connects it to material.roughness, replacing that input's
    // existing connection, so the connection count stays 29.
    assert_eq!(fields.get("nodes").map(String::as_str), Some("22"));
    assert_eq!(fields.get("connections").map(String::as_str), Some("29"));
    assert_eq!(fields.get("selected").map(String::as_str), Some("uniform"));
    assert_eq!(
        fields.get("edited").map(String::as_str),
        Some("uniform.value=0.42")
    );
    assert_eq!(fields.get("dirty").map(String::as_str), Some("true"));
    // History: add + connect + edit param; undo and redo were exercised in setup.
    assert_eq!(fields.get("undo_depth").map(String::as_str), Some("3"));
    assert_eq!(fields.get("redo_depth").map(String::as_str), Some("0"));
    assert!(
        fields["frames"].parse::<u32>().unwrap() >= 8,
        "must render several frames before the screenshot"
    );
    assert_real_ui_screenshot(&shot, 1280, 800);
    let _ = std::fs::remove_file(&shot);
}

#[test]
fn window_shows_export_dialog_and_error_list() {
    if !have_display() {
        return;
    }
    let export_shot = temp_out("editor-export");
    let stdout = run_automated(&[
        "--preset",
        "brick_wall",
        "--view",
        "export",
        "--size",
        "1280x800",
        "--screenshot",
        export_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("export"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_real_ui_screenshot(&export_shot, 1280, 800);
    let _ = std::fs::remove_file(&export_shot);

    // The export view must keep an explicitly chosen preset (engine_trim) instead of
    // falling back to brick_wall.
    let panel_shot = temp_out("editor-export-panel");
    let stdout = run_automated(&[
        "--preset",
        "engine_trim",
        "--view",
        "export",
        "--size",
        "1280x800",
        "--screenshot",
        panel_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("export"));
    assert_eq!(
        fields.get("project").map(String::as_str),
        Some("Engine Trim")
    );
    assert_real_ui_screenshot(&panel_shot, 1280, 800);
    let _ = std::fs::remove_file(&panel_shot);

    let errors_shot = temp_out("editor-errors");
    let stdout = run_automated(&[
        "--preset",
        "starter",
        "--view",
        "errors",
        "--size",
        "1280x800",
        "--screenshot",
        errors_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("errors"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("false"));
    assert_eq!(fields.get("errors").map(String::as_str), Some("1"));
    // The error list located the missing material.roughness input on the node.
    assert_eq!(fields.get("selected").map(String::as_str), Some("material"));
    assert_real_ui_screenshot(&errors_shot, 1280, 800);
    let _ = std::fs::remove_file(&errors_shot);
}

#[test]
fn window_renders_light_dark_appearance_and_settings() {
    if !have_display() {
        return;
    }
    let mut means = Vec::new();
    for (mode, expected_theme) in [("light", "light"), ("dark", "dark")] {
        let shot = temp_out(&format!("editor-theme-{mode}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "open",
            "--theme",
            mode,
            "--size",
            "1280x800",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("open"));
        assert_eq!(
            fields.get("theme").map(String::as_str),
            Some(expected_theme)
        );
        assert_eq!(
            fields.get("settings_theme").map(String::as_str),
            Some(expected_theme)
        );
        assert_real_ui_screenshot(&shot, 1280, 800);
        let (_, _, pixels) = read_png(&shot);
        let step = (pixels.len() / 8192).max(3);
        let mut sum = 0u64;
        let mut n = 0u64;
        let mut i = 0;
        while i + 2 < pixels.len() {
            sum += pixels[i] as u64 + pixels[i + 1] as u64 + pixels[i + 2] as u64;
            n += 3;
            i += step;
        }
        means.push(sum as f64 / n as f64);
        let _ = std::fs::remove_file(&shot);
    }
    assert!(
        means[0] > means[1] + 40.0,
        "light theme should be clearly brighter than dark theme: {means:?}"
    );

    let settings_shot = temp_out("editor-settings-view");
    let stdout = run_automated(&[
        "--preset",
        "starter",
        "--view",
        "settings",
        "--theme",
        "light",
        "--size",
        "1280x800",
        "--screenshot",
        settings_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("settings"));
    assert_eq!(fields.get("theme").map(String::as_str), Some("light"));
    assert_real_ui_screenshot(&settings_shot, 1280, 800);
    let _ = std::fs::remove_file(&settings_shot);
}

#[test]
fn window_runs_fixed_frames_without_screenshot() {
    if !have_display() {
        return;
    }
    let stdout = run_automated(&[
        "--preset", "starter", "--view", "edit", "--frames", "120", "--size", "960x640",
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("screenshot").map(String::as_str), Some("-"));
    assert!(fields["frames"].parse::<u32>().unwrap() >= 120);
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
}

#[test]
fn window_shows_layers_panel_and_post_node() {
    if !have_display() {
        return;
    }
    let layers_shot = temp_out("editor-layers");
    let stdout = run_automated(&[
        "--preset",
        "painted_metal",
        "--view",
        "layers",
        "--size",
        "1280x800",
        "--screenshot",
        layers_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("layers"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_eq!(fields.get("layers").map(String::as_str), Some("2"));
    assert_eq!(
        fields.get("selected_layer").map(String::as_str),
        Some("grime")
    );
    assert_eq!(
        fields.get("selected").map(String::as_str),
        Some("grime_material")
    );
    assert_real_ui_screenshot(&layers_shot, 1280, 800);
    let _ = std::fs::remove_file(&layers_shot);

    let post_shot = temp_out("editor-post");
    let stdout = run_automated(&[
        "--preset",
        "painted_metal",
        "--view",
        "post",
        "--size",
        "1280x800",
        "--screenshot",
        post_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("post"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_eq!(fields.get("selected").map(String::as_str), Some("base_ao"));
    assert_real_ui_screenshot(&post_shot, 1280, 800);
    let _ = std::fs::remove_file(&post_shot);
}

#[test]
fn window_shows_groups_and_plugins_views() {
    if !have_display() {
        return;
    }
    let groups_shot = temp_out("editor-groups-view");
    let stdout = run_automated(&[
        "--preset",
        "terrain_material",
        "--view",
        "groups",
        "--size",
        "1280x800",
        "--screenshot",
        groups_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("groups"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_eq!(fields.get("groups").map(String::as_str), Some("1"));
    assert_eq!(
        fields.get("selected").map(String::as_str),
        Some("lower_stone")
    );
    assert_real_ui_screenshot(&groups_shot, 1280, 800);
    let _ = std::fs::remove_file(&groups_shot);

    let plugins_shot = temp_out("editor-plugins-view");
    let stdout = run_automated(&[
        "--preset",
        "terrain_material",
        "--view",
        "plugins",
        "--size",
        "1280x800",
        "--screenshot",
        plugins_shot.to_str().unwrap(),
    ]);
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("plugins"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_eq!(fields.get("plugins").map(String::as_str), Some("1"));
    assert_eq!(fields.get("plugin_issues").map(String::as_str), Some("0"));
    assert_real_ui_screenshot(&plugins_shot, 1280, 800);
    let _ = std::fs::remove_file(&plugins_shot);
}

#[test]
fn window_shows_library_and_batch_views() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let library_source = root.join("examples/library");
    let library_dir = root.join("target/editor-library-cache");
    let batch_file = root.join("examples/batch/jobs.json");
    let envs = [
        (
            "GLAZE_LIBRARY_SOURCE",
            library_source.to_string_lossy().to_string(),
        ),
        (
            "GLAZE_LIBRARY_DIR",
            library_dir.to_string_lossy().to_string(),
        ),
        ("GLAZE_BATCH_FILE", batch_file.to_string_lossy().to_string()),
    ];

    let library_shot = temp_out("editor-library-view");
    let stdout = run_automated_env(
        &[
            "--preset",
            "terrain_material",
            "--view",
            "library",
            "--size",
            "1280x800",
            "--screenshot",
            library_shot.to_str().unwrap(),
        ],
        &envs,
    );
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("library"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert!(
        fields
            .get("library_entries")
            .and_then(|v| v.parse::<usize>().ok())
            .unwrap_or(0)
            > 0,
        "library entries should be indexed: {:?}",
        fields.get("library_entries")
    );
    assert_real_ui_screenshot(&library_shot, 1280, 800);
    let _ = std::fs::remove_file(&library_shot);

    let batch_shot = temp_out("editor-batch-view");
    let stdout = run_automated_env(
        &[
            "--preset",
            "brick_wall",
            "--view",
            "batch",
            "--size",
            "1280x800",
            "--screenshot",
            batch_shot.to_str().unwrap(),
        ],
        &envs,
    );
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("batch"));
    assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
    assert_eq!(fields.get("batch_jobs").map(String::as_str), Some("3"));
    assert_real_ui_screenshot(&batch_shot, 1280, 800);
    let _ = std::fs::remove_file(&batch_shot);
}

#[test]
fn window_shows_v200_packs_queue_and_nested_groups_views() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = root.join("target/editor-packs-v200");
    let _ = std::fs::remove_dir_all(&lib);
    let queue_file = root.join("examples/queue/jobs.json");
    let envs = [
        ("GLAZE_LIBRARY_DIR", lib.to_string_lossy().to_string()),
        ("GLAZE_QUEUE_FILE", queue_file.to_string_lossy().to_string()),
    ];

    let packs_shot = temp_out("v200-packs");
    let stdout = run_automated_env(
        &[
            "--preset",
            "brick_wall",
            "--view",
            "packs",
            "--theme",
            "dark",
            "--size",
            "1280x800",
            "--screenshot",
            packs_shot.to_str().unwrap(),
        ],
        &envs,
    );
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("packs"));
    assert_eq!(fields.get("theme").map(String::as_str), Some("dark"));
    assert_eq!(fields.get("plugin_issues").map(String::as_str), Some("0"));
    assert_eq!(
        fields.get("plugins").map(String::as_str),
        Some("1"),
        "bundled starter pack plugin loads into the registry"
    );
    assert_real_ui_screenshot(&packs_shot, 1280, 800);
    let _ = std::fs::remove_file(&packs_shot);

    let queue_shot = temp_out("v200-queue");
    let stdout = run_automated_env(
        &[
            "--preset",
            "brick_wall",
            "--view",
            "queue",
            "--theme",
            "light",
            "--size",
            "1280x800",
            "--screenshot",
            queue_shot.to_str().unwrap(),
        ],
        &envs,
    );
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_real_ui_screenshot(&queue_shot, 1280, 800);
    let _ = std::fs::remove_file(&queue_shot);

    let groups_shot = temp_out("v200-groups");
    let stdout = run_automated_env(
        &[
            "--preset",
            "terrain_material",
            "--view",
            "groups",
            "--size",
            "1280x800",
            "--screenshot",
            groups_shot.to_str().unwrap(),
        ],
        &envs,
    );
    let fields = smoke_line(&stdout);
    assert_eq!(fields.get("view").map(String::as_str), Some("groups"));
    assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
    assert_eq!(fields.get("groups").map(String::as_str), Some("1"));
    assert_real_ui_screenshot(&groups_shot, 1280, 800);
    let _ = std::fs::remove_file(&groups_shot);
    let _ = std::fs::remove_dir_all(&lib);
}

#[test]
fn window_shows_v210_pack_verify_and_queue_workers_in_both_themes() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-v210-ui-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let lib = work.join("lib");
    let qdir = work.join("queue");
    std::fs::create_dir_all(qdir.join("docs")).unwrap();
    std::fs::copy(
        root.join("examples/materials/marble.glaze"),
        qdir.join("docs/marble.glaze"),
    )
    .unwrap();
    let jobs: Vec<String> = (1..=4)
        .map(|i| {
            format!(
                r#"{{"id":"job{i}","document":"docs/marble.glaze","out":"out/job{i}","target":"generic","format":"png8","size":64,"maps":["basecolor","normal"]}}"#
            )
        })
        .collect();
    let queue_file = qdir.join("jobs.json");
    std::fs::write(
        &queue_file,
        format!(
            r#"{{"format":"glaze-queue","version":1,"jobs":[{}]}}"#,
            jobs.join(",")
        ),
    )
    .unwrap();
    glaze_core::packs::install_pack(&root.join("examples/packs/studio"), &lib).unwrap();
    let summary = glaze_core::queue_dist::run_queue_distributed_local(
        &queue_file,
        None,
        false,
        None,
        None,
        2,
    )
    .unwrap();
    assert_eq!(summary.ok, 4);
    assert_eq!(summary.workers.len(), 2);
    assert_eq!(summary.tiles_done, 16);
    let envs = [
        ("GLAZE_LIBRARY_DIR", lib.to_string_lossy().to_string()),
        ("GLAZE_QUEUE_FILE", queue_file.to_string_lossy().to_string()),
    ];
    for theme in ["dark", "light"] {
        for view in ["packs", "queue"] {
            let shot = temp_out(&format!("v210-{view}-{theme}"));
            let stdout = run_automated_env(
                &[
                    "--preset",
                    "brick_wall",
                    "--view",
                    view,
                    "--theme",
                    theme,
                    "--size",
                    "1280x800",
                    "--screenshot",
                    shot.to_str().unwrap(),
                ],
                &envs,
            );
            let fields = smoke_line(&stdout);
            assert_eq!(fields.get("view").map(String::as_str), Some(view));
            assert_eq!(fields.get("theme").map(String::as_str), Some(theme));
            assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
            assert_eq!(fields.get("plugin_issues").map(String::as_str), Some("0"));
            assert_real_ui_screenshot(&shot, 1280, 800);
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn window_shows_v220_script_volume_and_iterate_in_both_themes() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lib = std::env::temp_dir().join(format!("glaze-v220-ui-lib-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&lib);
    let envs = [("GLAZE_LIBRARY_DIR", lib.to_string_lossy().to_string())];
    let cases = [
        (
            "script",
            "examples/materials/v220_scripted_cells.glaze",
            None,
        ),
        (
            "iterate",
            "examples/materials/v220_scripted_cells.glaze",
            None,
        ),
        (
            "volume",
            "examples/materials/v220_volumetric.glaze",
            Some("160"),
        ),
    ];
    for theme in ["dark", "light"] {
        for (view, material, frames) in cases {
            let shot = temp_out(&format!("v220-{view}-{theme}"));
            let open = root.join(material);
            let mut args: Vec<&str> = vec![
                "--open",
                open.to_str().unwrap(),
                "--view",
                view,
                "--theme",
                theme,
                "--size",
                "1280x800",
            ];
            if let Some(frames) = frames {
                args.extend(["--frames", frames]);
            }
            args.extend(["--screenshot", shot.to_str().unwrap()]);
            let stdout = run_automated_env(&args, &envs);
            let fields = smoke_line(&stdout);
            assert_eq!(fields.get("view").map(String::as_str), Some(view));
            assert_eq!(fields.get("theme").map(String::as_str), Some(theme));
            assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
            assert_eq!(fields.get("errors").map(String::as_str), Some("0"));
            assert_eq!(fields.get("plugin_issues").map(String::as_str), Some("0"));
            assert_eq!(
                fields.get("screenshot").map(String::as_str),
                Some(shot.to_string_lossy().as_ref())
            );
            assert_real_ui_screenshot(&shot, 1280, 800);
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&lib);
}

#[test]
fn window_shows_v220_pixel_script_error_in_panel_and_node() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-v220-bad-script-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let source = std::fs::read_to_string(root.join("examples/materials/v220_scripted_cells.glaze"))
        .expect("read v220 scripted cells example");
    let good = "let n = sample_a(1, 0); return clamp(in_a * 0.65 + n * 0.35, 0, 1);";
    assert!(source.contains(good), "example script changed");
    let bad = work.join("bad_script.glaze");
    std::fs::write(&bad, source.replace(good, "return missing_syntax(")).unwrap();
    let envs = [(
        "GLAZE_LIBRARY_DIR",
        work.join("lib").to_string_lossy().to_string(),
    )];
    for view in ["script", "edit"] {
        let shot = temp_out(&format!("v220-bad-script-{view}"));
        let stdout = run_automated_env(
            &[
                "--open",
                bad.to_str().unwrap(),
                "--view",
                view,
                "--theme",
                "dark",
                "--size",
                "1280x800",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &envs,
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("valid").map(String::as_str), Some("false"));
        let errors: usize = fields
            .get("errors")
            .and_then(|v| v.parse().ok())
            .expect("errors count");
        assert!(
            errors >= 1,
            "bad pixel script must report an error: {stdout}"
        );
        if view == "script" {
            assert_eq!(fields.get("selected").map(String::as_str), Some("script"));
        }
        assert_eq!(
            fields.get("screenshot").map(String::as_str),
            Some(shot.to_string_lossy().as_ref())
        );
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);
    }
    let _ = std::fs::remove_dir_all(&work);
}

fn showcase_or_temp(name: &str) -> (PathBuf, bool) {
    if std::env::var_os("GLAZE_WRITE_SHOWCASE").is_some() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/screenshots");
        std::fs::create_dir_all(&dir).unwrap();
        (dir.join(format!("{name}.png")), true)
    } else {
        (temp_out(name), false)
    }
}

#[test]
fn window_shows_v230_filters_mesh_ao_export_presets_and_queue_hardening() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let filters_example = root.join("examples/materials/v230_filters.glaze");
    let mesh_example = root.join("examples/materials/v230_mesh_bake.glaze");
    let queue_file = root.join("examples/queue/jobs.json");
    for theme in ["dark", "light"] {
        // Designer filters panel.
        let (shot, keep) = showcase_or_temp(&format!("filters-{theme}"));
        let mut args: Vec<String> = Vec::new();
        if filters_example.is_file() {
            args.push("--open".into());
            args.push(filters_example.to_string_lossy().to_string());
        } else {
            args.push("--preset".into());
            args.push("brick_wall".into());
        }
        for extra in [
            "--view",
            "filters",
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "30",
            "--screenshot",
            shot.to_str().unwrap(),
        ] {
            args.push(extra.to_string());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let stdout = run_automated(&refs);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("filters"));
        assert_eq!(fields.get("theme").map(String::as_str), Some(theme));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // Mesh AO bake panel with the imported OBJ and baked AO in the 3D viewport.
        let (shot, keep) = showcase_or_temp(&format!("meshao-{theme}"));
        let mut args: Vec<String> = Vec::new();
        if mesh_example.is_file() {
            args.push("--open".into());
            args.push(mesh_example.to_string_lossy().to_string());
        } else {
            args.push("--preset".into());
            args.push("brick_wall".into());
        }
        for extra in [
            "--view",
            "meshao",
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "30",
            "--screenshot",
            shot.to_str().unwrap(),
        ] {
            args.push(extra.to_string());
        }
        let refs: Vec<&str> = args.iter().map(|s| s.as_str()).collect();
        let stdout = run_automated(&refs);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("meshao"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // Export panel with v2.3.0 engine preset outputs, packing, flip and mesh toggle.
        let (shot, keep) = showcase_or_temp(&format!("export-presets-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "export",
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("export"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // Queue panel with priority, heartbeat/stale timeout, drain and encryption note.
        let (shot, keep) = showcase_or_temp(&format!("queue-hardening-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "queue",
            "--queue-file",
            queue_file.to_str().unwrap(),
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
}

#[test]
fn window_shows_v240_bake_and_queue_auth() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let queue_file = root.join("examples/queue/jobs.json");
    for theme in ["dark", "light"] {
        // v2.4.0 bake panel with presets, preview and real byte/time report.
        let (shot, keep) = showcase_or_temp(&format!("bake-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "bake",
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("bake"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.4.0 queue panel with shared secret, auth token and retry/backoff fields.
        let (shot, keep) = showcase_or_temp(&format!("queue-auth-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "queue",
            "--queue-file",
            queue_file.to_str().unwrap(),
            "--theme",
            theme,
            "--size",
            "1280x800",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
}

#[test]
fn window_shows_v250_image_pack_and_meshbake() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let image_project = root.join("examples/materials/v250_image_input.glaze");
    for theme in ["dark", "light"] {
        // v2.5.0 image input panel (PNG/TIFF/EXR, colour space, wrap, preview).
        let (shot, keep) = showcase_or_temp(&format!("image-{theme}"));
        let stdout = run_automated(&[
            "--open",
            image_project.to_str().unwrap(),
            "--view",
            "image",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("image"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.5.0 channel pack panel with RGBA sources, invert and bit depth.
        let (shot, keep) = showcase_or_temp(&format!("channel-pack-{theme}"));
        let stdout = run_automated(&[
            "--open",
            root.join("examples/materials/v250_channel_pack.glaze")
                .to_str()
                .unwrap(),
            "--view",
            "channel-pack",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("channel-pack"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.5.0 bake-to-mesh-UVs panel with coverage report.
        let (shot, keep) = showcase_or_temp(&format!("meshbake-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "meshbake",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("meshbake"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
}

#[test]
fn window_shows_v260_plugin_packs_and_relative_image() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-app-v260-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    let lib = work.join("library");
    // Install the studio pack into the library and record its source and version,
    // the same way `glaze plugins pack-import` does.
    fn copy_dir(from: &Path, to: &Path) {
        std::fs::create_dir_all(to).unwrap();
        for entry in std::fs::read_dir(from).unwrap() {
            let entry = entry.unwrap();
            let src = entry.path();
            let dst = to.join(entry.file_name());
            if src.is_dir() {
                copy_dir(&src, &dst);
            } else {
                std::fs::copy(&src, &dst).unwrap();
            }
        }
    }
    let studio = root.join("examples/packs/studio");
    let pack_dir = lib.join("packs/studio");
    copy_dir(&studio, &pack_dir);
    let source = std::fs::canonicalize(&studio)
        .unwrap_or_else(|_| studio.clone())
        .display()
        .to_string();
    let state = serde_json::json!({
        "disabled": [],
        "sources": {"studio": source},
        "versions": {"studio": "1.0.0"}
    });
    std::fs::write(
        lib.join("pack-state.json"),
        serde_json::to_string_pretty(&state).unwrap(),
    )
    .unwrap();

    // Shipped example with an image path relative to the project file
    // (../textures/v250_pattern.png next to examples/materials).
    let project_path = root.join("examples/materials/v260_image_relative.glaze");

    for theme in ["dark", "light"] {
        // v2.6.0 Plugins panel with the plugin pack registry section.
        let (shot, keep) = showcase_or_temp(&format!("plugins-packs-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "painted_metal",
            "--view",
            "plugins",
            "--library-dir",
            lib.to_str().unwrap(),
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("plugins"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_eq!(fields.get("packs").map(String::as_str), Some("1"));
        assert_eq!(fields.get("plugin_pack_skips").map(String::as_str), Some("0"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.6.0 Image panel with a project-relative image path.
        let (shot, keep) = showcase_or_temp(&format!("image-relative-{theme}"));
        let stdout = run_automated(&[
            "--open",
            project_path.to_str().unwrap(),
            "--view",
            "image",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("image"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_eq!(fields.get("preview").map(String::as_str), Some("lit+tiled"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn app_view_parses_v250_views() {
    assert_eq!(glaze_app::AppView::parse("image"), Some(glaze_app::AppView::ImageInput));
    assert_eq!(glaze_app::AppView::parse("image-input"), Some(glaze_app::AppView::ImageInput));
    assert_eq!(glaze_app::AppView::ImageInput.as_str(), "image");
    assert_eq!(glaze_app::AppView::parse("channel-pack"), Some(glaze_app::AppView::ChannelPack));
    assert_eq!(glaze_app::AppView::ChannelPack.as_str(), "channel-pack");
    assert_eq!(glaze_app::AppView::parse("meshbake"), Some(glaze_app::AppView::MeshBake));
    assert_eq!(glaze_app::AppView::parse("mesh-ao"), Some(glaze_app::AppView::MeshAo));
    assert_eq!(glaze_app::AppView::MeshBake.as_str(), "meshbake");
}

#[test]
fn window_shows_v270_batch_resume_logs_image_help_and_memory_settings() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-app-v270-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let logs = work.join("batch-logs");
    let project_path = root.join("examples/materials/v260_image_relative.glaze");
    for theme in ["dark", "light"] {
        // v2.7.0 Batch panel with Resume finished jobs and a custom log folder.
        let (shot, keep) = showcase_or_temp(&format!("batch-resume-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "brick_wall",
            "--view",
            "batch",
            "--batch-resume",
            "--batch-log-dir",
            logs.to_str().unwrap(),
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("batch"));
        assert_eq!(fields.get("batch_jobs").map(String::as_str), Some("3"));
        assert_eq!(fields.get("batch_resume").map(String::as_str), Some("true"));
        assert_eq!(fields.get("batch_write_logs").map(String::as_str), Some("true"));
        assert_eq!(
            fields.get("batch_log_dir").map(String::as_str),
            Some(logs.display().to_string().as_str())
        );
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.7.0 Image panel details box with the corrected relative-path help.
        let (shot, keep) = showcase_or_temp(&format!("image-help-{theme}"));
        let stdout = run_automated(&[
            "--open",
            project_path.to_str().unwrap(),
            "--view",
            "image",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("image"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.7.0 Settings panel with the memory-aware evaluation report section.
        let (shot, keep) = showcase_or_temp(&format!("settings-memory-{theme}"));
        let stdout = run_automated(&[
            "--preset",
            "painted_metal",
            "--view",
            "settings",
            "--theme",
            theme,
            "--size",
            "1440x900",
            "--frames",
            "20",
            "--screenshot",
            shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("settings"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn window_shows_v280_settings_cache_and_queue_resume() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-app-v280-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let cache = work.join("image-cache");
    let logs = work.join("queue-logs");
    // Populate one real cache entry so the Settings panel shows a non-zero size.
    let source = root.join("examples/renders/brick_wall/metallic.png");
    let loaded = glaze_core::image_input::load_image_file(&source).unwrap();
    let hash = glaze_core::image_cache::sha256_file_hex(&source).unwrap();
    let cache_config = glaze_core::image_cache::ImageCacheConfig {
        dir: cache.clone(),
        max_bytes: 64 * 1024 * 1024,
    };
    assert!(glaze_core::image_cache::store_cached_image(&hash, &loaded, &cache_config).unwrap());
    let cache_env = [("GLAZE_IMAGE_CACHE_DIR", cache.display().to_string())];

    // A real queue run writes <stem>.state.json so the Queue panel has a resume plan.
    let queue_file = work.join("queue.json");
    let out = work.join("queue-out");
    let project = root.join("examples/materials/brick_wall.glaze");
    std::fs::write(
        &queue_file,
        serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "brick",
                "document": project.display().to_string(),
                "out": out.display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64
            }]
        })
        .to_string(),
    )
    .unwrap();
    glaze_core::queue::run_queue_file(&queue_file, None, false, None, None).unwrap();
    let empty_queue_file = work.join("queue-empty.json");
    std::fs::write(
        &empty_queue_file,
        serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "brick2",
                "document": project.display().to_string(),
                "out": out.display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64
            }]
        })
        .to_string(),
    )
    .unwrap();

    for theme in ["dark", "light"] {
        // v2.8.0 Settings panel with the image decode cache size and Clear cache action.
        let (shot, keep) = showcase_or_temp(&format!("settings-cache-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset",
                "painted_metal",
                "--view",
                "settings",
                "--settings-cache",
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &cache_env,
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("settings"));
        assert_eq!(fields.get("cache_files").map(String::as_str), Some("1"));
        assert!(fields.get("cache_bytes").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) > 0);
        assert_eq!(fields.get("cache_dir").map(String::as_str), Some(cache.display().to_string().as_str()));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.8.0 Queue panel: resume plan exists, resolved log folder, Resume on.
        let (shot, keep) = showcase_or_temp(&format!("queue-resume-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset",
                "brick_wall",
                "--view",
                "queue",
                "--queue-file",
                queue_file.to_str().unwrap(),
                "--queue-resume",
                "--queue-summary",
                "--queue-log-dir",
                logs.to_str().unwrap(),
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &cache_env,
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("queue_resume").map(String::as_str), Some("true"));
        assert_eq!(fields.get("queue_resume_plan").map(String::as_str), Some("true"));
        assert_eq!(fields.get("queue_log_dir").map(String::as_str), Some(logs.display().to_string().as_str()));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.8.0 Queue panel: Resume on with no previous plan yet, default log folder resolved.
        let (shot, keep) = showcase_or_temp(&format!("queue-resume-default-{theme}"));
        let default_logs = batch_default_log_dir(&empty_queue_file);
        let stdout = run_automated_env(
            &[
                "--preset",
                "brick_wall",
                "--view",
                "queue",
                "--queue-file",
                empty_queue_file.to_str().unwrap(),
                "--queue-resume",
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &cache_env,
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("queue_resume").map(String::as_str), Some("true"));
        assert_eq!(fields.get("queue_resume_plan").map(String::as_str), Some("false"));
        assert_eq!(fields.get("queue_log_dir").map(String::as_str), Some(default_logs.display().to_string().as_str()));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

fn window_shows_v290_spill_settings_and_queue_logs() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-app-v290-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let spill = work.join("spill-root");
    let logs = work.join("queue-logs");
    let project = root.join("examples/materials/brick_wall.glaze");
    let queue_file = work.join("queue.json");
    let out = work.join("queue-out");
    std::fs::write(
        &queue_file,
        serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "brick",
                "document": project.display().to_string(),
                "out": out.display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64
            }]
        })
        .to_string(),
    )
    .unwrap();
    let default_queue_file = work.join("queue-default.json");
    std::fs::write(
        &default_queue_file,
        serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{
                "id": "brick_default",
                "document": project.display().to_string(),
                "out": out.display().to_string(),
                "target": "generic",
                "format": "png8",
                "size": 64
            }]
        })
        .to_string(),
    )
    .unwrap();
    // Run once with a custom log folder and once with the default batch-logs folder.
    glaze_core::queue::run_queue_file_with_options(
        &queue_file,
        None,
        false,
        None,
        None,
        &glaze_core::queue::QueueRunOptions {
            log_dir: Some(logs.clone()),
        },
    )
    .unwrap();
    glaze_core::queue::set_queue_log_dir_override(None);
    glaze_core::queue::run_queue_file(&default_queue_file, None, false, None, None).unwrap();
    assert!(work.join("batch-logs").join("brick_default.log").is_file());
    let default_logs = batch_default_log_dir(&default_queue_file);

    for theme in ["dark", "light"] {
        // v2.9.0 Settings panel: configurable spill folder, Active root and spill stats.
        let (shot, keep) = showcase_or_temp(&format!("settings-spill-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset",
                "painted_metal",
                "--view",
                "settings",
                "--settings-spill",
                "--spill-dir",
                spill.to_str().unwrap(),
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("settings"));
        assert_eq!(
            fields.get("spill_dir").map(String::as_str),
            Some(spill.display().to_string().as_str())
        );
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.9.0 Queue panel: written log path per job and memory report in the summary.
        let (shot, keep) = showcase_or_temp(&format!("queue-logs-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset",
                "brick_wall",
                "--view",
                "queue",
                "--queue-file",
                queue_file.to_str().unwrap(),
                "--queue-resume",
                "--queue-log-dir",
                logs.to_str().unwrap(),
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("queue_log_dir").map(String::as_str), Some(logs.display().to_string().as_str()));
        assert_eq!(fields.get("queue_logs_written").map(String::as_str), Some("1"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v2.9.0 Queue panel: Default log folder resolves to batch-logs and logs land there.
        let (shot, keep) = showcase_or_temp(&format!("queue-logs-default-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset",
                "brick_wall",
                "--view",
                "queue",
                "--queue-file",
                default_queue_file.to_str().unwrap(),
                "--queue-resume",
                "--queue-summary",
                "--theme",
                theme,
                "--size",
                "1440x900",
                "--frames",
                "20",
                "--screenshot",
                shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("queue_log_dir").map(String::as_str), Some(default_logs.display().to_string().as_str()));
        assert_eq!(fields.get("queue_logs_written").map(String::as_str), Some("1"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn window_shows_v300_threads_and_incremental_cache() {
    if !have_display() {
        return;
    }
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let work = std::env::temp_dir().join(format!("glaze-app-v300-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).unwrap();
    let cache_dir = work.join("inc-cache");
    let spill_dir = work.join("spill");
    let settings = work.join("settings.json");
    let batch_logs = work.join("batch-logs");
    let queue_logs = work.join("queue-logs");
    let cache_s = cache_dir.to_string_lossy().to_string();
    let spill_s = spill_dir.to_string_lossy().to_string();
    let settings_s = settings.to_string_lossy().to_string();
    let logs_s = batch_logs.to_string_lossy().to_string();
    let qlogs_s = queue_logs.to_string_lossy().to_string();
    let envs = [
        ("GLAZE_INCREMENTAL_CACHE_DIR", cache_s.as_str()),
        ("GLAZE_INCREMENTAL_CACHE_MAX_MB", "64"),
        ("GLAZE_SPILL_DIR", spill_s.as_str()),
        ("GLAZE_SETTINGS_PATH", settings_s.as_str()),
    ];
    for (k, v) in envs {
        std::env::set_var(k, v);
    }

    // Real data: run a real batch and a real queue into the cache first.
    let project = root.join("examples/materials/painted_metal.glaze");
    let manifest = work.join("jobs.json");
    std::fs::write(
        &manifest,
        serde_json::to_string_pretty(&serde_json::json!({
            "jobs": [
                {"id": "v300_batch_a", "project": project.display().to_string(), "out": work.join("batch-out/a").display().to_string(), "target": "generic", "format": "png8", "size": 64, "maps": ["basecolor", "normal"]},
                {"id": "v300_batch_b", "project": project.display().to_string(), "out": work.join("batch-out/b").display().to_string(), "target": "unity", "format": "png8", "size": 64, "maps": ["basecolor", "orm"]}
            ]
        }))
        .unwrap(),
    )
    .unwrap();
    glaze_core::eval::set_threads_override(Some(2));
    let batch_opts = glaze_core::batch::BatchRunOptions {
        resume: false,
        log_dir: Some(batch_logs.clone()),
        progress: None,
        report_path: None,
    };
    let _ = glaze_core::batch::run_batch_file_with_options(&manifest, 1, None, &batch_opts).unwrap();
    let _ = glaze_core::batch::run_batch_file_with_options(&manifest, 1, None, &batch_opts).unwrap();

    let queue = work.join("queue.json");
    std::fs::write(
        &queue,
        serde_json::to_string_pretty(&serde_json::json!({
            "format": "glaze-queue",
            "version": 1,
            "jobs": [{"id": "v300_queue", "document": project.display().to_string(), "out": work.join("queue-out").display().to_string(), "target": "generic", "format": "png8", "size": 80, "maps": ["basecolor"]}]
        }))
        .unwrap(),
    )
    .unwrap();
    let queue_opts = glaze_core::queue::QueueRunOptions {
        log_dir: Some(queue_logs.clone()),
    };
    let _ = glaze_core::queue::run_queue_file_with_options(&queue, None, false, None, None, &queue_opts).unwrap();
    let _ = glaze_core::queue::run_queue_file_with_options(&queue, None, false, None, None, &queue_opts).unwrap();

    for theme in ["dark", "light"] {
        // v3.0.0 Settings: thread picker with Default, incremental cache size, Clear cache and hit/miss readout.
        let (shot, keep) = showcase_or_temp(&format!("settings-threads-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset", "painted_metal", "--view", "settings", "--settings-threads",
                "--threads", "2", "--spill-dir", &spill_s, "--theme", theme,
                "--size", "1440x900", "--frames", "30", "--screenshot", shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("settings"));
        assert_eq!(fields.get("threads_used").map(String::as_str), Some("2"));
        assert_eq!(fields.get("settings_threads").map(String::as_str), Some("2"));
        assert_eq!(fields.get("inc_cache_dir").map(String::as_str), Some(cache_s.as_str()));
        assert!(fields["inc_cache_files"].parse::<u64>().unwrap() > 0, "settings must show real cache files");
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v3.0.0 Batch panel: per-job threads used and cache reuse from the real report.
        let (shot, keep) = showcase_or_temp(&format!("batch-threads-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset", "brick_wall", "--view", "batch", "--jobs-file", manifest.to_str().unwrap(),
                "--batch-log-dir", &logs_s, "--threads", "2", "--theme", theme,
                "--size", "1440x900", "--frames", "20", "--screenshot", shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("batch"));
        assert_eq!(fields.get("batch_jobs").map(String::as_str), Some("2"));
        assert_eq!(fields.get("batch_report_jobs").map(String::as_str), Some("2"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }

        // v3.0.0 Queue panel summary: per-job threads used and cache reuse.
        let (shot, keep) = showcase_or_temp(&format!("queue-threads-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset", "brick_wall", "--view", "queue", "--queue-file", queue.to_str().unwrap(),
                "--queue-resume", "--queue-summary", "--queue-log-dir", &qlogs_s, "--threads", "2",
                "--theme", theme, "--size", "1440x900", "--frames", "20", "--screenshot", shot.to_str().unwrap(),
            ],
            &[],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("queue_summary_jobs").map(String::as_str), Some("1"));
        assert_eq!(fields.get("queue_logs_written").map(String::as_str), Some("1"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        if !keep {
            let _ = std::fs::remove_file(&shot);
        }
    }
    glaze_core::eval::set_threads_override(None);
    for (k, _) in envs {
        std::env::remove_var(k);
    }
    let _ = std::fs::remove_dir_all(&work);
}

#[test]
fn window_shows_v320_design_panel_states_insert_and_replace() {
    if !have_display() {
        return;
    }
    for theme in ["dark", "light"] {
        // Empty state: no prompt yet.
        let (shot, keep) = showcase_or_temp(&format!("design-empty-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "empty",
            "--theme", theme, "--size", "1280x800", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("view").map(String::as_str), Some("design"));
        assert_eq!(fields.get("design_state").map(String::as_str), Some("empty"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Loading state with the prompt prefilled.
        let (shot, keep) = showcase_or_temp(&format!("design-loading-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "loading",
            "--design-prompt", "rusty iron plate", "--theme", theme, "--size", "1280x800",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("loading"));
        assert_eq!(fields.get("design_prompt").map(String::as_str), Some("rusty iron plate"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Error state: an empty prompt is a real engine error.
        let (shot, keep) = showcase_or_temp(&format!("design-error-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "error",
            "--theme", theme, "--size", "1280x800", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("error"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Done state: three variants with real CPU-rendered swatches.
        let (shot, keep) = showcase_or_temp(&format!("design-done-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "done",
            "--design-prompt", "rusty iron plate", "--theme", theme, "--size", "1280x800",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_recipe").map(String::as_str), Some("iron"));
        assert_eq!(fields.get("design_variants").map(String::as_str), Some("3"));
        assert_eq!(fields.get("design_matched").map(String::as_str), Some("true"));
        assert_eq!(fields.get("design_thumbnails").map(String::as_str), Some("3"));
        assert_eq!(fields.get("project").map(String::as_str), Some("Brick Wall"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Fallback state: unknown prompt is stated and still builds a valid graph.
        let (shot, keep) = showcase_or_temp(&format!("design-fallback-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "fallback",
            "--design-prompt", "blorptastic surface", "--theme", theme, "--size", "1280x800",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_matched").map(String::as_str), Some("false"));
        assert_eq!(fields.get("design_variants").map(String::as_str), Some("3"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Insert as new project: one undo step, project name becomes the variant.
        let (shot, keep) = showcase_or_temp(&format!("design-inserted-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "inserted",
            "--design-prompt", "rusty iron plate", "--theme", theme, "--size", "1280x800",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_inserted").map(String::as_str), Some("true"));
        assert_eq!(fields.get("undo_depth").map(String::as_str), Some("1"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_ne!(fields.get("project").map(String::as_str), Some("Brick Wall"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        if !keep { let _ = std::fs::remove_file(&shot); }

        // Replace current graph: keeps project name and path, one undo step.
        let shot = temp_out(&format!("v320-design-replaced-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "replaced",
            "--design-prompt", "wet slate roof", "--theme", theme, "--size", "1280x800",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_inserted").map(String::as_str), Some("true"));
        assert_eq!(fields.get("design_recipe").map(String::as_str), Some("slate"));
        assert_eq!(fields.get("undo_depth").map(String::as_str), Some("1"));
        assert_eq!(fields.get("project").map(String::as_str), Some("Brick Wall"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);
    }
}

#[test]
fn window_shows_v330_design_panel_browser_compare_queue_save() {
    if !have_display() {
        return;
    }
    for theme in ["dark", "light"] {
        // Recipe browser: search, counts, user-supplied badges.
        let (shot, _keep) = showcase_or_temp(&format!("design-browser-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "browser",
            "--theme", theme, "--size", "1440x900", "--frames", "12",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("recipes"));
        assert_eq!(fields.get("design_recipes").map(String::as_str), Some("14"));
        assert_eq!(fields.get("design_recipes_custom").map(String::as_str), Some("2"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        // Variant compare: three 1024 px lit previews side by side.
        let (shot, _keep) = showcase_or_temp(&format!("design-compare-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "compare",
            "--design-prompt", "rusty iron with brass rivets", "--theme", theme,
            "--size", "1440x900", "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("compare"));
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_recipe").map(String::as_str), Some("iron"));
        assert_eq!(fields.get("design_variants").map(String::as_str), Some("3"));
        assert_eq!(fields.get("design_compare").map(String::as_str), Some("3"));
        assert_eq!(fields.get("design_compare_running").map(String::as_str), Some("false"));
        assert_eq!(fields.get("design_compare_error").map(String::as_str), Some("false"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        // Multi-prompt queue: done, fallback and no row left running.
        let (shot, _keep) = showcase_or_temp(&format!("design-queue-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "queue",
            "--design-prompt", "rusty iron plate|blorptastic surface|wet moss|worn brass",
            "--theme", theme, "--size", "1440x900", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("queue"));
        assert_eq!(fields.get("design_queue_total").map(String::as_str), Some("4"));
        assert_eq!(fields.get("design_queue_queued").map(String::as_str), Some("0"));
        assert_eq!(fields.get("design_queue_working").map(String::as_str), Some("0"));
        assert_eq!(fields.get("design_queue_done").map(String::as_str), Some("3"));
        assert_eq!(fields.get("design_queue_fallback").map(String::as_str), Some("1"));
        assert_eq!(fields.get("design_queue_failed").map(String::as_str), Some("0"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        // Save variant to library with a 4-star rating in an isolated library folder.
        let shot = temp_out(&format!("v330-design-saved-{theme}"));
        let library = shot.parent().unwrap().join("library");
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "saved",
            "--design-prompt", "rusty iron with brass rivets", "--theme", theme,
            "--library-dir", library.to_str().unwrap(), "--size", "1440x900",
            "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("generate"));
        assert_eq!(fields.get("design_saved").map(String::as_str), Some("true"));
        assert_eq!(fields.get("design_stars").map(String::as_str), Some("4"));
        let entries: u64 = fields
            .get("library_entries")
            .and_then(|v| v.parse().ok())
            .unwrap_or(0);
        assert!(entries >= 27, "library entries {entries}");
        let saved_dir = library.join("saved");
        let projects: Vec<_> = std::fs::read_dir(&saved_dir)
            .expect("saved folder")
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "glaze").unwrap_or(false))
            .collect();
        assert!(!projects.is_empty(), "saved project must exist in {}", saved_dir.display());
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_dir_all(shot.parent().unwrap());
    }
}

fn batch_default_log_dir(job_file: &Path) -> PathBuf {
    match job_file.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join("batch-logs"),
        _ => PathBuf::from("batch-logs"),
    }
}

#[test]
fn window_shows_v340_blend_panel_and_save_recipe() {
    if !have_display() {
        return;
    }
    for theme in ["dark", "light"] {
        // Three-material blend: one editable row per material plus the base row.
        let shot = temp_out(&format!("v340-blend-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "blend",
            "--design-prompt", "rusty iron with brass rivets and worn leather",
            "--theme", theme, "--size", "1440x900", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("blend"));
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_blend_rows").map(String::as_str), Some("3"));
        assert_eq!(fields.get("layers").map(String::as_str), Some("2"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert!(fields
            .get("project")
            .map(|p| p.contains("Rusty Iron With Brass Rivets"))
            .unwrap_or(false));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        // Four-material blend at 1280x800.
        let shot = temp_out(&format!("v340-blend-four-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "blend",
            "--design-prompt", "rusty iron with brass rivets, wet slate and copper trim",
            "--theme", theme, "--size", "1280x800", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_blend_rows").map(String::as_str), Some("4"));
        assert_eq!(fields.get("layers").map(String::as_str), Some("3"));
        assert_eq!(fields.get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);

        // Fallback state: plain reason plus a single fallback row.
        let shot = temp_out(&format!("v340-blend-fallback-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "design", "--design-state", "blend-fallback",
            "--theme", theme, "--size", "1440x900", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("blend"));
        assert_eq!(fields.get("design_state").map(String::as_str), Some("done"));
        assert_eq!(fields.get("design_matched").map(String::as_str), Some("true"));
        assert_eq!(fields.get("design_blend_rows").map(String::as_str), Some("1"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        // Save as recipe: writes a valid glaze-recipe v1 JSON file.
        let shot = temp_out(&format!("v340-save-recipe-{theme}"));
        let recipes = shot.parent().unwrap().join("recipes");
        std::fs::create_dir_all(&recipes).unwrap();
        let stdout = run_automated_env(
            &[
                "--preset", "brick_wall", "--view", "design", "--design-state", "save-recipe",
                "--theme", theme, "--size", "1440x900", "--frames", "20",
                "--screenshot", shot.to_str().unwrap(),
            ],
            &[("GLAZE_RECIPES_DIR", recipes.to_string_lossy().to_string())],
        );
        let fields = smoke_line(&stdout);
        assert_eq!(fields.get("design_tab").map(String::as_str), Some("generate"));
        assert_eq!(fields.get("design_recipe_saved").map(String::as_str), Some("true"));
        let saved = recipes.join("rusty-heritage-plate.json");
        assert!(saved.is_file(), "saved recipe missing at {}", saved.display());
        let spec: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&saved).unwrap()).unwrap();
        assert_eq!(spec["format"], "glaze-recipe");
        assert_eq!(spec["name"], "Rusty Heritage Plate");
        assert_eq!(spec["template"]["layers"].as_array().unwrap().len(), 2);
        assert!(spec["params"]["seed"].is_number());
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_dir_all(shot.parent().unwrap());
    }
}

#[test]
fn window_shows_v350_variations_seam_proof_and_export_presets() {
    if !have_display() {
        return;
    }
    let theme = "dark";
    let fields_of = |stdout: &str| smoke_line(stdout);

    // Recipe variations: empty, working, error, done, saved. Covers all four
    // required states plus the Save variation to library action.
    let vars_root = temp_out("v350-vars").parent().unwrap().join("variations");
    let var_env = || ("GLAZE_RECIPE_VARIATIONS_DIR", vars_root.to_string_lossy().to_string());

    for state in ["variations-empty", "variations-working", "variations-error"] {
        let shot = temp_out(&format!("v350-{state}-{theme}"));
        let stdout = run_automated_env(
            &[
                "--preset", "brick_wall", "--view", "design", "--design-state", state,
                "--theme", theme, "--size", "1440x900", "--frames", "20",
                "--screenshot", shot.to_str().unwrap(),
            ],
            &[var_env()],
        );
        let f = fields_of(&stdout);
        assert_eq!(f.get("design_tab").map(String::as_str), Some("recipes"));
        match state {
            "variations-empty" => {
                assert_eq!(f.get("variation_state").map(String::as_str), Some("empty"));
                assert_eq!(f.get("variation_count").map(String::as_str), Some("4"));
                assert_eq!(f.get("variation_thumbs").map(String::as_str), Some("0"));
                assert_eq!(f.get("variation_report_count").map(String::as_str), Some("0"));
            }
            "variations-working" => {
                assert_eq!(f.get("variation_state").map(String::as_str), Some("working"));
                assert_eq!(f.get("variation_thumbs").map(String::as_str), Some("0"));
            }
            _ => {
                assert_eq!(f.get("variation_state").map(String::as_str), Some("error"));
                assert_eq!(f.get("variation_error").map(String::as_str), Some("true"));
                assert_eq!(f.get("variation_thumbs").map(String::as_str), Some("0"));
            }
        }
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);
    }

    let shot = temp_out(&format!("v350-variations-done-{theme}"));
    let stdout = run_automated_env(
        &[
            "--preset", "brick_wall", "--view", "design", "--design-state", "variations-done",
            "--theme", theme, "--size", "1440x900", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ],
        &[var_env()],
    );
    let f = fields_of(&stdout);
    assert_eq!(f.get("design_tab").map(String::as_str), Some("recipes"));
    assert_eq!(f.get("variation_state").map(String::as_str), Some("done"));
    assert_eq!(f.get("variation_count").map(String::as_str), Some("4"));
    assert_eq!(f.get("variation_thumbs").map(String::as_str), Some("4"));
    assert_eq!(f.get("variation_report_count").map(String::as_str), Some("4"));
    assert_eq!(f.get("variation_error").map(String::as_str), Some("false"));
    let hash = f.get("variation_hash").cloned().unwrap_or_default();
    assert_eq!(hash.len(), 64, "first variation SHA-256 must be a full hex digest: {hash}");
    let report_path = vars_root.join("brick-1").join("variations.json");
    assert!(report_path.is_file(), "variations report missing at {}", report_path.display());
    let report: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&report_path).unwrap()).unwrap();
    let entries = report["entries"].as_array().unwrap();
    assert_eq!(entries.len(), 4);
    assert_eq!(entries[0]["sha256"].as_str(), Some(hash.as_str()));
    for i in 0..4 {
        let folder = vars_root.join("brick-1").join(format!("variation-{:02}", i + 1));
        assert!(folder.join("variation.json").is_file(), "variation report missing in {}", folder.display());
        let glaze_count = std::fs::read_dir(&folder)
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.path().extension().map(|x| x == "glaze").unwrap_or(false))
            .count();
        assert_eq!(glaze_count, 1, "one .glaze project per variation in {}", folder.display());
    }
    assert_real_ui_screenshot(&shot, 1440, 900);
    let _ = std::fs::remove_file(&shot);

    let shot = temp_out(&format!("v350-variations-saved-{theme}"));
    let library = shot.parent().unwrap().join("library");
    let stdout = run_automated_env(
        &[
            "--preset", "brick_wall", "--view", "design", "--design-state", "variations-saved",
            "--theme", theme, "--library-dir", library.to_str().unwrap(),
            "--size", "1440x900", "--frames", "20", "--screenshot", shot.to_str().unwrap(),
        ],
        &[var_env()],
    );
    let f = fields_of(&stdout);
    assert_eq!(f.get("variation_state").map(String::as_str), Some("done"));
    assert_eq!(f.get("variation_thumbs").map(String::as_str), Some("4"));
    assert_eq!(f.get("variation_saved").map(String::as_str), Some("true"));
    assert_eq!(f.get("variation_save_note").map(String::as_str), Some("true"));
    assert_eq!(f.get("variation_save_error").map(String::as_str), Some("false"));
    let entries: u64 = f.get("library_entries").and_then(|v| v.parse().ok()).unwrap_or(0);
    assert!(entries >= 27, "library entries after saving a variation: {entries}");
    let saved_files = std::fs::read_dir(library.join("saved"))
        .expect("saved folder")
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().map(|x| x == "glaze").unwrap_or(false))
        .count();
    assert_eq!(saved_files, 1, "one saved variation project");
    assert_real_ui_screenshot(&shot, 1440, 900);
    let _ = std::fs::remove_dir_all(shot.parent().unwrap());

    // Seam proof status row: green pass with details popover and warning fail state.
    let shot = temp_out(&format!("v350-seam-pass-{theme}"));
    let stdout = run_automated(&[
        "--preset", "deco_starburst", "--view", "open", "--seam-state", "details",
        "--theme", theme, "--size", "1440x900", "--frames", "20",
        "--screenshot", shot.to_str().unwrap(),
    ]);
    let f = fields_of(&stdout);
    assert_eq!(f.get("seam_pass").map(String::as_str), Some("true"));
    assert_eq!(f.get("seam_popover").map(String::as_str), Some("true"));
    assert_eq!(
        f.get("seam_maps_pass"),
        f.get("seam_maps_total"),
        "every map passes the tight seam threshold"
    );
    assert_real_ui_screenshot(&shot, 1440, 900);
    let _ = std::fs::remove_file(&shot);

    let shot = temp_out(&format!("v350-seam-fail-{theme}"));
    let stdout = run_automated(&[
        "--preset", "deco_starburst", "--view", "open", "--seam-state", "fail-details",
        "--theme", theme, "--size", "1440x900", "--frames", "20",
        "--screenshot", shot.to_str().unwrap(),
    ]);
    let f = fields_of(&stdout);
    assert_eq!(f.get("seam_pass").map(String::as_str), Some("false"));
    assert_eq!(f.get("seam_popover").map(String::as_str), Some("true"));
    assert_eq!(f.get("seam_threshold").map(String::as_str), Some("0.0001"));
    let passed: u32 = f.get("seam_maps_pass").and_then(|v| v.parse().ok()).unwrap_or(0);
    let total: u32 = f.get("seam_maps_total").and_then(|v| v.parse().ok()).unwrap_or(0);
    assert!(total >= 7, "all exported maps are listed: {total}");
    assert!(passed < total, "tight threshold fails: {passed}/{total} pass");
    assert_real_ui_screenshot(&shot, 1440, 900);
    let _ = std::fs::remove_file(&shot);

    // Export presets: list, apply, name entry, validation error, saved, deleted.
    for (state, expect_count, expect_selected, expect_message, expect_error) in [
        ("presets", "2", "Unity 2K PNG", "false", "false"),
        ("preset-apply", "2", "Unreal 4K 16-bit", "true", "false"),
        ("preset-save", "2", "Unity 2K PNG", "false", "false"),
        ("preset-error", "2", "Unity 2K PNG", "false", "true"),
        ("preset-saved", "3", "Studio 2K PNG", "true", "false"),
        ("preset-deleted", "1", "Unreal 4K 16-bit", "true", "false"),
    ] {
        let shot = temp_out(&format!("v350-export-{state}-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "export", "--export-state", state,
            "--theme", theme, "--size", "1440x900", "--frames", "20",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = fields_of(&stdout);
        assert_eq!(
            f.get("export_presets").map(String::as_str),
            Some(expect_count),
            "preset count in state {state}"
        );
        assert_eq!(
            f.get("export_preset_selected").map(String::as_str),
            Some(expect_selected),
            "selected preset in state {state}"
        );
        assert_eq!(
            f.get("export_preset_message").map(String::as_str),
            Some(expect_message),
            "message state in {state}"
        );
        assert_eq!(
            f.get("export_preset_error").map(String::as_str),
            Some(expect_error),
            "error state in {state}"
        );
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);
    }
}

#[test]
fn window_shows_v360_curve_editor_and_graph_tools() {
    if !have_display() {
        return;
    }
    for theme in ["dark", "light"] {
        for state in ["default", "edited", "empty", "invalid", "out-of-range"] {
            let shot = temp_out(&format!("v360-curve-{state}-{theme}"));
            let stdout = run_automated(&[
                "--open", "examples/nodes/curve_gradient.glaze", "--view", "edit",
                "--theme", theme, "--curve-state", state,
                "--size", "1440x900", "--frames", "15",
                "--screenshot", shot.to_str().unwrap(),
            ]);
            let f = smoke_line(&stdout);
            assert_eq!(f.get("project").map(String::as_str), Some("Curve Gradient"));
            match state {
                "invalid" | "empty" | "out-of-range" => {
                    assert!(f.get("errors").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) > 0,
                        "state {state} should report a validation error: {stdout}");
                }
                _ => {
                    assert_eq!(f.get("valid").map(String::as_str), Some("true"), "state {state}");
                }
            }
            assert_real_ui_screenshot(&shot, 1440, 900);
            let _ = std::fs::remove_file(&shot);
        }
    }
    // The curve editor and graph dialog fit 1280x800.
    for (name, extra) in [
        ("v360-curve-1280", vec!["--curve-state", "edited"]),
        ("v360-graph-1280", vec!["--graph-state", "collapse-confirm"]),
    ] {
        let shot = temp_out(name);
        let mut args = vec![
            "--open", "examples/nodes/curve_gradient.glaze", "--view", "edit",
            "--theme", "dark", "--size", "1280x800", "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ];
        args.extend(extra);
        let stdout = run_automated(&args);
        assert_eq!(smoke_line(&stdout).get("valid").map(String::as_str), Some("true"));
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);
    }
    for state in ["tidy-confirm", "tidy-done", "unused", "collapse-confirm"] {
        let shot = temp_out(&format!("v360-graph-{state}"));
        let stdout = run_automated(&[
            "--open", "examples/nodes/curve_gradient.glaze", "--view", "edit",
            "--theme", "light", "--graph-state", state,
            "--size", "1440x900", "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "graph state {state}: {stdout}");
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);
    }
}

#[test]
fn window_shows_v370_node_previews_levels_editor_and_histograms() {
    if !have_display() {
        return;
    }
    // Three new 1440x900 screenshot pairs in both themes.
    for theme in ["dark", "light"] {
        let shot = temp_out(&format!("v370-previews-{theme}"));
        let stdout = run_automated(&[
            "--open", "examples/materials/painted_metal.glaze", "--view", "edit", "--theme", theme,
            "--canvas-preview", "96", "--size", "1440x900", "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert_eq!(f.get("canvas_preview").map(String::as_str), Some("96"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        let shot = temp_out(&format!("v370-levels-{theme}"));
        let stdout = run_automated(&[
            "--open", "examples/nodes/post_levels.glaze", "--view", "edit",
            "--theme", theme, "--levels-state", "edited", "--preview-map", "height",
            "--size", "1440x900", "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert!(
            f.get("levels_bins").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) > 0,
            "levels editor must compute a real input histogram: {stdout}"
        );
        assert_eq!(f.get("levels_error").map(String::as_str), Some("false"));
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);

        let shot = temp_out(&format!("v370-histogram-{theme}"));
        let stdout = run_automated(&[
            "--preset", "brick_wall", "--view", "open", "--theme", theme,
            "--preview-map", "height", "--size", "1440x900", "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert_real_ui_screenshot(&shot, 1440, 900);
        let _ = std::fs::remove_file(&shot);
    }
    // Fit 1280x800 with 128 px previews and with the levels editor open.
    for (name, args) in [
        (
            "v370-previews-1280",
            vec![
                "--open", "examples/materials/painted_metal.glaze", "--view", "edit", "--theme", "dark",
                "--canvas-preview", "128", "--size", "1280x800", "--frames", "15",
            ],
        ),
        (
            "v370-levels-1280",
            vec![
                "--open", "examples/nodes/post_levels.glaze", "--view", "edit",
                "--theme", "light", "--levels-state", "edited", "--preview-map", "height",
                "--size", "1280x800", "--frames", "15",
            ],
        ),
    ] {
        let shot = temp_out(name);
        let mut full = args.clone();
        full.push("--screenshot");
        full.push(shot.to_str().unwrap());
        let stdout = run_automated(&full);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);
    }
    // Loading, error, no-output and disabled preview states; unconnected levels state.
    for state in ["loading", "error", "no-output", "disabled"] {
        let stdout = run_automated(&[
            "--open", "examples/materials/painted_metal.glaze", "--view", "edit", "--theme", "dark",
            "--preview-state", state, "--size", "1280x800", "--frames", "15",
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert_eq!(f.get("preview_override").map(String::as_str), Some(state));
        if state == "disabled" {
            assert_eq!(f.get("canvas_preview").map(String::as_str), Some("Off"));
        }
    }
    for state in ["default", "edited", "unconnected"] {
        let stdout = run_automated(&[
            "--open", "examples/nodes/post_levels.glaze", "--view", "edit",
            "--theme", "dark", "--levels-state", state, "--size", "1280x800",
            "--frames", "15",
        ]);
        let f = smoke_line(&stdout);
        if state == "unconnected" {
            assert_eq!(
                f.get("levels_bins").map(String::as_str),
                Some("0"),
                "unconnected input shows the plain state: {stdout}"
            );
        } else {
            assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
            assert!(
                f.get("levels_bins").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0) > 0,
                "state {state}: {stdout}"
            );
        }
    }
}

#[test]
fn window_shows_v390_profiler_panel_in_all_states_and_themes() {
    if !have_display() {
        return;
    }
    // Five profiler states in both themes at 1440x900.
    for theme in ["dark", "light"] {
        for state in ["done", "sorted", "empty", "working", "error"] {
            let shot = temp_out(&format!("v390-profiler-{state}-{theme}"));
            let stdout = run_automated(&[
                "--open", "examples/materials/painted_metal.glaze",
                "--view", "profiler",
                "--profile-state", state,
                "--theme", theme,
                "--size", "1440x900",
                "--frames", "15",
                "--screenshot", shot.to_str().unwrap(),
            ]);
            let f = smoke_line(&stdout);
            assert_eq!(f.get("valid").map(String::as_str), Some("true"), "state {state}: {stdout}");
            assert_real_ui_screenshot(&shot, 1440, 900);
            let _ = std::fs::remove_file(&shot);
        }
    }
    // Fits 1280x800 in both themes.
    for theme in ["dark", "light"] {
        let shot = temp_out(&format!("v390-profiler-done-1280-{theme}"));
        let stdout = run_automated(&[
            "--open", "examples/materials/painted_metal.glaze",
            "--view", "profiler",
            "--profile-state", "done",
            "--theme", theme,
            "--size", "1280x800",
            "--frames", "15",
            "--screenshot", shot.to_str().unwrap(),
        ]);
        let f = smoke_line(&stdout);
        assert_eq!(f.get("valid").map(String::as_str), Some("true"), "{stdout}");
        assert_real_ui_screenshot(&shot, 1280, 800);
        let _ = std::fs::remove_file(&shot);
    }
}
