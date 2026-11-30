// Procedural Enhanced-tier avatar burst. Generic losses flash red and scatter fragments;
// a failed draw flashes white and blue, then scatters fragments (Arena IT6nwh6HtYk 15:08).
// The effect uses no texture samples and fades during the game-ending dwell.

const VFX_DEFEAT: u32 = 49u;

// One avatar bursts at a time, but its flash is wide and white: this keeps it short of clipping.
const BLOOM_GAIN_DEFEAT: f32 = 0.30;

// A ring that runs out from `r0` to `r1` over `life` seconds from `born`, brightest early. Its
// width swells with radius, which is the polar stretch of Arena's shock texture.
fn defeat_shock(d: f32, t: f32, born: f32, life: f32, r1: f32, w: f32) -> f32 {
    let k = clamp((t - born) / life, 0.0, 1.0);
    let live = step(born, t) * step(k, 0.999);
    let r = r1 * (1.0 - (1.0 - k) * (1.0 - k));
    let x = (d - r) / (w * (1.0 + 2.0 * k));
    return exp(-x * x) * smoothstep(0.0, 0.08, k) * (1.0 - k) * live;
}

fn shade_defeat(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let d = length(p);
    let edge = vfx_quad_edge(uv, 0.8);

    // The palette of each cause: flash, rings and sparks.
    var flash_col = vec3<f32>(1.0, 0.24, 0.12);
    var ring_col = vec3<f32>(0.9, 0.12, 0.07);
    var spark_col = vec3<f32>(0.8, 0.16, 0.08);
    if (style == 1u) {
        flash_col = vec3<f32>(0.8, 0.9, 1.0);
        ring_col = vec3<f32>(0.40, 0.60, 1.0);
        spark_col = vec3<f32>(0.80, 0.90, 1.0);
    }

    // 1. The hit flash: up at once, a hot core and a wide glow, gone in a quarter of a second.
    let flash_env = smoothstep(0.0, 0.02, t) * (1.0 - smoothstep(0.03, 0.25, t));
    let core = exp(-d * d / (2.0 * 0.05 * 0.05)) * flash_env;
    let glow = exp(-d * d / (2.0 * 0.17 * 0.17)) * flash_env;

    // 2. The empty-library burst has a cool expanding ring.
    let shocks = select(0.0, defeat_shock(d, t, 0.0, 0.7, 0.34, 0.045), style == 1u);
    let white_ring = shocks * (1.0 - smoothstep(0.12, 0.4, t));

    // 3. Sparks: 24 thrown out at their own speeds. They come in bursts, flickering on and off
    // (Arena's discontinuous sparks), and the empty-library sparks fall.
    var sparks = 0.0;
    var fragments = 0.0;
    let pull = select(0.0, -0.10, style == 1u);
    for (var i = 0u; i < 24u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 5.13 + seed * 31.0, fi * 1.97 + 0.4));
        let h2 = vfx_hash(vec2<f32>(fi * 2.41 + 6.1, seed * 11.0 + fi * 0.67));
        let life = 0.7 + 0.8 * h;
        let age = clamp(t / life, 0.0, 1.0);
        let a = (fi + h2 * 0.6) * 2.3999632 + seed * 6.2831853;
        let dir = vec2<f32>(cos(a), sin(a));
        let reach = (0.08 + 0.30 * h * h2 + 0.06 * h) * (1.0 - (1.0 - age) * (1.0 - age));
        let at = dir * reach + vec2<f32>(0.0, pull * age * age);
        let q = p - at;
        let flicker = step(0.35, fract(t * (9.0 + 8.0 * h) + h2 * 7.0));
        sparks += exp(-dot(q, q) / (2.0 * 0.006 * 0.006)) * (1.0 - age) * step(t, life) * flicker;
        // Irregular, rotating dark pieces remain after the flash.
        let angle = a + age * (2.0 + h * 4.0);
        let rotated = vec2<f32>(dot(q, vec2<f32>(cos(angle), sin(angle))),
            dot(q, vec2<f32>(-sin(angle), cos(angle))));
        let shape = abs(rotated.x) / (0.009 + 0.012 * h)
            + abs(rotated.y) / (0.012 + 0.016 * h2);
        fragments = max(fragments, (1.0 - smoothstep(0.8, 1.0, shape))
            * smoothstep(0.08, 0.2, t) * (1.0 - age) * step(t, life));
    }

    let add = flash_col * (glow * 0.8 + core * 1.4)
        + ring_col * shocks * 0.9
        + vec3<f32>(1.0) * white_ring * 1.5
        + spark_col * min(sparks, 1.5);
    let debris = fragments * edge * tint.a;
    let body_alpha = clamp(glow * 0.4 * edge * tint.a + debris * 0.8, 0.0, 0.8);
    return vec4<f32>(add * edge * tint.a * tint.rgb + flash_col * glow * 0.08 * edge * tint.a
        + vec3<f32>(0.09, 0.035, 0.02) * debris, body_alpha);
}
