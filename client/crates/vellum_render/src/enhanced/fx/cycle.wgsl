// A pale flash and curling light over the library as a cycling ability resolves.
const VFX_CYCLE: u32 = 57u;

fn shade_cycle(uv: vec2<f32>, progress: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, aspect);
    let r = length(p);
    let angle = atan2(p.y, p.x);
    let spiral = exp(-pow((r - 0.15 - 0.08 * sin(angle * 2.0 + progress * 8.0 + seed)) / 0.035, 2.0));
    let flash = exp(-r * r / 0.025) * (1.0 - smoothstep(0.0, 0.4, progress));
    let light = (spiral * 0.55 + flash) * (1.0 - progress) * vfx_oval_edge(uv, 0.63) * tint.a;
    return vec4<f32>(tint.rgb * light, min(0.6, light * 0.65));
}
