# Glaze design and visual-quality standard

This is the contributor and agent contract for Glaze's native Rust/egui material editor. It supplements `docs/DESIGN.md`, which remains the detailed UI and brand reference.

## Visual identity: GitHub Primer

**Preserve Glaze's existing GitHub Primer-based editor. Do not replace it with Adobe Spectrum 2, a different design system, raw egui defaults or a generic node-editor theme.**

- The native Primer token and theme implementation is `crates/glaze-app/src/primer.rs`; follow its light/dark palettes, type scale, spacing, radii and component drawing rules.
- Use the embedded GitHub Octicons from the repository's existing icon assets and rendering path. Do not use typed glyphs, emoji, icon fonts or substitute icon sets.
- Reuse the existing Primer components and visual patterns for panels, tabs, fields, buttons, node cards, inspector controls, profiler tables, dialogs and status elements.
- Keep both themes first-class. Maintain the distinction between application chrome and the node graph/material preview surfaces.
- Avoid gradients, glows, glass effects, arbitrary shadows and unrelated colour accents. Functional colour should communicate state or selection, not decorate the interface.

## Precision is part of correctness

- Use the existing Primer-derived spacing, control sizes, radii, borders and type roles. If a shared value is missing, add it centrally to the theme/component layer.
- Equivalent controls must have consistent padding, gaps, heights and alignment across the editor.
- Centre Octicons optically within hit areas. Check the gap between each icon and all four edges of its containing button or border; never allow an icon to touch one side while having visibly different clearance on the others.
- Keep icon-to-label gaps consistent and align icon/text pairs as one visual unit.
- Check label baselines, numeric value alignment, node title alignment, table columns and panel edges.
- Prevent clipped text, overlapping node labels, uneven border insets, doubled outlines, inconsistent strokes, broken corner joins and accidental 1–2 px drift.
- Hover, pressed, selected, disabled, focus and error states must not cause unintended component movement.

## Typography and dense information

- Follow the type scale and system font behavior in `docs/DESIGN.md` and `primer.rs`. Do not introduce per-panel font choices.
- Keep headings, body text, labels, metadata, numeric readouts and monospace values in their established roles.
- Use consistent tabular alignment for numeric data and graph/profiler tables.
- Truncation must be intentional and expose the full value through the established tooltip or detail interaction.
- Keep dense panels readable without arbitrary shrinking, clipping or unexplained ellipses.

## Component and state coverage

Inspect the main shell, toolbars, node graph, node cards, graph wires and ports, inspector, layers, previews, library, batch, queue, profiler, export dialogs, status bar and any affected panels.

For changed components, check applicable default, hover, active, focus, selected, disabled, error, empty and loading states in both light and dark themes. Verify keyboard focus, navigation and hit targets. The graph canvas and 3D preview must remain legible alongside the surrounding Primer chrome.

## Required visual QA

1. Run the real Glaze editor and inspect the actual graph, inspector and preview. A successful build or rendered material alone is not a UI review.
2. Capture fresh screenshots of the affected view in both themes and at the established 1440×900 and 1280×800 window sizes where available. Include every new state (empty, working, error, done, selected, etc.).
3. Compare captures with the existing Primer screenshots and previous baseline; inspect at 1:1 and then zoom affected regions to 300–400%.
4. Check all four icon insets, icon-to-label gaps, padding, text baselines, node/card edges, table alignment, focus rings, clipping and 1–2 px offsets.
5. Compare repeated controls side by side in different panels and in the relevant workbench or gallery specimen.
6. Fix all visible defects, retake screenshots and reinspect. Record significant findings and fixes in `docs/DESIGN.md` or the repository's existing visual evidence documentation.
7. Run the repository's formatting, clippy, test, editor screenshot and CI checks for the changed scope. Do not claim screenshot or runtime verification that was not performed.

## Definition of done

A UI change is complete only when it follows Glaze's existing Primer-based theme and icon rules, has consistent icon spacing, borders, padding and typography, has no visible clipping or alignment defects, covers relevant states and themes, and has fresh inspected screenshot evidence. Preserve the engine's deterministic behavior and keep all non-UI functionality unchanged.
