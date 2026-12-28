# Engineering and agent quality contract

Glaze is a production-minded procedural PBR material authoring tool. This file governs all work, not only visual changes. Follow it alongside `design.md`, `docs/DESIGN.md`, `docs/ROADMAP.md`, `docs/PARITY.md`, `docs/FORMAT.md`, `docs/CLI.md` and `docs/MCP.md`.

## Before changing anything
- Read the relevant implementation, tests, docs, roadmap, decisions, known limitations and recent history before editing. Trace the real workflow from UI/CLI/MCP input through validation, evaluation and output.
- Define acceptance criteria and identify affected crates, file formats, exports, caches, plugins, queue workers and editor states. Prefer the smallest complete change; do not rewrite unrelated systems.
- Pull the latest `main` before preparing or pushing a branch. Never force-push, rewrite history or overwrite commits you did not create. Preserve unrelated user work.

## Functional correctness
- Implement the complete user-visible workflow. Every button, menu item, shortcut, CLI flag, MCP tool, plugin action and progress/cancel control must perform its advertised operation; no dead controls, fake data, placeholder success, hidden stubs or mock-only production paths.
- Validate inputs at boundaries and handle missing, malformed, incompatible, empty, oversized and adversarial inputs. Cover state transitions, undo/redo, cancellation, retries, stale work and failure recovery.
- Keep graph validation strict and errors actionable. Preserve deterministic evaluation, stable ordering and byte-identical outputs where the existing contract promises them.
- Treat previews as previews: final-quality render/export must use the correct quality path and never silently export stale or lower-quality preview data.

## Tests and verification
- Add focused unit and integration tests for changed behavior, including negative and boundary cases. Add end-to-end coverage for important cross-crate workflows.
- Test save/open and format migration round trips, graph edits and undo/redo, node evaluation, map output, export formats, batch/queue resume, CLI JSON and MCP schemas/results where affected.
- Test determinism with reordered inputs, repeated runs and pinned hashes where relevant. Compare output bytes or decoded pixels when quality preservation is claimed.
- Run formatting, clippy with warnings denied, relevant crate/workspace tests, documentation checks and applicable CI workflows. Do not weaken, skip or delete tests to make a change pass.
- Report exact commands and results. State what was not run and what remains unverified; never claim a test, benchmark, platform or GPU was checked when it was not.

## Data integrity, security and reliability
- Preserve existing `.glaze` compatibility and explicit version/migration behavior. Never silently discard unknown or user-authored data. Writes and exports must avoid partial/corrupt destination files; use safe temporary-file/replace patterns where appropriate.
- Treat project files, images, recipes, packs, plugins, queue payloads, network inputs and MCP arguments as untrusted. Validate paths, sizes, schemas, identifiers and resource limits; prevent path traversal, unsafe archive extraction, injection, unintended overwrite and secret leakage.
- Keep plugin and distributed queue trust boundaries explicit. Enforce authentication/authorization and TLS behavior as documented; do not log credentials or sensitive project contents.
- Ensure workers, GPU resources, file handles, temporary spill files and caches are cleaned up on success, error and cancellation. Make retry/resume operations safe and idempotent.
- Surface errors clearly without hiding the original cause. Never report success before the operation has completed and its outputs have been validated.

## Performance and resource use
- Measure representative graph sizes, resolutions, node counts, batch/queue workloads and cache states before making performance claims. Record hardware, OS, build mode, thread count and methodology.
- Watch peak memory, image decode/cache growth, temporary spill storage, GPU allocations, UI responsiveness and background worker contention. Avoid unnecessary full-map copies and unbounded caches.
- Keep long renders and exports off the UI thread, support cancellation, discard stale results and preserve responsive editing.
- Do not trade output correctness, determinism or resource cleanup for an unmeasured speedup.

## User experience and accessibility
- Keep workflows understandable for material authors. Provide useful empty, loading, progress, success, warning and error states; confirm destructive actions and explain invalid operations.
- Support keyboard navigation, visible focus, usable hit targets, readable contrast, text scaling and sensible narrow-window behavior. Tooltips must clarify rather than hide essential information.
- Keep labels, units, channel conventions, colour spaces, bit depth and export options explicit. Avoid ambiguous defaults.

## Visual quality
- Follow the existing GitHub Primer-based visual standard in `design.md` and `docs/DESIGN.md`. Do not migrate Glaze to Spectrum 2 or invent a second theme.
- Use the shared Primer tokens, components and bundled Octicons. Keep light/dark themes and editor chrome consistent; keep graph and material preview surfaces legible.
- Check all four icon insets, icon/label gaps, control padding, border thickness, corner joins, baselines, table alignment, clipping and 1–2 px drift. Verify default, hover, active, focus, selected, disabled, error, empty, loading and progress states.
- Run the actual editor and inspect affected workflows at normal scale and 300–400% close-up. Capture fresh screenshots in both themes and practical window sizes; compare against existing evidence. Fix defects and recapture rather than merely documenting them.
- Do not claim visual verification from a successful build, unit test or headless material render alone.

## Architecture, documentation and completion
- Keep core evaluation independent of UI concerns. CLI, MCP, editor, batch, queue and plugin surfaces should share core behavior rather than reimplementing business logic.
- Preserve documented API, CLI, MCP, plugin and file-format contracts. Update generated docs from their source generators; do not hand-edit generated output.
- Update the roadmap, changelog, decisions, parity matrix, user guide and format/API docs when behavior, compatibility, limits or workflows change. Keep known limitations honest.
- Done means the real workflow works; tests cover success and failure; data, security and cleanup are safe; performance claims are measured; relevant UI and visual QA are complete; docs are current; and CI is green. Summarize changes, tests, measurements, screenshots/platforms checked, limitations and remaining risks.
