// Procedural Enhanced-tier glows on a player's life orb, after MTG Arena's avatar frame
// (`Atlas_Duel_PlayerTurnGlows`, `Bucket_Avatar.LocalAvatar` and `OpponentAvatar`).
//
// - `Vfx::TurnFrame` loops on the active player's orb for the whole turn: a hot rim round the
//   orb's core and a streak along its arms, in the seat's tint (Arena's orange for the viewer,
//   blue for the opponent). Style 1 heats the rim while combat lasts, where Arena's
//   `Player_CombatFrame` grows spikes (UI Conventions exception 10); how strong the heat is,
//   in `[0, 1]`, comes in the seed's place.
// - `Vfx::DecisionGlow` loops behind the orb of the player who must decide: pale gold rays
//   fanning up, shimmering, with a few rising motes (Arena's `Player_DecisionGlow`, drawn with
//   polar-coordinate textures). Seconds since it came on come in the seed's place, for its
//   opening flare.
//
// Both are premultiplied bodies with additive light, and sample no texture. The orb's art is
// drawn over them, so its core hides their middle.

const VFX_TURN_FRAME: u32 = 33u;
const VFX_DECISION_GLOW: u32 = 34u;

// The turn glow can lie under the decision glow's rays and the life-change effects: this keeps
// their overlap short of white.
const BLOOM_GAIN_TURN_FRAME: f32 = 0.22;
const BLOOM_GAIN_DECISION_GLOW: f32 = 0.20;

// The core's half width and half height in the turn quad's coordinates (a quad 300 units wide
// round a core 98 by 74: `avatar_glow.turn_size` in `hud.json`).
const TURN_CORE: vec2<f32> = vec2<f32>(0.1633, 0.1233);
// Where the decision quad puts the orb's core, below its middle (`decision_rise` over the
// quad's width), and how large the core is there.
const DECISION_ORIGIN: vec2<f32> = vec2<f32>(0.0, 0.2667);
const DECISION_CORE: vec2<f32> = vec2<f32>(0.1633, 0.1233);

// How far outside the orb's cushion `p` lies, in the quad's units: negative inside. The cushion
// is a superellipse of exponent 4 with half size `core`.
fn avatar_rim(p: vec2<f32>, core: vec2<f32>) -> f32 {
    let q = abs(p) / core;
    let d = pow(pow(q.x, 4.0) + pow(q.y, 4.0), 0.25);
    return (d - 1.0) * min(core.x, core.y);
}

fn shade_turn_frame(
    uv: vec2<f32>,
    t: f32,
    combat: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let edge = vfx_quad_edge(uv, 0.7);
    let color = tint.rgb;
    let hot = mix(color, vec3<f32>(1.0, 0.96, 0.82), 0.6);
    let breath = 0.88 + 0.12 * sin(t * 2.3);

    // 1. The rim: a thin hot line just outside the bezel and a soft glow leaving it.
    let dr = avatar_rim(p, TURN_CORE);
    let line = exp(-pow(dr - 0.006, 2.0) / (2.0 * 0.005 * 0.005));
    let halo = exp(-max(dr, 0.0) / 0.03) * step(-0.004, dr);
    let aura = exp(-max(dr, 0.0) / 0.08) * step(-0.004, dr);
    let shimmer = 0.75 + 0.25 * vfx_noise(vec2<f32>(atan2(p.y, p.x) * 3.0, t * 0.9));

    // 2. The streak along the arms: a bright thread with a wide soft band, fading out toward
    // the quad's ends, its light drifting outward.
    let ax = abs(p.x);
    let reach = smoothstep(0.49, TURN_CORE.x, ax);
    let drift = 0.7 + 0.3 * vfx_noise(vec2<f32>(ax * 18.0 - t * 1.6, 3.0));
    let thread = exp(-p.y * p.y / (2.0 * 0.006 * 0.006)) * reach * drift;
    let band = exp(-p.y * p.y / (2.0 * 0.03 * 0.03)) * reach * reach;

    // 3. In combat the rim heats up rather than growing a new shape: the halo
    // brightens, and a band of light runs round the rim once every two seconds. A player found
    // the spikes Arena's combat frame grows cartoony beside this glow, so Vellum keeps the
    // frame's own outline and only makes it stronger.
    var heat = 0.0;
    if (style == 1u) {
        let around = atan2(p.y, p.x);
        let sweep = 0.5 + 0.5 * cos(around - t * 3.14159);
        // The same falloff as the halo, so the heat stays as far inside the quad as the halo.
        let ring = exp(-max(dr, 0.0) / 0.03) * step(-0.004, dr);
        heat = combat * ring * (0.45 + 0.55 * sweep * sweep);
    }

    let light = hot * line * 0.9
        + color * halo * 0.85 * shimmer
        + color * aura * 0.25
        + hot * thread * 0.9
        + color * band * 0.35
        + mix(color, hot, 0.35) * heat * 1.1;
    let add = light * breath * edge * tint.a;
    let alpha = clamp(halo * 0.18 + aura * 0.06 + band * 0.08 + heat * 0.10, 0.0, 0.3)
        * edge * tint.a;
    return vec4<f32>(add, alpha);
}

fn shade_decision_glow(
    uv: vec2<f32>,
    t: f32,
    intro: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(1.0, max(aspect, 0.1));
    let edge = vfx_quad_edge(uv, 0.6);
    let gold = tint.rgb;
    let hot = mix(gold, vec3<f32>(1.0, 0.99, 0.95), 0.75);
    let amber = gold * vec3<f32>(1.0, 0.86, 0.66);

    // The opening flare: the rays reach out from two thirds of their length and burn brighter,
    // settling within half a second.
    let grow = 1.0 - 0.35 * exp(-intro / 0.12);
    let boost = 1.0 + 0.7 * exp(-intro / 0.2);

    let q = p - DECISION_ORIGIN;
    // The angle from straight up, and the distance from the core's middle.
    let theta = atan2(q.x, -q.y);
    let r = length(q) / grow;

    // 1. The fan: strongest straight up, fading toward the sides and gone below them.
    let fan = 1.0 - smoothstep(0.7, 2.0, abs(theta));

    // 2. The rays: two layers of angular noise, sharpened, each ray its own length.
    let n1 = vfx_noise(vec2<f32>(theta * 7.0, t * 0.55));
    let n2 = vfx_noise(vec2<f32>(theta * 19.0 + 5.0, t * 1.2 + 3.0));
    let rays = pow(n1, 3.0) * 0.8 + pow(n2, 5.0) * 0.6;
    let len = 0.12 + 0.10 * vfx_noise(vec2<f32>(theta * 5.0 + 11.0, t * 0.4));
    let rise = smoothstep(DECISION_CORE.y * 0.6, DECISION_CORE.y * 1.3, r);
    let fall = exp(-max(r - DECISION_CORE.y, 0.0) / len);
    let streak = rays * rise * fall * fan;

    // 3. A soft warm glow round the core.
    let glow = exp(-r * r / (2.0 * 0.12 * 0.12)) * (0.4 + 0.6 * fan);

    // 4. Eight motes rising through the fan, each on its own cycle.
    var motes = 0.0;
    for (var i = 0u; i < 8u; i++) {
        let fi = f32(i);
        let h = vfx_hash(vec2<f32>(fi * 3.17 + 1.0, fi * 1.71 + 4.0));
        let h2 = vfx_hash(vec2<f32>(fi * 2.29 + 7.0, fi * 5.03 + 2.0));
        let age = fract(t / (1.8 + 1.0 * h2) + h);
        let a = (h - 0.5) * 1.6;
        let dist = DECISION_CORE.y + 0.20 * age;
        let at = DECISION_ORIGIN + vec2<f32>(sin(a), -cos(a)) * dist
            + vec2<f32>(0.01 * sin(age * 9.0 + fi), 0.0);
        let d = p - at;
        let live = smoothstep(0.0, 0.15, age) * (1.0 - age);
        motes += exp(-dot(d, d) / (0.005 * 0.005)) * live;
    }

    let light = (mix(amber, hot, fall) * streak * 0.45 + gold * glow * 0.3) * boost
        + hot * min(motes, 1.5) * 0.4;
    let add = light * edge * tint.a;
    let alpha = clamp(streak * 0.06 + glow * 0.08, 0.0, 0.3) * edge * tint.a;
    return vec4<f32>(add, alpha);
}
