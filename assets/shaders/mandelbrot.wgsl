// Mandelbrot — the classic escape-time set with a tunable exponent.
//
// The exponent morphs the shape from the round cardioid into higher-order
// fractals; zoom dives log-deep around the chosen centre; warp bends the
// plane in screen space; spin rotates via the engine-integrated rate.
// Escape-time colouring is smooth (no banding) and mixed with an orbit trap
// for structure. No feedback and no u.time: every pixel is a pure function
// of the uniforms and the frame-stepped rate integral, so renders are
// reproducible.

// --- 2D escape time ----------------------------------------------------------

// Smooth iteration count plus an orbit trap: returns (mu, trap) where mu is
// -1 for interior points and trap is the smallest |z|^2 the orbit reached.
// pw != 2 iterates z^pw + c in polar form; pw == 2 keeps the cheap square.
fn escape2d(z0: vec2f, c: vec2f, max_iter: u32, bailout: f32, pw: f32) -> vec2f {
    var z = z0;
    var m2 = dot(z, z);
    var escaped = false;
    var mu = 0.0;
    var trap = 1e9;
    let bl2 = bailout * bailout;
    for (var i = 0u; i < max_iter; i++) {
        if pw == 2.0 {
            z = vec2f(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
        } else {
            let r = sqrt(m2);
            let a = atan2(z.y, z.x);
            z = pow(r, pw) * vec2f(cos(a * pw), sin(a * pw)) + c;
        }
        m2 = dot(z, z);
        trap = min(trap, m2);
        if m2 > bl2 {
            escaped = true;
            mu = f32(i) + 1.0 - log2(0.5 * log(m2) / log(bailout));
            break;
        }
    }
    if !escaped {
        return vec2f(-1.0, trap);
    }
    return vec2f(mu, trap);
}

// --- entry --------------------------------------------------------------------

@fragment
fn fs_main(@builtin(position) frag_coord: vec4f) -> @location(0) vec4f {
    let res = u.resolution;
    let uv = frag_coord.xy / res;
    let aspect = res.x / res.y;
    // Screen coords, aspect-corrected, centred.
    let p = (uv - 0.5) * vec2f(aspect, 1.0);

    // param(0) exponent, (1) detail, (2) zoom, (3) centre x, (4) centre y,
    // (5) spin speed, (6) warp, (7) hue, (8) spread, (9) zoom rate; param(10)
    // is the engine-integrated spin rate, param(11) the zoom-rate integral —
    // the endless dive.
    let pw = 2.0 + param(0u) * 6.0;
    let max_iter = 48u + u32(param(1u) * 256.0);
    let zoom = param(2u);
    let centre = vec2f(param(3u), param(4u));
    let spin = param(10u);
    let zoom_phase = param(11u);
    let warp = (param(6u) - 0.5) * 0.5;
    let hue_p = param(7u);
    let spread = param(8u);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

    // Log zoom around the centre, then a screen-space warp. The zoom fader
    // sets the base depth; the zoom-rate integral drives an endless dive
    // deeper into the set (the sign is negative because a larger `span` means
    // a wider view). The floor stops the span from underflowing to zero on a
    // full zoom-out.
    let bailout = 4.0;
    let z_deep = zoom - zoom_phase * 0.1;
    let span = max(3.4 * exp(-z_deep * 7.0) / pop, 1e-8);
    let ra = spin * 0.15;
    let cr = cos(ra);
    let sr = sin(ra);
    let q0 = vec2f(cr * p.x - sr * p.y, sr * p.x + cr * p.y);
    let qw = q0 + warp * vec2f(sin(q0.y * 6.0), cos(q0.x * 6.0));
    let q = qw / span;

    let et = escape2d(vec2f(0.0), q + centre, max_iter, bailout, pw);
    let mu = et.x;
    var col = vec3f(0.0);
    if mu < 0.0 {
        // Interior: near-black with a hint of hue.
        col = fosfora_hsv_to_rgb(hue, 0.9, 0.035) * bright;
    } else {
        let t = mu / f32(max_iter);
        let trap_n = clamp(et.y, 0.0, 1.0);
        let band = fract(hue + t * spread * 3.0 + trap_n * 0.25);
        let v = (0.08 + 0.92 * pow(t, 0.35)) * bright;
        col = fosfora_hsv_to_rgb(band, 0.78, 1.0) * v;
        col += fosfora_hsv_to_rgb(fract(hue + 0.5), 0.6, 1.0)
            * pow(1.0 - t, 6.0) * 0.18 * u.beat;
    }

    return vec4f(min(col, vec3f(1.6)), 1.0);
}