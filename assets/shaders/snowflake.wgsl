// Snowflake — a Koch-style crystal with n-fold symmetry and recursive
// branching.
//
// Arms set the symmetry (6..12), depth grows the generations of smaller
// stars on the spokes, branch scales them, twist rotates each generation's
// ring, size frames the crystal, edge softens the glow and stretch draws it
// out; spin rotates via the engine-integrated rate. The bass swells the
// crystal and the beat flashes it. No feedback and no u.time: every pixel is
// a pure function of the uniforms and the frame-stepped rate integral, so
// renders are reproducible.

const TAU: f32 = 6.283185307179586;

// --- snowflake (n-fold, Koch-style branching) ---------------------------------

// Unsigned distance to a 2n-vertex star polygon: tips at radius 1 on the
// 360°/n grid, valleys at r_in. n-fold symmetry folds the angle into a
// wedge around the tip at 0°, so one tip→valley measurement covers every
// arm. Glow rendering only needs the unsigned distance.
fn sd_star(p: vec2f, r_in: f32, n: u32) -> f32 {
    let r = length(p);
    let a = atan2(p.y, p.x);
    let sector = TAU / f32(n);
    // Fold to the tip at 0°: t ∈ [-sector/2, sector/2].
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

    // param(0) arms, (1) depth, (2) size, (3) twist, (4) branch,
    // (5) spin speed, (6) edge, (7) hue, (8) stretch; param(9) is the
    // engine-integrated spin rate.
    let n_arms = 6u + u32(param(0u) * 6.0);
    let depth = 2u + u32(param(1u) * 2.0);
    let k = 0.25 + 0.4 * param(4u);
    let r_in = mix(0.30, 0.75, param(6u));
    let twist = (param(3u) - 0.5) * 1.4;
    let spin = param(9u);
    let hue_p = param(7u);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

    // Total reach along the spokes so the flake always fits the frame.
    var reach = 1.0;
    var s_acc = 1.0;
    for (var i = 0u; i < depth; i++) {
        s_acc *= k;
        reach += s_acc;
    }
    let R = mix(0.42, 0.15, param(2u)) / pop;
    let a0 = spin * 0.6;
    let ca = cos(a0);
    let sa = sin(a0);
    // Map the whole flake (reach in star units) into screen space.
    let q0 = vec2f(ca * p.x + sa * p.y, sa * p.x - ca * p.y) * reach / R;
    // Elliptical stretch: 0 keeps it round, 1 makes it twice as tall.
    let q = vec2f(q0.x, q0.y / (1.0 + param(8u)));

    let d = snowflake_de(q, depth, k, r_in, twist, n_arms);
    let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
    let g = exp(-d * mix(26.0, 7.0, param(6u)));
    let snow_col = fosfora_hsv_to_rgb(hue, 0.62, 1.0);
    let flash_col = fosfora_hsv_to_rgb(fract(hue + 0.5), 0.55, 1.0);
    var col = bg;
    col += snow_col * (g * (0.55 + 0.32 * u.bass) + exp(-d * 3.0) * 0.10) * bright;
    col += flash_col * g * g * 0.25 * u.beat;

    return vec4f(min(col, vec3f(1.6)), 1.0);
}