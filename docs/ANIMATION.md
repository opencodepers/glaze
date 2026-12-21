# Animated materials

Glaze v1.7.0 can animate numeric node parameters over a timeline and render the
animation from the 3D preview. The timeline is stored in the `.glaze` project as an
optional `animation` object; projects without one load and validate unchanged
(format stays v3).

## Project data

```json
"animation": {
  "duration": 4.0,
  "fps": 24,
  "looped": true,
  "tracks": [
    {
      "node": "material",
      "param": "normal_strength",
      "keys": [
        { "time": 0.0, "value": 0.6, "interpolation": "ease" },
        { "time": 2.0, "value": 2.6, "interpolation": "ease" },
        { "time": 4.0, "value": 0.6, "interpolation": "ease" }
      ]
    }
  ]
}
```

| Field | Range | Meaning |
|---|---|---|
| `duration` | 0.05..=600 s | Length of the loop. |
| `fps` | 1..=120 | Default frame rate for playback and export. |
| `looped` | bool | `true` wraps time into `0..duration`; `false` clamps at both ends. |
| `tracks` | array | One track per node parameter. Node ids and parameter names are checked by validation. |
| `keys` | array | `time` (seconds, `0..=duration`) and `value` (number or array of numbers). Keys are stored sorted by time. |
| `interpolation` | `linear`, `ease`, `hold` | `linear` blends evenly; `ease` uses smoothstep; `hold` keeps the key value until the next key. |

Float and int parameters interpolate numerically; int values are rounded when
applied. Bool, enum and text parameters may be keyed with `hold` only, and their
values must match the parameter type. A track for an unknown node, unknown
parameter, empty key list, duplicate track, duplicate key time, out-of-range time,
unknown interpolation or wrong value type fails validation.

## Evaluation model

`glaze_core::animation::apply_animation(project, time)` returns a project clone with
the animated parameters set to their sampled values at `time`. `evaluate_animated`
evaluates that clone. The stored graph is never changed by playback.

## Editor timeline

Open the **Timeline** tab in the centre of the editor (or start with `--view timeline`).
The tab shows the timeline editor above the live 3D preview:

- **Transport:** Play/Pause, Stop, Loop range toggle, scrub time, loop range
  (duration), FPS, current frame badge.
- **Scrub bar:** draggable playhead with one tick per keyframe (green = linear,
  blue = ease, amber = hold).
- **Tracks:** each track lists its keys with editable time, value and interpolation
  (`linear`, `ease`, `hold`), a remove-key button and a remove-track button.
- **Add track:** choose a node and one of its numeric parameters, then press
  **Key at playhead** to insert or update a key at the current time. **Seed demo**
  creates two example tracks on the first numeric parameters of the graph.
- **Playback:** the 3D preview worker renders the animated project in real time.
  Every frame is evaluated and rasterised on the background `glaze-preview3d`
  thread, so the UI stays interactive; dragging still moves the light.

## CLI

```
glaze animate <FILE> --out <DIR> [--format png|mp4|gif|all] [--fps N] [--frames N]
              [--preview-size N] [--mesh sphere|plane|cube] [--env studio|outdoor]
              [--light-yaw DEG] [--light-pitch DEG]
              [--displacement S] [--midlevel M] [--density D]
              [--normal opengl|directx] [--size N] [--json]
```

- Writes `frames/frame_0000.png`, `frame_0001.png`, ... under `<DIR>`.
- `--format mp4` or `all` encodes `<slug>.mp4` (H.264, `yuv420p`, `+faststart`) with
  `ffmpeg`; `--format gif` or `all` writes a looping palette-optimised `<slug>.gif`.
  `ffmpeg` must be on `PATH`; `--format png` needs no ffmpeg.
- Frame time: looped timelines use `frame / fps`; non-looped timelines spread the
  frames evenly over `0..duration`. Default frame count is `round(duration * fps)`.
- A wgpu adapter is needed (Vulkan, Metal or DX12). The JSON output reports the
  adapter and whether it is a software rasteriser.

Example:

```sh
glaze animate examples/materials/animated_ceramic.glaze --out out/anim --format all
```

## MCP

`glaze_animate` takes `path`, `out_dir` and optional `format`, `fps`, `frames`,
`preview_size`, `mesh`, `environment`, light angles, displacement settings and
`size`. It renders the same frames and files as the CLI and returns the frame
pattern, output files, adapter and software flag.

## Limits

- Only numeric parameters (float and int) interpolate; bool/enum/text use `hold`.
- Vector/colour parameters are not animated in the editor UI; keyframe values in
  the JSON may be number arrays.
- Animation is evaluated on the CPU per frame. Rendering uses the same wgpu path as
  the 3D preview; on a software Vulkan adapter (llvmpipe) per-frame time is slower
  than on a hardware GPU (see [BENCHMARKS.md](BENCHMARKS.md)).
