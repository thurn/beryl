// Procedural Enhanced-tier warp exile tear (`Vfx::Warp`, one shot over `progress` in `[0, 1]`):
// dark shadow gathers, horizontal jagged magenta-purple lightning tears across the permanent
// while a dark cosmic vortex pulls it inward, then the rift pinches into a bright white-violet
// horizontal slit and snaps shut (`EyXrltZ1IBE` 5:48.83 to 5:49.83).
const VFX_WARP: u32 = 56u;
const BLOOM_GAIN_WARP: f32 = 0.28;

fn warp_gaussian(x: f32) -> f32 {
    return exp(-x * x);
}

fn shade_warp(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(max(aspect, 0.1), 1.0);
    let polar = vfx_polar(p);
    let a = polar.x;
    let r = polar.y;
    let edge = vfx_quad_edge(uv, 0.65)
        * smoothstep(0.03, 0.14, uv.x)
        * smoothstep(0.97, 0.86, uv.x)
        * smoothstep(0.03, 0.14, uv.y)
        * smoothstep(0.97, 0.86, uv.y);

    // Tear opens (0..0.25), holds wide with vortex (0.25..0.68), pinches into a slit (0.68..0.90).
    let open = smoothstep(0.05, 0.28, t);
    let pinch = 1.0 - smoothstep(0.65, 0.90, t);
    let rift_half_h = mix(0.012, 0.13, open * pinch);
    let rift_half_w = 0.18 + 0.55 * smoothstep(0.06, 0.45, t);

    // Stepped horizontal lightning cracks along the rift.
    let step_x = floor((p.x + seed * 0.37) * 26.0) / 26.0;
    let jag = 0.025 * sin(step_x * 41.0 + t * 14.0 + seed * 6.28)
        + 0.014 * cos(step_x * 89.0 - t * 22.0);
    let dy = abs(p.y - jag * open * pinch);
    let dx = max(abs(p.x) - rift_half_w, 0.0);
    let horiz_env = warp_gaussian(dx / 0.14);

    // Dark cosmic void in the center of the tear while the permanent vanishes.
    let void_live = smoothstep(0.18, 0.35, t) * (1.0 - smoothstep(0.72, 0.92, t));
    let void_core = warp_gaussian(r / 0.17) * void_live;
    let swirl = pow(max(sin(a * 3.0 + r * 24.0 - t * 14.0 + seed * 6.28), 0.0), 4.0)
        * warp_gaussian((r - 0.14) / 0.10) * void_live;

    // Jagged magenta-purple rim around the horizontal tear (warms toward gold at onset).
    let rim_band = warp_gaussian(abs(dy - rift_half_h * 0.72) / 0.024) * horiz_env * open * (1.0 - smoothstep(0.84, 1.0, t));
    let crack_line = warp_gaussian(dy / 0.010) * horiz_env * smoothstep(0.08, 0.22, t) * (1.0 - smoothstep(0.88, 1.0, t));

    // Final horizontal slit collapse and white-violet flash.
    let slit_flash = warp_gaussian(p.y / 0.016) * warp_gaussian(p.x / 0.52)
        * smoothstep(0.76, 0.88, t) * (1.0 - smoothstep(0.90, 1.0, t));
    let core_flash = warp_gaussian(r / 0.11) * smoothstep(0.82, 0.90, t) * (1.0 - smoothstep(0.92, 1.0, t));

    let warm_onset = 1.0 - smoothstep(0.12, 0.32, t);
    let magenta = vec3<f32>(0.84, 0.22, 0.98);
    let warm = vec3<f32>(1.0, 0.62, 0.22);
    let rim_color = mix(magenta, warm, warm_onset * 0.65);
    let flash_color = vec3<f32>(0.92, 0.80, 1.0);

    let shadow_alpha = (void_core * 0.62 + warp_gaussian(dy / 0.09) * horiz_env * 0.28 * open * pinch) * edge * tint.a;
    let dark = vec3<f32>(0.04, 0.01, 0.09) * shadow_alpha;
    let light = (rim_color * rim_band * 0.95
        + vec3<f32>(0.96, 0.54, 1.0) * crack_line * 0.75
        + vec3<f32>(0.42, 0.16, 0.78) * swirl * 0.65
        + flash_color * (slit_flash * 0.9 + core_flash * 0.8)) * edge * tint.a;
    let alpha = clamp(shadow_alpha + (rim_band * 0.35 + slit_flash * 0.4) * edge * tint.a, 0.0, 1.0);
    return vec4<f32>(dark + light, alpha);
}
