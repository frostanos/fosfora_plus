// Fractal Flight — fly endlessly through a Mandelbox world.
//
// The camera weaves along a path built from incommensurate frequencies
// (angle, radius and height never repeat together), so the flight feels
// endless; speed and altitude ride the faders and the structure morphs
// with scale. The distance estimator is Rrrola's Mandelbox form (box
// fold, sphere fold, running derivative in q.w) as used by
// RYAN-RC/fractal-flight (MIT); a bounding-sphere early-out keeps the
// march cheap. Hue and spread colour by surface normal, glow swells the
// halo. No feedback and no u.time: every pixel is a pure function of the
// uniforms and the frame-stepped rate integrals, so renders are
// reproducible and loop-export safe.

const MAX_STEPS: u32 = 96;
const MAX_DIST: f32 = 12.0;
// The attractor fits inside this radius for every scale setting; outside
// it the distance is at least |p| - R_BOUND, which keeps the march cheap
// on empty rays. Conservative on purpose — an early-out that fires inside
// the attractor would punch holes in the surface.
const R_BOUND: f32 = 6.5;
// Sphere-fold radius squared and fold limit — classic Mandelbox values.
const MR2: f32 = 0.25;
const FL: f32 = 1.0;
// Clearance the camera keeps from the surface: the weave and the bass pop
// push it close, but it is never allowed to arrive — "almost there, never
// touching" is the flight's whole feel.
const SAFE: f32 = 0.55;

struct March {
    t: f32,
    hit: bool,
    glow: f32,
};

// Mandelbox distance estimator (Rrrola's form). q.w carries the running
// derivative so the ratio length(q.xyz)/q.w stays distance-like.
fn mandelbox_de(p: vec3f, sc: f32, iters: u32) -> f32 {
    let pp = dot(p, p);
    if (pp > R_BOUND * R_BOUND) {
        return sqrt(pp) - R_BOUND;
    }
    let scalev = vec4f(sc, sc, sc, abs(sc)) / MR2;
    var q = vec4f(p, 1.0);
    let q0 = q;
    for (var i = 0u; i < iters; i++) {
        // Box fold: reflect the point back into the [-FL, FL] cube.
        q = vec4f(clamp(q.xyz, vec3f(-FL), vec3f(FL)) * 2.0 - q.xyz, q.w);
        // Sphere fold: push points out of the minimum-radius ball, and
        // carry the same factor into the derivative (q.w).
        let r2 = dot(q.xyz, q.xyz);
        q = q * clamp(max(MR2 / r2, MR2), 0.0, 1.0);
        q = q * scalev + q0;
    }
    return (length(q.xyz) - abs(sc - 1.0)) / q.w - pow(abs(sc), -12.0);
}

fn normal3d(p: vec3f, sc: f32, iters: u32) -> vec3f {
    let e = 0.0009;
    let a = vec3f(e, e, -e);
    let b = vec3f(-e, -e, e);
    let c = vec3f(-e, e, -e);
    let d = vec3f(e, -e, e);
    return normalize(
        a * mandelbox_de(p + a, sc, iters)
            + b * mandelbox_de(p + b, sc, iters)
            + c * mandelbox_de(p + c, sc, iters)
            + d * mandelbox_de(p + d, sc, iters),
    );
}

fn march3d(ro: vec3f, rd: vec3f, sc: f32, iters: u32) -> March {
    var t = 0.02;
    var glow = 0.0;
    var hit = false;
    for (var i = 0u; i < MAX_STEPS; i++) {
        let p = ro + rd * t;
        let d = mandelbox_de(p, sc, iters);
        // max(d, 0): a step that lands inside the field would explode
        // exp(-d·k) and wash the whole surface in glow. The flight runs
        // INSIDE the dense field, so the falloff is sharp and the
        // accumulation small — glow accents near-surfaces instead of
        // saturating every corridor step.
        glow += exp(-max(d, 0.0) * 45.0) * 0.02;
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

    // param(0) scale, (1) detail, (2) zoom, (3) spin (speed fader; the
    // integrated phase is param(8)), (4) weave, (5) hue, (6) spread,
    // (7) glow.
    let sc = 1.6 + clamp(param(0u), 0.0, 1.0) * 1.9;
    // Iterations stay low: the Mandelbox's fine cubic detail aliases into
    // moiré at low render resolutions (the reference implementation hides
    // this with temporal AA, which this effect does not have). 4..7 keeps
    // the structure readable from thumbnail size up; the fader's top end
    // is for high-resolution renders.
    let iters = 4u + u32(clamp(param(1u), 0.0, 1.0) * 3.0);
    let zoom = param(2u);
    // The integrated spin is the flight phase. Gain 3 turns the fader's
    // range into a real flight speed; at 0 the integral holds and the
    // camera freezes mid-air — "permanent flight or not" is one fader.
    let s = param(8u) * 3.0;
    let weave = param(4u);
    let hue_p = param(5u);
    let spread = param(6u);
    let glow = param(7u);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

    // The flight path: angle, radius and height each run at their own
    // frequency, so the weave never repeats — the world feels endless.
    // The base distance keeps the camera OUTSIDE the filament zone (inside
    // it, the view is a flat porous wall); the bass pop and the radius
    // weave dive it toward the surface for near-misses, and the SAFE push
    // below keeps those dives from ever arriving.
    let dist = mix(8.0, 2.6, zoom) / pop;
    let h_amp = dist * 0.55 * weave;
    let ang = s * 0.35;
    let rad = dist * (1.0 + 0.25 * sin(s * 0.217 + 0.7));
    let h = h_amp * sin(s * 0.131 + 2.1);
    var ro = vec3f(cos(ang) * rad, h, sin(ang) * rad);
    // Keep the camera off the surface: when the weave or the bass pop
    // brings it within SAFE of the field, scale it radially outward
    // until the clearance holds again. The flight hovers "almost there"
    // and never arrives, however hard the audio pushes.
    var d_cam = mandelbox_de(ro, sc, iters);
    if (d_cam < SAFE) {
        for (var i = 0u; i < 3u; i++) {
            let rl = max(length(ro), 1e-3);
            ro *= 1.0 + max(SAFE - d_cam, 0.0) / rl;
            d_cam = mandelbox_de(ro, sc, iters);
        }
    }
    // Look ahead along the path, biased toward the centre — a forward
    // flight feel rather than a side-on orbit.
    let s2 = s + 3.0;
    let ahead = vec3f(
        cos(s2 * 0.35) * dist * (1.0 + 0.25 * sin(s2 * 0.217 + 0.7)),
        h_amp * sin(s2 * 0.131 + 2.1),
        sin(s2 * 0.35) * dist * (1.0 + 0.25 * sin(s2 * 0.217 + 0.7)),
    );
    let fwd = normalize(normalize(ahead - ro) * 0.6 + normalize(-ro) * 0.4);
    let right = normalize(cross(fwd, vec3f(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let rd = normalize(fwd * 1.5 + right * p.x + up * p.y);

    let m = march3d(ro, rd, sc, iters);
    // Background: cool dark gradient.
    let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
    let glow_col = fosfora_hsv_to_rgb(fract(hue + 0.45), 0.7, 1.0);
    var col = bg;
    if m.hit {
        let hp = ro + rd * m.t;
        let n = normal3d(hp, sc, iters);
        let sun = normalize(vec3f(0.6, 0.75, -0.45));
        let ndl = pow(max(dot(n, sun), 0.0), 1.25);
        let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
        let base_h = fract(hue + n.y * 0.18 * spread + m.t * 0.012);
        let base = fosfora_hsv_to_rgb(base_h, 0.72, 0.82);
        col = base * (0.05 + 0.95 * ndl) * bright;
        col += glow_col * rim * mix(0.10, 0.50, glow);
        col = mix(col, bg, 1.0 - exp(-m.t * 0.09));
    }
    col += glow_col * m.glow * mix(0.05, 0.50, glow);

    return vec4f(min(col, vec3f(1.6)), 1.0);
}