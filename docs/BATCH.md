# Batch farm

Glaze v1.7.0 extends the batch farm with JSON **or TOML** manifests, per-entry engine
presets, `channels` and `resolution` aliases, folder entries and a top-level `workers`
hint. The v0.7.0 schema below is still accepted.

## v1.7.0 manifest fields

```toml
description = "Four materials through the Unity preset"
workers = 2

[[jobs]]
id = "brick_unity"
project = "../materials/brick_wall.glaze"
out = "../../batch-out/brick_unity"
preset = "unity"
resolution = 64
channels = ["basecolor", "normal", "orm"]
```

| Field | Meaning |
|---|---|
| `workers` (top level) | Optional worker count hint, 1..=64, used when the caller passes 0 workers. |
| `description` (top level) | Optional text. |
| `preset` | `unity`, `unreal` or `gltf`; replaces `target`/`format` and writes the engine preset set (basecolor, normal, orm). `channels`/`maps` on a preset job may only name `basecolor`, `normal` and `orm`. |
| `channels` | Alias of `maps`. Set either `maps` or `channels`, not both. |
| `resolution` | Alias of `size`. When both are set they must agree. |
| `project` folder | A directory entry expands to one job per `.glaze` file in that folder. |

Example: `examples/batch/jobs.toml` runs four materials through the Unity preset at 64
px. The JSON example `examples/batch/jobs.json` still works.

Glaze v0.7.0 adds a job-file batch farm that exports many materials without manual
repetition. It is separate from the older op-based `glaze batch <legacy-jobs.json>`
runner, which still works for `render`, `export`, `preview`, `tile-check` and `graph`
operations.

The batch farm is implemented in `glaze_core::batch` and exposed by
`glaze batch run`, `glaze batch validate`, MCP `glaze_batch` and the editor Batch
panel.

## Job file schema

A job file is strict JSON: unknown fields are rejected at the top level and inside each
job.

```json
{
  "jobs": [
    {
      "id": "brick_gltf",
      "project": "../materials/brick_wall.glaze",
      "out": "../../batch-out/brick_gltf",
      "target": "gltf",
      "format": "png16",
      "size": 64,
      "maps": ["basecolor", "height", "normal", "roughness", "metallic", "ao", "orm"],
      "material": true
    }
  ]
}
```

| Field | Required | Meaning |
|---|---|---|
| `jobs` | yes | Non-empty array of job objects. |
| `id` | no | Unique job id inside the file. Defaults to `job_1`, `job_2`, ... in file order. |
| `project` | yes | Path to a `.glaze` file. Relative paths resolve against the folder that contains the job file. |
| `out` | yes | Output folder. Relative paths resolve against the folder that contains the job file. Created when needed. |
| `target` | yes | `generic`, `unity`, `unreal`, `gltf` or `usd`. |
| `format` | yes | `png8`, `png16`, `exr-half`, `exr-float`, `tiff8` or `tiff16`. |
| `size` | yes | Square output resolution, `64..=4096`. |
| `maps` | no | Subset of `basecolor`, `height`, `normal`, `roughness`, `metallic`, `ao`, `orm`. Missing means all seven. Duplicates and unknown names are rejected. |
| `material` | no | Boolean. When `true`, writes the portable material description for targets that support it (glTF JSON or USD USDA). Default `false`. |

Exports use the same engine interchange rules as `glaze export`: automatic colour space
per map (base colour and AO sRGB, data maps linear), OpenGL normal convention and the
target's documented naming, packing and manifest. See [EXPORT.md](EXPORT.md).

## Validation

`glaze batch validate <jobs.json>` checks without rendering and creates no files or
folders:

- JSON syntax and strict schema (unknown fields, missing fields, wrong types);
- non-empty job list and unique effective ids;
- project path exists, is a file, loads and passes strict validation;
- output path is not an existing regular file;
- target is one of the five allowed targets;
- format is one of the six allowed formats;
- size is in `64..=4096`;
- maps exist, are known and are not duplicated.

Valid files print `VALID batch job file '<path>': N job(s), no issues.` and exit `0`.
Invalid files print every issue with job id, field and message and exit non-zero.
Projects are loaded and validated but never evaluated, so validation is fast and CPU
light.

Known validation boundary: validation rejects an `out` path that already exists as a
non-directory, but it does not check whether an ancestor of a not-yet-created `out` folder
is a file. That case fails at run time for that job and is recorded as a failed job.

## Running

```bash
glaze batch run <jobs.json> [--jobs N] [--resume] [--progress] [--logs <dir> | --no-logs]
```

- `--jobs N` (default `1`) runs up to `N` independent jobs at the same time. Each job
  still evaluates its graph on one CPU thread. `N = 0` is rejected.
- The runner validates first. If validation fails it prints all issues, exits non-zero
  and renders nothing.
- Each job loads its project, evaluates at the job size, calls the interchange exporter
  and records the exported files.
- A failing job is recorded with status `failed` and its error. The other jobs still run.
  The command exits non-zero at the end if any job failed (or was cancelled).
- Results and report order follow the job file order, even when jobs finish in a
  different order with `--jobs N`.
- Per-job wall time, export time, output bytes, file count and each exported file's
  FNV-1a 64-bit hash are printed/written. Output hashes are identical for `--jobs 1`,
  `--jobs 2` and any other worker count.
- `--resume` reuses an `ok` job from the previous `batch-report.json` when its job id,
  target, format, size, output folder and exported files still match and every recorded
  output file exists with the same size. Reused jobs print `[ok/resumed]`, keep their
  previous file hashes and set `"resumed": true` in the new report. Jobs without a
  matching id or whose outputs changed run again. `--resume` is off by default.
- `--logs <dir>` writes one log file per job named `<sanitized id>.log` (id dots and
  separators become `_`; the file contains job id, status, timings, output, resumed flag,
  error if any and one line per exported file). The default folder is `batch-logs/` next
  to the job file; `--no-logs` disables log files.
- `--progress` prints `[start i/n] <id>` before each job starts and `[done i/n] <id>`
  after it finishes to stdout along with the normal result lines. The core also exposes a
  `BatchProgress` callback (`Started` / `Finished`) for embedders.

Output lines look like this:

```text
[ok] brick_gltf: wall 25 ms, export 8 ms, 9 file(s), 82353 bytes -> ../../batch-out/brick_gltf
[ok] painted_unity: wall 39 ms, export 3 ms, 5 file(s), 30452 bytes -> ../../batch-out/painted_unity
[ok] engine_usd: wall 40 ms, export 4 ms, 9 file(s), 42923 bytes -> ../../batch-out/engine_usd
Batch finished: 3 ok, 0 failed, 0 cancelled, 3 total; 1 worker(s); wall 109 ms; output 155728 bytes.
Report: examples/batch/batch-report.json
```

`examples/batch/jobs.json` is the worked example. It runs three real jobs at 64 px:
`brick_wall` → glTF png16 with material, `painted_metal` → Unity png8, and `engine_trim`
→ USD png8. Validate it with:

```bash
glaze batch validate examples/batch/jobs.json
glaze batch run examples/batch/jobs.json --jobs 2
```

## Report: `batch-report.json`

Every run writes `batch-report.json` next to the job file. The file is valid JSON even
when some jobs fail or when a run is stopped; a stopped run is a valid partial report with
remaining jobs marked `cancelled`.

```json
{
  "version": 1,
  "job_file": "examples/batch/jobs.json",
  "workers": 1,
  "total_jobs": 3,
  "ok": 3,
  "failed": 0,
  "cancelled": 0,
  "total_wall_ms": 109,
  "total_export_ms": 15,
  "total_output_bytes": 155728,
  "jobs": [
    {
      "id": "brick_gltf",
      "project": "../materials/brick_wall.glaze",
      "out": "../../batch-out/brick_gltf",
      "target": "gltf",
      "format": "png16",
      "size": 64,
      "status": "ok",
      "wall_ms": 25,
      "export_ms": 8,
      "output_bytes": 82353,
      "files": [
        { "name": "Brick_Wall.gltf", "size": 1952, "fnv1a64": "f00e6234cdd86885" },
        { "name": "Brick_Wall_baseColor.png", "size": 24708, "fnv1a64": "01594c164f139680" }
      ]
    }
  ]
}
```

Per-job fields:

- `status`: `ok`, `failed` or `cancelled`.
- `wall_ms`: total time for the job (load, validate, evaluate, export and file hashing).
- `export_ms`: time spent in the export call only.
- `output_bytes`: sum of exported file sizes.
- `files`: sorted by file name; each has `name`, `size` and `fnv1a64` (16 hex digits).
- `error`: present for `failed` and `cancelled` jobs.
- `resumed`: `true` only for a job skipped by `--resume`; omitted otherwise.
- Per-job log files live in `batch-logs/` (or `--logs <dir>`) and are not part of the
  report schema.

Timings are real measured wall-clock values on the machine that ran the job. They vary
with CPU load, filesystem cache, size, target and format.

## Measured parallel timings (this VM)

These are measured values from the benchmark VM used for this release. They are not a
comparison with any other tool.

- VM: `358t8yl4um`, Ubuntu 24.04.5 LTS, Linux 7.0.0 x86_64, 4 vCPU (Intel Xeon E-2386G
  @ 3.50 GHz, 4 cores/4 threads), 7.8 GiB RAM, no GPU used.
- Workload: 4 independent jobs (`brick_wall`, `painted_metal`, `engine_trim`,
  `terrain_material`), glTF target, `png16`, size 512, all 7 maps with material, release
  build of `glaze` 0.7.0 (the parallel worker scheduler is unchanged through 1.1.0), each worker count run 3 times.
- Metric: `total_wall_ms` from `batch-report.json` (median of 3 runs, individual runs in
  brackets):

| Workers | Median wall | Runs (ms) | Per-job output hashes |
|---:|---:|---|---|
| 1 | 1,374 ms | 1,622 / 1,374 / 1,364 | identical |
| 2 | 782 ms | 762 / 782 / 879 | identical to 1 worker |
| 4 | 550 ms | 584 / 550 / 514 | identical to 1 worker |

On this 4-vCPU VM the measured internal wall time drops from 1,374 ms with 1 worker to
782 ms with 2 workers and 550 ms with 4 workers for this 4-job workload. With more than
one worker each job stays on one CPU thread; parallelism comes from running independent
jobs at the same time. With one worker (`--jobs 1`), a job evaluates independent graph
nodes on available CPU threads (`GLAZE_EVAL_THREADS=N`, `1` forces serial). No speed win
over another application is claimed.

The small example file (`examples/batch/jobs.json`, 3 jobs at 64 px) measured 25 ms
(1 worker), 16 ms (2 workers) and 10 ms (4 workers) in single release-build runs on the
same VM.

## Headless or remote worker: `glaze worker run`

`glaze worker run <jobs.json>` packages the batch runner for a headless or remote machine:

```bash
glaze worker run /srv/farm/jobs.json --jobs 4 --report /srv/farm/reports/job-0042.json \
  --logs /srv/farm/logs --worker-id farm-04 --json
glaze worker run /srv/farm/jobs.json --resume --report /srv/farm/reports/job-0042.json --no-logs
```

Behaviour:

- Validates the job file first. An invalid file prints the same issues as `batch validate` (or a JSON object with `valid: false` and `issues` under `--json`), writes no report and exits `1`.
- Runs the job file with `--jobs N` (default `1`, range `1..=64`), `--resume`, `--logs <dir>` / `--no-logs` and `--progress`, using the same scheduler and export code as `batch run`.
- Writes the stable [report schema](#report-batch-reportjson) to `--report <path>` (default `batch-report.json` next to the job file). `BatchRunOptions.report_path` carries the path and `batch::write_text_atomic` creates parent folders, writes a temp file in the same folder and renames it over the target, so a farm never reads a half-written report. `--resume` reads the previous report from that same path.
- `--worker-id <id>` defaults to `GLAZE_WORKER_ID`, then `HOSTNAME`, then `worker`; it is echoed in the JSON summary.
- `--json` prints one stable summary object to stdout:

```json
{
  "worker_id": "farm-04",
  "jobs": "/srv/farm/jobs.json",
  "report": "/srv/farm/reports/job-0042.json",
  "total_jobs": 3,
  "ok": 3,
  "failed": 0,
  "cancelled": 0,
  "total_wall_ms": 412,
  "total_export_ms": 57,
  "total_output_bytes": 155728,
  "exit_code": 0
}
```

- Exit codes for farm supervisors: `0` when every job is `ok`, `2` when at least one job is `failed` or `cancelled` (the report is still complete and records every job), `1` for usage or validation errors.
- Per-job logs (unless `--no-logs`) use the same `<id>.log` format as `batch run` in `batch-logs/` next to the job file or the `--logs` folder.

**What it does not do.** `glaze worker run` is a single job-file worker process, not a distributed system. It has no queue server, no job leasing or locking, no heartbeat, no worker registry, no retry scheduler, no authentication and no network protocol. A farm must deliver the job file and referenced projects to the machine, start the worker, and collect the report and output folders itself. Two workers pointed at the same job file and output folders will race; give each worker its own job file/outputs/report path or schedule jobs externally.

## Editor Batch panel

Open the **Batch** panel (or `glaze-app --view batch` for the showcase state). The panel:

- loads a job file (default `examples/batch/jobs.json`, or `GLAZE_BATCH_FILE` /
  `--jobs-file <path>`); **Load** reloads the text field and **Browse** opens a JSON/TOML
  manifest picker (v2.7.0);
- shows the queue table with job id, project, target, format, size and status;
- has **Start** and **Stop** buttons and a **Workers** value (1–8) used for the run;
- has **Resume finished jobs** (`resume`) and **Write per-job logs** (`log_dir`) checkboxes
  plus an editable **Log folder** (empty means `batch-logs/` next to the job file); these
  pass straight into `BatchRunOptions` and lock while a run is active. v2.7.0 adds
  **Browse** (folder picker) and **Default** (clear to `batch-logs/`), a live `Logs: ...`
  line with the resolved folder, a resume plan line (previous report found or not), a
  danger notice when the log folder is a file (and Start refuses to run), and the
  finished report shows how many jobs were resumed;
- `glaze-app --batch-resume` and `--batch-log-dir <DIR>` (or the matching `AppOptions`
  fields) start the panel with resume and a custom log folder, for tests and screenshots;
  MCP `glaze_batch` accepts `log_dir` beside `resume` and `report_path`;
- runs the jobs in a background worker thread, so the node canvas stays responsive;
- consumes core progress callbacks without blocking: each job row changes from `queued` to `running` to `ok`/`failed`/`cancelled`, and a live progress bar shows finished count, percentage and the running job id;
- loads `batch-report.json` when the run finishes, showing the summary counts, per-job wall/export times, output bytes, per-file hashes and the log folder when logs are on;
- **Stop** sets the core cancellation flag. Jobs that have not started are marked
  `cancelled`; the job already running finishes and the core still writes a valid partial
  `batch-report.json`.

The panel does not auto-run jobs in automated screenshot mode; it loads the existing
report when present so the screenshot shows a real finished report from an earlier run.

## Limits

- A single job evaluates independent graph nodes on available CPU threads, but a serial
  node chain, layer blending and PNG encoding stay on one thread. With more than one
  worker each job uses one evaluation thread so workers do not oversubscribe.
- Resumable batches by job id, per-job log files, CLI progress, the editor live progress
  bar and the editor resume/log-folder controls ship. `batch::default_log_dir` is shared
  by the CLI and editor. There is no job dependency graph, retry policy, priority queue,
  remote/headless worker or distributed queue; those remain on the after-v1.3.0 list in
  ROADMAP.md. Reruns with Resume off redo all jobs.
- `--resume` matches the recorded report; deleting `batch-report.json` or changing a job's
  output settings makes that job run again.
- Cancellation stops new jobs from starting; a job already in progress completes before
  the run returns and writes the partial report.
- The batch farm only runs interchange export jobs. The older op-based `glaze batch`
  runner remains for legacy `render`/`preview`/`tile-check`/`graph` jobs and runs
  sequentially.
- `batch-report.json` is written next to the job file and overwrites the previous report.
- No hardware GPU is used. Evaluation and export are CPU-only.


## v2.0.0: the resumable render queue (`glaze queue`)

The batch farm and worker remain unchanged. v2.0.0 adds a separate sequential queue
module (`glaze_core::queue`) for render lists that must be stopped and continued.

**Queue file (`glaze-queue` version 1).** Strict JSON with `format`, `version`, optional
`description` and `jobs` (at least one). Each job has:

| Field | Required | Meaning |
| --- | --- | --- |
| `id` | no | Job id; defaults to `job_<index>` (1-based). Must be unique. |
| `document` | yes | Path to a `.glaze` project, relative to the queue file folder. |
| `out` | yes | Output folder, relative to the queue file folder. |
| `target` | no | `generic` (default), `unity`, `unreal`, `gltf` or `usd`. |
| `format` | no | `png8` (default), `png16`, `exr-half`, `exr-float`, `tiff8` or `tiff16`. |
| `size` | yes | Square resolution, 64..=4096. |
| `maps` | no | Selected map names from `basecolor, height, normal, roughness, metallic, ao, orm`; omitted means all seven. |
| `material` | no | Write the portable material description for glTF/USD targets. |

Unknown fields, bad values, duplicate ids, duplicate maps and missing/invalid documents
are rejected before any job runs. `examples/queue/jobs.json` is a four-job example at
128 px.

**State file (`glaze-queue-state`).** Default path `<queue stem>.state.json` next to the
queue file (`--state FILE` or `state_path` overrides). Written atomically after every job
(temp file + rename) with every job record (id, document, out, target, format, size,
status, `wall_ms`, `export_ms`, `output_bytes`, `files`, optional `error`, `resumed`),
totals and timestamps.

**Run.** `glaze queue run <file> [--resume] [--progress] [--state FILE] [--json]`:

- Jobs run sequentially in one process through the same job executor as `glaze batch`.
- `--progress` prints `[start i/N] id` and `[done i/N] id (status)` lines (on stderr when
  `--json` is set so stdout stays valid JSON).
- A stop request (editor **Stop**, or a cancel flag in `run_queue_file`) lets the current
  job finish and marks the rest `cancelled`; state is written for the stop point.
- `--resume` reuses recorded `ok` jobs whose definition matches and whose recorded output
  files all exist with the same size, marking them `resumed: true`; missing or changed
  outputs are rendered again. Without `--resume` every job runs fresh.
- Exit codes: `0` when every job is `ok`; `2` when any job failed, was cancelled or is
  pending; `1` for usage or validation errors (missing file, bad queue, bad document).
- `--json` prints the full summary (`queue_file`, `state_file`, `total_jobs`, `ok`,
  `failed`, `pending`, `cancelled`, `resumed`, `total_wall_ms`, `total_export_ms`,
  `total_output_bytes`, `jobs` plus `exit_code` in CLI output).

**Status.** `glaze queue status <file> [--state FILE] [--json]` reads the queue and the
latest recorded state and reports per-job statuses (default `pending` before the first
run) and totals.

**MCP.** `glaze_queue_run { path, resume?, state_path? }` returns the summary with
`exit_code`; `glaze_queue_status { path, state_path? }` returns the status report.

**Editor.** The **Queue** toolbar tab (`--view queue`, `--queue-file <FILE>` or
`GLAZE_QUEUE_FILE`) opens the Render queue panel: queue file field, Resume checkbox,
Load/Start/Stop (`play-16`/`stop-16`), progress bar, job table with status badges,
summary card (totals, per-job wall/export ms, bytes, resumed marker, errors) and an error
notice. It runs the queue on a background worker thread and can be stopped between jobs.
It stays inside a 1440x900 window; screenshots are `assets/screenshots/queue-dark.png`
and `queue-light.png`.

**Limits.** The queue is sequential in one process. There is no distributed queue server,
job leasing, heartbeat, worker authentication or priority; a farm must split queue files
and collect state/outputs itself. `examples/queue/out/` and `examples/queue/jobs.state.json`
are runtime output, not committed.


## v2.1.0: distributed render queue (`--workers`, `glaze queue worker`)

`glaze queue run <file> --workers N [--listen ADDR]` starts a coordinator TCP listener
(default `127.0.0.1:0`), spawns N local `glaze queue worker` processes and renders the
queue in distributed mode. `glaze queue worker --coordinator ADDR --id NAME` joins from
another machine or terminal; `--workers 0` starts a coordinator with no local workers so
only remote workers serve it (use a fixed `--listen` port).

Each job is split into four pixel tiles (2x2 halves of the output). Workers register
with an id, receive tile tasks, evaluate the job material and return the tile pixels;
the coordinator assembles the maps, exports with the existing pipeline and writes the
state file after every finished job. Job affinity keeps a job's tiles on one worker
where possible; a worker that drops its connection gives its unfinished tile back to the
queue (`requeues` counts these) and another worker can pick it up. With zero connected
workers the coordinator waits `GLAZE_QUEUE_WORKER_TIMEOUT_MS` (default 15000 ms) before
failing unfinished jobs. `--resume` reuses intact `ok` jobs exactly as in sequential
runs. The summary and `queue status --json` add `workers`, `tiles_total`, `tiles_done`
and `requeues`.

The editor Queue panel runs the same coordinator with in-process socket workers, adds a
Workers control (1-8), worker badges, tile progress and requeue count. Sequential stays
the default without `--workers`; `--workers` runs the socket worker registry above.
There is no authentication, TLS, priority or cross-machine state sharing beyond the one
coordinator socket and state file.

## v2.2.0: queue shared secret and optional TLS

The distributed queue protocol is unchanged in shape; v2.2.0 adds authentication and optional transport encryption to it.

```bash
# Coordinator with TLS and a shared secret (local workers)
glaze queue cert --out /tmp/qcert --host localhost
export GLAZE_QUEUE_SECRET='choose-a-strong-secret'
glaze queue run examples/queue/jobs.json --workers 2 --json \
  --tls-cert /tmp/qcert/cert.pem --tls-key /tmp/qcert/key.pem \
  --tls-ca /tmp/qcert/cert.pem

# Remote worker joining over TLS
glaze queue worker --coordinator 127.0.0.1:47800 --id remote-1 \
  --secret "$GLAZE_QUEUE_SECRET" --tls-ca /tmp/qcert/cert.pem
```

- `--secret` (or `GLAZE_QUEUE_SECRET`) is checked with a constant-time compare before the worker is registered. A wrong or missing secret gets `Refused` with reason `invalid shared secret`; no task is sent and the worker returns a clear error.
- `--tls-cert` + `--tls-key` enable TLS on the coordinator. Workers enable TLS and verify the coordinator with `--tls-ca` (fallback `GLAZE_QUEUE_TLS_CA`); `--tls-server-name` (fallback `GLAZE_QUEUE_TLS_SERVER_NAME`) overrides the checked name. `queue run` passes the secret and CA/server name to its local child workers through environment variables, not command-line arguments. The default CA for local workers is the coordinator `--tls-cert`.
- `glaze queue cert --out DIR [--host NAME]` writes a self-signed `cert.pem`/`key.pem` valid for `NAME` (default `localhost`, also `localhost` and `127.0.0.1`). TLS uses pure-Rust rustls 0.23 (ring), rustls-pemfile and rcgen.
- MCP `glaze_queue_run` accepts optional `secret`, `tls_cert`, `tls_key`, `tls_ca` and `tls_server_name` for the local distributed run. The job file schema, tile split, requeue, resume, summary and state file are unchanged.
- **What is still not encrypted or protected:** with TLS on, credentials, task JSON (including document JSON) and tile pixel payloads are encrypted in transit, and the certificate is verified against the supplied CA/name. With TLS off (default), all of it including the shared secret in `Hello` is plain TCP and not encrypted. Queue state and output files at rest are not encrypted. There is no worker authorization beyond the shared secret, no certificate rotation or revocation, and no TLS client certificates. There is no queue priority or heartbeat reconnection.

Tests: `crates/glaze-core/tests/v220_queue_security.rs` (wrong secret refused, TLS wrong secret refused, TLS with 2 workers, bad CA), `crates/glaze-cli/tests/v220_security.rs` and `crates/glaze-mcp/tests/v220_queue_security.rs`. Example material renders through the same batch/queue engine: `examples/materials/v220_scripted_cells.glaze` and `examples/materials/v220_volumetric.glaze`.

## v2.3.0: priority, heartbeat timeout and drain

- **Priority.** Each job may set `"priority"` from -100 to 100 (default 0). Pending jobs run highest priority first; ties keep file order. `glaze queue status` shows non-zero priorities.
- **Heartbeats and stale workers.** Workers send periodic heartbeats. If no heartbeat arrives within `GLAZE_QUEUE_STALE_WORKER_TIMEOUT_MS` (default 5000 ms; CLI/MCP `--stale-timeout-ms`), the coordinator treats the worker as stale, requeues its tiles and records a requeue. Finished workers stop when the queue is empty.
- **Drain.** `glaze queue drain <jobs.json> [--state FILE] [--workers N] [--stale-timeout-ms MS] [--json]` (MCP `glaze_queue_drain`) finishes every remaining job, reuses intact ok jobs, writes the state file and stops workers when the queue is empty. The JSON summary includes `drained`, `exit_code` and `workers_stopped`.
- **Encryption limits stay honest.** Queue files and state and rendered job inputs/outputs at rest are not encrypted. Plain TCP (no `--tls-cert`) sends everything including the shared secret unencrypted. There is no certificate rotation/revocation, no TLS client certificates and no worker authorization beyond the optional shared secret.

## v2.4.0: bake jobs

Batch manifests accept three optional fields per job to bake a texture set instead of an export preset:

- `"bake": true` marks a bake job. Setting `bake_preset` or `bake_format` also marks the job as a bake job.
- `"bake_preset"`: `draft` (256), `game` (512), `hero` (1024) or `film` (2048). `size` / `resolution` can also set the bake size directly; the valid sizes are 256, 512, 1024 and 2048 (default 512).
- `"bake_format"`: `png`, `exr` or `both` (default `both`; `png+exr` is also accepted).
- `out` is the output directory. The job writes `basecolor`, `normal`, `roughness`, `metalness` and `ao` as PNG and/or EXR plus `bake.json`, and reports target `bake` in `batch-report.json`.
- A job cannot set both a v2.3 export `preset` and `bake_preset`; validation rejects that conflict, unsupported sizes and unsupported formats.

```json
{"id": "enamel_bake", "project": "examples/materials/enamel_paint.glaze", "out": "out/enamel_bake", "bake": true, "bake_preset": "game", "bake_format": "both"}
```

Tests: `crates/glaze-cli/tests/v240_bake.rs`.

## v2.4.0: queue auth token, retry/backoff and resume

- `--auth-token` (or `GLAZE_QUEUE_AUTH_TOKEN`) adds a token checked with a constant-time compare before any task is sent. A wrong or missing token gets `Refused` with reason `invalid auth token`. Combine it with `--secret` and TLS for remote workers.
- `--retry-attempts` (default 5) and `--retry-base-ms` (default 100) control worker reconnect retries. The delay doubles per attempt up to a 2000 ms cap; a clean `Shutdown` does not reconnect. A coordinator restarted on the same state file resumes the queue and reuses intact ok jobs.
- MCP `glaze_queue_run` and `glaze_queue_drain` accept `auth_token`, `retry_attempts` and `retry_base_ms`. The editor Queue panel has the matching shared secret, auth token, retry and backoff fields.
- **Limits:** queue files, state and job inputs/outputs at rest are not encrypted; plain TCP sends the shared secret and auth token unencrypted; there is no certificate rotation/revocation or TLS client certificates.
- Tests: `crates/glaze-core/tests/v240_queue_hardening.rs` (auth token, backoff/cap, reconnect after socket loss, retry until the coordinator starts, resume after restart, local TLS + auth token), `crates/glaze-cli/tests/v240_bake.rs`, `crates/glaze-mcp/tests/v240_bake.rs`.

## v2.9.0: streamed jobs, queue logs and spill reporting

- Batch jobs at 2048 px and above on CPU run through the streamed map path; `batch-report.json` per job adds
  `peak_rss_kb`, `memory` (`MemoryReport` with `spill_bytes_written` and `peak_spill_bytes`) and `log`.
- Queue runs (`glaze queue run|drain`, distributed coordinator and the editor Queue panel) write one real log
  file per job into the resolved log folder (`--queue-log-dir`, `GLAZE_QUEUE_LOG_DIR`, Queue panel field with
  Browse/Default; default `batch-logs/` next to the queue file). Logs use the batch log content class and the
  queue report/state names each path in `jobs[].log`.
- `--spill-dir` / `GLAZE_SPILL_DIR` select the streamed spill folder; a file path is refused and the per-run
  `glaze-stream-*` subfolder is always removed after the job.

## v3.0.0: threads and incremental cache in batch and queue reports

- Each batch job and queue job carries the real `threads_used` plus `cache_hits`, `cache_misses`, `cache_hit_ms`
  and `cache_store_ms` in its `memory` block (`batch-report.json`, queue state and JSON summary).
- `--threads N` (global CLI flag or after `glaze batch run`) and `GLAZE_THREADS` set the per-job CPU pool when one
  worker runs; with more than one worker each job stays on one thread. The queue runs jobs sequentially, so each
  job uses the configured thread pool.
- The on-disk incremental node cache is shared across batch and queue runs by default. A rerun after no edit or
  one small parameter edit reports cache hits and load/store timings; `GLAZE_INCREMENTAL_CACHE=0` disables it for
  fresh timings and `glaze cache clear` clears it.
