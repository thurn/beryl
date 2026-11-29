// Pale smoke rises outside the card frame while it can be cast from the graveyard.
// The card-shaped edge keeps the text and playable outline clear. Value noise
// stretches and bends the plumes in card space, so the smoke follows the fan.

const VFX_GRAVEYARD_WISPS: u32 = 43u;
const BLOOM_GAIN_GRAVEYARD_WISPS: f32 = 0.08;
// Matches kit_frame's GRAVEYARD_WISPS_PAD.
const GRAVEYARD_WISPS_PAD: f32 = 0.18;

fn shade_graveyard_wisps(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let frame = highlight_frame(uv, aspect, GRAVEYARD_WISPS_PAD);
    let p = frame.xy;
    let d = highlight_sd_box(p, frame.zw, 0.045);
    if (d <= -0.015 || d >= 0.16) {
        return vec4<f32>(0.0);
    }

    // UV y increases down the card. Advancing its sample coordinate moves the
    // pattern up. A slower field bends the plume without moving the edge mask.
    let flow = vec2<f32>(p.x * 13.0 + seed * 31.0, p.y * 6.0 + t * 1.65);
    let bend = vfx_noise(flow * 0.57 + vec2<f32>(7.0, 3.0)) - 0.5;
    let plume = vfx_noise(flow + vec2<f32>(bend * 2.0, 0.0));
    let outside = smoothstep(-0.015, 0.012, d);
    let reach = 0.065 + 0.095 * plume;
    let smoke = outside * (1.0 - smoothstep(0.015, reach, d))
        * smoothstep(0.28, 0.83, plume);
    let edge = outside * (1.0 - smoothstep(0.009, 0.045, d));
    let density = smoke * 0.46 + edge * 0.18;
    let alpha = density * vfx_quad_edge(uv, 0.80) * tint.a;
    let color = mix(vec3<f32>(0.41, 0.23, 0.75), vec3<f32>(0.84, 0.82, 0.98), plume);
    return vec4<f32>(color * tint.rgb * alpha, alpha);
}
