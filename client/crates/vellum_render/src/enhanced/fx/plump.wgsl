// A power or toughness change lights the stat box and sends a pale ring around it.
// The shape and timing follow the recorded changes in Arena. Zero texture samples.

const VFX_PT_PLUMP: u32 = 21u;
const BLOOM_GAIN_PT_PLUMP: f32 = 0.25;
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
    let env = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.55, 1.0, t));

    // A rounded rectangular outline frames the numbers instead of covering them.
    let box_q = abs(q) - vec2<f32>(0.095, 0.035);
    let box_d = length(max(box_q, vec2<f32>(0.0))) + min(max(box_q.x, box_q.y), 0.0) - 0.01;
    let outline = (1.0 - smoothstep(0.0, 0.008, abs(box_d))) * env;

    // A thin, uneven ring expands around the badge and fades into wisps.
    let radius = mix(0.09, 0.29, sqrt(clamp(t, 0.0, 1.0)));
    let angle = atan2(q.y, q.x);
    let ripple = 0.008 * sin(angle * 3.0 + t * 8.0 + seed);
    let ring = counter_ring(length(q), radius + ripple, 0.008) * env;
    let wisps = counter_ring(length(q), radius * 0.8 + ripple, 0.005) * env * 0.35;
    let light = (outline * 0.7 + ring * 0.65 + wisps) * edge * tint.a;
    return vec4<f32>(tint.rgb * light, 0.0);
}
