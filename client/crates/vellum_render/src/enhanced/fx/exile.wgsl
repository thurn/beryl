// A blue-black rotating wave and pale ghost lines gather at the disappearing subject, followed
// by a brief ring and flash. The quad is square and 2.2 subject widths across.
const VFX_EXILE: u32 = 41u;
const BLOOM_GAIN_EXILE: f32 = 0.24;

fn exile_gaussian(x: f32) -> f32 {
    return exp(-x * x);
}

fn shade_exile(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let polar = vfx_polar(p);
    let a = polar.x;
    let r = polar.y;
    let edge = vfx_quad_edge(uv, 0.78);
    let live = smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.75, 1.0, t));
    let spiral = sin(a * 3.0 + r * 28.0 - t * 13.0 + seed * 6.28);
    let wave = pow(max(spiral, 0.0), 5.0) * exile_gaussian((r - 0.19) / 0.13) * live;
    let cloud = exile_gaussian(r / 0.24) * live;
    var wisps = 0.0;
    for (var i = 0u; i < 7u; i++) {
        let fi = f32(i);
        let phase = a - fi * 0.8976 - t * 3.5 - seed * 6.28;
        let arc = exile_gaussian(atan2(sin(phase), cos(phase)) / 0.46);
        let radius = 0.13 + 0.08 * sin(phase * 1.8 + fi) + t * 0.08;
        wisps += arc * exile_gaussian((r - radius) / 0.009);
    }
    let ring_age = clamp((t - 0.70) / 0.24, 0.0, 1.0);
    let ring = exile_gaussian((r - (0.06 + 0.18 * ring_age)) / 0.008)
        * smoothstep(0.70, 0.74, t) * (1.0 - ring_age);
    let flash = exile_gaussian(r / 0.07) * smoothstep(0.78, 0.83, t)
        * (1.0 - smoothstep(0.86, 1.0, t));
    let alpha = cloud * 0.42 * edge * tint.a;
    let dark = vec3<f32>(0.015, 0.025, 0.07) * alpha;
    let light = (vec3<f32>(0.18, 0.34, 0.58) * wave * 0.45
        + vec3<f32>(0.56, 0.72, 0.95) * min(wisps, 1.0) * live * 0.55
        + vec3<f32>(0.65, 0.78, 1.0) * (ring * 0.65 + flash * 0.7)) * edge * tint.a;
    return vec4<f32>(dark + light, alpha);
}
