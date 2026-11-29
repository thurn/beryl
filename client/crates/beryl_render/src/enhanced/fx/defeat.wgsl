// Procedural Enhanced-tier defeat burst (`Vfx::Defeat`), the burst a player's avatar makes as they
// lose the game. Arena plays one of three prefabs by the cause (`Bucket_Avatar.DeathVFX_*`:
// `vfx_phase_ladder_defeat`, `_defeat_poison` and `_defeat_mill`, with
// `Bucket_GameState.GameLossVFX_*` `_defeat_mill_deck` for an empty library). The effect data
// turns the cause into `style`:
//
// - 0, life or any other cause: a yellow-white flash, a polar shock ring that runs out and a
//   second behind it, and sparks thrown outward that arc and fade.
// - 1, poison counters: the same burst in a sickly green, with slow rising spores.
// - 2, an empty library: the same burst in a cold blue, with motes that fall.
//
// The quad is square, 2.4 card widths across, and `t` runs over 1.5 s: the flash is gone in
// about 0.25 s, the rings by 0.8 s and the sparks by the end. Zero texture samples.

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
    var flash_col = vec3<f32>(1.0, 0.93, 0.55);
    var ring_col = vec3<f32>(1.0, 0.80, 0.30);
    var spark_col = vec3<f32>(1.0, 0.95, 0.70);
    if (style == 1u) {
        flash_col = vec3<f32>(0.78, 1.0, 0.45);
        ring_col = vec3<f32>(0.45, 0.85, 0.20);
        spark_col = vec3<f32>(0.80, 1.0, 0.55);
    } else if (style == 2u) {
        flash_col = vec3<f32>(0.75, 0.88, 1.0);
        ring_col = vec3<f32>(0.40, 0.60, 1.0);
        spark_col = vec3<f32>(0.80, 0.90, 1.0);
    }

    // 1. The hit flash: up at once, a hot core and a wide glow, gone in a quarter of a second.
    let flash_env = smoothstep(0.0, 0.02, t) * (1.0 - smoothstep(0.03, 0.25, t));
    let core = exp(-d * d / (2.0 * 0.05 * 0.05)) * flash_env;
    let glow = exp(-d * d / (2.0 * 0.17 * 0.17)) * flash_env;

    // 2. Two polar shock rings, the second later and smaller.
    let shocks = defeat_shock(d, t, 0.0, 0.7, 0.42, 0.022)
        + 0.6 * defeat_shock(d, t, 0.12, 0.7, 0.34, 0.016);

    // 3. Sparks: 24 thrown out at their own speeds. They come in bursts, flickering on and off
    // (Arena's discontinuous sparks), and each pulls toward the poison's rise or the mill's fall.
    var sparks = 0.0;
    let pull = select(select(0.0, -0.10, style == 2u), 0.12, style == 1u);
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
        sparks += exp(-dot(q, q) / (2.0 * 0.005 * 0.005)) * (1.0 - age) * step(t, life) * flicker;
    }

    let add = flash_col * (glow * 0.8 + core * 1.4)
        + ring_col * shocks * 0.9
        + spark_col * min(sparks, 1.5);
    let body_alpha = clamp(glow * 0.4 * edge, 0.0, 0.5) * tint.a;
    return vec4<f32>(add * edge * tint.a * tint.rgb + flash_col * body_alpha * 0.2, body_alpha);
}
