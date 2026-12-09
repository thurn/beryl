// Procedural Enhanced-tier dust puff on a shuffled library (`Vfx::Shuffle`, one shot over
// `progress` in `[0, 1]`): a dark swirling smoke cloud with faint pale dust motes that expands
// over the library pile and fades out on an oval inside the quad.
const VFX_SHUFFLE: u32 = 55u;

const BLOOM_GAIN_SHUFFLE: f32 = 0.08;

fn shade_shuffle(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let pol = vfx_polar(p);
    let angle = pol.x;
    let dist = pol.y;
    let edge = vfx_oval_edge(uv, 0.48);

    let env = smoothstep(0.0, 0.14, t) * (1.0 - smoothstep(0.32, 1.0, t));
    let radius = mix(0.11, 0.34, pow(t, 0.52));

    // Swirling dark smoke cloud over the library pile.
    let swirl_a = angle + dist * 2.8 - t * 2.2 + seed * 6.2831853;
    let swirl_uv = vec2<f32>(cos(swirl_a), sin(swirl_a)) * (1.8 + dist * 3.0)
        + p * 4.2
        + vec2<f32>(seed * 7.3, -t * 0.8);
    let cloud_n = vfx_fbm(swirl_uv);
    let band = exp(-pow(dist - radius * 0.72, 2.0) / (2.0 * 0.13 * 0.13));
    let core = exp(-(dist * dist) / (2.0 * 0.16 * 0.16)) * (1.0 - smoothstep(0.20, 0.75, t));
    let smoke = (band * smoothstep(0.26, 0.76, cloud_n) * 0.92 + core * 0.48) * env;

    // Subtle pale dust motes near the outer rim of the puff.
    let mote_n = vfx_noise(p * 18.0 + vec2<f32>(seed * 11.0, -t * 2.4));
    let motes = pow(max(0.0, mote_n), 10.0)
        * exp(-pow(dist - radius, 2.0) / 0.014)
        * env;

    let alpha = clamp(smoke * 0.82 * edge, 0.0, 0.85) * tint.a;
    let smoke_rgb = tint.rgb * smoke * 0.82 * edge * tint.a;
    let mote_rgb = vec3<f32>(0.85, 0.82, 0.76) * motes * 0.55 * edge * tint.a;
    return vec4<f32>(smoke_rgb + mote_rgb, alpha);
}
