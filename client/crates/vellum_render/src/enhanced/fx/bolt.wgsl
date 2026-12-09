// Procedural Enhanced-tier bolt from a resolving spell or ability to a permanent it destroys,
// tinted by the spell's colors on Arena's color ramp (Arena's `Bucket_Projectile` generic
// projectile, recording `TbrYIs2juCw` at 20:07.67).
//
// `Vfx::BoltBirth`, on the spell as the bolt leaves it (Arena's BirthVFX): a front and a back
// flash, a hot core, a ring that runs outward and 12 sparks thrown out.
//
// `Vfx::Bolt`, the bolt's head along its way (Arena's SustainVFX): a comet long along the quad's
// x, its rounded hot front at four fifths of the way along, a body in the spell's color that
// tapers back to the tail, flickering wisps round it and sparks shed behind. `t` is how far it
// has flown.
//
// `Vfx::BoltHit`, on the permanent as the bolt lands (Arena's HitVFX): a white flash with eight
// rays, a glow behind in the spell's color, licks of light that curl round the middle, a ring,
// and 18 sparks scattered outward.
//
// Zero texture samples; smooth quad-edge feathering.

const VFX_BOLT_BIRTH: u32 = 22u;
const VFX_BOLT: u32 = 23u;
const VFX_BOLT_HIT: u32 = 24u;

// A board wipe fires a bolt at each permanent it destroys at once, and their flashes overlap on
// the stack and on the table's bloom: these keep a sheaf of them short of white.
const BLOOM_GAIN_BOLT_BIRTH: f32 = 0.20;
const BLOOM_GAIN_BOLT: f32 = 0.22;
const BLOOM_GAIN_BOLT_HIT: f32 = 0.26;

// `tint` most of the way to white: the hot middle of a spell color's light.
fn bolt_hot(tint: vec3<f32>) -> vec3<f32> {
    return mix(tint, vec3<f32>(1.0), 0.72);
}

// 1 at `p`'s distance `d` from a spark's middle, falling off over `radius`, stretched along
// `dir` by `stretch`.
fn bolt_spark(p: vec2<f32>, centre: vec2<f32>, dir: vec2<f32>, radius: f32, stretch: f32) -> f32 {
    let d = p - centre;
    let along = dot(d, dir) / stretch;
    let across = dot(d, vec2<f32>(-dir.y, dir.x));
    let r = max(radius, 1e-4);
    return exp(-(along * along + across * across) / (r * r));
}

// `count` sparks thrown out from the middle, each at its own angle, speed and birth, slowing
// as they go and fading. `reach` is how far the farthest goes.
fn bolt_sparks(p: vec2<f32>, t: f32, seed: f32, count: u32, reach: f32, radius: f32) -> f32 {
    var sum = 0.0;
    for (var i = 0u; i < count; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 6.37 + seed * 29.0, fi * 2.91 + 0.9));
        let h2 = vfx_hash(vec2<f32>(fi * 4.13 + 3.7, seed * 13.0 + fi * 0.53));
        let born = h2 * 0.14;
        let age = clamp((t - born) / (0.45 + 0.35 * h), 0.0, 1.0);
        let live = step(born, t) * (1.0 - age);
        let a = (fi + h * 0.9) * 6.2831853 / f32(count);
        let dir = vec2<f32>(cos(a), sin(a));
        let went = (0.25 + 0.75 * h2) * reach * (1.0 - (1.0 - age) * (1.0 - age));
        sum += bolt_spark(p, dir * (0.03 + went), dir, radius, 2.6) * live;
    }
    return min(sum, 1.5);
}

fn shade_bolt_birth(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let dist = length(p);
    let edge = vfx_quad_edge(uv, 0.78);
    let color = tint.rgb;
    let hot = bolt_hot(color);

    // 1. The back flash: a wide glow in the spell's color, up at once and gone by two thirds.
    let back_env = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.20, 0.70, t));
    let back = exp(-(dist * dist) / (2.0 * 0.17 * 0.17)) * back_env;

    // 2. The front flash: a small white-hot core that closes by the half.
    let front_env = smoothstep(0.0, 0.04, t) * (1.0 - smoothstep(0.10, 0.50, t));
    let front = exp(-(dist * dist) / (2.0 * 0.045 * 0.045)) * front_env;

    // 3. A thin ring that runs outward over the first half.
    let ring_t = clamp(t / 0.5, 0.0, 1.0);
    let ring_r = mix(0.05, 0.36, pow(ring_t, 0.5));
    let ring_env = smoothstep(0.0, 0.12, ring_t) * (1.0 - ring_t);
    let ring = exp(-pow(dist - ring_r, 2.0) / (2.0 * 0.014 * 0.014)) * ring_env;

    // 4. 12 sparks thrown out from the middle.
    let sparks = bolt_sparks(p, t, seed, 12u, 0.34, 0.011);

    let add = (color * (back * 0.55 + ring * 0.5)
        + hot * (front * 0.6 + sparks * 0.7)) * edge * tint.a;
    return vec4<f32>(add, 0.0);
}

fn shade_bolt(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    // `x` runs from the tail at -0.5 to the leading edge at 0.5, `y` across in the same units.
    let a = max(aspect, 0.05);
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, a);
    let front = 0.30;
    let edge = vfx_quad_edge(uv, 0.6);
    let color = tint.rgb;
    let hot = bolt_hot(color);

    // How far back from the front, from 0 at it to 1 at the tail.
    let back = clamp((front - p.x) / (front + 0.5), 0.0, 1.0);
    // Ahead of the front the comet is a round cap; behind it, its radius narrows to the tail.
    let ahead = max(p.x - front, 0.0);
    let across = length(vec2<f32>(ahead, p.y));
    let radius = a * 0.16 * mix(0.3, 1.0, pow(1.0 - back, 0.8)) + 0.004;
    let body = exp(-(across * across) / (2.0 * radius * radius)) * (1.0 - smoothstep(0.75, 1.0, back));
    let halo_r = radius * 1.9;
    let halo = exp(-(across * across) / (2.0 * halo_r * halo_r)) * (1.0 - smoothstep(0.55, 1.0, back));
    let core_r = radius * 0.20;
    let core = exp(-(across * across) / (2.0 * core_r * core_r)) * (1.0 - smoothstep(0.25, 0.70, back));

    // Wisps: noise streaming back along the comet, flickering, in a sheath wider than its body.
    let n = vfx_fbm(vec2<f32>(p.x * 11.0 + t * 26.0 + seed * 17.0, p.y / a * 3.2 + seed * 5.0));
    let sheath_r = radius * 2.0 + a * 0.06;
    let sheath = exp(-(p.y * p.y) / (2.0 * sheath_r * sheath_r)) * (1.0 - back) * smoothstep(-0.02, 0.05, front - p.x + 0.04);
    let wisps = sheath * smoothstep(0.48, 0.82, n);

    // 8 sparks shed behind the head, each drifting off to one side as it falls back.
    var sparks = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 3.17 + seed * 19.0, fi * 5.41 + 2.3));
        let h2 = vfx_hash(vec2<f32>(fi * 7.73 + 1.1, seed * 23.0 + fi * 0.71));
        // Each spark's age runs on the bolt's flight, offset by its own phase, so new sparks keep
        // leaving the head.
        let age = fract(t * 2.6 + h);
        let x = front - 0.06 - age * 0.62;
        let side = (h2 - 0.5) * 2.0;
        let y = side * a * (0.06 + 0.40 * age);
        sparks += bolt_spark(p, vec2<f32>(x, y), vec2<f32>(1.0, 0.0), a * 0.05, 2.2)
            * (1.0 - age) * (1.0 - age);
    }

    let body_alpha = 0.0;
    // The body dims toward the tail, so the head reads as the hottest part.
    let dim = pow(1.0 - back, 0.9);
    let add = (color * ((body * 0.85 + halo * 0.3) * dim + wisps * 0.45)
        + hot * (min(sparks, 1.5) * 0.6)
        + vec3<f32>(1.0) * core * 0.45) * edge * tint.a;
    return vec4<f32>(add, body_alpha);
}

fn shade_bolt_hit(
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
    let edge = vfx_quad_edge(uv, 0.78);
    let color = tint.rgb;
    let hot = bolt_hot(color);

    // 1. The white flash: a hot core and eight rays, the four upright ones longest, up at once and
    // closed by a third.
    let flash_env = smoothstep(0.0, 0.03, t) * (1.0 - smoothstep(0.06, 0.34, t));
    let core = exp(-(dist * dist) / (2.0 * 0.06 * 0.06))
        + exp(-(dist * dist) / (2.0 * 0.15 * 0.15)) * 0.45;
    let spokes = pow(abs(cos(angle * 4.0)), 24.0);
    let long_spokes = pow(abs(cos(angle * 2.0)), 40.0);
    let rays = (spokes * 0.6 + long_spokes * 0.9) * exp(-dist / 0.16);
    let flash = (core * 1.3 + rays) * flash_env;

    // 2. The back glow in the spell's color, which lingers over the permanent as it breaks up.
    let glow_env = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.30, 0.95, t));
    let glow = exp(-(dist * dist) / (2.0 * 0.19 * 0.19)) * glow_env;

    // 3. Licks: a band of polar noise that turns round the middle and spreads out a little.
    let lick_r = mix(0.10, 0.24, pow(t, 0.6));
    let turn = angle * 1.0 + t * 5.5 + seed * 6.2831853;
    let lick_n = vfx_fbm(vec2<f32>(cos(turn), sin(turn)) * 2.0 + vec2<f32>(dist * 9.0 - t * 4.0, seed * 7.0));
    let lick_band = exp(-pow(dist - lick_r, 2.0) / (2.0 * 0.05 * 0.05));
    let lick_env = smoothstep(0.03, 0.14, t) * (1.0 - smoothstep(0.45, 1.0, t));
    let licks = lick_band * smoothstep(0.45, 0.80, lick_n) * lick_env;
    let crest = lick_band * smoothstep(0.66, 0.90, lick_n) * lick_env;

    // 4. A ring that runs out over the first half.
    let ring_t = clamp(t / 0.5, 0.0, 1.0);
    let ring_r = mix(0.06, 0.42, pow(ring_t, 0.5));
    let ring = exp(-pow(dist - ring_r, 2.0) / (2.0 * 0.016 * 0.016)) * (1.0 - ring_t) * smoothstep(0.0, 0.1, ring_t);

    // 5. 18 sparks scattered outward.
    let sparks = bolt_sparks(p, t, seed, 18u, 0.40, 0.012);

    // 6. A dark under-glow, so the light reads on a bright playmat.
    let under_env = smoothstep(0.0, 0.10, t) * (1.0 - smoothstep(0.40, 0.90, t));
    let under = exp(-(dist * dist) / (2.0 * 0.22 * 0.22)) * under_env;

    let body_alpha = clamp(under * 0.30 * edge, 0.0, 0.4) * tint.a;
    let add = (vec3<f32>(1.0) * flash
        + color * (glow * 0.40 + licks * 0.70 + ring * 0.5)
        + hot * (crest * 0.8 + sparks * 0.9)) * edge * tint.a;
    return vec4<f32>(add, body_alpha);
}
