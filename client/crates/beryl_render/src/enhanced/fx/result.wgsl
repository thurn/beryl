// Procedural Enhanced-tier victory and defeat banner VFX (`Vfx::ResultBanner`).
//
// Arena's end-of-game display (`Bucket_Prefab.VictoryMatchEndDisplayPrefab_*`, and the defeat
// counterpart) opens with a thin horizontal flare that flashes across the screen, then raises a
// spiked emblem whose five spikes stand over a downward point (a planeswalker spark) while the
// title fades in at its middle. The flare and the emblem hold for about a second and a half and
// fade as the title moves up. The flare and the emblem take the tint (gold for a victory,
// violet for a defeat). The quad is wide and short, centered on the title, and `t` is the
// seconds since the banner appeared. Zero texture samples.

const VFX_RESULT_BANNER: u32 = 37u;

const BLOOM_GAIN_RESULT_BANNER: f32 = 0.34;

// When the flare and emblem start to fade, and when they are gone, in seconds.
const RESULT_FADE_FROM: f32 = 1.3;
const RESULT_FADE_TO: f32 = 1.9;

// The thin flare: a Gaussian band across the quad that spreads sideways in the first 0.15 s, is
// at its brightest as it opens and settles to a steady glow.
fn result_flare(p: vec2<f32>, t: f32) -> f32 {
    let spread = smoothstep(0.0, 0.15, t);
    let reach = 0.44 * spread;
    let along = 1.0 - smoothstep(0.0, reach, abs(p.x));
    let band = exp(-(p.y * p.y) / (2.0 * 0.011 * 0.011));
    let haze = exp(-(p.y * p.y) / (2.0 * 0.045 * 0.045)) * 0.6;
    let flash = 1.0 + 1.4 * exp(-t * 7.0);
    let fade = 1.0 - smoothstep(RESULT_FADE_FROM, RESULT_FADE_TO, t);
    return (band + haze) * along * along * flash * fade * step(0.0, t);
}

// The emblem: five spikes standing over a downward point, drawn as soft strokes. It pops in
// from 0.7 of its size over 0.4 s.
fn result_emblem(p: vec2<f32>, t: f32) -> f32 {
    let pop = 0.7 + 0.3 * smoothstep(0.1, 0.5, t);
    let q = p / (pop * 1.2);
    var spikes = 0.0;
    for (var i = 0; i < 5; i++) {
        let k = f32(i) - 2.0;
        let top = 0.100 - 0.022 * abs(k);
        let d = vfx_segment(q, vec2<f32>(k * 0.024, 0.0), vec2<f32>(k * 0.019, -top));
        spikes += exp(-(d * d) / (2.0 * 0.0048 * 0.0048));
    }
    let left = vfx_segment(q, vec2<f32>(-0.056, 0.0), vec2<f32>(0.0, 0.105));
    let right = vfx_segment(q, vec2<f32>(0.056, 0.0), vec2<f32>(0.0, 0.105));
    let d = min(left, right);
    let point = exp(-(d * d) / (2.0 * 0.0056 * 0.0056));
    let env = smoothstep(0.1, 0.45, t) * (1.0 - smoothstep(RESULT_FADE_FROM, RESULT_FADE_TO, t));
    return clamp(spikes * 0.7 + point, 0.0, 1.4) * env;
}

fn shade_result_banner(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let edge = vfx_quad_edge(uv, 0.80);
    let flare = result_flare(p, t);
    let emblem = result_emblem(p, t);
    // A dark band under the flare keeps the glow readable over the dimmed table.
    let body_alpha = clamp(flare * 0.30 + emblem * 0.18, 0.0, 0.6) * edge * tint.a;
    let hot = mix(tint.rgb, vec3<f32>(1.0), 0.55);
    let add_rgb = (tint.rgb * (flare * 0.7 + emblem * 0.5) + hot * (flare * 0.35 + emblem * 0.4))
        * edge * tint.a;
    return vec4<f32>(tint.rgb * body_alpha * 0.5 + add_rgb, body_alpha);
}
