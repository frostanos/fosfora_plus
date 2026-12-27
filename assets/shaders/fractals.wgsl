// Fractals: raymarched Mandelbulb, 2D Mandelbrot & Julia, and a hexagonal
// snowflake with Koch-style branching. One mode fader picks the set; detail,
// zoom, spin, tilt, hue, spread, escape radius and the audio amount steer
// them. No feedback and no u.time: every pixel is a pure function of the
// uniforms and the frame-stepped rate integrals, so renders are
// reproducible and loop-export safe.

const TAU: f32 = 6.283185307179586;
const MAX_STEPS: u32 = 96u;
const MAX_DIST: f32 = 9.0;

struct March {
    t: f32,
    hit: bool,
    glow: f32,
};

// --- 3D distance estimators -------------------------------------------------

// Mandelbulb (power 8), the classic spherical-trigonometric iteration.
fn mandelbulb_de(p: vec3f, iters: u32) -> f32 {
    var z = p;
    var dr = 1.0;
    var r = 0.0;
    for (var i = 0u; i < iters; i++) {
        r = length(z);
        if (r > 2.0) {
            break;
        }
        // Polar form of z, with the angles scaled by the power — that
        // multiplication IS the Mandelbulb map (8-fold lobes); without it
        // the DE degenerates into a spherical zero-shell at r=1.
        let theta = acos(clamp(z.z / max(r, 1e-6), -1.0, 1.0)) * 8.0;
        let phi = atan2(z.y, z.x) * 8.0;
        dr = pow(r, 7.0) * 8.0 * dr + 1.0;
        let zr = pow(r, 8.0);
        let s = sin(theta);
        z = zr * vec3f(s * cos(phi), s * sin(phi), cos(theta)) + p;
    }
    return 0.5 * log(max(r, 1e-5)) * r / dr;
}

fn fractal_de(p: vec3f, iters: u32) -> f32 {
    return mandelbulb_de(p, iters);
}

fn normal3d(p: vec3f, iters: u32) -> vec3f {
    let e = 0.0007;
    let a = vec3f(e, e, -e);
    let b = vec3f(-e, -e, e);
    let c = vec3f(-e, e, -e);
    let d = vec3f(e, -e, e);
    return normalize(
        a * fractal_de(p + a, iters)
            + b * fractal_de(p + b, iters)
            + c * fractal_de(p + c, iters)
            + d * fractal_de(p + d, iters),
    );
}

fn march3d(ro: vec3f, rd: vec3f, iters: u32) -> March {
    var t = 0.02;
    var glow = 0.0;
    var hit = false;
    for (var i = 0u; i < MAX_STEPS; i++) {
        let p = ro + rd * t;
        let d = fractal_de(p, iters);
        // max(d, 0): a step that lands inside the set has negative d, and
        // exp(-d·k) would explode there and wash the whole surface in glow.
        glow += exp(-max(d, 0.0) * 22.0) * 0.035;
        if (d < 0.0009 * t) {
            hit = true;
            break;
        }
        t += d * 0.85;
        if (t > MAX_DIST) {
            break;
        }
    }
    return March(t, hit, min(glow, 1.5));
}

// --- 2D escape time ----------------------------------------------------------

// Smooth iteration count; -1.0 marks "never escaped" (interior).
fn escape2d(z0: vec2f, c: vec2f, max_iter: u32, bailout: f32) -> f32 {
    var z = z0;
    var m2 = dot(z, z);
    var escaped = false;
    var mu = 0.0;
    let bl2 = bailout * bailout;
    for (var i = 0u; i < max_iter; i++) {
        z = vec2f(z.x * z.x - z.y * z.y, 2.0 * z.x * z.y) + c;
        m2 = dot(z, z);
        if (m2 > bl2) {
            escaped = true;
            mu = f32(i) + 1.0 - log2(0.5 * log(m2) / log(bailout));
            break;
        }
    }
    if !escaped {
        return -1.0;
    }
    return mu;
}

// --- 2D snowflake (hexagonal, Koch-style branching) --------------------------

// Unsigned distance to a 12-vertex star polygon: tips at radius 1 on the
// 60° grid, valleys at r_in. Six-fold symmetry folds the angle into a
// [-30°, 30°] wedge, so one tip→valley segment measurement covers all six
// arms. Glow rendering only needs the unsigned distance.
fn sd_star(p: vec2f, r_in: f32) -> f32 {
    let r = length(p);
    let a = atan2(p.y, p.x);
    let sector = TAU / 6.0;
    // Fold onto the tip at 0°: t ∈ [-30°, 30°].
    let t = a - sector * round(a / sector);
    let q = vec2f(r * cos(t), r * sin(t));
    let tip = vec2f(1.0, 0.0);
    let valley = vec2f(cos(sector * 0.5), sin(sector * 0.5)) * r_in;
    let b = valley - tip;
    let h = clamp(dot(q - tip, b) / dot(b, b), 0.0, 1.0);
    return length(q - tip - b * h);
}

// A snowflake: the base star plus `depth` generations of smaller stars on
// the six spokes, each generation's ring pushed out by the previous star
// size and twisted by `twist` — Koch-style branching, hexagonal symmetry.
// Min of scaled star distances keeps it a conservative distance field.
fn snowflake_de(p: vec2f, depth: u32, k: f32, r_in: f32, twist: f32) -> f32 {
    var d = sd_star(p, r_in);
    var s = 1.0;
    var ring_r = 1.0;
    for (var i = 0u; i < depth; i++) {
        s *= k;
        for (var j = 0u; j < 6; j++) {
            let a = TAU * f32(j) / 6.0 + twist * f32(i + 1);
            let c = vec2f(cos(a), sin(a)) * ring_r;
            d = min(d, sd_star((p - c) / s, r_in) * s);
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
    // (6) spread, (7) escape, (8) audio, (9) julia_x, (10) julia_y.
    // param(11) is the engine-integrated spin rate (`"rates": ["spin"]`).
    let mode_f = clamp(param(0u), 0.0, 0.999) * 4.0;
    let detail = param(1u);
    let zoom = param(2u);
    let spin = param(11u);
    let tilt = param(4u);
    let hue_p = param(5u);
    let spread = param(6u);
    let escape = param(7u);
    let aud = param(8u);
    let julia_c = vec2f(param(9u), param(10u));

    // Audio: bass/kick/beat pop the zoom, rms lifts the brightness, the
    // spectrum's centre drifts the hue.
    let pop = 1.0 + aud * (u.bass * 0.25 + u.kick * 0.35 + u.beat * 0.20);
    let bright = min(1.0 + aud * u.rms * 0.35, 1.3);
    let hue = fract(hue_p + u.centroid * 0.12 * aud);

    var col = vec3f(0.0);

    if mode_f < 1.0 {
        // 3D path: the Mandelbulb.
        let iters = 4u + u32(detail * 8.0);
        let dist = mix(2.9, 1.05, zoom) / pop;
        let ang = spin * 0.6;
        let el = (tilt - 0.5) * 2.1;
        // Orbit camera around the origin.
        let cy = cos(ang);
        let sy = sin(ang);
        var ro = vec3f(sy * dist, 0.0, cy * dist);
        let cx = cos(el);
        let sx = sin(el);
        ro = vec3f(ro.x, cx * ro.y - sx * ro.z, sx * ro.y + cx * ro.z);
        let fwd = normalize(-ro);
        let right = normalize(cross(fwd, vec3f(0.0, 1.0, 0.0)));
        let up = cross(right, fwd);
        let rd = normalize(fwd * 1.5 + right * p.x + up * p.y);

        let m = march3d(ro, rd, iters);
        // Background: cool dark gradient.
        let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
        let glow_col = fosfora_hsv_to_rgb(fract(hue + 0.45), 0.7, 1.0);
        if m.hit {
            let hp = ro + rd * m.t;
            let n = normal3d(hp, iters);
            let sun = normalize(vec3f(0.6, 0.75, -0.45));
            let ndl = pow(max(dot(n, sun), 0.0), 1.25);
            let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
            let base_h = fract(hue + n.y * 0.18 * spread + m.t * 0.012);
            let base = fosfora_hsv_to_rgb(base_h, 0.72, 0.82);
            col = base * (0.05 + 0.95 * ndl) * bright;
            col += glow_col * rim * 0.35;
            col = mix(col, bg, 1.0 - exp(-m.t * 0.10));
        } else {
            col = bg;
        }
        col += glow_col * m.glow * 0.25;
    } else if mode_f < 3.0 {
        // --- 2D escape-time: Mandelbrot (mode_f 1..2) or Julia (2..3) ---
        let is_julia = mode_f >= 2.0;
        let max_iter = 48u + u32(detail * 256.0);
        let bailout = 2.0 + escape * 6.0;
        // Log zoom, gently: full set at zoom 0, deep at 1.
        let span = 3.4 * exp(-zoom * 7.0) / pop;
        let ra = spin * 0.15;
        let cr = cos(ra);
        let sr = sin(ra);
        var q = vec2f(cr * p.x - sr * p.y, sr * p.x + cr * p.y);
        q = q / span;
        let centre = vec2f(-0.75, 0.0);
        let pt = q + centre;
        var c = pt;
        var z0 = vec2f(0.0);
        if is_julia {
            c = julia_c;
            z0 = pt;
        }
        let mu = escape2d(z0, c, max_iter, bailout);
        if mu < 0.0 {
            // Interior: near-black with a whisper of the hue.
            col = fosfora_hsv_to_rgb(hue, 0.9, 0.035) * bright;
        } else {
            let t = mu / f32(max_iter);
            let band = fract(hue + t * spread * 3.0);
            let v = (0.08 + 0.92 * pow(t, 0.35)) * bright;
            col = fosfora_hsv_to_rgb(band, 0.78, 1.0) * v;
            col += fosfora_hsv_to_rgb(fract(hue + 0.5), 0.6, 1.0)
                * pow(1.0 - t, 6.0) * 0.25 * aud * u.beat;
        }
    } else {
        // --- Snowflake (mode_f 3..4): hexagonal star, Koch-style branching.
        // detail = depth, zoom = size, tilt twists each generation's ring,
        // spread = branch scale, escape = edge softness; julia_x/y unused.
        let depth = 2u + u32(detail * 2.0);
        let k = 0.25 + 0.4 * spread;
        let r_in = mix(0.30, 0.75, escape);
        let twist = (tilt - 0.5) * 1.4;
        // Total reach along a spoke, so the flake always fits the frame.
        var reach = 1.0;
        var sr = 1.0;
        for (var i = 0u; i < depth; i++) {
            sr *= k;
            reach += sr;
        }
        let R = mix(0.42, 0.15, zoom) / pop;
        let a0 = spin * 0.6;
        let ca = cos(a0);
        let sa = sin(a0);
        // Map the whole flake (reach in star units) onto the world radius R.
        let q = vec2f(ca * p.x + sa * p.y, sa * p.x - ca * p.y) * reach / R;
        let d = snowflake_de(q, depth, k, r_in, twist);
        let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
        let g = exp(-d * mix(26.0, 7.0, escape));
        let snow_col = fosfora_hsv_to_rgb(hue, 0.62, 1.0);
        let flash_col = fosfora_hsv_to_rgb(fract(hue + 0.5), 0.55, 1.0);
        col = bg;
        col += snow_col * (g * (0.55 + 0.45 * u.bass * aud) + exp(-d * 3.0) * 0.10) * bright;
        col += flash_col * g * g * 0.35 * aud * u.beat;
    }

    return vec4f(min(col, vec3f(1.6)), 1.0);
}