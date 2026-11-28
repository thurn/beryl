// Procedural Enhanced-tier power and toughness plump (`Vfx::PtPlump`), after Arena's
// `vfx_PowerToughness_plumping_final`: when a creature's power or toughness changes, a glow
// flashes behind the numbers in the card's bottom-right box and a soft swell ring leaves it.
// The numbers' own scale pop is the card's reaction swell, which the effect's Baseline layer
// shares. Zero texture samples.

const VFX_PT_PLUMP: u32 = 21u;

const BLOOM_GAIN_PT_PLUMP: f32 = 0.38;

// Center of the power/toughness box in aspect-scaled quad coordinates (`aspect = 1.4`,
// `size = 1.8`, with `uv.y = 0` at the top of the quad).
const PT_BOX_POS: vec2<f32> = vec2<f32>(0.17, 0.30);

fn shade_pt_plump(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let q = p - PT_BOX_POS;
    let edge = vfx_quad_edge(uv, 0.80);

    // 1. Glow behind the numbers: a wide soft box that swells quickly, then relaxes.
    let swell = 1.0 + 0.35 * sin(clamp(t / 0.35, 0.0, 1.0) * 3.14159265);
    let box_d = length(q / vec2<f32>(0.075 * swell, 0.045 * swell));
    let glow_env = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.25, 0.9, t));
    let glow = exp(-box_d * box_d * 0.8) * glow_env;

    // 2. White-hot core at the first instant, so the change reads before the glow spreads.
    let core_env = 1.0 - smoothstep(0.02, 0.32, t);
    let core = exp(-dot(q, q) / (2.0 * 0.03 * 0.03)) * core_env;

    // 3. One soft swell ring that expands from the box.
    let ring_t = clamp((t - 0.04) / 0.7, 0.0, 1.0);
    let ring_r = mix(0.03, 0.2, pow(ring_t, 0.6));
    let ring_env = smoothstep(0.0, 0.1, ring_t) * (1.0 - smoothstep(0.3, 1.0, ring_t));
    let ring = counter_ring(length(q), ring_r, 0.014) * ring_env;

    let body_alpha = clamp((glow * 0.6 + ring * 0.35) * edge, 0.0, 0.8) * tint.a;
    let body_rgb = tint.rgb * body_alpha;
    let hot_col = mix(tint.rgb, vec3<f32>(1.0), 0.7);
    let add_rgb = (hot_col * core * 0.9 + tint.rgb * (glow * 0.5 + ring * 0.6)) * edge * tint.a;
    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}
