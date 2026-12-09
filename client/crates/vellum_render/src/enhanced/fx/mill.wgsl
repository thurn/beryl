// A library glows between the first and last mill flights, then releases a ring and sparks.
const VFX_MILL: u32 = 51u;
const VFX_MILL_END: u32 = 52u;

fn shade_mill(uv: vec2<f32>, progress: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, aspect);
    let r = length(p * vec2<f32>(1.2, 0.8));
    let angle = atan2(p.y, p.x);
    let turns = 12.0 * progress + seed;
    let rim = exp(-pow((r - 0.22 - 0.018 * sin(5.0 * angle + turns)) / 0.029, 2.0));
    let sparks = pow(max(0.0, cos(9.0 * angle - turns)), 8.0)
        * exp(-pow((r - 0.32) / 0.045, 2.0));
    let core = exp(-r * r / 0.031) * (0.38 + 0.1 * sin(2.0 * turns));
    let light = (0.65 * rim + 0.42 * sparks + core) * vfx_quad_edge(uv, 0.78) * tint.a;
    return vec4<f32>(tint.rgb * light, min(0.55, light * 0.65));
}

fn shade_mill_end(uv: vec2<f32>, progress: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, aspect);
    let r = length(p);
    let angle = atan2(p.y, p.x);
    let reach = 0.19 + 0.22 * progress;
    let ring = exp(-pow((r - reach) / 0.034, 2.0));
    let sparks = pow(max(0.0, cos(11.0 * angle + seed)), 10.0)
        * exp(-pow((r - reach - 0.055) / 0.065, 2.0));
    let flash = exp(-r * r / 0.027) * (1.0 - smoothstep(0.0, 0.31, progress));
    let light = (0.67 * ring + 0.71 * sparks + flash)
        * (1.0 - progress) * vfx_oval_edge(uv, 0.63) * tint.a;
    return vec4<f32>(tint.rgb * light, min(0.61, light * 0.7));
}
