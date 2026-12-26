# Fork Roadmap (fosfora_plus)

Own-feature fork of [kevinraymond/fosfora](https://github.com/kevinraymond/fosfora) upstream.
This file tracks what the fork adds on top of upstream, what is already done,
and what is planned — so sessions can pick up without re-deriving the plan.

Upstream rules still apply to anything we might send back: see `CLAUDE.md`
(commit hygiene, changelog style, no AI attribution).

## Done — batch 1 (session 1)

### 1. Chain-editor shortcut `C` → `N`, chord gating
- `C` opened the chain editor on *every* C press, including `Ctrl+C` — the
  global handler ignored modifiers entirely.
- winit 0.30 `KeyEvent` carries no modifier state, so `main.rs` now tracks
  Ctrl/Alt/Super/Shift from the modifier keys' own press/release events and
  resets on focus loss.
- `keys::pressed` takes the tracked state: any Ctrl/Alt/Super chord is passed
  to the OS/egui; the app's only chord is `Ctrl+S`. Bare keys (incl. Shift)
  behave as before.
- Chain editor is now `N` ("nodes"). Labels updated: `Edit chain` button,
  status-bar hint, both tour texts, README, QUICK-REFERENCE.
- Files: `main.rs`, `frontend/keys.rs`, `ui/shell.rs`, `ui/panels/status_bar.rs`,
  `ui/tour.rs`, `README.md`, `docs/QUICK-REFERENCE.md`.

### 2. `Ctrl+S` saves the working state
- Named **user** preset → overwritten in place (same as the panel's Update).
- Built-in, restored `(Session)`, or nothing loaded → **"Save preset as…"**
  dialog (focused name field, Enter saves, Esc/Cancel closes, empty name
  disabled). Built-ins can never be overwritten (store refuses the name).
- Files: `app.rs` (`request_save`, `save_as_open`/`save_as_name`),
  `frontend/interface.rs` (`save_as_dialog`), Esc ladder in `keys.rs`.

### 3. Session autosave + restore
- New module `preset/session.rs`: while `PresetStore::dirty`, the working
  state is captured (`App::capture_preset`, the same `Preset` an explicit save
  writes) and atomically snapshotted to `session/autosave.json` every
  `AUTOSAVE_INTERVAL_SECS` (30 s, one rolling file — no storage growth).
- Snapshot is versioned; NaN/Inf content is rejected (same guard as presets),
  outdated/unreadable files are removed instead of blocking new snapshots.
- **Restore**: next launch loads the snapshot back — under its original name
  if it had one (in-memory replace; the file on disk is only written by an
  explicit save), else under the visible, deletable `(Session)` name.
- **Clear**: any explicit save deletes the snapshot (the work now lives in a
  preset file).
- `mark_dirty` now works with no preset loaded (it used to no-op) — that is
  what makes autosave cover work on a never-saved stack. The preset panel's
  amber dirty bar still gates its Reset/Update buttons on a loaded preset, so
  the UI is unchanged; the header pulse simply means "unsaved work" now.
- Files: `preset/session.rs` (new), `preset/store.rs` (`save_preset_struct`,
  `insert_session`, `mark_dirty`), `app.rs` (tick in `update`, restore in
  `new`, `capture_preset` split out of `save_preset`).
- Known gap (by design, v1): preset-scoped *bindings* are not snapshotted —
  they come back with their preset's sidecar on an explicit save. Global
  bindings autosave themselves (bus debounce).

## Done — batch 2

### 1. Binding matrix: layer filter (ex-backlog #1)
- New `LayerFilter` on `BindingMatrixState`: **Active layer** (default —
  follows the stack's selection), **All layers** (the old everything-at-once
  view), or a **pinned layer** (`Layer N • Effect`). Chosen through a combo
  in the matrix header, next to Templates.
- Cards, the target column and the in-card target pickers narrow together
  (`target_in_layer_view`): layer-bound targets only on their layer;
  layer-less ones (post-FX, particles, uniforms, transport…) always show.
- Scope-tab counts follow the filter — the number is what clicking would show.
- Focusing a layer-bound target on a hidden layer (Bind button, tour step)
  pins the filter to that layer instead of focusing an invisible card.
- Files: `ui/panels/binding_matrix.rs`, plus 4 tests in `layer_filter_tests`
  (mode mapping, layer-less survival, focus-pinning, drawn-rows E2E).
- Drive-by: `audio/key_sidecar.rs` — the module's only test is Linux-only,
  so its `use super::*` was unused elsewhere and tripped
  `clippy --all-targets -D warnings` on Windows; the import is cfg'd now.

## Done — batch 3

### 1. Transform reorder by drag
- In the expanded binding card, each transform row's name ("× Scale") is a
  drag handle: grab it, drag up or down, release — the row moves there.
  While dragging, the row is outlined and an accent line marks the landing
  spot (downward drops land *after* the hovered row, upward *before*).
- Reorder lives in `move_transform` (pure, unit-tested); the drop target in
  `transform_drop_target` (nearest row; over the dragged row's own band or
  outside the list = no move). Order is `Binding.transforms`, which serde
  already persists — no format change.
- Drag state (`BindingMatrixState::xf_drag`) clears on release and whenever
  the matrix closes, so a stale drag can't commit a phantom move.
- Files: `ui/panels/binding_matrix.rs` (+5 tests in `xf_reorder_tests`).

## Done — batch 4

### 1. Custom S-Curve editor (backlog #1 after batch 3)
- `TransformDef::CustomCurve { points }` — new serde variant (`custom_curve`),
  round-trip tested.
- `eval_custom_curve`: Fritsch–Carlson monotone cubic interpolation —
  through every point, flat at slope changes, no overshoot; constant outside
  the point range; unsorted hand-edited JSON degrades to passthrough instead
  of panicking.
- `curve_to_points` samples a named curve into 5 points, so the curve
  picker's "custom…" starts from the selected shape (named curves are the
  editor's presets).
- Row UI: "Edit…" opens a popup canvas — drag points (x clamped between
  neighbours, y to 0..1), double-click adds (max 24), right-click removes
  (min 2), quarter grid, live-sampled curve.
- Tests: 5 in `transforms.rs` + 1 harness test opening the editor from the row.

## Backlog — planned order

Anchors are where the work lands, effort is rough (S/M/L).

1. **Bind anything** (M) — investigation 2026-12-26: mostly already done. The obstacle/emit knobs ARE bind targets (`ParticleField` in `bindings/target_fields.rs`: emit_rate, obstacle_threshold/elasticity/mode; picker group "Particles" in `binding_helpers.rs::build_target_options`; `apply.rs::apply_particle`; catalog). Missing: the fluid knobs (`obstacle_fluid_enabled/params/coupling/grid`, `gpu/particle/system.rs` ~183-190) are command-only (`commands/obstacle.rs`). Plan: add `Option` fields to `ParticleModulation` (system.rs:62), merge with `unwrap_or(saved)` at the consumption sites (~2091 params ref, ~3408 enabled, ~3412 grid clamp 32..512; find coupling's), map normalized ranges in `apply.rs::apply_particle`, add `particle_label` entries. The round-trip test covers new variants automatically.
2. **Scenes tab: simple shapes** (M) — new "Shapes" family of effects: 2D SDF
   primitives (circle, ring, triangle, grid, star…) with per-shape params and
   audio reactivity. New WGSL shaders + JSON per the shader-authoring guide
   (`docs/TECHNICAL.md`); they show up in the catalog automatically.
3. **Fractal scenes 2D + 3D** (L) — one effect family, two modes: raymarched
   3D (Mandelbulb/Mandelbox style) and 2D SDF (Mandelbrot/Julia). Params:
   iterations, escape radius, color ramps, rotation/zoom, audio-bound.
4. **Snowflake fractal** (S, on top of 3) — hexagonal-symmetry SDF variant
   (Koch-style branching), its own params; can ship as a Shapes/fractal preset.
5. **Render workspace: audio file → video** (L, mostly assembly) —
   - headless scene rendering exists (`--render-scene`, `--render-loop`,
     `headless/scene_renderer.rs`), recording/encoding exists
     (`recording/`, H.264/HEVC/AV1, MP4/MKV, hardware encode);
   - audio-file decode exists (`analyze/`, symphonia, `--analyze` driver);
   - missing: a **Render** tab (4th workspace or panel) tying them
     together: pick audio file + preset/scene, resolution/fps/bitrate/codec/
     GPU, progress bar, output path. The offline driver pattern
     (`drive_with`) is the template for feeding a file through the live chain.
6. **Alt+scroll list/slider stepping** (M) — hold Alt, hover a combo/slider,
   scroll → step selection/value without clicking. Implement as central
   egui input handling (pointer-over-widget detection) rather than per widget.

## Housekeeping

- Git remotes: `upstream` = kevinraymond/fosfora; `origin` =
  https://github.com/frostanos/fosfora_plus.git (public fork, default branch
  `main`, local tracking set). Batch 1 pushed 2026-12-26 (`96497a6..7a5d365`);
  further batches go to `origin` first, upstream PRs only for changes worth
  sending back.
- Push auth: the fork is public, so fetch/pull need no credentials. Push uses
  the fine-grained PAT (`GITHUB_TOKEN`) from the Hermes `.env` via a
  one-shot env credential helper — the machine's GCM does not persist
  credentials, so plain `git push` without that helper fails. Recipe in the
  `fosfora-fork` skill.
- The GitHub wiki (separate repo) mentions shortcuts too — update on next
  wiki edit pass.
- Local gates: `cargo test --workspace --lib`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo fmt --all -- --check` — all green after batch 4 (1391 tests pass,
  147 ignored).