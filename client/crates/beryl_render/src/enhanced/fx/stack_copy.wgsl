// A spell copy's blue haze and small bright motes stay close to its edges.
// The loop uses card space so it follows the spell as the stack moves.
const VFX_STACK_COPY: u32 = 48u;
const BLOOM_GAIN_STACK_COPY: f32 = 0.10;
const STACK_COPY_PAD: f32 = 0.14;

fn shade_stack_copy(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let frame = highlight_frame(uv, aspect, STACK_COPY_PAD);
    let p = frame.xy;
    let d = highlight_sd_box(p, frame.zw, 0.045);
    if (d < -0.012 || d > 0.13) { return vec4<f32>(0.0); }
    let flow = vec2<f32>(p.x * 11.0 + seed * 19.0, p.y * 7.0 + t * 0.8);
    let noise = vfx_noise(flow);
    let outside = smoothstep(-0.012, 0.012, d);
    let haze = outside * (1.0 - smoothstep(0.005, 0.11, d)) * (0.35 + 0.65 * noise);
    let cell = floor(flow * 2.5);
    let h = vfx_hash(cell);
    let spot = fract(flow * 2.5) - vec2<f32>(0.5);
    let motes = exp(-dot(spot, spot) * 90.0) * step(0.83, h)
        * outside * (1.0 - smoothstep(0.025, 0.13, d));
    let edge = vfx_quad_edge(uv, 0.8) * tint.a;
    let alpha = haze * 0.35 * edge;
    let rgb = (vec3<f32>(0.08, 0.38, 0.65) * haze * 0.45
        + vec3<f32>(0.55, 0.87, 1.0) * motes * 0.7) * edge * tint.rgb;
    return vec4<f32>(rgb, alpha);
}
