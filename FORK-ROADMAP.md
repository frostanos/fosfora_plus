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

## Done — batch 5

### 1. Bind anything — the fluid knobs (backlog #1 after batch 4)

- **What it does for you**: the obstacle flow's knobs — on/off, speed,
  follow, eddies, smooth, detail — are bindable like every other particle
  knob. Bind them to a bus (bass, kick, …) and the flow reacts live; the
  panel sliders stay as the fallback for whatever you don't bind.
- **Ranges match the sliders**: speed 0–2, follow 0–1, eddies 0–0.5,
  smooth 0–0.2; detail snaps to the combo's 128/256/512 steps.
- **Saved values stay**: bindings layer on per frame (`ParticleModulation`
  gained fluid fields, merged at the consumption sites — solver params,
  grid rebuild, coupling uniform, on/off); unbind and the sliders are in
  control again at once.
- Tests: range mapping in `apply.rs`; catalog, picker and the wire
  round-trip pick the new variants up automatically.

## Done — batch 6

### 1. Shapes effect family (backlog: "Scenes tab: simple shapes")

- **What it does for you**: a new "Shapes" effect in the catalog's Light and
  pattern family — six 2D SDF primitives (circle, ring, box, triangle, star,
  grid) selected by fader, steered by size, rotation, spin, edge softness,
  glow, lattice count, hue, audio pulse and fill.
- **Audio-reactive**: bass/kick/beat swell the radius, rms feeds the halo,
  centroid drifts the hue. Spin runs through the engine's rate integrator
  (#2984), so dragging it never jumps the picture.
- **Shipped like any built-in**: `assets/shaders/shapes.wgsl` +
  `assets/effects/shapes.pfx` (category `pattern`); the catalog picture and
  hover preview were rendered through the app's own `--render-scene`
  (`build_thumbnails.py --effects shapes`), so the effect is verified on a
  real device, not just by the validator.
- `build_thumbnails.py` gained a Windows fix: it looked for an
  extension-less `target/release/fosfora`, which a Windows release build
  never produces (it is `fosfora.exe`).
- Tests: the suite's all-effect invariants cover the new effect — naga
  validation of every pass shader, JSON parse, catalog picture and
  hover-preview presence; 1392 pass.

## Done — batch 7

### 1. Fractals effect: Mandelbulb in 3D, Mandelbrot + Julia in 2D (backlog #1)

- **What it does for you**: a new "Fractals" effect in the catalog's 3d
  family — a mode fader picks a raymarched 3D Mandelbulb (orbit camera,
  distance-estimated surface, sun + rim shading, proximity glow) or a 2D
  escape-time plot (Mandelbrot, or Julia with its own c-x/c-y faders).
- **Steered by faders**: mode, detail (iteration budget), zoom (logarithmic
  dive), spin (through the engine's rate integrator, so dragging never
  jumps), tilt, hue, spread, escape radius, audio amount.
- **Audio-reactive**: bass/kick/beat pop the camera zoom, rms lifts the
  brightness (clamped so loud sections keep their surface detail), the
  spectrum's centre drifts the hue.
- **Shipped like any built-in**: `assets/shaders/fractals.wgsl` +
  `assets/effects/fractals.pfx`; catalog picture and hover preview rendered
  through the app's own `--render-scene`, and all three modes were eyeballed
  on real frames (quiet and loud sections) before shipping.
- **What the render checks caught** (all fixed before commit): the Mandelbulb
  map must scale the polar angles by the power (θ·8, φ·8) — without it the
  distance estimator degenerates into a spherical zero-shell at r=1 and every
  ray "hits" a smooth ball; glow accumulation must clamp negative distances,
  or a step landing inside the set explodes `exp(-d·k)` and washes the whole
  surface out; the mode fader quantises in the shader (`mode_f = param·3`).
- A Mandelbox mode was drafted too, but its distance estimator never produced
  a readable structure with the constants tried, so it was cut rather than
  shipped broken — the backlog asked for "Mandelbulb/Mandelbox style" and the
  Mandelbulb satisfies it.
- Tests: the suite's all-effect invariants cover the new effect — naga
  validation of the pass shader, JSON parse, catalog picture and hover
  preview; 1392 pass.

## Done — batch 8

### 1. Snowflake fractal mode (backlog #1)

- **What it does for you**: the Fractals effect gains a fourth mode — a
  hexagonal snowflake with Koch-style branching: a six-pointed star whose
  spokes carry generations of smaller twisted stars, drawn as glowing
  crystalline edges on the dark background.
- **Reuses the effect's faders**: detail = branch depth (2–4 generations),
  zoom = size, tilt = twist per generation, spread = branch scale, escape =
  edge softness. Bass swells the glow, beat flashes it, rms lifts the
  brightness, the centroid drifts the hue.
- **Method**: unsigned star-polygon SDF with six-fold angle folding, unioned
  as a min of scaled copies — conservative by construction, so no raymarch
  stalls or zero-shells like a distance-estimated set can produce.
- All four modes re-verified on real frames after the branch restructure
  (the three existing ones unchanged); workspace suite green.

## Done — post-batch-8 fix: the exe finds its effects from anywhere

- **The bug**: double-clicking `target/release/fosfora.exe` opened an empty
  catalog — `assets_dir()` only checked the CWD and the directory beside the
  exe, and a dev build has neither.
- **The fix**: a bounded walk (8 levels) up from the exe directory finds the
  repo's `assets/` at the root; the CWD- and exe-relative checks still win
  first, and the macOS bundle check is untouched.
- **Along the way**: a latent Windows assumption in the splat-source test —
  `/tmp/...` as "absolute" only passed while the test-time assets dir was
  relative; it now uses a platform-absolute path.

## Done — batch 9: Fractals split into 2D + 3D, parameter redesign

- **Why** (user feedback after testing the exe): the mode-fader Fractals
  had too few, too generic parameters; the audio fader duplicated what
  bindings do better; julia_x/y were dead in three of four modes.
- **Split**: `fractals_3d` (Mandelbulb raymarcher, category 3d) and
  `fractals_2d` (Mandelbrot/Julia/snowflake, category pattern) replace the
  single `fractals` effect; old shader/pfx/thumbs removed.
- **3D**: power fader = exponent 2..16 (the DE's polar-angle scaling
  generalises — batch 7's power-scaling lesson), glow fader replaces the
  unused escape parameter; the audio response is fixed, no fader
  (bindings add more).
- **2D**: orbit-trap colouring mixed into the escape bands; power fader =
  exponent (polar z^pw iteration; pw==2 keeps the cheap square) or
  snowflake arm count (6..12); tilt = screen-space domain warp (2D) /
  flake twist; x/y = Mandelbrot pan / Julia c / elliptical stretch — all
  measured from neutral defaults, so no slider is dead in any mode.
- **Verified**: loader tests, workspace suite green, thumbs regenerated,
  seven branch scenes rendered + vision-checked (Julia, 6/12-arm flake,
  stretch, power-5 clover Mandelbrot, high/low-power 3D bulbs).

## Done — batch 10

### 1. Render workspace: audio file → video (backlog #1)

- **What it does for you**: a fourth workspace tab, **Render** — pick a song
  (mp3/wav/flac/…) and a preset or a scene directory, set resolution, fps
  (24/30/60), codec (H.264/HEVC/AV1), container (MP4/MKV), quality and the
  hardware-encoder preference, then render the whole song offline to a video
  file with a progress bar. Cancel removes the half-written file.
- **Backend** (`headless/video.rs`, analyze-gated): drives the live chain over
  the decoded song — every hop steps the simulation, every `stride`-th hop is
  encoded at the output fps; the song file is muxed as ffmpeg input 1
  (`-map 1:a -shortest`), and encoder detection is the recorder's
  (`probe_encoders`/`pick_encoder`, NVENC when present).
- **UI**: `commands/render.rs` (dialogs + start/cancel),
  `ui/panels/render_panel.rs` (pure draw fn over a `RenderInfo` snapshot),
  `Workspace::Render` in the tab bar. The settings are the recorder's
  `RecordingConfig` itself, so the panel edits one shared config.
- Preset renders export the preset to a temp scene dir (`<name>.json` +
  one-cue `_scene.json`), which `load_scene_dir` reads unchanged — no new
  scene plumbing.
- Without the `analyze` feature the tab still opens; Start reports that the
  build lacks the decoder (product builds ship with `analyze`).
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 11

### 1. Alt+scroll steps the value sliders (backlog #1)

- **What it does for you**: hold Alt, hover a slider or drag value and
  scroll — the value steps instead of dragging, and the frame's scroll is
  consumed so the panel behind does not jump mid-step. Wired: every effect
  parameter (vec2 X/Y included), the obstacle (spin, display, threshold,
  elasticity + two generic rows), media (seek + both speed sliders), layer
  opacity and displace, particle video speed and seek, and the morph hold
  duration.
- **Central**: `widgets::alt_scroll_step(ui, rect)` — Alt held + frame
  scroll delta + `pointer_latest_pos()` inside the widget rect (screen
  coordinates) → ±1. Three wrappers on top: `alt_scroll_slider` (f32, step
  `(hi - lo) / 50`), `alt_scroll_slider64` (the media seek's f64) and
  `alt_scroll_drag` (explicit step for drag values — a fiftieth of a port
  range would jump a thousand at a time).
- Store writes run through the existing change detection (`val != current →
  store.set` / `changed()`), so presets and dirty tracking see the step
  exactly like a drag.
- Kept for the backlog: the combos (render panel, particle blend src/dst,
  `combo_row` sites) and the integer drag values (setup port/rate,
  cue_strip via `live_drag`, binding_matrix), plus the particle pose slider
  (a commit re-rasterizes 2048², it needs throttling) and the shell
  v-slider.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 12

### 1. Alt+scroll cycles the dropdowns and steps the integer drag values

- **What it does for you**: hold Alt over a closed dropdown and scroll — the
  selection cycles without opening the popup. Wired: the render panel's
  preset, codec, resolution, frame rate and container pickers, the morph
  blend source and destination, and the blend-mode picker. Over the setup
  port/rate drag values and the binding-matrix transform sliders, Alt+scroll
  steps by whole units (ports by 1, rate by 1 Hz, transform values by a
  fiftieth of their range).
- **Central**: `widgets::alt_scroll_combo(ui, rect, count, idx)` — wraps
  `alt_scroll_step`, cycles the zero-based index with wraparound. The
  integer variants `alt_scroll_drag_u16`/`_u32`/`_i32` clamp in their own
  type; the binding-matrix `small_drag` closures call the f32 variant
  directly.
- The particle pose slider stays out: a commit re-rasterizes 2048², and a
  scroll gesture would fire one commit per frame until it gets throttling.
  The `combo_row` helper (audio tempo, helix, lattice) returns no rect and
  knows no option count, so its sites need a variant first; the cue-strip
  `live_drag` sites are generic over `Numeric`, which has no arithmetic.
- The shell "v-slider" noted in batch 11 turned out to be a layout
  measurement pass (`row_extent`), not a user-facing control.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 13

### 1. Alt+scroll for the cue-strip numbers and the model pose (last of the sliders)

- **What it does for you**: hold Alt over a cue-strip beats/transition/hold
  drag value (or the preset transition seconds) and scroll — the number
  steps by whole beats or tenths instead of dragging. The model pose
  sliders step too, and the scrolled value applies when the gesture rests.
- **live_drag** grew a `scroll: Option<(lo, hi, step)>` parameter; the step
  routes through f64 — `Numeric` already carries `to_f64`/`from_f64`, so a
  local trait duplicating them was an E0034 and is gone. A stepped value
  holds in the same temp the drag holds, so the command fires once per step.
- **Pose throttle**: a commit re-rasterises the 2048² model, so Alt+scroll
  stashes the value (kept on screen between ticks) and flushes a single
  commit once the gesture rests for ≥0.15 s; a stash older than 5 s (e.g.
  from a switched source) is dropped, and a drag clears it.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 14

### Alt+scroll for the remaining dropdowns (backlog item 1 — backlog now clear)

- **What it does for you**: hold Alt over any remaining closed dropdown —
  audio tempo preset, helix and lattice grid resolution, lattice rule,
  neighbourhood, boundary, domain and seed shape, obstacle mode, fit and
  solver grid — and scroll cycles the options without opening the popup.
- `rows::combo_row_rect` returns the button rect; each site derives the
  current index from its own state and applies a cycle through the existing
  command path. The old `combo_row` stays for the trama inspector.
- The obstacle mode combo was a bare `ComboBox`; its options moved into a
  local array so the popup and the cycle share one list.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 15

Fractal feedback from the user: one mode slider hiding three fundamentally
different sets, and only a single 3D variant.

- **Catalog family `fractals`** added after `3d` (FAMILIES is now 9 wide).
  Three new single-set effects with parameters fitted to each set:
  Mandelbrot (exponent, detail, zoom, centre pan, warp, hue, spread), Julia
  (constant x/y, exponent, detail, zoom, warp) and a Koch-style Snowflake
  (arms, depth, size, twist, branch, edge, stretch).
- `fractals_2d.pfx` is `hidden: true` — saved scenes still load it, the
  catalog no longer lists it. `fractals_3d.pfx` moved to the new family; its
  display name stays "Fractals 3D" because presets resolve effects by display
  name (`app.rs`: `.position(|e| e.name == lp.effect_name)`) — renaming would
  break saved scenes and the autosave session.
- The new shaders copy `escape2d`, `sd_star` and `snowflake_de` verbatim from
  `fractals_2d.wgsl` (batch 9 rule: never retype verified math). Parameter
  layout: 9 inputs each, `spin` rate slot at `param(9)`.
- Thumbnails rebuilt via `build_thumbnails.py --effects mandelbrot,julia,snowflake`;
  all three verified by vision (classic cardioid + mini-brots, dendrite
  spiral, six-fold crystal). The script's auto-picked still can look blown
  out on loud frames — a manual `--render-scene` frame is the honest check.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on both
  feature sets; fmt clean.

## Done — batch 16

The user's flythrough wish: one 3D fractal left as it is (the Mandelbulb)
plus a second one you fly through.

- **Fractal Flight** (`fractal_flythrough.wgsl` + `.pfx`, family
  `fractals`): a raymarched Mandelbox with the camera riding a path
  through the folded structure. The DE is Rrrola's Mandelbox form (box
  fold, sphere fold, running derivative in `q.w`), taken from the MIT
  reference implementation (RYAN-RC/fractal-flight) rather than
  re-derived — the batch 9 rule (a guessed DE fails) applies.
- **Endless feel**: the path frequencies (angle 0.35, radius 0.217,
  height 0.131) are incommensurate, so the flight never repeats within a
  session; the phase comes from the integrated `spin` rate, keeping
  renders reproducible and loop-export safe.
- **Camera outside the attractor**: `dist = mix(5.5, 1.8, zoom) / pop`
  keeps the camera out of the solid — inside it, the screen fills with a
  wall; the bass/kick `pop` and the radius weave push it toward the
  surface for near-misses.
- **Aliasing cliff**: the Mandelbox's fine cubic detail turns to moiré
  at low render resolutions — iterations are capped at 4..7 (default 5),
  verified clean at 640x360 and 1280x720 via the render loop + vision.
  The reference hides this with temporal AA; that would be the way to
  afford more iterations.
- **Glow sharpened**: the flight runs inside the dense field, where the
  Mandelbulb's outdoor glow accumulation (exp(-d·22)·0.035) saturated
  the whole frame orange — now exp(-d·45)·0.02, accenting near-surfaces
  instead of washing.
- **Bounding-sphere early-out** (R_BOUND 5) keeps empty rays cheap; the
  DE runs a fixed iteration count (the box fold re-centres every point,
  so there is no natural escape to break on).
- **DLSS**: proprietary (NVIDIA SDK) — not integrable. The levers that
  remain are the detail fader, the iteration cap and offline rendering
  (batch 10), which removes the real-time constraint entirely.
- Gates: suite 1392 passed / 0 failed / 147 ignored; clippy clean on
  both feature sets; fmt clean.

## Done — batch 17

User feedback: the flight sat too close to the structure and lacked a
permanent-flight control; a snowflake variant was wanted; and the render
workspace offered too little choice next to DaVinci Resolve's Deliver page.

- **Fractal Flight keeps its distance**: a radial clearance push (SAFE
  0.55) scales the camera back out whenever the weave or the bass pop
  brings it within 0.55 of the Mandelbox — "almost there, never arriving".
  The spin rate gained a ×3 gain so the fader spans a real flight range;
  0 freezes the camera in place (the "don't fly" switch). The base
  distance widened to `mix(8.0, 2.6, zoom) / pop` so the opening frames
  the world as an object instead of a filament wall.
- **Snowflake Flight** (`snowflake_flight.wgsl`/`.pfx`, family
  `fractals`): the 2D Koch flake (SDF copied verbatim from
  `fractals_2d.wgsl`), scaled, extruded into thin plates and tiled on a
  3D lattice (the mod-fold is a local isometry, so the field stays exact;
  a bounding-sphere early-out keeps empty space cheap). The camera weaves
  through the gaps on the same incommensurate path; a gradient push keeps
  it off every plate. The field is unsigned, so tetrahedral normals
  cancel at the surface — shading takes its normal from screen-space
  derivatives (`cross(dpdx, dpdy)`, flipped against the ray). Ambient
  0.16 so close passes stay readable.
- **Render settings (DaVinci-style)**: `EncodeSpeed` (Fast/Balanced/
  Quality → x264/x265 veryfast/fast/slow, NVENC p3/p5/p7, SVT-AV1
  8/6/4), `AudioCodec` (AAC/Opus/PCM) and `audio_bitrate` (128–320 kb/s)
  in `RecordingConfig`, applied in both ffmpeg paths (`spawn_ffmpeg`
  live, `VideoPipe::spawn` offline) through shared `speed_preset` /
  `audio_args` helpers. Three new Alt+scroll-capable rows in the Render
  workspace; the recorder UI keeps the old rows (the config is shared).
- `build_thumbnails.py` (the script lives in `scripts/`, not `tools/`):
  its auto-picked Snowflake Flight still came from a close pass (a smooth
  dome); an `OVERRIDES` entry now takes the 19 s dive between crystals.
- Gates: suite 1393/0/147; clippy clean on both feature sets; fmt clean.

## Done — batch 18

User testing after batch 17: Snowflake Flight rendered round floating blobs
instead of crystal plates, and the 2D fractals wanted an endless zoom.

- **Snowflake Flight blob fix** (`snowflake_flight.wgsl`): the per-cell
  bounding-sphere cull returned `lq - rs`, so the marcher crawled along — and
  registered hits on — the invisible sphere, shading a blob at every lattice
  point; `rs` was also clamped below the flake's real reach (~1.74·R), so tips
  tunnelled. The cull now fires only past `1.8·R + THICK + 0.4` (conservative,
  and out of the glow's range), and `R` is clamped to `0.28·cell` so a crystal
  never overflows its cell. Verified: flat fractal-edged plates with depth, no
  spheres.
- **Infinite zoom** (`julia`/`mandelbrot` `.wgsl` + `.pfx`): a new `zoom_rate`
  Float input listed under `rates` — the engine integrates `value·dt` into a
  slot after the packed params, which shifts the spin integral from param(9) to
  param(10) and puts the zoom phase at param(11). The shader does
  `z_deep = zoom - zoom_phase·0.1`, `span = max(3.4·exp(-z_deep·7)/pop, 1e-8)`.
  The minus sign is the trap: a larger `span` is a *wider* view, so diving in
  means *decreasing* `z_deep` (the first cut increased it and zoomed out to a
  dot). Bipolar fader (-1..1): a button sets 1 (dive) / 0 (hold); negative
  zooms back out. Verified at the seahorse valley (centre -0.7436/0.1318):
  magnified boundary structure by 4 s, rich self-similar detail by 11 s; the
  float32 wall (~span 1e-6) blocks deeper — noted, not clamped.

## Backlog — planned orders

Anchors are where the work lands, effort is rough (S/M/L).

_Clear — every wishlist item is done (batches 1–18). Optional follow-ups, not ordered: render range (in/out), individual-clip mode, temporal AA for the flights, the new render-setting rows in the recorder UI, and a clamp/ease-out so the infinite-zoom dive eases to a stop at deep detail instead of reaching the float32 wall._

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
  `cargo fmt --all -- --check` — all green after batch 8 (1392 tests pass,
  147 ignored).