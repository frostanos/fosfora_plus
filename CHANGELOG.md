# Changelog

<!-- Release workflow extracts notes between ## vX.Y.Z headers via awk. -->
<!-- Keep the "## vX.Y.Z — date" format for automatic release notes. -->

## Unreleased

### Added
- **Infinite zoom for Mandelbrot and Julia.** A new `zoom_rate` fader — bindable to a button — dives the view endlessly deeper into the set; the fader sets the dive speed (negative zooms back out). Mandelbrot's `center_x`/`center_y` pick the dive target: a fine boundary spot such as the seahorse valley gives the richest deep dives.
- **Snowflake Flight — an endless flight through a field of Koch snowflake crystals.** The Fractals family's second flythrough: thin crystal plates repeated on a three-dimensional lattice, with the camera weaving through the gaps and hovering just off them without ever landing. Size grows the crystals, cell spaces the lattice, detail deepens the branches; bass and kick dive the camera in.
- **More render settings, DaVinci-style.** The Render workspace gains an encoding speed (Fast / Balanced / Quality — render time against file size), an audio codec (AAC, Opus or lossless PCM) and an audio bitrate (128–320 kb/s), alongside the existing codec, container, resolution, frame rate, quality and hardware-encoder choices. The settings are shared with the recorder, so a change in one place applies to both.
- **Fractal Flight — an endless flight through a Mandelbox world.** The
  second 3D fractal in the Fractals family: the camera weaves along a path
  whose angle, radius and height never repeat together, scale morphs the
  structure and detail deepens the folds; bass and kick push the camera
  toward the surface for near-misses. Iterations are capped so the fine
  cubic detail stays clean instead of aliasing at low resolutions.
- **Fractals family — pick your set instead of a mode slider.** The catalog grows a Fractals family: Mandelbrot (exponent, detail, zoom, centre pan, warp), Julia (your constant, exponent, detail, zoom, warp) and a Koch-style Snowflake (arms, depth, branch, twist, stretch, edge) — each with parameters fitted to its set — plus the raymarched Mandelbulb moved over from 3d. The old Fractals 2D mode-slider effect stays loadable for saved scenes but leaves the catalog.
- **Alt+scroll steps the value sliders and cycles the dropdowns.** Hold Alt, hover a slider, drag value or closed dropdown and scroll: values step instead of dragging — every effect parameter, the obstacle, media, layer and particle controls, the cue-strip beats and seconds, the setup port and rate fields — and dropdowns (render, blend, morph, audio tempo, helix, lattice, obstacle) cycle their options without opening the popup. The model pose sliders apply what you scrolled to when the gesture rests. The panel underneath stays put.
- **Render workspace — render the whole song to a video file.** The new fourth tab picks a song and a preset (or a scene directory), shares the recorder's resolution, frame rate, codec, container, quality and hardware-encoder settings, and renders the lot to MP4 or MKV with a progress bar; cancelling removes the half-written file.
- **Fractals 3D — a raymarched Mandelbulb with a tunable exponent.** Power morphs the bulb from a rounded blob into a spiky sixteen-armed monster; detail deepens the iteration, zoom dives the camera, spin orbits, tilt raises the viewpoint, and hue, spread and glow colour the surface. Bass and kick pop the dive, loudness lifts the brightness. Found in the catalog's Fractals family.
- **Fractals 2D — Mandelbrot, Julia and a Koch-style snowflake.** One mode fader picks the set; power morphs the sets and the snowflake's arm count, tilt warps the plane, and x/y pan the Mandelbrot view, pick Julia's constant or stretch the crystal. Smooth escape-time colouring mixes with an orbit trap for structure. Superseded by the Fractals family — the effect stays loadable for saved scenes but leaves the catalog.
- **Shapes — six geometric primitives as an effect.** Circle, ring, box, triangle, star and grid render as glowing 2D SDF shapes you steer by fader. Bass and kick swell them, loudness feeds the halo, and the spectrum's centre drifts the hue. Found in the catalog's Light and pattern family.
- **The obstacle flow knobs can be bound.** On/off, speed, follow, eddies, smooth and detail are bind targets like every other particle knob. Bus values map onto the same ranges the panel sliders use, and unbinding hands a knob back to its slider at once.
- **Hand-drawn curves for the S-curve transform.** The curve picker gains a "custom…" entry that opens a small canvas editor: drag points, double-click to add, right-click to remove. The curve is evaluated with monotone cubic interpolation (Fritsch–Carlson — no overshoot), and named curves stay available as presets: "custom…" starts from the shape you had selected.
- **Transforms can be reordered by dragging.** In an expanded binding card, grab a transform's name ("× Scale") and drag it up or down the chain — an accent line marks where it will land, and releasing applies the move. Chain order is signal order, so a Deadzone can now run before a Scale.
- **The binding matrix can focus on one layer.** A new combo in the matrix header picks the active layer (the default — it follows the stack's selection), all layers (the old everything-at-once view), or one pinned layer. Cards, the target column and the in-card target pickers filter together, and the scope-tab counts show what a click would reveal.

### Changed

- **Fractal Flight keeps its distance.** The camera can no longer dive into the Mandelbox: a clearance push slides it back out whenever the weave or the bass brings it too close, so the flight hovers "almost there" without ever arriving. The spin fader now spans a real flight range and holds the camera in place at 0, and the opening distance frames the world as an object instead of a wall.

### Fixed
- **Snowflake Flight shows crystal plates again, not round blobs.** The lattice's bounding-sphere cull treated the invisible sphere as a surface, so rays registered hits on it and shaded smooth blobs. The cull now fires only well outside each crystal, and crystal sizes are clamped to their cell so neighbours never merge.
- **The exe finds its effects no matter where it is started from.** Double-clicking the build inside `target/release/` used to open an empty catalog — the app only looked for `assets/` in the start folder or beside the exe, and now also searches the folders above it.
- **Leaving or entering full screen no longer floods the log.** On Wayland with an NVIDIA card, every frame after pressing F logged `Suboptimal present`. The app now sets the surface up again when the driver asks for it.
- **Cancelling the obstacle file dialog no longer disables it.** After a cancelled Load Image or Load Model dialog, neither button opened a dialog again until the app was restarted.

## v2.9.1 — 2026-12-09

### Changed
- **Recording and the NDI, v4l2, Spout and Syphon outputs reuse their frame buffers.** Each active output allocated a new frame-sized buffer every frame, 8.3 MB at 1080p.
- **Layers showing the same camera share each frame.** Every layer, and the depth obstacle, took its own copy of each camera frame.
- **Removed the particle `velocity_inherit` setting.** It never had an effect, because the emitter position cannot move. A `.pfx` that still sets it loads as before. `ParticleUniforms` stays 992 bytes and no field moved: bytes 168..176 (`prev_emitter_pos`) and 244..248 (`velocity_inherit`) are now spare, so a custom sim only needs changing if it read either by name.

### Fixed
- **Switching the audio input no longer restarts tempo and key.** A device switch or an automatic reconnect read 0 BPM for about 4.5 s while the analysis re-converged. Tempo, key and the adaptive ranges now carry over when the new device runs at the same sample rate. Build-up, section and drop-like state start fresh on the new input.
- **The drop-like warning no longer stays on through a pause.** It held 'imminent' through a pause in playback or a silent gap between tracks, for up to 24 bars. A second of silence now ends it. Drop-like fires are unchanged.
- **Switching the camera backend no longer drops network streams.** Changing between the native and FFmpeg backends stopped every live stream along with the cameras, and a connected sender had to reconnect, about 6 seconds.
- **Two network streams with the same name no longer share a status light.** Both showed the first stream's light and words on the settings page and in the web remote, though only the first is opened. The second now shows as not listening.
- **The web remote reads the whole request before answering.** A request that arrived in more than one piece was answered from the first piece alone, which could send it to the wrong page or cut the connection.

### Security
- **`url` and `serde_json` updated (RUSTSEC-2026-0592, RUSTSEC-2026-0649, RUSTSEC-2026-0650, RUSTSEC-2026-0659).** The advisories cover a stack overflow on nested `blob:` URLs and three JSON parsing faults, one of them a stack overflow on deeply nested untrusted input. `url` goes to 2.5.9 and `serde_json` to 1.0.157.

## v2.9.0 — 2026-11-19

### Added
- **Sync offset.** When beat-bound visuals trail the sound in the room, Setup › Audio › Sync offset fires beats, downbeats and the beat and bar phases up to 200 ms early (capped just under half a beat); levels stay as they are. When the sound reaches the audience after the picture, a negative value of up to 250 ms holds every feature back. It also applies to `fosfora --signal`, and leaving it at 0 changes nothing.
- **Zoom Blur node.** Streaks the picture toward and away from a point while the center stays sharp, the camera-rush look; put `onset` or `bass` on its `strength` to punch on the kick. `directional` turns it into a motion blur along an angle.
- **Glitch node.** Tears the picture into sliding strips and jumping blocks with the colors pulled apart, drawing a new pattern up to 30 times a second. At `intensity` 0 the picture passes through untouched, so `onset` on `intensity` breaks it up on every hit and snaps back between them.
- **Displace node.** Warps one picture by the brightness of another inside a chain, with the same three warps as the Displace, Refract and Lens blend modes: wire a Noise Field into its second input and the picture ripples through it. A negative `amount` pulls or pinches instead of pushing or bulging.
- **Color Grade node.** Lift, gamma and gain, temperature and tint, hue and saturation in one node, with `shadows` and `highlights` colors that push the dark and bright ends toward a color. Temperature and tint keep brightness, so sweeping them from a binding only moves the color.
- **Tempo-synced LFOs as binding sources.** Bind any control to a sine, triangle, saw, square or sample-and-hold LFO from 4 bars down to 1/16, with an optional phase offset, from the new LFO group in the binding matrix or as `lfo.sine.bar` / `lfo.saw.beat.90` in a bindings file; this used to need the external Smart LFO bridge.
- **Seven more blend modes: Lighten, Darken, Soft Light, Hue, Saturation, Color and Luminosity,** in the layer menus and the web remote, numbered 13–19 over OSC. A preset that says `SoftLight` used to load as Overlay and now gets the real, gentler Soft Light; set it to Overlay to keep the old look. A blend driven from the binding bus still sweeps only modes 0–9.
- **Opt-in hardware video decode for media layers.** `FOSFORA_HWACCEL=cuda` (or `vaapi`, `qsv`, `vulkan`, `auto`) hands decoding to the GPU and uses a cheaper color conversion, cutting CPU time on a 1080p clip from 17 s to 6.5 s; unset or `none`, nothing changes. A method this machine cannot start logs a warning and decodes in software.
- **Your own effect folders.** `FOSFORA_EFFECT_DIRS` and `FOSFORA_TRAMA_DIRS` list extra directories (split like `PATH`) whose `.pfx` layer effects and trama `.wgsl` effects load next to the built-in ones. A `.pfx` there finds its shaders, particle simulation shaders included, beside itself. Saving a file there hot-reloads it and a new trama effect appears at once, but a new `.pfx` needs a restart; a leading `~` means your home folder, on Windows too.
- **For code embedding the library: `decode::probe_file`** reads a song's length and sample rate from its headers without decoding it, so a caller can refuse a two-hour file before decoding takes about 1.4 GB.

### Changed
- **Audio analysis picks up each block of samples as it arrives instead of checking every 10 ms,** so features and beats reach the visuals up to 10 ms sooner, with that much less frame-to-frame jitter.
- **Once warmed up, the audio analysis thread no longer allocates memory on any hop (it made six to nine allocations per hop), so it cannot stall waiting on the allocator.** For code embedding the library: `AudioFrame::spectrum` and `mel` are now fixed-size arrays rather than `Box<[f32]>`.
- **Evaluating bindings no longer builds about 320 strings every frame** (a name and a display label for each of the 161 audio sources); the source table is reused and labels are formatted only when the binding matrix shows them. For code embedding the library: `BindingBus::evaluate` returns outputs that name their binding by index and `apply_outputs` applies them, `SourceRaw` is an enum, and the `postfx`, `particle`, `uniform` and `scene.transport` targets carry enums (`PostFxField`, `ParticleField`, `UniformField`, `TransportAction`) rather than strings.
- **A `.pfx` whose particle `blend` or `render_mode` is misspelled now logs a warning naming the value,** and still loads and renders as before (additive, billboard). For code embedding the library: `ParticleDef::blend` and `render_mode`, `ParticleSystem::blend_mode` and `obstacle_source` are now enums (`ParticleBlend`, `ParticleRenderMode`, `Option<ObstacleSource>`) rather than strings; `.pfx` and preset files are unchanged.