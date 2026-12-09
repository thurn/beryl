// Procedural Enhanced-tier card highlight shimmer (`Vfx::HighlightShimmer`) and one-shot appear
// pop (`Vfx::HighlightPop`), shared across Eligible (Cold), Selected, and Hover highlight styles:
// - `shade_highlight_shimmer`: emissive rounded-rect outline frame, scrolling distorted flare
//   panner (~3.5 s period), and gently breathing thin additive rim.
// - `shade_highlight_pop`: one-shot 400 ms outward-expanding card-shaped burst wave on appear.
// Zero texture samples; smooth quad-edge feathering so adjacent hand cards never crowd or clip.

const VFX_HIGHLIGHT_SHIMMER: u32 = 12u;
const VFX_HIGHLIGHT_POP: u32 = 13u;

const BLOOM_GAIN_HIGHLIGHT_SHIMMER: f32 = 0.14;
const BLOOM_GAIN_HIGHLIGHT_POP: f32 = 0.14;

const HIGHLIGHT_SHIMMER_PAD: f32 = 0.14;
const HIGHLIGHT_POP_PAD: f32 = 0.19;
const HIGHLIGHT_CORNER_R: f32 = 0.05;
// Arena's picked-highlight orange-gold (255, 149, 0).
const HIGHLIGHT_GOLD: vec3<f32> = vec3<f32>(1.0, 0.584, 0.0);

const VFX_SELECT_BURST: u32 = 38u;
const BLOOM_GAIN_SELECT_BURST: f32 = 0.2;
const SELECT_BURST_PAD: f32 = 0.32;
const SELECT_MOTES: i32 = 16;

// Signed distance to an axis-aligned rounded rectangle with half-extents `b` and corner radius `r`.
fn highlight_sd_box(p: vec2<f32>, b: vec2<f32>, r: f32) -> f32 {
    let q = abs(p) - b + vec2<f32>(r);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - r;
}

// Maps quad UV into card-width units (`base_w = 1.0`) and returns `(p, half_extents)`.
fn highlight_frame(uv: vec2<f32>, aspect: f32, pad: f32) -> vec4<f32> {
    let quad_scale = 1.0 + 2.0 * pad;
    let height_ratio = quad_scale * max(aspect, 0.1);
    let p = (uv - vec2<f32>(0.5)) * vec2<f32>(quad_scale, height_ratio);
    let half_h = max(0.5 * (height_ratio - 2.0 * pad), 0.08);
    return vec4<f32>(p.x, p.y, 0.5, half_h);
}

// `style`: 0 = Eligible (Cold cyan-mint), 1 = Selected (orange-gold), 2 = Hover (cyan-blue).
fn shade_highlight_shimmer(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let frame = highlight_frame(uv, aspect, HIGHLIGHT_SHIMMER_PAD);
    let p = frame.xy;
    let half = frame.zw;
    let d = highlight_sd_box(p, half, HIGHLIGHT_CORNER_R);
    // The soft halo still had about 2.5% of its strength at the quad's sides, enough to show a
    // faint straight edge on a grey table in the brighter Selected style. The fade is 1 inside
    // 80% of the quad, so squaring it changes only the halo's outermost fringe and ends it inside
    // the quad.
    let quad_fade = vfx_quad_edge(uv, 0.80);
    let edge = quad_fade * quad_fade;

    // Palette: saturated Arena Cold cyan-mint (128, 236, 213) blended with mark cyan and subtle
    // seafoam (117, 193, 97) outer crest for Eligible; other styles inherit their mark tint.
    let picked = style == 1u;
    var base_col = select(
        tint.rgb,
        mix(tint.rgb, vec3<f32>(0.38, 0.92, 0.86), 0.45),
        style == 0u,
    );
    base_col = select(base_col, mix(tint.rgb, HIGHLIGHT_GOLD, 0.55), picked);
    let accent_col = select(
        select(mix(tint.rgb, vec3<f32>(1.0), 0.20), vec3<f32>(1.0, 0.84, 0.46), picked),
        vec3<f32>(0.459, 0.757, 0.380),
        style == 0u,
    );
    let core_col = mix(base_col, vec3<f32>(0.84, 1.0, 1.0), 0.36);

    // 1. Emissive card-shaped outline frame (`frame ttp`): crisp rim hugging d = 0 with a subtle
    //    inner lip so the card edge reads cleanly on both light and dark playmats.
    let rim_d = d - 0.007;
    let frame_rim = exp(-(rim_d * rim_d) / (2.0 * 0.012 * 0.012));
    let inner_d = d + 0.007;
    let inner_lip = exp(-(inner_d * inner_d) / (2.0 * 0.0075 * 0.0075)) * 0.45;
    let frame_band = (frame_rim + inner_lip) * smoothstep(-0.022, -0.003, d);

    // 2. Scrolling distorted flare panner (`flare panner loop`, ~3.5 s period): diagonal dual-layer
    //    value noise + slow perimeter travelling shimmer glint.
    let pan = vec2<f32>(t * 0.28, -t * 0.24) + vec2<f32>(seed * 7.3, seed * 11.1);
    let n1 = vfx_noise(p * 3.1 + pan);
    let n2 = vfx_noise(p * 5.6 - pan * 1.15 + vec2<f32>(n1 * 0.65, -n1 * 0.55));
    let d_flare = d - (n2 - 0.5) * 0.018;
    let out_d = max(d_flare - 0.010, 0.0);
    let flare_mask = exp(-(out_d * out_d) / (2.0 * 0.032 * 0.032)) * smoothstep(-0.016, 0.005, d_flare);
    let flare_mod = 0.48 + 0.72 * smoothstep(0.24, 0.80, n2);
    let halo_band = flare_mask * flare_mod;

    let angle = atan2(p.y, p.x);
    let glint = pow(0.5 + 0.5 * cos(angle * 2.0 + t * 1.75 + seed * 6.2831853), 3.0);

    // 3. Thin additive outline (`outline add`, ~3.3 s gentle breath).
    let breath = 0.85 + 0.15 * sin(t * 1.90 + seed * 6.2831853);
    let thin_d = d - 0.005;
    let thin_rim = exp(-(thin_d * thin_d) / (2.0 * 0.0075 * 0.0075)) * breath;

    // A picked card's outline is the brightest frame on the table.
    let gain = select(1.0, 1.45, picked);
    let body_alpha = clamp((frame_band * 0.74 + halo_band * 0.34) * gain * edge, 0.0, 0.92) * tint.a;
    let body_col = mix(base_col, accent_col, clamp(halo_band * 0.24, 0.0, 0.24));
    let body_rgb = body_col * body_alpha;
    let add_rgb = (core_col * thin_rim * 0.46
        + base_col * (halo_band * 0.26 + frame_rim * 0.28 * glint))
        * gain
        * edge
        * tint.a;

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}

// One-shot 400 ms outward appear pop (`voom`): expanding card-shaped energy wave + soft burst.
fn shade_highlight_pop(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
    style: u32,
) -> vec4<f32> {
    let u = clamp(t, 0.0, 1.0);
    let frame = highlight_frame(uv, aspect, HIGHLIGHT_POP_PAD);
    let p = frame.xy;
    let half = frame.zw;
    let d = highlight_sd_box(p, half, HIGHLIGHT_CORNER_R);
    let edge = vfx_quad_edge(uv, 0.82);

    let ease = 1.0 - pow(1.0 - u, 2.4);
    let env = smoothstep(0.0, 0.14, u) * pow(1.0 - smoothstep(0.18, 1.0, u), 1.45);

    let wave_d = mix(0.008, 0.095, ease);
    let n = vfx_noise(p * 4.4 + vec2<f32>(seed * 9.1, -u * 1.8));
    let d_warp = d - (n - 0.5) * 0.016;

    let crest_d = d_warp - wave_d;
    let crest = exp(-(crest_d * crest_d) / (2.0 * 0.019 * 0.019));
    let burst_d = d_warp - wave_d * 0.72;
    let burst = exp(-(burst_d * burst_d) / (2.0 * 0.042 * 0.042)) * smoothstep(-0.022, 0.012, d_warp);

    var base_col = select(
        tint.rgb,
        mix(tint.rgb, vec3<f32>(0.42, 0.92, 0.84), 0.50),
        style == 0u,
    );
    base_col = select(base_col, mix(tint.rgb, HIGHLIGHT_GOLD, 0.55), style == 1u);
    let outer_col = select(
        tint.rgb,
        vec3<f32>(0.459, 0.757, 0.380),
        style == 0u,
    );
    let core_col = mix(base_col, vec3<f32>(0.88, 1.0, 1.0), 0.38);

    let body_alpha = clamp((crest * 0.34 + burst * 0.22) * env * edge, 0.0, 0.62) * tint.a;
    let body_rgb = mix(base_col, outer_col, clamp(u * 0.45 + 0.15, 0.0, 0.60)) * body_alpha;
    let add_rgb = (core_col * crest * 0.52 + base_col * burst * 0.28) * env * edge * tint.a;

    return vec4<f32>(body_rgb + add_rgb, body_alpha);
}

// One-shot 1.1 s burst when a card is picked (`Vfx::SelectBurst`): a gold frame flash, a polar
// energy flash that spreads round the card, 16 dust motes thrown outward that drift and fade, and
// three blue smoke wisps that curl away from the edge. `t` is progress in `[0, 1]`.
fn shade_select_burst(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let u = clamp(t, 0.0, 1.0);
    let frame = highlight_frame(uv, aspect, SELECT_BURST_PAD);
    let p = frame.xy;
    let half = frame.zw;
    let d = highlight_sd_box(p, half, HIGHLIGHT_CORNER_R);
    let edge = vfx_quad_edge(uv, 0.86);
    let gold = mix(tint.rgb, HIGHLIGHT_GOLD, 0.5);

    // Frame flash: a bright rim that decays fast.
    let flash_env = (1.0 - smoothstep(0.0, 0.32, u)) * smoothstep(0.0, 0.03, u);
    let flash = exp(-(d * d) / (2.0 * 0.02 * 0.02)) * flash_env;

    // Polar energy flash: a ring of light travelling outward from the edge with angular streaks.
    let ang = atan2(p.y, p.x);
    let streak = 0.55 + 0.45 * vfx_noise(vec2<f32>(ang * 3.0 + seed * 9.0, u * 2.0));
    let ring_d = d - mix(0.01, 0.16, 1.0 - pow(1.0 - u, 2.0));
    let ring = exp(-(ring_d * ring_d) / (2.0 * 0.03 * 0.03)) * streak
        * (1.0 - smoothstep(0.1, 0.6, u)) * smoothstep(0.0, 0.05, u);

    // Dust motes: each starts on the card's edge at its own angle and drifts outward.
    var motes = 0.0;
    for (var i = 0; i < SELECT_MOTES; i++) {
        let k = f32(i);
        let h1 = vfx_hash(vec2<f32>(k * 1.7 + seed * 5.0, 3.1));
        let h2 = vfx_hash(vec2<f32>(k * 2.3, seed * 7.0 + 1.9));
        let a = (k + h1) * (6.2831853 / f32(SELECT_MOTES));
        let dir = vec2<f32>(cos(a), sin(a));
        let travel = (0.04 + 0.2 * h2) * (1.0 - pow(1.0 - u, 2.0));
        let start = half * dir * 0.9;
        let pos = start + dir * travel + vec2<f32>(0.0, -0.05 * u * u);
        let r = 0.006 + 0.008 * h1;
        let life = (1.0 - smoothstep(0.35 + 0.4 * h2, 1.0, u)) * smoothstep(0.0, 0.06, u);
        motes += exp(-dot(p - pos, p - pos) / (2.0 * r * r)) * life;
    }
    motes = min(motes, 1.0);

    // Three blue smoke wisps leaving the top, left and right edges.
    var smoke = 0.0;
    for (var j = 0; j < 3; j++) {
        let k = f32(j);
        let a = 1.5708 + (k - 1.0) * 1.15 + (vfx_hash(vec2<f32>(k, seed * 3.0)) - 0.5) * 0.4;
        let dir = vec2<f32>(cos(a), sin(a));
        let grow = 1.0 - pow(1.0 - u, 1.8);
        let tip = half * dir * 0.95 + dir * (0.03 + 0.13 * grow);
        let curl = vec2<f32>(-dir.y, dir.x) * (0.03 * sin(u * 5.0 + k * 2.0));
        let w = vfx_segment(p, half * dir * 0.95, tip + curl);
        let n = vfx_noise(p * 9.0 + vec2<f32>(k * 5.0, -u * 2.0));
        let width = 0.012 + 0.016 * u;
        smoke += exp(-(w * w) / (2.0 * width * width)) * (0.5 + 0.5 * n)
            * smoothstep(0.04, 0.2, u) * (1.0 - smoothstep(0.45, 1.0, u));
    }
    smoke = min(smoke, 1.0);

    let smoke_col = vec3<f32>(0.42, 0.62, 0.95);
    let hot = mix(gold, vec3<f32>(1.0, 0.95, 0.75), 0.5);
    let alpha = clamp(smoke * 0.28 + motes * 0.35, 0.0, 0.6) * edge * tint.a;
    let rgb = smoke_col * smoke * 0.28 * edge * tint.a
        + hot * (flash * 0.9 + ring * 0.55 + motes * 0.85) * edge * tint.a;
    return vec4<f32>(rgb, alpha);
}
