// Shapes — 2D SDF primitives with audio-reactive swell and glow.
// Six shapes selected by the shape fader: circle, ring, box, triangle, star
// (polar harmonic) and grid (tiled boxes). Bass/kick/beat swell the radius,
// rms feeds the halo, centroid drifts the hue. No feedback: every frame is a
// clean render, so the shape fader can be swept live without trails.

const TAU: f32 = 6.28318530718;

// Rotation matrix for angle a (column-major constructor: col0=(c,s), col1=(-s,c)).
fn shapes_rot(a: f32) -> mat2x2f {
    let c = cos(a);
    let s = sin(a);
    return mat2x2f(c, s, -s, c);
}

// Axis-aligned box, half-extents b. Negative inside, positive outside.
fn shapes_box(p: vec2f, b: vec2f) -> f32 {
    let q = abs(p) - b;
    return length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0);
}

// Equilateral triangle, apex up, circumradius r: max of the three edge
// half-plane distances (inradius r/2). Negative inside.
fn shapes_tri(p: vec2f, r: f32) -> f32 {
    let h = r * 0.5;
    let d_bottom = -p.y - h;
    let d_right = dot(p, vec2f(0.8660254, 0.5)) - h;
    let d_left = dot(p, vec2f(-0.8660254, 0.5)) - h;
    return max(d_bottom, max(d_right, d_left));
}

// Rounded star: radius modulated by cos(points * angle). Exact sign
// (negative inside); reads as a soft-edged star or flower.
fn shapes_star(p: vec2f, r: f32, points: f32) -> f32 {
    let a = atan2(p.y, p.x);
    let rr = r * (0.72 + 0.28 * cos(points * a));
    return length(p) - rr;
}

// Lattice of squares: tile p into cells x cells boxes, measure in cell space
// and scale the distance back. Negative inside a box.
fn shapes_grid(p: vec2f, cells: f32, half: f32) -> f32 {
    let q = fract(p * cells) - 0.5;
    return shapes_box(q, vec2f(half)) / cells;
}

@fragment
fn fs_main(@builtin(position) frag_coord: vec4f) -> @location(0) vec4f {
    let res = u.resolution;
    let uv = frag_coord.xy / res;
    let aspect = res.x / res.y;
    var p = (uv - 0.5) * vec2f(aspect, 1.0);

    // params: shape, size, rotation, spin(rate), edge, glow, count, hue, pulse, fill
    let shape = floor(clamp(param(0u), 0.0, 0.999) * 6.0);
    let size = param(1u);
    let edge_p = param(4u);
    let glow_p = param(5u);
    let count = param(6u);
    let hue_p = param(7u);
    let pulse = param(8u);
    let fill_p = param(9u);

    // Audio: bass/kick/beat swell the radius, rms feeds the halo.
    let swell = 1.0 + pulse * (u.bass * 0.30 + u.kick * 0.30 + u.beat * 0.20);
    let r = (0.08 + size * 0.47) * swell;
    let w = 0.002 + edge_p * 0.048;
    let glow = glow_p * (0.5 + pulse * u.rms * 1.8);

    // Rotation: the fader is an absolute angle, the spin fader is a speed —
    // param(10) is its engine-integrated rate (`"rates": ["spin"]`, #2984),
    // so dragging spin never jumps the picture.
    let ang = param(2u) * TAU + param(10u) * 1.5;
    p = shapes_rot(ang) * p;

    var d = 0.0;
    if shape < 0.5 {
        d = length(p) - r;                                        // circle
    } else if shape < 1.5 {
        d = abs(length(p) - r) - (0.018 + r * 0.25);              // ring
    } else if shape < 2.5 {
        d = shapes_box(p, vec2f(r * 0.85));                       // box
    } else if shape < 3.5 {
        d = shapes_tri(p, r);                                     // triangle
    } else if shape < 4.5 {
        d = shapes_star(p, r, 3.0 + count * 5.0);                 // star
    } else {
        d = shapes_grid(p, 2.0 + count * 6.0, 0.30 * (0.4 + size)); // grid
    }

    // Fill and halo: smoothstep keeps low < high defined (w > 0 always).
    let fill = 1.0 - smoothstep(-w, w, d);
    let halo = exp(-max(d, 0.0) / (w * 2.5 + 0.008));

    // Colour: hue fader drifted by the spectrum centroid; the interior deepens
    // towards the edge for a bit of volume.
    let hue = fract(hue_p + u.centroid * 0.10);
    let deep = fosfora_hsv_to_rgb(hue, 0.85, 0.9);
    let bright = fosfora_hsv_to_rgb(fract(hue + 0.07), 0.55, 1.0);
    let grad = clamp(-d / (r + 0.001), 0.0, 1.0);
    let col = mix(bright, deep, grad);

    let body = fill * (0.15 + 0.85 * fill_p);
    let lum = body + halo * glow * (1.0 - body);
    let vign = 0.015 + 0.035 * (1.0 - clamp(length(p) * 0.8, 0.0, 1.0));
    let out = vign + col * lum;
    return vec4f(min(out, vec3f(1.6)), 1.0);
}