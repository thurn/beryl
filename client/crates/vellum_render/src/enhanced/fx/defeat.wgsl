// A short flash and shock front at the losing avatar, followed by outward sparks.
// An empty-library loss uses blue-white light at both the avatar and the library.

const VFX_DEFEAT: u32 = 49u;
const BLOOM_GAIN_DEFEAT: f32 = 0.30;

// Each spark leaves the flash at a different speed. Its tail tapers toward the origin
// and shortens as the spark slows, so the scatter reads as one burst.
fn defeat_sparks(p: vec2<f32>, t: f32, seed: f32, cool: bool) -> f32 {
    var light = 0.0;
    for (var i = 0u; i < 16u; i++) {
        let index = f32(i);
        let speed = vfx_hash(vec2<f32>(index * 5.13 + seed * 31.0, index * 1.97 + 0.4));
        let spread = vfx_hash(vec2<f32>(index * 2.41 + 6.1, seed * 11.0 + index * 0.67));
        let born = 0.01 + 0.035 * spread;
        let life = mix(0.16, 0.35, speed) + select(0.0, 0.055, cool);
        let age = clamp((t - born) / life, 0.0, 1.0);
        let angle = (index + (spread - 0.5) * 0.9) * 0.3926991 + seed * 6.2831853;
        let dir = vec2<f32>(cos(angle), sin(angle));
        let travel = age * (1.65 - 0.65 * age);
        let head = 0.035 + mix(0.12, 0.35, speed) * travel;
        let trail_length = mix(0.025, 0.082, speed) * (1.0 - 0.78 * age);
        let tail = max(head - trail_length, 0.02);
        let offset = p - vec2<f32>(0.0, select(0.0, -0.055, cool) * age * age);
        let along = dot(offset, dir);
        let across = dot(offset, vec2<f32>(-dir.y, dir.x));
        let taper = smoothstep(tail, head, along);
        let width = mix(0.002, 0.006, spread) * mix(0.3, 1.0, taper);
        let soft_tip = max(along - head, 0.0);
        let distance_squared = across * across + soft_tip * soft_tip;
        let visible = smoothstep(0.0, 0.10, age) * (1.0 - smoothstep(0.24, 1.0, age));
        light += exp(-distance_squared / (width * width)) * taper * visible;
    }
    return min(light, 1.5);
}

fn shade_defeat(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let cool = style == 1u;
    // The clock is a fraction of the effect's 1500 ms, so the warm burst clears by 600 ms.
    if (t >= select(0.40, 0.50, cool)) {
        return vec4<f32>(0.0);
    }
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let d = length(p);
    let edge = vfx_oval_edge(uv, 0.76) * tint.a;
    let color = select(vec3<f32>(1.0, 0.10, 0.055), vec3<f32>(0.22, 0.49, 1.0), cool);
    let hot = select(vec3<f32>(1.0, 0.71, 0.49), vec3<f32>(0.79, 0.91, 1.0), cool);

    let onset = smoothstep(0.0, 0.018, t);
    let flash = onset * (1.0 - smoothstep(0.03, 0.15, t));
    let core = exp(-d * d / (0.048 * 0.048)) * flash;
    let halo = exp(-d * d / (0.135 * 0.135)) * onset
        * (1.0 - smoothstep(0.04, select(0.25, 0.47, cool), t));

    // The shock front spreads and breaks up as its light fades. The cool ring lingers
    // a little longer so both the avatar and the smaller library burst are readable.
    let age = clamp((t - 0.018) / select(0.205, 0.345, cool), 0.0, 1.0);
    let radius = mix(0.052, 0.38, age * (2.0 - age));
    let grain = vfx_noise(p * 26.0 + vec2<f32>(seed * 9.0, t * 3.0));
    let front = (d - radius + (grain - 0.5) * 0.035) / mix(0.019, 0.037, age);
    let ring = exp(-front * front) * smoothstep(0.0, 0.12, age) * (1.0 - age)
        * mix(0.45, 1.15, grain);

    let sparks = defeat_sparks(p, t, seed, cool);
    let light = hot * (core * 2.3 + sparks * 1.65)
        + mix(color, hot, select(0.15, 0.60, cool)) * ring * 1.05
        + color * (halo * 0.92 + sparks * 0.54);
    return vec4<f32>(light * tint.rgb * edge, 0.0);
}
