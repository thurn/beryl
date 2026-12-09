// Procedural Enhanced-tier combat hit (`Vfx::CombatHit`), where a creature's blow lands. Arena
// picks one of three prefabs by the attacker's power (`ALT_Combat` `VFXHit`):
// `VFX_CollisionCombat_NoDamage` for 0 or less, `_LowDamage` for 1 to 5 and `_HighDamage` for
// 6 or more. Vellum picks by the damage dealt, which the effect data turns into `style`:
//
// - 0, no damage: a pale warm glow, two faint shock rings, one soft ring and 8 small chips.
// - 1, low damage: an orange glow, a white-hot core with short rays, two gold shock rings, a
//   blue soft ring and 10 chips.
// - 2, high damage: a deeper glow and a brighter core, wider orange shock rings, a violet soft
//   ring, 10 chips, an orange dome glow, four red-orange streaks of light and 20 drifting
//   embers.
//
// The quad is square, 2.4 card widths across, and `t` runs over about one second: the rings
// are gone by a quarter of it, the glow by a third, and the chips and embers by the end. Zero
// texture samples.

const VFX_COMBAT_HIT: u32 = 28u;

// The glow is wide and the core hot, and several blows can land at once in one combat damage
// step: this keeps a row of them short of white on the table's bloom.
const BLOOM_GAIN_COMBAT_HIT: f32 = 0.30;

// A thin ring at radius `r`, `w` wide, at distance `d` from the middle.
fn hit_ring(d: f32, r: f32, w: f32) -> f32 {
    let x = (d - r) / max(w, 1e-4);
    return exp(-x * x);
}

// A ring that runs out from `r0` to `r1` over `life` seconds from `born`, brightest early.
fn hit_shock(d: f32, t: f32, born: f32, life: f32, r0: f32, r1: f32, w: f32) -> f32 {
    let k = clamp((t - born) / life, 0.0, 1.0);
    let live = step(born, t) * step(k, 0.999);
    let r = mix(r0, r1, 1.0 - (1.0 - k) * (1.0 - k));
    let env = smoothstep(0.0, 0.12, k) * (1.0 - k);
    return hit_ring(d, r, w * (1.0 + k)) * env * live;
}

// A soft point at `centre`, `radius` across, stretched `stretch` times along `dir`.
fn hit_mote(p: vec2<f32>, centre: vec2<f32>, dir: vec2<f32>, radius: f32, stretch: f32) -> f32 {
    let d = p - centre;
    let along = dot(d, dir) / stretch;
    let across = dot(d, vec2<f32>(-dir.y, dir.x));
    let r = max(radius, 1e-4);
    return exp(-(along * along + across * across) / (r * r));
}

fn shade_combat_hit(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let d = length(p);
    let edge = vfx_quad_edge(uv, 0.82);
    let high = style >= 2u;
    let none = style == 0u;
    let s = f32(min(style, 2u));

    // The palette of each strength, from the prefabs' start colors: warmer and stronger as the
    // damage rises.
    var glow_col = vec3<f32>(1.0, 0.93, 0.83);
    var shock_col = vec3<f32>(1.0, 0.99, 0.89);
    var soft_col = vec3<f32>(1.0, 0.94, 0.81);
    var glow_a = 0.45;
    var shock_a = 0.34;
    var shock_r = 0.26;
    var soft_r = 0.18;
    var chips = 8u;
    if (style == 1u) {
        glow_col = vec3<f32>(1.0, 0.71, 0.39);
        shock_col = vec3<f32>(1.0, 0.71, 0.17);
        soft_col = vec3<f32>(0.38, 0.50, 1.0);
        glow_a = 0.82;
        shock_a = 0.57;
        soft_r = 0.19;
        chips = 10u;
    } else if (high) {
        glow_col = vec3<f32>(1.0, 0.62, 0.31);
        shock_col = vec3<f32>(1.0, 0.62, 0.08);
        soft_col = vec3<f32>(0.81, 0.54, 1.0);
        glow_a = 0.89;
        shock_a = 0.80;
        shock_r = 0.34;
        soft_r = 0.27;
        chips = 10u;
    }

    // 1. The glow, up at once and gone in 0.3 s.
    let glow_env = smoothstep(0.0, 0.03, t) * (1.0 - smoothstep(0.04, 0.30, t));
    let glow = exp(-d * d / (2.0 * 0.15 * 0.15)) * glow_env * glow_a;

    // 2. The white-hot core (none for no damage), 0.16 s, with short rays that the high hit
    // doubles in strength.
    let core_env = (1.0 - smoothstep(0.02, 0.16, t)) * smoothstep(0.0, 0.015, t);
    let core_k = select(min(s, 1.6), 0.0, none);
    let core = exp(-d * d / (2.0 * 0.038 * 0.038)) * core_env * core_k;
    let angle = atan2(p.y, p.x) + seed * 6.2831853;
    let spokes = pow(abs(cos(angle * 3.0)), 24.0) + 0.6 * pow(abs(cos(angle * 3.0 + 0.52)), 40.0);
    let rays = spokes * exp(-d / 0.16) * core_env * core_k * 0.9;

    // 3. Two multiply shock rings, 0.2 s, the second a little behind and smaller.
    let shocks = (hit_shock(d, t, 0.0, 0.20, 0.04, shock_r, 0.018)
        + 0.8 * hit_shock(d, t, 0.03, 0.20, 0.03, shock_r * 0.82, 0.014)) * shock_a;

    // 4. One soft shock ring, a wide band, 0.26 s.
    let soft = hit_shock(d, t, 0.0, 0.26, 0.05, soft_r, 0.035) * 1.1;

    // 5. Chips thrown out from the middle at speeds from 3 to 10 (prefab units), slowing, each
    // gone within 1.2 s.
    var chip = 0.0;
    for (var i = 0u; i < chips; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 6.17 + seed * 29.0, fi * 2.31 + 0.9));
        let h2 = vfx_hash(vec2<f32>(fi * 1.73 + 4.3, seed * 13.0 + fi * 0.53));
        let life = 0.5 + 0.7 * h;
        let age = clamp(t / life, 0.0, 1.0);
        let a = (fi + h2 * 0.5) * 2.3999632 + seed * 6.2831853;
        let dir = vec2<f32>(cos(a), sin(a));
        let reach = (0.10 + 0.30 * h * h2) * (1.0 - (1.0 - age) * (1.0 - age));
        let size = select(0.009, 0.006, none);
        chip += hit_mote(p, dir * (0.03 + reach), dir, size, 1.8) * (1.0 - age) * step(t, life);
    }

    // 6. The high hit's extras: an orange dome glow for 0.25 s, four red-orange streaks of light
    // that run out and fade over 0.8 s, and 20 embers that drift out slowly.
    var dome = 0.0;
    var streaks = 0.0;
    var embers = 0.0;
    if (high) {
        let dome_env = smoothstep(0.0, 0.03, t) * (1.0 - smoothstep(0.06, 0.25, t));
        dome = exp(-d * d / (2.0 * 0.20 * 0.20)) * dome_env;
        for (var i = 0u; i < 4u; i++) {
            let fi = f32(i);
            let h = vfx_hash(vec2<f32>(fi * 3.91 + seed * 17.0, 7.7 + fi));
            let life = 0.34 + 0.46 * h;
            let age = clamp(t / life, 0.0, 1.0);
            let a = (fi + 0.5 * h) * 1.5707963 + seed * 3.1;
            let dir = vec2<f32>(cos(a), sin(a));
            let head = 0.06 + 0.30 * (1.0 - (1.0 - age) * (1.0 - age));
            let along = dot(p, dir);
            let across = dot(p, vec2<f32>(-dir.y, dir.x));
            let body = smoothstep(head * 0.25, head * 0.6, along) * (1.0 - smoothstep(head * 0.9, head, along));
            streaks += body * exp(-across * across / (2.0 * 0.006 * 0.006)) * (1.0 - age) * step(t, life);
        }
        for (var i = 0u; i < 20u; i++) {
            let fi = f32(i);
            let h = vfx_hash(vec2<f32>(fi * 4.41 + seed * 37.0, fi * 1.19 + 3.3));
            let h2 = vfx_hash(vec2<f32>(fi * 2.63 + 8.1, seed * 19.0 + fi * 0.71));
            let born = h2 * 0.10;
            let age = clamp((t - born) / (0.6 + 0.4 * h), 0.0, 1.0);
            let a = fi * 2.3999632 + h * 0.7;
            let dir = vec2<f32>(cos(a), sin(a));
            let reach = (0.08 + 0.32 * h) * (1.0 - (1.0 - age) * (1.0 - age) * (1.0 - age));
            let flicker = 0.6 + 0.4 * sin(t * 40.0 + fi * 1.7);
            embers += hit_mote(p, dir * reach, dir, 0.006, 1.0) * (1.0 - age) * step(born, t) * flicker;
        }
    }

    let white = vec3<f32>(1.0);
    let ember_col = vec3<f32>(1.0, 0.49, 0.04);
    let add = glow_col * glow * 0.7
        + white * (core + rays)
        + shock_col * shocks
        + soft_col * soft
        + vec3<f32>(1.0, 0.92, 0.77) * min(chip, 1.5)
        + vec3<f32>(1.0, 0.56, 0.09) * dome * 0.7
        + vec3<f32>(1.0, 0.30, 0.05) * streaks * 0.9
        + ember_col * min(embers, 1.5);
    // A translucent body under the glow, so the light keeps its color on a bright playmat.
    let body_alpha = clamp((glow * 0.45 + dome * 0.3) * edge, 0.0, 0.6) * tint.a;
    return vec4<f32>(add * edge * tint.a * tint.rgb + glow_col * body_alpha * 0.3, body_alpha);
}
