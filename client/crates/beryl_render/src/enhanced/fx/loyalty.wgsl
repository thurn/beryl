// Procedural Enhanced-tier loyalty VFX (`Vfx::RisingSparks`, `Vfx::FallingSparks`).
//
// Arena's `VFX_Planeswalker_Loyalty_Increase` and `_Decrease` send five glow bits rising (or
// falling) from the loyalty badge, a tall vertical beam through it (about 5 units up, 7 down),
// and a symbol glow that pulses twice (1.0 s and 0.55 s). The quad is the padded card quad
// (`size = 1.8`, `aspect = 1.4`), and the badge is the printed loyalty shield at the card's
// bottom-right. Zero texture samples.

const VFX_LOYALTY_UP: u32 = 26u;
const VFX_LOYALTY_DOWN: u32 = 27u;

const BLOOM_GAIN_LOYALTY_UP: f32 = 0.40;
const BLOOM_GAIN_LOYALTY_DOWN: f32 = 0.38;

// The loyalty shield's center in aspect-scaled quad coordinates (`uv.y = 0` is the quad's top).
const LOYALTY_BADGE_POS: vec2<f32> = vec2<f32>(0.19, 0.31);

// Five glow bits drifting along `dir` (-1 up, +1 down) from the badge: each is a short soft
// streak that starts at a hashed x offset, travels `reach`, and fades toward its end.
fn loyalty_bits(q: vec2<f32>, t: f32, seed: f32, dir: f32, reach: f32) -> f32 {
    var acc = 0.0;
    for (var i = 0; i < 5; i++) {
        let fi = f32(i);
        let h1 = vfx_hash(vec2<f32>(fi * 1.61 + seed * 13.0, 2.3));
        let h2 = vfx_hash(vec2<f32>(fi * 2.47 + seed * 7.0, 8.9));
        let local_t = clamp((t - h2 * 0.25) / 0.7, 0.0, 1.0);
        let x = (h1 - 0.5) * 0.09;
        let y = dir * reach * pow(local_t, 0.8);
        let tail = dir * reach * pow(max(local_t - 0.12, 0.0), 0.8);
        let d = vfx_segment(q, vec2<f32>(x, tail), vec2<f32>(x, y));
        let life = smoothstep(0.0, 0.08, local_t) * (1.0 - smoothstep(0.55, 1.0, local_t));
        acc += exp(-(d * d) / (2.0 * 0.007 * 0.007)) * life;
    }
    return clamp(acc, 0.0, 1.6);
}

// A narrow vertical beam through the badge that stretches `reach` toward `dir` and fades.
fn loyalty_beam(q: vec2<f32>, t: f32, dir: f32, reach: f32, width: f32) -> f32 {
    let grow = smoothstep(0.0, 0.22, t);
    let env = grow * (1.0 - smoothstep(0.30, 0.75, t));
    let along = q.y * dir;
    let len = reach * grow;
    // Full strength at the badge, fading to nothing at the beam's far end, with a short tail
    // behind the badge so the beam looks like it passes through it.
    let ahead = clamp(along / max(len, 1e-4), 0.0, 1.0);
    let shape = (1.0 - ahead) * smoothstep(-0.05, 0.0, along);
    return exp(-(q.x * q.x) / (2.0 * width * width)) * shape * env;
}

// Two overlapping glow pulses on the badge, the second shorter than the first.
fn loyalty_symbol_glow(dist: f32, t: f32) -> f32 {
    let p1 = sin(clamp(t / 0.7, 0.0, 1.0) * 3.1415927);
    let p2 = sin(clamp((t - 0.3) / 0.4, 0.0, 1.0) * 3.1415927);
    let halo = exp(-(dist * dist) / (2.0 * 0.04 * 0.04));
    return halo * clamp(p1 * 0.45 + p2 * 0.4, 0.0, 0.8);
}

fn shade_loyalty(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    dir: f32,
    beam_reach: f32,
    hot: f32,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let q = p - LOYALTY_BADGE_POS;
    let dist = length(q);
    let edge = vfx_quad_edge(uv, 0.80);

    let beam = loyalty_beam(q, t, dir, beam_reach, 0.016);
    let bits = loyalty_bits(q, t, seed, dir, beam_reach * 0.9);
    let glow = loyalty_symbol_glow(dist, t);

    let body_alpha = clamp((glow * 0.45 + beam * 0.25) * edge, 0.0, 0.7) * tint.a;
    let body_rgb = tint.rgb * body_alpha;
    let hot_col = mix(tint.rgb, vec3<f32>(1.0), hot);
    let add_rgb = (hot_col * (beam * 0.8 + bits * 0.7 + glow * 0.45)
        + tint.rgb * beam * 0.5) * edge * tint.a;

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}

// Loyalty gained: pale gold-white sparks rise with a beam reaching up (5 units in Arena).
fn shade_loyalty_up(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    return shade_loyalty(uv, t, seed, aspect, tint, -1.0, 0.45, 0.30);
}

// Loyalty lost: the sparks fall with a longer beam reaching down (7 units in Arena).
fn shade_loyalty_down(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    return shade_loyalty(uv, t, seed, aspect, tint, 1.0, 0.63, 0.25);
}
