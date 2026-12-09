// A transforming card's cracked cover, warm border and violet ring.
const VFX_TRANSFORM_FLARE: u32 = 45u;
const BLOOM_GAIN_TRANSFORM_FLARE: f32 = 0.25;

// Near a cell boundary the two closest scattered points are nearly equidistant.
fn transform_cracks(p: vec2<f32>) -> f32 {
    let cell = floor(p);
    var nearest = 8.0;
    var second = 8.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let tile = cell + vec2<f32>(f32(x), f32(y));
            let jitter = vec2<f32>(vfx_hash(tile), vfx_hash(tile + vec2<f32>(17.0, 29.0)));
            let delta = tile + mix(vec2<f32>(0.10), vec2<f32>(0.90), jitter) - p;
            let distance = dot(delta, delta);
            second = min(second, max(nearest, distance));
            nearest = min(nearest, distance);
        }
    }
    return 1.0 - smoothstep(0.018, 0.21, second - nearest);
}

// Each angular sector sends one short ember outward as the cover opens.
fn transform_sparks(angle: f32, radius: f32, t: f32, seed: f32) -> f32 {
    let sector = angle * 2.23;
    let lane = vfx_hash(vec2<f32>(floor(sector), seed * 13.0));
    let age = t - mix(0.46, 0.57, lane);
    let fade = smoothstep(0.0, 0.03, age) * (1.0 - smoothstep(0.07, 0.24, age));
    let distance = vec2<f32>(
        (fract(sector) - mix(0.17, 0.83, lane)) * 0.15,
        radius - mix(0.28, 0.36, lane) - age * 0.48,
    );
    let streak = distance / vec2<f32>(0.005, 0.019);
    return exp(-dot(streak, streak)) * fade;
}

fn shade_transform_flare(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    // A square quad 2.4 card widths wide leaves space for the halo and sparks.
    let face = p / vec2<f32>(0.208, 0.291);
    let box_edge = max(abs(face.x), abs(face.y));
    let border = abs(box_edge - 1.0);
    let envelope = smoothstep(0.05, 0.25, t) * (1.0 - smoothstep(0.65, 0.95, t));
    let flicker = 0.75 + 0.25 * vfx_noise(p * 24.0 + vec2<f32>(seed * 9.0, t * 4.0));
    let rim = exp(-border * border / 0.012) * envelope * flicker;
    let halo = exp(-border * border / 0.12) * envelope;

    let radius = length(p);
    let ring_d = abs(radius - mix(0.20, 0.39, t));
    let ring = exp(-ring_d * ring_d / 0.0007) * smoothstep(0.12, 0.3, t) * (1.0 - smoothstep(0.4, 0.8, t));
    var sparks = 0.0;
    if (box_edge > 0.96 && t > 0.46 && t < 0.81) {
        sparks = transform_sparks(atan2(p.y, p.x), radius, t, seed) * smoothstep(0.96, 1.07, box_edge);
    }

    var cover = vec4<f32>(0.0);
    if (box_edge < 1.0 && t > 0.04 && t < 0.83) {
        let opacity = (1.0 - smoothstep(0.95, 1.0, box_edge))
            * smoothstep(0.04, 0.19, t) * (1.0 - smoothstep(0.56, 0.83, t));
        let heat = smoothstep(0.24, 0.50, t) * (1.0 - smoothstep(0.52, 0.71, t));
        let cells = p * 8.5 + vec2<f32>(seed * 19.0, seed * 7.0);
        let crack = transform_cracks(cells + vec2<f32>(flicker * 0.25, 0.0));
        let slab = mix(vec3<f32>(0.055, 0.007, 0.003), vec3<f32>(0.58, 0.155, 0.013), heat);
        let seams = vec3<f32>(0.93, 0.18 + heat * 0.24, 0.015) * crack * (0.45 + heat * 0.55);
        cover = vec4<f32>((slab + seams) * opacity, opacity);
    }

    let color = vec3<f32>(1.0, 0.25, 0.025) * (rim * 0.75 + halo * 0.22)
        + vec3<f32>(0.24, 0.21, 0.92) * ring * 0.55
        + vec3<f32>(1.0, 0.43, 0.06) * sparks * 1.1;
    return (cover + vec4<f32>(color, 0.0)) * vfx_quad_edge(uv, 0.8) * tint.a;
}
