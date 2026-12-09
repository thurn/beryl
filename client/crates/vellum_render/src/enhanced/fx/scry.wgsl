// Procedural Enhanced-tier glow over a library while its owner scries (`Vfx::PileGlow`, a loop) and
// the burst it ends with (`Vfx::PileGlowEnd`, one shot over `progress` in `[0, 1]`), after Arena's
// `Bucket_Card.MultistepEffects_FX` Start and End for the scry sub-category: a symbol, pale
// blue wisps rising, and a polar wave spreading from the library.
//
// The quad is square and 2.2 times the library card's width, so the card fills the middle
// (`SCRY_CARD_HALF`). Zero texture samples; smooth quad-edge feathering.

const VFX_SCRY: u32 = 29u;
const VFX_SCRY_END: u32 = 30u;

// The loop's waves and the symbol overlap on the card, and a surveil shows two libraries at
// once: this keeps their overlap short of white.
const BLOOM_GAIN_SCRY: f32 = 0.28;
const BLOOM_GAIN_SCRY_END: f32 = 0.30;

// Half the card's width and height in the quad's isotropic coordinates.
const SCRY_CARD_HALF: vec2<f32> = vec2<f32>(0.227, 0.318);
// Seconds between the polar waves of the loop.
const SCRY_WAVE_PERIOD: f32 = 1.6;

// The symbol: a pointed lens (an eye) with a ring for its pupil, drawn as glowing outlines,
// `r` its half-width.
fn scry_symbol(p: vec2<f32>, r: f32) -> f32 {
    let lens = abs(p.y) - r * 0.55 * (1.0 - (p.x * p.x) / (r * r));
    let inside = step(abs(p.x), r);
    let outline = exp(-lens * lens / (2.0 * 0.006 * 0.006)) * inside;
    let pupil = exp(-pow(length(p) - r * 0.28, 2.0) / (2.0 * 0.007 * 0.007));
    let dot_core = exp(-dot(p, p) / (2.0 * 0.018 * 0.018));
    return outline * 0.9 + pupil * 0.8 + dot_core * 0.7;
}

fn shade_scry(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let pol = vfx_polar(p);
    let edge = vfx_quad_edge(uv, 0.82);
    let blue = tint.rgb;
    let pale = mix(blue, vec3<f32>(0.9, 0.97, 1.0), 0.6);
    let card_d = length(p / SCRY_CARD_HALF) * 0.2;

    // 1. Polar waves: three rings leave the library's outline, a third of a period apart, each
    // broken by noise round its angle and fading as it spreads.
    var waves = 0.0;
    for (var k = 0u; k < 3u; k++) {
        let ph = fract(t / SCRY_WAVE_PERIOD + f32(k) / 3.0);
        let r = mix(0.20, 0.50, ph);
        let wisp = vfx_fbm(vec2<f32>(cos(pol.x) * 2.4, sin(pol.x) * 2.4) + vec2<f32>(seed * 7.0 + f32(k) * 3.1, ph * 1.4));
        let env = smoothstep(0.0, 0.12, ph) * (1.0 - smoothstep(0.45, 1.0, ph));
        waves += exp(-pow(card_d - r, 2.0) / (2.0 * 0.03 * 0.03)) * (0.35 + 0.9 * smoothstep(0.25, 0.75, wisp)) * env;
    }

    // 2. Ten ghost-line wisps rising from the library, each on its own cycle.
    var wisps = 0.0;
    for (var i = 0u; i < 10u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 3.7 + seed * 13.0, fi * 2.1 + 1.3));
        let h2 = vfx_hash(vec2<f32>(fi * 5.3 + 2.0, seed * 9.0 + fi * 0.71));
        let age = fract(t / (1.4 + 0.8 * h2) + h);
        let x = (h - 0.5) * 2.0 * SCRY_CARD_HALF.x + 0.03 * sin(age * 6.2831853 + fi);
        let head = vec2<f32>(x, SCRY_CARD_HALF.y * 0.5 - 0.62 * age);
        let tail = vec2<f32>(x, head.y + 0.14);
        let live = smoothstep(0.0, 0.15, age) * (1.0 - smoothstep(0.55, 1.0, age));
        let d = vfx_segment(p, head, tail);
        wisps += exp(-d * d / (2.0 * 0.006 * 0.006)) * live;
    }

    // 3. The symbol hovering over the card, breathing.
    let breath = 0.5 + 0.5 * sin(t * 2.6);
    let sym = scry_symbol(p - vec2<f32>(0.0, -0.02), 0.11 + 0.01 * breath) * (0.6 + 0.4 * breath);

    // 4. A thin pale cloud over the card.
    let cloud_n = vfx_fbm(p * 3.2 + vec2<f32>(seed * 9.0, -t * 0.25));
    let cloud = exp(-max(card_d - 0.2, 0.0) / 0.2) * smoothstep(0.35, 0.8, cloud_n);

    let add = (blue * min(waves, 1.5) * 0.55
        + pale * wisps * 0.5
        + pale * sym * 0.8
        + blue * cloud * 0.16) * edge * tint.a;
    let alpha = clamp(cloud * 0.10 + waves * 0.05, 0.0, 0.25) * edge * tint.a;
    return vec4<f32>(add, alpha);
}

fn shade_scry_end(
    uv: vec2<f32>,
    progress: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let pol = vfx_polar(p);
    let edge = vfx_quad_edge(uv, 0.82);
    let blue = tint.rgb;
    let hot = mix(blue, vec3<f32>(0.95, 0.98, 1.0), 0.7);
    let card_d = length(p / SCRY_CARD_HALF) * 0.2;
    let t = progress;

    // 1. A flash on the card that is up at once and gone by a third.
    let flash = exp(-card_d * card_d / (2.0 * 0.14 * 0.14)) * (1.0 - smoothstep(0.0, 0.35, t));

    // 2. One shock ring leaving the outline, with 16 spokes turning as it spreads.
    let r = mix(0.20, 0.50, 1.0 - (1.0 - t) * (1.0 - t));
    let env = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.3, 1.0, t));
    let ring = exp(-pow(card_d - r, 2.0) / (2.0 * 0.03 * 0.03)) * env;
    let spoke = pow(abs(cos(pol.x * 8.0 + t * 1.5 + seed * 6.28)), 12.0)
        * exp(-pow(card_d - r * 0.9, 2.0) / (2.0 * 0.07 * 0.07)) * env;

    // 3. Fourteen motes thrown out and slowing.
    var motes = 0.0;
    for (var i = 0u; i < 14u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 4.31 + seed * 17.0, fi * 1.93 + 2.2));
        let age = clamp((t - 0.02) / (0.5 + 0.4 * h), 0.0, 1.0);
        let a = (fi + h * 0.8) * 0.4487989;
        let at = vec2<f32>(cos(a), sin(a)) * SCRY_CARD_HALF * (0.7 + 0.9 * (1.0 - (1.0 - age) * (1.0 - age)));
        let d = p - at;
        motes += exp(-dot(d, d) / (0.010 * 0.010)) * (1.0 - age);
    }

    let add = (hot * flash * 0.9 + blue * ring * 0.9 + blue * spoke * 0.4 + hot * min(motes, 1.5) * 0.8)
        * edge * tint.a;
    let alpha = clamp(ring * 0.08, 0.0, 0.2) * edge * tint.a;
    return vec4<f32>(add, alpha);
}
