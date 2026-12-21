# Glaze progress

Status of the v1.6.0 line. Everything listed as shipped is covered by tests in the workspace suite and, where a GPU is needed, exercised on the GitHub Actions Ubuntu runner with Mesa llvmpipe (software Vulkan). `glaze_core::VERSION` and the workspace version are `1.6.0`.

## Shipped in v1.6.0

| Area | Status | Where |
|---|---|---|
| Channel node (`channel`) writing base colour, roughness, metallic, height or normal | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs` (`resolve_material`, `CHANNEL_NAMES`, `ChannelInfo`) |
| Channel resolution priority: material node base, Channel nodes override in order; neutral base without a material node; normal generated from height | Shipped | `crates/glaze-core/src/eval.rs`, validated in `crates/glaze-core/tests/v160_features.rs` |
| Channels panel in the inspector with a thumbnail, source and `Channel node` badge per channel | Shipped | `crates/glaze-app/src/app.rs` (`channels_panel_ui`) |
| Channel set export: separate PNG files + `channels.json`, or one stored ZIP with CRC32 | Shipped | `glaze_core::export::export_channel_set`, CLI `glaze channels`, MCP `glaze_export_channels` |
| Real wgpu 3D PBR preview on sphere, plane and cube | Shipped | `crates/glaze-render/src/p3d.rs` (`render_mesh_preview`) |
| Studio and outdoor environments, draggable light, correct roughness/metallic/normal/AO | Shipped | `crates/glaze-render/src/p3d.rs`, editor 3D tab in `crates/glaze-app/src/app.rs` |
| Background 3D worker so the editor stays responsive | Shipped | `spawn_preview3d_worker`, `poll_preview3d` in `crates/glaze-app/src/app.rs` |
| One-click Unity, Unreal and glTF presets at 1024, 2048 and 4096 | Shipped | `glaze_core::export::export_preset`, export dialog preset buttons, CLI `glaze preset`, MCP `glaze_export_preset` |
| Streaming evaluation at 2048/4096 (tiled/memory-aware path) | Shipped (existing) | `glaze_core::eval::evaluate_auto` / `evaluate_streaming`; used by preset, channel and CLI exports |
| Node parity additions: `slope_blur`, `non_uniform_blur`, `quantize`, `custom_function`, `channel` | Shipped | `crates/glaze-core/src/nodes.rs`, `eval.rs`; 82 built-ins |
| Existing parity nodes: `curve`, `warp`, `histogram_scan`, `normal_from_height` | Verified present | node library and NODES.md |
| Docs, generated references, screenshots, benchmark, tag and release | Shipped in v1.6.0 | this repo; see [releases/v1.6.0.md](releases/v1.6.0.md) |

## How to verify v1.6.0 locally

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
bash scripts/check-docs.sh
glaze nodes | head                      # 82 built-in nodes
glaze preview3d examples/materials/engine_trim.glaze --out /tmp/trim3d.png --mesh sphere --env studio
glaze preset examples/materials/engine_trim.glaze --preset unity --size 1024 --out /tmp/trim_unity
glaze channels examples/materials/engine_trim.glaze --packed --out /tmp/trim_channels
```

A wgpu adapter (Vulkan, Metal or DX12) is needed for `preview3d` and `preview --mode lit`; map and preset export work without one. The benchmark that names the machine is committed as `benchmarks/preview3d-v1.6.0.json` and summarised in [BENCHMARKS.md](BENCHMARKS.md).

## Open items after v1.6.0

- Optional GPU compute path for material evaluation with CPU fallback (only previews use wgpu; channel evaluation is CPU).
- Cross-project plugin packs / plugin registry (node and material packs are shipped; plugins remain folder-local JSON).
- Distributed render queue with leasing and heartbeat (the headless worker remains a single job-file process).
- Flattening a layer stack into one material; free-form editing inside group definitions.
- Licensed Mona Sans bundle for exact Primer glyph shapes on every OS.
- 3D preview extras not in v1.6.0: HDRI environment maps, shadows, screen-space reflections, tessellation/displacement, and saving 3D preview settings with the project.
- Additional Substance Designer parity nodes: FX-Map-style iterators, more shape/spline primitives, dedicated PBR utilities and pixel-processor scripting. Remaining gaps are listed in [NODES.md](NODES.md) and [PARITY.md](PARITY.md).
