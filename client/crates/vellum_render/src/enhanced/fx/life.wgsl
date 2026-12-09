// Procedural Enhanced-tier life gain VFX (`Vfx::LifeUp`).
//
// A pulse lights the life total, then an expanding ring, mist and sparks rise and fade.
// The amount gained selects one of three sizes. The quad is centered on the life total
// and uses no texture samples.

const VFX_LIFE_UP: u32 = 31u;

const BLOOM_GAIN_LIFE_UP: f32 = 0.36;

// A ring that rises from the avatar's middle while it widens and thins out: `t` is progress
// through the effect in `[0, 1]`, `rise` how far its center climbs.
fn life_ring(p: vec2<f32>, t: f32, radius: f32, rise: f32) -> f32 {
    let grow = smoothstep(0.0, 0.5, t);
    let center = vec2<f32>(0.0, -rise * pow(t, 0.7));
    // The ring lies in the table's plane, so seen from the camera it is an ellipse.
    let q = (p - center) * vec2<f32>(1.0, 2.2);
    let r = length(q);
    let ring_r = radius * (0.55 + 0.45 * grow);
    let width = 0.012 + 0.02 * t;
    let env = smoothstep(0.0, 0.12, t) * (1.0 - smoothstep(0.55, 1.0, t));
    let distance = r - ring_r;
    return exp(-(distance * distance) / (2.0 * width * width)) * env;
}

// A soft band of mist rising through the avatar, broken up by noise that scrolls upward.
fn life_mist(p: vec2<f32>, t: f32, reach: f32, width: f32) -> f32 {
    let height = clamp(-p.y / reach, 0.0, 1.0);
    let body = exp(-(p.x * p.x) / (2.0 * width * width)) * smoothstep(-0.04, 0.02, -p.y)
        * (1.0 - height);
    let smoke = vfx_fbm(vec2<f32>(p.x * 9.0, p.y * 5.0 + t * 3.2));
    let env = smoothstep(0.0, 0.15, t) * (1.0 - smoothstep(0.5, 1.0, t));
    return body * (0.35 + 0.9 * smoke) * env;
}

// Sparks and wisps that climb from a hashed spot round the avatar: each is a short upward
// streak (a wisp is longer and wider) that fades toward the end of its climb. Larger gains
// draw more streaks.
fn life_sparks(p: vec2<f32>, t: f32, seed: f32, count: u32, reach: f32, wisp: f32) -> f32 {
    var acc = 0.0;
    for (var i = 0u; i < count; i++) {
        let fi = f32(i);
        let h1 = vfx_hash(vec2<f32>(fi * 1.37 + seed * 11.0, 4.1));
        let h2 = vfx_hash(vec2<f32>(fi * 2.91 + seed * 5.0, 9.7));
        let h3 = vfx_hash(vec2<f32>(fi * 0.73 + seed * 3.0, 1.9));
        let local_t = clamp((t - h2 * 0.35) / 0.6, 0.0, 1.0);
        let x = (h1 - 0.5) * 0.34;
        let y0 = (h3 - 0.5) * 0.06;
        let climb = reach * (0.45 + 0.55 * h3) * pow(local_t, 0.75);
        let tail = climb * (1.0 - 0.28 * wisp - 0.15);
        let sway = sin(local_t * 6.0 + fi) * 0.012 * wisp;
        let d = vfx_segment(
            p,
            vec2<f32>(x + sway, y0 - tail),
            vec2<f32>(x + sway, y0 - climb),
        );
        let radius = 0.006 + 0.009 * wisp;
        let life = smoothstep(0.0, 0.08, local_t) * (1.0 - smoothstep(0.5, 1.0, local_t));
        acc += exp(-(d * d) / (2.0 * radius * radius)) * life;
    }
    return clamp(acc, 0.0, 1.5);
}

fn shade_life_up(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let size = min(style, 2u);
    let s = f32(size);
    let radius = 0.18 + 0.05 * s;
    let reach = 0.30 + 0.06 * s;
    let edge = vfx_quad_edge(uv, 0.80);

    let ring = life_ring(p, t, radius, 0.10 + 0.03 * s);
    let mist = life_mist(p, t, reach, 0.10 + 0.03 * s);
    let sparks = life_sparks(p, t, seed, 6u + 4u * size, reach, 0.0);
    let wisps = life_sparks(p, t, seed + 0.5, 3u + 2u * size, reach * 1.1, 1.0);

    // The pulse starts at the total. Its narrow streak climbs before the wider glow fades.
    let flash = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.22, 0.66, t));
    let r2 = dot(p, p);
    let halo = exp(-r2 / 0.0288) * flash;
    let core = exp(-r2 / 0.00605) * flash;
    let tip = -reach * smoothstep(0.0, 0.30, t);
    let streak = vfx_segment(p, vec2<f32>(0.0), vec2<f32>(0.0, tip));
    let shaft = exp(-streak * streak / 0.0008)
        * (1.0 - smoothstep(0.0, reach, -p.y)) * flash
        * (1.0 - smoothstep(0.15, 0.45, t));

    let body_alpha = clamp(mist * 0.4 + ring * 0.28 + wisps * 0.24 + halo * 0.20, 0.0, 0.75)
        * edge * tint.a;
    let body_rgb = tint.rgb * body_alpha * 0.6;
    let hot = mix(tint.rgb, vec3<f32>(1.0), 0.45);
    let add_rgb = (tint.rgb * (ring * 0.72 + wisps * 0.45 + mist * 0.25 + halo * 0.38)
        + hot * (sparks * 0.75 + core * 0.68 + shaft * 0.50)) * edge * tint.a;
    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}
