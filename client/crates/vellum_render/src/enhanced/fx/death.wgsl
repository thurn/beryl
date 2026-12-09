// Procedural Enhanced-tier death of a card that is destroyed, sacrificed or countered, after
// Arena's `VFX_Death_Card_Remastered`. Two parts, each its own `Vfx` kind:
//
// - `shade_death` (`Vfx::Death`) is the burst round the card: a white-hot flash with radial
//   rays of energy, two shockwave rings, seven wisps in the card's colors that curl round it, a
//   dark blue-black flicker behind it, six puffs of smoke, twelve dark flakes of the card thrown
//   off and ten embers. Its quad is `DEATH_SIZE` card widths across and square, centred on the
//   card.
// - `shade_death_edge` (`Vfx::DeathEdge`) is the burning edge: a quad the card's own size over
//   it, drawn while the card breaks up: its layer in `death.json` starts at 0.3 of the step, as
//   the `dissolve` surface layer in `dissolve.json` does. It works out the same stippled edge as the card surface's
//   `dissolve` channel (`shade_card` in `shader.wgsl`, whose cut-out every tier shares) from its
//   progress, which runs with that channel, and paints a char band and a hot glowing rim along
//   it, broken up by a cell noise so that it does not follow the stipple's grid.
//
// Zero texture samples; both feather to nothing before their quad's border.

const VFX_DEATH: u32 = 35u;
const VFX_DEATH_EDGE: u32 = 36u;

// The flash, the rays and the rings overlap on the card, and a board wipe kills many cards in one
// beat: this keeps their sum short of white.
const BLOOM_GAIN_DEATH: f32 = 0.28;
// The burning rim is thin and bright; this lets it glow a little past the card's broken edge.
const BLOOM_GAIN_DEATH_EDGE: f32 = 0.40;

// The burst's quad, in card widths (`size` in `data/client/effects/death.json`).
const DEATH_SIZE: f32 = 2.2;
// Half the card's width and height in the burst quad's isotropic coordinates (the quad's width
// is 1): a card is 63 by 88 millimetres.
const DEATH_CARD_HALF: vec2<f32> = vec2<f32>(0.5 / DEATH_SIZE, 0.5 * 88.0 / 63.0 / DEATH_SIZE);

// The card surface's stipple, as `shader.wgsl` defines it (`DISSOLVE_GRID`, `DISSOLVE_SCATTER`
// and `DISSOLVE_EDGE`). That shader is frozen, so these cannot drift from it.
const DEATH_STIPPLE_GRID: vec2<f32> = vec2<f32>(24.0, 34.0);
const DEATH_STIPPLE_SCATTER: f32 = 0.25;
const DEATH_STIPPLE_EDGE: f32 = 0.05;

// A card's size and corner radius in millimetres, as `shader.wgsl`'s `CARD_SIZE` and
// `CARD_RADIUS`.
const DEATH_CARD_MM: vec2<f32> = vec2<f32>(63.0, 88.0);
const DEATH_CARD_RADIUS: f32 = 3.0;

fn shade_death(uv: vec2<f32>, t: f32, seed: f32, aspect: f32, tint: vec4<f32>) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let pol = vfx_polar(p);
    let angle = pol.x;
    let edge = vfx_quad_edge(uv, 0.78);
    // The card's color made deeper, so the wisps keep their hue once they add over a light table
    // and bloom.
    let color = tint.rgb * tint.rgb * 1.3;
    let hot = mix(tint.rgb, vec3<f32>(1.0, 0.96, 0.9), 0.55);
    // Distance in card-shaped (elliptical) units: 1 on the card's outline.
    let card_d = length(p / DEATH_CARD_HALF);

    // 1. The flash: a white-hot glow over the card, at its brightest at once and gone by about
    // 0.25 s of the step's 0.675 s, with 22 rays of energy of uneven length running out from it.
    let flash_env = smoothstep(0.0, 0.03, t) * (1.0 - smoothstep(0.05, 0.36, t));
    let flash = exp(-card_d * card_d / (0.9 + 1.6 * t)) * flash_env;
    let ray_n = vfx_noise(vec2<f32>(angle * 3.5 + seed * 40.0, 0.5));
    let ray_len = 0.12 + 0.30 * ray_n * smoothstep(0.0, 0.2, t);
    let rays = pow(abs(cos(angle * 11.0 + seed * 6.28)), 24.0)
        * exp(-pol.y / max(ray_len, 1e-3))
        * smoothstep(0.7, 1.05, card_d)
        * (1.0 - smoothstep(0.04, 0.32, t))
        * smoothstep(0.0, 0.02, t);

    // 2. Two shockwave rings leaving the card's outline, the second a little later, gone by about
    // 0.25 s.
    var rings = 0.0;
    for (var k = 0u; k < 2u; k++) {
        let rt = clamp((t - 0.06 * f32(k)) / 0.34, 0.0, 1.0);
        let r = mix(1.0, 2.6, 1.0 - (1.0 - rt) * (1.0 - rt));
        let w = 0.10 + 0.18 * rt;
        let env = smoothstep(0.0, 0.08, rt) * (1.0 - rt);
        rings += exp(-pow(card_d - r, 2.0) / (w * w)) * env;
    }

    // 3. Seven wisps in the card's colors that curl round it: each an arc a little way out from
    // the outline, turning as it goes, swelling and then thinning.
    var wisps = 0.0;
    for (var i = 0u; i < 7u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 4.7 + seed * 19.0, fi * 1.3 + 0.7));
        let born = 0.03 + 0.10 * h;
        let age = clamp((t - born) / (0.70 + 0.20 * h), 0.0, 1.0);
        let turn = (1.6 + 1.4 * h) * age * select(1.0, -1.0, (i & 1u) == 1u);
        let centre = fi * 0.8976 + seed * 6.28 + turn;
        let gap = atan2(sin(angle - centre), cos(angle - centre));
        let reach = 1.05 + 0.55 * age + 0.25 * sin(gap * 2.0 + h * 6.0);
        let width = 0.10 + 0.10 * age;
        let arc = exp(-gap * gap / (0.28 + 0.2 * h)) * exp(-pow(card_d - reach, 2.0) / (width * width));
        let live = smoothstep(0.0, 0.15, age) * (1.0 - smoothstep(0.5, 1.0, age));
        let grain = 0.55 + 0.9 * vfx_noise(vec2<f32>(angle * 6.0 + fi * 3.0, card_d * 5.0 - t * 4.0));
        wisps += arc * live * grain;
    }

    // 4. A dark blue-black flicker behind the card, which comes as the flash goes.
    let flicker = 0.75 + 0.25 * sin(t * 61.0 + seed * 9.0);
    let under_env = smoothstep(0.05, 0.25, t) * (1.0 - smoothstep(0.55, 0.95, t));
    let under = exp(-max(card_d - 0.85, 0.0) / 0.35) * under_env * flicker;

    // 5. Six puffs of dark smoke that rise and spread from the card as it breaks up.
    var smoke = 0.0;
    for (var i = 0u; i < 6u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 2.3 + seed * 7.0, fi * 5.1 + 3.3));
        let h2 = vfx_hash(vec2<f32>(fi * 6.7 + 1.9, seed * 13.0 + fi));
        let age = clamp((t - 0.20 - 0.08 * h) / 0.75, 0.0, 1.0);
        let at = (vec2<f32>(h, h2) - vec2<f32>(0.5)) * DEATH_CARD_HALF * 1.6
            + vec2<f32>((h - 0.5) * 0.10, -0.12) * age;
        let r = 0.06 + 0.10 * age;
        let d = p - at;
        smoke += exp(-dot(d, d) / (r * r)) * sin(age * 3.1415927);
    }
    smoke *= 0.6 + 0.6 * vfx_fbm(p * 7.0 + vec2<f32>(seed * 5.0, -t * 1.5));

    // 6. Twelve dark flakes of the card thrown off its breaking face, spinning as they go and
    // tipped with the rim's glow, and 7. ten embers flung out fast.
    var flakes = 0.0;
    var flake_glow = 0.0;
    for (var i = 0u; i < 12u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 3.1 + seed * 23.0, fi * 0.7 + 5.0));
        let h2 = vfx_hash(vec2<f32>(fi * 1.9 + 8.3, seed * 3.0 + fi * 2.1));
        // The card burns from the top down, so its upper flakes leave first.
        let born = 0.32 + 0.45 * h2;
        let age = clamp((t - born) / 0.45, 0.0, 1.0);
        let origin = vec2<f32>((h - 0.5) * 1.8, h2 * 2.0 - 1.0) * DEATH_CARD_HALF;
        let a = h * 6.2831855;
        let at = origin + vec2<f32>(cos(a), sin(a)) * 0.16 * (1.0 - (1.0 - age) * (1.0 - age))
            + vec2<f32>(0.0, 0.06 * age * age);
        let spin = a + age * (4.0 + 6.0 * h2);
        let rot = mat2x2<f32>(cos(spin), sin(spin), -sin(spin), cos(spin));
        let q = rot * (p - at);
        let size = vec2<f32>(0.016 + 0.014 * h, 0.010 + 0.010 * h2) * (1.0 - 0.6 * age);
        let box = max(abs(q.x) / size.x, abs(q.y) / size.y);
        let live = step(born, t) * (1.0 - smoothstep(0.6, 1.0, age));
        flakes += (1.0 - smoothstep(0.8, 1.0, box)) * live;
        flake_glow += (1.0 - smoothstep(0.7, 1.3, box)) * smoothstep(0.6, 1.0, box) * live * (1.0 - age);
    }
    var embers = 0.0;
    for (var i = 0u; i < 10u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 5.9 + seed * 29.0, fi * 2.7 + 1.1));
        let h2 = vfx_hash(vec2<f32>(fi * 0.9 + 4.4, seed * 17.0 + fi * 1.7));
        let born = 0.04 + 0.30 * h2;
        let age = clamp((t - born) / (0.35 + 0.20 * h), 0.0, 1.0);
        let a = (fi + h) * 0.6283185;
        let dir = vec2<f32>(cos(a), sin(a));
        let at = dir * DEATH_CARD_HALF * (0.6 + 1.6 * (1.0 - (1.0 - age) * (1.0 - age)));
        let d = p - at;
        let live = step(born, t) * (1.0 - age);
        embers += exp(-dot(d, d) / (0.007 * 0.007)) * live;
    }

    let add = (hot * (flash * 0.55 + min(rays, 1.2) * 0.75)
        + mix(color, vec3<f32>(1.0), 0.2) * min(rings, 1.2) * 0.45
        + color * min(wisps, 1.5) * 0.80
        + hot * min(embers, 1.5) * 0.9
        + hot * min(flake_glow, 1.0) * 0.5) * edge * tint.a;
    // The flicker, the smoke and the flakes are dark bodies that cover what is beneath them.
    let dark_alpha = clamp(under * 0.45 + smoke * 0.35 + flakes * 0.9, 0.0, 0.95) * edge * tint.a;
    let dark = (vec3<f32>(0.03, 0.04, 0.10) * under * 0.45
        + vec3<f32>(0.05, 0.045, 0.06) * smoke * 0.35
        + vec3<f32>(0.07, 0.06, 0.08) * flakes * 0.9) * edge * tint.a;
    return vec4<f32>(add + dark, dark_alpha);
}

fn shade_death_edge(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    // The stipple and threshold of `shade_card`: a pixel is still there where its stipple is
    // above the threshold.
    let cell = floor(uv * DEATH_STIPPLE_GRID);
    let scatter = fract(sin(dot(cell, vec2<f32>(12.9898, 78.233))) * 43758.547);
    let stipple = mix(uv.y, scatter, DEATH_STIPPLE_SCATTER);
    let threshold = t * (1.0 + DEATH_STIPPLE_EDGE);
    let kept = smoothstep(threshold - DEATH_STIPPLE_EDGE, threshold, stipple);
    // How far ahead of the edge this pixel lies, broken up by a cell noise so that the glow eats
    // in along cells of its own rather than the stipple's grid.
    let cells = vfx_noise(uv * vec2<f32>(9.0, 9.0 * max(aspect, 0.1)) + vec2<f32>(seed * 31.0, 0.0));
    let ahead = stipple - threshold + (cells - 0.5) * 0.06;
    // The card's rounded outline, so no glow shows past its corners.
    let mm = (uv - vec2<f32>(0.5)) * DEATH_CARD_MM;
    let corner = abs(mm) - DEATH_CARD_MM * 0.5 + vec2<f32>(DEATH_CARD_RADIUS);
    let outline = length(max(corner, vec2<f32>(0.0))) + min(max(corner.x, corner.y), 0.0)
        - DEATH_CARD_RADIUS;
    let inside = 1.0 - smoothstep(-0.4, 0.4, outline);
    let live = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.94, 1.0, t)) * inside * kept;
    let rim = exp(-max(ahead, 0.0) / 0.018) * live;
    let char_band = (1.0 - smoothstep(0.02, 0.14, max(ahead, 0.0))) * live;
    // The rim burns in the card's color, deepened as the wisps' is, with a little white only at
    // its hottest.
    let core = vec3<f32>(1.0, 0.94, 0.82);
    let glow = tint.rgb * tint.rgb * 1.3 * rim + core * pow(rim, 4.0) * 0.35;
    let alpha = char_band * 0.7 * tint.a;
    return vec4<f32>(glow * tint.a + vec3<f32>(0.04, 0.02, 0.05) * alpha, alpha);
}
