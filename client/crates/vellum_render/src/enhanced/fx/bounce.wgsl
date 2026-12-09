// Procedural Enhanced-tier burst for a permanent returned to its owner's hand (`Vfx::Bounce`,
// Arena's `vfx_bounce_card`): a wide horizontal lens flare that is up at once, a few soft bokeh
// discs, a ring of fire-coloured waves with radial spokes spreading from the card, wispy ghost
// lines that rise as it lifts away, warm motes and a thin fog. Mostly additive.
//
// The quad is 2.4 times the card's width and square, so the card fills the middle
// (`BOUNCE_CARD_HALF`). Zero texture samples; smooth quad-edge feathering.

const VFX_BOUNCE: u32 = 25u;

// The flare and the ring overlap on the card, and two cards can be returned in one beat: this
// keeps their overlap short of white.
const BLOOM_GAIN_BOUNCE: f32 = 0.30;

// Half the card's width and height in the quad's isotropic coordinates.
const BOUNCE_CARD_HALF: vec2<f32> = vec2<f32>(0.2, 0.28);

fn shade_bounce(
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
    let edge = vfx_quad_edge(uv, 0.82);
    let fire = tint.rgb;
    let hot = mix(fire, vec3<f32>(1.0, 0.92, 0.7), 0.6);
    // Distance in card-shaped (elliptical) units, so rings hug the card's outline.
    let card_d = length(p / BOUNCE_CARD_HALF) * 0.2;

    // 1. Lens flare: a thin horizontal streak through the card with a bright core, up at once
    // and gone by the half.
    let flare_env = smoothstep(0.0, 0.03, t) * (1.0 - smoothstep(0.08, 0.50, t));
    let streak = exp(-p.y * p.y / (2.0 * 0.012 * 0.012)) * exp(-abs(p.x) / (0.30 + 0.10 * t));
    let core = exp(-dot(p, p) / (2.0 * 0.07 * 0.07));
    let flare = (streak * 0.9 + core * 0.8) * flare_env;

    // 2. Five bokeh discs, each at its own place, drifting up and fading.
    var bokeh = 0.0;
    for (var i = 0u; i < 5u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 5.13 + seed * 21.0, fi * 1.7 + 0.4));
        let h2 = vfx_hash(vec2<f32>(fi * 2.9 + 6.1, seed * 9.0 + fi * 0.37));
        let age = clamp((t - 0.04 * fi) / 0.6, 0.0, 1.0);
        let at = vec2<f32>((h - 0.5) * 0.5, (h2 - 0.5) * 0.4 - 0.12 * age);
        let r = 0.03 + 0.04 * h2;
        let d = length(p - at);
        let disc = (1.0 - smoothstep(r * 0.8, r, d)) * 0.5 + exp(-d * d / (r * r)) * 0.4;
        bokeh += disc * sin(age * 3.1415927) * 0.55;
    }

    // 3. Ring of fire-like waves: two rings leaving the card's outline, broken by noise, with
    // 20 radial spokes that turn as they spread.
    var ring = 0.0;
    var spokes = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let lag = 0.10 * f32(k);
        let rt = clamp((t - 0.03 - lag) / 0.62, 0.0, 1.0);
        let r = mix(0.20, 0.50, 1.0 - (1.0 - rt) * (1.0 - rt));
        let wisp = vfx_fbm(vec2<f32>(cos(angle) * 2.6, sin(angle) * 2.6) + vec2<f32>(seed * 7.0 + f32(k) * 3.0, rt * 1.6 - angle * 0.0));
        let env = smoothstep(0.0, 0.10, rt) * (1.0 - smoothstep(0.35, 1.0, rt));
        ring += exp(-pow(card_d - r, 2.0) / (2.0 * 0.028 * 0.028)) * (0.35 + 0.9 * smoothstep(0.25, 0.75, wisp)) * env;
        let spoke = pow(abs(cos(angle * 10.0 + rt * 1.2 + seed * 6.28)), 10.0);
        spokes += spoke * exp(-pow(card_d - r * 0.92, 2.0) / (2.0 * 0.06 * 0.06)) * env;
    }

    // 4. Eight wispy ghost lines of the card's shape that rise as it lifts away.
    var ghosts = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 3.7 + seed * 13.0, fi * 2.1 + 1.3));
        let age = clamp((t - 0.02 - 0.03 * h) / 0.55, 0.0, 1.0);
        let x = (h - 0.5) * 2.0 * BOUNCE_CARD_HALF.x;
        let y0 = -BOUNCE_CARD_HALF.y * 0.4;
        let head = vec2<f32>(x, y0 - 0.34 * (1.0 - (1.0 - age) * (1.0 - age)));
        let tail = vec2<f32>(x, head.y + 0.16);
        let live = (1.0 - age) * smoothstep(0.0, 0.12, age);
        let d = vfx_segment(p, head, tail);
        ghosts += exp(-d * d / (2.0 * 0.007 * 0.007)) * live;
    }

    // 5. Twelve warm motes thrown out and rising, slowing as they go.
    var motes = 0.0;
    for (var i = 0u; i < 12u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 4.31 + seed * 17.0, fi * 1.93 + 2.2));
        let h2 = vfx_hash(vec2<f32>(fi * 2.17 + 3.9, seed * 11.0 + fi * 0.59));
        let born = 0.03 + h2 * 0.2;
        let age = clamp((t - born) / (0.45 + 0.35 * h), 0.0, 1.0);
        let live = step(born, t) * (1.0 - age);
        let a = (fi + h * 0.8) * 0.5235988;
        let dir = vec2<f32>(cos(a), sin(a));
        let at = dir * BOUNCE_CARD_HALF * (0.8 + 0.5 * age) + vec2<f32>(0.0, -0.10 * age);
        let d = p - at;
        motes += exp(-dot(d, d) / (0.011 * 0.011)) * live;
    }

    // 6. A thin warm fog over the card that thins away.
    let fog_n = vfx_fbm(p * 3.4 + vec2<f32>(seed * 9.0, -t * 0.5));
    let fog_env = smoothstep(0.0, 0.15, t) * (1.0 - smoothstep(0.30, 1.0, t));
    let fog = exp(-max(card_d - 0.2, 0.0) / 0.22) * smoothstep(0.30, 0.80, fog_n) * fog_env;

    let add = (hot * flare * 0.9
        + hot * bokeh * 0.35
        + fire * (min(ring, 1.5) * 0.65 + min(spokes, 1.5) * 0.30)
        + fire * ghosts * 0.45
        + hot * min(motes, 1.5) * 0.85
        + fire * fog * 0.18) * edge * tint.a;
    let alpha = clamp(fog * 0.14 + ring * 0.08, 0.0, 0.3) * edge * tint.a;
    return vec4<f32>(add, alpha);
}
