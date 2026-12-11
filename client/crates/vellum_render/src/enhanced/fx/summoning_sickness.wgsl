// A slow vortex of smoke over a summoning-sick creature's art, like the smoke that
// swirls round such a creature in Arena, in Vellum's pale mist instead of Arena's
// black. Three soft spiral wisps curl in toward the middle and turn together. Each
// wisp has a pale leading edge over a dim trailing shadow, so it reads on dark and
// bright art alike. The smoke fades out well inside the quad, with no ring at its edge.
const VFX_SUMMONING_SICKNESS: u32 = 42u;
const SICKNESS_TURN: f32 = 6.2831853;

fn shade_summoning_sickness(
    uv: vec2<f32>, time_s: f32, seed: f32, tint: vec4<f32>
) -> vec4<f32> {
    let p = 2.0 * (uv - vec2<f32>(0.5));
    let radius = length(p);
    if (radius >= 1.0) {
        return vec4<f32>(0.0);
    }
    // The eight-second turn and the twenty-second drift both divide the wrapped
    // frame clock's 1000 seconds, so the loop never jumps.
    let turn = SICKNESS_TURN * (time_s / 8.0 + seed);
    let drift = SICKNESS_TURN * (time_s / 20.0);
    let angle = atan2(p.y, p.x + 0.00001);
    // The arms wind tighter toward the middle and trail behind the turn.
    let spiral = angle - turn + 2.4 * radius;
    // Smoke carried round with the arms, slowly churning against them.
    let churn = spiral + drift;
    let smoke = vfx_fbm(vec2<f32>(cos(churn), sin(churn)) * (1.2 + 2.2 * radius)
        + vec2<f32>(seed * 23.0, 3.0));
    let lead = 0.5 + 0.5 * cos(3.0 * spiral);
    let trail = 0.5 + 0.5 * cos(3.0 * (spiral - 0.32));
    // Empty in the very middle, fullest a third of the way out, gone before the edge.
    let body = smoothstep(0.06, 0.34, radius) * (1.0 - smoothstep(0.58, 0.96, radius));
    let mist = body * smoothstep(0.42, 0.98, lead * (0.55 + 0.8 * smoke));
    let shadow = body * smoothstep(0.30, 0.95, trail * (0.6 + 0.6 * smoke));
    let mist_alpha = min(mist * 0.9, 1.0) * tint.a;
    let shadow_alpha = shadow * 0.42 * tint.a;
    // The pale mist over its shadow, premultiplied.
    let mist_color = tint.rgb * (0.82 + 0.3 * smoke);
    let shadow_color = vec3<f32>(0.03, 0.05, 0.10);
    let alpha = mist_alpha + shadow_alpha * (1.0 - mist_alpha);
    let color = mist_color * mist_alpha + shadow_color * shadow_alpha * (1.0 - mist_alpha);
    return vec4<f32>(color, alpha);
}
