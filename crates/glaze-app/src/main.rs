#![allow(clippy::result_large_err)]
//! `glaze-app`: native interactive editor for Glaze (wgpu + egui, no web wrapper).
//!
//! Launch with no arguments to open an empty starter project, or pass `--open file.glaze`
//! or `--preset brick_wall`. `--screenshot out.png`, `--frames N` and `--view` drive the
//! same window headlessly for UI smoke tests and showcase screenshots under Xvfb.

use glaze_app::{run_app, AppOptions, AppView, ThemeMode};
use std::path::PathBuf;

fn usage() -> String {
    format!(
        "glaze-app {}\n\nNative interactive editor for Glaze: node canvas, layers panel, parameter\ninspector, live lit and 2x2 tiled previews, export dialog and linked error list.\n\nUSAGE:\n  glaze-app [OPTIONS]\n\nOPTIONS:\n  --open <FILE>        Open a .glaze project\n  --preset <ID>        Start from a built-in preset (or 'starter')\n  --view <NAME>        Initial state for tests/screenshots: open, edit, export, errors, layers, post, groups, plugins, packs, library, batch, queue, history, shape, settings, preview3d, channels, timeline, curves, presets, design, script, volume, iterate, filters, meshao
  --theme <MODE>       Appearance override: system (default), light or dark
  --library-source <DIR>  Library source folder for the Library panel
  --library-dir <DIR>     Library cache folder (default .glaze-library)
  --jobs-file <FILE>      Batch job file for the Batch panel
  --batch-resume       Start the Batch panel with Resume finished jobs enabled
  --batch-log-dir <DIR>   Use DIR as the Batch log folder and enable per-job logs
  --queue-file <FILE>     Queue file for the Queue panel (default: GLAZE_QUEUE_FILE or examples/queue/jobs.json)
  --queue-resume       Start the Queue panel with Resume enabled
  --queue-log-dir <DIR>   Use DIR as the Queue log folder
  --settings-cache     Scroll the Settings panel to the Image decode cache section
  --spill-dir <DIR>    Use DIR as the streamed evaluation spill folder
  --settings-spill     Scroll the Settings panel to the streamed spill folder section
  --settings-threads   Scroll the Settings panel to the threads and incremental cache section
  --threads <N>        CPU threads for parallel evaluation inside one job (default: GLAZE_THREADS or CPU count)
  --queue-summary      Scroll the Queue panel to the Summary section
  --design-prompt <TEXT>  Prefill the Design panel prompt
  --design-state <STATE>  Design panel state for screenshots/smoke: empty, loading, error, done, fallback, inserted, replaced, blend, blend-empty, blend-loading, blend-error, blend-fallback, save-recipe, variations-empty, variations-working, variations-error, variations-done, variations-saved
  --export-state <STATE>  Export dialog state for screenshots/smoke: presets, preset-apply, preset-save, preset-error, preset-saved, preset-deleted
  --seam-state <STATE>    Seam status row state for screenshots/smoke: pass, fail, details, fail-details (details opens the per-map popover)
  --curve-state <STATE>   Curve inspector state for screenshots/smoke: default, edited, empty, invalid, out-of-range
  --graph-state <STATE>   Graph command state for screenshots/smoke: tidy-confirm, tidy-done, unused, collapse-confirm
  --canvas-preview <MODE> Canvas node preview size: off, 64, 96 (default) or 128
  --preview-state <STATE> Canvas preview state for screenshots/smoke: loading, error, no-output, disabled
  --levels-state <STATE>  Levels editor state for screenshots/smoke: default, edited, unconnected
  --layers-state <STATE>  Layers panel stack flatten state: before, after, refused
  --profile-state <STATE> Node profiler panel state for screenshots/smoke: empty, working, error, done, sorted
  --group-state <STATE>   Nested group view state: editing (moves an internal node in the definition)
  --preview-map <MAP>     Preview panel map for the histogram: basecolor, height, normal, roughness, metallic, ao, orm
  --screenshot <PNG>   Save a real window screenshot to PNG and exit
  --size <WxH>         Window size in pixels (default 1280x800)
  --frames <N>         Close automatically after N frames (automation/smoke tests)
  --view profiler      Open the node profiler panel (Run profile for real CPU timings)
  --version            Print the version and exit
  --help               Print this help and exit
",
        env!("CARGO_PKG_VERSION")
    )
}

fn parse_size(text: &str) -> Result<(f32, f32), String> {
    let (w, h) = text
        .split_once(['x', 'X'])
        .ok_or_else(|| format!("invalid --size '{text}': expected WxH, for example 1280x800"))?;
    let w: f32 = w
        .parse()
        .map_err(|_| format!("invalid width in --size '{text}'"))?;
    let h: f32 = h
        .parse()
        .map_err(|_| format!("invalid height in --size '{text}'"))?;
    if w < 320.0 || h < 240.0 || w > 7680.0 || h > 4320.0 {
        return Err(format!(
            "--size '{text}' is outside the supported range 320x240..7680x4320"
        ));
    }
    Ok((w, h))
}

fn parse_args(args: &[String]) -> Result<Option<AppOptions>, String> {
    let mut options = AppOptions::default();
    let mut frames_set = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].as_str();
        let mut next = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i)
                .cloned()
                .ok_or_else(|| format!("{name} needs a value"))
        };
        match arg {
            "--version" | "-V" => {
                println!("glaze-app {}", env!("CARGO_PKG_VERSION"));
                return Ok(None);
            }
            "--help" | "-h" => {
                print!("{}", usage());
                return Ok(None);
            }
            "--open" => options.open = Some(PathBuf::from(next("--open")?)),
            "--preset" => options.preset = Some(next("--preset")?),
            "--view" => {
                let value = next("--view")?;
                options.view = AppView::parse(&value).ok_or_else(|| {
                    format!(
                        "unknown --view '{value}': use open, edit, export, errors, layers, post, groups, plugins, packs, library, batch, queue, history, shape, settings, preview3d, channels, timeline, curves, presets, design or profiler"
                    )
                })?;
            }
            "--theme" => {
                let value = next("--theme")?;
                options.theme = Some(ThemeMode::parse(&value).ok_or_else(|| {
                    format!("unknown --theme '{value}': use system, light or dark")
                })?);
            }
            "--library-source" => {
                options.library_source = Some(PathBuf::from(next("--library-source")?))
            }
            "--library-dir" => options.library_dir = Some(PathBuf::from(next("--library-dir")?)),
            "--jobs-file" => options.batch_file = Some(PathBuf::from(next("--jobs-file")?)),
            "--batch-resume" => options.batch_resume = true,
            "--batch-log-dir" => {
                options.batch_log_dir = Some(next("--batch-log-dir")?);
            }
            "--queue-file" => options.queue_file = Some(PathBuf::from(next("--queue-file")?)),
            "--queue-resume" => options.queue_resume = true,
            "--queue-log-dir" => {
                options.queue_log_dir = Some(next("--queue-log-dir")?);
            }
            "--settings-cache" => options.settings_cache = true,
            "--spill-dir" => options.spill_dir = Some(next("--spill-dir")?),
            "--settings-spill" => options.settings_spill = true,
            "--settings-threads" => options.settings_threads = true,
            "--threads" => {
                let value = next("--threads")?;
                let n = value
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --threads '{value}': expected an integer between 1 and 256"))?;
                if n == 0 || n > 256 {
                    return Err("--threads must be between 1 and 256".to_string());
                }
                options.threads = Some(n);
            }
            "--queue-summary" => options.queue_summary = true,
            "--design-prompt" => options.design_prompt = Some(next("--design-prompt")?),
            "--design-state" => options.design_state = Some(next("--design-state")?),
            "--export-state" => options.export_state = Some(next("--export-state")?),
            "--seam-state" => options.seam_state = Some(next("--seam-state")?),
            "--curve-state" => options.curve_state = Some(next("--curve-state")?),
            "--graph-state" => options.graph_state = Some(next("--graph-state")?),
            "--canvas-preview" => options.canvas_preview = Some(next("--canvas-preview")?),
            "--preview-state" => options.preview_state = Some(next("--preview-state")?),
            "--levels-state" => options.levels_state = Some(next("--levels-state")?),
            "--layers-state" => options.layers_state = Some(next("--layers-state")?),
            "--profile-state" => options.profile_state = Some(next("--profile-state")?),
            "--group-state" => options.group_state = Some(next("--group-state")?),
            "--preview-map" => options.preview_map = Some(next("--preview-map")?),
            "--screenshot" => options.screenshot = Some(PathBuf::from(next("--screenshot")?)),
            "--size" => {
                let (w, h) = parse_size(&next("--size")?)?;
                options.width = w;
                options.height = h;
            }
            "--frames" => {
                let value = next("--frames")?;
                options.frames = value.parse::<u32>().map_err(|_| {
                    format!("invalid --frames '{value}': expected a positive integer")
                })?;
                if options.frames == 0 {
                    return Err("--frames must be at least 1".to_string());
                }
                frames_set = true;
            }
            other => {
                return Err(format!(
                    "unknown argument '{other}'; run `glaze-app --help`"
                ))
            }
        }
        i += 1;
    }
    if options.screenshot.is_some() && !frames_set {
        options.frames = if options.view == AppView::Preview3d {
            400
        } else if options.view == AppView::Design {
            180
        } else {
            45
        };
    }
    Ok(Some(options))
}

fn main() {
    let raw_args: Vec<String> = std::env::args().skip(1).collect();
    let bench_ui = raw_args.iter().any(|a| a == "--bench-ui-json");
    let bench_ladder = raw_args.iter().any(|a| a == "--bench-ladder-json");
    let bench_design = raw_args.iter().any(|a| a == "--bench-design-json");
    let args: Vec<String> = raw_args
        .into_iter()
        .filter(|a| a != "--bench-ui-json" && a != "--bench-ladder-json" && a != "--bench-design-json")
        .collect();
    if bench_ui || bench_ladder || bench_design {
        let options = match parse_args(&args) {
            Ok(Some(options)) => options,
            Ok(None) => return,
            Err(message) => {
                eprintln!("glaze-app: {message}");
                std::process::exit(2);
            }
        };
        let code = if bench_ladder {
            glaze_app::run_headless_ladder_bench(options)
        } else if bench_design {
            glaze_app::run_headless_design_bench(options)
        } else {
            glaze_app::run_headless_ui_bench(options)
        };
        std::process::exit(code);
    }
    let options = match parse_args(&args) {
        Ok(Some(options)) => options,
        Ok(None) => return,
        Err(message) => {
            eprintln!("glaze-app: {message}");
            std::process::exit(2);
        }
    };
    let code = run_app(options);
    std::process::exit(code);
}
