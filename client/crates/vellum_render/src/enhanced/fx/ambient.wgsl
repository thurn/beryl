// Procedural Enhanced-tier ambient light over the table (`Vfx::Ambient`), a loop drawn under the
// cards for as long as the table shows.
//
// Arena's battlefield scenes light the table as a set with slow motion in it: soft light shafts
// slanting in from one corner (seen in `IACoyoys7w8` at 1:07) and small motes drifting over the
// cloth (`Scene_Battlefield_FDN`'s fireflies, `Scene_Battlefield_DSK`'s dust motes). This
// draws the shafts (`Vfx::Ambient`) and each mote (`Vfx::AmbientMote`), whose place, size and
// brightness `game_table::table::ambient` works out on the CPU.
//
// The quad covers the part of the table the window shows, so `uv` (0, 0) is the window's top
// left and `aspect` its height over its width. The shafts are a fan of three soft bands spreading
// from a point past the top left corner. Each band sways by a few hundredths of a radian and
// breathes on its own slow period, and dust drifts slowly along it, so the light is never still
// and never busy. The result only adds light (its alpha is zero), at most `tint.a` of the tint.
// Zero texture samples; one value noise per fragment.

const VFX_AMBIENT: u32 = 39u;
const VFX_AMBIENT_MOTE: u32 = 40u;

// Where the fan of shafts starts, in the quad's isotropic coordinates: past the top left corner.
const AMBIENT_SOURCE: vec2<f32> = vec2<f32>(-0.22, -0.30);

// One shaft: `angle` the direction it leaves the source in (radians, clockwise from the right
// on screen), `width` its half width in radians, `period` the seconds of one sway and breath.
fn ambient_shaft(theta: f32, angle: f32, width: f32, period: f32, t: f32, phase: f32) -> f32 {
    let wave = sin(6.2831853 * (t / period + phase));
    let sway = 0.035 * wave;
    let d = (theta - angle - sway) / width;
    let breath = 0.72 + 0.28 * sin(6.2831853 * (t / (period * 1.37) + phase * 1.9));
    return exp(-d * d) * breath;
}

fn shade_ambient(
    uv: vec2<f32>,
    t: f32,
    seed: f32,
    aspect: f32,
    tint: vec4<f32>,
) -> vec4<f32> {
    let p = vec2<f32>(uv.x, uv.y * max(aspect, 0.1));
    let ray = p - AMBIENT_SOURCE;
    let r = length(ray);
    let theta = atan2(ray.y, ray.x);
    let shafts = ambient_shaft(theta, 0.62, 0.055, 13.0, t, seed)
        + 0.8 * ambient_shaft(theta, 0.82, 0.075, 17.0, t, seed + 0.31)
        + 0.6 * ambient_shaft(theta, 1.02, 0.045, 11.0, t, seed + 0.67);
    // The shafts grow out of the corner and fade toward the far side of the table.
    let along = smoothstep(0.08, 0.40, r) * exp(-1.15 * max(r - 0.40, 0.0));
    // Dust in the light: a soft texture that drifts outward along the rays.
    let dust = 0.70 + 0.30 * vfx_noise(vec2<f32>(r * 7.0 - t * 0.12, theta * 24.0 + seed * 5.0));
    let light = shafts * along * dust * vfx_quad_edge(uv, 0.92);
    return vec4<f32>(tint.rgb * tint.a * light, 0.0);
}

// One mote, filling its small square quad: a hot core in a soft halo that is zero at the quad's
// edge. `tint.a` is its brightness, which the CPU fades and twinkles over its life.
fn shade_ambient_mote(uv: vec2<f32>, tint: vec4<f32>) -> vec4<f32> {
    let d2 = dot(uv - vec2<f32>(0.5), uv - vec2<f32>(0.5)) * 4.0;
    let core = exp(-d2 * 12.0);
    let halo = exp(-d2 * 3.5) * 0.4 * (1.0 - smoothstep(0.5, 1.0, d2));
    return vec4<f32>(tint.rgb * tint.a * (core + halo), 0.0);
}
