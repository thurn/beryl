// An original faceted crest. A softly lit field sits inside the rim and
// a band of light moves across the facets without obscuring the life number.
const VFX_PLAYER_PROTECTION: u32 = 50u;
const BLOOM_GAIN_PLAYER_PROTECTION: f32 = 0.20;

fn shade_player_protection(
    uv: vec2<f32>, time_s: f32, seed: f32, aspect: f32, tint: vec4<f32>
) -> vec4<f32> {
    let p = vec2<f32>(abs(uv.x - 0.5), uv.y);
    // Each line bounds one side of the crest. Their maximum is positive outside it.
    // Match the outline in game_hud's Baseline drawing.
    let crest = (0.18 + 0.22 * p.x - p.y) * aspect;
    let shoulder = p.x - (0.34 - 0.11 * (p.y - 0.255));
    let corner = p.x - (0.30 - 0.87 * (p.y - 0.62));
    let point = (p.y - (0.85 - 0.50 * p.x)) * aspect;
    let edge = max(max(crest, shoulder), max(corner, point));
    let rim = 1.0 - smoothstep(0.004, 0.017, abs(edge));
    let halo = (1.0 - smoothstep(0.012, 0.088, abs(edge))) * 0.26;
    let field = (1.0 - smoothstep(-0.10, 0.0, edge)) * smoothstep(0.4, 0.82, p.y) * 0.14;
    let travel = fract(time_s * 0.45 + seed);
    let glint = 1.0 - smoothstep(0.01, 0.18, abs(p.y + uv.x * 0.18 - travel));
    let light = mix(tint.rgb, vec3<f32>(1.0, 0.96, 0.82), 0.63 + glint * 0.33);
    let alpha = min(0.78, rim * 0.63 + halo + field) * tint.a;
    return vec4<f32>(light * (alpha + rim * (0.11 + glint * 0.24) * tint.a), alpha);
}
