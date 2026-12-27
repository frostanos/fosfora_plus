// Fractals 2D: Mandelbrot, Julia and a Koch-style snowflake behind one mode
// fader. Escape-time colouring is smooth (no banding) and mixed with an
// orbit trap for structure; the power fader morphs the sets (and the
// snowflake's arm count), tilt warps the plane in screen space, x/y pan the
// Mandelbrot view around its classic centre, pick Julia's constant or
// stretch the crystal around neutral defaults. No feedback and no u.time:
// every pixel is a pure function of the uniforms and the frame-stepped rate
// integrals, so renders are reproducible and loop-export safe.

const TAU: f32 = 6.283185307179586;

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

// --- snowflake (n-fold, Koch-style branching) ---------------------------------

// Unsigned distance to a 2n-vertex star polygon: tips at radius 1 on the
// 360°/n grid, valleys at r_in. n-fold symmetry folds the angle into a
// wedge around the tip at 0°, so one tip→valley measurement covers every
// arm. Glow rendering only needs the unsigned distance.
fn sd_star(p: vec2f, r_in: f32, n: u32) -> f32 {
    let r = length(p);
    let a = atan2(p.y, p.x);
    let sector = TAU / f32(n);
    // Fold onto the tip at 0°: t ∈ [-sector/2, sector/2].
    let t = a - sector * round(a / sector);
    let q = vec2f(r * cos(t), r * sin(t));
    let tip = vec2f(1.0, 0.0);
    let valley = vec2f(cos(sector * 0.5), sin(sector * 0.5)) * r_in;
    let b = valley - tip;
    let h = clamp(dot(q - tip, b) / dot(b, b), 0.0, 1.0);
    return length(q - tip - b * h);
}

// A snowflake: the base star plus `depth` generations of smaller stars on
// the n spokes, each generation's ring pushed out by the previous star size
// and twisted by `twist`. Min of scaled copies keeps the distance field
// conservative.
fn snowflake_de(p: vec2f, depth: u32, k: f32, r_in: f32, twist: f32, n: u32) -> f32 {
    var d = sd_star(p, r_in, n);
    var s = 1.0;
    var ring_r = 1.0;
    for (var i = 0u; i < depth; i++) {
        s *= k;
        for (var j = 0u; j < n; j++) {
            let a = TAU * f32(j) / f32(n) + twist * f32(i + 1);
            let c = vec2f(cos(a), sin(a)) * ring_r;
            d = min(d, sd_star((p - c) / s, r_in, n) * s);
        }
        ring_r += s;
    }
    return d;
}

// --- entry --------------------------------------------------------------------

@fragment
fn fs_main(@builtin(position) frag_coord: vec4f) -> @location(0) vec4f {
    let res = u.resolution;
    let uv = frag_coord.xy / res;
    let aspect = res.x / res.y;
    // Screen coords, aspect-corrected, centred.
    let p = (uv - 0.5) * vec2f(aspect, 1.0);

    // param(0) mode, (1) detail, (2) zoom, (3) spin, (4) tilt, (5) hue,
    // (6) spread, (7) escape, (8) power, (9) x, (10) y; param(11) is the
    // engine-integrated spin rate.
    let mode_f = clamp(param(0u), 0.0, 0.999) * 3.0;
    let detail = param(1u);
    let zoom = param(2u);
    let spin = param(11u);
    let tilt = param(4u);
    let hue_p = param(5u);
    let spread = param(6u);
    let escape = param(7u);
    let power = param(8u);
    let xy = vec2f(param(9u), param(10u));
    // x/y are measured from their defaults so every mode starts neutral:
    // Julia's c sits at the classic (-0.7269, 0.1889).
    let xy_off = xy - vec2f(-0.7269, 0.1889);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

    var col = vec3f(0.0);

    if mode_f < 2.0 {
        // --- Mandelbrot (mode_f 0..1) or Julia (1..2) ---
        let is_julia = mode_f >= 1.0;
        let max_iter = 48u + u32(detail * 256.0);
        let bailout = 2.0 + escape * 6.0;
        let pw = 2.0 + power * 6.0;
        // Log zoom, then a screen-space domain warp from tilt.
        let span = 3.4 * exp(-zoom * 7.0) / pop;
        let ra = spin * 0.15;
        let cr = cos(ra);
        let sr = sin(ra);
        let q0 = vec2f(cr * p.x - sr * p.y, sr * p.x + cr * p.y);
        let warp = (tilt - 0.5) * 0.5;
        let qw = q0 + warp * vec2f(sin(q0.y * 6.0), cos(q0.x * 6.0));
        let q = qw / span;
        var c = vec2f(0.0);
        var z0 = vec2f(0.0);
        if is_julia {
            // Julia: the view centres on the origin, x/y pick the constant.
            c = xy;
            z0 = q;
        } else {
            // Mandelbrot: the classic centre, panned by x/y around it.
            c = q + vec2f(-0.75, 0.0) + xy_off * 0.55;
            z0 = vec2f(0.0);
        }
        let et = escape2d(z0, c, max_iter, bailout, pw);
        let mu = et.x;
        if mu < 0.0 {
            // Interior: near-black with a whisper of the hue.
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
    } else {
        // --- Snowflake (mode_f 2..3) ---
        // detail = depth, zoom = size, tilt = twist, spread = branch scale,
        // escape = edge softness, power = arm count, x/y = elliptical
        // stretch around the neutral defaults.
        let depth = 2u + u32(detail * 2.0);
        let k = 0.25 + 0.4 * spread;
        let r_in = mix(0.30, 0.75, escape);
        let twist = (tilt - 0.5) * 1.4;
        let n_arms = 6u + u32(power * 6.0);
        // Total reach along the spokes, so the flake always fits the frame.
        var reach = 1.0;
        var s_acc = 1.0;
        for (var i = 0u; i < depth; i++) {
            s_acc *= k;
            reach += s_acc;
        }
        let R = mix(0.42, 0.15, zoom) / pop;
        let a0 = spin * 0.6;
        let ca = cos(a0);
        let sa = sin(a0);
        // Map the whole flake (reach in star units) onto the world radius R.
        var q = vec2f(ca * p.x + sa * p.y, sa * p.x - ca * p.y) * reach / R;
        let stretch = clamp(1.0 + xy_off * 0.35, vec2f(0.4), vec2f(2.5));
        q = vec2f(q.x / stretch.x, q.y / stretch.y);
        let d = snowflake_de(q, depth, k, r_in, twist, n_arms);
        let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
        let g = exp(-d * mix(26.0, 7.0, escape));
        let snow_col = fosfora_hsv_to_rgb(hue, 0.62, 1.0);
        let flash_col = fosfora_hsv_to_rgb(fract(hue + 0.5), 0.55, 1.0);
        col = bg;
        col += snow_col * (g * (0.55 + 0.32 * u.bass) + exp(-d * 3.0) * 0.10) * bright;
        col += flash_col * g * g * 0.25 * u.beat;
    }

    return vec4f(min(col, vec3f(1.6)), 1.0);
}