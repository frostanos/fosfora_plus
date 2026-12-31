// Snowflake Flight — fly through an endless field of Koch snowflake
// crystals.
//
// The camera weaves along a path whose angle, radius and height run at
// incommensurate frequencies, so the flight never repeats within a
// session; the phase comes from the integrated spin rate, keeping renders
// reproducible and loop-export safe. The world is the 2D snowflake
// distance field (the same stars used by the Fractals 2D effect), scaled,
// extruded into thin plates and repeated on a 3D lattice — the camera
// flies through the gaps between the crystals. A gradient push keeps the
// camera at a safe clearance from every plate: it hovers "almost there"
// and never lands. The field is unsigned, so the tetrahedral gradient
// cancels at the surface — shading takes its normal from screen-space
// derivatives instead. No feedback and no u.time.

const TAU: f32 = 6.283185307179586;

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
// and twisted by `twist`. Min-of-scaled-copies keeps the field conservative.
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

const MAX_STEPS: u32 = 96;
const MAX_DIST: f32 = 14.0;
// Clearance the camera keeps from every plate.
const SAFE: f32 = 0.75;
// Plate half-thickness and the snowflake's shape constants (matching the
// 2D effect's neutral defaults).
const THICK: f32 = 0.13;
const K: f32 = 0.45;
const R_IN: f32 = 0.5;
const TWIST: f32 = 0.3;
const N_ARMS: u32 = 6;

struct March {
    t: f32,
    hit: bool,
    glow: f32,
};

// One crystal: the 2D flake scaled to world radius `R`, extruded into a
// plate of half-thickness THICK, repeated on the `cell` lattice. Folding
// with mod keeps the field exact across cell borders.
// mod(p + hc, cell) - hc per axis — WGSL has no `mod` builtin.
fn fold_axis(p: f32, cell: f32, hc: f32) -> f32 {
    let t = p + hc;
    return t - cell * floor(t / cell) - hc;
}

fn snowflake_field(p: vec3f, R: f32, depth: u32, cell: f32) -> f32 {
    let hc = 0.5 * cell;
    let q = vec3f(fold_axis(p.x, cell, hc), fold_axis(p.y, cell, hc), fold_axis(p.z, cell, hc));
    // Far cull: the crystal fits inside a sphere of radius `reach` around
    // the cell centre, so a point farther out is at least `lq - reach` from
    // any plate. The old version culled against the bounding sphere itself,
    // so the marcher crawled along an invisible shell and registered hits on
    // it — round blobs instead of crystals. The cull now fires only well
    // outside the crystal, where the glow term is already negligible.
    let reach = 1.8 * R + THICK;
    let lq = length(q);
    if (lq > reach + 0.4) {
        return lq - reach;
    }
    let d2 = snowflake_de(q.xy / R, depth, K, R_IN, TWIST, N_ARMS) * R;
    let dz = abs(q.z) - THICK;
    // Extrusion of an unsigned 2D distance: the plate's surface distance.
    return sqrt(d2 * d2 + max(dz, 0.0) * max(dz, 0.0));
}

fn march3d(ro: vec3f, rd: vec3f, R: f32, depth: u32, cell: f32) -> March {
    var t = 0.02;
    var glow = 0.0;
    var hit = false;
    for (var i = 0u; i < MAX_STEPS; i++) {
        let p = ro + rd * t;
        let d = snowflake_field(p, R, depth, cell);
        // max(d, 0): a step that lands inside a plate would explode
        // exp(-d·k) and wash the frame in glow.
        glow += exp(-max(d, 0.0) * 30.0) * 0.02;
        if (d < 0.0012 * t) {
            hit = true;
            break;
        }
        t += d * 0.8;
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
    let p = (uv - 0.5) * vec2f(aspect, 1.0);

    // param(0) size, (1) detail, (1) cell lattice, (3) spin (speed fader;
    // the integrated phase is param(8)), (4) weave, (5) hue, (6) spread,
    // (7) glow.
    let cell = 3.2 + clamp(param(2u), 0.0, 1.0) * 1.2;
    let depth = 1u + u32(clamp(param(1u), 0.0, 1.0) * 2.0);
    // Crystal radius, clamped so a crystal never overflows its cell — the
    // flake reaches ~1.74 flake-units, and 0.28·cell keeps the gaps open.
    let R = min(0.5 + clamp(param(0u), 0.0, 1.0) * 0.7, 0.28 * cell);
    let s = param(8u) * 3.0;
    let weave = param(4u);
    let hue_p = param(5u);
    let spread = param(6u);
    let glow = param(7u);

    // Fixed audio response — bind features to the faders for more.
    let pop = 1.0 + u.bass * 0.18 + u.kick * 0.25 + u.beat * 0.14;
    let bright = min(1.0 + u.rms * 0.25, 1.25);
    let hue = fract(hue_p + u.centroid * 0.08);

    // The flight path: incommensurate frequencies → never repeats.
    let dist = 4.6 / pop;
    let h_amp = dist * 0.5 * weave;
    let ang = s * 0.35;
    let rad = dist * (1.0 + 0.25 * sin(s * 0.217 + 0.7));
    let h = h_amp * sin(s * 0.131 + 2.1);
    var ro = vec3f(cos(ang) * rad, h, sin(ang) * rad);
    // Keep the camera off the plates: when it comes within SAFE of one,
    // slide it along the field gradient until the clearance holds. The
    // flight hovers close to the crystals and never lands on them.
    var d_cam = snowflake_field(ro, R, depth, cell);
    if (d_cam < SAFE) {
        for (var i = 0u; i < 2u; i++) {
            let e = 0.02;
            let g = vec3f(
                snowflake_field(ro + vec3f(e, 0.0, 0.0), R, depth, cell)
                    - snowflake_field(ro - vec3f(e, 0.0, 0.0), R, depth, cell),
                snowflake_field(ro + vec3f(0.0, e, 0.0), R, depth, cell)
                    - snowflake_field(ro - vec3f(0.0, e, 0.0), R, depth, cell),
                snowflake_field(ro + vec3f(0.0, 0.0, e), R, depth, cell)
                    - snowflake_field(ro - vec3f(0.0, 0.0, e), R, depth, cell),
            );
            let gl = max(length(g), 1e-5);
            ro += (g / gl) * (SAFE - d_cam);
            d_cam = snowflake_field(ro, R, depth, cell);
        }
    }
    // Look ahead along the path — the lattice has no centre to aim at.
    let s2 = s + 3.0;
    let ahead = vec3f(
        cos(s2 * 0.35) * dist * (1.0 + 0.25 * sin(s2 * 0.217 + 0.7)),
        h_amp * sin(s2 * 0.131 + 2.1),
        sin(s2 * 0.35) * dist * (1.0 + 0.25 * sin(s2 * 0.217 + 0.7)),
    );
    let fwd = normalize(ahead - ro);
    let right = normalize(cross(fwd, vec3f(0.0, 1.0, 0.0)));
    let up = cross(right, fwd);
    let rd = normalize(fwd * 1.5 + right * p.x + up * p.y);

    let m = march3d(ro, rd, R, depth, cell);
    let bg = mix(vec3f(0.010, 0.012, 0.020), vec3f(0.030, 0.028, 0.045), uv.y);
    let glow_col = fosfora_hsv_to_rgb(fract(hue + 0.45), 0.7, 1.0);
    var col = bg;
    if m.hit {
        let hp = ro + rd * m.t;
        // Unsigned field: the tetrahedral gradient cancels at the surface,
        // so shade with the screen-space derivative normal, flipped
        // against the ray.
        var n = normalize(cross(dpdx(hp), dpdy(hp)));
        n = select(n, -n, dot(n, rd) > 0.0);
        let sun = normalize(vec3f(0.6, 0.75, -0.45));
        let ndl = pow(max(dot(n, sun), 0.0), 1.25);
        let rim = pow(1.0 - max(dot(n, -rd), 0.0), 3.0);
        let base_h = fract(hue + n.y * 0.18 * spread + m.t * 0.012);
        let base = fosfora_hsv_to_rgb(base_h, 0.72, 0.82);
        // Generous ambient: the close passes fill the frame, and with a
        // sun-only term they would read as a dark slab.
        col = base * (0.16 + 0.84 * ndl) * bright;
        col += glow_col * rim * mix(0.10, 0.50, glow);
        col = mix(col, bg, 1.0 - exp(-m.t * 0.09));
    }
    col += glow_col * m.glow * mix(0.05, 0.50, glow);

    return vec4f(min(col, vec3f(1.6)), 1.0);
}