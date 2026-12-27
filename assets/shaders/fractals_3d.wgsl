// Fractals 3D: a raymarched Mandelbulb with a tunable exponent — power
// morphs the bulb from a soft blob into a spiky sixteen-armed monster.
// Detail deepens the iteration, zoom dives the camera, spin orbits, tilt
// changes the elevation, hue and spread colour by surface normal, glow
// swells the halo. No feedback and no u.time: every pixel is a pure
// function of the uniforms and the frame-stepped rate integrals, so
// renders are reproducible and loop-export safe.

const MAX_STEPS: u32 = 96u;
const MAX_DIST: f32 = 9.0;

struct March {
    t: f32,
    hit: bool,
    glow: f32,
};

// Mandelbulb distance estimator, spherical-trigonometric form, tunable
// power. The polar angles must be scaled by the power — without that the
// DE degenerates into a spherical zero-shell at r=1 and every ray hits a
// smooth ball instead of the bulb.
fn mandelbulb_de(p: vec3f, iters: u32, pw: f32) -> f32 {
    var z = p;
    var dr = 1.0;
    var r = 0.0;
    for (var i = 0u; i < iters; i++) {
        r = length(z);
        if (r > 2.0) {
            break;
        }
        let theta = acos(clamp(z.z / max(r, 1e-6), -1.0, 1.0)) * pw;
        let phi = atan2(z.y, z.x) * pw;
        dr = pow(r, pw - 1.0) * pw * dr + 1.0;
        let zr = pow(r, pw);
        let s = sin(theta);
        z = zr * vec3f(s * cos(phi), s * sin(phi), cos(theta)) + p;
    }
    return 0.5 * log(max(r, 1e-5)) * r / dr;
}

fn normal3d(p: vec3f, iters: u32, pw: f32) -> vec3f {
    let e = 0.0007;
    let a = vec3f(e, e, -e);
    let b = vec3f(-e, -e, e);
    let c = vec3f(-e, e, -e);
    let d = vec3f(e, -e, e);
    return normalize(
        a * mandelbulb_de(p + a, iters, pw)
            + b * mandelbulb_de(p + b, iters, pw)
            + c * mandelbulb_de(p + c, iters, pw)
            + d * mandelbulb_de(p + d, iters, pw),
    );
}

fn march3d(ro: vec3f, rd: vec3f, iters: u32, pw: f32) -> March {
    var t = 0.02;
    var glow = 0.0;
    var hit = false;
    for (var i = 0u; i < MAX_STEPS; i++) {
        let p = ro + rd * t;
        let d = mandelbulb_de(p, iters, pw);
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

@fragment
fn fs_main(@builtin(position) frag_coord: vec4f) -> @location(0) vec4f {
    let res = u.resolution;
    let uv = frag_coord.xy / res;
    let aspect = res.x / res.y;
    // Screen coords, aspect-corrected, centred.
    let p = (uv - 0.5) * vec2f(aspect, 1.0);

    // param(0) power, (1) detail, (2) zoom, (3) spin, (4) tilt, (5) hue,
    // (6) spread, (7) glow; param(8) is the engine-integrated spin rate.
    let pw = 2.0 + clamp(param(0u), 0.0, 1.0) * 14.0;
    let iters = 4u + u32(param(1u) * 8.0);
    let zoom = param(2u);
    let spin = param(8u);
    let tilt = param(4u);
    let hue_p = param(5u);
    let spread = param(6u);
    let glow = param(7u);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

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

    let m = march3d(ro, rd, iters, pw);
    // Background: cool dark gradient.
    let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
    let glow_col = fosfora_hsv_to_rgb(fract(hue + 0.45), 0.7, 1.0);
    var col = bg;
    if m.hit {
        let hp = ro + rd * m.t;
        let n = normal3d(hp, iters, pw);
        let sun = normalize(vec3f(0.6, 0.75, -0.45));
        let ndl = pow(max(dot(n, sun), 0.0), 1.25);
        let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
        let base_h = fract(hue + n.y * 0.18 * spread + m.t * 0.012);
        let base = fosfora_hsv_to_rgb(base_h, 0.72, 0.82);
        col = base * (0.05 + 0.95 * ndl) * bright;
        col += glow_col * rim * mix(0.10, 0.50, glow);
        col = mix(col, bg, 1.0 - exp(-m.t * 0.10));
    }
    col += glow_col * m.glow * mix(0.05, 0.50, glow);

    return vec4f(min(col, vec3f(1.6)), 1.0);
}