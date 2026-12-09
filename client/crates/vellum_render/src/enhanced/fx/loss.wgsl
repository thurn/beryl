// Procedural Enhanced-tier flare over a player's avatar while their life total drops
// (`Vfx::LifeLoss`, one shot over `progress` in `[0, 1]`).
//
// Arena's `Bucket_LifeChange.LifeLossVfx` throws a dark red flare at the avatar with a hot
// core, a four-pointed star flare, sharp rays and sparks, all blended as soft premultiplied
// light. The quad is square and about 2.6 times the avatar's width, so the avatar fills the
// middle. Zero texture samples; smooth quad-edge feathering.

const VFX_LIFE_LOSS: u32 = 32u;

// The flare, star and rays overlap on the avatar, so this keeps their sum short of white.
const BLOOM_GAIN_LIFE_LOSS: f32 = 0.30;

// Sharp rays: thin wedges around the avatar at hashed angles, each lengthening fast and fading.
fn loss_rays(p: vec2<f32>, t: f32, seed: f32) -> f32 {
    let polar = vfx_polar(p);
    let reach = 0.46 * (1.0 - pow(1.0 - clamp(t / 0.35, 0.0, 1.0), 2.0));
    var acc = 0.0;
    for (var i = 0; i < 9; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 1.73 + seed * 5.0, 4.1));
        let angle = (fi + h * 0.6) * 0.6981317 - 3.1415927;
        var da = abs(polar.x - angle);
        da = min(da, 6.2831855 - da);
        let width = 0.025 + 0.03 * h;
        let along = clamp(polar.y / max(reach * (0.55 + 0.45 * h), 1e-3), 0.0, 1.0);
        acc += exp(-(da * da) / (2.0 * width * width)) * (1.0 - along) * smoothstep(0.05, 0.12, polar.y);
    }
    return acc * (1.0 - smoothstep(0.25, 0.75, t));
}

// A four-pointed star flare: two thin crossed spikes that flash and shrink.
fn loss_star(p: vec2<f32>, t: f32) -> f32 {
    let flash = smoothstep(0.0, 0.08, t) * (1.0 - smoothstep(0.1, 0.55, t));
    let a = abs(p);
    let spikes = exp(-a.x * 36.0 - a.y * a.y * 4200.0) + exp(-a.y * 36.0 - a.x * a.x * 4200.0);
    return spikes * flash * 0.9;
}

// Twelve sparks thrown outward from the avatar's rim, each a short bright streak.
fn loss_sparks(p: vec2<f32>, t: f32, seed: f32) -> f32 {
    var acc = 0.0;
    for (var i = 0; i < 12; i++) {
        let fi = f32(i);
        let h1 = vfx_hash(vec2<f32>(fi * 2.11 + seed * 3.0, 1.7));
        let h2 = vfx_hash(vec2<f32>(fi * 1.37 + seed * 9.0, 6.3));
        let angle = (fi / 12.0 + (h1 - 0.5) * 0.06) * 6.2831855;
        let dir = vec2<f32>(cos(angle), sin(angle));
        let local_t = clamp((t - h2 * 0.12) / 0.6, 0.0, 1.0);
        let head = 0.08 + (0.14 + 0.2 * h2) * (1.0 - pow(1.0 - local_t, 2.0));
        let tail = max(head - 0.045, 0.06);
        let d = vfx_segment(p, dir * tail, dir * head);
        let life = smoothstep(0.0, 0.1, local_t) * (1.0 - smoothstep(0.5, 1.0, local_t));
        acc += exp(-(d * d) / (2.0 * 0.006 * 0.006)) * life;
    }
    return clamp(acc, 0.0, 1.5);
}

fn shade_life_loss(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let r = length(p);
    let edge = vfx_quad_edge(uv, 0.80);

    // The dark red body: a wide soft halo that peaks early and fades over the whole step.
    let rise = smoothstep(0.0, 0.1, t) * (1.0 - smoothstep(0.2, 0.9, t));
    let halo = exp(-(r * r) / (2.0 * 0.15 * 0.15)) * rise;
    // The hot core, brief and tight.
    let core_env = smoothstep(0.0, 0.06, t) * (1.0 - smoothstep(0.08, 0.5, t));
    let core = exp(-(r * r) / (2.0 * 0.07 * 0.07)) * core_env;
    let rays = loss_rays(p, t, seed);
    let star = loss_star(p, t);
    let sparks = loss_sparks(p, t, seed);

    let body_alpha = clamp(halo * 0.55, 0.0, 0.6) * edge * tint.a;
    let body_rgb = tint.rgb * 0.7 * body_alpha;
    let hot = mix(tint.rgb, vec3<f32>(1.0, 0.92, 0.8), 0.6);
    let add_rgb = (hot * (core * 0.7 + star * 0.6 + rays * 0.5 + sparks * 0.7)
        + tint.rgb * halo * 0.25) * edge * tint.a;
    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}
