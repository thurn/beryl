// Procedural Enhanced-tier amass burst (`Vfx::Amass`, `vfx_LTR_amassorc_counter` /
// `vfx_WAR_amass_counter`): a bright magenta-violet flash and vertical flare on the Army card,
// sharp cyan-violet radial rays, an expanding dark-indigo smoky shroud, and outward magenta
// sparks across a padded card quad (`size = 1.8`, `aspect = 1.4`). Zero texture samples.

const VFX_AMASS: u32 = 53u;
const BLOOM_GAIN_AMASS: f32 = 0.44;

fn shade_amass(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let dist = length(p);
    let angle = atan2(p.y, p.x);
    let edge = vfx_quad_edge(uv, 0.68);

    // 1. Hot magenta-white core flash and vertical flare (peaks early, fades by t = 0.50).
    let flash_env = 1.0 - smoothstep(0.05, 0.48, t);
    let core = exp(-(dist * dist) / (2.0 * 0.095 * 0.095)) * flash_env;
    let v_len = mix(0.08, 0.26, smoothstep(0.0, 0.20, t));
    let v_flare = exp(-(p.x * p.x) / (2.0 * 0.024 * 0.024))
        * exp(-(p.y * p.y) / (2.0 * v_len * v_len))
        * (1.0 - smoothstep(0.06, 0.45, t));

    // 2. Sharp cyan-violet radial rays during the initial burst (t = 0.0 .. 0.42).
    let ray_env = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.14, 0.44, t));
    let ray_wave = pow(max(cos(angle * 9.0 + seed * 6.283), 0.0), 6.0);
    let ray_falloff = exp(-dist * 5.8) * smoothstep(0.02, 0.09, dist);
    let rays = ray_wave * ray_falloff * ray_env;

    // 3. Expanding shockwave ring.
    let ring_t = clamp((t - 0.04) / 0.58, 0.0, 1.0);
    let ring_r = mix(0.04, 0.40, pow(ring_t, 0.65));
    let ring_d = dist - ring_r;
    let ring_env = smoothstep(0.0, 0.12, ring_t) * (1.0 - smoothstep(0.35, 1.0, ring_t));
    let ring = exp(-(ring_d * ring_d) / (2.0 * 0.022 * 0.022)) * ring_env;

    // 4. Dark indigo-violet smoky shroud expanding across the card (t = 0.06 .. 0.96).
    let n = vfx_fbm(p * 6.2 + vec2<f32>(seed * 5.3, -t * 1.3));
    let smoke_r = mix(0.06, 0.36, pow(t, 0.72));
    let smoke_band = exp(-pow(dist - smoke_r * 0.65, 2.0) / (2.0 * 0.14 * 0.14));
    let smoke_env = smoothstep(0.04, 0.22, t) * (1.0 - smoothstep(0.45, 1.0, t));
    let smoke = clamp(smoke_band * smoothstep(0.26, 0.74, n) * smoke_env, 0.0, 1.0);

    // 5. Outward magenta-pink sparks (10 radial streaks).
    var sparks = 0.0;
    for (var i = 0; i < 10; i++) {
        let fi = f32(i);
        let h1 = vfx_hash(vec2<f32>(fi * 1.73 + seed * 13.0, 2.9));
        let h2 = vfx_hash(vec2<f32>(fi * 2.41 + seed * 19.0, 6.1));
        let a = (fi / 10.0) * 6.2831853 + (h1 - 0.5) * 0.45;
        let dir = vec2<f32>(cos(a), sin(a));
        let speed = mix(0.55, 1.05, h2) * 0.38;
        let head_r = speed * pow(t, 0.65);
        let tail_r = max(head_r - mix(0.04, 0.09, h1) * (1.0 - t * 0.45), 0.0);
        let d = vfx_segment(p, dir * tail_r, dir * head_r);
        let life = 1.0 - smoothstep(0.32, 0.95, t + (h2 - 0.5) * 0.15);
        sparks += exp(-(d * d) / (2.0 * 0.006 * 0.006)) * life;
    }
    sparks = clamp(sparks, 0.0, 1.6);

    let dark_violet = vec3<f32>(0.16, 0.06, 0.32);
    let cyan_ray = vec3<f32>(0.36, 0.68, 1.0);
    let hot_col = mix(tint.rgb, vec3<f32>(1.0, 0.85, 0.98), 0.72);

    let body_alpha = clamp((smoke * 0.68 + ring * 0.35 + core * 0.30) * edge, 0.0, 0.88) * tint.a;
    let body_rgb = mix(dark_violet, tint.rgb, clamp(ring * 0.5 + core * 0.5, 0.0, 1.0)) * body_alpha;
    let add_rgb = (
        hot_col * (core * 0.95 + v_flare * 1.15)
        + tint.rgb * (ring * 0.80 + smoke * 0.42 + sparks * 0.90)
        + cyan_ray * (rays * 0.85)
    ) * edge * tint.a;

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}
