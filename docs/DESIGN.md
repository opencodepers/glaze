# Glaze UI standard: GitHub Primer

Glaze follows the GitHub Primer design system in the native editor (`glaze-app`). Primer React cannot be embedded in a Rust/egui application, so the editor ports Primer tokens and components into a native `primer` module (`crates/glaze-app/src/primer.rs`). The editor stays a single Rust binary for Linux, macOS and Windows with no web wrapper and no Python.

## Sources

| Package | Version | What Glaze uses |
|---|---|---|
| `@primer/primitives` | 11.10.1 | Functional light and dark colour roles from `dist/css/functional/themes/light.css` and `dark.css`, type scale, 4px spacing scale, border radii and control sizes from the base size/typography/radius CSS. |
| `@primer/octicons` | 19.44.0 | Real SVG paths copied to `crates/glaze-app/assets/octicons/` (with the Octicons licence), pre-rendered locally to white 64px PNGs in `assets/octicons-png/` and embedded in `primer_icons.rs`. Icons are tinted at draw time with Primer foreground tokens. |

No new runtime crate is required for the theme: the tokens are constants in `primer.rs`, and the icons are embedded PNG bytes. The SVGs are kept in the repository so the tokens and paths can be audited against the upstream packages.

## Tokens

- **Colour roles:** foreground (`default`, `muted`, `onEmphasis`, `accent`, `success`, `attention`, `danger`, `disabled`, `done`, `neutral`); backgrounds (`default`, `muted`, `inset`, `emphasis`, `inverse`, accent/success/attention/danger muted and emphasis, `disabled`, `neutralMuted`, `doneMuted`, `overlay`); borders (`default`, `muted`, `emphasis`, `disabled`, accent/danger/success/attention roles, `translucent`); controls (rest/hover/active/selected/disabled backgrounds, foregrounds and borders, checked backgrounds, switch track and knob); canvas roles derived from the same neutrals and accents (`canvasBg`, `canvasGrid`, `nodeBg`, `nodeHeader`, `nodeBorder`, `nodeSelected`, `nodeError`, `wire`, `wirePending`, `portMissing`, `codeBg`). Light and dark values live in `Palette::light()` and `Palette::dark()`; unit tests pin the key roles to the upstream hex values.
- **Typography:** Primer type scale tokens 12, 14, 16, 20, 32 and 40px (`TEXT_XS` to `TEXT_DISPLAY`), with body 14px, small 12px and headings 16px semibold. Primer's system stack is used: platform UI sans and monospace fonts are loaded when present (Segoe UI on Windows, SF Pro/Helvetica on macOS, Noto/Liberation/DejaVu on Linux) with egui's bundled fonts as fallback. Mona Sans is not bundled; no font file is shipped.
- **Spacing:** Primer 4px base scale: 4, 8, 12, 16, 20, 24 and 32px (`SPACE_1` to `SPACE_8`). Panels use 8–12px gutters, cards 16px inner padding and dialogs 16px margins.
- **Radii:** 3px small, 6px medium/default, 12px large (dialogs and windows). Buttons and inputs use 6px, badges and small controls use 3px, popups 6px.
- **Control heights:** 28px small, 32px medium, 40px large. The editor uses 28px small buttons and 32px default buttons, inputs and tabs.
- **Elevation:** floating windows and dialogs use a soft dark shadow; resting cards use a 1px border instead of a shadow.

## Components

All components are drawn by `primer.rs` with egui's painter so they match Primer's shape, spacing and states in both themes:

- **Buttons:** default (control background, border, 6px radius), primary (Primer green with semantic success text/border), danger (neutral resting, danger hover/active), invisible (toolbar icon buttons), small 28px, icon buttons (20px tiny, 28px small, 32px medium) and disabled states. Focus is shown with a Primer focus outline.
- **Underline navigation tabs:** used for Layers/Post/Groups/Plugins/Library/Batch and for System/Light/Dark appearance selection, with Primer's active underline colour.
- **Toggle switch and checkbox:** 32×20px switch with 16px knob and checked accent track; 16px checkbox with accent fill and an Octicon check mark.
- **Text input:** 32px height, 6px radius, control background and border, focus accent border and focus outline, hint text in the muted foreground.
- **Selects, sliders and drag values:** styled through the Primer `Visuals` and `Style` mapping (control surfaces, borders, selection, slider rail and handle, rounded popups and menus).
- **Badges:** small pill labels (3px radius) with neutral, accent, success, attention or danger token pairs.
- **Notices:** info, success, warning and danger callouts with the matching Primer icon, muted background, border and foreground.
- **Cards, list rows and panels:** bordered cards, list buttons with hover/selected states, underline separators, muted captions, semibold subheadings and panel headers with a muted Octicon.
- **Progress bars:** 8px tall rail with accent fill and rounded ends.
- **Dialogs:** 12px radius overlay surface, border, floating shadow and a Primer title row with an Octicon close button.

## Where Primer is applied

- **Toolbar:** two Primer rows: workflow mark, project name and badges, quick appearance toggle (sun/moon Octicons) and Settings button, then New / From preset / Open / Save / Export / Undo / Redo / Fit plus underline panel tabs.
- **Node canvas:** inset canvas background and grid, node cards with tinted headers, category accent stripe, selected and error borders, muted wires and labels. Port and category colours come from the active palette.
- **Layers panel:** panel header, tiny Octicon controls, toggles, text inputs and token colours.
- **Parameter inspector and project settings:** grid rows, text inputs, toggles, reset icon button, semantic notices and badges.
- **Error list:** danger notice cards with Octicon alert, Locate button with location icon and token-coloured text.
- **Design panel:** Primer dialog with prompt text input, seed input, variants select, quick prompt buttons, real variant thumbnail cards with selected accent border and badges, Previous/Next buttons, primary Insert and Replace buttons, and Primer info/success/warning/danger notice states. Octicons only; no typed glyphs or emoji.
- **Library, Batch, Groups and Plugins panels:** panel headers, cards, badges (including Octicon star/heart ratings and favourites), toggles, progress bar, table/grid surfaces, notices and icon buttons.
- **Export dialog and Settings window:** Primer dialog frame, title row, grid, toggles, cards, progress/notice/result states and icon buttons.
- **Status bar:** muted info Octicon, status text and zoom/pan caption.

Native OS file pickers (`rfd`) are used for Open, Save, Browse and pack import/export; their chrome belongs to the operating system.

## Icons: real Octicons only

Every icon in the editor is a real `@primer/octicons` 19.44.0 16px glyph from `assets/octicons/`, embedded as a white PNG at 64px and painted with the active Primer foreground colour. The UI contains no typed icon glyphs (no triangles, crosses, stars or arrows used as icons) and no emoji. Text punctuation such as middle dots and percent signs stays plain text.

## Light, dark and system appearance

- The default mode is **System**: the editor follows `egui`'s system theme (`ctx.system_theme()`) and switches when the OS appearance changes.
- **Light** and **Dark** explicitly override the system setting. The choice is saved to `glaze/settings.json` in the platform config folder (`%APPDATA%` on Windows, `~/Library/Application Support` on macOS, `~/.config` on Linux). `GLAZE_SETTINGS_PATH` overrides the file path.
- Settings are at **Settings** in the toolbar (`--view settings` on the command line): System, Light and Dark tabs plus a card with the resolved theme badge, current mode and palette swatches for foreground, muted, canvas, accent, success, attention and danger.
- A quick toolbar icon toggles between light and dark without opening Settings.
- `glaze-app --theme system|light|dark` overrides the saved mode for one run; automated runs never write the settings file.
- Both palettes are contrast-checked by token tests against Primer's functional values, and the UI smoke tests capture and compare light and dark screenshots.

## Verification

- Unit tests in `primer.rs` pin the key light/dark tokens, theme parsing/resolution, type/spacing/radius/control scales and the embedded Octicon set.
- `crates/glaze-app/tests/ui_smoke.rs` runs the real window under Xvfb and checks light and dark screenshots together with the Settings view.
- The CI editor job captures `editor-light.png` and `editor-dark.png` from the real app under Xvfb with Mesa llvmpipe (software Vulkan) on the GitHub Actions Ubuntu runner. The two screenshots are added to the Showcase inventory. No hardware GPU timing is claimed, and no timing number in this release was measured on the benchmark VM `358t8yl4um` (software Vulkan only).

## Limits

- Primer React components themselves are not used; this is a native port of Primer tokens and component visuals to egui. Primitive components not present in the editor (for example date pickers or action menus) are not ported.
- Mona Sans is not bundled. The editor uses the platform UI font stack with egui's bundled fallback; glyph shapes therefore vary slightly by operating system.
- Octicons are embedded as pre-rendered 64px white PNGs rather than parsed at runtime from SVG; the source SVGs and version are committed for audit.
- Native file dialogs are OS-provided and do not follow Primer colours.
- Screenshots and UI verification ran only under Xvfb with llvmpipe on Linux. macOS and Windows builds are produced by CI but were not launched here.

## v1.8.0 panels

- **Curves** (`AppView::Curves`): a Primer card with an interactive curve editor canvas (drag, add and remove points), Octicon buttons for Linear, Ease, S-Curve, Invert and Reset, path lists for `spline_warp`/`shape_path`, and a node selector. Uses the same tokens, control heights and focus colours as the node editor in light and dark themes.
- **Presets** (`AppView::Presets`): Primer cards for saving a material or graph preset, the stored preset list with kind badges, and Octicon actions (open, insert, export, import, remove) with a status line.
- **2D map set** inside the 3D preview tab: a grid of seven map thumbnails (basecolor, height, normal, roughness, metallic, AO, ORM) with a show/hide toggle and 1x1/2x2 tiling toggle, next to the 3D render. All controls use Primer buttons and Octicons; no typed glyphs or emoji.
- New screenshots from the real app under Xvfb with llvmpipe: `curve-editor-dark.png`, `curve-editor-light.png`, `map-set-preview-dark.png`, `map-set-preview-light.png`, `presets-dark.png`, `presets-light.png` in `assets/screenshots/`.

## v1.9.0 controls

- **Settings - Evaluation section:** Primer underline tabs with real Octicons for Auto (`sync-16`), CPU (`cpu-16`, added from `@primer/octicons` 19.44.0 to `assets/octicons/` and `assets/octicons-png/`) and GPU (`project-16`), a caption, and a Primer card with a badge and the description of the selected policy. The choice is saved as `eval_device`.
- **Layers panel - Flatten:** a Primer small button with the `container-16` Octicon in the Layers header, enabled only when the stack has at least one layer, disabled otherwise. No typed glyphs or emoji.
- New screenshots from the real app under Xvfb with llvmpipe: `settings-evaluation-dark.png`, `settings-evaluation-light.png`, `layers-flatten-dark.png`, `layers-flatten-light.png` in `assets/screenshots/`.

## v2.4.0 design notes: Bake panel and CI capture guard

**Bake panel.** The editor `--view bake` (`AppView::Bake`) reuses the centre workspace: a toolbar card with preset tabs (Draft 256, Game 512, Hero 1024, Film 2048), PNG / EXR / Both format tabs, OpenGL / DirectX normal tabs, output directory and a primary **Bake** button; below it a basecolor preview, per-map byte table and a report card with evaluation, encode and total milliseconds plus map and manifest byte totals from `BakeReport`. It calls `bake_project` and reads `basecolor.png` back through the existing PNG preview loader into an egui texture. All colours come from `primer::pal` tokens for light and dark, all icons are Octicon SVGs (`package-16`, `image-16`, `sliders-16`, `sync-16`), and no typed glyphs or emoji are used.

**Queue auth fields.** The Queue panel adds shared secret, auth token, retry attempts and backoff inputs to the existing queue card, with `Auth token on/off` and `Retry N x M ms backoff` badges. The values go into `QueueSecurity` on the background worker thread; the auth token and secret are passed to local child workers via environment variables, never as command-line arguments.

**CI capture guard.** The Xvfb + Mesa llvmpipe screenshot path can die with SIGSEGV (exit 139) during startup or teardown, intermittently. The guard `scripts/capture-shot.sh` removes stale output, runs the wrapped command, accepts only exit 0 plus a non-empty PNG-signature file, retries up to `CAPTURE_SHOT_ATTEMPTS` (default 3) with `CAPTURE_SHOT_RETRY_DELAY` seconds between tries, and fails with the wrapped command's exit code when all attempts fail. It deliberately does not hide persistent crashes. `scripts/test_capture_guard.sh` covers retry after exit 139, the attempt cap, empty and invalid output rejection and first-try success; CI runs it in the docs job and routes all 24 screenshot captures through the guard.

## v3.3.0 Design panel tabs

The Design panel keeps its Primer tokens, Octicon-only icons, light/dark themes and keyboard reachable controls, and adds four tabs:

- **Generate** — v3.2 prompt-to-graph flow plus star rating (0–5) and **Save variant to library**. Saving validates the selected variant, writes `<library>/saved/<slug>.glaze`, scans the library index, writes a thumbnail and applies the optional star rating.
- **Compare** — up to three variants side by side as 1024 px lit previews rendered on CPU through `render_lit_preview`, each with noise family, seed, wear, node count and a save button. Loading, error and unavailable states are explicit.
- **Queue** — multi-prompt queue with one row per prompt: `queued`, `working`, `done`, `fallback` or `failed`. **Stop** cancels the working row and leaves queued rows queued. Each finished row has an **Open** button that imports it as a new unsaved project in one undo step.
- **Recipes** — searchable recipe browser with built-in and **user-supplied** badges, skipped-file reasons, counts and **Use prompt**.

The panel uses a 880x760 default window at (280, 34) with a 760 maximum height, so it fits 1440x900 and 1280x800. User-supplied recipes are listed first in the recipe browser so their badge is visible without scrolling. Screenshot states: `--design-state browser|compare|queue|saved` (in addition to the v3.2 states). New 1440x900 screenshots in both themes: `design-browser`, `design-compare`, `design-queue`, `design-saved`.

## v3.4.0 Design panel: Blend tab and Save as recipe

- **Blend tab.** The Design panel tab row adds **Blend** with the `stack-16` Octicon. It uses the same Primer card, badge, notice, combo, slider and button primitives as the other tabs. Each material gets one card-like row: a semibold name, **base** or **layer N** badge, material node id badge, then a labeled control line with **MASK** (combo), **WEIGHT** (slider, 0.00–1.00, two decimals) and **MODE** (combo from `LAYER_BLEND_MODES`). Base rows show read-only badges (`Base - unmasked`, weight 1.00, mode `normal`). The header carries row and material count badges, a **fallback row** badge when the prompt fell back, and Undo/Redo buttons with the undo-depth badge. Warning notices carry fallback reasons; danger notices carry layer edit errors. Empty, loading and error states use a notice or card with a **Go to Generate** button. No typed glyphs or emoji are used.
- **Save as recipe card.** On the Generate tab above the variant grid, a compact card has a title with `download-16`, a `glaze-recipe v1` badge, one caption paragraph, labeled NAME and KEYWORDS text fields, a primary **Save as recipe** button and success/danger notices. Keeping the card above the variant grid makes it visible at 1440x900 and 1280x800 without scrolling.
- **Screenshot states.** `--design-state blend` inserts a layered project and opens the Blend tab; `blend-empty`, `blend-loading`, `blend-error`, `blend-fallback` and `save-recipe` cover the other states. Fourteen 1440x900 screenshots in both themes are captured by `scripts/showcase-capture.sh` and checked by `scripts/showcase-inventory.sh`.

## v3.5.0 design notes: Variations, seam proof and export presets

- **Recipes tab Variations.** The section uses the same Primer card, badge, notice, text field, combo and primary button primitives as the rest of the Design panel. Count and seed sit on one labeled control line; Run and **Save variation to library** follow. The compare grid shows up to four 512 px previews in one row at 1440x900, each card with a seed, changed-parameter list and truncated SHA-256. Empty, working, error and done states are explicit. The done notice shortens the output path to its folder name so it fits without clipping.
- **Seam proof row and popover.** The status bar reserves fixed room for the seam control and the right-hand cache/history/zoom cluster, and truncates the long left status text so nothing overlaps. The seam button uses an Octicon `check-circle-16` in `fg_success` for pass and `alert-16` in `fg_attention` for warning. Its popover lists overall mean/max/percent over threshold and one row per map with a pass/fail badge. It is keyboard reachable and closes with Escape.
- **Export presets section.** The Export dialog has a labeled **Export presets** group with a combo, **Delete** and **Save preset...**. Save preset swaps in an inline name field with **Save** and **Cancel preset...**; errors and saved/deleted notices use Primer danger/success notices. The dialog is scrollable within the 900 px window height and all controls are reachable by Tab and keyboard activation.
- **Primer and Octicons only.** No typed glyphs or emoji are added. Screenshot states: `variations-empty|working|error|done|saved`, `seam-state pass|fail|details|fail-details` and `export-state presets|preset-apply|preset-save|preset-error|preset-saved|preset-deleted`.

## v3.6.0 design notes: curve editor, graph tools and toolbar fit

- **Curve editor canvas.** The inspector moves curve, path and Bezier editors above the parameter rows so the canvas is visible without scrolling at 1440x900 and 1280x800. The canvas uses Primer `bg_muted`, `border_muted`, `fg_accent` and `bg_default` tokens, a 0.1 grid, 220 px square plot, Octicon buttons (Add point `plus-16`, Remove point `trash-16`, Reset `sync-16`) and a Presets menu. The selected point is a filled accent circle; drag, double-click, right-click/Delete, Shift snap, arrow keys and text entry share the same strict validator. Errors use a Primer danger notice with the failing point index, empty state uses an info notice, and invalid text leaves the last valid project value untouched.
- **Graph menu and dialogs.** A **Graph** menu button in the toolbar opens Primer-dialog windows titled Tidy graph, Find unused nodes and Collapse to group. Notices use Primer info, warning, success and danger kinds; node counts and node ids are named before confirming. The dialog has a primary action and Cancel/Close, both keyboard reachable. Tidy and Collapse record one undo step.
- **Toolbar fit at 1440 px.** Row 2 tightens item spacing to 3 px and shortens the Preset control to 84 px so New through Queue fit within 1440 px without Export overlapping Design. Checked in the recaptured 1440x900 screenshots in both themes.
- **Screenshot states.** `--curve-state default|edited|empty|invalid|out-of-range` selects a curve node and shows that state; `--graph-state tidy-confirm|tidy-done|unused|collapse-confirm` opens the matching graph dialog/result. Nine new pairs (18 files) at 1440x900 in both themes: `curve-default`, `curve-edited`, `curve-empty`, `curve-invalid`, `curve-out-of-range`, `graph-tidy-confirm`, `graph-tidy-done`, `graph-unused`, `graph-collapse-confirm`.

## v3.7.0 design notes

- **Previews live under the ports.** A node card keeps its title, category stripe, ports and rows at the top and adds the preview image below them, so ports stay easy to hit at 64/96/128 px and the canvas remains readable at 1440x900 and 1280x800. Preview images use one persistent off-thread worker with a persistent incremental evaluator, so warm previews hit the cache and the UI thread only submits jobs and receives finished textures.
- **Levels editor opens first.** When a levels-family node is selected the right panel shows the inspector before the preview and hides the channel cards, matching the curve editor. The histogram is drawn from the connected input's real pixels with the same paint helper as the preview-panel histogram, so handles, bars and numeric fields read as one control.
- **Map histogram is part of Live preview.** The selected map's 32-bin histogram and stats sit directly under the Live preview header, before the lit image, so they are visible without scrolling at 1440x900.
- **Primer tokens and Octicons only.** All new controls use existing Primer palette tokens, card/badge/notice primitives and Octicon SVG helpers (`graph-16`, `image-16`); no typed glyphs or emoji were added.

## v3.8.0 design notes

- **Layers panel layout.** The panel header holds the Layers icon/title and **Add layer**. **Flatten stack** lives on its own row below with the `container-16` Octicon, enabled only when the project has a layer stack. The result notice sits directly under the button: Primer Success with node/connection counts before -> after and pruned nodes, or Primer Danger with the refusal reason. The selected layer inspector and node list stay unchanged. Screenshots `v380-flatten-before`, `v380-flatten-after` and `v380-flatten-refused` verify both themes at 1440x900.
- **Flatten graph view.** After flattening, the Graph canvas shows the plain chain of `layer_blend` nodes ending in the new `material`; Channels, histogram and live preview update from the new final material without a visual change in output. The success notice says Undo restores the stack; one undo brings the layer rows back.
- **Group editing feedback.** The Groups panel shows the edit notice at the top, above the nested-editing card, so the result of a definition edit is visible without scrolling. The nested group view keeps the **Back** control and the graph title bar; the moved node stays selected. Screenshot `v380-group-edit` uses previews Off in the nested view because definition internals are not evaluated as a standalone material.
- **Icons.** Only Octicons (`stack-16`, `container-16`, `workflow-16`, `chevron-left-16`, `trash-16`, `plus-16`) are used; no typed glyphs or emoji.


## v3.9.0 design notes

- **Profiler window.** The node profiler is a Primer dialog window (900 px default width, 630 px content height, top-left at 200,108) that fits 1440x900 and 1280x800 without covering the toolbar. The header has the `cpu-16` Octicon, title, `v3.9.0` badge and close button; a caption states that profiling never changes rendered map bytes. Controls hold a resolution combo (64/128/256/512 px), the primary **Run profile** button and a keyboard hint.
- **Summary and hotspots.** Five equal metric cards use `bg_muted`, `border_default` and Primer foreground roles for graph total, parallel share (waves and max parallelism), node total, evaluated count and cache hits. A map-hash badge row names the pinned maps. The **Hotspots** card uses `crosshairs-16`, the attention colour and shows the top two hotspots with rank badge, mono node id, type badge, time/share and the suggestion line; the caption says the top two are shown and the full list is in the CLI and MCP report. No advice is generated beyond measured times and direct connections.
- **Table.** The per-node table has seven fixed-width columns (order, node, type, wave, time, share, state), fixed 200 px vertical scroll region, sortable header buttons with `arrow-up-16`/`arrow-down-16`, Primer share bars and `evaluated`/`cached` badges. Hot rows use `bg_attention_muted`, `fg_attention` and a 3 px attention strip; selected rows use `bg_accent_muted` and an accent strip. Only Primer tokens and Octicon SVGs are used, with no typed glyphs or emoji.
- **States and keyboard.** Empty shows a centred card with the `cpu-16` icon and primary action. Working shows an info notice, an animated progress bar and honest wait text while a background worker runs the real evaluator. Error shows a danger notice with the real failure message and **Try again**. Done shows the summary, hotspots and table. Keyboard controls: `R` run, `1`-`7` sort, `Up`/`Down` select a row, `Esc` close; header buttons are real widgets and rows are clickable.
- **Automation.** `--profile-state empty|working|error|done|sorted` drives screenshots and smoke tests. Done and sorted run a real profile at 256 px synchronously with a fresh cache so the screenshot shows evaluated rows, attention highlighting and share bars; sorted sets the table to node-id ascending. The error state requests an out-of-range real resolution so the shown message comes from the evaluator error path.
