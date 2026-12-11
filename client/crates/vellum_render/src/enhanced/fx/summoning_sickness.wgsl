// A pair of tapered mist strokes with open space between them. Both fit inside
// the art quad and are shaded in one premultiplied pass.
const VFX_SUMMONING_SICKNESS: u32 = 42u;
const SICKNESS_TURN: f32 = 6.2831853;

fn shade_summoning_sickness(
    uv: vec2<f32>, time_s: f32, seed: f32, tint: vec4<f32>
) -> vec4<f32> {
    let p = 2.0 * (uv - vec2<f32>(0.5));
    let radius = length(p);
    // The eight-second rotation divides the wrapped frame clock's 1000 seconds.
    let angle = atan2(p.y, p.x + 0.00001) - SICKNESS_TURN * (time_s / 8.0 + seed);
    let sweep = cos(angle);
    let outer_arc = smoothstep(-0.15, 0.92, sweep);
    let inner_arc = smoothstep(0.10, 0.92, -sweep);
    let outer_radius = 0.69 + 0.045 * sin(3.0 * angle);
    let inner_radius = 0.53 + 0.045 * cos(4.0 * angle + 2.0 * radius);
    let outer = outer_arc * (1.0 - smoothstep(0.04, 0.17, abs(radius - outer_radius)));
    let inner = inner_arc * (1.0 - smoothstep(0.03, 0.14, abs(radius - inner_radius)));
    let coverage = min(outer * 0.95 + inner * 0.75, 1.0);
    let alpha = coverage * tint.a;
    let color = tint.rgb + vec3<f32>(0.0, 0.03, 0.06) * inner;
    return vec4<f32>(color * alpha, alpha);
}
