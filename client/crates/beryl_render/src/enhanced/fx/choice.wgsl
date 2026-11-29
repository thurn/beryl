// A resolving effect's flash and curling wisps, drawn without texture samples.
const VFX_CHOICE_FLASH: u32 = 47u;
const BLOOM_GAIN_CHOICE_FLASH: f32 = 0.24;

fn shade_choice_flash(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let r = length(p);
    let edge = vfx_oval_edge(uv, 0.70);
    let flash = exp(-r * r * 14.0) * smoothstep(0.10, 0.20, t) * (1.0 - smoothstep(0.22, 0.48, t));
    let angle = atan2(p.y, p.x + 0.00001);
    let spiral = abs(sin(angle * 2.0 + r * 22.0 - t * 5.0 + seed));
    let wisp = pow(spiral, 14.0) * exp(-abs(r - 0.28) * 9.0)
        * smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.42, 0.95, t));
    let alpha = clamp((flash * 0.35 + wisp * 0.18) * edge * tint.a, 0.0, 0.7);
    let light = (tint.rgb * wisp * 0.35 + mix(tint.rgb, vec3<f32>(1.0), 0.7) * flash * 0.65) * edge * tint.a;
    return vec4<f32>(tint.rgb * alpha + light, alpha);
}
