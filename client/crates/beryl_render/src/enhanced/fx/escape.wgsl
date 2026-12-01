// A chain breaks away beside a spell as it escapes its graveyard.
const VFX_ESCAPE: u32 = 54u;

fn shade_escape(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let age = clamp(t, 0.0, 1.0);
    var links = 0.0;
    for (var i = 0u; i < 7u; i += 1u) {
        let n = f32(i);
        let y = (n - 3.0) * 0.075;
        let x = -0.30 - 0.07 * (1.0 - y * y * 4.0) - age * (0.08 + n * 0.01);
        let q = p - vec2<f32>(x, y + age * (n - 3.0) * 0.04);
        let tilt = select(-0.55, 0.55, i % 2u == 0u);
        let r = length(vec2<f32>(q.x + tilt * q.y, q.y * 0.7));
        links = max(links, 1.0 - smoothstep(0.006, 0.014, abs(r - 0.038)));
    }
    let edge = vfx_quad_edge(uv, 0.85);
    let fade = (1.0 - smoothstep(0.12, 0.5, age)) * edge * tint.a;
    let spark = exp(-dot(p, p) * 40.0) * (1.0 - smoothstep(0.0, 0.25, age));
    let alpha = clamp(links * fade * 0.8, 0.0, 0.8);
    return vec4<f32>(tint.rgb * alpha * 0.18 + tint.rgb * spark * fade * 0.15, alpha);
}
