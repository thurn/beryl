// Procedural Enhanced-tier combat visuals: attacker chevron (unblocked crimson-ember / blocked
// solar-gold) and the blocker's floating golden crescent shield. Clean-room WGSL using analytic
// SDFs, multi-octave value noise, premultiplied translucent plasma and smoke bodies, additive
// luminous rims, and zero texture samples.

const VFX_CHEVRON: u32 = 0u;
const VFX_CHEVRON_BLOCKED: u32 = 1u;
const VFX_SHIELD_DOME: u32 = 2u;

// Quad padding around the attacker chevron, in units of its base width.
// Must match `kit_frame::frame::vfx::CHEVRON_PAD`.
const CHEVRON_PAD_X: f32 = 0.20;
const CHEVRON_PAD_BOT: f32 = 0.05;
const CHEVRON_PAD_TOP: f32 = 0.24;

// Quad padding around the blocker shield crescent, in units of its span width.
// Must match `kit_frame::frame::vfx::SHIELD_PAD`.
const SHIELD_PAD_X: f32 = 0.14;
const SHIELD_PAD_BOT: f32 = 0.06;
const SHIELD_PAD_TOP: f32 = 0.20;

// Calibrated bloom emission gains for the additive bloom pass.
const BLOOM_GAIN_UNBLOCKED: f32 = 0.58;
const BLOOM_GAIN_GOLDEN: f32 = 0.36;

// Attacker chevron: sharp V-rim with white-hot bevel, deep translucent plasma interior streaming
// toward the apex, and controlled outer fiery halo. `blocked` shifts crimson-orange to warm gold.
fn shade_attacker_chevron(
    mesh_uv: vec2<f32>,
    fade: f32,
    time_s: f32,
    seed: f32,
    aspect: f32,
    blocked: bool,
) -> vec4<f32> {
    let quad_w = 1.0 + 2.0 * CHEVRON_PAD_X;
    let quad_h = aspect + CHEVRON_PAD_BOT + CHEVRON_PAD_TOP;
    let px = (mesh_uv.x - 0.5) * quad_w;
    let py = (1.0 - mesh_uv.y) * quad_h - CHEVRON_PAD_BOT;

    let half_w = 0.5;
    let high = max(aspect, 0.08);
    let ax = abs(px);
    let edge_y = high * (1.0 - ax / half_w);
    let d_rim = vfx_segment(vec2<f32>(ax, py), vec2<f32>(half_w, 0.0), vec2<f32>(0.0, high));

    // Dual-layer distorted plasma coordinates: slow distortion warps outward-streaming wisps.
    let t = time_s + seed * 19.7;
    let dist_uv = vec2<f32>(px * 2.8, py * 2.8) + vec2<f32>(-0.25, -0.10) * t * 1.35;
    let warp = vec2<f32>(
        vfx_noise(dist_uv) - 0.5,
        vfx_noise(dist_uv + vec2<f32>(5.7, 13.1)) - 0.5,
    );
    let plasma_uv = vec2<f32>(px * 9.5, py * 3.2 - t * 1.15) + warp * 0.68;
    let streaks = vfx_fbm(plasma_uv);
    let fine = vfx_noise(vec2<f32>(px * 18.0, py * 6.5 - t * 1.85) + warp * 0.45);
    let wisp = smoothstep(0.24, 0.82, streaks * 0.72 + fine * 0.28);

    // Smooth fade before quad boundary so outer halo never clips.
    let q_edge = (1.0 - smoothstep(0.80, 1.0, abs(mesh_uv.x * 2.0 - 1.0)))
        * (1.0 - smoothstep(0.80, 1.0, abs(mesh_uv.y * 2.0 - 1.0)));

    // Taper smoothly toward the outer corners of the card edge.
    let arm = 0.42 + 0.58 * (1.0 - smoothstep(0.20, 0.50, ax));
    // Clean bevel at card base (py == 0) so plasma starts crisply past the card frame.
    let above_base = smoothstep(0.0, 0.028, py);
    let inside_mask = smoothstep(-0.008, 0.010, edge_y - py)
        * smoothstep(0.0, 0.018, half_w - ax + 0.01)
        * above_base;

    // Translucent fiery body: deep saturated ember near base, rising in heat toward the V-edges.
    let rise = clamp(py / max(edge_y, 0.015), 0.0, 1.0);
    let body_grad = pow(rise, 0.72) * 0.70 + 0.30 * smoothstep(0.0, 0.35 * high, py);
    let body_shape = inside_mask * body_grad * arm * q_edge;

    // Crisp V-rim along the two slanted edges with a bright apex focus.
    let apex = exp(-length(vec2<f32>(px, py - high)) / (high * 0.55));
    let rim_w = 0.014 + 0.005 * apex;
    let core_w = 0.0065 + 0.0025 * apex;
    let rim_band = exp(-(d_rim * d_rim) / (2.0 * rim_w * rim_w)) * arm * above_base * q_edge;
    let core_line = exp(-(d_rim * d_rim) / (2.0 * core_w * core_w))
        * (0.72 + 0.38 * apex)
        * arm
        * above_base
        * q_edge;
    let inner_bevel = exp(-d_rim / 0.036) * inside_mask * arm * q_edge;

    // Controlled outer halo past the V-edges, tighter for blocked gold beneath blocking arrows.
    let halo_reach = select(0.068, 0.052, blocked);
    let outer_halo = exp(-d_rim / (halo_reach + 0.018 * apex))
        * arm
        * smoothstep(-0.02, 0.022, py)
        * q_edge;

    let flicker = 0.90 + 0.18 * wisp;

    // Card-edge glow: a lit band along the card's top edge (py == 0), brightest at the middle and
    // tapering to nothing at the corners, with the plasma scrolling along it. It straddles the
    // edge so a little spills onto the card's frame and the rest rises into the chevron body.
    let edge_span = 1.0 - smoothstep(0.30, 0.50, ax);
    let edge_scroll = vfx_fbm(vec2<f32>(px * 7.0 + t * 0.55, py * 5.0) + warp * 0.5);
    let edge_d = py + 0.004;
    let edge_core = exp(-(edge_d * edge_d) / (2.0 * 0.0045 * 0.0045));
    let edge_soft = exp(-abs(edge_d) / select(0.030, 0.022, blocked)) * (1.0 - 0.5 * step(edge_d, 0.0));
    let edge_glow = (edge_core * 0.70 + edge_soft * 0.50) * (0.70 + 0.55 * edge_scroll)
        * edge_span * q_edge;

    // Unblocked: deep crimson-red base -> vivid vermilion plasma -> warm white-peach V-rim.
    // Blocked: deep burnished amber base -> rich solar gold -> warm ivory-gold V-rim.
    let deep_col = select(vec3<f32>(0.64, 0.04, 0.01), vec3<f32>(0.62, 0.36, 0.03), blocked);
    let mid_col = select(vec3<f32>(0.98, 0.20, 0.04), vec3<f32>(0.92, 0.68, 0.12), blocked);
    let hot_col = select(vec3<f32>(1.0, 0.54, 0.18), vec3<f32>(0.98, 0.85, 0.34), blocked);
    let core_col = select(vec3<f32>(1.0, 0.94, 0.84), vec3<f32>(1.0, 0.96, 0.78), blocked);

    // Premultiplied translucent plasma body keeps deep crimson/amber saturated over tan cloth.
    let body_tint = mix(deep_col, mid_col, clamp(rise * 0.52 + wisp * 0.58, 0.0, 1.0));
    let body_alpha = clamp(body_shape * (0.55 + 0.34 * wisp), 0.0, 0.86) * fade;
    let body_rgb = body_tint * body_alpha * (0.76 + 0.68 * wisp);

    // Calmer additive gain for blocked gold so the chevron stays readable beneath arrows.
    let add_gain = select(1.0, 0.72, blocked);
    let add_rgb = (
        mid_col * outer_halo * (0.48 * flicker)
        + mix(mid_col, hot_col, wisp) * inner_bevel * (0.56 * (0.65 + 0.55 * wisp))
        + hot_col * rim_band * (0.88 * flicker)
        + core_col * core_line * (1.18 * flicker)
        + core_col * (apex * rim_band * 0.38)
        + mix(mid_col, hot_col, edge_core * 0.8) * edge_glow * 0.62
    ) * (fade * add_gain);

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}

// Blocker shield: a flat golden crescent lens floating a short gap past the blocker's facing
// edge, as Arena draws it (IEXcjBn3BXk 22:21.5). Its convex top edge is a thin bright crest;
// beneath it the lens thickens toward the middle and tapers to points at both ends, and is filled
// with translucent gold smoke whose curls drift slowly sideways and trail off below the lens.
// The quad's x spans the crescent tip to tip, and `aspect` is the crest's height above the card
// edge over that span.
fn shade_blocker_shield(
    mesh_uv: vec2<f32>,
    fade: f32,
    time_s: f32,
    seed: f32,
    aspect: f32,
) -> vec4<f32> {
    let quad_w = 1.0 + 2.0 * SHIELD_PAD_X;
    let quad_h = aspect + SHIELD_PAD_BOT + SHIELD_PAD_TOP;
    let px = (mesh_uv.x - 0.5) * quad_w;
    let py = (1.0 - mesh_uv.y) * quad_h - SHIELD_PAD_BOT;

    let high = max(aspect, 0.10);
    // `n` runs from -1 at one tip to 1 at the other.
    let n = px * 2.0;
    let span = clamp(1.0 - n * n, 0.0, 1.0);
    // The crest falls to about half its height at the tips; the lens is thickest in the middle,
    // where its underside leaves a gap of about a quarter of the crest's height above the card.
    let crest_y = high * (1.0 - 0.48 * n * n);
    let thick = 0.70 * high * pow(span, 0.7);
    let slope = -1.92 * high * n;
    let d_crest = (py - crest_y) * inverseSqrt(1.0 + slope * slope);
    // 0 at the crest, 1 at the lens's underside.
    let depth = (crest_y - py) / max(thick, 0.004);

    let q_edge = vfx_quad_edge(mesh_uv, 0.84);

    // Curling smoke: domain-warped noise stretched along the lens, drifting sideways.
    let t = time_s + seed * 13.9;
    let warp_uv = vec2<f32>(px * 3.2 + t * 0.16, depth * 1.4 - t * 0.05);
    let warp = vec2<f32>(
        vfx_noise(warp_uv) - 0.5,
        vfx_noise(warp_uv + vec2<f32>(7.3, 2.9)) - 0.5,
    );
    let smoke = vfx_fbm(vec2<f32>(px * 7.5 - t * 0.30, depth * 2.4) + warp * 1.1);
    let curls = smoothstep(0.28, 0.82, smoke);

    // Brightest just under the crest, fading into smoke toward the underside, where the curls
    // reach past the edge as wisps.
    let under_crest = smoothstep(0.012, -0.006, d_crest);
    let lower = 1.0 - smoothstep(0.55, 1.05 + 0.45 * curls, depth);
    let ends = pow(span, 0.45);
    let lens = under_crest * lower * ends * q_edge;
    let glow = exp(-max(depth, 0.0) * 1.4);

    // A thin hot line along the crest, widest and brightest in the middle, with a soft gold
    // glow just past it.
    let crest_span = pow(span, 0.6) * q_edge;
    let core_w = 0.0045 + 0.0030 * span;
    let band_w = 0.012 + 0.008 * span;
    let core = exp(-(d_crest * d_crest) / (2.0 * core_w * core_w)) * crest_span;
    let band = exp(-(d_crest * d_crest) / (2.0 * band_w * band_w)) * crest_span;
    let halo = exp(-max(d_crest, 0.0) / 0.030) * smoothstep(-0.02, 0.004, d_crest) * crest_span;

    let smoke_gold = vec3<f32>(0.80, 0.60, 0.14);
    let gold = vec3<f32>(0.98, 0.80, 0.26);
    let pale = vec3<f32>(1.0, 0.96, 0.66);

    // Premultiplied translucent smoke body keeps the gold saturated over light cloth.
    let body_shape = lens * (0.42 + 0.48 * curls) * (0.60 + 0.40 * glow);
    let body_alpha = clamp(body_shape, 0.0, 0.80) * fade;
    let body_rgb = mix(smoke_gold, gold, clamp(glow * 0.55 + curls * 0.55, 0.0, 1.0))
        * body_alpha
        * (0.85 + 0.45 * curls);

    // Additive crest, its glow, and light in the smoke nearest the crest.
    let flicker = 0.92 + 0.14 * curls;
    let add_rgb = (
        pale * core * 1.05
        + gold * band * 0.62
        + gold * halo * 0.26
        + mix(gold, pale, glow * glow) * lens * (0.10 + 0.30 * glow) * (0.40 + 0.80 * curls)
    ) * (fade * flicker);

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}
