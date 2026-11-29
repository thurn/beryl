// A masked, slowly rising dark plume around a card that can be cast from exile.
// The padded card edge leaves its face and eligibility outline readable.
const VFX_EXILE_CAST_WISPS: u32 = 46u;
// Matches kit_frame's EXILE_CAST_WISPS_PAD.
const EXILE_CAST_WISPS_PAD: f32 = 0.30;

fn shade_exile_cast_wisps(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let frame = highlight_frame(uv, aspect, EXILE_CAST_WISPS_PAD);
    let p = frame.xy;
    let d = highlight_sd_box(p, frame.zw, 0.045);
    if (d <= -0.015 || d >= 0.25) { return vec4<f32>(0.0); }
    let flow = vec2<f32>(p.x * 12.0 + seed * 31.0, p.y * 6.0 + t * 1.2);
    let bend = vfx_noise(flow * 0.55 + vec2<f32>(7.0, 3.0)) - 0.5;
    let plume = vfx_noise(flow + vec2<f32>(bend * 2.0, 0.0));
    let outside = smoothstep(-0.015, 0.012, d);
    let reach = 0.16 + 0.09 * plume;
    let density = outside * (1.0 - smoothstep(0.01, reach, d)) * smoothstep(0.25, 0.8, plume);
    let alpha = density * 0.85 * vfx_quad_edge(uv, 0.8) * tint.a;
    let color = mix(vec3<f32>(0.025, 0.025, 0.045), vec3<f32>(0.18, 0.14, 0.23), plume);
    return vec4<f32>(color * tint.rgb * alpha, alpha);
}
